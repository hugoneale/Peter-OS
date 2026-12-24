//! "Is this a scam?", worked out on this computer with plain rules. It can only
//! ever say what it noticed. It must never say that something is safe.

use crate::{browse::host, safety};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum How {
    #[default]
    Text,
    Email,
    Website,
    Call,
    Visit,
    Letter,
}

impl How {
    pub const ALL: [Self; 6] = [Self::Text, Self::Email, Self::Website, Self::Call, Self::Visit, Self::Letter];

    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "A text message",
            Self::Email => "An email",
            Self::Website => "A website",
            Self::Call => "A phone call",
            Self::Visit => "Somebody at the door",
            Self::Letter => "A letter",
        }
    }

    /// What to do next, whatever the words say.
    pub fn advice(self) -> &'static [&'static str] {
        match self {
            Self::Text => &["Do not press the link or reply.", "Send the message on to 7726. It is free, and tells your phone company.", "Then delete it."],
            Self::Email => &["Do not press its links or open its files.", "Send the email on to report@phishing.gov.uk.", "Then delete it."],
            Self::Website => &["Close the page. Do not type anything into it.", "If you need the company, use the address on a bill or on your card."],
            Self::Call => &["Hang up. It is not rude, and a real caller will understand.", "Use a different phone, or wait a few minutes, before you ring anybody back.", "Ring the company on the number on your card or a bill. For your bank you can ring 159."],
            Self::Visit => &["You do not have to open the door. Keep the chain on.", "Ask them to come back when somebody is with you.", "Never pay on the doorstep. If you feel unsafe, ring 999."],
            Self::Letter => &["Do not send money or ring the number in the letter.", "Find the company's number on an old bill, and ask if they wrote to you."],
        }
    }
}

/// Things that make it urgent to act.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Done {
    Paid,
    Details,
    Computer,
}

impl Done {
    pub const ALL: [Self; 3] = [Self::Paid, Self::Details, Self::Computer];

    pub fn name(self) -> &'static str {
        match self {
            Self::Paid => "I have paid them",
            Self::Details => "I gave them my details, a password or a code",
            Self::Computer => "I let them into my computer",
        }
    }

    pub fn advice(self) -> &'static [&'static str] {
        match self {
            Self::Paid => &["Ring your bank now, on the number on your card, or on 159. The sooner you ring, the better the chance of getting it back.", "Say that you have been the victim of a scam.", "Then report it to Report Fraud on 0300 123 2040. In Scotland, ring the police on 101."],
            Self::Details => &["Ring your bank now, on the number on your card, or on 159, if it was about your bank or card.", "Change that password, and change it anywhere else you use the same one.", "Then report it to Report Fraud on 0300 123 2040. In Scotland, ring the police on 101."],
            Self::Computer => &["Turn this computer off now.", "From a telephone, ring your bank on the number on your card, or on 159.", "Ask somebody you trust to look at the computer before you use it for money again."],
        }
    }
}

/// Every sign in what was typed or copied, the most serious first.
pub fn signs(text: &str) -> Vec<String> {
    let low = text.to_lowercase().replace('’', "'");
    let any = |list: &[&str]| list.iter().any(|phrase| low.contains(phrase));
    let mut signs = Vec::new();
    // Each needs one from every list. The lists are kept plain on purpose.
    let rules: [(&[&[&str]], &str); 13] = [
        (&[&["safe account", "secure account", "move your money", "move the money", "protect your money", "transfer your money"]], "It wants you to move your money. No bank or police officer ever asks for that."),
        (&[&["gift card", "itunes", "steam card", "voucher code", "google play card"]], "It talks about gift cards. No real company or government is paid that way."),
        (&[&["anydesk", "teamviewer", "ultraviewer", "remote access", "control of my computer", "control of your computer", "into my computer", "into your computer"]], "It wants somebody to control your computer. Never allow that because of a call or a message."),
        (&[&["code", "passcode", "one-time", "pin"], &["send me", "read out", "read me", "tell me", "tell them", "give me", "give them", "asked for", "asked me for", "share"]], "It asks for a code or a PIN. Those are only for you, and nobody real will ask."),
        (&[&["new number", "dropped my phone", "lost my phone", "broken phone", "phone broke"], &["mum", "dad", "gran", "nan", "grandad", "grandma"]], "People pretend to be family with a new number. Ring them on the number you already have."),
        (&[&["don't tell", "do not tell", "keep this secret", "keep it secret", "between us", "don't speak to", "do not speak to"]], "It asks you to keep it secret. People who want to steal from you say that. Please tell somebody."),
        (&[&["parcel", "package", "delivery", "royal mail", "evri", "dpd"], &["fee", "pay", "unpaid", "reschedule", "redeliver", "shipping charge"]], "It wants a small payment for a parcel. That is one of the most common tricks, and is used to get your card number."),
        (&[&["winter fuel", "cost of living", "council tax", "energy rebate", "hmrc", "tax refund", "dwp", "tv licen", "dvla", "vehicle tax"], &["link", "apply", "claim", "refund", "http", "bank details", "card details", "suspended", "overdue"]], "It says it is about government money or a licence. They write by post, and do not ask for bank details in a message."),
        (&[&["arrest", "warrant", "court", "police", "legal action", "prosecut", "bailiff"], &["pay", "fine", "fee", "money", "immediately", "today", "press 1"]], "It tries to frighten you with the police or a court. Real ones never ask to be paid over the telephone or by message."),
        (&[&["bitcoin", "crypto", "forex", "investment", "invest", "trading"], &["guarantee", "double", "risk-free", "risk free", "high return", "profit", "limited", "expert"]], "It promises money from an investment. If it sounds too good, it is. Look the firm up at fca.org.uk first."),
        (&[&["you have won", "you've won", "lottery", "prize", "inheritance", "next of kin", "unclaimed"]], "It promises money or a prize that you did not expect."),
        (&[&["virus", "infected", "hacked", "your computer", "your broadband", "your internet"], &["call", "ring", "phone", "microsoft", "cut off", "disconnect", "problem"]], "It says something is wrong with your computer or internet. Real companies do not ring or write to tell you that."),
        (&[&["roof", "driveway", "tarmac", "gutter", "tiles", "trees"], &["cash", "today", "deposit", "in the area", "noticed", "knocked", "next door"]], "People who call to say your home needs work today often do bad work, or none. Get two other prices first."),
    ];
    for (lists, sign) in rules {
        if lists.iter().all(|list| any(list)) {
            signs.push(sign.to_owned());
        }
    }
    let mut links = 0;
    for word in text.split_whitespace() {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '/').to_lowercase();
        let ends = [".com", ".uk", ".org", ".net", ".info", ".top", ".xyz", ".shop", ".online", ".site", ".live", ".link", ".ly", ".co", ".me", ".app", ".vip", ".cc", ".gd", ".ru", ".click", ".icu"];
        let site = word.split_once("://").map_or(word.as_str(), |(_, rest)| rest).split(['/', '?']).next().unwrap_or_default().to_owned();
        if site.contains('@') || !(word.contains("://") || ends.iter().any(|end| site.ends_with(end))) {
            continue;
        }
        links += 1;
        if ["bit.ly", "tinyurl.com", "t.co", "is.gd", "cutt.ly", "rb.gy", "shorturl.at", "ow.ly", "goo.gl"].contains(&site.as_str()) {
            signs.push(format!("The link, {site}, hides where it really goes."));
        } else if let Some(why) = host(&format!("https://{site}/")).and_then(safety::site_warning) {
            signs.push(format!("It has a link to {site}. {why}"));
        }
    }
    let hurry = any(&["within 24 hours", "immediately", "urgent", "final notice", "will be suspended", "will be closed", "has been suspended", "has been locked", "act now", "right away", "last chance", "expires today", "straight away", "today only"]);
    if hurry {
        signs.push("It tells you to hurry. That is to stop you thinking, or asking somebody.".into());
    }
    if any(&["verify your", "confirm your", "update your payment", "update your bank", "your password", "card details", "card number", "security code", "bank details", "sort code"]) {
        signs.push("It asks for your private details.".into());
    }
    if links > 0 && signs.is_empty() {
        signs.push("It has a link in it. Even if the rest looks right, do not press it. Go to the company's website yourself.".into());
    }
    let mut seen = std::collections::HashSet::new();
    signs.retain(|sign| seen.insert(sign.clone()));
    signs.truncate(5);
    signs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_tricks_are_noticed() {
        for (text, part) in [
            ("Royal Mail: your parcel is held. Pay the £1.45 fee at https://royalmail-redelivery.top/pay", "parcel"),
            ("Hi mum I dropped my phone this is my new number, can you send me £400", "family"),
            ("A man from the bank's fraud team rang and said to transfer your money to a safe account", "move your money"),
            ("They rang and asked me for the code that came on my phone", "code"),
            ("You are owed a Winter Fuel payment. Apply here http://gov-winter.xyz", "government"),
            ("HMRC: there is a warrant for your arrest. Pay immediately", "court"),
            ("He knocked and said my roof tiles are loose, he wants cash today", "home needs work"),
            ("Your account has been locked, see bit.ly/3x", "hides"),
            ("Microsoft rang about a virus", "wrong with your computer"),
            ("Don’t tell the bank why you want the cash", "secret"),
        ] {
            let found = signs(text);
            assert!(found.iter().any(|sign| sign.contains(part)), "{text}: {found:?}");
        }
    }

    #[test]
    fn ordinary_messages_are_left_alone() {
        for text in ["Hi Gran, are you free for lunch on Sunday? Love Tom", "Your appointment at the surgery is on Monday at 10.30.", "Thanks for the lovely card. See you at the club", "The gardener is coming on Tuesday."] {
            assert_eq!(signs(text), Vec::<String>::new(), "{text}");
        }
        assert_eq!(signs("See www.bbc.co.uk/weather").len(), 1);
    }
}
