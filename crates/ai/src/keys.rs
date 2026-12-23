//! Keeps keys in the computer's own password store. If there isn't one, or it is
//! locked, a file that only this user can read is used instead.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

const PROGRAM: &str = "companion-desktop";

fn file(folder: &Path, id: &str) -> PathBuf {
    folder.join("keys").join(id)
}

fn store(id: &str) -> Option<keyring::Entry> {
    // The tests must never touch the real password store.
    if cfg!(test) { None } else { keyring::Entry::new(PROGRAM, id).ok() }
}

/// May wait for the user to unlock their password store, so use another thread.
pub fn load(folder: &Path, id: &str) -> Option<String> {
    let from_file = || fs::read_to_string(file(folder, id)).ok();
    let key = from_file().or_else(|| store(id)?.get_password().ok())?;
    let key = key.trim().to_owned();
    (!key.is_empty()).then_some(key)
}

pub fn save(folder: &Path, id: &str, key: &str) -> io::Result<()> {
    if store(id).is_some_and(|entry| entry.set_password(key).is_ok()) {
        return remove_file(folder, id);
    }
    let path = file(folder, id);
    fs::create_dir_all(folder.join("keys"))?;
    remove_file(folder, id)?;
    let mut options = fs::File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    io::Write::write_all(&mut options.open(path)?, key.as_bytes())
}

pub fn remove(folder: &Path, id: &str) -> io::Result<()> {
    if let Some(entry) = store(id) {
        let _ = entry.delete_credential();
    }
    remove_file(folder, id)
}

fn remove_file(folder: &Path, id: &str) -> io::Result<()> {
    match fs::remove_file(file(folder, id)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_key_is_kept_and_can_be_removed() {
        let dir = std::env::temp_dir().join(format!("companion-keys-{}", std::process::id()));
        super::save(&dir, "groq", "abc").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join("keys/groq")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(super::load(&dir, "groq").as_deref(), Some("abc"));
        super::remove(&dir, "groq").unwrap();
        assert_eq!(super::load(&dir, "groq"), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
