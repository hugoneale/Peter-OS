//! Everything Companion Desktop asks of the operating system. The rest of the
//! program never calls Windows directly, and there is no general way to run a
//! command from here: each function does one named thing.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(not(windows))]
mod linux;
#[cfg(not(windows))]
pub use self::linux::*;

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OfficeApp {
    Word,
    Excel,
    PowerPoint,
}

impl OfficeApp {
    pub fn name(self) -> &'static str {
        match (self, cfg!(windows)) {
            (Self::Word, true) => "Microsoft Word",
            (Self::Excel, true) => "Microsoft Excel",
            (Self::PowerPoint, true) => "Microsoft PowerPoint",
            (Self::Word, false) => "LibreOffice Writer",
            (Self::Excel, false) => "LibreOffice Calc",
            (Self::PowerPoint, false) => "LibreOffice Impress",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power {
    TurnOff,
    Restart,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Folders {
    pub documents: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
    pub downloads: Option<PathBuf>,
    pub desktop: Option<PathBuf>,
}

impl Folders {
    pub fn all(&self) -> Vec<PathBuf> {
        [&self.documents, &self.pictures, &self.downloads, &self.desktop]
            .into_iter()
            .flatten()
            .cloned()
            .collect()
    }
}

/// What the microphone heard.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Heard {
    /// Listening has begun.
    Ready,
    Words(String),
    /// Listening ended without hearing anything.
    Nothing,
    /// Speech cannot be used on this computer, with a plain reason.
    Unavailable(String),
}

/// Errors are written to be shown to the user as they are.
pub type Result<T> = std::result::Result<T, String>;

/// Only familiar file types are ever handed to another app.
fn allow(path: &std::path::Path) -> Result<()> {
    const SAFE: &[&str] = &[
        "doc", "docx", "rtf", "odt", "txt", "pdf", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp",
        "jpg", "jpeg", "png", "gif", "bmp", "webp", "heic",
    ];
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !SAFE.contains(&ext.as_str()) {
        return Err("I only open documents and photographs. This is a different kind of file.".into());
    }
    if !path.exists() {
        return Err("I can't find that file any more. It may have been moved or deleted.".into());
    }
    Ok(())
}

fn is_safe_address(address: &str) -> bool {
    address.starts_with("https://")
        && !address.bytes().any(|b| b <= b' ' || b == b'"' || b == b'\'' || b >= 0x7f)
}
