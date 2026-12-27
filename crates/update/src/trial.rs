//! Trying a new version. The user's records are put by first, and come back
//! exactly as they were if it fails.

use crate::{Folder, RECORDS, Version, own};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Child,
    time::{Duration, Instant},
};

/// How long the new version must work before it is trusted.
pub const LONG_ENOUGH: Duration = Duration::from_secs(20);
/// How long it may take over that. An old computer can be slow the first time.
pub const TOO_LONG: Duration = Duration::from_secs(180);
/// Started this often without working or failing, it counts as failed.
pub const MOST_TRIES: u32 = 3;
/// Larger files are pictures and pages that can be fetched again.
const LARGEST_RECORD: u64 = 50_000_000;
const COPIES_KEPT: usize = 5;

#[derive(Serialize, Deserialize)]
struct Life {
    version: Version,
    records: u32,
}

/// Said by the new version once it has worked for `LONG_ENOUGH`.
pub fn say_working(folder: &Folder) -> io::Result<()> {
    let saving = folder.path.join("working.saving.json");
    fs::write(&saving, serde_json::to_vec(&Life { version: own(), records: RECORDS })?)?;
    fs::rename(saving, folder.sign_of_life())
}

/// The new version's `RECORDS`, once it has said that it works.
pub fn is_working(folder: &Folder, version: Version) -> Option<u32> {
    let life: Life = serde_json::from_slice(&fs::read(folder.sign_of_life()).ok()?).ok()?;
    (life.version == version).then_some(life.records)
}

/// The user's records as they were before a new version touched them.
pub struct PutBy {
    data: PathBuf,
    copy: PathBuf,
    names: Vec<OsString>,
}

fn records(data: &Path) -> io::Result<Vec<OsString>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(data)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        let name = entry.file_name();
        if meta.is_file() && meta.len() <= LARGEST_RECORD && name != "problems.txt" {
            names.push(name);
        }
    }
    Ok(names)
}

impl PutBy {
    /// Copies every record. If even one cannot be copied, nothing should be tried.
    pub fn new(folder: &Folder, version: Version) -> io::Result<Self> {
        let _ = fs::remove_file(folder.sign_of_life());
        let copies = folder.path.join("records");
        let copy = copies.join(format!("{} before {version}", Local::now().format("%Y-%m-%d %H%M%S")));
        fs::create_dir_all(&copy)?;
        let names = records(&folder.data)?;
        for name in &names {
            let from = folder.data.join(name);
            fs::copy(&from, copy.join(name))?;
        }
        let mut kept: Vec<PathBuf> = fs::read_dir(&copies)?.flatten().map(|entry| entry.path()).collect();
        kept.sort();
        let extra = kept.len().saturating_sub(COPIES_KEPT);
        for old in kept.drain(..extra) {
            let _ = fs::remove_dir_all(old);
        }
        Ok(Self { data: folder.data.clone(), copy, names })
    }

    /// The same copies, after the computer was switched off in between.
    pub fn again(folder: &Folder, copy: &Path) -> io::Result<Self> {
        Ok(Self { data: folder.data.clone(), copy: copy.to_owned(), names: records(copy)? })
    }

    pub fn copy(&self) -> &Path {
        &self.copy
    }

    /// Whether the new version could not read something, and so set it aside.
    pub fn is_damaged(&self) -> bool {
        let names = records(&self.data).unwrap_or_default();
        names.iter().any(|name| name.to_string_lossy().ends_with(".damaged.json") && fs::read(self.data.join(name)).ok() != fs::read(self.copy.join(name)).ok())
    }

    /// Puts every record back. What the new version left is kept too, in case
    /// anything was written in its short life.
    pub fn restore(&self) -> io::Result<()> {
        let left = self.copy.with_file_name(format!("{}, and after", self.copy.file_name().unwrap_or_default().to_string_lossy()));
        let mut result = Ok(());
        for name in &self.names {
            let (kept, place) = (self.copy.join(name), self.data.join(name));
            let before = fs::read(&kept)?;
            let after = fs::read(&place).ok();
            if after.as_ref() == Some(&before) {
                continue;
            }
            if after.is_some() {
                fs::create_dir_all(&left)?;
                fs::copy(&place, left.join(name))?;
            }
            let coming = self.data.join(format!("{}.returning", name.to_string_lossy()));
            // The others still go back if one cannot.
            let done = fs::write(&coming, before).and_then(|()| fs::rename(&coming, &place));
            result = result.and(done);
        }
        result
    }
}

#[derive(Debug)]
pub enum Outcome {
    /// It is still running. Holds its `RECORDS`.
    Works(Child, u32),
    /// It has been stopped, and why.
    Failed(&'static str),
    /// It was closed before it could be judged, by the user or by signing out.
    Closed(Option<i32>),
}

pub const DID_NOT_START: &str = "It did not start properly.";
pub const STOPPED: &str = "It stopped soon after it started.";
pub const COULD_NOT_READ: &str = "It could not read something that you had saved.";

/// Waits until the new version has worked for long enough, or has failed.
/// `on_purpose` says whether closing with this code is what the user wanted.
pub fn watch_over(folder: &Folder, version: Version, mut child: Child, by: &PutBy, too_long: Duration, on_purpose: &dyn Fn(Option<i32>) -> bool) -> Outcome {
    let started = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let code = status.code();
            return if by.is_damaged() {
                Outcome::Failed(COULD_NOT_READ)
            } else if on_purpose(code) {
                Outcome::Closed(code)
            } else {
                Outcome::Failed(STOPPED)
            };
        }
        let working = is_working(folder, version);
        let fault = if by.is_damaged() {
            Some(COULD_NOT_READ)
        } else if started.elapsed() > too_long {
            Some(DID_NOT_START)
        } else {
            None
        };
        if let Some(why) = fault {
            let _ = child.kill();
            let _ = child.wait();
            return Outcome::Failed(why);
        }
        if let Some(records) = working {
            return Outcome::Works(child, records);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_come_back_exactly_and_nothing_written_is_lost() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::new(dir.path());
        let file = |name: &str| dir.path().join(name);
        fs::write(file("money-locked.json"), "old").unwrap();
        fs::write(file("people.json"), "same").unwrap();
        fs::write(file("letters.json"), "gone").unwrap();
        let by = PutBy::new(&folder, Version(9, 0, 0)).unwrap();
        fs::write(file("money-locked.json"), "new").unwrap();
        fs::remove_file(file("letters.json")).unwrap();
        PutBy::again(&folder, by.copy()).unwrap().restore().unwrap();
        assert_eq!(fs::read_to_string(file("money-locked.json")).unwrap(), "old");
        assert_eq!(fs::read_to_string(file("letters.json")).unwrap(), "gone");
        let after = fs::read_dir(folder.path.join("records")).unwrap().flatten().map(|entry| entry.path()).find(|path| path.to_string_lossy().ends_with("and after")).unwrap();
        assert_eq!(fs::read_to_string(after.join("money-locked.json")).unwrap(), "new");
        assert!(!after.join("people.json").exists());
    }

    #[test]
    fn a_record_the_new_version_cannot_read_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::new(dir.path());
        fs::write(dir.path().join("old.damaged.json"), "from long ago").unwrap();
        fs::write(dir.path().join("people.json"), "x").unwrap();
        let by = PutBy::new(&folder, Version(9, 0, 0)).unwrap();
        assert!(!by.is_damaged());
        fs::rename(dir.path().join("people.json"), dir.path().join("people.damaged.json")).unwrap();
        assert!(by.is_damaged());
    }

    #[test]
    fn only_the_version_being_tried_can_say_that_it_works() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::new(dir.path());
        let _by = PutBy::new(&folder, own()).unwrap();
        assert_eq!(is_working(&folder, own()), None);
        say_working(&folder).unwrap();
        assert_eq!(is_working(&folder, own()), Some(RECORDS));
        assert_eq!(is_working(&folder, Version(9, 9, 9)), None);
        // A sign left from before does not count for the next one.
        PutBy::new(&folder, own()).unwrap();
        assert_eq!(is_working(&folder, own()), None);
    }

    #[cfg(unix)]
    fn outcome(script: &str, too_long: Duration) -> Outcome {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::new(dir.path());
        fs::write(dir.path().join("people.json"), "x").unwrap();
        let by = PutBy::new(&folder, own()).unwrap();
        let life = serde_json::to_string(&Life { version: own(), records: 4 }).unwrap();
        let script = script.replace("WORKS", &format!("echo '{life}' > update/w && mv update/w update/working.json"));
        let child = std::process::Command::new("sh").args(["-c", &script]).current_dir(dir.path()).spawn().unwrap();
        watch_over(&folder, own(), child, &by, too_long, &|code| code == Some(0))
    }

    #[cfg(unix)]
    #[test]
    fn a_new_version_is_only_trusted_once_it_works() {
        let long = Duration::from_secs(20);
        match outcome("WORKS; exec sleep 30", long) {
            Outcome::Works(mut child, 4) => child.kill().unwrap(),
            other => panic!("{other:?}"),
        }
        assert!(matches!(outcome("exit 101", long), Outcome::Failed(STOPPED)));
        assert!(matches!(outcome("kill -9 $$", long), Outcome::Failed(STOPPED)));
        assert!(matches!(outcome("exit 0", long), Outcome::Closed(Some(0))));
        assert!(matches!(outcome("exec sleep 30", Duration::from_millis(500)), Outcome::Failed(DID_NOT_START)));
        assert!(matches!(outcome("mv people.json people.damaged.json; WORKS; exec sleep 30", long), Outcome::Failed(COULD_NOT_READ)));
    }
}
