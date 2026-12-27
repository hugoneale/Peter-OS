//! Folders of photographs inside Pictures. They are ordinary folders, so nothing
//! is locked into Companion.

use crate::{
    copying::{self, free_place, move_file, same_file},
    files::{Item, Kind},
};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Album {
    pub path: PathBuf,
    pub name: String,
    pub count: usize,
    /// The newest photograph.
    pub cover: Option<Item>,
}

/// Every folder inside Pictures that holds photographs, and the empty ones made
/// here. `photos` is the list already found, newest first.
pub fn list(pictures: &Path, photos: &[Item]) -> Vec<Album> {
    let mut albums: BTreeMap<PathBuf, Album> = BTreeMap::new();
    let new = |path: &Path| Album { path: path.into(), name: name(pictures, path), count: 0, cover: None };
    for entry in fs::read_dir(pictures).into_iter().flatten().flatten() {
        let hidden = entry.file_name().to_string_lossy().starts_with('.');
        if !hidden && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            albums.insert(entry.path(), new(&entry.path()));
        }
    }
    for item in photos.iter().filter(|item| item.kind == Kind::Photo) {
        let Some(folder) = item.path.parent().filter(|folder| *folder != pictures && folder.starts_with(pictures)) else { continue };
        let album = albums.entry(folder.into()).or_insert_with(|| new(folder));
        album.count += 1;
        album.cover.get_or_insert_with(|| item.clone());
    }
    // A folder that only holds other albums is not one itself.
    let parents: Vec<PathBuf> = albums.keys().filter_map(|path| path.parent().map(Path::to_owned)).collect();
    albums.retain(|path, album| album.count > 0 || !parents.contains(path));
    let mut albums: Vec<Album> = albums.into_values().collect();
    albums.sort_by_key(|album| album.name.to_lowercase());
    albums
}

/// "Christmas 2025", or "Holidays › Wales" for a folder inside another.
fn name(pictures: &Path, folder: &Path) -> String {
    let inside = folder.strip_prefix(pictures).unwrap_or(folder);
    inside.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join(" › ")
}

/// Each part of where a folder is, for the row at the top: Pictures, then the rest.
pub fn place(pictures: &Path, folder: &Path) -> Vec<(String, PathBuf)> {
    let mut path = pictures.to_owned();
    let mut parts = vec![(pictures.file_name().unwrap_or_default().to_string_lossy().into_owned(), path.clone())];
    for part in folder.strip_prefix(pictures).unwrap_or(Path::new("")) {
        path.push(part);
        parts.push((part.to_string_lossy().into_owned(), path.clone()));
    }
    parts
}

/// A name that works as a folder here, on a USB stick and on Windows.
fn folder_name(name: &str) -> Result<String, String> {
    let clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_matches(['.', ' ']);
    if clean.is_empty() { Err("Please type a name for the folder first.".into()) } else { Ok(clean.chars().take(80).collect()) }
}

pub fn create(pictures: &Path, name: &str) -> Result<PathBuf, String> {
    let name = folder_name(name)?;
    let path = pictures.join(&name);
    if path.exists() {
        return Err(format!("There is already a folder called “{name}”."));
    }
    fs::create_dir_all(&path).map(|()| path).map_err(|_| "I could not make that folder. The disk may be full.".into())
}

pub fn rename(album: &Path, name: &str) -> Result<PathBuf, String> {
    let name = folder_name(name)?;
    let path = album.with_file_name(&name);
    if path == album {
        return Ok(path);
    }
    if path.exists() && !same_folder(&path, album) {
        return Err(format!("There is already a folder called “{name}”."));
    }
    fs::rename(album, &path).map(|()| path).map_err(|_| "I could not change that name.".into())
}

/// Changing only capital letters finds the same folder on some drives.
fn same_folder(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// What was moved: where it is now, and where it was.
#[derive(Default, Debug, Clone)]
pub struct Moved(pub Vec<(PathBuf, PathBuf)>);

pub fn add(photos: &[PathBuf], album: &Path, moving: bool) -> (Moved, usize) {
    if !moving {
        let done = copying::copy_all(photos, album, &copying::Progress::default());
        return (Moved::default(), done.failed.len());
    }
    let (mut moved, mut failed) = (Moved::default(), 0);
    for photo in photos.iter().filter(|photo| photo.parent() != Some(album)) {
        match put_in(photo, album) {
            Ok(place) => moved.0.push((place, photo.clone())),
            Err(_) => failed += 1,
        }
    }
    (moved, failed)
}

/// Both are kept even if they are the same, so that Undo always works.
fn put_in(photo: &Path, folder: &Path) -> io::Result<PathBuf> {
    let name = photo.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let place = free_place(folder, name.as_ref(), |_| false).ok_or(io::ErrorKind::AlreadyExists)?;
    move_file(photo, &place).map(|()| place)
}

/// Puts moved photographs back. Returns how many could not go back.
pub fn undo(moved: Moved) -> usize {
    let back = |(now, before): &(PathBuf, PathBuf)| {
        before.parent().is_some_and(|folder| fs::create_dir_all(folder).is_ok()) && move_file(now, before).is_ok()
    };
    moved.0.iter().filter(|pair| !back(pair)).count()
}

/// Takes an album away and leaves its photographs in Pictures. If the folder
/// holds anything else, that stays where it is.
pub fn remove(album: &Path, pictures: &Path) -> Result<Moved, String> {
    let mut moved = Moved::default();
    for entry in fs::read_dir(album).map_err(|_| "I can't find that folder any more.".to_owned())?.flatten() {
        let path = entry.path();
        if path.is_file() && Kind::of(&path) == Some(Kind::Photo) {
            match put_in(&path, pictures) {
                Ok(place) => moved.0.push((place, path)),
                Err(_) => {
                    undo(moved);
                    return Err("I could not move the photographs out, so I have left the folder as it was.".into());
                }
            }
        }
    }
    // Fails, and so changes nothing, when something else is inside.
    let _ = fs::remove_dir(album);
    Ok(moved)
}

/// Photographs that are not anywhere in Pictures yet.
pub fn not_yet_copied(found: &[Item], photos: &[Item]) -> Vec<PathBuf> {
    let mut sizes: BTreeMap<u64, Vec<&Path>> = BTreeMap::new();
    let size = |path: &Path| fs::metadata(path).map(|meta| meta.len()).unwrap_or_default();
    for item in photos {
        sizes.entry(size(&item.path)).or_default().push(&item.path);
    }
    let is_new = |path: &Path| !sizes.get(&size(path)).is_some_and(|same| same.iter().any(|there| same_file(path, there)));
    found.iter().filter(|item| is_new(&item.path)).map(|item| item.path.clone()).collect()
}

/// A photograph on a camera that is slow to read, as the camera tells it.
#[derive(Clone, Debug)]
pub struct Seen {
    pub path: PathBuf,
    pub size: Option<u64>,
    pub changed: Option<SystemTime>,
}

/// The same for a camera. One with the same size and time as a picture that is here
/// has been copied before. `same` reads a whole one, and is asked only when the time
/// does not settle it.
pub fn not_yet_brought(found: &[Seen], photos: &[Item], same: impl Fn(&Path, &Path) -> io::Result<bool>) -> io::Result<Vec<PathBuf>> {
    let mut sizes: BTreeMap<u64, Vec<(&Path, Option<SystemTime>)>> = BTreeMap::new();
    let mut names: BTreeMap<String, Vec<Option<SystemTime>>> = BTreeMap::new();
    let name = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    for item in photos {
        let Ok(about) = fs::metadata(&item.path) else { continue };
        sizes.entry(about.len()).or_default().push((&item.path, about.modified().ok()));
        names.entry(name(&item.path)).or_default().push(about.modified().ok());
    }
    // Memory cards keep the time to the nearest two seconds.
    let close = |a: Option<SystemTime>, b: Option<SystemTime>| a.zip(b).is_some_and(|(a, b)| a.duration_since(b).unwrap_or_else(|other| other.duration()) <= Duration::from_secs(2));
    let mut new = Vec::new();
    for one in found {
        let here = match one.size {
            // Films too large for the camera to measure are known by name and time.
            None => names.get(&name(&one.path)).is_some_and(|times| times.iter().any(|time| close(*time, one.changed))),
            Some(size) => {
                let alike = sizes.get(&size).map(Vec::as_slice).unwrap_or_default();
                let mut here = alike.iter().any(|(_, time)| close(*time, one.changed));
                for (path, _) in alike {
                    here = here || same(&one.path, path)?;
                }
                here
            }
        };
        if !here {
            new.push(one.path.clone());
        }
    }
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::scan;

    fn photo(path: PathBuf, words: &[u8]) -> PathBuf {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, words).unwrap();
        path
    }

    #[test]
    fn folders_are_albums_and_moving_can_be_undone() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = dir.path().join("Pictures");
        let loose = photo(pictures.join("a.jpg"), b"1");
        photo(pictures.join("Holidays/Wales/a.jpg"), b"2");
        let names = |pictures: &Path| list(pictures, &scan(&[pictures.into()])).iter().map(|a| format!("{} {}", a.name, a.count)).collect::<Vec<_>>();
        assert_eq!(names(&pictures), ["Holidays › Wales 1"]);

        let album = create(&pictures, " Christmas: 2025/ ").unwrap();
        assert_eq!(album, pictures.join("Christmas 2025"));
        assert!(create(&pictures, "Christmas 2025").is_err() && create(&pictures, "../").is_err());
        let (moved, failed) = add(&[loose.clone(), pictures.join("Holidays/Wales/a.jpg")], &album, true);
        assert_eq!((moved.0.len(), failed), (2, 0));
        assert_eq!(names(&pictures), ["Christmas 2025 2", "Holidays 0"]);
        assert_eq!(undo(moved), 0);
        assert_eq!(fs::read(&loose).unwrap(), b"1");

        add(&[loose.clone()], &album, false);
        assert!(loose.exists() && album.join("a.jpg").exists());
        let album = rename(&album, "Christmas").unwrap();
        fs::write(album.join("notes.txt"), b"keep").unwrap();
        remove(&album, &pictures).unwrap();
        assert!(pictures.join("a 2.jpg").exists() && album.join("notes.txt").exists());
    }

    #[test]
    fn only_new_photographs_are_offered() {
        let dir = tempfile::tempdir().unwrap();
        photo(dir.path().join("Pictures/x/renamed.jpg"), b"same");
        photo(dir.path().join("Camera/1.jpg"), b"same");
        let new = photo(dir.path().join("Camera/2.jpg"), b"diff");
        let (there, camera) = (scan(&[dir.path().join("Pictures")]), scan(&[dir.path().join("Camera")]));
        assert_eq!(not_yet_copied(&camera, &there), [new]);
    }

    #[test]
    fn a_camera_is_only_read_when_the_time_does_not_settle_it() {
        let dir = tempfile::tempdir().unwrap();
        let time = |seconds| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
        for (name, words, when) in [("a.jpg", b"lake", 1_000_000), ("b.jpg", b"boat", 2_000_000)] {
            let path = photo(dir.path().join(name), words);
            fs::File::options().write(true).open(path).unwrap().set_modified(time(when).unwrap()).unwrap();
        }
        let here = scan(&[dir.path().into()]);
        let seen = |name: &str, size, changed| Seen { path: Path::new("/camera").join(name), size, changed };
        let found = [seen("1.jpg", Some(4), time(1_000_001)), seen("2.jpg", Some(4), time(9)), seen("3.jpg", Some(4), None), seen("4.jpg", Some(5), time(1_000_000)), seen("B.JPG", None, time(2_000_000)), seen("c.jpg", None, time(2_000_000))];
        let asked = std::cell::RefCell::new(Vec::new());
        let new = not_yet_brought(&found, &here, |one, _| {
            asked.borrow_mut().push(one.to_owned());
            Ok(one.ends_with("2.jpg"))
        });
        assert_eq!(new.unwrap(), ["/camera/3.jpg", "/camera/4.jpg", "/camera/c.jpg"].map(PathBuf::from));
        assert!(asked.borrow().iter().all(|path| path.ends_with("2.jpg") || path.ends_with("3.jpg")));
        assert!(not_yet_brought(&found, &here, |_, _| Err(io::ErrorKind::NotConnected.into())).is_err());
    }

    #[test]
    fn the_place_is_shown_from_pictures_down() {
        let parts = place(Path::new("/h/Pictures"), Path::new("/h/Pictures/Holidays/Wales"));
        let names: Vec<_> = parts.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["Pictures", "Holidays", "Wales"]);
        assert_eq!(parts[1].1, Path::new("/h/Pictures/Holidays"));
    }
}
