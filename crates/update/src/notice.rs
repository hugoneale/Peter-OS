//! The notice that says which version is newest. It is signed, so that nobody
//! else can put a program on this computer, even through the same website.

use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Who may sign, one key to a line. The secret halves are never kept with the code.
pub const KEYS: &str = match option_env!("COMPANION_TEST_UPDATE_KEY") {
    Some(key) => key,
    None => include_str!("../key.txt"),
};
/// Signed with the notice, so that a signature made for anything else is no use here.
const PURPOSE: &[u8] = b"Companion Desktop update\n";
/// No version is expected to come near this. It stops a disk being filled.
const MOST: u64 = 400_000_000;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// Three plain numbers, such as "0.18.0", and nothing else.
    pub fn read(text: &str) -> Option<Self> {
        let mut numbers = text.split('.').map(|part| part.parse::<u32>().ok().filter(|number| number.to_string() == part));
        let version = Self(numbers.next()??, numbers.next()??, numbers.next()??);
        numbers.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.to_string()
    }
}

impl TryFrom<String> for Version {
    type Error = &'static str;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::read(&text).ok_or("not a version")
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Notice {
    pub version: Version,
    /// Of the program for Windows.
    pub size: u64,
    pub sha256: String,
    /// What is new, in a few plain words for the user.
    #[serde(default)]
    pub news: String,
}

/// What is published: the notice as text, and the signature of exactly that text.
#[derive(Serialize, Deserialize)]
struct Signed {
    notice: String,
    signature: String,
}

fn message(notice: &str) -> Vec<u8> {
    [PURPOSE, notice.as_bytes()].concat()
}

pub fn sign(notice: &Notice, secret: &[u8]) -> Result<(String, String), String> {
    let pair = Ed25519KeyPair::from_seed_unchecked(secret).map_err(|_| "The secret key must be 32 bytes, written as 64 letters and numbers.")?;
    let text = serde_json::to_string(notice).map_err(|error| error.to_string())?;
    let signature = to_hex(pair.sign(&message(&text)).as_ref());
    let signed = serde_json::to_string_pretty(&Signed { notice: text, signature }).map_err(|error| error.to_string())?;
    Ok((signed, to_hex(pair.public_key().as_ref())))
}

/// The notice, if it was signed with one of `keys`. Nothing in it is looked at before that.
pub fn check(published: &[u8], keys: &str) -> Option<Notice> {
    let signed: Signed = serde_json::from_slice(published).ok()?;
    let (message, signature) = (message(&signed.notice), from_hex(&signed.signature)?);
    let known = keys.lines().filter_map(|key| from_hex(key.trim())).any(|key| UnparsedPublicKey::new(&ED25519, key).verify(&message, &signature).is_ok());
    if !known {
        return None;
    }
    let notice: Notice = serde_json::from_str(&signed.notice).ok()?;
    (notice.size > 0 && notice.size <= MOST && from_hex(&notice.sha256).is_some_and(|sum| sum.len() == 32)).then_some(notice)
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() || text.len() % 2 != 0 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice() -> Notice {
        Notice { version: Version(1, 2, 3), size: 5, sha256: "ab".repeat(32), news: "Bigger buttons".into() }
    }

    #[test]
    fn only_the_makers_can_sign() {
        let (published, key) = sign(&notice(), &[7; 32]).unwrap();
        let (_, other) = sign(&notice(), &[8; 32]).unwrap();
        assert_eq!(check(published.as_bytes(), &key), Some(notice()));
        assert_eq!(check(published.as_bytes(), &format!("{other}\r\n{key}\r\n")), Some(notice()), "a second key can take over from the first");
        assert_eq!(check(published.as_bytes(), &other), None);
        assert_eq!(check(published.as_bytes(), ""), None);
        assert_eq!(check(published.replace("1.2.3", "1.2.4").as_bytes(), &key), None, "changed after it was signed");
        assert_eq!(check(b"<html>", &key), None);
    }

    #[test]
    fn a_silly_size_is_refused_even_when_signed() {
        for size in [0, MOST + 1] {
            let (published, key) = sign(&Notice { size, ..notice() }, &[7; 32]).unwrap();
            assert_eq!(check(published.as_bytes(), &key), None);
        }
    }

    #[test]
    fn versions_are_three_plain_numbers_in_order() {
        assert!(Version::read("0.10.0") > Version::read("0.9.9"));
        for bad in ["1.2", "1.2.3.4", "v1.2.3", "1.2.3-a", "01.2.3", "1.2./..", "+1.2.3", ""] {
            assert_eq!(Version::read(bad), None, "{bad}");
        }
    }
}
