//! Copying the user's own files. Nothing is ever written over: a file that is
//! already there is left alone, and a different one with the same name gets a
//! number after it.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{Receiver, channel},
    },
};

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// Where each new file went, and where it came from.
    pub copied: Vec<(PathBuf, PathBuf)>,
    pub already_there: usize,
    pub failed: Vec<PathBuf>,
    pub stopped: bool,
}

/// How far a copy has got, readable while it runs.
#[derive(Default)]
pub struct Progress {
    pub files: AtomicUsize,
    pub bytes: AtomicU64,
    pub stop: AtomicBool,
}

/// Brings one file off something that ordinary file calls can't read, such as a
/// camera, and writes it whole to the second place.
pub type Bring = fn(&Path, &Path, &Progress) -> io::Result<()>;

pub struct Job {
    pub total: usize,
    pub progress: Arc<Progress>,
    result: Receiver<Done>,
}

impl Job {
    /// Copies on another thread, so the screen never freezes.
    pub fn start(files: Vec<PathBuf>, to: PathBuf, bring: Option<Bring>, finished: impl FnOnce() + Send + 'static) -> Self {
        let progress = Arc::new(Progress::default());
        let (send, result) = channel();
        let (total, shared) = (files.len(), progress.clone());
        std::thread::spawn(move || {
            let _ = send.send(copy_by(&files, &to, bring, &shared));
            finished();
        });
        Self { total, progress, result }
    }

    pub fn finished(&self) -> Option<Done> {
        self.result.try_recv().ok()
    }

    pub fn done_so_far(&self) -> usize {
        self.progress.files.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        self.progress.stop.store(true, Ordering::Relaxed);
    }
}

pub fn copy_all(files: &[PathBuf], to: &Path, progress: &Progress) -> Done {
    copy_by(files, to, None, progress)
}

fn copy_by(files: &[PathBuf], to: &Path, bring: Option<Bring>, progress: &Progress) -> Done {
    let one = |file: &Path| match bring {
        Some(bring) => bring_one(file, to, bring, progress),
        None => copy_one(file, to, progress),
    };
    let mut done = Done::default();
    let ready = fs::create_dir_all(to).is_ok();
    for file in files {
        if progress.stop.load(Ordering::Relaxed) {
            done.stopped = true;
            break;
        }
        match if ready { one(file) } else { Err(io::ErrorKind::PermissionDenied.into()) } {
            Ok(Some(new)) => done.copied.push((new, file.clone())),
            Ok(None) => done.already_there += 1,
            Err(_) if progress.stop.load(Ordering::Relaxed) => done.stopped = true,
            Err(_) => done.failed.push(file.clone()),
        }
        progress.files.fetch_add(1, Ordering::Relaxed);
    }
    done
}

/// `None` means that the same file was already there.
fn copy_one(from: &Path, folder: &Path, progress: &Progress) -> io::Result<Option<PathBuf>> {
    let name = from.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let Some(to) = free_place(folder, name.as_ref(), |there| same_file(from, there)) else { return Ok(None) };
    copy_file(from, &to, progress)?;
    Ok(Some(to))
}

/// It has to be here before it can be compared with what is there already.
fn bring_one(from: &Path, folder: &Path, bring: Bring, progress: &Progress) -> io::Result<Option<PathBuf>> {
    let name = from.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let part = folder.join(format!(".{}.copying", name.to_string_lossy()));
    let result = bring(from, &part, progress).and_then(|()| {
        let Some(to) = free_place(folder, name.as_ref(), |there| same_file(&part, there)) else { return Ok(None) };
        fs::rename(&part, &to)?;
        Ok(Some(to))
    });
    if !matches!(result, Ok(Some(_))) {
        let _ = fs::remove_file(&part);
    }
    result
}

/// The first unused name: "Garden.jpg", then "Garden 2.jpg". `None` if one of
/// those already holds what would be put there.
pub fn free_place(folder: &Path, name: &Path, is_same: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let end = name.extension().map(|ext| format!(".{}", ext.to_string_lossy())).unwrap_or_default();
    for number in 1.. {
        let path = if number == 1 { folder.join(name) } else { folder.join(format!("{stem} {number}{end}")) };
        if path.symlink_metadata().is_err() {
            return Some(path);
        }
        if is_same(&path) {
            return None;
        }
    }
    None
}

/// Compared in full only when the sizes match.
pub fn same_file(a: &Path, b: &Path) -> bool {
    let size = |path: &Path| fs::metadata(path).ok().filter(fs::Metadata::is_file).map(|meta| meta.len());
    if size(a).is_none() || size(a) != size(b) {
        return false;
    }
    let (Ok(a), Ok(b)) = (fs::File::open(a), fs::File::open(b)) else { return false };
    let (mut a, mut b) = (io::BufReader::with_capacity(1 << 16, a), io::BufReader::with_capacity(1 << 16, b));
    loop {
        use io::BufRead;
        let (Ok(x), Ok(y)) = (a.fill_buf(), b.fill_buf()) else { return false };
        let count = x.len().min(y.len());
        if count == 0 {
            return x.len() == y.len();
        }
        if x[..count] != y[..count] {
            return false;
        }
        a.consume(count);
        b.consume(count);
    }
}

/// Written under another name first, so that pulling a drive out half way never
/// leaves something that looks like a good file.
pub fn copy_file(from: &Path, to: &Path, progress: &Progress) -> io::Result<()> {
    use io::{Read, Write};
    let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let part = to.with_file_name(format!(".{name}.copying"));
    let copy = || {
        let mut input = fs::File::open(from)?;
        let mut output = fs::File::create(&part)?;
        let mut buffer = vec![0; 1 << 18];
        loop {
            if progress.stop.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let count = input.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            output.write_all(&buffer[..count])?;
            progress.bytes.fetch_add(count as u64, Ordering::Relaxed);
        }
        output.sync_all()?;
        if let Ok(changed) = input.metadata().and_then(|meta| meta.modified()) {
            // Photographs keep their date. Some phones and drives refuse, which is fine.
            let _ = output.set_modified(changed);
        }
        drop(output);
        fs::rename(&part, to)
    };
    let result = copy();
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

/// Moves a file, copying it first if it is on another drive.
pub fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if to.symlink_metadata().is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    copy_file(from, to, &Progress::default())?;
    fs::remove_file(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_ever_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("camera"), dir.path().join("pictures"));
        fs::create_dir_all(&from).unwrap();
        fs::create_dir_all(&to).unwrap();
        fs::write(from.join("a.jpg"), b"new").unwrap();
        fs::write(from.join("b.jpg"), b"same").unwrap();
        fs::write(to.join("a.jpg"), b"old").unwrap();
        fs::write(to.join("b.jpg"), b"same").unwrap();
        let files = vec![from.join("a.jpg"), from.join("b.jpg"), from.join("missing.jpg")];
        let done = copy_all(&files, &to, &Progress::default());
        assert_eq!(done.copied, [(to.join("a 2.jpg"), from.join("a.jpg"))]);
        assert_eq!((done.already_there, done.failed.len()), (1, 1));
        assert_eq!(fs::read(to.join("a.jpg")).unwrap(), b"old");
        assert_eq!(fs::read(to.join("a 2.jpg")).unwrap(), b"new");
        // Asking again changes nothing.
        let again = copy_all(&files, &to, &Progress::default());
        assert_eq!((again.copied.len(), again.already_there), (0, 2));
        assert_eq!(fs::read_dir(&to).unwrap().count(), 3);
    }

    #[test]
    fn what_is_brought_is_compared_and_kept_whole() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.jpg"), b"other").unwrap();
        let bring: Bring = |from, to, _| {
            fs::write(to, b"half")?;
            if from.ends_with("loose.jpg") { Err(io::ErrorKind::NotConnected.into()) } else { fs::write(to, b"lake") }
        };
        let files = [PathBuf::from("/camera/a.jpg"), PathBuf::from("/camera/loose.jpg")];
        let done = copy_by(&files, dir.path(), Some(bring), &Progress::default());
        assert_eq!((done.copied, done.failed), (vec![(dir.path().join("a 2.jpg"), files[0].clone())], vec![files[1].clone()]));
        assert_eq!(fs::read(dir.path().join("a.jpg")).unwrap(), b"other");
        assert_eq!(copy_by(&files[..1], dir.path(), Some(bring), &Progress::default()).already_there, 1);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn stopping_leaves_no_half_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a"), b"x").unwrap();
        let progress = Progress::default();
        progress.stop.store(true, Ordering::Relaxed);
        let to = dir.path().join("to");
        assert!(copy_all(&[dir.path().join("a")], &to, &progress).stopped);
        assert!(copy_file(&dir.path().join("a"), &to.join("a"), &progress).is_err());
        assert_eq!(fs::read_dir(to).unwrap().count(), 0);
    }
}
