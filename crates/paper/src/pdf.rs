//! Reading PDF files. A PDF can come from anywhere, so it is read in a program
//! of its own, by Poppler on Linux and PDFium on Windows: a damaged or hostile
//! file can only stop that program, and never the desktop.

use companion_core::log;
use crate::Paragraph;
use image::RgbImage;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trouble {
    /// It needs a password.
    Locked,
    Broken,
    /// There is nothing but pictures in it.
    NoWords,
    Disk,
    /// The program that reads PDFs is not on this computer.
    Missing,
}

impl Trouble {
    pub fn words(self) -> &'static str {
        match self {
            Self::Locked => "This document needs a password.",
            Self::Broken => "I can't read this document. It may be damaged. Try getting it again from where it came from.",
            Self::NoWords => "This document is a picture of words, so I can't make the words larger by themselves. Try one of the other sizes.",
            Self::Disk => "I could not get this ready. The disk may be full.",
            Self::Missing if cfg!(windows) => "The part of Companion that reads PDFs could not start. A helper can check that the disk is not full, and that security software is not stopping Companion.",
            Self::Missing => "The part of the computer that reads PDFs is missing. A helper can install “poppler-utils”.",
        }
    }
}

pub struct Pdf {
    path: PathBuf,
    pub pages: usize,
    /// An unlocked copy, deleted when the document is closed.
    _unlocked: Option<tempfile::NamedTempFile>,
}

impl Pdf {
    pub fn open(path: &Path) -> Result<Self, Trouble> {
        Ok(Self { pages: engine::pages(path)?, path: path.into(), _unlocked: None })
    }

    /// Makes an unlocked copy in a private folder for as long as it is open.
    pub fn unlock(path: &Path, password: &str, scratch: &Path) -> Result<Self, Trouble> {
        let copy = tempfile::Builder::new().suffix(".pdf").tempfile_in(scratch).map_err(|_| Trouble::Disk)?;
        engine::unlock(path, password, copy.path())?;
        Ok(Self { pages: engine::pages(copy.path())?, path: copy.path().into(), _unlocked: Some(copy) })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `width` is in dots.
    pub fn draw(&self, page: usize, width: u32) -> Option<RgbImage> {
        engine::draw(&self.path, page, width.clamp(50, 6000))
    }

    /// The words on a page, in the order they are read.
    pub fn words(&self, page: usize) -> Vec<Paragraph> {
        engine::words(&self.path, page)
    }

    /// Where these words are on a page: left, top, width and height, as parts
    /// of the page. A run over two lines is two places.
    pub fn places(&self, page: usize, words: &str) -> Vec<[f32; 4]> {
        engine::places(&self.path, page, words)
    }
}

mod engine {
    use super::*;
    use std::{
        io::{Read, Write},
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    /// Runs one of the tools, but never for longer than a minute.
    fn run(mut command: Command, input: &[u8]) -> Result<(bool, Vec<u8>, String), Trouble> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().inspect_err(log::because("starting the part that reads PDFs")).map_err(|_| Trouble::Missing)?;
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(input);
        }
        let (mut out, mut complaints) = (child.stdout.take(), child.stderr.take());
        let read = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = out.as_mut().map(|out| out.read_to_end(&mut bytes));
            bytes
        });
        let read_complaints = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            // A damaged file can cause endless complaints.
            let _ = complaints.as_mut().map(|pipe| pipe.take(100_000).read_to_end(&mut bytes));
            String::from_utf8_lossy(&bytes).into_owned()
        });
        let started = Instant::now();
        let ok = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) if started.elapsed() < Duration::from_secs(60) => std::thread::sleep(Duration::from_millis(4)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
        };
        if !ok {
            log::note("FAILED reading or changing a PDF");
        }
        Ok((ok, read.join().unwrap_or_default(), read_complaints.join().unwrap_or_default()))
    }

    /// A name that starts with a dash must not be taken for an instruction.
    fn full(path: &Path) -> PathBuf {
        std::path::absolute(path).unwrap_or_else(|_| path.into())
    }

    pub fn pages(path: &Path) -> Result<usize, Trouble> {
        let (ok, out, complaint) = run(tools::pages(&full(path)), b"")?;
        if complaint.contains("Incorrect password") {
            return Err(Trouble::Locked);
        }
        if complaint.contains("PDFium is missing") {
            return Err(Trouble::Missing);
        }
        let out = String::from_utf8_lossy(&out);
        let pages = out.lines().find_map(|line| line.strip_prefix("Pages:")).and_then(|count| count.trim().parse().ok());
        pages.filter(|pages| ok && *pages > 0).ok_or(Trouble::Broken)
    }

    /// The password goes through a pipe, where other programs can't see it.
    pub fn unlock(path: &Path, password: &str, to: &Path) -> Result<(), Trouble> {
        let (_, _, complaint) = run(tools::unlock(&full(path), to), password.as_bytes())?;
        if complaint.contains("invalid password") { Err(Trouble::Locked) } else { Ok(()) }
    }

    pub fn draw(path: &Path, page: usize, width: u32) -> Option<RgbImage> {
        let (ok, out, _) = run(tools::draw(&full(path), &(page + 1).to_string(), &width.to_string()), b"").ok()?;
        ok.then(|| image::load_from_memory(&out).ok()).flatten().map(|page| page.into_rgb8())
    }

    /// The words of a page and where they are, in the form `layout` reads.
    fn text(path: &Path, page: usize) -> Option<String> {
        let (_, out, _) = run(tools::text(&full(path), &(page + 1).to_string()), b"").ok()?;
        Some(String::from_utf8_lossy(&out).into_owned())
    }

    pub fn words(path: &Path, page: usize) -> Vec<Paragraph> {
        text(path, page).map(|found| super::layout::paragraphs(&found)).unwrap_or_default()
    }

    pub fn places(path: &Path, page: usize, words: &str) -> Vec<[f32; 4]> {
        text(path, page).map(|found| super::layout::places(&found, words)).unwrap_or_default()
    }
}

/// Poppler's tools, which the system provides.
#[cfg(not(windows))]
mod tools {
    use std::{path::Path, process::Command};

    fn tool(name: &str) -> Command {
        let mut command = Command::new(name);
        command.env("LC_ALL", "C.UTF-8");
        command
    }

    pub fn pages(path: &Path) -> Command {
        let mut command = tool("pdfinfo");
        command.arg(path);
        command
    }

    pub fn unlock(path: &Path, to: &Path) -> Command {
        let mut command = tool("qpdf");
        command.arg("--password-file=-").arg("--decrypt").arg(path).arg(to);
        command
    }

    pub fn draw(path: &Path, number: &str, width: &str) -> Command {
        let mut command = tool("pdftoppm");
        command.args(["-f", number, "-l", number, "-scale-to-x", width, "-scale-to-y", "-1"]).arg(path);
        command
    }

    pub fn text(path: &Path, number: &str) -> Command {
        let mut command = tool("pdftotext");
        command.args(["-f", number, "-l", number, "-bbox-layout"]).arg(path).arg("-");
        command
    }
}

/// Companion itself, started again as its PDF part. See `part.rs`.
#[cfg(windows)]
mod tools {
    use std::{os::windows::process::CommandExt, path::Path, process::Command};

    /// So that no black window flashes up.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn tool(what: &str, path: &Path) -> Command {
        // A test is not Companion, so it may name a program that has the part.
        let other = std::env::var_os("COMPANION_PDF_PART").filter(|_| cfg!(debug_assertions));
        let mut command = Command::new(other.map_or_else(|| std::env::current_exe().unwrap_or_default(), Into::into));
        command.args(["--part", "pdf", what]).arg(path).creation_flags(CREATE_NO_WINDOW);
        command
    }

    pub fn pages(path: &Path) -> Command {
        tool("pages", path)
    }

    pub fn unlock(path: &Path, to: &Path) -> Command {
        let mut command = tool("unlock", path);
        command.arg(to);
        command
    }

    pub fn draw(path: &Path, number: &str, width: &str) -> Command {
        let mut command = tool("draw", path);
        command.args([number, width]);
        command
    }

    pub fn text(path: &Path, number: &str) -> Command {
        let mut command = tool("words", path);
        command.arg(number);
        command
    }
}

/// Turns the places of words on a page back into paragraphs.
mod layout {
    use super::Paragraph;

    struct Line {
        left: f32,
        right: f32,
        height: f32,
        /// How wide its first word is.
        first: f32,
        text: String,
    }

    fn number(tag: &str, name: &str) -> f32 {
        let from = tag.find(name).map(|at| at + name.len() + 2);
        from.and_then(|from| tag.get(from..)).and_then(|rest| rest.split('"').next()).and_then(|value| value.parse().ok()).unwrap_or_default()
    }

    fn plain(text: &str) -> String {
        text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&apos;", "'").replace("&amp;", "&")
    }

    fn blocks(page: &str) -> Vec<Vec<Line>> {
        let mut blocks: Vec<Vec<Line>> = Vec::new();
        for row in page.lines().map(str::trim) {
            if row.starts_with("<block") {
                blocks.push(Vec::new());
            } else if let (true, Some(block)) = (row.starts_with("<line"), blocks.last_mut()) {
                block.push(Line { left: number(row, "xMin"), right: number(row, "xMax"), height: 0.0, first: 0.0, text: String::new() });
            } else if let (true, Some(line)) = (row.starts_with("<word"), blocks.last_mut().and_then(|block| block.last_mut())) {
                let Some((tag, word)) = row.split_once('>') else { continue };
                let word = plain(word.strip_suffix("</word>").unwrap_or(word));
                if line.text.is_empty() {
                    line.first = number(tag, "xMax") - number(tag, "xMin");
                } else {
                    line.text.push(' ');
                }
                line.height = line.height.max(number(tag, "yMax") - number(tag, "yMin"));
                line.text.push_str(&word);
            }
        }
        blocks.iter_mut().for_each(|block| block.retain(|line| !line.text.is_empty()));
        blocks.retain(|block| !block.is_empty());
        blocks
    }

    pub fn places(page: &str, wanted: &str) -> Vec<[f32; 4]> {
        let tidy = |word: &str| word.trim_matches(['.', ',', ';', ':', '(', ')']).to_lowercase();
        let wanted: Vec<String> = wanted.split_whitespace().map(tidy).filter(|word| !word.is_empty()).collect();
        let (mut width, mut height) = (0.0, 0.0);
        let mut words: Vec<(String, [f32; 4])> = Vec::new();
        for row in page.lines().map(str::trim) {
            if row.starts_with("<page") {
                (width, height) = (number(row, "width"), number(row, "height"));
            } else if let Some((tag, word)) = row.strip_prefix("<word").and_then(|row| row.split_once('>')) {
                let word = tidy(&plain(word.strip_suffix("</word>").unwrap_or(word)));
                if !word.is_empty() {
                    words.push((word, [number(tag, "xMin"), number(tag, "yMin"), number(tag, "xMax"), number(tag, "yMax")]));
                }
            }
        }
        if wanted.is_empty() || width <= 0.0 || height <= 0.0 {
            return Vec::new();
        }
        let mut found: Vec<[f32; 4]> = Vec::new();
        for run in words.windows(wanted.len()).filter(|run| run.iter().zip(&wanted).all(|((word, _), wanted)| word == wanted)) {
            let start = found.len();
            for (_, place) in run {
                match found[start..].last_mut() {
                    // The same line, a little further on.
                    Some(last) if place[0] >= last[0] && place[1] < last[3] && place[3] > last[1] => *last = [last[0], last[1].min(place[1]), place[2].max(last[2]), last[3].max(place[3])],
                    _ => found.push(*place),
                }
            }
        }
        found.iter().map(|at| [at[0] / width, at[1] / height, (at[2] - at[0]) / width, (at[3] - at[1]) / height]).collect()
    }

    pub fn paragraphs(page: &str) -> Vec<Paragraph> {
        let blocks = blocks(page);
        let mut heights: Vec<f32> = blocks.iter().flatten().flat_map(|line| std::iter::repeat_n(line.height, line.text.len() / 10 + 1)).collect();
        heights.sort_by(f32::total_cmp);
        let usual = heights.get(heights.len() / 2).copied().unwrap_or(12.0);
        let mut found = Vec::new();
        for block in &blocks {
            let left = block.iter().map(|line| line.left).fold(f32::MAX, f32::min);
            // How far lines that start here go across, anywhere on the page.
            let edge = blocks.iter().flatten().filter(|line| (line.left - left).abs() < 12.0).map(|line| line.right).fold(0.0, f32::max);
            let mut text = String::new();
            for (index, line) in block.iter().enumerate() {
                match text.strip_suffix('-') {
                    Some(start) if line.text.starts_with(char::is_lowercase) => text = start.to_owned(),
                    _ if !text.is_empty() => text.push(' '),
                    _ => {}
                }
                text.push_str(&line.text);
                // The line ended early on purpose if the next word would have fitted.
                let ends = block.get(index + 1).is_none_or(|next| line.right + next.first + line.height * 0.4 < edge || (next.height - line.height).abs() > usual * 0.2);
                if ends {
                    let heading = line.height > usual * 1.18 && text.len() < 140;
                    found.push(Paragraph { text: std::mem::take(&mut text), heading, cells: Vec::new() });
                }
            }
        }
        found
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn line(left: u32, right: u32, height: u32, words: &str) -> String {
            let words: String = words.split(' ').map(|word| format!("<word xMin=\"0\" yMin=\"0\" xMax=\"{}\" yMax=\"{height}\">{word}</word>\n", word.len() * 6)).collect();
            format!("<line xMin=\"{left}\" yMin=\"0\" xMax=\"{right}\" yMax=\"{height}\">\n{words}</line>\n")
        }

        #[test]
        fn lines_join_into_paragraphs_and_addresses_do_not() {
            let page = format!(
                "<block xMin=\"50\">\n{}</block>\n<block>\n{}{}{}</block>\n<block>\n{}{}</block>",
                line(50, 250, 22, "Your electricity bill"),
                line(50, 540, 12, "We have read your meter and this is what we found when we came to exam-"),
                line(50, 530, 12, "ine it on Tuesday. Please pay £42.10 &amp; keep this letter somewhere safe in case you need"),
                line(50, 120, 12, "it again."),
                line(50, 130, 12, "10 High Street"),
                line(50, 100, 12, "Norwich"),
            );
            let found = paragraphs(&page);
            assert_eq!(found.iter().map(|p| p.heading).collect::<Vec<_>>(), [true, false, false, false], "{found:?}");
            assert!(found[1].text.contains("examine it") && found[1].text.contains("£42.10 & keep") && found[1].text.ends_with("it again."));
            assert_eq!((found[2].text.as_str(), found[3].text.as_str()), ("10 High Street", "Norwich"));

            let word = |x: u32, y: u32, word: &str| format!("<word xMin=\"{x}\" yMin=\"{y}\" xMax=\"{}\" yMax=\"{}\">{word}</word>\n", x + 20, y + 10);
            let page = format!("<page width=\"200\" height=\"100\">\n{}{}{}{}", word(10, 20, "Total:"), word(40, 21, "to"), word(100, 40, "pay"), word(100, 60, "£42.10."));
            assert_eq!(places(&page, "total to pay"), [[0.05, 0.2, 0.25, 0.11], [0.5, 0.4, 0.1, 0.1]]);
            assert_eq!(places(&page, "£42.10").len(), 1);
            assert!(places(&page, "£42").is_empty());
        }
    }
}
