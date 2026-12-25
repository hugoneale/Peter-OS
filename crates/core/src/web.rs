//! Turns what somebody types into a web address that is safe to hand over.

/// Accepts a plain address such as "bbc.co.uk". Anything else becomes a search.
pub fn address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(site) = site(text) {
        return Some(site);
    }
    Some(format!("https://www.google.com/search?q={}", encode(text)))
}

fn site(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .unwrap_or(&lower);
    let host = rest.split(['/', '?', '#']).next()?;
    let labels: Vec<&str> = host.split('.').collect();
    let good = |l: &&str| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let ends_in_letters = labels.last()?.bytes().all(|b| b.is_ascii_alphabetic());
    if labels.len() < 2 || !labels.iter().all(good) || !ends_in_letters || labels.last()?.len() < 2 {
        return None;
    }
    let path = &text[text.len() - (rest.len() - host.len())..];
    // Always the secure version, and nothing that could escape a command line.
    path.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/-._~?#&=+%:@!,;()".contains(&b))
        .then(|| format!("https://{host}{path}"))
}

pub(crate) fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_searches() {
        let is = |text: &str, expected: &str| assert_eq!(address(text).unwrap(), expected);
        is("bbc.co.uk", "https://bbc.co.uk");
        is("http://Example.com/News?a=B", "https://example.com/News?a=B");
        is("washing machine & dryer", "https://www.google.com/search?q=washing+machine+%26+dryer");
        is("file:///c:/x", "https://www.google.com/search?q=file%3A%2F%2F%2Fc%3A%2Fx");
        is("bbc.co.uk\" --evil", "https://www.google.com/search?q=bbc.co.uk%22+--evil");
        is("user@evil.com", "https://www.google.com/search?q=user%40evil.com");
        is("12.50", "https://www.google.com/search?q=12.50");
        assert_eq!(address("  "), None);
    }
}
