//! Small JSON stores, written so that a power cut never loses the previous copy.

use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};

pub struct Store {
    dir: PathBuf,
}

/// Where a loaded value came from, so the user can be told when a repair happened.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Loaded {
    Normal,
    /// Nothing had been saved yet.
    New,
    /// The main file was damaged and the previous copy was used.
    FromBackup,
    /// Both copies were damaged. The damaged file was kept beside the new one.
    Damaged,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn load<T: DeserializeOwned + Default>(&self, name: &str) -> (T, Loaded) {
        let main = self.dir.join(format!("{name}.json"));
        let backup = self.dir.join(format!("{name}.backup.json"));
        if !main.exists() && !backup.exists() {
            return (T::default(), Loaded::New);
        }
        if let Some(value) = read(&main) {
            return (value, Loaded::Normal);
        }
        // Keep the damaged file so nothing is silently thrown away.
        if main.exists() {
            let _ = fs::rename(&main, self.dir.join(format!("{name}.damaged.json")));
        }
        match read(&backup) {
            Some(value) => (value, Loaded::FromBackup),
            None => (T::default(), Loaded::Damaged),
        }
    }

    pub fn save<T: Serialize>(&self, name: &str, value: &T) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let main = self.dir.join(format!("{name}.json"));
        let temp = self.dir.join(format!("{name}.saving.json"));
        let backup = self.dir.join(format!("{name}.backup.json"));
        let mut file = fs::File::create(&temp)?;
        file.write_all(&serde_json::to_vec_pretty(value)?)?;
        file.sync_all()?;
        drop(file);
        if main.exists() {
            fs::copy(&main, &backup)?;
        }
        fs::rename(&temp, &main)
    }
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_file_falls_back_to_previous_copy() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        assert_eq!(store.load::<Vec<i32>>("x"), (vec![], Loaded::New));
        store.save("x", &vec![1]).unwrap();
        store.save("x", &vec![1, 2]).unwrap();
        assert_eq!(store.load::<Vec<i32>>("x"), (vec![1, 2], Loaded::Normal));
        fs::write(dir.path().join("x.json"), b"{oops").unwrap();
        assert_eq!(store.load::<Vec<i32>>("x"), (vec![1], Loaded::FromBackup));
        assert!(dir.path().join("x.damaged.json").exists());
    }
}
