//! Older kinds of file, and those of other programs. What they say is put in a
//! new file of the usual kind, which is what is changed and saved. The old file
//! itself is never written to.

mod doc;
mod odf;
mod plain;
mod ppt;
mod pots;
mod rtf;
mod xls;

use crate::pack::{Pack, Trouble};

/// The same as a new file, or `None` when it is not one of these kinds.
pub fn made_new(bytes: &[u8]) -> Option<Result<Pack, Trouble>> {
    if bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        let Some(pots) = pots::Pots::read(bytes) else { return Some(Err(Trouble::Damaged)) };
        return Some(if pots.has("EncryptedPackage") {
            Err(Trouble::Locked)
        } else if pots.has("WordDocument") {
            doc::read(&pots)
        } else if pots.has("Workbook") {
            xls::read(&pots)
        } else if pots.has("PowerPoint Document") {
            ppt::read(&pots)
        } else {
            Err(Trouble::Other)
        });
    }
    // Some programs put a few empty bytes in front.
    if bytes.iter().take(16).copied().skip_while(u8::is_ascii_whitespace).take(5).eq(*b"{\\rtf") {
        return Some(rtf::read(bytes));
    }
    let pack = Pack::read(bytes).ok()?;
    let kind = String::from_utf8_lossy(pack.part("mimetype")?).trim().to_owned();
    kind.starts_with("application/vnd.oasis.opendocument").then(|| odf::read(&pack, &kind))
}
