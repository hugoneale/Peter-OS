//! A report for whoever is mending Companion: how the computer is, and the notes
//! about what went wrong, in one file that is easy to send.

use crate::{
    app::App,
    widgets::{self, Style},
};
use chrono::Local;
use companion_core::log;
use companion_platform::{self as platform, Folders};
use eframe::egui::{Context, Ui};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

/// Enough for several days, and still quick to send.
const LONGEST: usize = 400_000;
/// How many of the newest lines are shown on the screen.
const SHOWN: usize = 40;

#[derive(Default)]
pub struct Report {
    /// What the user says happened, if they want to.
    pub happened: String,
    /// What would be in the file, while it is being looked at.
    look: Option<String>,
    /// Where the last one was saved.
    saved: Option<PathBuf>,
}

/// Where the notes are kept.
pub fn folder() -> PathBuf {
    platform::data_dir().join("logs")
}

fn put_together(happened: &str, facts: &[String], notes: &str) -> String {
    let mut from = notes.len().saturating_sub(LONGEST);
    while !notes.is_char_boundary(from) {
        from += 1;
    }
    // Not from the middle of a line.
    if from > 0 {
        from += notes[from..].find('\n').map_or(0, |end| end + 1);
    }
    let happened = if happened.trim().is_empty() { "(nothing was written)" } else { happened.trim() };
    format!("Companion report\n\nWhat happened:\n{happened}\n\nThe computer:\n{}\n\nNotes, newest last:\n{}", facts.join("\n"), &notes[from..])
}

/// The first of these folders that lets a file be saved in it.
fn save(folders: &Folders, text: &str) -> Option<PathBuf> {
    let name = format!("Companion report {}.txt", Local::now().format("%Y-%m-%d %H.%M.%S"));
    [&folders.downloads, &folders.desktop, &folders.documents].into_iter().flatten().filter(|folder| folder.is_dir()).map(|folder| folder.join(&name)).find(|path| std::fs::write(path, text).is_ok())
}

/// For when Companion can't open its own screen.
pub fn save_without_screen() -> Option<PathBuf> {
    let facts = [format!("Companion {} on {}", env!("CARGO_PKG_VERSION"), platform::about_computer()), "The screen was not open.".to_owned()];
    save(&platform::folders(), &put_together("", &facts, &log::read(&folder())))
}

/// Goes up with each picture of the screen, while Companion is in front.
static ALIVE: AtomicU64 = AtomicU64::new(0);
/// Another app is in front, so few pictures are drawn and that is no fault.
const BEHIND: u64 = u64::MAX;
/// Seconds. A slow computer can be busy for a while without being stuck.
const FROZEN: u32 = 90;

pub fn screen_is_alive(in_front: bool) {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    ALIVE.store(if in_front { COUNT.fetch_add(1, Ordering::Relaxed) + 1 } else { BEHIND }, Ordering::Relaxed);
}

/// Notices when the screen stops answering, which leaves no fault of its own.
/// Rounds are counted, and not time, so that a computer that has been asleep is
/// not taken for one that is stuck.
pub fn watch_the_screen() {
    std::thread::spawn(|| {
        let (mut last, mut rounds) = (BEHIND, 0);
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let now = ALIVE.load(Ordering::Relaxed);
            if now == BEHIND || now != last {
                if rounds >= 8 {
                    log::number("the screen answers again, after seconds", rounds);
                }
                (last, rounds) = (now, 0);
            } else {
                rounds += 1;
                if rounds == 8 {
                    log::note("FAILED the screen has not answered for 8 seconds");
                }
                // Whoever is here can't get out of it, so the watcher opens it
                // again. A question from Windows also stops the pictures, but
                // then the window still answers.
                if rounds >= FROZEN && platform::screen_is_frozen() {
                    log::number("the screen is closed because it was stuck, after seconds", rounds);
                    platform::end_at_once();
                }
            }
        }
    });
}

impl App {
    fn report_text(&self, ctx: &Context) -> String {
        let mut facts = self.facts();
        let size = ctx.content_rect().size() * ctx.pixels_per_point();
        facts.push(format!("Screen: {:.0} by {:.0}, drawn at {:.2}, writing at {:.2}", size.x, size.y, ctx.pixels_per_point(), self.settings.text_scale));
        let here = |yes: bool| if yes { "here" } else { "not here" };
        facts.push(format!("Parts: internet {}, music and films {}, documents {}", here(self.web.is_possible()), here(self.player.is_possible()), here(self.desk.is_possible())));
        put_together(&self.report.happened, &facts, &log::read(&self.store.dir().join("logs")))
    }

    pub fn report_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::words(ui, &look, "This makes one file that shows what went wrong, for whoever is mending Companion. It says which buttons and screens were used and when, but not what is in your letters, email, money or passwords.");
        widgets::field(ui, &look, "What happened? You can leave this empty", &mut self.report.happened, ui.available_width() - 4.0, true);
        let picked = ui.horizontal_wrapped(|ui| {
            let save = widgets::button(ui, &look, None, "Save the report", Style::Main).clicked();
            let copy = widgets::button(ui, &look, None, "Copy it", Style::Plain).clicked();
            let see = widgets::button(ui, &look, None, if self.report.look.is_some() { "Hide it" } else { "See what is in it" }, Style::Outline).clicked();
            (save, copy, see)
        });
        match picked.inner {
            (true, ..) => {
                self.report.saved = save(&self.folders, &self.report_text(&ctx));
                self.say(if self.report.saved.is_some() { "I have saved the report. Now send it to whoever is helping you." } else { "I could not save the report. The disk may be full. Try Copy it instead." });
            }
            (_, true, _) => {
                ctx.copy_text(self.report_text(&ctx));
                self.say("Copied. Now paste it into a message to whoever is helping you.");
            }
            (.., true) => self.report.look = if self.report.look.is_some() { None } else { Some(self.report_text(&ctx)) },
            _ => {}
        }
        if let Some(path) = self.report.saved.clone() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let place = path.parent().and_then(|folder| folder.file_name()).unwrap_or_default().to_string_lossy();
            widgets::panel(ui, &look, |ui| widgets::ink(ui, &look, &format!("Saved in {place} as “{name}”."), 20.0, true));
            if widgets::button(ui, &look, None, "Show me the file", Style::Plain).clicked() {
                match platform::show_in_folder(&path) {
                    Ok(()) => self.say("I am opening the folder. Press the Home button on the screen to come back here."),
                    Err(why) => self.say(why),
                }
            }
        }
        if let Some(text) = &self.report.look {
            let (about, notes) = text.split_once("Notes, newest last:\n").unwrap_or((text, ""));
            let lines: Vec<&str> = notes.lines().collect();
            let newest = &lines[lines.len().saturating_sub(SHOWN)..];
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, about.trim(), 17.0, false);
                let count = if newest.len() < lines.len() { format!("The newest {} of {} notes. The file has the rest.", newest.len(), lines.len()) } else { "Every note:".into() };
                widgets::ink(ui, &look, &count, 17.0, true);
                widgets::ink(ui, &look, &newest.join("\n"), 15.0, false);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_keeps_the_newest_notes_in_whole_lines() {
        let notes: String = (0..30_000).map(|at| format!("é note number {at}\n")).collect();
        let report = put_together(" It closed. ", &["Fedora".into()], &notes);
        assert!(report.starts_with("Companion report\n\nWhat happened:\nIt closed.\n\nThe computer:\nFedora\n"));
        let kept = report.split_once("newest last:\n").unwrap().1;
        assert!(kept.starts_with("é note number ") && kept.ends_with("é note number 29999\n") && kept.len() <= LONGEST);
        assert!(put_together("", &[], "").contains("(nothing was written)"));
    }
}
