//! Contacts: a list like an address book, with one person's page beside it.

use crate::{
    app::App,
    layout::{self, Kind, Tile},
    people::TROUBLES,
    sheets::Sheet,
    theme::Look,
    widgets::{self, Icon, Style},
};
use companion_core::{
    calendar::{Event, day_said},
    family::{Family, KNOWN_AS, ME, whose},
    intent::{Page, today},
    people::{Born, Person, asking, room_service, spaced},
};
use companion_platform as platform;
use eframe::egui::{self, RichText, Role, Stroke, StrokeKind, Ui, WidgetInfo};

/// The words that are offered for how two people are related.
const HOWS: [&str; 14] = ["Mother", "Father", "Husband", "Wife", "Partner", "Son", "Daughter", "Brother", "Sister", "Grandchild", "Friend", "Neighbour", "Carer", "Doctor"];

fn who(person: &Person) -> String {
    match (person.who.as_str(), person.helper) {
        ("", true) => "Helps with the computer".to_owned(),
        (who, true) => format!("{who}, helps with the computer"),
        (who, false) => who.to_owned(),
    }
}

/// What is under a name in the list: who they are, and the number to ring.
fn about(person: &Person) -> String {
    [person.who.clone(), spaced(person.number())].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
}

/// Something about them in large writing, with what it is above it.
fn large(ui: &mut Ui, look: &Look, what: &str, text: &str, size: f32) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(RichText::new(what).font(look.text(18.0)).color(look.ink_soft));
        // Never cut short: it goes on to another line.
        let shown = ui.add(egui::Label::new(RichText::new(text).font(look.bold(size)).color(look.ink)).wrap());
        shown.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{what} {text}")));
    });
}

/// What was pressed on somebody's page.
enum Act {
    Write(String),
    Call,
    Waiting,
    Help,
    Plan,
    Change,
    Show(u64),
    Tree,
    AddKin,
}

impl App {
    pub fn people_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        if let Some(centre) = self.circle.tree {
            return self.tree_page(ui, centre);
        }
        widgets::header(ui, &look, "Contacts", "Everybody you know, in one place.", |ui| {
            if widgets::segments(ui, &look, Role::RadioButton, &[("Names", true), ("Family tree", false)]) == Some(1) {
                self.circle.tree = Some(ME);
            }
            if widgets::small(ui, &look, "How this computer is", look.navigation, look.on_dark).clicked() {
                self.open_sheet(Sheet::ForHelper);
            }
            if widgets::small_with(ui, &look, Some(Icon::Add), "Add somebody", look.accent, look.on_accent).clicked() {
                let person = self.new_person();
                self.change_person(person);
            }
        });
        if let Some(name) = self.circle.calling().map(str::to_owned) {
            let mut end = false;
            widgets::banner(ui, &look, look.alert, look.on_alert, &format!("Your video call with {name} is open. They can see and hear you."), &["End the call"], |_| end = true);
            if end {
                self.end_call();
            }
        }
        if self.circle.people.living().next().is_none() {
            widgets::subheading(ui, &look, "Nobody is here yet");
            return widgets::words(ui, &look, "Add your family, friends, doctor and anybody else. Then you can find their number, write to them or see their birthday with one press.");
        }
        let width = ui.available_width() - 4.0;
        if widgets::field(ui, &look, "Find somebody. Type part of a name, a number or a town", &mut self.circle.sought, width, true).changed() {
            self.list_page = 0;
        }
        let sought = self.circle.sought.trim().to_owned();
        let found: Vec<Person> = self.circle.people.living().filter(|person| sought.is_empty() || person.matches(&sought)).cloned().collect();
        if found.is_empty() {
            widgets::subheading(ui, &look, "Nobody like that is in your contacts");
            return widgets::words(ui, &look, "Try fewer letters, or press Add somebody.");
        }
        if ui.available_width() < 860.0 * look.scale {
            if let Some(id) = self.contact_list(ui, &found, None) {
                self.open_sheet(Sheet::Reach(id));
            }
            return;
        }
        // The list on one side and a page of the address book on the other.
        let open = self.circle.open.filter(|id| found.iter().any(|person| person.id == *id)).unwrap_or(found[0].id);
        let gap = ui.spacing().item_spacing.x;
        let left = (ui.available_width() * 0.4).floor();
        let right = ui.available_width() - left - gap;
        let (mut pressed, mut act) = (None, None);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(left);
                pressed = self.contact_list(ui, &found, Some(open));
            });
            ui.vertical(|ui| {
                ui.set_width(right);
                widgets::panel(ui, &look, |ui| act = self.contact_card(ui, open, true));
            });
        });
        if pressed.is_some() {
            self.circle.open = pressed;
        }
        self.do_with_person(open, act, &ui.ctx().clone());
    }

    /// The names, with the first letters above them as in an address book.
    fn contact_list(&mut self, ui: &mut Ui, found: &[Person], open: Option<u64>) -> Option<u64> {
        let look = self.look;
        let first = |person: &Person| person.name.chars().next().map(|letter| letter.to_uppercase().to_string()).unwrap_or_default();
        let height = (47.0 * look.scale + 14.0).max(48.0);
        let turner = 66.0 * look.scale;
        let mut rows = layout::rows_that_fit(ui, height, 3, 0.0);
        let mut jump = None;
        if found.len() > rows {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                let mut last = String::new();
                for (index, person) in found.iter().enumerate() {
                    let letter = first(person);
                    if letter != last {
                        let shown = widgets::small(ui, &look, &letter, look.navigation, look.on_dark);
                        ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(format!("Names beginning with {letter}")));
                        if shown.clicked() {
                            jump = Some(index);
                        }
                        last = letter;
                    }
                }
            });
            rows = layout::rows_that_fit(ui, height, 3, turner);
        }
        let pages = found.len().div_ceil(rows);
        if let Some(index) = jump {
            self.list_page = index / rows;
        }
        self.list_page = self.list_page.min(pages - 1);
        let mut pressed = jump.map(|index| found[index].id).filter(|_| open.is_some());
        for person in found.iter().skip(self.list_page * rows).take(rows) {
            let shown = widgets::row_with(ui, &look, if person.helper { Icon::Help } else { Icon::People }, &person.name, &about(person), "Open", open.is_none());
            if open == Some(person.id) {
                ui.painter().rect_stroke(shown.rect, 9.0, Stroke::new(3.0, look.accent), StrokeKind::Inside);
            }
            if shown.clicked() {
                pressed = Some(person.id);
            }
        }
        layout::page_turner(ui, &look, &mut self.list_page, pages);
        pressed
    }

    /// Everything about somebody, large enough to read while holding the telephone.
    fn contact_card(&self, ui: &mut Ui, id: u64, named: bool) -> Option<Act> {
        let look = self.look;
        let person = self.circle.people.get(id)?;
        let first = person.first_name();
        let mut act = None;
        if named {
            widgets::ink(ui, &look, &person.name, 32.0, true);
        }
        let who = who(person);
        if !who.is_empty() {
            widgets::ink(ui, &look, &who, 21.0, false);
        }
        let on_a_tree = Family::of(&self.circle.people).all_from(id).len() > 1;
        if !person.is_living() {
            // Somebody who has died has years and a family, and nothing to press but those.
            let years = person.years();
            widgets::ink(ui, &look, if years.is_empty() { "Has died" } else { &years }, 25.0, true);
            self.their_family(ui, id, on_a_tree, true, &mut act);
            return act;
        }
        // Before everything else, so that they are never below the edge of the screen.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            if !person.email.is_empty() && widgets::small_with(ui, &look, Some(Icon::Mail), "Write an email", look.accent, look.on_accent).clicked() {
                act = Some(Act::Write(person.email.clone()));
            }
            if widgets::small_with(ui, &look, Some(Icon::Calendar), "Plan something", look.navigation, look.on_dark).clicked() {
                act = Some(Act::Plan);
            }
            if widgets::small(ui, &look, "Change this", look.navigation, look.on_dark).clicked() {
                act = Some(Act::Change);
            }
            if person.helper && widgets::small_with(ui, &look, Some(Icon::Help), &format!("Ask {first} for help"), look.navigation, look.on_dark).clicked() {
                act = Some(Act::Help);
            }
        });
        let numbers: Vec<_> = [("Mobile phone", &person.mobile), ("Home phone", &person.phone)].into_iter().filter(|(_, number)| !number.is_empty()).collect();
        layout::beside(ui, &look, 330.0, numbers.len(), |ui, index| large(ui, &look, numbers[index].0, &spaced(numbers[index].1), 42.0));
        let many = person.emails().count() > 1;
        for (index, email) in person.emails().enumerate() {
            large(ui, &look, if index == 0 { "Email" } else { "Another email" }, email, 25.0);
            if many && index > 0 && widgets::small_with(ui, &look, Some(Icon::Mail), "Write to this one", look.navigation, look.on_dark).clicked() {
                act = Some(Act::Write(email.to_owned()));
            }
        }
        if !person.address.is_empty() {
            large(ui, &look, "Address", &person.address, 25.0);
        }
        if let Some(born) = person.born
            && let Some(next) = born.next(today())
        {
            let age = born.turns(next).map_or_else(String::new, |age| format!(", turning {age}"));
            large(ui, &look, "Birthday", &format!("{} ({}{age})", born.said(), day_said(next, today())), 23.0);
        }
        self.their_family(ui, id, on_a_tree, false, &mut act);
        if let Some(service) = room_service(&person.room) {
            let words = if platform::can_call() { format!("Video call by {service}. Your camera and microphone will be on, so {first} will see and hear you.") } else { "Video calls need Firefox, which is free. A helper can install it from Software.".into() };
            widgets::ink(ui, &look, &words, 18.0, false);
            ui.horizontal_wrapped(|ui| {
                if platform::can_call() && widgets::small_with(ui, &look, Some(Icon::Camera), "Start the video call", look.accent, look.on_accent).clicked() {
                    act = Some(Act::Call);
                }
                if !person.email.is_empty() && widgets::small(ui, &look, &format!("Email {first} that I am there"), look.navigation, look.on_dark).clicked() {
                    act = Some(Act::Waiting);
                }
            });
        }
        act
    }

    /// Who they are related to, and the way to their family tree.
    fn their_family(&self, ui: &mut Ui, id: u64, on_a_tree: bool, change: bool, act: &mut Option<Act>) {
        let look = self.look;
        let quiet = |ui: &mut Ui, icon: Icon, label: &str| widgets::small_with(ui, &look, Some(icon), label, look.navigation, look.on_dark).clicked();
        ui.horizontal_wrapped(|ui| {
            for (other, line) in self.circle.people.family(id) {
                if quiet(ui, Icon::People, &line) {
                    *act = Some(Act::Show(other));
                }
            }
            if on_a_tree && quiet(ui, Icon::Leaf, "Show on the family tree") {
                *act = Some(Act::Tree);
            }
            if quiet(ui, Icon::Add, "Add their family") {
                *act = Some(Act::AddKin);
            }
            if change && widgets::small(ui, &look, "Change this", look.navigation, look.on_dark).clicked() {
                *act = Some(Act::Change);
            }
        });
    }

    fn do_with_person(&mut self, id: u64, act: Option<Act>, ctx: &egui::Context) {
        let (Some(act), Some(person)) = (act, self.circle.people.get(id).cloned()) else { return };
        let first = person.first_name().to_owned();
        match act {
            Act::Write(email) => self.write_to(&Person { email, ..person.clone() }, "", format!("Hello {first},\n\n"), ctx),
            Act::Call => self.start_call(&person.room, &person.name, ctx),
            Act::Waiting => {
                let body = format!("Hello {first},\n\nI am in our video room now. Come and join me:\n{}\n", person.room);
                self.write_to(&person, "I am in our video room", body, ctx);
            }
            Act::Help => {
                self.circle.trouble.clear();
                self.open_sheet(Sheet::AskHelp(id));
            }
            Act::Plan => {
                self.add_event(Event { with: vec![id], ..Event::new(today()) }, ctx);
                self.say(format!("Type what you will do with {first}, and choose the day."));
            }
            Act::Change => self.change_person(person),
            Act::Tree => {
                self.close_sheets(ctx);
                if self.page == Page::People || self.go(Page::People, ctx) {
                    self.circle.tree = Some(id);
                    self.circle.trees.shown = None;
                }
            }
            Act::AddKin => self.open_sheet(Sheet::AddKin(id)),
            Act::Show(other) if self.sheets.is_empty() && self.circle.people.get(other).is_some_and(Person::is_living) => {
                self.circle.sought.clear();
                self.circle.open = Some(other);
            }
            Act::Show(other) => {
                self.sheets.retain(|sheet| *sheet != Sheet::Reach(id));
                self.open_sheet(Sheet::Reach(other));
            }
        }
    }

    pub fn person_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let mut changed = false;
        let gone = self.circle.form.gone;
        self.who_they_are(ui, &mut changed);
        let (form, born, died) = (&mut self.circle.form, &mut self.circle.born, &mut self.circle.died);
        // Nobody needs the telephone number of somebody who has died. What was kept stays.
        let boxes: &[usize] = if gone { &[5, 6] } else { &[2, 3, 4, 5] };
        layout::blocks(ui, &look, boxes.len(), 300.0, 2, |ui, index, width| {
            ui.vertical(|ui| {
                ui.set_width(width);
                let width = width - 4.0;
                changed |= match boxes[index] {
                    2 => widgets::field(ui, &look, "Mobile phone", &mut form.mobile, width, true),
                    3 => widgets::field(ui, &look, "Home phone", &mut form.phone, width, true),
                    4 => widgets::field(ui, &look, "Email address", &mut form.email, width, true),
                    5 => widgets::field(ui, &look, if gone { "Birthday, or the year they were born" } else { "Birthday, such as 5 March 1950" }, born, width, true),
                    _ => widgets::field(ui, &look, "The year they died, if you know it", died, width, true),
                }
                .changed();
            });
        });
        let width = ui.available_width() - 4.0;
        // What was understood, because 5/3 is easy to turn round.
        if let Some(born) = Born::read(born, today()).filter(|_| !gone) {
            widgets::words(ui, &look, &format!("Birthday: {}. It goes in your calendar by itself.", born.said()));
        }
        for (index, email) in form.more_emails.iter_mut().enumerate().filter(|_| !gone) {
            changed |= widgets::field(ui, &look, &format!("Email address {}", index + 2), email, width, true).changed();
        }
        if !gone {
            changed |= widgets::field(ui, &look, "Where they live, with the postcode", &mut form.address, width, true).changed();
        }
        let id = form.id;
        self.ties(ui);
        let form = &mut self.circle.form;
        if !gone && (self.circle.with_room || !form.room.is_empty()) {
            changed |= widgets::field(ui, &look, "A link to your video room. They can send it to you", &mut form.room, width, true).changed();
        }
        if changed {
            self.circle.wrong = None;
        }
        if let Some(wrong) = self.circle.wrong {
            widgets::subheading(ui, &look, wrong);
        }
        let (mut save, mut remove) = (false, false);
        ui.horizontal_wrapped(|ui| {
            save = widgets::button(ui, &look, None, "Save", Style::Main).clicked();
            remove = id != 0 && widgets::button(ui, &look, None, "Take them out of my contacts", Style::Outline).clicked();
        });
        if save {
            self.keep_person(&ctx);
        } else if remove {
            self.forget_person(id, &ctx);
        }
    }

    /// Their name, and a list that drops down to choose who they are. When that
    /// does not say where they go on the family tree, it asks.
    fn who_they_are(&mut self, ui: &mut Ui, changed: &mut bool) {
        const OTHER: &str = "Something else";
        let look = self.look;
        let mut turned = None;
        let (form, open) = (&mut self.circle.form, self.circle.who_open);
        layout::blocks(ui, &look, 2, 300.0, 2, |ui, index, width| {
            ui.vertical(|ui| {
                ui.set_width(width);
                if index == 0 {
                    *changed |= widgets::field(ui, &look, "Their name", &mut form.name, width - 4.0, true).changed();
                } else {
                    turned = Some(widgets::drop_box(ui, &look, "Who they are to you", form.who.trim(), "Press to choose", open, width - 4.0));
                }
            });
        });
        let Some(turned) = turned else { return };
        // With the keyboard, what is chosen is where the list starts.
        let mut start = false;
        if turned.clicked() {
            self.circle.who_open = !open;
            start = !open && turned.has_focus();
        }
        if self.circle.who_open && !start && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.circle.who_open = false;
            turned.request_focus();
        }
        if self.circle.who_open {
            let mut chosen = None;
            let typed = self.circle.who_typed;
            let now = if typed { OTHER.to_owned() } else { self.circle.form.who.trim().to_owned() };
            let first = if now.is_empty() { KNOWN_AS[0].1[0].to_owned() } else { now.clone() };
            widgets::panel(ui, &look, |ui| {
                for (kind, all) in KNOWN_AS {
                    ui.label(RichText::new(kind).font(look.bold(18.0)).color(look.ink_soft));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        // Anything that is not on the list comes last.
                        let last = kind == KNOWN_AS[KNOWN_AS.len() - 1].0;
                        for who in all.iter().copied().chain(last.then_some(OTHER)) {
                            let on = now.eq_ignore_ascii_case(who);
                            let (fill, ink) = if on { (look.accent, look.on_accent) } else { (look.navigation, look.on_dark) };
                            let shown = widgets::small_with(ui, &look, on.then_some(Icon::Tick), who, fill, ink);
                            shown.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, who));
                            if start && first.eq_ignore_ascii_case(who) {
                                shown.request_focus();
                            }
                            if shown.clicked() {
                                chosen = Some((who, shown.has_focus()));
                            }
                        }
                    });
                }
            });
            if let Some((who, by_keyboard)) = chosen {
                self.circle.who_open = false;
                self.circle.who_typed = who == OTHER;
                if who != OTHER {
                    self.choose_who(who);
                } else if !typed {
                    self.choose_who("");
                }
                if by_keyboard {
                    turned.request_focus();
                }
                *changed = true;
            }
        } else if self.circle.who_typed {
            let width = ui.available_width() - 4.0;
            *changed |= widgets::wording(ui, &look, "Type who they are, such as window cleaner", &mut self.circle.form.who, width, true).changed();
        }
        self.whose_they_are(ui);
    }

    pub fn whose_question(&self) -> Option<String> {
        let name = Some(self.circle.form.first_name()).filter(|name| !name.is_empty()).unwrap_or("this person");
        whose(&self.circle.form.who).map(|whose| whose.question(name))
    }

    /// "Whose son is Tom?", with whoever it is likely to be as buttons.
    fn whose_they_are(&mut self, ui: &mut Ui) {
        const MOST: usize = 6;
        let look = self.look;
        let id = self.circle.form.id;
        let (Some(whose), Some(question)) = (whose(&self.circle.form.who), self.whose_question()) else { return };
        if self.circle.who_open || !self.circle.people.0.iter().any(|person| person.id != id) {
            return;
        }
        let now = self.belongs_to(whose);
        let mut all: Vec<u64> = whose.likely(&Family::of(&self.circle.people), &self.circle.people).into_iter().filter(|other| *other != id).take(MOST).collect();
        all.extend(now.filter(|now| !all.contains(now)));
        let (mut pressed, mut more) = (None, false);
        widgets::subheading(ui, &look, &question);
        ui.horizontal_wrapped(|ui| {
            for other in &all {
                let Some(person) = self.circle.people.get(*other) else { continue };
                let on = now == Some(*other);
                let (fill, ink) = if on { (look.accent, look.on_accent) } else { (look.surface, look.ink) };
                let shown = widgets::small_with(ui, &look, on.then_some(Icon::Tick), &person.name, fill, ink);
                shown.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &person.name));
                if shown.clicked() {
                    pressed = Some(*other);
                }
            }
            more = widgets::small_with(ui, &look, Some(Icon::People), if all.is_empty() { "Choose from my contacts" } else { "Somebody else" }, look.navigation, look.on_dark).clicked();
        });
        if let Some(to) = pressed {
            self.place_with(to);
        }
        if more {
            self.circle.choosing.clear();
            self.open_sheet(Sheet::Whose);
        }
    }

    pub fn whose_sheet(&mut self, ui: &mut Ui) {
        let not = [self.circle.form.id];
        if let Some(id) = self.choose_contact(ui, &not, true) {
            self.place_with(id);
            self.sheets.retain(|sheet| *sheet != Sheet::Whose);
        }
    }

    /// Who else in the list they are related to, and what is only sometimes wanted.
    fn ties(&mut self, ui: &mut Ui) {
        let look = self.look;
        let mut out = None;
        let others = self.circle.people.0.iter().any(|person| person.id != self.circle.form.id);
        // The answer to whose they are is shown with the question.
        let shown = whose(&self.circle.form.who).and_then(|whose| self.belongs_to(whose));
        ui.horizontal_wrapped(|ui| {
            for (index, tie) in self.circle.form.ties.iter().enumerate().filter(|(_, tie)| Some(tie.to) != shown) {
                let Some(other) = self.circle.people.get(tie.to) else { continue };
                if widgets::small_with(ui, &look, Some(Icon::People), &format!("{}'s {}: take out", other.name, tie.how), look.surface, look.ink).clicked() {
                    out = Some(index);
                }
            }
            let add = |ui: &mut Ui, label: &str| widgets::small_with(ui, &look, Some(Icon::Add), label, look.navigation, look.on_dark).clicked();
            let form = &mut self.circle.form;
            let living = !form.gone;
            if living && add(ui, "Another email address") && form.more_emails.last().is_none_or(|last| !last.is_empty()) {
                form.more_emails.push(String::new());
            }
            if living && !self.circle.with_room && form.room.is_empty() && add(ui, "Video call link") {
                self.circle.with_room = true;
            }
            if others && add(ui, "Related to somebody else here") {
                self.circle.choosing.clear();
                self.open_sheet(Sheet::Relate);
            }
            let form = &mut self.circle.form;
            let tick = |ui: &mut Ui, name: &str, on: &mut bool| {
                let shown = widgets::small(ui, &look, &format!("{name}: {}", if *on { "Yes" } else { "No" }), if *on { look.surface } else { look.navigation }, if *on { look.ink } else { look.on_dark });
                shown.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, name));
                if shown.clicked() {
                    *on = !*on;
                }
            };
            if living {
                tick(ui, "Helps with this computer", &mut form.helper);
            }
            tick(ui, "Has died", &mut form.gone);
        });
        if let Some(index) = out {
            self.circle.form.ties.remove(index);
        }
    }

    pub fn relate_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let name = Some(self.circle.form.first_name()).filter(|name| !name.is_empty()).unwrap_or("this person").to_owned();
        widgets::subheading(ui, &look, &format!("1. What is {name}?"));
        ui.horizontal_wrapped(|ui| {
            for how in HOWS {
                let on = self.circle.how.eq_ignore_ascii_case(how);
                let (fill, ink) = look.accent_if(on);
                let shown = widgets::small(ui, &look, how, fill, ink);
                shown.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, how));
                if shown.clicked() {
                    self.circle.how = how.to_owned();
                }
            }
        });
        let width = ui.available_width() - 4.0;
        widgets::wording(ui, &look, "Or type it", &mut self.circle.how, width, true);
        widgets::subheading(ui, &look, "2. Whose? Press the name");
        let not = [self.circle.form.id];
        if let Some(id) = self.choose_contact(ui, &not, true) {
            self.relate(id);
        }
    }

    /// Who something in the calendar is with.
    pub fn with_sheet(&mut self, ui: &mut Ui) {
        let not = self.days.form.event.with.clone();
        if let Some(id) = self.choose_contact(ui, &not, false) {
            self.days.form.event.with.push(id);
            self.sheets.retain(|sheet| *sheet != Sheet::With);
        }
    }

    /// `all` is for relations, where somebody who has died belongs too.
    fn choose_contact(&mut self, ui: &mut Ui, not: &[u64], all: bool) -> Option<u64> {
        const MOST: usize = 9;
        let look = self.look;
        let all: Vec<&Person> = self.circle.people.0.iter().filter(|person| !not.contains(&person.id) && (all || person.is_living())).collect();
        if all.len() > MOST {
            let width = ui.available_width() - 4.0;
            widgets::field(ui, &look, "Type part of their name", &mut self.circle.choosing, width, true);
        }
        let found: Vec<&Person> = all.into_iter().filter(|person| self.circle.choosing.trim().is_empty() || person.matches(&self.circle.choosing)).collect();
        let tiles: Vec<Tile> = found.iter().take(MOST).map(|person| Tile { icon: Some(Icon::People), title: &person.name, about: &person.who, kind: Kind::Open }).collect();
        if tiles.is_empty() {
            widgets::words(ui, &look, "Nobody like that is in your contacts.");
        }
        layout::tiles(ui, &look, 220.0, 3, &tiles).map(|index| found[index].id)
    }

    pub fn reach_sheet(&mut self, ui: &mut Ui, id: u64) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        if self.circle.people.get(id).is_none() {
            return widgets::words(ui, &look, "They are not in your contacts.");
        }
        let act = widgets::panel(ui, &look, |ui| self.contact_card(ui, id, false));
        self.do_with_person(id, act, &ctx);
    }

    pub fn ask_help_sheet(&mut self, ui: &mut Ui, id: u64) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(person) = self.circle.people.get(id).cloned() else { return widgets::words(ui, &look, "They are not in your contacts.") };
        let first = person.first_name().to_owned();
        ui.horizontal_wrapped(|ui| {
            for trouble in TROUBLES {
                if widgets::small(ui, &look, trouble, look.surface, look.ink).clicked() {
                    self.circle.trouble = format!("{trouble}.");
                }
            }
        });
        let width = ui.available_width() - 4.0;
        widgets::wording(ui, &look, "Or say it in your own words", &mut self.circle.trouble, width, true);
        let on = self.circle.with_facts;
        let name = "Also tell them how this computer is";
        let shown = widgets::small(ui, &look, &format!("{name}: {}", if on { "Yes" } else { "No" }), if on { look.surface } else { look.navigation }, if on { look.ink } else { look.on_dark });
        shown.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, name));
        if shown.clicked() {
            self.circle.with_facts = !on;
        }
        widgets::words(ui, &look, "You will see the whole email before it goes. It has nothing about your money, emails or passwords.");
        let mut write = false;
        ui.horizontal_wrapped(|ui| {
            write = !person.email.is_empty() && widgets::button(ui, &look, Some(Icon::Mail), &format!("Write to {first}"), Style::Main).clicked();
            if !person.number().is_empty() {
                ui.label(RichText::new(format!("Or ring {}", spaced(person.number()))).font(look.bold(26.0)).color(look.on_dark));
            }
        });
        if write {
            let trouble = if self.circle.trouble.trim().is_empty() { "Something is not right, and I would like some help." } else { &self.circle.trouble };
            let facts = self.facts();
            let body = asking(&person.name, &self.settings.name, trouble, on.then_some(&facts));
            self.write_to(&person, "Please could you help me with my computer?", body, &ctx);
        }
    }

    pub fn for_helper_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::words(ui, &look, "For somebody who is helping. Money, email and passwords stay locked by the PIN.");
        let facts = self.facts();
        widgets::panel(ui, &look, |ui| {
            for fact in &facts {
                widgets::ink(ui, &look, fact, 20.0, false);
            }
        });
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            for (index, name) in ["Copy this", "Internet and sound", "Printers and devices", "Backups", "Report a fault", "Normal desktop"].iter().enumerate() {
                if widgets::small(ui, &look, name, look.navigation, look.on_dark).clicked() {
                    picked = Some(index);
                }
            }
        });
        use super::settings::Part;
        match picked {
            Some(0) => {
                ctx.copy_text(facts.join("\n"));
                self.say("Copied.");
            }
            Some(1) => self.open_settings(Part::Around, &ctx),
            Some(2) => {
                self.go(companion_core::intent::Page::Files, &ctx);
                self.devices.screen = crate::devices::Screen::List;
            }
            Some(3) => self.open_settings(Part::Backups, &ctx),
            Some(4) => self.open_report(),
            Some(_) => {
                self.close_sheets(&ctx);
                self.dialog = Some(crate::app::Dialog::ReturnToWindows);
            }
            None => {}
        }
    }
}
