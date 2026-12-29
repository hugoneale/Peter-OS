//! The simpler Home, and the pop-ups for people who find something hard.

use crate::{
    app::App,
    helps::KEYS,
    layout::{self, Kind, Tile},
    sheets::Sheet,
    typing,
    widgets::{self, Icon, Style},
};
use chrono::Local;
use companion_core::{
    calendar::{clock, day_said},
    intent::today,
    memory::{Job, day_in_words, part_of_day},
    people::spaced,
    settings::{Need, Simple},
};
use companion_paper::{Paragraph, Source};
use eframe::egui::{self, RichText, ScrollArea, Sense, Ui, WidgetInfo, vec2};

/// Said wherever somebody may be relying on it.
const RING: &str = "Ring 999 from a telephone if somebody is badly hurt, can't breathe, or is in danger.";
const CANT_RING: &str = "Companion can't ring for you, and nobody is told that you opened this.";
const NOT_SPEAKING: &str = "If you can't hear or speak on the telephone: text 999 if you have registered for it (text the word “register” to 999 beforehand), dial 18000 in the Relay UK app, or use 999bsl.co.uk for sign language.";

/// Large writing on a panel that goes on to another line when it has to.
fn large(ui: &mut Ui, look: &crate::theme::Look, text: &str, size: f32) {
    ui.add(egui::Label::new(RichText::new(text).font(look.bold(size)).color(look.ink)).wrap());
}

impl App {
    // ---- What is hard ------------------------------------------------------

    /// Everything that can be hard, each on or off. Setup and Settings share it.
    pub fn hard_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "Press everything that is hard for you. Press it again to take it back. If nothing is, leave them all.");
        let tiles = Need::ALL.map(|need| Tile { icon: None, title: need.name(), about: need.description(), kind: Kind::Switch(self.settings.hard.is(need)) });
        if let Some(index) = layout::tiles(ui, &look, 300.0, 3, &tiles) {
            let need = Need::ALL[index];
            let on = !self.settings.hard.is(need);
            self.settings.set_need(need, on);
            if need == Need::OneButton && on {
                self.say("Each choice lights up in turn. Press the space bar, Enter, or your own button when it is the right one.");
            }
        }
        if !self.settings.setup_done {
            return;
        }
        widgets::subheading(ui, &look, "The simpler Home");
        let names: Vec<&str> = self.simple_spots().iter().map(|spot| spot.name).collect();
        let names = names.join(", ");
        let tiles = [
            Tile { icon: Some(Icon::Home), title: "Show the simpler Home", about: "The day, what is next, and a few large buttons. Settings is then under Help", kind: Kind::Switch(self.settings.simple.on) },
            Tile { icon: Some(Icon::Grid), title: "Its buttons", about: "", kind: Kind::Now(if names.is_empty() { "None yet" } else { &names }) },
        ];
        match layout::tiles(ui, &look, 300.0, 2, &tiles) {
            Some(0) => self.settings.simple.on = !self.settings.simple.on,
            Some(_) => self.open_sheet(Sheet::SimplePlaces),
            None => {}
        }
    }

    pub fn simple_places_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let count = self.simple_spots().len();
        widgets::words(ui, &look, &format!("Choose up to {}. They stay in the order you press them, so that they are always in the same place. {count} chosen.", Simple::MOST));
        let chosen = self.settings.simple.places.clone();
        let spots: Vec<_> = self.spots().collect();
        let tiles: Vec<_> = spots.iter().map(|spot| Tile { icon: Some(spot.icon), title: spot.name, about: spot.about, kind: Kind::Switch(chosen.iter().any(|name| name == spot.name)) }).collect();
        if let Some(index) = layout::tiles(ui, &look, 220.0, 4, &tiles) {
            let name = spots[index].name;
            let places = &mut self.settings.simple.places;
            if places.iter().any(|one| one == name) {
                places.retain(|one| one != name);
            } else if count >= Simple::MOST {
                self.say("That is as many as fit. Take one out first.");
            } else {
                places.push(name.to_owned());
            }
        }
    }

    // ---- The simpler Home --------------------------------------------------

    pub fn simple_home(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let now = Local::now().naive_local();
        ui.spacing_mut().item_spacing.y = 12.0;
        let name = self.settings.name.trim().to_owned();
        widgets::panel(ui, &look, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let day = day_in_words(now);
            let words = if name.is_empty() { format!("{day}.") } else { format!("{day}, {name}.") };
            let shown = ui.add(egui::Label::new(RichText::new(&words).font(look.bold(38.0)).color(look.ink)).wrap());
            ctx.accesskit_node_builder(shown.id, |node| {
                node.set_role(egui::accesskit::Role::Heading);
                node.set_label(words);
            });
            let time = now.format("%-I:%M").to_string();
            let night = if part_of_day(now.time()) == "night" { "at night" } else { &format!("in the {}", part_of_day(now.time())) };
            widgets::ink(ui, &look, &format!("{}. The time is {time} {night}.", now.format("%A %-d %B %Y")), 24.0, false);
        });
        self.next_thing(ui);
        let spots = self.simple_spots();
        let tiles: Vec<_> = spots.iter().map(|spot| Tile { icon: Some(spot.icon), title: spot.name, about: spot.about, kind: Kind::Open }).collect();
        let columns = if tiles.len() == 4 { 2 } else { 3 };
        let pressed = layout::filled(ui, &look, 220.0, columns, &tiles, 84.0 * look.scale, 150.0);
        if widgets::button(ui, &look, Some(Icon::Phone), "Help now", Style::Danger).clicked() {
            return self.help_now();
        }
        if let Some(index) = pressed {
            self.open_spot(spots[index].to, &ctx);
        }
    }

    /// The one thing that matters now: what is late or next today, or else what is
    /// on tomorrow.
    fn next_thing(&mut self, ui: &mut Ui) {
        let look = self.look;
        let day = today();
        let mut left: Vec<_> = self.days.all.on(day).into_iter().filter(|event| !event.done.contains(&day)).cloned().collect();
        let now = Local::now().time();
        // An appointment is over an hour after it began. What can be ticked waits.
        left.retain(|event| event.sort.is_ticked() || event.time.is_none_or(|time| time + chrono::Duration::hours(1) > now || time > now));
        left.sort_by_key(|event| event.time);
        let more = left.len().saturating_sub(1);
        let mut done = None;
        widgets::panel(ui, &look, |ui| {
            let Some(event) = left.first() else {
                let next = self.days.all.coming(crate::calendar::now(), 7, 20).into_iter().find(|(date, _)| *date > day);
                large(ui, &look, "Nothing else today.", 26.0);
                if let Some((date, event)) = next {
                    let time = event.time.map_or_else(String::new, |time| format!(" at {}", clock(time)));
                    widgets::ink(ui, &look, &format!("Next: {}, {}{time}.", event.title, day_said(date, day)), 22.0, false);
                }
                return;
            };
            let time = event.time.map_or_else(|| "Today".to_owned(), |time| if time < now { format!("It was for {}", clock(time)) } else { format!("Today at {}", clock(time)) });
            large(ui, &look, &event.title, 28.0);
            widgets::ink(ui, &look, &if more == 0 { time } else { format!("{time}. {more} more after this.") }, 22.0, false);
            if event.sort.is_ticked() && widgets::button(ui, &look, Some(Icon::Tick), event.sort.done(), Style::Main).clicked() {
                done = Some(event.id);
            }
        });
        if let Some(id) = done {
            self.reminder_seen(id, day, None, true);
            self.say("Well done. I have ticked that off.");
        }
    }

    /// Under the clock on the usual Home, only for whoever said they need it.
    pub fn helps_strip(&mut self, ui: &mut Ui) {
        let hard = self.settings.hard;
        let mut all: Vec<(Icon, &str)> = Vec::new();
        if hard.hearing || hard.speaking {
            all.push((Icon::Microphone, "Talk with somebody"));
        }
        if hard.memory {
            all.extend([(Icon::Pin, "Where I put things"), (Icon::Tick, "Everyday jobs")]);
        }
        if all.is_empty() {
            return;
        }
        all.push((Icon::Phone, "Help now"));
        let look = self.look;
        let mut pressed = None;
        ui.horizontal_wrapped(|ui| {
            for (icon, name) in all {
                if widgets::small_with(ui, &look, Some(icon), name, look.surface, look.ink).clicked() {
                    pressed = Some(name);
                }
            }
        });
        match pressed {
            Some("Talk with somebody") => self.open_sheet(Sheet::Beside),
            Some("Where I put things") => self.open_sheet(Sheet::Things),
            Some("Everyday jobs") => self.open_sheet(Sheet::Everyday),
            Some(_) => self.help_now(),
            None => {}
        }
    }

    // ---- Help now ----------------------------------------------------------

    pub fn help_now_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        egui::Frame::new().fill(look.danger).corner_radius(12).inner_margin(18.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (text, size, bold) in [(RING, 28.0, true), (CANT_RING, 20.0, false)] {
                ui.add(egui::Label::new(RichText::new(text).font(if bold { look.bold(size) } else { look.text(size) }).color(egui::Color32::WHITE)).wrap());
            }
        });
        // Helpers first, then whoever has a number, the closest of them first.
        let mut people: Vec<_> = self.circle.people.living().filter(|person| !person.number().is_empty()).cloned().collect();
        people.sort_by_key(|person| (!person.helper, !matches!(person.who.to_lowercase().as_str(), "daughter" | "son" | "wife" | "husband" | "partner" | "carer" | "neighbour")));
        people.truncate(4);
        layout::beside(ui, &look, 360.0, 2, |ui, index| {
            widgets::panel(ui, &look, |ui| {
                if index == 0 {
                    widgets::ink(ui, &look, "People to ring", 22.0, true);
                    if people.is_empty() {
                        widgets::ink(ui, &look, "Add somebody with their number in Contacts, and they will be here.", 20.0, false);
                    }
                    for person in &people {
                        let who = if person.who.is_empty() { person.name.clone() } else { format!("{}, {}", person.name, person.who.to_lowercase()) };
                        widgets::ink(ui, &look, &who, 19.0, false);
                        large(ui, &look, &spaced(person.number()), 30.0);
                    }
                    widgets::ink(ui, &look, "NHS 111, when it is not an emergency", 19.0, false);
                    large(ui, &look, "111", 30.0);
                    return;
                }
                widgets::ink(ui, &look, "What to tell them", 22.0, true);
                if self.helps.card.is_empty() {
                    widgets::ink(ui, &look, "Nothing is filled in yet. Your address, allergies and medicines can be here, ready to read out.", 20.0, false);
                }
                for (what, text) in self.helps.card.filled() {
                    widgets::ink(ui, &look, what, 17.0, false);
                    large(ui, &look, text, 23.0);
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            let filled = !self.helps.card.is_empty();
            if filled && widgets::button(ui, &look, Some(Icon::Speaker), "Read it aloud", Style::Main).clicked() {
                let said = self.helps.card.said();
                self.speak(&said);
                self.show(said);
            }
            if widgets::button(ui, &look, None, if filled { "Change it" } else { "Fill it in" }, Style::Plain).clicked() {
                self.open_sheet(Sheet::HelpCard);
            }
            if filled && widgets::button(ui, &look, None, "Print it for the wall", Style::Plain).clicked() {
                self.sheets.clear();
                self.print_help_card(&people, &ctx);
            }
        });
        widgets::words(ui, &look, NOT_SPEAKING);
    }

    fn print_help_card(&mut self, people: &[companion_core::people::Person], ctx: &egui::Context) {
        let mut words = vec![Paragraph { text: "In an emergency ring 999".into(), heading: true, cells: Vec::new() }];
        words.extend(self.helps.card.filled().map(|(what, text)| Paragraph::row(vec![what.to_owned(), text.to_owned()], false)));
        words.extend(people.iter().map(|person| Paragraph::row(vec![person.name.clone(), spaced(person.number())], false)));
        self.print(Icon::Phone, "Help now", "Help card", Source::Words(words), ctx);
    }

    pub fn help_card_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "Fill in what you like. It is kept on this computer, and is not locked by your PIN, so that anybody helping you can read it. Anybody else at this computer can read it too.");
        let card = &mut self.helps.card;
        let boxes: [(&str, &mut String); 9] = [
            ("My full name", &mut card.name),
            ("Born", &mut card.born),
            ("My address, with the postcode", &mut card.address),
            ("How to get in. Not the number of a key safe", &mut card.getting_in),
            ("Something to know, such as “I am deaf”", &mut card.know),
            ("Allergies", &mut card.allergies),
            ("Illnesses", &mut card.illnesses),
            ("Medicines", &mut card.medicines),
            ("My doctor or surgery", &mut card.doctor),
        ];
        let mut boxes = boxes.map(Some);
        let mut changed = false;
        layout::blocks(ui, &look, boxes.len(), 360.0, 2, |ui, index, width| {
            if let Some((label, text)) = boxes[index].take() {
                changed |= widgets::field(ui, &look, label, text, width - 4.0, true).changed();
            }
        });
        if changed {
            self.keep_help("help-card");
        }
        widgets::words(ui, &look, "Medicines change. Look at this again whenever yours do.");
        if widgets::button(ui, &look, Some(Icon::Tick), "Done", Style::Main).clicked() {
            self.sheets.pop();
        }
    }

    // ---- Talking with somebody who is there --------------------------------

    pub fn beside_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let possible = self.speech.is_possible();
        let ready = possible && self.speech.is_ready();
        let hearing = &self.helps.hearing;
        let (on, open) = (hearing.on, hearing.ready);
        let state = match (on, open, &hearing.trouble) {
            (true, true, _) => "I am listening. What people say comes up here when they stop for breath.".to_owned(),
            (true, false, _) => "One moment. I am getting the microphone ready.".into(),
            (_, _, Some(why)) => why.clone(),
            _ if !possible => "Writing down what people say is not possible on this computer. You can still type below, and I will say it.".into(),
            _ if !ready => "To write down what people say, I need my voice and hearing. It is one download, and it only happens once.".into(),
            _ => "Press Start writing down, and I will write what people near you say.".into(),
        };
        let height = (ui.ctx().content_rect().height() * 0.30).max(120.0);
        widgets::panel(ui, &look, |ui| {
            ScrollArea::vertical().id_salt("what they say").max_height(height).min_scrolled_height(height).auto_shrink([false, true]).stick_to_bottom(true).show(ui, |ui| {
                let shown = ui.add(egui::Label::new(RichText::new(&state).font(look.text(19.0)).color(look.ink_soft)).wrap());
                ctx.accesskit_node_builder(shown.id, |node| node.set_live(egui::accesskit::Live::Polite));
                let last = self.helps.hearing.said.len();
                for (index, said) in self.helps.hearing.said.iter().enumerate() {
                    large(ui, &look, said, if index + 1 == last { 34.0 } else { 26.0 });
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if on {
                if widgets::button(ui, &look, None, "Stop writing down", Style::Main).clicked() {
                    self.stop_writing_down();
                }
            } else if ready {
                if widgets::button(ui, &look, Some(Icon::Microphone), "Start writing down", Style::Main).clicked() {
                    self.start_writing_down(&ctx);
                }
            } else if possible {
                match &self.download {
                    Some(download) => widgets::words(ui, &look, &format!("{:.0}% has arrived", download.progress() * 100.0)),
                    None => {
                        if widgets::button(ui, &look, Some(Icon::Speaker), "Get the realistic voice", Style::Main).clicked() {
                            self.get_voice(&ctx);
                        }
                    }
                }
            }
            if !self.helps.hearing.said.is_empty() && widgets::button(ui, &look, None, "Clear it", Style::Plain).clicked() {
                self.helps.hearing.said.clear();
            }
        });
        if possible {
            widgets::words(ui, &look, "I will get some words wrong. For a doctor or anything about medicine or money, ask for it in writing as well. Nothing is recorded or sent, and the words go when you close this.");
        }
        widgets::subheading(ui, &look, "What I want to say");
        widgets::wording(ui, &look, "Type it here", &mut self.helps.mine, ui.available_width() - 4.0, true);
        ui.horizontal_wrapped(|ui| {
            let some = !self.helps.mine.trim().is_empty();
            if widgets::button(ui, &look, Some(Icon::Speaker), "Say it aloud", Style::Main).clicked() {
                if some { self.speak(&self.helps.mine) } else { self.show("Type something first, or press one of the words below.") }
            }
            if widgets::button(ui, &look, Some(Icon::Eye), "Show it large", Style::Plain).clicked() && some {
                self.helps.large = self.helps.mine.trim().to_owned();
                self.open_sheet(Sheet::Large);
            }
            if some && widgets::button(ui, &look, None, "Clear", Style::Outline).clicked() {
                self.helps.mine.clear();
            }
        });
        let phrases = self.helps.phrases.0.clone();
        let tiles: Vec<_> = phrases.iter().map(|text| Tile { icon: None, title: text, about: "", kind: Kind::Open }).collect();
        if let Some(index) = layout::tiles(ui, &look, 210.0, 4, &tiles) {
            self.helps.mine.clone_from(&phrases[index]);
            self.speak(&phrases[index]);
        }
        if widgets::button(ui, &look, None, "Change these words", Style::Outline).clicked() {
            self.open_sheet(Sheet::Phrases);
        }
    }

    /// As large as the words will go.
    pub fn large_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let text = self.helps.large.clone();
        let room = vec2(ui.available_width(), (ui.ctx().content_rect().height() - 260.0).max(160.0));
        let mut size = 150.0;
        let lay = |size: f32| ui.painter().layout(text.clone(), look.bold(size / look.scale), look.ink, room.x - 40.0);
        let mut words = lay(size);
        while (words.size().y > room.y - 30.0 || words.size().x > room.x - 40.0) && size > 30.0 {
            size *= 0.9;
            words = lay(size);
        }
        let (rect, shown) = ui.allocate_exact_size(vec2(room.x, room.y.max(words.size().y + 30.0)), Sense::hover());
        shown.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, &text));
        ui.painter().rect_filled(rect, 12.0, look.surface);
        ui.painter().galley(rect.center() - words.size() / 2.0, words, look.ink);
        if widgets::button(ui, &look, Some(Icon::Speaker), "Say it aloud", Style::Main).clicked() {
            self.speak(&text);
        }
    }

    pub fn phrases_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let width = ui.available_width() - 4.0;
        widgets::wording(ui, &look, "Something else to say with one press", &mut self.helps.new_phrase, width, true);
        if widgets::button(ui, &look, Some(Icon::Add), "Add it", Style::Main).clicked() {
            let new = self.helps.new_phrase.trim().to_owned();
            if !new.is_empty() && !self.helps.phrases.0.contains(&new) {
                self.helps.phrases.0.insert(0, new);
                self.helps.new_phrase.clear();
                self.keep_help("phrases");
            }
        }
        let mut gone = None;
        for (index, text) in self.helps.phrases.0.iter().enumerate() {
            if widgets::row(ui, &look, Icon::Speaker, text, "", "Take out").clicked() {
                gone = Some(index);
            }
        }
        if let Some(index) = gone {
            self.helps.phrases.0.remove(index);
            self.keep_help("phrases");
        }
    }

    // ---- Where things are --------------------------------------------------

    pub fn things_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "Tell me where you put something and I will remember it. On Home you can also type or say “I put my keys in the blue bowl”, and later “where did I put my keys?”.");
        layout::blocks(ui, &look, 2, 300.0, 2, |ui, index, width| {
            if index == 0 {
                widgets::wording(ui, &look, "What is it? Such as “keys”", &mut self.helps.what, width - 4.0, true);
            } else {
                widgets::wording(ui, &look, "Where is it? Such as “in the blue bowl”", &mut self.helps.place, width - 4.0, true);
            }
        });
        if widgets::button(ui, &look, Some(Icon::Pin), "Remember this", Style::Main).clicked() {
            let (what, place) = (self.helps.what.trim().to_owned(), self.helps.place.trim().to_owned());
            if what.is_empty() || place.is_empty() {
                self.say("Please fill in both boxes first.");
            } else {
                self.remember_thing(&what, &place);
                (self.helps.what, self.helps.place) = Default::default();
            }
        }
        let mut gone = None;
        for (index, thing) in self.helps.things.0.iter().enumerate() {
            let about = format!("{}. Told to me {}", thing.place, thing.when.format("%A %-d %B"));
            if widgets::row(ui, &look, Icon::Pin, &thing.what, &about, "Forget it").clicked() {
                gone = Some(index);
            }
        }
        if let Some(index) = gone {
            let thing = self.helps.things.0.remove(index);
            self.keep_help("things");
            self.say(format!("I have forgotten where your {} went.", thing.what));
        }
        widgets::words(ui, &look, "Anybody at this computer can read this list, so leave out where money or a spare key is kept.");
    }

    // ---- Everyday jobs -----------------------------------------------------

    pub fn job_title(&self) -> String {
        self.helps.job.and_then(|(job, _)| self.helps.jobs.0.get(job)).map_or_else(|| "Everyday jobs".into(), |job| job.name.clone())
    }

    pub fn everyday_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "Press one, and I show it one step at a time. A helper can add your own, in your own words.");
        let jobs = self.helps.jobs.0.clone();
        let counts: Vec<String> = jobs.iter().map(|job| if job.steps.len() == 1 { "1 step".into() } else { format!("{} steps", job.steps.len()) }).collect();
        let tiles: Vec<_> = jobs.iter().zip(&counts).map(|(job, count)| Tile { icon: Some(Icon::Tick), title: &job.name, about: count, kind: Kind::Open }).collect();
        if let Some(index) = layout::tiles(ui, &look, 250.0, 3, &tiles) {
            self.go_to_step(index, 0);
            self.open_sheet(Sheet::EverydayStep);
        }
        if widgets::button(ui, &look, Some(Icon::Add), "Add a job", Style::Plain).clicked() {
            self.helps.changing = None;
            (self.helps.job_name, self.helps.job_steps) = Default::default();
            self.open_sheet(Sheet::EverydayForm);
        }
    }

    fn go_to_step(&mut self, job: usize, step: usize) {
        self.helps.job = Some((job, step));
        if let Some(text) = self.helps.jobs.0.get(job).and_then(|job| job.steps.get(step)).cloned() {
            self.say(text);
        }
    }

    pub fn everyday_step_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some((index, step)) = self.helps.job else { return };
        let Some(job) = self.helps.jobs.0.get(index).cloned() else { return };
        let step = step.min(job.steps.len().saturating_sub(1));
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, &format!("Step {} of {}", step + 1, job.steps.len()), 21.0, false);
            large(ui, &look, job.steps.get(step).map_or("", String::as_str), 36.0);
        });
        ui.horizontal_wrapped(|ui| {
            if step + 1 < job.steps.len() {
                if widgets::button(ui, &look, Some(Icon::Tick), "Done. Next step", Style::Main).clicked() {
                    self.go_to_step(index, step + 1);
                }
            } else if widgets::button(ui, &look, Some(Icon::Tick), "All done", Style::Main).clicked() {
                self.sheets.retain(|sheet| *sheet != Sheet::EverydayStep);
                self.say("Well done. That is all of it.");
            }
            if step > 0 && widgets::button(ui, &look, None, "Step before", Style::Plain).clicked() {
                self.go_to_step(index, step - 1);
            }
            if widgets::button(ui, &look, Some(Icon::Speaker), "Say it aloud", Style::Outline).clicked() {
                self.speak(&job.steps[step]);
            }
            if widgets::button(ui, &look, None, "Change this job", Style::Outline).clicked() {
                self.helps.changing = Some(index);
                (self.helps.job_name, self.helps.job_steps) = (job.name.clone(), job.steps.join("\n"));
                self.open_sheet(Sheet::EverydayForm);
            }
        });
    }

    pub fn everyday_form_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::wording(ui, &look, "What is the job called?", &mut self.helps.job_name, ui.available_width() - 4.0, true);
        let label = "The steps, each on a line of its own";
        let name = ui.label(RichText::new(label).font(look.bold(18.0)).color(look.on_dark));
        let page = typing::Page { label, named_by: Some(name.id), size: 22.0, margin: 14, rows: 6, width: ui.available_width() - 4.0 };
        typing::page(ui, &look, &page, &mut self.helps.job_steps);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Save", Style::Main).clicked() {
                match Job::read(&self.helps.job_name, &self.helps.job_steps) {
                    Some(job) => {
                        let jobs = &mut self.helps.jobs.0;
                        match self.helps.changing.filter(|index| *index < jobs.len()) {
                            Some(index) => jobs[index] = job,
                            None => jobs.push(job),
                        }
                        if self.keep_help("everyday") {
                            self.sheets.retain(|sheet| !matches!(sheet, Sheet::EverydayForm | Sheet::EverydayStep));
                            self.say("Saved.");
                        }
                    }
                    None => self.say("Please give it a name, and write at least one step."),
                }
            }
            if let Some(index) = self.helps.changing
                && widgets::button(ui, &look, None, "Take this job out", Style::Danger).clicked()
                && index < self.helps.jobs.0.len()
            {
                let job = self.helps.jobs.0.remove(index);
                self.helps.job = None;
                self.keep_help("everyday");
                self.sheets.retain(|sheet| !matches!(sheet, Sheet::EverydayForm | Sheet::EverydayStep));
                self.say(format!("I have taken out “{}”.", job.name));
            }
        });
    }

    // ---- The keys ----------------------------------------------------------

    pub fn keys_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::panel(ui, &look, |ui| {
            for (key, what) in KEYS {
                widgets::ink(ui, &look, &format!("{key}: {what}."), 21.0, false);
            }
        });
        widgets::subheading(ui, &look, "The places, with Alt held down");
        widgets::panel(ui, &look, |ui| {
            for (number, (_, page)) in (1..=10).zip(self.places()) {
                widgets::ink(ui, &look, &format!("{}: {}", number % 10, crate::app::page_name(page)), 21.0, false);
            }
        });
        widgets::words(ui, &look, "While a website has the keyboard, it may keep some of these keys for itself. Press F6 first to come back to Companion.");
    }
}
