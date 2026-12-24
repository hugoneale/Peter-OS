//! Plain checks for common tricks. They catch some scams, not all of them, and
//! the words shown to the user never promise otherwise.

/// Names that are often copied, with the addresses that really belong to them.
const COPIED: &[(&str, &[&str])] = &[
    ("barclays", &["barclays.co.uk", "barclays.com", "barclays"]),
    ("barclaycard", &["barclaycard.co.uk"]),
    ("hsbc", &["hsbc.co.uk", "hsbc.com"]),
    ("natwest", &["natwest.com"]),
    ("lloydsbank", &["lloydsbank.com", "lloydsbank.co.uk", "lloydsbankinggroup.com"]),
    ("halifax", &["halifax.co.uk", "halifax.ca", "halifaxcourier.co.uk"]),
    ("santander", &["santander.co.uk", "santander.com"]),
    ("nationwide", &["nationwide.co.uk", "nationwide.com"]),
    ("monzo", &["monzo.com"]),
    ("firstdirect", &["firstdirect.com"]),
    ("bankofscotland", &["bankofscotland.co.uk"]),
    ("metrobank", &["metrobankonline.co.uk"]),
    ("virginmoney", &["virginmoney.com"]),
    ("starlingbank", &["starlingbank.com"]),
    ("paypal", &["paypal.com", "paypal.co.uk", "paypal.me", "paypalobjects.com"]),
    ("amazon", &["amazon.co.uk", "amazon.com", "amazon.de", "amazon.fr", "amazon.ie"]),
    ("microsoft", &["microsoft.com", "microsoftonline.com", "microsoft365.com"]),
    ("btinternet", &["btinternet.com"]),
    ("royalmail", &["royalmail.com"]),
    ("hmrc", &["hmrc.gov.uk", "tax.service.gov.uk"]),
    ("dvla", &["dvla.gov.uk"]),
    ("nhs", &["nhs.uk", "nhs.net", "nhsbsa.nhs.uk", "nhs.scot", "nhs.wales"]),
    ("tvlicensing", &["tvlicensing.co.uk"]),
];

fn belongs(host: &str, site: &str) -> bool {
    host == site || host.strip_suffix(site).is_some_and(|rest| rest.ends_with('.'))
}

/// A reason to stop before opening this site, in plain words.
pub fn site_warning(host: &str) -> Option<String> {
    let host = host.to_lowercase();
    let name = host.split(':').next().unwrap_or_default();
    if name.starts_with('[') || name.split('.').all(|part| part.parse::<u8>().is_ok()) && name.contains('.') {
        return Some("This address is only numbers. Real companies use a name.".into());
    }
    if name.split('.').any(|part| part.starts_with("xn--")) {
        return Some("This address uses unusual letters that can be made to look like another website.".into());
    }
    let plain = name.replace('0', "o").replace(['1', '|'], "l").replace('3', "e").replace('5', "s").replace("rn", "m").replace("vv", "w");
    for (brand, own) in COPIED {
        if own.iter().any(|site| belongs(name, site)) || name.ends_with(".gov.uk") {
            continue;
        }
        let part_of = |text: &str| {
            let exact = text.split(['.', '-']).any(|part| part == *brand);
            exact || brand.len() >= 7 && text.contains(brand)
        };
        if part_of(name) || part_of(&plain) {
            return Some(format!("This looks as if it belongs to “{brand}”, but the address is not one of theirs that I know."));
        }
    }
    None
}

/// Signs of a scam in the words of a page or message.
pub fn words_warning(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase();
    // A long page that mentions these is far more likely to be warning people.
    if text.len() > 8000 {
        return None;
    }
    let any = |list: &[&str]| list.iter().any(|phrase| text.contains(phrase));
    let machine = any(&[
        "your computer has been locked", "your computer is locked", "your computer is infected", "your pc is infected",
        "computer has been blocked", "do not shut down your computer", "do not restart your computer", "virus detected",
        "trojan spyware alert", "windows defender alert", "windows defender security",
    ]);
    if machine && any(&["call", "phone", "helpline", "support number", "download"]) {
        return Some("This page says something is wrong with your computer. A web page can't know that. Do not ring the number or download anything. Just close it.");
    }
    if any(&["gift card", "itunes card", "steam card"]) && any(&["pay the", "payment", "fine", "owe", "arrest", "refund"]) {
        return Some("This page mentions paying with gift cards. No real company or government asks for that.");
    }
    if any(&["anydesk", "teamviewer", "remote access"]) && any(&["refund", "bank", "suspicious", "compromised"]) {
        return Some("This page wants somebody to control your computer. Never allow that because of a web page, a call or a message.");
    }
    if any(&["bitcoin", "crypto", "forex"]) && any(&["guaranteed", "double your", "risk-free", "risk free"]) {
        return Some("This page promises guaranteed money. That is a very common trick. Please talk to somebody you trust first.");
    }
    None
}

/// When a sender's name belongs to a company but their address does not.
pub fn name_warning(name: &str, host: &str) -> Option<String> {
    let host = host.to_lowercase();
    let words: Vec<String> = name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_owned).collect();
    let joined = words.concat();
    COPIED.iter().find(|(brand, own)| {
        let named = words.iter().any(|word| word == brand) || brand.len() >= 9 && joined.contains(brand);
        named && !own.iter().any(|site| belongs(&host, site)) && !host.ends_with(".gov.uk")
    })?;
    Some(format!("The name says “{}”, but it came from {host}, which is not one of their addresses that I know.", name.trim()))
}

/// Signs of a scam in an email or text message.
pub fn message_warning(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase();
    if text.len() > 12_000 {
        return None;
    }
    let any = |list: &[&str]| list.iter().any(|phrase| text.contains(phrase));
    if any(&["gift card", "itunes card", "steam card", "google play card"]) && any(&["send me", "buy some", "buy me", "scratch", "photo of the", "picture of the", "pay the", "fine"]) {
        return Some("It talks about paying or sending gift cards. No real company or government asks for that.");
    }
    if any(&["anydesk", "teamviewer", "remote access", "ultraviewer"]) {
        return Some("It wants somebody to control your computer. Never allow that because of an email or a call.");
    }
    if any(&["new number", "new phone number", "dropped my phone", "lost my phone"]) && any(&["hi mum", "hi dad", "hello mum", "hello dad", "hi grandma", "hi nan", "hi grandad"]) {
        return Some("People often pretend to be family with a new number. Ring them on the number you already have.");
    }
    let hurry = any(&["within 24 hours", "immediately", "urgent", "final notice", "will be suspended", "will be closed", "has been suspended", "has been limited", "act now", "legal action"]);
    if hurry && any(&["verify your", "confirm your", "update your payment", "update your bank", "your password", "your pin", "card details", "security code", "bank details", "click the link", "click here"]) {
        return Some("It tells you to hurry and asks for your details. That is a very common trick. Take your time, and ring the company on a number you already have.");
    }
    if any(&["bitcoin", "crypto", "forex"]) && any(&["guaranteed", "double your", "risk-free", "risk free", "recorded you", "your webcam"]) {
        return Some("It talks about digital money in a way that is a very common trick. Do not pay or reply.");
    }
    if any(&["lottery", "you have won", "inheritance", "next of kin", "unclaimed funds"]) && any(&["claim", "transfer", "fee", "bank"]) {
        return Some("It promises money you were not expecting. That is a very common trick.");
    }
    None
}

/// Whether the words on this site are likely to be private, such as a bank or
/// email. The AI must ask before it reads one of these.
pub fn is_private_site(host: &str) -> bool {
    const PARTS: &[&str] = &[
        "bank", "banking", "onlinebanking", "ibank", "mail", "email", "webmail", "login", "signin", "logon", "auth", "account", "accounts",
        "secure", "pay", "checkout", "wallet", "my", "patient", "portal", "outlook", "messages", "messenger", "whatsapp",
    ];
    const SITES: &[&str] = &[
        "barclays", "hsbc", "natwest", "lloydsbank", "halifax", "santander", "nationwide", "monzo", "starlingbank", "tsb", "rbs",
        "firstdirect", "revolut", "virginmoney", "metrobank", "paypal", "barclaycard", "americanexpress", "co-operativebank",
        "patientaccess", "facebook", "btinternet",
    ];
    let host = host.to_lowercase();
    let host = host.split(':').next().unwrap_or_default();
    host.split('.').any(|label| PARTS.contains(&label) || SITES.contains(&label) || label.split('-').any(|p| PARTS.contains(&p)) || label.ends_with("bank"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_names_are_noticed_and_real_ones_are_not() {
        for bad in ["barclays-secure.com", "paypa1.com", "login.natwest.com.example.net", "rnicrosoft.com", "192.168.4.4", "xn--pple-43d.com", "hmrc-refund.co.uk", "mybarclaysonline.info"] {
            assert!(site_warning(bad).is_some(), "{bad}");
        }
        for good in ["www.barclays.co.uk", "online.hsbc.co.uk", "www.gov.uk", "hmrc.gov.uk", "bbc.co.uk", "s3.amazonaws.com", "111.nhs.uk", "example.com", "www.rhs.org.uk"] {
            assert!(site_warning(good).is_none(), "{good}");
        }
    }

    #[test]
    fn frightening_pages_are_noticed() {
        assert!(words_warning("WARNING! Your computer is infected. Call Windows Support now on 0800 000").is_some());
        assert!(words_warning("Pay the fine today with a gift card").is_some());
        assert!(words_warning("How to grow tomatoes. Call into your garden centre for a gift card.").is_none());
        assert!(words_warning("Weather today: sunny").is_none());
    }

    #[test]
    fn copied_senders_and_tricks_in_messages_are_noticed() {
        assert!(name_warning("PayPal Service", "odd.example").is_some());
        assert!(name_warning("Royal Mail Delivery", "parcel.example").is_some());
        assert!(name_warning("PayPal", "mail.paypal.co.uk").is_none());
        assert!(name_warning("Ann Lee", "example.com").is_none());
        assert!(message_warning("URGENT: your account will be closed. Click here to confirm your password").is_some());
        assert!(message_warning("Hi Mum, I dropped my phone, this is my new number").is_some());
        assert!(message_warning("Shall we have lunch on Sunday? Your parcel came.").is_none());
    }

    #[test]
    fn banks_and_email_are_private() {
        for private in ["mail.google.com", "email.bt.com", "www.barclays.co.uk", "online-banking.example.com", "my.account.gov.uk", "outlook.live.com"] {
            assert!(is_private_site(private), "{private}");
        }
        for open in ["www.bbc.co.uk", "www.nhs.uk", "en.wikipedia.org", "www.gov.uk"] {
            assert!(!is_private_site(open), "{open}");
        }
    }
}
