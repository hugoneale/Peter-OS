//! Printers on Windows. Each page is drawn as a picture and handed over, which
//! works with every printer.

use crate::{Paper, PrintJob, Printer, Result};
use std::mem::size_of;
use windows::{
    Win32::{
        Graphics::{
            Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDCW, DEVMODEW, DIB_RGB_COLORS, DM_COLOR, DM_COPIES, DM_DUPLEX, DMCOLOR_COLOR,
                DMCOLOR_MONOCHROME, DMDUP_SIMPLEX, DMDUP_VERTICAL, DeleteDC, GetDeviceCaps, HDC, HORZRES, SRCCOPY, StretchDIBits, VERTRES,
            },
            Printing::{
                ClosePrinter, DocumentPropertiesW, EnumPrintersW, GetDefaultPrinterW, JOB_CONTROL_DELETE, OpenPrinterW, PRINTER_ENUM_CONNECTIONS,
                PRINTER_ENUM_LOCAL, PRINTER_HANDLE, PRINTER_INFO_2W, PRINTER_STATUS_DOOR_OPEN, PRINTER_STATUS_ERROR, PRINTER_STATUS_NO_TONER,
                PRINTER_STATUS_OFFLINE, PRINTER_STATUS_PAPER_JAM, PRINTER_STATUS_PAPER_OUT, PRINTER_STATUS_PAUSED, SetDefaultPrinterW, SetJobW,
            },
        },
        Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage},
        UI::WindowsAndMessaging::IDOK,
    },
    core::{HSTRING, PCWSTR, PWSTR},
};

fn text(words: PWSTR) -> String {
    // SAFETY: Windows gives an empty pointer or a string that ends properly.
    if words.is_null() { String::new() } else { unsafe { words.to_string() }.unwrap_or_default() }
}

fn usual() -> String {
    let mut size = 0;
    // SAFETY: the first call only asks how much room the name needs.
    unsafe {
        let _ = GetDefaultPrinterW(None, &mut size);
        let mut name = vec![0u16; size as usize + 1];
        let found = GetDefaultPrinterW(Some(PWSTR(name.as_mut_ptr())), &mut size).as_bool();
        if found { text(PWSTR(name.as_mut_ptr())) } else { String::new() }
    }
}

pub fn printers() -> Vec<Printer> {
    let usual = usual();
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let (mut size, mut count) = (0, 0);
    // SAFETY: the first call asks for the size. The room given is that large and
    // lined up for the records, and is kept until they have been read.
    let mut found: Vec<Printer> = unsafe {
        let _ = EnumPrintersW(flags, None, 2, None, &mut size, &mut count);
        let mut room = vec![0u64; size as usize / 8 + 1];
        let bytes = std::slice::from_raw_parts_mut(room.as_mut_ptr().cast::<u8>(), room.len() * 8);
        if EnumPrintersW(flags, None, 2, Some(bytes), &mut size, &mut count).is_err() {
            return Vec::new();
        }
        std::slice::from_raw_parts(room.as_ptr().cast::<PRINTER_INFO_2W>(), count as usize).iter().map(|info| describe(info, &usual)).collect()
    };
    found.sort_by_key(|printer| !printer.usual);
    found
}

fn describe(info: &PRINTER_INFO_2W, usual: &str) -> Printer {
    let name = text(info.pPrinterName);
    let trouble = [
        (PRINTER_STATUS_PAPER_OUT, "It has no paper. Put some in and it will carry on"),
        (PRINTER_STATUS_PAPER_JAM, "Paper is stuck inside it"),
        (PRINTER_STATUS_DOOR_OPEN, "Its door is open"),
        (PRINTER_STATUS_NO_TONER, "It has run out of ink"),
        (PRINTER_STATUS_OFFLINE, "I can't reach it. Is it switched on?"),
        (PRINTER_STATUS_PAUSED, "It has been paused"),
        (PRINTER_STATUS_ERROR, "It has stopped. Try switching it off and on again"),
    ];
    let trouble = trouble.iter().find(|(sign, _)| info.Status & sign != 0).map(|(_, words)| (*words).to_owned());
    Printer {
        usual: name == usual,
        ready: trouble.is_none(),
        note: trouble.unwrap_or_else(|| "Ready".into()),
        make: text(info.pDriverName),
        id: name.clone(),
        name,
        // Windows leaves out what the printer can't do.
        colour: true,
        both_sides: true,
    }
}

struct Open(PRINTER_HANDLE);

impl Open {
    fn new(name: &str) -> Option<Self> {
        let mut handle = PRINTER_HANDLE::default();
        // SAFETY: the name outlives the call.
        unsafe { OpenPrinterW(&HSTRING::from(name), &mut handle, None) }.ok()?;
        Some(Self(handle))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened above and closed once.
        let _ = unsafe { ClosePrinter(self.0) };
    }
}

/// The printer's own settings, with the user's choices put in.
fn settings(job: &PrintJob) -> Option<Vec<u64>> {
    let (printer, name) = (Open::new(&job.printer)?, HSTRING::from(&job.printer));
    // SAFETY: the first call gives the size, and the room is that large. The
    // printer's own code fills it in, and then checks the changes.
    unsafe {
        let size = DocumentPropertiesW(None, printer.0, &name, None, None, 0);
        if size < size_of::<DEVMODEW>() as i32 {
            return None;
        }
        let mut room = vec![0u64; size as usize / 8 + 1];
        let mode = room.as_mut_ptr().cast::<DEVMODEW>();
        const OUT: u32 = 2;
        const IN: u32 = 8;
        if DocumentPropertiesW(None, printer.0, &name, Some(mode), None, OUT) != IDOK.0 {
            return None;
        }
        (*mode).Anonymous1.Anonymous1.dmCopies = job.copies.clamp(1, 99) as i16;
        (*mode).dmColor = if job.colour { DMCOLOR_COLOR } else { DMCOLOR_MONOCHROME };
        (*mode).dmDuplex = if job.both_sides { DMDUP_VERTICAL } else { DMDUP_SIMPLEX };
        (*mode).dmFields |= DM_COPIES | DM_COLOR | DM_DUPLEX;
        let _ = DocumentPropertiesW(None, printer.0, &name, Some(mode), Some(mode), IN | OUT);
        Some(room)
    }
}

pub fn print(job: &PrintJob, paper: &Paper) -> Result<String> {
    const TROUBLE: &str = "The printer did not accept it. Please check that it is switched on, then try again.";
    let settings = settings(job);
    let (name, title) = (HSTRING::from(&job.printer), HSTRING::from(&job.title));
    // SAFETY: every string and the settings outlive the calls that use them, and
    // the drawing place is given back at the end.
    unsafe {
        let mode = settings.as_ref().map(|room| room.as_ptr().cast::<DEVMODEW>());
        let page = CreateDCW(PCWSTR::null(), &name, PCWSTR::null(), mode);
        if page.is_invalid() {
            return Err(TROUBLE.into());
        }
        let about = DOCINFOW { cbSize: size_of::<DOCINFOW>() as i32, lpszDocName: PCWSTR(title.as_ptr()), ..Default::default() };
        let id = StartDocW(page, &about);
        let mut fine = id > 0;
        for number in 0..paper.pages {
            fine = fine && StartPage(page) > 0 && draw(page, paper, number) && EndPage(page) > 0;
        }
        if fine {
            EndDoc(page);
        } else if id > 0 {
            AbortDoc(page);
        }
        let _ = DeleteDC(page);
        if fine { Ok(format!("{id}\n{}", job.printer)) } else { Err(TROUBLE.into()) }
    }
}

/// # Safety
/// `page` must be a printer that has started a page.
unsafe fn draw(page: HDC, paper: &Paper, number: usize) -> bool {
    // SAFETY: as promised by the caller.
    let (wide, tall) = unsafe { (GetDeviceCaps(Some(page), HORZRES), GetDeviceCaps(Some(page), VERTRES)) };
    let Some((mut width, mut height, mut colours)) = (paper.draw)(number, 2000) else { return false };
    // A wide page would come out small on upright paper, so it is turned to fill it.
    if (width > height) != (wide > tall) {
        colours = crate::turned(width, height, &colours);
        (width, height) = (height, width);
    }
    // Windows wants blue first, and every row filled up to a multiple of four.
    let row = (width as usize * 3).next_multiple_of(4);
    let mut dots = vec![255u8; row * height as usize];
    for (to, from) in dots.chunks_exact_mut(row).zip(colours.chunks_exact(width as usize * 3)) {
        for (to, from) in to.chunks_exact_mut(3).zip(from.chunks_exact(3)) {
            to.copy_from_slice(&[from[2], from[1], from[0]]);
        }
    }
    let size = (wide as f32 / width as f32).min(tall as f32 / height as f32);
    let (w, h) = ((width as f32 * size) as i32, (height as f32 * size) as i32);
    let about = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 24,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the picture is exactly the size described.
    let drawn = unsafe {
        StretchDIBits(page, (wide - w) / 2, (tall - h) / 2, w, h, 0, 0, width as i32, height as i32, Some(dots.as_ptr().cast()), &about, DIB_RGB_COLORS, SRCCOPY)
    };
    drawn != 0
}

/// Windows shows its own list of what is printing.
pub fn is_printing(_: &str) -> bool {
    false
}

pub fn stop_printing(job: &str) -> Result<()> {
    const TROUBLE: &str = "I could not stop it. You can switch the printer off.";
    let (id, printer) = job.split_once('\n').ok_or(TROUBLE)?;
    let (id, printer) = (id.parse().map_err(|_| TROUBLE)?, Open::new(printer).ok_or(TROUBLE)?);
    // SAFETY: an open printer, and no job details are given.
    let done = unsafe { SetJobW(printer.0, id, 0, None, JOB_CONTROL_DELETE) }.as_bool();
    if done { Ok(()) } else { Err(TROUBLE.into()) }
}

pub fn set_usual_printer(id: &str) -> Result<()> {
    // SAFETY: the name outlives the call.
    let done = unsafe { SetDefaultPrinterW(&HSTRING::from(id)) }.as_bool();
    if done { Ok(()) } else { Err("I could not remember that printer.".into()) }
}
