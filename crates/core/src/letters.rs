//! The built-in letter writer. Letters are ordinary text files in Documents, so
//! they open on any computer.

use chrono::NaiveDate;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub fn template(name: &str, today: NaiveDate) -> String {
    let name = if name.trim().is_empty() { "(Your name)" } else { name.trim() };
    format!(
        "(Your address)\n\n{}\n\nDear Sir or Madam,\n\n\n\nYours faithfully,\n\n{name}\n",
        today.format("%-d %B %Y")
    )
}

/// A file name that is safe on Windows and does not replace an existing letter.
pub fn new_path(folder: &Path, title: &str, today: NaiveDate) -> PathBuf {
    let title = clean(title);
    let title = if title.is_empty() { "Letter" } else { &title };
    unused(folder, &format!("{title} {}", today.format("%-d %B %Y")), "txt")
}

/// What was typed, without what a file's name can't have.
pub fn clean(title: &str) -> String {
    let clean: String = title.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).take(60).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    clean.trim_matches(['.', ' ']).to_owned()
}

/// A path that nothing has yet.
pub fn unused(folder: &Path, name: &str, ending: &str) -> PathBuf {
    (1..)
        .map(|n| if n == 1 { format!("{name}.{ending}") } else { format!("{name} ({n}).{ending}") })
        .map(|name| folder.join(name))
        .find(|path| !path.exists())
        .expect("an unused name always exists")
}

pub fn save(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temp = path.with_extension("saving");
    // Windows line endings, so the letter prints properly from Notepad.
    fs::write(&temp, text.replace("\r\n", "\n").replace('\n', "\r\n"))?;
    fs::rename(temp, path)
}

pub fn load(path: &Path) -> io::Result<String> {
    Ok(fs::read_to_string(path)?.replace("\r\n", "\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_round_trip_and_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        let first = new_path(dir.path(), "Council: bins / recycling?", day);
        assert_eq!(first.file_name().unwrap(), "Council bins recycling 23 December 2026.txt");
        save(&first, "Dear £\nBye").unwrap();
        assert_eq!(load(&first).unwrap(), "Dear £\nBye");
        assert_ne!(new_path(dir.path(), "Council: bins / recycling?", day), first);
        assert!(new_path(dir.path(), "../..", day).starts_with(dir.path()));
    }
}
