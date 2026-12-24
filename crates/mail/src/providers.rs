//! Works out where a mailbox is from its address, so nobody has to know.

use crate::{
    account::{Company, Safety, Server, Trouble},
    door,
};
use std::time::Duration;

/// How the user proves who they are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum How {
    /// Their ordinary email password.
    Password,
    /// A separate password made for programs, on the page given.
    AppPassword { page: &'static str, steps: &'static [&'static str] },
    /// The company's own page. Some also allow an app password.
    Page { company: Company, or_app_password: bool },
    /// Can't be used in another program, and why.
    Never(&'static str),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Found {
    pub name: String,
    pub how: How,
    pub incoming: Server,
    pub outgoing: Server,
}

struct Known {
    name: &'static str,
    /// Whole domains, or a start such as "hotmail." for every country.
    domains: &'static [&'static str],
    incoming: (&'static str, u16),
    outgoing: (&'static str, u16),
    how: How,
}

pub const GOOGLE_STEPS: &[&str] = &[
    "Press the button below and sign in to Google.",
    "If Google says it is not available, turn on 2-Step Verification for your account first.",
    "Type Companion as the name, then press Create.",
    "Google shows 16 letters. Copy them, come back here and press Paste.",
];
const YAHOO_STEPS: &[&str] = &[
    "Press the button below and sign in to Yahoo.",
    "Look for App password, and press Generate.",
    "Type Companion as the name.",
    "Yahoo shows 16 letters. Copy them, come back here and press Paste.",
];
const AOL_STEPS: &[&str] = &[
    "Press the button below and sign in to AOL.",
    "Look for App password, and press Generate.",
    "Type Companion as the name.",
    "AOL shows 16 letters. Copy them, come back here and press Paste.",
];
const APPLE_STEPS: &[&str] = &[
    "Press the button below and sign in to Apple.",
    "Choose App-Specific Passwords, then add one called Companion.",
    "Copy the password Apple shows, come back here and press Paste.",
];
const VIRGIN_STEPS: &[&str] = &[
    "Press the button below and sign in to My Virgin Media.",
    "Choose Account settings, then Account details.",
    "Beside the Virgin Media Mail app password, press Manage and make a new one.",
    "Copy it, come back here and press Paste.",
];

/// Checked in December 2026 against each company's own help pages where they
/// have one. Everybody else is looked up.
const KNOWN: &[Known] = &[
    Known {
        name: "BT",
        domains: &["btinternet.com", "btopenworld.com", "talk21.com"],
        incoming: ("mail.btinternet.com", 993),
        outgoing: ("mail.btinternet.com", 465),
        how: How::Password,
    },
    Known {
        name: "Gmail",
        domains: &["gmail.com", "googlemail.com"],
        incoming: ("imap.gmail.com", 993),
        outgoing: ("smtp.gmail.com", 465),
        how: How::Page { company: Company::Google, or_app_password: true },
    },
    Known {
        name: "Outlook",
        domains: &["outlook.", "hotmail.", "live.", "msn.com", "passport.com"],
        incoming: ("outlook.office365.com", 993),
        outgoing: ("smtp-mail.outlook.com", 587),
        how: How::Page { company: Company::Microsoft, or_app_password: false },
    },
    Known {
        name: "Yahoo",
        domains: &["yahoo.", "ymail.com", "rocketmail.com", "myyahoo.com"],
        incoming: ("imap.mail.yahoo.com", 993),
        outgoing: ("smtp.mail.yahoo.com", 465),
        how: How::AppPassword { page: "https://login.yahoo.com/account/security", steps: YAHOO_STEPS },
    },
    Known {
        name: "AOL",
        domains: &["aol.", "aim.com"],
        incoming: ("imap.aol.com", 993),
        outgoing: ("smtp.aol.com", 465),
        how: How::AppPassword { page: "https://login.aol.com/account/security", steps: AOL_STEPS },
    },
    Known {
        name: "Sky",
        domains: &["sky.com"],
        incoming: ("imap.tools.sky.com", 993),
        outgoing: ("smtp.tools.sky.com", 465),
        how: How::Password,
    },
    Known {
        name: "Virgin Media",
        domains: &["virginmedia.com", "ntlworld.com", "blueyonder.co.uk", "virgin.net"],
        incoming: ("imap.virginmedia.com", 993),
        outgoing: ("smtp.virginmedia.com", 465),
        how: How::AppPassword { page: "https://www.virginmedia.com/my-virgin-media", steps: VIRGIN_STEPS },
    },
    Known {
        name: "TalkTalk",
        domains: &["talktalk.net", "tiscali.co.uk", "lineone.net"],
        incoming: ("mail.talktalk.net", 993),
        outgoing: ("smtp.talktalk.net", 587),
        how: How::Password,
    },
    Known {
        name: "iCloud",
        domains: &["icloud.com", "me.com", "mac.com"],
        incoming: ("imap.mail.me.com", 993),
        outgoing: ("smtp.mail.me.com", 587),
        how: How::AppPassword { page: "https://account.apple.com", steps: APPLE_STEPS },
    },
    Known {
        name: "Proton Mail",
        domains: &["proton.me", "protonmail.com", "pm.me"],
        incoming: ("", 993),
        outgoing: ("", 465),
        how: How::Never("Proton Mail locks its email so that only its own programs can open it. You can still read it on its website."),
    },
    Known {
        name: "Tuta",
        domains: &["tuta.com", "tutanota.com", "tutamail.com", "tuta.io", "keemail.me"],
        incoming: ("", 993),
        outgoing: ("", 465),
        how: How::Never("Tuta locks its email so that only its own programs can open it. You can still read it on its website."),
    },
];

pub fn domain(address: &str) -> Option<&str> {
    let (name, domain) = address.trim().rsplit_once('@')?;
    let fine = !name.is_empty()
        && !name.contains(|c: char| c.is_whitespace() || c.is_control() || "<>,;\"".contains(c))
        && domain.contains('.')
        && domain.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    fine.then_some(domain)
}

fn server(host: &str, port: u16, user: &str) -> Server {
    let safety = if matches!(port, 587 | 143 | 25) { Safety::Upgraded } else { Safety::Always };
    Server { host: host.into(), port, safety, user: user.into() }
}

fn found(known: &Known, address: &str) -> Found {
    // Apple wants only the name for reading, and the whole address for sending.
    let user = if known.name == "iCloud" { address.split('@').next().unwrap_or_default() } else { address };
    Found {
        name: known.name.into(),
        how: known.how,
        incoming: server(known.incoming.0, known.incoming.1, user),
        outgoing: server(known.outgoing.0, known.outgoing.1, address),
    }
}

/// Companies that Companion knows by heart, with no need to ask anybody.
pub fn known(address: &str) -> Option<Found> {
    let domain = domain(address)?.to_lowercase();
    let matches = |known: &&Known| {
        known.domains.iter().any(|own| match own.strip_suffix('.') {
            // "yahoo." is yahoo.com and yahoo.co.uk, but not yahoo.example.com.
            Some(start) => domain.strip_prefix(start).and_then(|rest| rest.strip_prefix('.')).is_some_and(|end| {
                end.split('.').all(|part| part.len() <= 3) && end.split('.').count() <= 2
            }),
            None => domain == *own,
        })
    };
    KNOWN.iter().find(matches).map(|known| found(known, address.trim()))
}

/// The mailbox of an address with its own name, run by Google or Microsoft.
pub fn run_by(company: Company, address: &str) -> Found {
    let known = KNOWN.iter().find(|known| matches!(known.how, How::Page { company: own, .. } if own == company)).expect("both are listed");
    Found { name: domain(address).unwrap_or(known.name).into(), ..found(known, address.trim()) }
}

fn fetch(address: &str) -> Option<String> {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(3)
        .user_agent("desktop-assistant")
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .into();
    agent.get(address).call().ok()?.body_mut().with_config().limit(200_000).read_to_string().ok()
}

/// Reads the settings file that many email companies publish.
pub(crate) fn read_settings(text: &str, address: &str) -> Option<Found> {
    let page = roxmltree::Document::parse(text).ok()?;
    let provider = page.descendants().find(|node| node.has_tag_name("emailProvider"))?;
    let pick = |tag: &str, kind: &str| {
        let servers = provider.children().filter(|node| node.has_tag_name(tag) && node.attribute("type") == Some(kind));
        let mut found = Vec::new();
        for node in servers {
            let word = |name: &str| node.children().find(|child| child.has_tag_name(name)).and_then(|child| child.text()).map(str::trim);
            let signs: Vec<&str> = node.children().filter(|child| child.has_tag_name("authentication")).filter_map(|child| child.text()).map(str::trim).collect();
            let safety = match word("socketType") {
                Some("SSL") => Safety::Always,
                Some("STARTTLS") => Safety::Upgraded,
                // Without a private connection the password could be read on the way.
                _ => continue,
            };
            let (name, domain) = address.split_once('@')?;
            let user = word("username").unwrap_or("%EMAILADDRESS%");
            let user = user.replace("%EMAILADDRESS%", address).replace("%EMAILLOCALPART%", name).replace("%EMAILDOMAIN%", domain);
            let host = word("hostname").unwrap_or_default().replace("%EMAILDOMAIN%", domain);
            let good = host.contains('.') && host.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c));
            let (true, Some(port)) = (good, word("port").and_then(|port| port.parse().ok())) else { continue };
            let password = signs.contains(&"password-cleartext") || signs.is_empty();
            found.push((password, Server { host, port, safety, user }));
        }
        // A plain password over a private connection works everywhere.
        found.sort_by_key(|(password, server)| (!password, server.safety != Safety::Always));
        found.into_iter().next()
    };
    let (password, incoming) = pick("incomingServer", "imap")?;
    let (_, outgoing) = pick("outgoingServer", "smtp")?;
    let company = |end: &str| incoming.host == end || incoming.host.ends_with(&format!(".{end}"));
    if company("gmail.com") || company("googlemail.com") {
        return Some(run_by(Company::Google, address));
    }
    if company("office365.com") || company("outlook.com") {
        return Some(run_by(Company::Microsoft, address));
    }
    if !password {
        return None;
    }
    let name = provider.children().find(|node| node.has_tag_name("displayShortName")).and_then(|node| node.text()).map(str::trim);
    let name = name.filter(|name| !name.is_empty() && name.len() < 40).unwrap_or(domain(address)?);
    Some(Found { name: name.into(), how: How::Password, incoming, outgoing })
}

/// Asks the address's own company, then Mozilla's public list. Only the part
/// after the @ is ever sent.
pub fn look_up(address: &str) -> Result<Found, Trouble> {
    let address = address.trim();
    let domain = domain(address).ok_or_else(|| Trouble::Address(address.into()))?.to_lowercase();
    if let Some(found) = known(address) {
        return Ok(found);
    }
    let pages = [
        format!("https://autoconfig.{domain}/mail/config-v1.1.xml"),
        format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
        format!("https://autoconfig.thunderbird.net/v1.1/{domain}"),
    ];
    let asked: Vec<_> = pages.into_iter().map(|page| std::thread::spawn(move || fetch(&page))).collect();
    for answer in asked {
        if let Some(found) = answer.join().ok().flatten().and_then(|text| read_settings(&text, address)) {
            return Ok(found);
        }
    }
    // Most companies use one of these names.
    let tries: Vec<_> = ["imap", "mail"]
        .into_iter()
        .flat_map(|name| [(name, 993), (name, 143)])
        .map(|(name, port)| server(&format!("{name}.{domain}"), port, address))
        .map(|server| std::thread::spawn(move || door::greets(&server).then_some(server)))
        .collect();
    let incoming = tries.into_iter().filter_map(|wait| wait.join().ok().flatten()).next();
    let tries: Vec<_> = ["smtp", "mail"]
        .into_iter()
        .flat_map(|name| [(name, 465), (name, 587)])
        .map(|(name, port)| server(&format!("{name}.{domain}"), port, address))
        .map(|server| std::thread::spawn(move || door::greets(&server).then_some(server)))
        .collect();
    let outgoing = tries.into_iter().filter_map(|wait| wait.join().ok().flatten()).next();
    match (incoming, outgoing) {
        (Some(incoming), Some(outgoing)) => Ok(Found { name: domain, how: How::Password, incoming, outgoing }),
        _ => Err(Trouble::Other(String::new())),
    }
}

/// Tries every company's servers without signing in to any of them.
pub fn reachable() -> Vec<(&'static str, String, bool)> {
    let servers = KNOWN.iter().filter(|known| !known.incoming.0.is_empty()).flat_map(|known| [(known, known.incoming), (known, known.outgoing)]);
    let tries: Vec<_> = servers
        .map(|(known, (host, port))| {
            let server = server(host, port, "");
            (known.name, format!("{host}:{port}"), std::thread::spawn(move || door::greets(&server)))
        })
        .collect();
    tries.into_iter().map(|(name, place, wait)| (name, place, wait.join().unwrap_or(false))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_addresses_are_known() {
        for (address, name) in [
            ("jean@btinternet.com", "BT"),
            ("jean@Hotmail.co.uk", "Outlook"),
            ("jean@live.com", "Outlook"),
            ("jean@yahoo.co.uk", "Yahoo"),
            ("jean@googlemail.com", "Gmail"),
            ("jean@me.com", "iCloud"),
            ("jean@pm.me", "Proton Mail"),
        ] {
            assert_eq!(known(address).map(|found| found.name).as_deref(), Some(name), "{address}");
        }
        for other in ["jean@example.com", "jean@yahoo.example.com", "jean@livestock.com", "jean", "jean@", "a b@bt.com", "x@y..z"] {
            assert_eq!(known(other), None, "{other}");
        }
        assert_eq!(known("jean@icloud.com").unwrap().incoming.user, "jean");
        assert_eq!(known("jean@icloud.com").unwrap().outgoing.user, "jean@icloud.com");
    }

    const SETTINGS: &str = r#"<clientConfig version="1.1"><emailProvider id="example.org"><displayShortName>Village Net</displayShortName>
        <incomingServer type="pop3"><hostname>pop.example.org</hostname><port>995</port><socketType>SSL</socketType></incomingServer>
        <incomingServer type="imap"><hostname>open.example.org</hostname><port>143</port><socketType>plain</socketType><username>%EMAILADDRESS%</username></incomingServer>
        <incomingServer type="imap"><hostname>imap.%EMAILDOMAIN%</hostname><port>993</port><socketType>SSL</socketType><username>%EMAILLOCALPART%</username><authentication>password-cleartext</authentication></incomingServer>
        <outgoingServer type="smtp"><hostname>smtp.example.org</hostname><port>587</port><socketType>STARTTLS</socketType><username>%EMAILADDRESS%</username><authentication>password-cleartext</authentication></outgoingServer>
        </emailProvider></clientConfig>"#;

    #[test]
    fn published_settings_are_read_and_open_ones_refused() {
        let found = read_settings(SETTINGS, "jean@example.org").unwrap();
        assert_eq!((found.name.as_str(), found.incoming.host.as_str(), found.incoming.user.as_str()), ("Village Net", "imap.example.org", "jean"));
        assert_eq!((found.outgoing.port, found.outgoing.safety), (587, Safety::Upgraded));
        let open = SETTINGS.replace("SSL", "plain");
        assert_eq!(read_settings(&open, "jean@example.org"), None);
        assert_eq!(read_settings("<html>", "jean@example.org"), None);
        let google = SETTINGS.replace("imap.%EMAILDOMAIN%", "imap.gmail.com");
        assert!(matches!(read_settings(&google, "jean@example.org").unwrap().how, How::Page { company: Company::Google, .. }));
    }
}
