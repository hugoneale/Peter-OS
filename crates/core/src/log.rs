//! Notes about what went wrong, for whoever is mending Companion.
//!
//! Companion is trusted with email, money and passwords, so nothing the user
//! wrote, read or named may get in here. That is why most of what can be written
//! down is a `&'static str`: words that are part of the program itself. The
//! reason for a fault comes from elsewhere, so it goes through [`plain`] first.

use std::{
    collections::HashMap,
    fmt::Debug,
    fs,
    io::Write,
    panic::Location,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

/// Tells the parts that run by themselves where the notes are.
pub const FOLDER: &str = "COMPANION_LOG";
const NOW: &str = "companion.log";
const BEFORE: &str = "companion-before.log";
/// Two files of this size are kept at the most.
const LARGEST: u64 = 600_000;
/// The same thing again within this time is only counted.
const QUIET: Duration = Duration::from_secs(60);

struct Log {
    folder: PathBuf,
    who: &'static str,
    again: Mutex<HashMap<String, (Instant, u32)>>,
}

static LOG: OnceLock<Log> = OnceLock::new();

/// Begins the notes. Until this is called nothing is written, so tests leave no
/// notes behind. False if they had begun already, or can't be kept.
pub fn open(folder: &Path, who: &'static str) -> bool {
    if fs::create_dir_all(folder).is_err() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(folder, fs::Permissions::from_mode(0o700));
    }
    LOG.set(Log { folder: folder.to_owned(), who, again: Mutex::default() }).is_ok()
}

/// The same, and writes down any fault that ends this part of Companion.
pub fn start(folder: &Path, who: &'static str) {
    if !open(folder, who) {
        return;
    }
    std::panic::set_hook(Box::new(|info| {
        let said = info.payload().downcast_ref::<&str>().map(|said| (*said).to_owned()).or_else(|| info.payload().downcast_ref::<String>().cloned());
        let place = info.location().map(place).unwrap_or_default();
        write(&format!("STOPPED at {place}: {}", plain(&said.unwrap_or_default())));
    }));
    write(&format!("started, version {}", env!("CARGO_PKG_VERSION")));
}

/// The same, for a part that was started by the main screen.
pub fn start_part(who: &'static str) {
    if let Some(folder) = std::env::var_os(FOLDER) {
        start(Path::new(&folder), who);
    }
}

/// Something that happened, in words that are part of the program.
pub fn note(what: &'static str) {
    write(what);
}

/// The same, with a number that helps, such as an answer from a server.
pub fn number(what: &'static str, number: impl Into<i64>) {
    write(&format!("{what}: {}", number.into()));
}

/// Something that failed, and why.
#[track_caller]
pub fn fault(what: &'static str, why: &dyn Debug) {
    write(&format!("FAILED {what}: {} [{}]", plain(&format!("{why:?}")), place(Location::caller())));
}

/// For `inspect_err`, where the reason is about to be put into words for the user.
#[track_caller]
pub fn because<E: Debug>(what: &'static str) -> impl FnOnce(&E) {
    let from = place(Location::caller());
    move |why| write(&format!("FAILED {what}: {} [{from}]", plain(&format!("{why:?}"))))
}

/// Something was said to the user with their own words in it. Only the place in
/// the program is written down.
#[track_caller]
pub fn said_privately() {
    write(&format!("said something [{}]", place(Location::caller())));
}

/// The name of one choice out of many, without anything that it holds.
pub fn choice(what: &'static str, which: &dyn Debug) {
    let which = format!("{which:?}");
    let name = which.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default();
    write(&format!("{what} {name}"));
}

/// Which version of Companion something happened to.
pub fn version(what: &'static str, version: (u32, u32, u32)) {
    write(&format!("{what} {}.{}.{}", version.0, version.1, version.2));
}

/// Where in the program. The folders of whoever built it are left out.
fn place(at: &Location) -> String {
    let file = at.file().replace('\\', "/");
    let short = file.rfind("/crates/").map(|at| at + 1).or_else(|| file.rfind("/registry/src/").map(|at| at + 14)).or_else(|| file.rfind("/library/").map(|at| at + 1));
    let short = match short {
        Some(at) => &file[at..],
        None if file.starts_with("crates/") => &file,
        None => file.rsplit('/').next().unwrap_or_default(),
    };
    format!("{short}:{}", at.line())
}

/// Leaves only what the computer said, and nothing that could be the user's.
///
/// Rust shows every piece of writing in quotes, and every row of bytes in square
/// brackets, so all that follows either is dropped. Then anything that looks like
/// an address, a place on the disk or a long number is taken out too.
pub fn plain(text: &str) -> String {
    let mut end = text.len();
    let mut before = ' ';
    for (at, c) in text.char_indices() {
        // The one in "can't" is not a quote.
        let quote = matches!(c, '"' | '`' | '“' | '‘' | '«' | '[') || c == '\'' && !before.is_alphanumeric();
        if quote || c.is_control() {
            end = at;
            break;
        }
        before = c;
    }
    let kept: Vec<&str> = text[..end].split_whitespace().map(|word| if is_private(word) { "(left out)" } else { word }).collect();
    let mut kept: String = kept.join(" ").chars().take(240).collect();
    if end < text.len() {
        kept.push('…');
    }
    kept
}

fn is_private(word: &str) -> bool {
    let code = word.contains("0x");
    let digits = word.chars().filter(char::is_ascii_digit).count();
    let dotted = word.trim_matches(|c: char| !c.is_alphanumeric()).split('.').filter(|part| !part.is_empty()).count() > 1;
    // Codes from Windows are long, and are negative or begin with 0x.
    word.contains(['@', '/', '\\']) || dotted || digits > 5 && !code && !word.starts_with('-') || word.chars().count() > 60
}

fn write(text: &str) {
    let Some(log) = LOG.get() else { return };
    let mut again = 0;
    if let Ok(mut seen) = log.again.lock() {
        seen.retain(|_, (at, times)| at.elapsed() < QUIET || *times > 0);
        match seen.get_mut(text) {
            Some((at, times)) if at.elapsed() < QUIET => {
                *times += 1;
                return;
            }
            Some((at, times)) => (*at, again) = (Instant::now(), std::mem::take(times)),
            None => {
                seen.insert(text.to_owned(), (Instant::now(), 0));
            }
        }
    }
    let path = log.folder.join(NOW);
    if fs::metadata(&path).is_ok_and(|about| about.len() > LARGEST) {
        let _ = fs::rename(&path, log.folder.join(BEFORE));
    }
    let more = if again > 0 { format!(" (and {again} more times before this)") } else { String::new() };
    // In one piece, because several parts of Companion write here at once.
    let line = format!("{} {:<8} {text}{more}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"), log.who);
    if let Ok(mut file) = fs::File::options().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}

/// Everything that has been written down, oldest first.
pub fn read(folder: &Path) -> String {
    [BEFORE, NOW].iter().filter_map(|name| fs::read(folder.join(name)).ok()).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// For the tests that stop on purpose, so that one is not in the notes of another.
    static ALONE: Mutex<()> = Mutex::new(());

    #[test]
    fn nothing_of_the_users_is_kept_from_a_reason() {
        let secret = "Margaret";
        let bytes = String::from_utf8(vec![77, 97, 114, 255]).unwrap_err();
        let parsed = serde_json::from_str::<u32>("\"Margaret\"").unwrap_err();
        let missing = std::io::Error::new(std::io::ErrorKind::NotFound, "/home/margaret/Letter to Margaret.txt");
        // Once the notes have begun, every fault in this process is written in them.
        let _alone = ALONE.lock().unwrap_or_else(|held| held.into_inner());
        let cut = std::panic::catch_unwind(|| {
            let words = "é Margaret";
            words[1..].to_owned()
        })
        .unwrap_err();
        let cut = cut.downcast_ref::<String>().cloned().unwrap_or_default();
        for reason in [format!("{bytes:?}"), format!("{parsed:?}"), format!("{missing:?}"), cut, format!("called `Result::unwrap()` on an `Err` value: {secret:?}")] {
            let kept = plain(&reason);
            assert!(!kept.to_lowercase().contains("margaret") && !kept.contains("77"), "{reason} became {kept}");
        }
        for (before, after) in [
            ("no answer from jean@example.com today", "no answer from (left out) today"),
            ("cannot open C:\\Users\\Jean\\bank.pdf now", "cannot open (left out) now"),
            ("mail.example.org did not answer", "(left out) did not answer"),
            ("account 12345678 is closed", "account (left out) is closed"),
            ("it can't be read", "it can't be read"),
        ] {
            assert_eq!(plain(before), after);
        }
    }

    #[test]
    fn what_helps_is_kept() {
        // Each system has its own number for a full disk.
        let full = if cfg!(windows) { 112 } else { 28 };
        assert_eq!(plain(&format!("{:?}", std::io::Error::from_raw_os_error(full))).split(", message").next(), Some(format!("Os {{ code: {full}, kind: StorageFull").as_str()));
        assert_eq!(plain("Error { code: HRESULT(0x80070005), message: \"Access is denied.\" }"), "Error { code: HRESULT(0x80070005), message:…");
        assert_eq!(plain("index out of bounds: the len is 3 but the index is 7"), "index out of bounds: the len is 3 but the index is 7");
    }

    /// The notes belong to the whole program, so one test does all of this.
    #[test]
    fn faults_are_written_down_and_repeats_are_counted() {
        let folder = tempfile::tempdir().unwrap();
        let _alone = ALONE.lock().unwrap_or_else(|held| held.into_inner());
        start(folder.path(), "test");
        // The notes take the place of what Rust prints, and a failed test has to say why.
        let ours = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            ours(info);
            eprintln!("{info}");
        }));
        for _ in 0..500 {
            note("the same thing");
        }
        number("the server answered", 503);
        choice("page", &Some("Margaret"));
        fault("saving", &std::io::Error::from_raw_os_error(28));
        let _ = Err::<(), _>(std::io::Error::from_raw_os_error(13)).inspect_err(because("opening"));
        let _ = std::panic::catch_unwind(|| panic!("a fault about {:?}", "Margaret"));
        let notes = read(folder.path());
        assert_eq!(notes.matches("the same thing").count(), 1, "{notes}");
        for wanted in ["the server answered: 503", "page Some\n", "FAILED saving: Os { code: 28", "FAILED opening: Os { code: 13", "STOPPED at crates/core/src/log.rs:", "a fault about…"] {
            assert!(notes.contains(wanted), "{wanted} is not in {notes}");
        }
        assert!(!notes.contains("Margaret"), "{notes}");
        // Old notes make room for new ones.
        fs::write(folder.path().join(NOW), "x".repeat(LARGEST as usize + 1)).unwrap();
        note("after that");
        assert!(folder.path().join(BEFORE).exists() && fs::metadata(folder.path().join(NOW)).unwrap().len() < 200);
        assert!(read(folder.path()).ends_with("after that\n"));
    }
}
