use crate::{
    app::App,
    layout::{self, Kind, Tile},
    widgets::{self, Icon, Style},
};
use companion_core::{
    intent::Page,
    scam::{Done, How, signs},
};
use eframe::egui::{Context, Frame, Margin, RichText, Role, Stroke, TextEdit, Ui, ViewportCommand, WidgetInfo};

/// Nothing here is saved, and it is forgotten when the page is left.
#[derive(Default)]
pub struct ScamCheck {
    how: How,
    text: String,
    /// Signs that were noticed before it came here.
    known: Vec<String>,
    found: Option<Vec<String>>,
    done: Option<Done>,
    /// It came from an email, so it locks when emails do.
    pub private: bool,
}

impl ScamCheck {
    /// Each of its screens starts at the top.
    pub fn place(&self) -> (bool, bool) {
        (self.found.is_some(), self.done.is_some())
    }
}

impl App {
    /// Opens with the words already in it, when they come from an email or a page.
    pub fn check_for_scam(&mut self, how: How, text: Option<(String, Vec<String>)>, ctx: &Context) {
        let private = how == How::Email && text.is_some();
        self.go(Page::Scam, ctx);
        self.scam = ScamCheck { how, private, ..ScamCheck::default() };
        if let Some((text, known)) = text {
            self.scam.known = known;
            self.scam.text = text.chars().take(12_000).collect();
            self.look_for_signs();
        } else {
            self.say("Take your time. Nothing needs to be done in a hurry. Tell me what happened.");
        }
    }

    fn look_for_signs(&mut self) {
        let mut found = self.scam.known.clone();
        for sign in signs(&self.scam.text) {
            // The same trick may already have been described in other words.
            if !found.contains(&sign) && found.len() < 5 {
                found.push(sign);
            }
        }
        let how = self.scam.how;
        self.say(match found.first() {
            Some(first) => format!("This looks like it could be a scam. {first} {}", how.advice()[0]),
            None => format!("I did not notice a common trick, but I can't promise that it is safe. Ring the company or person on a number you already have. {}", how.advice()[0]),
        });
        self.scam.found = Some(found);
    }

    pub fn scam_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::heading(ui, &look, "Is this a scam?");
        if self.scam.found.is_some() || self.scam.done.is_some() {
            return self.scam_answer(ui, &ctx);
        }
        widgets::words(ui, &look, "Being asked for money or details? Stop here first. It is always all right to wait.");
        widgets::subheading(ui, &look, "How did it come?");
        ui.horizontal_wrapped(|ui| {
            for how in How::ALL {
                let on = self.scam.how == how;
                let words = if on { format!("• {}", how.name()) } else { how.name().to_owned() };
                let shown = widgets::small(ui, &look, &words, if on { look.surface } else { look.navigation }, if on { look.ink } else { look.on_dark });
                shown.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, how.name()));
                if shown.clicked() {
                    self.scam.how = how;
                }
            }
        });
        let label = match self.scam.how {
            How::Call | How::Visit => "What did they say or ask for? Your own words are fine.",
            How::Website => "Type its web address, or what it says",
            _ => "Type what it says, or copy it and press Paste",
        };
        let name = ui.label(RichText::new(label).font(look.bold(20.0)).color(look.on_dark));
        let edit = TextEdit::multiline(&mut self.scam.text).font(look.text(22.0)).text_color(look.ink).margin(Margin::same(18)).desired_rows(5).desired_width(ui.available_width());
        let field = ui.add(edit).labelled_by(name.id);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Check it", Style::Main).clicked() {
                if self.scam.text.trim().is_empty() {
                    self.say("Please type a few words about it first.");
                } else {
                    self.look_for_signs();
                }
            }
            if widgets::button(ui, &look, None, "Paste", Style::Plain).clicked() {
                field.request_focus();
                ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
            }
        });
        self.already_done(ui);
    }

    fn already_done(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::subheading(ui, &look, "Has something already happened?");
        let tiles = Done::ALL.map(|done| Tile { icon: None, title: done.name(), about: "", kind: Kind::Open });
        if let Some(index) = layout::tiles(ui, &look, 215.0, 4, &tiles) {
            let done = Done::ALL[index];
            self.scam.done = Some(done);
            self.say(format!("You are not the only one, and it is not your fault. {}", done.advice()[0]));
        }
    }

    fn scam_answer(&mut self, ui: &mut Ui, ctx: &Context) {
        let look = self.look;
        let found = self.scam.found.clone().unwrap_or_default();
        let done = self.scam.done;
        let bad = done.is_some() || !found.is_empty();
        Frame::new().fill(if bad { look.warning } else { look.surface }).stroke(Stroke::new(3.0, look.ink)).corner_radius(14).inner_margin(Margin::same(20)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let title = match done {
                Some(_) => "It is not your fault. Do this now",
                None if bad => "Be careful. This could be a scam",
                None => "I did not notice a common trick",
            };
            widgets::ink(ui, &look, title, 28.0, true);
            if done.is_some() {
                return;
            }
            for sign in &found {
                widgets::ink(ui, &look, &format!("•  {sign}"), 20.0, false);
            }
            if !bad {
                widgets::ink(ui, &look, "I can't promise that it is safe. New tricks appear all the time. If it asks for money or details, ring the company or person first, on a number you already have.", 20.0, false);
            }
        });
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "What to do", 24.0, true);
            let steps = done.map_or(self.scam.how.advice(), Done::advice);
            for (index, step) in steps.iter().enumerate() {
                widgets::ink(ui, &look, &format!("{}.  {step}", index + 1), 21.0, false);
            }
        });
        let service = self.brain.is_connected().then(|| self.brain.name());
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Check something else", Style::Main).clicked() {
                self.scam = ScamCheck::default();
            }
            if widgets::button(ui, &look, Some(Icon::Document), "Print this", Style::Plain).clicked() {
                let steps = done.map_or(self.scam.how.advice(), Done::advice);
                let text = found.iter().map(String::as_str).chain(steps.iter().copied()).collect::<Vec<_>>().join("\n\n");
                self.print_words(Icon::Help, "Is this a scam?", "What to do", false, &text, ctx);
            }
            if let Some(service) = service.filter(|_| done.is_none()) {
                if widgets::button(ui, &look, None, &format!("Send it to {service} and ask"), Style::Outline).clicked() {
                    let text: String = self.scam.text.chars().take(3000).collect();
                    let how = self.scam.how.name().to_lowercase();
                    self.ask_ai(&format!("Could this be a scam? It came as {how}. Tell me the signs, never tell me that it is safe, and tell me what to do. It says: {text}"), ctx);
                }
            }
        });
        if done.is_none() {
            self.already_done(ui);
        }
    }
}
