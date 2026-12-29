//! Backups to a drive the user has chosen.
//!
//! The copy is ordinary folders that any computer can open:
//! `Companion Backup/Latest` is how things are now, and
//! `Companion Backup/Older copies/2026-12-24 0930` holds what was there before
//! something changed. Nothing is removed from `Latest` when it is deleted here.

use crate::copying::{Progress, copy_file, same_file};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, UNIX_EPOCH},
};

pub const FOLDER: &str = "Companion Backup";
const LATEST: &str = "Latest";
const OLDER: &str = "Older copies";
const OLDER_KEPT: usize = 20;
/// Encrypted records, and the settings needed to open them.
const RECORDS: &str = "Private records";

/// Remembered between backups.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Plan {
    /// The drive's own identity, and the name the user knows it by.
    pub drive: String,
    pub drive_name: String,
    pub last: Option<chrono::NaiveDate>,
    /// Whether the last one could not copy everything.
    pub incomplete: bool,
}

impl Plan {
    /// Worth a notice on Home.
    pub fn is_late(&self, today: chrono::NaiveDate) -> bool {
        !self.drive.is_empty() && self.last.is_none_or(|last| (today - last).num_days() > 30)
    }
}

#[derive(Clone, Debug)]
pub struct Source {
    /// The name of the folder it goes in, such as "Documents".
    pub name: String,
    pub folder: PathBuf,
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub copied: usize,
    pub unchanged: usize,
    pub failed: Vec<PathBuf>,
    pub full: bool,
    pub stopped: bool,
}

/// `records` is the program's own folder. Only its locked files are copied, never
/// keys for AI services or the cookies of websites.
pub fn run(sources: &[Source], records: &Path, drive: &Path, now: &str, progress: &Progress) -> io::Result<Report> {
    let base = drive.join(FOLDER);
    let latest = base.join(LATEST);
    fs::create_dir_all(&latest)?;
    let older = base.join(OLDER).join(now);
    let mut report = Report::default();
    let mut work: Vec<(PathBuf, PathBuf)> = Vec::new();
    for source in sources {
        gather(&source.folder, &Path::new(&source.name).to_owned(), 0, &mut work);
    }
    work.extend(record_files(records).into_iter().map(|path| {
        let name = Path::new(RECORDS).join(path.file_name().unwrap_or_default());
        (path, name)
    }));
    for (from, inside) in work {
        if progress.stop.load(Ordering::Relaxed) {
            report.stopped = true;
            break;
        }
        let place = safe_path(&inside);
        let to = latest.join(&place);
        let result = if is_unchanged(&from, &to) { Ok(false) } else { replace(&from, &to, &older.join(&place), progress).map(|()| true) };
        match result {
            Ok(true) => report.copied += 1,
            Ok(false) => report.unchanged += 1,
            Err(error) => {
                report.full |= matches!(error.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded);
                report.failed.push(from);
            }
        }
        progress.files.fetch_add(1, Ordering::Relaxed);
        if report.full {
            break;
        }
    }
    thin_out(&base.join(OLDER));
    Ok(report)
}

fn record_files(records: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(records).into_iter().flatten().flatten().map(|entry| entry.path());
    let wanted = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        ["vault.json", "favourites.json", "dictionary.json", "weather-journal.json", "calendar.json", "people.json", "guides.json", "map.json", "watch.json", "help-card.json", "things.json", "everyday.json", "phrases.json"].contains(&name.as_ref()) || name.ends_with("-locked.json")
    };
    entries.filter(wanted).collect()
}

/// Everything in the folder except hidden files, links and unfinished downloads.
fn gather(folder: &Path, inside: &Path, depth: usize, work: &mut Vec<(PathBuf, PathBuf)>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with("~$") || name.ends_with(".part") || name == FOLDER {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() && depth < 24 {
            gather(&entry.path(), &inside.join(&name), depth + 1, work);
        } else if kind.is_file() {
            work.push((entry.path(), inside.join(&name)));
        }
    }
}

/// The same size and date. Most drives only keep dates to the nearest two seconds.
fn is_unchanged(from: &Path, to: &Path) -> bool {
    let (Ok(a), Ok(b)) = (fs::metadata(from), fs::metadata(to)) else { return false };
    let seconds = |meta: &fs::Metadata| meta.modified().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok()).unwrap_or_default();
    let apart = seconds(&a).abs_diff(seconds(&b));
    // Records are small and matter most, so they are always compared in full.
    let record = from.extension().is_some_and(|ext| ext == "json");
    a.len() == b.len() && (!record && apart <= Duration::from_secs(2) || same_file(from, to))
}

fn replace(from: &Path, to: &Path, older: &Path, progress: &Progress) -> io::Result<()> {
    fs::create_dir_all(to.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let waiting = to.with_file_name(format!("{}.new", to.file_name().unwrap_or_default().to_string_lossy()));
    copy_file(from, &waiting, progress)?;
    if to.exists() {
        fs::create_dir_all(older.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        fs::rename(to, older)?;
    }
    fs::rename(waiting, to)
}

fn thin_out(older: &Path) {
    let mut kept: Vec<PathBuf> = fs::read_dir(older).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
    kept.sort();
    let extra = kept.len().saturating_sub(OLDER_KEPT);
    for path in kept.drain(..extra) {
        let _ = fs::remove_dir_all(path);
    }
}

/// USB drives refuse some characters that names here may have. They are written
/// as "%3A", and turned back when a file is restored.
fn safe_path(path: &Path) -> PathBuf {
    let safe = |name: &str| {
        let mut text = String::new();
        for c in name.chars() {
            if c.is_control() || "%:*?\"<>|\\".contains(c) {
                text += &format!("%{:02X}", c as u32);
            } else {
                text.push(c);
            }
        }
        // Windows drives also lose a full stop or a space at the end.
        if text.ends_with(['.', ' ']) {
            let last = text.pop().unwrap_or('.');
            text += &format!("%{:02X}", last as u32);
        }
        text
    };
    path.iter().map(|part| safe(&part.to_string_lossy())).collect()
}

fn true_path(path: &Path) -> PathBuf {
    let plain = |name: &str| {
        let (mut text, mut rest) = (String::new(), name);
        while let Some(at) = rest.find('%') {
            text += &rest[..at];
            let code = rest.get(at + 1..at + 3).and_then(|code| u8::from_str_radix(code, 16).ok()).filter(|code| *code < 0x80 && *code != b'/');
            match code {
                Some(code) => {
                    text.push(code as char);
                    rest = &rest[at + 3..];
                }
                None => {
                    text.push('%');
                    rest = &rest[at + 1..];
                }
            }
        }
        text + rest
    };
    path.iter().map(|part| plain(&part.to_string_lossy())).collect()
}

/// Files in the backup that are no longer on this computer.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    /// From, and where it would go.
    pub files: Vec<(PathBuf, PathBuf)>,
    pub has_records: bool,
}

pub fn what_is_missing(sources: &[Source], drive: &Path) -> Option<Missing> {
    let latest = drive.join(FOLDER).join(LATEST);
    if !latest.is_dir() {
        return None;
    }
    let mut missing = Missing { has_records: latest.join(RECORDS).join("vault.json").is_file(), ..Missing::default() };
    for source in sources {
        let mut found = Vec::new();
        gather(&latest.join(safe_path(Path::new(&source.name))), Path::new(""), 0, &mut found);
        for (from, inside) in found {
            let to = source.folder.join(true_path(&inside));
            if !to.exists() {
                missing.files.push((from, to));
            }
        }
    }
    missing.files.sort();
    Some(missing)
}

/// Brings back only what is missing. Returns how many came back and how many did not.
pub fn restore(missing: &Missing, progress: &Progress) -> (usize, usize) {
    let (mut back, mut failed) = (0, 0);
    for (from, to) in &missing.files {
        if progress.stop.load(Ordering::Relaxed) {
            break;
        }
        let ready = !to.exists() && to.parent().is_some_and(|folder| fs::create_dir_all(folder).is_ok());
        if ready && copy_file(from, to, progress).is_ok() { back += 1 } else { failed += 1 }
        progress.files.fetch_add(1, Ordering::Relaxed);
    }
    (back, failed)
}

/// Brings back the locked records. The ones here now are kept beside them.
pub fn restore_records(drive: &Path, records: &Path, now: &str) -> io::Result<()> {
    let from = drive.join(FOLDER).join(LATEST).join(RECORDS);
    let aside = records.join(format!("before restoring {now}"));
    let coming = record_files(&from);
    if !coming.iter().any(|path| path.ends_with("vault.json")) {
        return Err(io::ErrorKind::NotFound.into());
    }
    // All are copied before any is changed.
    let progress = Progress::default();
    let ready = records.join("restoring");
    let _ = fs::remove_dir_all(&ready);
    fs::create_dir_all(&ready)?;
    fs::create_dir_all(&aside)?;
    for path in &coming {
        copy_file(path, &ready.join(path.file_name().unwrap_or_default()), &progress)?;
    }
    // The records here now only open with the key they were locked with.
    for path in record_files(records) {
        fs::rename(&path, aside.join(path.file_name().unwrap_or_default()))?;
    }
    for path in record_files(&ready) {
        fs::rename(&path, records.join(path.file_name().unwrap_or_default()))?;
    }
    fs::remove_dir_all(ready)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_keeps_older_copies_and_brings_back_what_is_missing() {
        // Windows does not allow the first of these names.
        let (letter, odd) = if cfg!(windows) { ("Documents/Letters/To Ann%.txt", "Documents/Letters/To Ann%25.txt") } else { ("Documents/Letters/To: Ann?.txt", "Documents/Letters/To%3A Ann%3F.txt") };
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let write = |name: &str, text: &str| {
            fs::create_dir_all(at(name).parent().unwrap()).unwrap();
            fs::write(at(name), text).unwrap();
        };
        write(letter, "one");
        write("Documents/100%25.txt", "percent");
        write("Documents/.hidden", "no");
        write("data/vault.json", "key");
        write("data/money-locked.json", "sealed");
        write("data/keys/groq", "secret");
        write("data/settings.json", "{}");
        write("data/help-card.json", "{}");
        write("data/things.json", "[]");
        fs::create_dir_all(at("drive")).unwrap();
        let sources = [Source { name: "Documents".into(), folder: at("Documents") }];
        let run = |now: &str| super::run(&sources, &at("data"), &at("drive"), now, &Progress::default()).unwrap();
        let first = run("1");
        assert_eq!((first.copied, first.failed.len()), (6, 0));
        assert_eq!(run("2"), Report { unchanged: 6, ..Report::default() });
        write(letter, "two!");
        assert_eq!(run("3").copied, 1);
        let base = at("drive").join(FOLDER);
        assert_eq!(fs::read_to_string(base.join("Latest").join(odd)).unwrap(), "two!");
        assert_eq!(fs::read_to_string(base.join("Older copies/3").join(odd)).unwrap(), "one");
        assert!(base.join("Latest/Private records/help-card.json").is_file() && base.join("Latest/Private records/things.json").is_file());
        assert!(!base.join("Latest/Private records/groq").exists() && !base.join("Latest/Private records/settings.json").exists());

        fs::remove_dir_all(at("Documents")).unwrap();
        write("Documents/100%25.txt", "newer");
        let missing = what_is_missing(&sources, &at("drive")).unwrap();
        assert_eq!(missing.files.len(), 1);
        assert_eq!(restore(&missing, &Progress::default()), (1, 0));
        assert_eq!(fs::read_to_string(at(letter)).unwrap(), "two!");
        assert_eq!(fs::read_to_string(at("Documents/100%25.txt")).unwrap(), "newer");

        write("data/vault.json", "new key");
        restore_records(&at("drive"), &at("data"), "now").unwrap();
        assert_eq!(fs::read_to_string(at("data/vault.json")).unwrap(), "key");
        assert_eq!(fs::read_to_string(at("data/before restoring now/vault.json")).unwrap(), "new key");
        assert!(at("data/settings.json").exists());
    }

    #[test]
    fn a_month_without_a_backup_is_noticed() {
        let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let mut plan = Plan::default();
        assert!(!plan.is_late(day(24)));
        plan.drive = "x".into();
        assert!(plan.is_late(day(24)));
        plan.last = Some(day(1));
        assert!(!plan.is_late(day(24)));
    }
}
