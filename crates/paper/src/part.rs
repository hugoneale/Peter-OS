//! The part of Companion that reads PDFs on Windows, with PDFium, Google's PDF
//! library. It runs in a program of its own, so that a damaged or hostile file
//! can only stop that program. It is given one thing to do, answers as the
//! Poppler tools do on Linux, and ends.

use crate::group;
use std::{
    ffi::{CString, c_void},
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};
use windows::{
    Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW},
    core::{HSTRING, PCSTR},
};

/// PDFium, kept inside this program so that Companion stays one file. See PDFIUM.txt.
const PACKED: &[u8] = include_bytes!("../pdfium/pdfium.zip");
/// Named for its version, so an update does not meet an old one still in use.
const NAME: &str = "pdfium-8230.dll";

type Handle = *mut c_void;

#[repr(C)]
struct Rect {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

#[repr(C)]
#[derive(Default)]
struct Matrix {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

/// FPDF_FORMFILLINFO: a version number, then callbacks that are only used when
/// somebody types in a form, all left empty. It is made longer than PDFium's.
#[repr(C)]
struct FormInfo {
    version: i32,
    callbacks: [usize; 48],
}

/// FPDF_FILEWRITE, followed by where to put what is written.
#[repr(C)]
struct FileWrite {
    version: i32,
    write: unsafe extern "system" fn(*mut FileWrite, *const u8, u32) -> i32,
    bytes: Vec<u8>,
}

/// The functions we use, with the types PDFium's headers give them.
macro_rules! library {
    ($($name:ident: fn($($from:ty),*) $(-> $to:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Pdfium {
            $($name: unsafe extern "system" fn($($from),*) $(-> $to)?,)*
        }

        impl Pdfium {
            fn load(place: &Path) -> Option<Self> {
                // SAFETY: the file is the one we carry, checked before this, and
                // each function has the type written beside its name.
                unsafe {
                    let library = LoadLibraryW(&HSTRING::from(place)).ok()?;
                    Some(Self {
                        $($name: {
                            let found = GetProcAddress(library, PCSTR(concat!(stringify!($name), "\0").as_ptr()))?;
                            std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn($($from),*) $(-> $to)?>(found)
                        },)*
                    })
                }
            }
        }
    };
}

library! {
    FPDF_InitLibrary: fn();
    FPDF_LoadMemDocument64: fn(*const u8, usize, *const u8) -> Handle;
    FPDF_GetLastError: fn() -> u32;
    FPDF_GetPageCount: fn(Handle) -> i32;
    FPDF_LoadPage: fn(Handle, i32) -> Handle;
    FPDF_ClosePage: fn(Handle);
    FPDFPage_Flatten: fn(Handle, i32) -> i32;
    FPDF_GetPageWidthF: fn(Handle) -> f32;
    FPDF_GetPageHeightF: fn(Handle) -> f32;
    FPDFPage_GetRotation: fn(Handle) -> i32;
    FPDFBitmap_Create: fn(i32, i32, i32) -> Handle;
    FPDFBitmap_FillRect: fn(Handle, i32, i32, i32, i32, u32) -> i32;
    FPDFBitmap_GetBuffer: fn(Handle) -> *const u8;
    FPDFBitmap_GetStride: fn(Handle) -> i32;
    FPDF_RenderPageBitmap: fn(Handle, Handle, i32, i32, i32, i32, i32, i32);
    FPDFDOC_InitFormFillEnvironment: fn(Handle, *mut FormInfo) -> Handle;
    FORM_OnAfterLoadPage: fn(Handle, Handle);
    FPDF_FFLDraw: fn(Handle, Handle, Handle, i32, i32, i32, i32, i32, i32);
    FPDF_PageToDevice: fn(Handle, i32, i32, i32, i32, i32, f64, f64, *mut i32, *mut i32) -> i32;
    FPDFText_LoadPage: fn(Handle) -> Handle;
    FPDFText_CountChars: fn(Handle) -> i32;
    FPDFText_GetUnicode: fn(Handle, i32) -> u32;
    FPDFText_IsGenerated: fn(Handle, i32) -> i32;
    FPDFText_IsHyphen: fn(Handle, i32) -> i32;
    FPDFText_GetFontSize: fn(Handle, i32) -> f64;
    FPDFText_GetMatrix: fn(Handle, i32, *mut Matrix) -> i32;
    FPDFText_GetCharOrigin: fn(Handle, i32, *mut f64, *mut f64) -> i32;
    FPDFText_GetCharAngle: fn(Handle, i32) -> f32;
    FPDFText_GetLooseCharBox: fn(Handle, i32, *mut Rect) -> i32;
    FPDF_SaveAsCopy: fn(Handle, *mut FileWrite, u32) -> i32;
}

const MISSING: &str = "PDFium is missing";
const BROKEN: &str = "The document could not be read";
/// PDFium's own numbers.
const WRONG_PASSWORD: u32 = 4;
const WITH_ANNOTATIONS: i32 = 1;
const REMOVE_SECURITY: u32 = 4;

/// Puts PDFium where Windows can load it, if it is not there already.
fn unpack() -> Option<PathBuf> {
    let data = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    let folder = data.join("CompanionDesktop").join("parts");
    let place = folder.join(NAME);
    let mut archive = zip::ZipArchive::new(Cursor::new(PACKED)).ok()?;
    let mut inside = archive.by_name("pdfium.dll").ok()?;
    let (size, sum) = (inside.size(), inside.crc32());
    let right = || std::fs::read(&place).is_ok_and(|found| found.len() as u64 == size && crc32fast::hash(&found) == sum);
    if !right() {
        let mut bytes = Vec::new();
        inside.read_to_end(&mut bytes).ok()?;
        std::fs::create_dir_all(&folder).ok()?;
        let mut new = tempfile::NamedTempFile::new_in(&folder).ok()?;
        new.write_all(&bytes).ok()?;
        // Another of us may have put it there first, and be using it.
        if new.persist(&place).is_err() && !right() {
            return None;
        }
    }
    Some(place)
}

struct Document {
    pdfium: Pdfium,
    handle: Handle,
    /// PDFium reads from these for as long as the document is open.
    _bytes: Vec<u8>,
}

impl Document {
    fn open(path: &Path, password: &str) -> Result<Self, &'static str> {
        // Several of us may be putting it there at once, the first time.
        let load = || unpack().and_then(|place| Pdfium::load(&place));
        let again = (0..40).find_map(|_| {
            let found = load();
            if found.is_none() {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            found
        });
        let pdfium = again.ok_or(MISSING)?;
        let bytes = std::fs::read(path).map_err(|_| BROKEN)?;
        let password = CString::new(password).map_err(|_| "invalid password")?;
        // SAFETY: the library is started first, and the bytes and the password
        // outlive every use of them.
        let handle = unsafe {
            (pdfium.FPDF_InitLibrary)();
            (pdfium.FPDF_LoadMemDocument64)(bytes.as_ptr(), bytes.len(), password.as_ptr().cast())
        };
        if handle.is_null() {
            // SAFETY: asked straight after the call that failed.
            let locked = unsafe { (pdfium.FPDF_GetLastError)() } == WRONG_PASSWORD;
            return Err(match (locked, password.is_empty()) {
                (true, true) => "Incorrect password",
                (true, false) => "invalid password",
                _ => BROKEN,
            });
        }
        Ok(Self { pdfium, handle, _bytes: bytes })
    }

    /// Little is closed afterwards: the whole program ends.
    fn page(&self, number: usize) -> Result<Handle, &'static str> {
        // SAFETY: the document is open. PDFium checks the number itself.
        let page = unsafe { (self.pdfium.FPDF_LoadPage)(self.handle, number as i32 - 1) };
        if page.is_null() { Err(BROKEN) } else { Ok(page) }
    }

    /// In points, the way up that the page is shown.
    fn size(&self, page: Handle) -> (f32, f32) {
        // SAFETY: the page is open.
        unsafe { ((self.pdfium.FPDF_GetPageWidthF)(page), (self.pdfium.FPDF_GetPageHeightF)(page)) }
    }

    /// What handles the boxes of a form, or nothing if it can't be had.
    fn forms(&self) -> Handle {
        // PDFium keeps the information for as long as the program runs, so it is
        // never given back.
        let info = Box::leak(Box::new(FormInfo { version: 2, callbacks: [0; 48] }));
        // SAFETY: the information is zeroed apart from its version.
        unsafe { (self.pdfium.FPDFDOC_InitFormFillEnvironment)(self.handle, info) }
    }

    /// Writes the page as a PPM picture, as pdftoppm does.
    fn draw(&self, number: usize, width: u32, out: &mut impl Write) -> Result<(), &'static str> {
        let pdfium = &self.pdfium;
        let forms = self.forms();
        let page = self.page(number)?;
        let (wide, tall) = self.size(page);
        let height = (width as f32 * tall / wide - 0.001).ceil().max(1.0);
        // A page can claim to be miles long.
        if !height.is_finite() || f64::from(width) * f64::from(height) > 80e6 {
            return Err(BROKEN);
        }
        let (width, height) = (width as i32, height as i32);
        // SAFETY: the bitmap is the size asked for, four bytes to a dot, and its
        // rows are `stride` apart. It and the page stay until the program ends.
        unsafe {
            let bitmap = (pdfium.FPDFBitmap_Create)(width, height, 0);
            if bitmap.is_null() {
                return Err(BROKEN);
            }
            (pdfium.FPDFBitmap_FillRect)(bitmap, 0, 0, width, height, 0xFFFF_FFFF);
            (pdfium.FPDF_RenderPageBitmap)(bitmap, page, 0, 0, width, height, 0, WITH_ANNOTATIONS);
            if !forms.is_null() {
                (pdfium.FORM_OnAfterLoadPage)(page, forms);
                (pdfium.FPDF_FFLDraw)(forms, bitmap, page, 0, 0, width, height, 0, WITH_ANNOTATIONS);
            }
            let (start, stride) = ((pdfium.FPDFBitmap_GetBuffer)(bitmap), (pdfium.FPDFBitmap_GetStride)(bitmap) as usize);
            let dots = std::slice::from_raw_parts(start, stride * height as usize);
            let mut picture = format!("P6\n{width} {height}\n255\n").into_bytes();
            for row in dots.chunks_exact(stride) {
                // Blue comes first in PDFium's dots, and red in ours.
                picture.extend(row[..width as usize * 4].as_chunks::<4>().0.iter().flat_map(|dot| [dot[2], dot[1], dot[0]]));
            }
            out.write_all(&picture).map_err(|_| BROKEN)
        }
    }

    /// The words on a page, as `pdftotext -bbox-layout` writes them.
    fn words(&self, number: usize) -> Result<String, &'static str> {
        let pdfium = &self.pdfium;
        // What was typed in a form, and notes stuck on the page, are read too, as
        // pdftotext does: they are pressed into this copy of the page first.
        let (forms, page) = (self.forms(), self.page(number)?);
        // SAFETY: the page is open, and is not used after it is closed.
        unsafe {
            if !forms.is_null() {
                (pdfium.FORM_OnAfterLoadPage)(page, forms);
            }
            (pdfium.FPDFPage_Flatten)(page, 0);
            (pdfium.FPDF_ClosePage)(page);
        }
        let page = self.page(number)?;
        let (width, height) = self.size(page);
        // SAFETY: the page is open.
        let (text, rotation) = unsafe { ((pdfium.FPDFText_LoadPage)(page), (pdfium.FPDFPage_GetRotation)(page)) };
        if text.is_null() {
            return Err(BROKEN);
        }
        // Where a point of the page is shown, to a hundredth of a point.
        let shown = |x: f64, y: f64| {
            let (mut across, mut down) = (0, 0);
            // SAFETY: the page is open, and the answers have somewhere to go.
            unsafe { (pdfium.FPDF_PageToDevice)(page, 0, 0, (width * 100.0) as i32, (height * 100.0) as i32, 0, x, y, &mut across, &mut down) };
            (across as f32 / 100.0, down as f32 / 100.0)
        };
        let mut chars = Vec::new();
        let mut half = None;
        // SAFETY: the text of the page is open.
        let count = unsafe { (pdfium.FPDFText_CountChars)(text) };
        for index in 0..count.min(200_000) {
            let (mut origin, mut matrix, mut loose) = ((0.0, 0.0), Matrix::default(), Rect { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 });
            // SAFETY: the index is one of the characters counted, and each answer
            // has somewhere of the right type to go.
            let (mut code, made_up, hyphen, size, angle) = unsafe {
                (pdfium.FPDFText_GetCharOrigin)(text, index, &mut origin.0, &mut origin.1);
                (pdfium.FPDFText_GetMatrix)(text, index, &mut matrix);
                (pdfium.FPDFText_GetLooseCharBox)(text, index, &mut loose);
                (
                    (pdfium.FPDFText_GetUnicode)(text, index),
                    (pdfium.FPDFText_IsGenerated)(text, index) == 1,
                    (pdfium.FPDFText_IsHyphen)(text, index) == 1,
                    (pdfium.FPDFText_GetFontSize)(text, index),
                    (pdfium.FPDFText_GetCharAngle)(text, index),
                )
            };
            // Rare characters can come in two halves.
            if (0xD800..0xDC00).contains(&code) {
                half = Some(code);
                continue;
            }
            if let (Some(first), 0xDC00..0xE000) = (half.take(), code) {
                code = 0x10000 + ((first - 0xD800) << 10) + (code - 0xDC00);
            }
            // A word divided at the end of a line is marked in its own way.
            let c = if hyphen || code == 2 { Some('-') } else { char::from_u32(code) };
            let Some(c) = c.filter(|c| !matches!(c, '\0' | '\u{fffe}' | '\u{ffff}')) else { continue };
            if made_up || c.is_whitespace() {
                chars.push(group::Char { c: ' ', at: [0.0; 4], turn: 0 });
                continue;
            }
            // The letter's place is worked out from where it is written and its size,
            // because what fonts say about their own height varies wildly.
            let em = size as f32 * matrix.c.hypot(matrix.d);
            let turn = (angle.max(0.0) / std::f32::consts::FRAC_PI_2).round() as u8 % 4;
            let (along, up) = [((1.0, 0.0), (0.0, 1.0)), ((0.0, -1.0), (1.0, 0.0)), ((-1.0, 0.0), (0.0, -1.0)), ((0.0, 1.0), (-1.0, 0.0))][usize::from(turn)];
            let (x, y) = (origin.0 as f32, origin.1 as f32);
            let reach = |corner: (f32, f32)| (corner.0 - x) * along.0 + (corner.1 - y) * along.1;
            let (from, to) = (reach((loose.left, loose.bottom)), reach((loose.right, loose.top)));
            let corner = |far: f32, high: f32| shown(f64::from(x + along.0 * far + up.0 * high), f64::from(y + along.1 * far + up.1 * high));
            let (a, b) = (corner(from.min(to), -0.3 * em), corner(from.max(to), 0.95 * em));
            let at = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
            // Writing off the edge of the page is not seen, so is not read.
            let (across, down) = ((at[0] + at[2]) / 2.0, (at[1] + at[3]) / 2.0);
            if (0.0..=width).contains(&across) && (0.0..=height).contains(&down) {
                chars.push(group::Char { c, at, turn: (turn + rotation.max(0) as u8) % 4 });
            }
        }
        Ok(group::page(width, height, &chars))
    }

    /// Writes a copy that needs no password.
    fn save_unlocked(&self, to: &Path) -> Result<(), &'static str> {
        unsafe extern "system" fn keep(to: *mut FileWrite, data: *const u8, size: u32) -> i32 {
            // SAFETY: PDFium hands back the pointer it was given, which is to a
            // whole FileWrite, and `size` bytes that it owns.
            unsafe { (*to).bytes.extend_from_slice(std::slice::from_raw_parts(data, size as usize)) };
            1
        }
        let mut copy = FileWrite { version: 1, write: keep, bytes: Vec::new() };
        // SAFETY: the document is open, and `copy` outlives the call.
        if unsafe { (self.pdfium.FPDF_SaveAsCopy)(self.handle, &mut copy, REMOVE_SECURITY) } == 0 {
            return Err(BROKEN);
        }
        std::fs::write(to, copy.bytes).map_err(|_| BROKEN)
    }
}

fn answer(args: &[String], out: &mut impl Write) -> Result<(), &'static str> {
    let [what, file, rest @ ..] = args else { return Err(BROKEN) };
    let file = Path::new(file);
    let number = |at: usize| rest.get(at).and_then(|text| text.parse::<usize>().ok()).filter(|number| *number > 0).ok_or(BROKEN);
    let write = |out: &mut dyn Write, text: String| out.write_all(text.as_bytes()).map_err(|_| BROKEN);
    match what.as_str() {
        "pages" => {
            let document = Document::open(file, "")?;
            // SAFETY: the document is open.
            let pages = unsafe { (document.pdfium.FPDF_GetPageCount)(document.handle) };
            write(out, format!("Pages: {pages}\n"))
        }
        "unlock" => {
            // Never on the command line, where other programs can see it.
            let mut password = String::new();
            std::io::stdin().read_to_string(&mut password).map_err(|_| BROKEN)?;
            Document::open(file, &password)?.save_unlocked(Path::new(rest.first().ok_or(BROKEN)?))
        }
        "draw" => Document::open(file, "")?.draw(number(0)?, number(1)? as u32, out),
        "words" => write(out, Document::open(file, "")?.words(number(0)?)?),
        _ => Err(BROKEN),
    }
}

/// What `--part pdf` does. `args` are the words after it.
pub fn part(args: &[String]) {
    let mut out = std::io::stdout().lock();
    if let Err(why) = answer(args, &mut out).and_then(|()| out.flush().map_err(|_| BROKEN)) {
        eprintln!("{why}");
        std::process::exit(1);
    }
}
