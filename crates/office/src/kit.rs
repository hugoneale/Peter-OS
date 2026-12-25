//! LibreOfficeKit, which is the part of LibreOffice made for other programs. It
//! is found when this program runs, so nothing of LibreOffice has to be there
//! when Companion is built. The order of everything here is fixed by
//! LibreOfficeKit.h, and only grows at its end.

use companion_core::office::library;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_long, c_uchar, c_void},
    path::Path,
};

type Unused = *const c_void;
pub type Callback = unsafe extern "C" fn(c_int, *const c_char, *mut c_void);

#[repr(C)]
struct Kit {
    class: *const KitClass,
}

#[repr(C)]
struct KitClass {
    size: usize,
    destroy: Unused,
    load: Unused,
    error: unsafe extern "C" fn(*mut Kit) -> *mut c_char,
    load_with: unsafe extern "C" fn(*mut Kit, *const c_char, *const c_char) -> *mut RawDocument,
    free: unsafe extern "C" fn(*mut c_char),
}

#[repr(C)]
struct RawDocument {
    class: *const DocumentClass,
}

type Doc = *mut RawDocument;

#[repr(C)]
struct DocumentClass {
    size: usize,
    destroy: unsafe extern "C" fn(Doc),
    save_as: unsafe extern "C" fn(Doc, *const c_char, *const c_char, *const c_char) -> c_int,
    kind: unsafe extern "C" fn(Doc) -> c_int,
    parts: unsafe extern "C" fn(Doc) -> c_int,
    pages: unsafe extern "C" fn(Doc) -> *mut c_char,
    part: unsafe extern "C" fn(Doc) -> c_int,
    set_part: unsafe extern "C" fn(Doc, c_int),
    part_name: unsafe extern "C" fn(Doc, c_int) -> *mut c_char,
    set_part_mode: Unused,
    paint: unsafe extern "C" fn(Doc, *mut c_uchar, c_int, c_int, c_int, c_int, c_int, c_int),
    tile_mode: unsafe extern "C" fn(Doc) -> c_int,
    size_of: unsafe extern "C" fn(Doc, *mut c_long, *mut c_long),
    prepare: unsafe extern "C" fn(Doc, *const c_char),
    callback: unsafe extern "C" fn(Doc, Option<Callback>, *mut c_void),
    key: unsafe extern "C" fn(Doc, c_int, c_int, c_int),
    mouse: unsafe extern "C" fn(Doc, c_int, c_int, c_int, c_int, c_int, c_int),
    command: unsafe extern "C" fn(Doc, *const c_char, *const c_char, bool),
    text_selection: Unused,
    selection: unsafe extern "C" fn(Doc, *const c_char, *mut *mut c_char) -> *mut c_char,
    paste: unsafe extern "C" fn(Doc, *const c_char, *const c_char, usize) -> bool,
    graphic_selection: Unused,
    reset_selection: Unused,
    values: unsafe extern "C" fn(Doc, *const c_char) -> *mut c_char,
    zoom: unsafe extern "C" fn(Doc, c_int, c_int, c_int, c_int),
    visible: unsafe extern "C" fn(Doc, c_int, c_int, c_int, c_int),
    create_view: Unused,
    destroy_view: Unused,
    set_view: Unused,
    view: unsafe extern "C" fn(Doc) -> c_int,
    views: Unused,
    render_font: Unused,
    part_hash: Unused,
    paint_part: Unused,
    view_ids: Unused,
    outline: Unused,
    paint_window: Unused,
    window: unsafe extern "C" fn(Doc, u32, c_int, *const c_char),
    more: [Unused; 12],
    select_part: unsafe extern "C" fn(Doc, c_int, c_int),
    move_parts: unsafe extern "C" fn(Doc, c_int, bool),
    still_more: [Unused; 18],
    /// Only in newer ones, so its place is checked before it is used.
    say_words: unsafe extern "C" fn(Doc, c_int, bool),
}

pub struct Office {
    kit: *mut Kit,
}

pub struct Document {
    raw: Doc,
    free: unsafe extern "C" fn(*mut c_char),
}

fn text(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

impl Office {
    /// Starts the engine, with settings of its own in this folder.
    pub fn start(program: &Path, profile: &Path) -> Option<Self> {
        let library = library(program)?;
        let program = text(program.to_str()?);
        let profile = text(&address(profile)?);
        // SAFETY: the function has had this shape since LibreOffice 5, and the
        // strings outlive the call.
        unsafe {
            let hook = hook(&library)?;
            let hook: unsafe extern "C" fn(*const c_char, *const c_char) -> *mut Kit = std::mem::transmute(hook);
            let kit = hook(program.as_ptr(), profile.as_ptr());
            (!kit.is_null()).then_some(Self { kit })
        }
    }

    /// The error is LibreOffice's own, and is only used to see what kind it is.
    pub fn open(&self, url: &str) -> Result<Document, String> {
        // SAFETY: `kit` came from the engine, which fills in its whole class.
        unsafe {
            let class = &*(*self.kit).class;
            // Never runs anything inside the document, and never asks.
            let raw = (class.load_with)(self.kit, text(url).as_ptr(), text("Batch=true,MacroSecurityLevel=3,Language=en-GB").as_ptr());
            if raw.is_null() {
                let why = (class.error)(self.kit);
                return Err(take(why, class.free).unwrap_or_default());
            }
            if (*(*raw).class).size < std::mem::offset_of!(DocumentClass, still_more) {
                return Err("too old".into());
            }
            Ok(Document { raw, free: class.free })
        }
    }
}

/// # Safety
/// `text` must be a string from the engine, or nothing, and is freed here.
unsafe fn take(text: *mut c_char, free: unsafe extern "C" fn(*mut c_char)) -> Option<String> {
    if text.is_null() {
        return None;
    }
    unsafe {
        let copy = CStr::from_ptr(text).to_string_lossy().into_owned();
        free(text);
        Some(copy)
    }
}

/// The way into LibreOffice, which stays open from here on.
#[cfg(unix)]
fn hook(library: &Path) -> Option<*const c_void> {
    let library = text(library.to_str()?);
    // SAFETY: the strings outlive the calls.
    unsafe {
        let handle = libc::dlopen(library.as_ptr(), libc::RTLD_LAZY | libc::RTLD_GLOBAL);
        if handle.is_null() {
            return None;
        }
        let hook = libc::dlsym(handle, c"libreofficekit_hook_2".as_ptr());
        (!hook.is_null()).then_some(hook.cast_const())
    }
}

#[cfg(windows)]
fn hook(library: &Path) -> Option<*const c_void> {
    use windows::{
        Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW},
        core::{HSTRING, s},
    };
    // SAFETY: the path is a whole one, so what it needs is looked for beside it.
    unsafe {
        let library = LoadLibraryExW(&HSTRING::from(library), None, LOAD_WITH_ALTERED_SEARCH_PATH).ok()?;
        GetProcAddress(library, s!("libreofficekit_hook_2")).map(|hook| hook as *const c_void)
    }
}

pub fn address(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    #[cfg(windows)]
    let path = &from_windows(path);
    let mut address = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~:".contains(&byte) {
            address.push(char::from(byte));
        } else {
            address += &format!("%{byte:02X}");
        }
    }
    Some(address)
}

/// "C:\Letters" is "/C:/Letters", and "\\\\server\Letters" is "server/Letters".
#[cfg(any(windows, test))]
fn from_windows(path: &str) -> String {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path).replace('\\', "/");
    path.strip_prefix("//").map_or_else(|| format!("/{path}"), str::to_owned)
}

// SAFETY, for all of these: `raw` is a document that is still open, its class has
// been checked to be long enough, and every string outlives its call.
impl Document {
    /// As much of the class as every version since 7 has.
    fn class(&self) -> &DocumentClass {
        unsafe { &*(*self.raw).class }
    }

    /// Asks to be told the words around the place for typing.
    pub fn say_words(&self) {
        // SAFETY: the pointer to the class is only read as far as it goes.
        unsafe {
            let class = (*self.raw).class;
            if (*class).size >= size_of::<DocumentClass>() {
                ((*class).say_words)(self.raw, ((*class).view)(self.raw), true);
            }
        }
    }

    /// Puts the slide that is shown somewhere else among the others.
    pub fn move_part(&self, from: i32, to: i32) {
        unsafe {
            (self.class().select_part)(self.raw, from, 1);
            // It is put after this one, and -1 is before all of them.
            (self.class().move_parts)(self.raw, if to > from { to } else { to - 1 }, false);
        }
    }

    pub fn values(&self, what: &str) -> String {
        unsafe { take((self.class().values)(self.raw, text(what).as_ptr()), self.free).unwrap_or_default() }
    }

    /// The callback is called on the engine's own thread.
    pub fn prepare(&self, called: Callback, options: &str) {
        unsafe {
            (self.class().prepare)(self.raw, text(options).as_ptr());
            (self.class().callback)(self.raw, Some(called), std::ptr::null_mut());
        }
    }

    pub fn kind(&self) -> i32 {
        unsafe { (self.class().kind)(self.raw) }
    }

    pub fn save(&self, path: &Path, format: &str) -> bool {
        let Some(address) = address(path) else { return false };
        unsafe { (self.class().save_as)(self.raw, text(&address).as_ptr(), text(format).as_ptr(), std::ptr::null()) != 0 }
    }

    pub fn part(&self) -> i32 {
        unsafe { (self.class().part)(self.raw) }
    }

    pub fn set_part(&self, part: i32) {
        unsafe { (self.class().set_part)(self.raw, part) }
    }

    pub fn parts(&self) -> Vec<String> {
        unsafe {
            let count = (self.class().parts)(self.raw).clamp(0, 2000);
            (0..count).map(|part| take((self.class().part_name)(self.raw, part), self.free).unwrap_or_default()).collect()
        }
    }

    /// The pages of a letter.
    pub fn pages(&self) -> String {
        unsafe { take((self.class().pages)(self.raw), self.free).unwrap_or_default() }
    }

    pub fn size(&self) -> (i64, i64) {
        // On Windows these are half as long.
        let (mut width, mut height): (c_long, c_long) = (0, 0);
        unsafe { (self.class().size_of)(self.raw, &mut width, &mut height) };
        #[allow(clippy::unnecessary_cast)]
        (width as i64, height as i64)
    }

    /// Whether the colours are in the order blue, green, red.
    pub fn is_blue_first(&self) -> bool {
        unsafe { (self.class().tile_mode)(self.raw) == 1 }
    }

    pub fn paint(&self, pixels: &mut [u8], [width, height]: [i32; 2], [left, top, wide, tall]: [i32; 4]) {
        assert!(width > 0 && height > 0 && pixels.len() >= width as usize * height as usize * 4);
        unsafe { (self.class().paint)(self.raw, pixels.as_mut_ptr(), width, height, left, top, wide, tall) }
    }

    pub fn zoom(&self, pixels: i32, twips: i32) {
        unsafe { (self.class().zoom)(self.raw, pixels, pixels, twips, twips) }
    }

    pub fn visible(&self, [left, top, wide, tall]: [i32; 4]) {
        unsafe { (self.class().visible)(self.raw, left, top, wide, tall) }
    }

    pub fn key(&self, down: bool, letter: i32, code: i32) {
        unsafe { (self.class().key)(self.raw, i32::from(!down), letter, code) }
    }

    /// `what` is 0 for down, 1 for up and 2 for moving.
    pub fn mouse(&self, what: i32, x: i32, y: i32, count: i32, button: i32, held: i32) {
        unsafe { (self.class().mouse)(self.raw, what, x, y, count, button, held) }
    }

    pub fn command(&self, name: &str, with: &str) {
        let with = text(with);
        let none = with.is_empty();
        unsafe { (self.class().command)(self.raw, text(name).as_ptr(), if none { std::ptr::null() } else { with.as_ptr() }, false) }
    }

    pub fn selected(&self) -> String {
        unsafe { take((self.class().selection)(self.raw, c"text/plain;charset=utf-8".as_ptr(), std::ptr::null_mut()), self.free).unwrap_or_default() }
    }

    /// Puts in some words, or a picture.
    pub fn paste(&self, kind: &str, what: &[u8]) -> bool {
        unsafe { (self.class().paste)(self.raw, text(kind).as_ptr(), what.as_ptr().cast(), what.len()) }
    }

    /// Closes one of the engine's own windows, which nobody could see.
    pub fn close_window(&self, id: u32) {
        unsafe { (self.class().window)(self.raw, id, 0, std::ptr::null()) }
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        unsafe { (self.class().destroy)(self.raw) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_of_windows_have_addresses() {
        assert_eq!(from_windows(r"C:\Users\Ann\My letter.docx"), "/C:/Users/Ann/My letter.docx");
        assert_eq!(from_windows(r"\\server\Letters\a.odt"), "server/Letters/a.odt");
        assert_eq!(from_windows(r"\\?\C:\a.odt"), "/C:/a.odt");
        #[cfg(unix)]
        assert_eq!(address(Path::new("/home/ann/Café 1.odt")).as_deref(), Some("file:///home/ann/Caf%C3%A9%201.odt"));
    }
}
