//! What is remembered about updates. The process that watches and the one that
//! draws the screen both write it, so each change is made under a lock.

use crate::{RECORDS, Version, own};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// A version that was tried and did not work, or that the user went back from.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Refused {
    pub version: Version,
    pub why: String,
    pub at: DateTime<Local>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Kept {
    pub version: Version,
    /// Its `RECORDS`.
    pub records: u32,
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// Turned off by the user.
    pub off: bool,
    /// Fetched and checked, and waiting to be tried.
    pub ready: Option<crate::Notice>,
    /// How often it has been started without either working or failing, such as
    /// when the computer was switched off.
    pub tries: u32,
    pub refused: Vec<Refused>,
    /// The copy in place, once an update has put one there.
    pub now: Option<Kept>,
    /// The copy before it, beside it on the disk.
    pub before: Option<Kept>,
    pub updated: Option<DateTime<Local>>,
    pub news: String,
    /// Something has happened that the user has not been told about.
    pub untold: bool,
    pub checked: Option<DateTime<Local>>,
    /// The user has asked to go back to the copy before.
    pub go_back: bool,
    /// The records put by for a trial that has not ended. Still here afterwards,
    /// the power went off in the middle of it.
    pub trying: Option<PathBuf>,
}

impl State {
    /// What the copy that has just been started knows for certain. Somebody may
    /// have installed another by hand since this was last written.
    pub fn settle(&mut self) {
        if self.now.as_ref().is_some_and(|now| now.version != own()) {
            self.now = None;
            self.before = None;
        }
        if self.ready.as_ref().is_some_and(|ready| !self.wants(ready.version)) {
            self.ready = None;
        }
        self.go_back = false;
    }

    /// The newest version this computer has, whichever process is asking.
    pub fn newest_here(&self) -> Version {
        self.now.as_ref().map_or(own(), |now| now.version.max(own()))
    }

    pub fn wants(&self, version: Version) -> bool {
        version > self.newest_here() && !self.refused.iter().any(|refused| refused.version == version)
    }

    pub fn refuse(&mut self, version: Version, why: &str) {
        self.refused.retain(|refused| refused.version != version);
        self.refused.push(Refused { version, why: why.into(), at: Local::now() });
        let extra = self.refused.len().saturating_sub(10);
        self.refused.drain(..extra);
        self.ready = None;
        self.tries = 0;
        self.untold = true;
    }

    /// The copy before, if it can read everything written since.
    pub fn can_go_back(&self) -> Option<Version> {
        let (now, before) = (self.now.as_ref()?, self.before.as_ref()?);
        (now.records == before.records).then_some(before.version)
    }

    /// The new version worked and has been put in place.
    pub fn accept(&mut self, version: Version, records: u32, before: Kept) {
        self.news = self.ready.take().map(|ready| ready.news).unwrap_or_default();
        self.before = Some(before);
        self.now = Some(Kept { version, records });
        self.updated = Some(Local::now());
        self.tries = 0;
        self.untold = true;
    }

    /// The copy before has been put back in place.
    pub fn went_back(&mut self, why: &str) {
        if let Some(now) = self.now.take() {
            self.refuse(now.version, why);
        }
        self.now = self.before.take();
        self.go_back = false;
        self.updated = None;
    }
}

/// Where updates wait: `update`, in Companion's own folder.
#[derive(Clone, Debug)]
pub struct Folder {
    pub data: PathBuf,
    pub path: PathBuf,
}

impl Folder {
    pub fn new(data: &Path) -> Self {
        Self { data: data.to_owned(), path: data.join("update") }
    }

    /// Each version has a file of its own, because the one before may be running.
    pub fn program(&self, version: Version) -> PathBuf {
        self.path.join(format!("CompanionDesktop-{version}.exe"))
    }

    /// The new version writes this when it has worked for a while.
    pub fn sign_of_life(&self) -> PathBuf {
        self.path.join("working.json")
    }

    pub fn state(&self) -> State {
        fs::read(self.path.join("state.json")).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    }

    pub fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> io::Result<T> {
        fs::create_dir_all(&self.path)?;
        let lock = fs::File::options().create(true).truncate(false).write(true).open(self.path.join("lock"))?;
        lock.lock()?;
        let mut state = self.state();
        let result = change(&mut state);
        let saving = self.path.join("state.saving.json");
        let file = fs::File::create(&saving)?;
        serde_json::to_writer_pretty(&file, &state)?;
        file.sync_all()?;
        drop(file);
        fs::rename(saving, self.path.join("state.json"))?;
        Ok(result)
    }

    /// Takes away programs that are no longer waiting. One that is running stays,
    /// and goes next time.
    pub fn tidy(&self) {
        let waiting = self.state().ready.map(|ready| self.program(ready.version));
        for path in fs::read_dir(&self.path).into_iter().flatten().flatten().map(|entry| entry.path()) {
            if path.extension().is_some_and(|ext| ext == "exe" || ext == "part") && Some(&path) != waiting.as_ref() {
                // A download that was cut off carries on where it was, for a while.
                let recent = path.extension().is_some_and(|ext| ext == "part") && fs::metadata(&path).and_then(|meta| meta.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age.as_secs() < 7 * 86400));
                if !recent {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }
}

pub fn own_copy() -> Kept {
    Kept { version: own(), records: RECORDS }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Notice;

    fn later(n: u32) -> Version {
        Version(own().0 + 1, n, 0)
    }

    #[test]
    fn a_version_that_failed_is_not_fetched_again_but_the_next_one_is() {
        let mut state = State::default();
        assert!(state.wants(later(0)) && !state.wants(own()) && !state.wants(Version(0, 0, 1)));
        state.refuse(later(0), "It did not start.");
        assert!(!state.wants(later(0)) && state.wants(later(1)) && state.untold);
    }

    #[test]
    fn going_back_puts_the_older_copy_in_charge() {
        let mut state = State { ready: Some(Notice { version: later(0), size: 1, sha256: String::new(), news: "New".into() }), ..State::default() };
        assert_eq!(state.can_go_back(), None);
        state.accept(later(0), RECORDS, own_copy());
        assert_eq!((state.news.as_str(), state.ready.is_none(), state.can_go_back()), ("New", true, Some(own())));
        assert!(!state.wants(later(0)));
        state.went_back("You asked to.");
        assert_eq!(state.now, Some(own_copy()));
        assert_eq!(state.can_go_back(), None);
        assert!(!state.wants(later(0)) && state.wants(later(1)));
    }

    #[test]
    fn nothing_goes_back_to_a_copy_that_cannot_read_the_records() {
        let mut state = State::default();
        state.accept(later(0), RECORDS + 1, own_copy());
        assert_eq!(state.can_go_back(), None);
    }

    #[test]
    fn two_processes_do_not_lose_each_others_changes() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::new(dir.path());
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| (0..20).for_each(|_| folder.change(|state| state.tries += 1).unwrap()));
            }
        });
        assert_eq!(folder.state().tries, 160);
    }
}
