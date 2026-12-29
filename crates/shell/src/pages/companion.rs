//! Companion itself. One face, one question at a time, and large buttons in the
//! same places each time. It has the whole of Home when it is asked for, and a
//! panel at the side of every other screen.

use crate::{
    app::{App, Mood},
    layout::{self, Kind, Tile},
    sheets::Sheet,
    theme::Look,
    widgets::{self, Icon, Style},
};
use companion_core::{
    calendar::{Repeat, clock, day_said},
    intent::{self, Answer, Intent, Page, today},
};
use eframe::egui::{self, Align, Context, CornerRadius, Frame, Id, Layout, Margin, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};

/// Something else that may have been meant.
struct Guess {
    icon: Icon,
    title: String,
    about: String,
    intent: Intent,
}

/// Puts whatever is inside in the middle, once it is known how wide it is.
fn middle<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = Id::unique(("in the middle", name));
    let known = ui.data(|data| data.get_temp::<f32>(id));
    let room = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(((room - known.unwrap_or(room)) / 2.0).max(0.0).floor());
        let shown = ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.set_max_width(room);
            ui.horizontal_wrapped(add)
        });
        let wide = shown.inner.response.rect.width();
        if known.is_none_or(|known| (known - wide).abs() > 1.0) {
            ui.data_mut(|data| data.insert_temp(id, wide));
            ui.ctx().request_discard("something moved to the middle");
        }
        shown.inner.inner
    })
    .inner
}

fn centred(ui: &mut Ui, look: &Look, text: &str, size: f32, main: bool) {
    let font = if main { look.bold(size) } else { look.text(size) };
    ui.vertical_centered(|ui| {
        let shown = ui.add(egui::Label::new(RichText::new(text).font(font).color(if main { look.ink } else { look.ink_soft })).wrap());
        if main {
            shown.ctx.accesskit_node_builder(shown.id, |node| {
                node.set_role(egui::accesskit::Role::Heading);
                node.set_label(text);
            });
        }
    });
}

/// The word for what it is doing, in a shape of its own.
pub fn state(ui: &mut Ui, look: &Look, word: &str, size: f32) {
    let words = ui.painter().layout_no_wrap(word.to_owned(), look.bold(size), look.accent_words);
    let (rect, response) = ui.allocate_exact_size(words.size() + vec2(28.0, 12.0), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Companion: {word}")));
    ui.painter().rect(rect, CornerRadius::same((rect.height() / 2.0) as u8), look.accent_faint, Stroke::new(2.0, look.accent_words), StrokeKind::Inside);
    ui.painter().galley(rect.center() - words.size() / 2.0, words, look.accent_words);
}

/// The face, with room around it for its rings.
pub fn face(ui: &mut Ui, look: &Look, mood: Mood, size: f32) {
    let (area, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    widgets::face(ui.painter(), area, look.accent, look.on_accent, mood, ui.input(|i| i.time) as f32);
    if matches!(mood, Mood::Working) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
    }
}

/// Larger than any other button, for the one or two things to press.
fn large(ui: &mut Ui, look: &Look, icon: Option<Icon>, label: &str, style: Style) -> bool {
    let mut larger = *look;
    larger.scale *= 1.15;
    widgets::button(ui, &larger, icon, label, style).clicked()
}

/// Something true about what was asked, with a tick before it.
pub fn ticks(ui: &mut Ui, look: &Look, lines: &[&str]) {
    for line in lines {
        ui.horizontal_top(|ui| {
            let size = 22.0 * look.scale.min(1.4);
            let (area, _) = ui.allocate_exact_size(vec2(size, size + 4.0), Sense::hover());
            Icon::Tick.paint(ui.painter(), egui::Rect::from_center_size(area.center(), Vec2::splat(size * 0.8)), look.accent_words);
            ui.add(egui::Label::new(RichText::new(*line).font(look.text(20.0)).color(look.ink)).wrap());
        });
    }
}

/// The top of a question that Companion asks: its face, and what it needs.
pub fn asking(ui: &mut Ui, look: &Look, word: &str) {
    ui.horizontal(|ui| {
        face(ui, look, Mood::Asking, 120.0 * look.scale.min(1.15));
        state(ui, look, word, 20.0);
    });
}

impl App {
    /// Whether Companion has the whole of the page.
    pub fn on_stage(&self) -> bool {
        self.page == Page::Home && self.settings.setup_done && self.chat.is_open()
    }

    /// Whether there is a panel for it at the side.
    pub fn is_beside(&self) -> bool {
        self.chat.beside && self.page != Page::Home && self.settings.setup_done
    }

    /// Its name at the top of the list was pressed.
    pub fn open_companion(&mut self, roomy: bool, ctx: &Context) {
        if self.page == Page::Home || !roomy {
            if self.page != Page::Home {
                self.go(Page::Home, ctx);
            }
            if !self.chat.is_open() {
                self.chat.open = true;
                self.say("I'm ready when you are.");
                self.chat.turns.clear();
            }
        } else {
            self.chat.beside ^= true;
            self.say(if self.chat.beside { "I'm beside you on this screen. Ask me anything." } else { "I'm down here if you need me." });
        }
    }

    /// Large, with everything in the middle. The buttons are at the foot.
    fn stage(&mut self, ui: &mut Ui, mood: Mood, word: &str, inside: impl FnOnce(&mut Self, &mut Ui)) {
        let look = self.look;
        let height = layout::room_left(ui, 20.0);
        let id = Id::unique(("stage", word));
        let known = ui.data(|data| data.get_temp::<f32>(id)).unwrap_or(height);
        Frame::new().fill(look.surface).stroke(look.edge()).corner_radius(14).inner_margin(Margin::symmetric(30, 16)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 10.0;
            let top = ui.cursor().top();
            let spare = ((height - 34.0 - known) / 2.0).max(0.0);
            ui.add_space(spare);
            // Large writing needs the room more than the face does.
            let size = (height - 400.0 * look.scale).min(height * 0.32).clamp(84.0, 230.0);
            ui.vertical_centered(|ui| face(ui, &look, mood, size));
            middle(ui, "state", |ui| state(ui, &look, word, 21.0));
            inside(self, ui);
            let used = ui.cursor().top() - top - spare - 10.0;
            if (used - known).abs() > 1.0 {
                ui.data_mut(|data| data.insert_temp(id, used));
                ui.ctx().request_discard("the middle has moved");
            }
            ui.add_space((height - 34.0 - used - spare).max(0.0));
        });
    }

    /// Everything Companion shows on Home.
    pub fn companion_page(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.chat.meeting {
            return self.meeting(ui, &ctx);
        }
        if self.brain.is_thinking() || self.links.is_asking() {
            return self.thinking(ui);
        }
        if let Some(heard) = self.chat.unsure.clone() {
            return self.unsure(ui, &heard, &ctx);
        }
        if self.is_talking() && self.chat.turns.iter().all(|turn| !turn.mine) {
            return self.listening(ui);
        }
        if self.chat.turns.is_empty() {
            return self.ready_page(ui, &ctx);
        }
        self.chat_page(ui);
    }

    /// The first time, once: who it is and how to ask.
    fn meeting(&mut self, ui: &mut Ui, ctx: &Context) {
        let look = self.look;
        self.stage(ui, Mood::Ready, "Ready", |app, ui| {
            let name = app.settings.name.trim();
            let hello = if name.is_empty() { "Hello. I'm Companion.".to_owned() } else { format!("Hello {name}. I'm Companion.") };
            centred(ui, &look, &hello, 36.0, true);
            centred(ui, &look, "I live in this computer, and I'm here to help you use it. Ask me in your own words. You can't break anything.", 20.0, false);
            const THINGS: [(Icon, &str, &str); 3] = [
                (Icon::Microphone, "Talk to me", "Press Talk and speak. Take as long as you like."),
                (Icon::Keyboard, "Type to me", "There is a box on Home for anything you need."),
                (Icon::Lock, "I always ask first", "I never look at your money or email, or send anything, without a yes."),
            ];
            layout::blocks(ui, &look, 3, 230.0, 3, |ui, index, width| {
                let (icon, title, about) = THINGS[index];
                ui.vertical(|ui| {
                    ui.set_width(width);
                    widgets::panel(ui, &look, |ui| {
                        ui.set_min_height(96.0 * look.scale);
                        widgets::titled(ui, &look, icon, title, "");
                        widgets::ink(ui, &look, about, 18.0, false);
                    });
                });
            });
            let (mut talk, mut home) = (false, false);
            middle(ui, "meeting", |ui| {
                talk = app.can_talk() && large(ui, &look, Some(Icon::Microphone), "Try talking to me", Style::Main);
                home = large(ui, &look, Some(Icon::Home), "Go to Home", Style::Plain);
            });
            if talk || home {
                app.end_chat();
                app.show("I'm here to help. Choose something, or tell me what you need.");
            }
            if talk {
                app.start_talking(ctx);
            }
        });
    }

    /// Things to say, with the names of the user's own people in them.
    fn things_to_ask(&self) -> Vec<(Icon, String)> {
        let known = self.known_people();
        let seen = known.iter().find(|one| one.has_face).map(|one| format!("Show me photos of {}", one.name));
        let first = self.circle.people.living().next().and_then(|person| person.name.split_whitespace().next());
        vec![
            (Icon::Photo, seen.unwrap_or_else(|| "Show my pictures".into())),
            (Icon::Document, "How much was my last energy bill?".into()),
            (Icon::Calendar, format!("Remind me to {} tomorrow at 3 pm", first.map_or_else(|| "water the plants".into(), |name| format!("ring {name}")))),
            (Icon::Music, "Play some music".into()),
            (Icon::Shield, "Is this a scam?".into()),
            (Icon::Eye, "Make the writing bigger".into()),
        ]
    }

    fn ready_page(&mut self, ui: &mut Ui, ctx: &Context) {
        let look = self.look;
        let mood = self.mood();
        let room = layout::room_left(ui, 20.0);
        self.stage(ui, mood, mood.label(), |app, ui| {
            centred(ui, &look, "What would you like to do?", 34.0, true);
            let mut things = app.things_to_ask();
            // Talk and the box always fit, so fewer are offered when the writing is large.
            let room = room / look.scale;
            things.truncate(if room < 430.0 { 2 } else if room < 540.0 { 4 } else { 6 });
            let quoted: Vec<String> = things.iter().map(|(_, text)| format!("“{text}”")).collect();
            let tiles: Vec<_> = things.iter().zip(&quoted).map(|((icon, _), text)| Tile { icon: Some(*icon), title: text, about: "", kind: Kind::Open }).collect();
            if let Some(index) = layout::tiles(ui, &look, 250.0, 3, &tiles) {
                return app.search_everything(&things[index].1.clone(), ctx);
            }
            app.talk_or_type(ui, ctx, "Or type it here");
        });
    }

    /// Talk, and beside it a box with Ask at its end.
    fn talk_or_type(&mut self, ui: &mut Ui, ctx: &Context, label: &str) {
        let look = self.look;
        let (mut talk, mut ask) = (false, false);
        let mut typed = std::mem::take(&mut self.ask);
        let ready = std::mem::take(&mut self.chat.type_now);
        ui.horizontal_top(|ui| {
            if self.can_talk() && !self.is_talking() {
                ui.vertical(|ui| {
                    ui.add_space(20.0 * look.scale);
                    talk = large(ui, &look, Some(Icon::Microphone), "Talk", Style::Main);
                });
            }
            ask = ui.vertical(|ui| widgets::ask_beside(ui, &look, label, "Ask", &mut typed, ready)).inner;
        });
        if ask {
            self.search_everything(&typed, ctx);
        } else {
            self.ask = typed;
        }
        if talk {
            self.start_talking(ctx);
        }
    }

    fn listening(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ready = self.talk.as_ref().is_some_and(|talk| talk.ready);
        let (mood, word) = match self.mood() {
            Mood::Speaking => (Mood::Speaking, "Speaking"),
            _ if ready => (Mood::Listening, "I'm listening"),
            _ => (Mood::Working, "One moment"),
        };
        self.stage(ui, mood, word, |app, ui| {
            if ready {
                centred(ui, &look, "What can I do for you?", 34.0, true);
                centred(ui, &look, "Take your time. I'll wait until you have finished.", 21.0, false);
            } else {
                centred(ui, &look, "I'm getting the microphone ready.", 34.0, true);
            }
            ui.add_space(8.0);
            let mut stop = false;
            middle(ui, "listening", |ui| stop = large(ui, &look, None, "Stop listening", Style::Plain));
            if stop {
                app.end_talking("I have stopped listening. Press Talk whenever you need me.");
                app.chat.turns.clear();
            }
        });
    }

    fn thinking(&mut self, ui: &mut Ui) {
        let look = self.look;
        self.stage(ui, Mood::Working, "Thinking", |app, ui| {
            centred(ui, &look, &format!("“{}”", app.brain.asked()), 30.0, true);
            let place = if app.brain.stays_here() { "This stays on your computer. Nothing is being sent to anybody.".to_owned() } else { format!("I am asking {}, which is on the internet. You can stop me at any time.", app.brain.name()) };
            centred(ui, &look, &place, 20.0, false);
            ui.add_space(8.0);
            let mut stop = false;
            middle(ui, "thinking", |ui| stop = large(ui, &look, None, "Stop looking", Style::Plain));
            if stop {
                app.stop_asking();
            }
        });
    }

    /// Leaves a question without its answer.
    pub fn stop_asking(&mut self) {
        self.stop_link();
        self.brain.stop();
        self.say("I have stopped. Ask me something else whenever you like.");
    }

    // ---- When it is not sure ------------------------------------------------

    /// Nothing was understood. Companion takes the blame, and offers what is near.
    pub fn not_sure(&mut self, heard: &str) {
        self.say("I'm not sure what you meant. That is my fault, not yours.");
        self.chat.unsure = Some(heard.trim().to_owned());
    }

    fn guesses(&self, heard: &str) -> Vec<Guess> {
        let words = companion_core::intent::words(heard);
        let near = |text: &str| {
            let text = text.to_lowercase();
            words.iter().filter(|word| text.split(|c: char| !c.is_alphanumeric()).any(|one| one.len() > 3 && word.len() > 3 && (one.starts_with(word.as_str()) || word.starts_with(one)))).count()
        };
        let mut guesses = Vec::new();
        let mut files: Vec<_> = self.files.iter().map(|item| (near(&item.name), item)).filter(|(count, _)| *count > 0).collect();
        files.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
        for (_, item) in files.into_iter().take(2) {
            let search = companion_core::files::Search { text: item.name.to_lowercase(), ..Default::default() };
            guesses.push(Guess { icon: super::devices::kind_icon(Some(item.kind)), title: format!("Find “{}”", item.name), about: format!("In {}", item.folder), intent: Intent::Find(search) });
        }
        for (icon, page) in crate::app::PLACES.iter().chain([&crate::app::WATCH]).chain(&crate::app::MORE).filter(|(_, page)| near(crate::app::page_name(*page)) > 0).take(1) {
            guesses.push(Guess { icon: *icon, title: format!("Open {}", crate::app::page_name(*page)), about: String::new(), intent: Intent::Go(*page) });
        }
        guesses.push(Guess { icon: Icon::Globe, title: "Look for it on the internet".into(), about: "On the Internet page".into(), intent: Intent::SearchWeb(heard.to_owned()) });
        guesses
    }

    fn unsure(&mut self, ui: &mut Ui, heard: &str, ctx: &Context) {
        let look = self.look;
        self.stage(ui, Mood::Asking, "I'm not sure", |app, ui| {
            let guesses = app.guesses(heard);
            centred(ui, &look, if guesses.len() > 1 { "I didn't quite follow. Did you mean one of these?" } else { "I didn't quite follow. Shall I do this?" }, 32.0, true);
            centred(ui, &look, &format!("You said: “{heard}”"), 20.0, false);
            let tiles: Vec<_> = guesses.iter().map(|guess| Tile { icon: Some(guess.icon), title: &guess.title, about: &guess.about, kind: Kind::Open }).collect();
            if let Some(index) = layout::tiles(ui, &look, 300.0, 2, &tiles) {
                app.chat.unsure = None;
                return app.carry_out(guesses[index].intent.clone(), ctx);
            }
            ui.add_space(4.0);
            let helper = app.circle.people.helpers().next().map(|person| (person.id, format!("Ask {} for help", person.name.split_whitespace().next().unwrap_or_default())));
            let mut pressed = 0;
            middle(ui, "unsure", |ui| {
                if app.can_talk() && large(ui, &look, Some(Icon::Microphone), "Say it again", Style::Main) {
                    pressed = 1;
                }
                if large(ui, &look, Some(Icon::Keyboard), "Type it instead", Style::Plain) {
                    pressed = 2;
                }
                if let Some((_, label)) = &helper && large(ui, &look, Some(Icon::People), label, Style::Plain) {
                    pressed = 3;
                }
            });
            if pressed == 0 {
                return;
            }
            app.chat.unsure = None;
            app.chat.turns.clear();
            app.chat.open = true;
            match (pressed, helper) {
                (1, _) if !app.is_talking() => app.start_talking(ctx),
                (2, _) => {
                    app.ask = heard.to_owned();
                    app.chat.type_now = true;
                }
                (3, Some((id, _))) => app.open_sheet(Sheet::AskHelp(id)),
                _ => {}
            }
        });
    }

    // ---- Beside another screen ----------------------------------------------

    pub fn companion_beside(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let mood = self.mood();
        let mut close = false;
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.horizontal(|ui| {
            face(ui, &look, mood, 92.0);
            ui.vertical(|ui| {
                ui.add_space(8.0);
                widgets::ink(ui, &look, "Companion", 22.0, true);
                state(ui, &look, mood.label(), 16.0);
            });
        });
        let foot = 250.0 * look.scale;
        ScrollArea::vertical().id_salt("beside").max_height((ui.available_height() - foot).max(80.0)).auto_shrink([false, true]).show(ui, |ui| {
            widgets::ink(ui, &look, &self.caption().to_owned(), 21.0, true);
        });
        let mut typed = std::mem::take(&mut self.ask);
        let ask = widgets::ask_beside(ui, &look, "Ask me here", "Ask", &mut typed, false);
        if ask {
            self.request(&typed, &ctx);
        } else {
            self.ask = typed;
        }
        ui.horizontal_wrapped(|ui| {
            if (self.brain.is_thinking() || self.links.is_asking()) && widgets::small(ui, &look, "Stop looking", look.surface, look.ink).clicked() {
                self.stop_asking();
            }
            let helper = self.circle.people.helpers().next().map(|person| (person.id, person.name.split_whitespace().next().unwrap_or_default().to_owned()));
            if let Some((id, name)) = helper {
                if widgets::small_with(ui, &look, Some(Icon::People), &format!("Ask {name}"), look.surface, look.ink).clicked() {
                    self.open_sheet(Sheet::AskHelp(id));
                }
            }
            close = widgets::small(ui, &look, "Close", look.surface, look.ink).clicked();
        });
        if close {
            self.chat.beside = false;
            if self.is_talking() {
                self.end_talking("I have stopped listening. Press Talk whenever you need me.");
            }
        }
    }

    // ---- Checking before something is added ----------------------------------

    /// What was understood of a reminder, in large words, before it is kept.
    pub fn check_event_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let event = &self.days.form.event;
        let day = event.date;
        let mut when = day.format("%A %-d %B").to_string();
        match (day - today()).num_days() {
            0 => when = format!("Today, {when}"),
            1 => when = format!("Tomorrow, {when}"),
            _ => {}
        }
        let mut lines = vec![("What", event.title.clone()), ("Day", when), ("Time", event.time.map_or_else(|| "All day".to_owned(), clock))];
        if event.repeat != Repeat::Never {
            lines.push(("How often", event.repeat.name().to_owned()));
        }
        asking(ui, &look, "Is this right?");
        widgets::panel(ui, &look, |ui| {
            let wide = 130.0 * look.scale;
            for (name, value) in &lines {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(vec2(wide, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_min_width(wide);
                        ui.label(RichText::new(*name).font(look.text(20.0)).color(look.ink_soft));
                    });
                    ui.add(egui::Label::new(RichText::new(value).font(look.bold(25.0)).color(look.ink)).wrap());
                });
            }
        });
        centred(ui, &look, "I'll say it out loud, and it stays on the screen until you answer.", 19.0, false);
        let mut pressed = 0;
        middle(ui, "check", |ui| {
            for (index, (icon, label, style)) in [(Some(Icon::Tick), "Yes, remind me", Style::Main), (None, "Change it", Style::Plain), (None, "No", Style::Plain)].into_iter().enumerate() {
                if large(ui, &look, icon, label, style) {
                    pressed = index + 1;
                }
            }
        });
        if pressed > 0 {
            self.event_answered([Answer::Yes, Answer::Change, Answer::No][pressed - 1]);
        }
    }

    /// Says what was understood, for whoever can't read it, and asks.
    pub fn ask_about_event(&mut self) {
        let event = &self.days.form.event;
        let time = event.time.map_or_else(String::new, |time| format!(" at {}", clock(time)));
        let often = if event.repeat == Repeat::Never { String::new() } else { format!(", {}", event.repeat.name().to_lowercase()) };
        let how = if self.talk.is_some() { " You can say yes, no, or change it." } else { "" };
        self.say(format!("{}, {}{time}{often}. Is this right?{how}", event.title, day_said(event.date, today())));
    }

    /// The same whether a button was pressed or it was said.
    fn event_answered(&mut self, answer: Answer) {
        match answer {
            Answer::Yes => self.save_event(),
            Answer::Change => {
                self.sheets.retain(|sheet| *sheet != Sheet::CheckEvent);
                self.open_sheet(Sheet::Event);
                self.say("Change what is wrong, and press Save.");
            }
            Answer::No => {
                self.sheets.retain(|sheet| *sheet != Sheet::CheckEvent);
                self.say("I have not added it.");
            }
            Answer::Unsure => self.say("I have not added it yet. Say yes if it is right, no to leave it out, or change it."),
        }
    }

    /// An answer in words to the question that is on the screen, without any AI.
    pub fn answers_event(&mut self, text: &str) -> bool {
        if self.dialog.is_some() || self.sheets.last() != Some(&Sheet::CheckEvent) {
            return false;
        }
        let Some(answer) = intent::answer(text) else { return false };
        self.event_answered(answer);
        true
    }

    /// Everything said since this conversation began, the newest page first.
    pub fn said_before_sheet(&mut self, ui: &mut Ui) {
        const EACH: usize = 6;
        let look = self.look;
        let pages = self.chat.turns.len().div_ceil(EACH).max(1);
        let mut at = pages - 1 - self.chat.back.min(pages - 1);
        for turn in self.chat.turns.iter().skip(at * EACH).take(EACH) {
            super::chat::bubble(ui, &look, turn);
        }
        layout::page_turner(ui, &look, &mut at, pages);
        self.chat.back = pages - 1 - at;
    }
}
