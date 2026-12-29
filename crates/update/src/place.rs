//! Putting a version where Companion is installed, and keeping the one before.

use crate::{
    Notice,
    fetch::{is_whole, sum},
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

fn beside(installed: &Path, kind: &str) -> PathBuf {
    let name = installed.file_stem().unwrap_or_default().to_string_lossy();
    installed.with_file_name(format!("{name}.{kind}.exe"))
}

/// The copy that was installed before this one.
pub fn before(installed: &Path) -> PathBuf {
    beside(installed, "previous")
}

/// Windows lets a program that is running be renamed, but not removed.
fn clear(path: &Path) -> io::Result<()> {
    if !path.exists() || fs::remove_file(path).is_ok() {
        return Ok(());
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    rename(path, &path.with_extension(format!("old{now}")))
}

/// A virus checker reads each new program, and for that moment Windows lets nobody
/// else move it. So this tries for a few seconds.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    const BUSY: [i32; 3] = [5, 32, 33];
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        match fs::rename(from, to) {
            Err(error) if cfg!(windows) && error.raw_os_error().is_some_and(|code| BUSY.contains(&code)) && Instant::now() < until => thread::sleep(Duration::from_millis(100)),
            done => return done,
        }
    }
}

/// Changes one file for another, or leaves everything as it was.
fn swap(coming: &Path, installed: &Path, aside: &Path) -> io::Result<()> {
    clear(aside)?;
    rename(installed, aside)?;
    rename(coming, installed).inspect_err(|_| {
        let _ = rename(aside, installed);
    })
}

/// Installs a version that has been tried. It is copied and checked first, so
/// that the change itself is only two renames.
pub fn put_in_place(program: &Path, notice: &Notice, installed: &Path) -> io::Result<()> {
    let coming = beside(installed, "coming");
    fs::copy(program, &coming)?;
    fs::File::options().write(true).open(&coming)?.sync_all()?;
    if !is_whole(&coming, notice) {
        let _ = fs::remove_file(&coming);
        return Err(io::ErrorKind::InvalidData.into());
    }
    swap(&coming, installed, &before(installed))
}

/// Puts the copy before back where it was.
pub fn put_back(installed: &Path) -> io::Result<()> {
    let before = before(installed);
    if !before.is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let failed = beside(installed, "failed");
    swap(&before, installed, &failed)?;
    let _ = fs::remove_file(failed);
    Ok(())
}

/// Changing versions is two renames. If the second could not be done, and the first
/// could not be undone, there is no program where the computer looks for one. The copy
/// before is put back there, and still kept as well, so the change can be made again.
/// Returns whether anything had to be mended.
pub fn mend(installed: &Path) -> io::Result<bool> {
    let before = before(installed);
    if installed.exists() || !before.is_file() {
        return Ok(false);
    }
    let coming = beside(installed, "mending");
    fs::copy(&before, &coming)?;
    fs::File::options().write(true).open(&coming)?.sync_all()?;
    if sum(&coming)? != sum(&before)? {
        return Err(io::ErrorKind::InvalidData.into());
    }
    rename(&coming, installed)?;
    Ok(true)
}

/// Takes away what could not be removed while it was running.
pub fn tidy(installed: &Path) {
    let name = format!("{}.", installed.file_stem().unwrap_or_default().to_string_lossy());
    let kept = before(installed);
    for path in installed.parent().and_then(|folder| fs::read_dir(folder).ok()).into_iter().flatten().flatten().map(|entry| entry.path()) {
        let ours = path.file_name().is_some_and(|file| file.to_string_lossy().starts_with(&name));
        if ours && path != installed && path != kept {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Version;

    #[test]
    fn a_change_that_was_cut_short_is_mended() {
        let dir = tempfile::tempdir().unwrap();
        let (installed, new) = (dir.path().join("CompanionDesktop.exe"), dir.path().join("new"));
        assert!(!mend(&installed).unwrap(), "there is nothing to mend it with");
        fs::write(before(&installed), "one").unwrap();
        assert!(mend(&installed).unwrap() && !mend(&installed).unwrap());
        assert_eq!(fs::read_to_string(&installed).unwrap(), "one");
        // The change can then be made as if nothing had happened.
        fs::write(&new, "two").unwrap();
        let notice = Notice { version: Version(9, 0, 0), size: 3, sha256: sum(&new).unwrap(), news: String::new() };
        put_in_place(&new, &notice, &installed).unwrap();
        assert_eq!((fs::read_to_string(&installed).unwrap(), fs::read_to_string(before(&installed)).unwrap()), ("two".into(), "one".into()));
    }

    /// As a virus checker does.
    #[cfg(windows)]
    #[test]
    fn a_program_that_is_being_read_is_waited_for() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        fs::write(&from, "one").unwrap();
        let reader = fs::File::options().read(true).share_mode(1).open(&from).unwrap();
        assert!(fs::rename(&from, &to).is_err());
        let reading = thread::spawn(move || {
            thread::sleep(Duration::from_secs(1));
            drop(reader);
        });
        rename(&from, &to).unwrap();
        reading.join().unwrap();
        assert_eq!(fs::read_to_string(&to).unwrap(), "one");
    }

    #[test]
    fn a_new_version_goes_in_and_comes_out_again() {
        let dir = tempfile::tempdir().unwrap();
        let (installed, new) = (dir.path().join("CompanionDesktop.exe"), dir.path().join("new"));
        fs::write(&installed, "one").unwrap();
        assert!(put_back(&installed).is_err());
        for (text, was) in [("two", "one"), ("three", "two")] {
            fs::write(&new, text).unwrap();
            let notice = Notice { version: Version(9, 0, 0), size: text.len() as u64, sha256: sum(&new).unwrap(), news: String::new() };
            put_in_place(&new, &notice, &installed).unwrap();
            assert_eq!(fs::read_to_string(&installed).unwrap(), text);
            assert_eq!(fs::read_to_string(before(&installed)).unwrap(), was);
            fs::write(&new, "changed on the way").unwrap();
            assert!(put_in_place(&new, &notice, &installed).is_err());
            assert_eq!(fs::read_to_string(&installed).unwrap(), text);
        }
        put_back(&installed).unwrap();
        assert_eq!(fs::read_to_string(&installed).unwrap(), "two");
        assert!(!before(&installed).exists());
        fs::write(dir.path().join("CompanionDesktop.previous.old123"), "").unwrap();
        tidy(&installed);
        assert!(!dir.path().join("CompanionDesktop.previous.old123").exists() && installed.exists() && new.exists());
    }
}
