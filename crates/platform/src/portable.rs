//! Cameras and phones that have no drive letter and no folder of their own. Each
//! one that is opened gets a pretend folder here, whose paths only mean something
//! to this file. There is no way to change or delete anything on them from here.

use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::SystemTime,
};

/// Verbatim on Windows, so that nothing there takes it for a real file.
const TOP: &str = if cfg!(windows) { r"\\?\Companion-device" } else { "/companion-device" };
/// Said by cameras when a file is too large for the number they count with.
const TOO_LARGE_TO_SAY: u64 = u32::MAX as u64;
const DEEPEST: usize = 10;
const MOST: usize = 50_000;

/// One file or folder, as the device tells it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// Only means something to the device.
    pub id: String,
    pub name: String,
    pub folder: bool,
    pub hidden: bool,
    pub size: Option<u64>,
    pub changed: Option<SystemTime>,
}

/// A device that is open. Everything here may be slow.
pub trait Store: Send + Sync {
    /// What is in a folder, or at the very top without one.
    fn inside(&self, folder: Option<&str>) -> io::Result<Vec<Told>>;
    fn read(&self, id: &str) -> io::Result<Box<dyn Read + '_>>;
    /// The small picture that cameras keep with each photograph.
    fn small_picture(&self, id: &str) -> io::Result<Vec<u8>>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub folder: bool,
    /// `None` if the device does not say, or can't count that far.
    pub size: Option<u64>,
    pub changed: Option<SystemTime>,
}

struct Opened {
    device: String,
    store: Arc<dyn Store>,
    known: HashMap<PathBuf, Told>,
}

#[derive(Default)]
struct All {
    count: u32,
    open: HashMap<PathBuf, Opened>,
}

static ALL: Mutex<Option<All>> = Mutex::new(None);

fn all() -> MutexGuard<'static, Option<All>> {
    ALL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether this path is on a camera or phone, so that ordinary file calls can't read it.
pub fn holds(path: &Path) -> bool {
    path.starts_with(TOP)
}

/// Gives an open device its pretend folder. An older one for the same device is closed.
pub fn add(device: &str, store: Arc<dyn Store>) -> PathBuf {
    let mut all = all();
    let all = all.get_or_insert_default();
    all.open.retain(|_, opened| opened.device != device);
    // A new number each time, so that nothing remembered from before is mixed up with it.
    all.count += 1;
    let top = Path::new(TOP).join(all.count.to_string());
    all.open.insert(top.clone(), Opened { device: device.to_owned(), store, known: HashMap::new() });
    top
}

/// Lets go of every device that `keep` does not want.
pub fn close(keep: impl Fn(&str) -> bool) {
    if let Some(all) = all().as_mut() {
        all.open.retain(|_, opened| keep(&opened.device));
    }
}

fn gone() -> io::Error {
    io::ErrorKind::NotConnected.into()
}

fn find(path: &Path) -> io::Result<(Arc<dyn Store>, Option<Told>)> {
    let all = all();
    let (top, opened) = all.as_ref().and_then(|all| all.open.iter().find(|(top, _)| path.starts_with(top))).ok_or_else(gone)?;
    if path == top {
        return Ok((opened.store.clone(), None));
    }
    let told = opened.known.get(path).cloned().ok_or(io::ErrorKind::NotFound)?;
    Ok((opened.store.clone(), Some(told)))
}

/// A name that is safe as a file on any computer, whatever the device says.
fn safe_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let clean = clean.trim().trim_end_matches(['.', ' ']);
    if clean.is_empty() { "No name".into() } else { clean.into() }
}

/// What is in a folder on the device, without what it keeps for itself.
pub fn list(folder: &Path) -> io::Result<Vec<Found>> {
    let (store, told) = find(folder)?;
    if told.as_ref().is_some_and(|told| !told.folder) {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let inside = store.inside(told.as_ref().map(|told| told.id.as_str()))?;
    let mut known = HashMap::new();
    let mut found = Vec::new();
    let mut names = HashMap::<String, u32>::new();
    for told in inside {
        let name = safe_name(&told.name);
        // Canon's cameras keep notes for themselves beside the photographs.
        if told.hidden || name.starts_with('.') || told.folder && name.eq_ignore_ascii_case("CANONMSC") {
            continue;
        }
        // Phones may have two things with one name in the same folder.
        let mut path = folder.join(&name);
        loop {
            let count = names.entry(path.to_string_lossy().to_lowercase()).or_default();
            *count += 1;
            if *count == 1 {
                break;
            }
            let (count, name) = (*count, Path::new(&name));
            let end = name.extension().map(|end| format!(".{}", end.to_string_lossy())).unwrap_or_default();
            path = folder.join(format!("{} {count}{end}", name.file_stem().unwrap_or_default().to_string_lossy()));
        }
        found.push(Found { path: path.clone(), folder: told.folder, size: told.size.filter(|size| *size < TOO_LARGE_TO_SAY), changed: told.changed });
        known.insert(path, told);
    }
    if let Some(opened) = all().as_mut().and_then(|all| all.open.iter_mut().find(|(top, _)| folder.starts_with(top))) {
        opened.1.known.extend(known);
    }
    Ok(found)
}

/// Where to begin looking. Cameras keep their photographs a few folders down, and
/// nobody needs to know that.
pub fn first_folder(top: &Path) -> io::Result<PathBuf> {
    let mut here = top.to_owned();
    for _ in 0..4 {
        let inside = list(&here)?;
        let photos = inside.iter().find(|one| one.folder && one.path.file_name().is_some_and(|name| name.eq_ignore_ascii_case("DCIM")));
        let only = inside.first().filter(|one| one.folder && inside.len() == 1);
        match photos.or(only) {
            Some(next) => here.clone_from(&next.path),
            None => break,
        }
    }
    Ok(here)
}

/// Every file in a folder and the folders inside it. It fails if the device stops
/// answering, because a list with some missing would look like a whole one.
pub fn every_file(folder: &Path) -> io::Result<Vec<Found>> {
    let mut found = Vec::new();
    let mut waiting = vec![(folder.to_owned(), 0)];
    while let Some((folder, depth)) = waiting.pop() {
        for one in list(&folder)? {
            if !one.folder {
                found.push(one);
            } else if depth < DEEPEST && !is_for_programs(&one.path) {
                waiting.push((one.path, depth + 1));
            }
        }
        if found.len() > MOST {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
    }
    Ok(found)
}

/// Where Android's programs keep their own things. It is large, and closed to us.
fn is_for_programs(path: &Path) -> bool {
    let name = |path: Option<&Path>| path.and_then(Path::file_name).map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    name(path.parent()) == "android" && matches!(name(Some(path)).as_str(), "data" | "obb")
}

/// Copies one file off the device. `go_on` is told how much came each time, and
/// stops the copy by answering no. A file that did not come whole is an error.
pub fn fetch(path: &Path, to: &Path, go_on: impl Fn(u64) -> bool) -> io::Result<()> {
    let (store, told) = find(path)?;
    let told = told.filter(|told| !told.folder).ok_or(io::ErrorKind::IsADirectory)?;
    let mut input = store.read(&told.id)?;
    let mut output = fs::File::create(to)?;
    let mut buffer = vec![0; 1 << 18];
    let mut length = 0;
    loop {
        if !go_on(0) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        output.write_all(&buffer[..count])?;
        length += count as u64;
        go_on(count as u64);
    }
    if told.size.is_some_and(|size| size < TOO_LARGE_TO_SAY && size != length) {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    if let Some(changed) = told.changed {
        // Photographs keep their date, which is also how they are known next time.
        let _ = output.set_modified(changed);
    }
    output.sync_all()
}

pub fn small_picture(path: &Path) -> Option<Vec<u8>> {
    let (store, told) = find(path).ok()?;
    store.small_picture(&told.filter(|told| !told.folder)?.id).ok()
}

/// Whether something plugged in by USB takes pictures, or is a phone or tablet.
/// Makers' numbers come first, because many cameras do not say "camera".
#[cfg(any(windows, test))]
pub(crate) fn is_camera(id: &str, name: &str) -> bool {
    /// Canon, Nikon, Olympus, Fujifilm, Kodak, Pentax and Ricoh, GoPro, Leica,
    /// Casio, Panasonic, and Sony, whose phones have a different number.
    const MAKERS: [&str; 12] = ["04A9", "04B0", "07B4", "04CB", "040A", "0A17", "25FB", "2672", "1A98", "07CF", "04DA", "054C"];
    let (id, name) = (id.to_ascii_uppercase(), name.to_lowercase());
    let maker = id.split("VID_").nth(1).and_then(|rest| rest.get(..4)).unwrap_or_default();
    let says = ["camera", "canon", "powershot", "ixus", "eos", "nikon", "coolpix", "lumix", "olympus", "finepix", "fujifilm", "easyshare", "cyber-shot", "gopro"];
    MAKERS.contains(&maker) || name.split(|c: char| !c.is_alphanumeric() && c != '-').any(|word| says.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Each one is a name, what holds it, and the words in it. Folders have none.
    struct Pretend(Vec<(&'static str, Option<usize>, Option<&'static [u8]>)>);

    impl Store for Pretend {
        fn inside(&self, folder: Option<&str>) -> io::Result<Vec<Told>> {
            let folder = folder.map(|id| id.parse::<usize>().unwrap());
            let one = |(at, (name, _, words)): (usize, &(&str, Option<usize>, Option<&[u8]>))| Told {
                id: at.to_string(),
                name: (*name).into(),
                folder: words.is_none(),
                hidden: *name == "secret.jpg",
                // One that says it is longer than it is, as when the lead comes loose.
                size: words.map(|words| words.len() as u64 + u64::from(*name == "broken.jpg")),
                changed: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)),
            };
            Ok(self.0.iter().enumerate().filter(|(_, (_, within, _))| *within == folder).map(one).collect())
        }
        fn read(&self, id: &str) -> io::Result<Box<dyn Read + '_>> {
            Ok(Box::new(self.0[id.parse::<usize>().unwrap()].2.unwrap()))
        }
        fn small_picture(&self, _: &str) -> io::Result<Vec<u8>> {
            Ok(vec![1])
        }
    }

    fn camera() -> Arc<Pretend> {
        Arc::new(Pretend(vec![
            ("SD", None, None),
            ("DCIM", Some(0), None),
            ("MISC", Some(0), None),
            ("100CANON", Some(1), None),
            ("101CANON", Some(1), None),
            ("IMG_0001.JPG", Some(3), Some(b"lake")),
            ("img_0001.jpg", Some(3), Some(b"boat")),
            ("../../evil.jpg", Some(3), Some(b"x")),
            ("secret.jpg", Some(3), Some(b"x")),
            ("broken.jpg", Some(4), Some(b"half")),
            ("CANONMSC", Some(1), None),
        ]))
    }

    fn names(found: &[Found]) -> Vec<String> {
        found.iter().map(|one| one.path.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn a_camera_opens_at_its_photographs() {
        let top = add("canon a", camera());
        assert!(holds(&top) && !holds(Path::new("/home/me/Pictures")) && !top.exists());
        let first = first_folder(&top).unwrap();
        assert_eq!(first, top.join("SD/DCIM"));
        assert_eq!(names(&list(&first).unwrap()), ["100CANON", "101CANON"]);
        // Two with one name, one that tries to get out, and one that is hidden.
        let photos = list(&first.join("100CANON")).unwrap();
        assert_eq!(names(&photos), ["IMG_0001.JPG", "img_0001 2.jpg"]);
        assert_eq!(every_file(&top).unwrap().len(), 3);
        // Opened again, it has a new folder and the old one has gone.
        let again = add("canon a", camera());
        assert!(again != top && list(&top).is_err() && list(&again).is_ok());
        close(|device| device != "canon a");
        assert!(list(&again).is_err());
    }

    #[test]
    fn only_whole_files_are_fetched() {
        let dir = std::env::temp_dir().join(format!("companion-portable-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let top = add("canon b", camera());
        let files = every_file(&top).unwrap();
        let get = |name: &str| files.iter().find(|one| one.path.ends_with(name)).unwrap().path.clone();
        let to = dir.join("copy");
        fetch(&get("img_0001 2.jpg"), &to, |_| true).unwrap();
        assert_eq!(fs::read(&to).unwrap(), b"boat");
        assert_eq!(fs::metadata(&to).unwrap().modified().unwrap(), SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000));
        assert_eq!(fetch(&get("broken.jpg"), &to, |_| true).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(fetch(&get("IMG_0001.JPG"), &to, |_| false).unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert!(small_picture(&get("IMG_0001.JPG")).is_some() && small_picture(&top).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cameras_are_told_from_phones() {
        assert!(is_camera(r"\\?\usb#vid_04a9&pid_3270#5&1", "IXUS 185"));
        assert!(is_camera(r"\\?\usb#vid_9999&pid_1#5&1", "Digital Camera"));
        assert!(!is_camera(r"\\?\usb#vid_05ac&pid_12a8#0", "Apple iPhone"));
        assert!(!is_camera(r"\\?\usb#vid_04e8&pid_6860#r5", "Galaxy A15"));
        assert!(!is_camera(r"\\?\usb#vid_0fce&pid_1#r5", "Xperia 10"));
    }
}
