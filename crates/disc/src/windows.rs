//! Asks the drive itself, which any user of the computer may do for a disc.

use crate::{Disc, Drive, Song, Wave, listed, named, number};
use std::{
    io::{self, Read, Seek, SeekFrom},
    path::{Component, Path, Prefix},
};
use windows::{
    Win32::{
        Devices::Cdrom::{IOCTL_CDROM_RAW_READ, IOCTL_CDROM_READ_TOC, IOCTL_CDROM_READ_TOC_EX, RAW_READ_INFO, TRACK_MODE_TYPE},
        Foundation::{CloseHandle, GENERIC_READ, HANDLE},
        Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
        System::IO::DeviceIoControl,
    },
    core::HSTRING,
};

/// Room for the list of a hundred songs, and the end.
const LIST: usize = 804;
/// "Music", among the ways of reading a disc.
const SOUND: TRACK_MODE_TYPE = TRACK_MODE_TYPE(2);
/// Drives are told where to read as if each piece had 2048 bytes.
const COUNTED_AS: i64 = 2048;

struct Open {
    drive: HANDLE,
    /// The list of the disc that was in it.
    list: Vec<u8>,
}

// SAFETY: a handle can be used from any thread, and only one has it.
unsafe impl Send for Open {}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened below and closed once.
        let _ = unsafe { CloseHandle(self.drive) };
    }
}

fn letter(path: &Path) -> Option<char> {
    match path.components().next()? {
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(char::from(letter)),
            _ => None,
        },
        _ => None,
    }
}

fn gone() -> io::Error {
    io::ErrorKind::NotFound.into()
}

impl Open {
    fn new(path: &Path) -> io::Result<Self> {
        let name = format!("\\\\.\\{}:", letter(path).ok_or_else(gone)?);
        // SAFETY: the name outlives the call.
        let drive = unsafe { CreateFileW(&HSTRING::from(name), GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }?;
        let mut open = Self { drive, list: Vec::new() };
        open.list = open.list()?;
        Ok(open)
    }

    /// Sends one order, and returns how much came back.
    fn order<In>(&self, code: u32, with: Option<&In>, back: &mut [u8]) -> io::Result<usize> {
        let mut length = 0;
        // SAFETY: Windows is told the true size of both, and they outlive the call.
        unsafe {
            DeviceIoControl(self.drive, code, with.map(|with| std::ptr::from_ref(with).cast()), with.map_or(0, |_| size_of::<In>() as u32), Some(back.as_mut_ptr().cast()), back.len() as u32, Some(&mut length), None)
        }?;
        Ok(length as usize)
    }

    fn list(&self) -> io::Result<Vec<u8>> {
        let mut list = vec![0; LIST];
        let length = self.order::<()>(IOCTL_CDROM_READ_TOC, None, &mut list)?;
        list.truncate(length);
        Ok(list)
    }

    fn text(&self) -> Vec<u8> {
        // Five is the names, of the whole disc.
        let ask = [5u8, 0, 0, 0];
        let mut text = vec![0; 8192];
        let length = self.order(IOCTL_CDROM_READ_TOC_EX, Some(&ask), &mut text).unwrap_or(0);
        text.truncate(length);
        text
    }
}

impl Drive for Open {
    fn read(&mut self, at: u32, into: &mut [u8]) -> io::Result<()> {
        let ask = RAW_READ_INFO { DiskOffset: i64::from(at) * COUNTED_AS, SectorCount: (into.len() / crate::PIECE) as u32, TrackMode: SOUND };
        let length = self.order(IOCTL_CDROM_RAW_READ, Some(&ask), into)?;
        if length == into.len() { Ok(()) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
    }

    fn is_there(&mut self) -> bool {
        self.list().is_ok_and(|list| list == self.list)
    }
}

struct Image(std::fs::File);

impl Drive for Image {
    fn read(&mut self, at: u32, into: &mut [u8]) -> io::Result<()> {
        self.0.seek(SeekFrom::Start(u64::from(at) * crate::PIECE as u64))?;
        self.0.read_exact(into)
    }

    fn is_there(&mut self) -> bool {
        true
    }
}

/// Whether the disc in this drive has songs of this kind on it.
pub fn is_music(root: &Path) -> io::Result<bool> {
    Open::new(root).map(|open| !listed(&open.list).is_empty())
}

/// The songs on the disc in this drive. This can take some seconds.
pub fn songs(root: &Path) -> io::Result<Disc> {
    let open = Open::new(root)?;
    let songs = listed(&open.list);
    if songs.is_empty() {
        return Err(gone());
    }
    Ok(named(songs, &open.text()))
}

/// The sound of the song that a ".cda" file stands for.
pub fn open(path: &Path) -> io::Result<Wave> {
    // Computers for tests seldom have a drive, so a file can stand in for a disc with one song.
    if let Some(image) = std::env::var_os("COMPANION_DISC_IMAGE").filter(|_| cfg!(debug_assertions)) {
        let image = std::fs::File::open(image)?;
        let pieces = (image.metadata()?.len() / crate::PIECE as u64) as u32;
        return Ok(Wave::new(Image(image), &Song { number: 1, start: 0, pieces, title: String::new(), by: String::new() }));
    }
    let number = number(path).ok_or_else(gone)?;
    let open = Open::new(path)?;
    let song: Song = listed(&open.list).into_iter().find(|song| song.number == number).ok_or_else(gone)?;
    Ok(Wave::new(open, &song))
}
