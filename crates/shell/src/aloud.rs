//! Reads any screen out loud, one piece at a time, with the place marked. It uses
//! what the screen says about itself, so it works everywhere, websites included.

use crate::{app::App, needs::{self, Helper, Line}};
use companion_core::settings::Steady;
use eframe::egui::{self, Context, Key, Rect, StrokeKind, accesskit::NodeId};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Aloud {
    /// The person has asked, and the screen is being looked at.
    asked: Option<Instant>,
    now: Option<Now>,
    /// What was last pointed at, or moved to.
    pointed: Option<NodeId>,
    focus: Option<NodeId>,
    /// What lit up last, for somebody with one button who hears it.
    lit: Option<String>,
    /// The words of what the keyboard is on.
    pub on: Option<String>,
}

struct Now {
    id: NodeId,
    words: String,
    since: Instant,
    place: Rect,
}

impl Aloud {
    pub fn is_reading(&self) -> bool {
        self.asked.is_some() || self.now.is_some()
    }
}

/// Which piece comes next. A website may have changed while it was being read, so
/// the piece is looked for by its words when it is not where it was.
fn after<'a>(lines: &[&'a Line], now: &Now) -> Option<&'a Line> {
    let at = lines.iter().position(|line| line.id == now.id && line.words == now.words).or_else(|| lines.iter().position(|line| line.words == now.words))?;
    lines.get(at + 1).copied()
}

impl App {
    pub fn read_screen(&mut self, ctx: &Context) {
        if self.reader.is_some() {
            return self.start_reading(ctx);
        }
        self.stop_speaking();
        self.aloud.now = None;
        self.aloud.asked = Some(Instant::now());
        ctx.request_repaint();
    }

    pub fn stop_reading(&mut self) {
        self.stop_speaking();
        self.aloud.asked = None;
        self.aloud.now = None;
    }

    /// Passes the settings on to the layer under the screens, and reads.
    pub fn needs_work(&mut self, ctx: &Context) {
        let needs = self.settings.needs;
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F8)) {
            if self.aloud.is_reading() || self.is_speaking() { self.stop_reading() } else { self.read_screen(ctx) }
        }
        self.helper_keys(ctx);
        let wanted = self.aloud.is_reading() || needs.point_to_hear || needs.take_turns > 0.0;
        let only_page = self.dialog.is_some() || !self.sheets.is_empty() || crate::typing::is_open(ctx);
        let shaky = needs.steady != Steady::Off;
        ctx.options_mut(|options| {
            let usual = egui::InputOptions::default();
            options.input_options.max_click_dist = if shaky { 40.0 } else { usual.max_click_dist };
            options.input_options.max_click_duration = if shaky { 10.0 } else { usual.max_click_duration };
        });
        if wanted {
            // It stays on afterwards, because a screen reader may have come along.
            ctx.enable_accesskit();
        }
        let (lines, focus) = ctx
            .with_plugin(|helper: &mut Helper| {
                helper.needs = needs;
                helper.wanted = wanted;
                helper.only_page = only_page;
                // Set again by whatever is drawn last.
                helper.page = None;
                if wanted { (std::mem::take(&mut helper.lines), helper.focus) } else { helper.lines.clear(); (Vec::new(), None) }
            })
            .unwrap_or_default();
        if !wanted {
            return;
        }
        self.read_on(&lines, ctx);
        if needs.take_turns > 0.0 && needs.point_to_hear && !self.aloud.is_reading() {
            let lit = ctx.with_plugin(|helper: &mut Helper| helper.turns.words()).flatten();
            if lit != self.aloud.lit {
                if let Some(words) = &lit {
                    self.speak(words);
                }
                self.aloud.lit = lit;
            }
            return;
        }
        if needs.point_to_hear && !self.aloud.is_reading() {
            self.hear_pointed(&lines, focus, ctx);
        }
    }

    fn read_on(&mut self, lines: &[Line], ctx: &Context) {
        if !self.aloud.is_reading() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        if lines.is_empty() {
            return;
        }
        let page: Vec<&Line> = lines.iter().filter(|line| line.in_page && !line.again).collect();
        if let Some(asked) = self.aloud.asked {
            // From the top of what can be seen, so that scrolling chooses the place.
            let screen = ctx.content_rect();
            let seen = |line: &&&Line| line.place.center().y > screen.top() + 4.0 && line.place.bottom() <= screen.bottom() + line.place.height() / 2.0;
            // Past the long lists of links that most websites start with.
            let first = page.iter().filter(seen).find(|line| line.title).or_else(|| page.iter().find(seen));
            match first {
                Some(line) => {
                    let line = (*line).clone();
                    self.aloud.asked = None;
                    self.read_line(&line, ctx);
                }
                // A website takes a moment to say what is on it.
                None if asked.elapsed() > Duration::from_secs(3) => {
                    self.aloud.asked = None;
                    self.say("I can't find any words here to read.");
                }
                None => {}
            }
            return;
        }
        let speaking = self.is_speaking();
        let Some(now) = &mut self.aloud.now else { return };
        if let Some(line) = page.iter().find(|line| line.id == now.id && line.words == now.words) {
            now.place = line.place;
        }
        if speaking || now.since.elapsed() < Duration::from_millis(450) {
            return;
        }
        match after(&page, now).cloned() {
            Some(line) => self.read_line(&line, ctx),
            None => {
                self.aloud.now = None;
                self.show("That is the end. Press Read this page to hear it again.");
            }
        }
    }

    fn read_line(&mut self, line: &Line, ctx: &Context) {
        ctx.with_plugin(|helper: &mut Helper| helper.bring_into_view(line.id));
        self.aloud.now = Some(Now { id: line.id, words: line.words.clone(), since: Instant::now(), place: line.place });
        self.show(line.words.clone());
        self.speak(&line.words);
    }

    /// The tests read whole screens, which would otherwise be heard.
    pub fn speak(&self, words: &str) {
        if !cfg!(test) {
            self.read_aloud(words);
        }
    }

    fn hear_pointed(&mut self, lines: &[Line], focus: Option<NodeId>, ctx: &Context) {
        if focus != self.aloud.focus {
            self.aloud.focus = focus;
            self.aloud.on = lines.iter().find(|line| Some(line.id) == focus).map(|line| line.words.clone());
            // Moving with the keyboard, not pressing with the mouse.
            if let Some(line) = lines.iter().find(|line| Some(line.id) == focus).filter(|_| ctx.input(|i| i.pointer.time_since_last_click() > 0.5)) {
                self.aloud.pointed = Some(line.id);
                return self.name_line(line);
            }
        }
        let (at, still) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.time_since_last_movement()));
        if still < 0.6 {
            return ctx.request_repaint_after(Duration::from_millis(200));
        }
        let line = at.and_then(|at| needs::under(lines, at));
        if line.map(|line| line.id) != self.aloud.pointed {
            self.aloud.pointed = line.map(|line| line.id);
            if let Some(line) = line {
                self.name_line(line);
            }
        }
    }

    /// What has just happened in a document, for somebody who hears the screen.
    pub fn tell_blind(&mut self, words: String, asked: bool) {
        if asked || self.settings.needs.point_to_hear {
            self.speak(&words);
            self.show(words);
        }
    }

    fn name_line(&mut self, line: &Line) {
        self.show(line.words.clone());
        self.speak(&line.words);
    }

    /// What is drawn over everything: the place being read, and the pointer.
    pub fn draw_needs(&self, ctx: &Context) {
        if let Some(now) = &self.aloud.now {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Debug, egui::Id::unique("reading here")));
            let place = now.place.expand(5.0).intersect(ctx.content_rect().shrink(2.0));
            if place.is_positive() {
                painter.rect_stroke(place, 8.0, egui::Stroke::new(7.0, egui::Color32::BLACK), StrokeKind::Outside);
                painter.rect_stroke(place, 8.0, egui::Stroke::new(4.0, self.look.warning), StrokeKind::Outside);
            }
        }
        // A question is in the middle, and the pointer is still where it was asked for.
        // The band would leave the question in the dark.
        let mut needs = self.settings.needs;
        needs.band &= self.dialog.is_none();
        needs::draw(ctx, &needs, &self.look);
        self.draw_reminder_light(ctx);
    }

    /// Called by whatever fills the screen. The last one to do so is what is read.
    pub fn is_the_page(ui: &egui::Ui) {
        let id = ui.unique_id().accesskit_id();
        ui.ctx().with_plugin(|helper: &mut Helper| helper.page = Some(id));
    }
}
