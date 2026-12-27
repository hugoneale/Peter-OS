//! Where else the user's own files may be, and small pictures of those that
//! are only kept online.

use super::{around::Com, devices::inside_drives, known_folder, registry, test_folder};
use crate::familiar_in;
use std::{
    collections::BTreeSet,
    env,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP, ReleaseDC},
        UI::Shell::{
            FOLDERID_Profile, FOLDERID_PublicDocuments, FOLDERID_PublicMusic, FOLDERID_PublicPictures, FOLDERID_PublicVideos,
            IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY,
        },
    },
    core::HSTRING,
};

const ACCOUNTS: &str = "Software\\Microsoft\\OneDrive\\Accounts";

/// All of OneDrive, which often holds more than its Documents and Pictures.
fn onedrive() -> Vec<PathBuf> {
    let named = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"].into_iter().filter_map(|name| env::var_os(name).map(PathBuf::from));
    let accounts = ["Personal", "Business1", "Business2", "Business3"].into_iter().filter_map(|name| registry::text(&format!("{ACCOUNTS}\\{name}"), "UserFolder").map(PathBuf::from));
    named.chain(accounts).filter(|path| path.is_dir()).collect()
}

/// When OneDrive takes over Documents and Pictures, what was in the old ones is
/// often left behind, and Windows no longer shows it. That is looked in too, and
/// so are the folders for everybody who uses the computer, and other drives.
pub(super) fn also() -> Vec<PathBuf> {
    // The registry and the other drives lead out of the folder for trying Companion.
    if test_folder().is_some() {
        return Vec::new();
    }
    let mut all = onedrive();
    all.extend(known_folder(&FOLDERID_Profile).into_iter().flat_map(|own| familiar_in(&own)));
    all.extend([&FOLDERID_PublicDocuments, &FOLDERID_PublicPictures, &FOLDERID_PublicMusic, &FOLDERID_PublicVideos].into_iter().filter_map(known_folder).filter(|path| path.is_dir()));
    all.extend(inside_drives().into_iter().flat_map(|drive| familiar_in(&drive)));
    all
}

/// Who else has an account here. Windows keeps their files private to them.
pub fn other_people() -> Vec<String> {
    if test_folder().is_some() {
        return Vec::new();
    }
    let Some(own) = known_folder(&FOLDERID_Profile) else { return Vec::new() };
    const NOBODY: [&str; 6] = ["public", "default", "default user", "all users", "wdagutilityaccount", "defaultapppool"];
    let everybody = own.parent().and_then(|users| std::fs::read_dir(users).ok());
    let names = everybody.into_iter().flatten().flatten().filter(|entry| entry.path() != own && entry.file_type().is_ok_and(|kind| kind.is_dir()));
    names.map(|entry| entry.file_name().to_string_lossy().into_owned()).filter(|name| !NOBODY.contains(&name.to_lowercase().as_str()) && !name.starts_with("defaultuser")).collect()
}

/// The folders to begin at, when choosing one.
pub fn beginnings() -> Vec<PathBuf> {
    if let Some(test) = test_folder() {
        return vec![test];
    }
    let all: BTreeSet<PathBuf> = inside_drives().into_iter().collect();
    known_folder(&FOLDERID_Profile).into_iter().chain(all).collect()
}

struct Bitmap(HBITMAP);

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: it was given to us to free, and nothing else holds it.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

/// The small picture that Windows or OneDrive keeps of a file, as width, height
/// and colours. OneDrive has one of each picture that is only kept online, and
/// asking for it does not fetch the picture itself.
pub fn small_picture(path: &Path, size: u32) -> Option<(u32, u32, Vec<u8>)> {
    let _com = Com::new();
    let most = i32::try_from(size).ok()?;
    // SAFETY: ordinary calls, with strings and buffers that outlive them. The
    // buffer has room for every row that is asked for.
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let bitmap = Bitmap(item.GetImage(SIZE { cx: most, cy: most }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK).ok()?);
        let mut about = BITMAP::default();
        if GetObjectW(bitmap.0.into(), size_of::<BITMAP>() as i32, Some((&raw mut about).cast())) == 0 {
            return None;
        }
        let (width, height) = (u32::try_from(about.bmWidth).ok()?, about.bmHeight.unsigned_abs());
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return None;
        }
        let mut dots = vec![0u8; width as usize * height as usize * 4];
        // A height below nothing asks for the top row first.
        let mut shape = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width as i32, biHeight: -(height as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let screen = GetDC(None);
        let rows = GetDIBits(screen, bitmap.0, 0, height, Some(dots.as_mut_ptr().cast()), &mut shape, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        if rows != height as i32 {
            return None;
        }
        // Windows puts blue first, and leaves the last one empty for a photograph.
        dots.chunks_exact_mut(4).for_each(|dot| {
            dot.swap(0, 2);
            dot[3] = 255;
        });
        Some((width, height, dots))
    }
}
