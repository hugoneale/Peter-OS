use crate::{
    app::App,
    widgets::{self, Style},
};
use companion_core::{intent::today, letters};
use companion_platform as platform;
use eframe::egui::{Margin, TextEdit, Ui};
use std::{
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub struct Letter {
    title: String,
    text: String,
    path: Option<PathBuf>,
    changed: Option<Instant>,
    trouble: bool,
}

impl Letter {
    pub fn new(text: String) -> Self {
        Self { title: String::new(), text, path: None, changed: None, trouble: false }
    }

    pub fn opened(path: PathBuf, text: String) -> Self {
        let title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        Self { title, text, path: Some(path), changed: None, trouble: false }
    }

    pub fn title(&self) -> &str {
        if self.title.trim().is_empty() { "Letter" } else { self.title.trim() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn needs_saving(&self) -> bool {
        self.changed.is_some()
    }

    pub fn is_time_to_save(&self) -> bool {
        self.changed.is_some_and(|at| at.elapsed() > Duration::from_millis(1500))
    }

    pub fn save(&mut self, folder: &Path) -> io::Result<PathBuf> {
        let path = self.path.clone().unwrap_or_else(|| letters::new_path(folder, &self.title, today()));
        letters::save(&path, &self.text)?;
        self.path = Some(path.clone());
        self.changed = None;
        self.trouble = false;
        Ok(path)
    }

    /// Keeps the letter marked as unsaved and waits before trying again.
    pub fn failed(&mut self) {
        self.changed = Some(Instant::now() + Duration::from_secs(20));
        self.trouble = true;
    }
}

impl App {
    pub fn letter_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(letter) = &mut self.letter else { return };
        widgets::heading(ui, &look, "Your letter");
        let width = ui.available_width();
        if letter.path.is_none() {
            let named = widgets::field(ui, &look, "What is it about? This becomes its name.", &mut letter.title, width, true);
            // The name is used for the file, so wait until it has been finished.
            if named.has_focus() && letter.changed.is_some() {
                letter.changed = Some(Instant::now());
            }
        } else {
            widgets::words(ui, &look, &format!("“{}”", letter.title()));
        }
        let state = if letter.trouble {
            "Not saved yet. Please leave this open."
        } else if letter.changed.is_some() {
            "Saving…"
        } else if letter.path.is_some() {
            "Your letter is saved in Documents."
        } else {
            "It will save by itself when you start typing."
        };
        let edit = TextEdit::multiline(&mut letter.text)
            .font(look.text(22.0))
            .text_color(look.ink)
            .margin(Margin::same(24))
            .desired_rows(12)
            .desired_width(width);
        let response = ui.add(edit);
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_label("Your letter"));
        if response.changed() {
            letter.changed = Some(Instant::now());
            ui.ctx().request_repaint_after(Duration::from_millis(1600));
        }
        widgets::words(ui, &look, state);
        let text = letter.text.clone();
        ui.horizontal_wrapped(|ui| {
            if self.is_speaking() {
                if widgets::button(ui, &look, None, "Stop reading", Style::Plain).clicked() {
                    self.stop_speaking();
                }
            } else if widgets::button(ui, &look, None, "Read it to me", Style::Plain).clicked() {
                self.read_aloud(&text);
            }
            if widgets::button(ui, &look, None, "Print", Style::Plain).clicked() {
                if let Some(letter) = self.letter.as_mut().filter(|letter| letter.path.is_none()) {
                    letter.changed = Some(Instant::now());
                }
                self.save_letter();
                if let Some(path) = self.letter.as_ref().and_then(|letter| letter.path.clone()) {
                    match platform::print_file(&path) {
                        Ok(()) => self.say("I have sent your letter to the printer."),
                        Err(why) => self.say(why),
                    }
                }
            }
            if widgets::button(ui, &look, None, "Finish", Style::Main).clicked() {
                self.save_letter();
                if self.letter.as_ref().is_some_and(|letter| !letter.needs_saving()) {
                    self.letter = None;
                    let ctx = ui.ctx().clone();
                    self.look_for_files(&ctx);
                    self.say("Your letter is finished. You can find it in Documents.");
                }
            }
        });
    }
}
