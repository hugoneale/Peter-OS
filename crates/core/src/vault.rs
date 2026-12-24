//! Keeps private records encrypted. A random key does the encrypting. With a PIN,
//! that key is itself locked, once with the PIN and once with a recovery code, so
//! a forgotten PIN never loses anything. Without a PIN the key sits beside the
//! records, and the computer's own sign-in is the only protection.
//!
//! A short PIN stops other people who use this computer. It cannot stop an expert
//! who has copied the files and has days to try every number.

use crate::storage::{Loaded, Store};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{Engine, engine::general_purpose::STANDARD};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

type Key = [u8; 32];

#[derive(Serialize, Deserialize, Clone, Default)]
struct Sealed {
    nonce: String,
    data: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Locked {
    salt: String,
    key: Sealed,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct Saved {
    /// Only present when there is no PIN.
    key: Option<String>,
    pin: Option<Locked>,
    recovery: Option<Locked>,
    wrong: u32,
    wait_until: Option<DateTime<Utc>>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Unlock {
    Open,
    Wrong,
    /// Too many tries. The number of minutes to wait.
    Wait(i64),
}

pub struct Vault {
    store: Store,
    saved: Saved,
    key: Option<Key>,
}

const FILE: &str = "vault";
/// No letters or numbers that look alike.
const CLEAR: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| io::Error::other("no random numbers"))?;
    Ok(bytes)
}

fn seal(key: &Key, purpose: &str, data: &[u8]) -> io::Result<Sealed> {
    let nonce = random::<24>()?;
    let payload = Payload { msg: data, aad: purpose.as_bytes() };
    let data = XChaCha20Poly1305::new(key.into())
        .encrypt(XNonce::from_slice(&nonce), payload)
        .map_err(|_| io::Error::other("could not encrypt"))?;
    Ok(Sealed { nonce: STANDARD.encode(nonce), data: STANDARD.encode(data) })
}

fn unseal(key: &Key, purpose: &str, sealed: &Sealed) -> Option<Vec<u8>> {
    let nonce: [u8; 24] = STANDARD.decode(&sealed.nonce).ok()?.try_into().ok()?;
    let data = STANDARD.decode(&sealed.data).ok()?;
    XChaCha20Poly1305::new(key.into())
        .decrypt(XNonce::from_slice(&nonce), Payload { msg: &data, aad: purpose.as_bytes() })
        .ok()
}

/// Slow on purpose, so guessing takes a long time.
fn stretch(secret: &str, salt: &[u8]) -> Option<Key> {
    let mut key = [0; 32];
    let params = Params::new(64 * 1024, 3, 1, Some(32)).ok()?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(secret.as_bytes(), salt, &mut key).ok()?;
    Some(key)
}

fn lock_key(key: &Key, secret: &str) -> io::Result<Locked> {
    let salt = random::<16>()?;
    let outer = stretch(secret, &salt).ok_or_else(|| io::Error::other("could not lock"))?;
    Ok(Locked { salt: STANDARD.encode(salt), key: seal(&outer, FILE, key)? })
}

fn unlock_key(locked: &Locked, secret: &str) -> Option<Key> {
    let outer = stretch(secret, &STANDARD.decode(&locked.salt).ok()?)?;
    unseal(&outer, FILE, &locked.key)?.try_into().ok()
}

fn tidy_code(code: &str) -> String {
    code.to_uppercase().chars().filter(char::is_ascii_alphanumeric).collect()
}

impl Vault {
    pub fn open(folder: &Path) -> Self {
        let store = Store::new(folder);
        let (mut saved, _) = store.load::<Saved>(FILE);
        if saved.key.is_none() && saved.pin.is_none() {
            saved.key = random::<32>().ok().map(|key| STANDARD.encode(key));
            let mut vault = Self { store, saved, key: None };
            // Without a saved key nothing could be read back, so none is used.
            if vault.write().is_err() {
                vault.saved.key = None;
            }
            vault.lock();
            return vault;
        }
        let mut vault = Self { store, saved, key: None };
        vault.lock();
        vault
    }

    fn write(&self) -> io::Result<()> {
        self.store.save(FILE, &self.saved)?;
        #[cfg(unix)]
        for name in ["vault.json", "vault.backup.json"] {
            use std::os::unix::fs::PermissionsExt;
            let path = self.store.dir().join(name);
            if path.exists() {
                fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
            }
        }
        Ok(())
    }

    pub fn has_pin(&self) -> bool {
        self.saved.pin.is_some()
    }

    pub fn is_locked(&self) -> bool {
        self.key.is_none()
    }

    /// Forgets the key. Without a PIN it is simply read back again.
    pub fn lock(&mut self) {
        let plain = self.saved.key.as_ref().and_then(|key| STANDARD.decode(key).ok()?.try_into().ok());
        self.key = plain;
    }

    pub fn is_good_pin(pin: &str) -> Result<(), &'static str> {
        let digits = pin.as_bytes();
        if !(4..=8).contains(&digits.len()) || !digits.iter().all(u8::is_ascii_digit) {
            return Err("Please use between 4 and 8 numbers.");
        }
        let step = |by: i16| digits.windows(2).all(|pair| i16::from(pair[1]) - i16::from(pair[0]) == by);
        if step(0) || step(1) || step(-1) {
            return Err("That one is too easy to guess, like 1234 or 0000. Please choose another.");
        }
        Ok(())
    }

    /// Sets or changes the PIN. Returns the recovery code, which is shown once.
    pub fn set_pin(&mut self, pin: &str) -> io::Result<String> {
        let key = self.key.ok_or(io::ErrorKind::PermissionDenied)?;
        let letters: String = random::<20>()?.iter().map(|b| char::from(CLEAR[usize::from(b % 32)])).collect();
        let before = self.saved.clone();
        self.saved = Saved { pin: Some(lock_key(&key, pin)?), recovery: Some(lock_key(&key, &letters)?), ..Saved::default() };
        // Twice, so the unlocked key is not left behind in the backup copy.
        if let Err(error) = self.write().and_then(|()| self.write()) {
            self.saved = before;
            let _ = self.write();
            return Err(error);
        }
        let parts: Vec<&str> = [0, 4, 8, 12, 16].iter().map(|at| &letters[*at..at + 4]).collect();
        Ok(parts.join("-"))
    }

    pub fn remove_pin(&mut self) -> io::Result<()> {
        let key = self.key.ok_or(io::ErrorKind::PermissionDenied)?;
        self.saved = Saved { key: Some(STANDARD.encode(key)), ..Saved::default() };
        self.write()
    }

    pub fn unlock(&mut self, pin: &str) -> Unlock {
        let found = self.saved.pin.clone();
        self.attempt(found, pin)
    }

    pub fn recover(&mut self, code: &str) -> Unlock {
        let found = self.saved.recovery.clone();
        self.attempt(found, &tidy_code(code))
    }

    fn attempt(&mut self, locked: Option<Locked>, secret: &str) -> Unlock {
        let now = Utc::now();
        if let Some(until) = self.saved.wait_until.filter(|until| *until > now) {
            // A clock that has jumped must not lock anybody out for long.
            let minutes = (until - now).num_minutes() + 1;
            if minutes <= 61 {
                return Unlock::Wait(minutes);
            }
        }
        if let Some(key) = locked.and_then(|locked| unlock_key(&locked, secret)) {
            self.key = Some(key);
            if self.saved.wrong > 0 {
                self.saved.wrong = 0;
                self.saved.wait_until = None;
                let _ = self.write();
            }
            return Unlock::Open;
        }
        self.saved.wrong += 1;
        let minutes = match self.saved.wrong {
            0..5 => 0,
            5..8 => 1,
            8..12 => 10,
            _ => 60,
        };
        self.saved.wait_until = (minutes > 0).then(|| now + TimeDelta::minutes(minutes));
        let _ = self.write();
        if minutes > 0 { Unlock::Wait(minutes) } else { Unlock::Wrong }
    }

    pub fn save<T: Serialize>(&self, name: &str, value: &T) -> io::Result<()> {
        let key = self.key.ok_or(io::ErrorKind::PermissionDenied)?;
        self.store.save(&format!("{name}-locked"), &seal(&key, name, &serde_json::to_vec(value)?)?)
    }

    /// A folder of encrypted things that could be fetched again, such as emails.
    /// Holding one is enough to open what is in it, so it is dropped on locking.
    pub fn drawer(&self, name: &str) -> Option<Drawer> {
        Some(Drawer { folder: self.store.dir().join("kept").join(hidden(&self.key?, name)), key: self.key? })
    }

    /// Everything of this name, whether or not it could still be read.
    pub fn empty_drawer(&self, name: &str) {
        if let Some(drawer) = self.drawer(name) {
            let _ = fs::remove_dir_all(drawer.folder);
        }
    }

    /// `None` while locked.
    pub fn load<T: DeserializeOwned + Serialize + Default>(&self, name: &str) -> Option<(T, Loaded)> {
        let key = self.key?;
        let file = |kind: &str| self.store.dir().join(format!("{name}-locked{kind}.json"));
        let read = |kind: &str| -> Option<T> {
            let sealed = serde_json::from_slice(&fs::read(file(kind)).ok()?).ok()?;
            serde_json::from_slice(&unseal(&key, name, &sealed)?).ok()
        };
        if !file("").exists() && !file(".backup").exists() {
            return Some(self.take_in(name));
        }
        if let Some(value) = read("") {
            return Some((value, Loaded::Normal));
        }
        // Keep the damaged file so nothing is silently thrown away.
        if file("").exists() {
            let _ = fs::rename(file(""), file(".damaged"));
        }
        Some(match read(".backup") {
            Some(value) => (value, Loaded::FromBackup),
            None => {
                let _ = fs::rename(file(".backup"), file(".damaged-backup"));
                (T::default(), Loaded::Damaged)
            }
        })
    }

    /// Records from before there was a vault are encrypted, checked, and only
    /// then is the readable copy removed.
    fn take_in<T: DeserializeOwned + Serialize + Default>(&self, name: &str) -> (T, Loaded) {
        let (value, state) = self.store.load::<T>(name);
        if matches!(state, Loaded::Normal | Loaded::FromBackup) && self.save(name, &value).is_ok() {
            let sealed = self.store.load::<Sealed>(&format!("{name}-locked")).0;
            if self.key.and_then(|key| unseal(&key, name, &sealed)).is_some() {
                for kind in ["", ".backup"] {
                    let _ = fs::remove_file(self.store.dir().join(format!("{name}{kind}.json")));
                }
            }
        }
        (value, state)
    }
}

/// File names must not give away whose emails they are.
fn hidden(key: &Key, name: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(key);
    hash.update(name.as_bytes());
    hash.finalize()[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Not backed up, and emptied from the oldest when it grows too large.
#[derive(Clone)]
pub struct Drawer {
    folder: PathBuf,
    key: Key,
}

impl Drawer {
    /// One that doesn't need the PIN, for things worked out from files that
    /// anybody at this computer could open anyway.
    pub fn with(folder: PathBuf, key: [u8; 32]) -> Self {
        Self { folder, key }
    }

    pub fn new_key() -> io::Result<[u8; 32]> {
        random()
    }

    pub fn put(&self, name: &str, data: &[u8]) -> io::Result<()> {
        let nonce = random::<24>()?;
        let sealed = XChaCha20Poly1305::new((&self.key).into())
            .encrypt(XNonce::from_slice(&nonce), Payload { msg: data, aad: name.as_bytes() })
            .map_err(|_| io::Error::other("could not encrypt"))?;
        fs::create_dir_all(&self.folder)?;
        let file = self.folder.join(hidden(&self.key, name));
        // Written beside it first, so a half-written one is never read.
        let part = file.with_extension(format!("{:02x}", nonce[0]));
        fs::write(&part, [&nonce[..], &sealed].concat())?;
        fs::rename(part, file)
    }

    pub fn get(&self, name: &str) -> Option<Vec<u8>> {
        let bytes = fs::read(self.folder.join(hidden(&self.key, name))).ok()?;
        let (nonce, sealed) = bytes.split_at_checked(24)?;
        XChaCha20Poly1305::new((&self.key).into()).decrypt(XNonce::from_slice(nonce), Payload { msg: sealed, aad: name.as_bytes() }).ok()
    }

    pub fn has(&self, name: &str) -> bool {
        self.folder.join(hidden(&self.key, name)).exists()
    }

    pub fn remove(&self, name: &str) {
        let _ = fs::remove_file(self.folder.join(hidden(&self.key, name)));
    }

    /// Takes out the oldest until it is no larger than this.
    pub fn tidy(&self, most: u64) {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let mut files: Vec<_> = files.filter_map(|file| file.metadata().ok().and_then(|about| Some((about.modified().ok()?, about.len(), file.path())))).collect();
        files.sort();
        let mut size: u64 = files.iter().map(|file| file.1).sum();
        for (_, length, path) in files {
            if size <= most {
                break;
            }
            let _ = fs::remove_file(path);
            size -= length;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_are_unreadable_without_the_pin_or_the_recovery_code() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path());
        let secret = vec!["Pension".to_owned()];
        vault.save("money", &secret).unwrap();
        let code = vault.set_pin("2580").unwrap();
        vault.save("money", &secret).unwrap();
        for file in fs::read_dir(dir.path()).unwrap() {
            let text = fs::read_to_string(file.unwrap().path()).unwrap();
            assert!(!text.contains("Pension") && !text.contains("2580") && !text.contains(&code));
        }
        assert!(!fs::read_to_string(dir.path().join("vault.backup.json")).unwrap().contains("\"key\": \""));

        let mut vault = Vault::open(dir.path());
        assert!(vault.is_locked() && vault.load::<Vec<String>>("money").is_none() && vault.save("money", &secret).is_err());
        assert_eq!(vault.unlock("1111"), Unlock::Wrong);
        assert_eq!(vault.unlock("2580"), Unlock::Open);
        assert_eq!(vault.load::<Vec<String>>("money"), Some((secret.clone(), Loaded::Normal)));
        vault.lock();
        assert_eq!(vault.recover(&code.to_lowercase().replace('-', " ")), Unlock::Open);
        vault.remove_pin().unwrap();
        assert_eq!(Vault::open(dir.path()).load::<Vec<String>>("money").unwrap().0, secret);
    }

    #[test]
    fn a_drawer_keeps_things_unreadable_and_small() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path());
        let drawer = vault.drawer("jean@example.com").unwrap();
        drawer.put("letter", b"Dear Jean").unwrap();
        assert_eq!(drawer.get("letter").unwrap(), b"Dear Jean");
        assert!(drawer.get("other").is_none() && !drawer.has("other"));
        for file in fs::read_dir(&drawer.folder).unwrap().flatten() {
            assert!(!String::from_utf8_lossy(&fs::read(file.path()).unwrap()).contains("Jean") && !file.path().to_string_lossy().contains("letter"));
        }
        drawer.put("new", &[0; 5000]).unwrap();
        drawer.tidy(5060);
        assert!(!drawer.has("letter") && drawer.has("new"));
        vault.empty_drawer("jean@example.com");
        assert!(!drawer.has("new"));
        vault.set_pin("2580").unwrap();
        vault.lock();
        assert!(vault.drawer("jean@example.com").is_none());
    }

    #[test]
    fn guessing_is_slowed_down() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path());
        vault.set_pin("2580").unwrap();
        vault.lock();
        let tries: Vec<_> = (0..5).map(|_| vault.unlock("9999")).collect();
        assert_eq!(tries[4], Unlock::Wait(1));
        // Starting the program again does not reset the wait.
        assert!(matches!(Vault::open(dir.path()).unlock("2580"), Unlock::Wait(_)));
    }

    #[test]
    fn older_records_are_taken_in_and_damage_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        Store::new(dir.path()).save("money", &vec![1, 2]).unwrap();
        let vault = Vault::open(dir.path());
        assert_eq!(vault.load::<Vec<i32>>("money"), Some((vec![1, 2], Loaded::Normal)));
        assert!(!dir.path().join("money.json").exists());
        vault.save("money", &vec![3]).unwrap();
        fs::write(dir.path().join("money-locked.json"), "{}").unwrap();
        assert_eq!(vault.load::<Vec<i32>>("money"), Some((vec![1, 2], Loaded::FromBackup)));
    }

    #[test]
    fn weak_pins_are_refused() {
        assert!(Vault::is_good_pin("2580").is_ok());
        for bad in ["123", "1234", "0000", "9876", "12a4", "123456789"] {
            assert!(Vault::is_good_pin(bad).is_err(), "{bad}");
        }
    }
}
