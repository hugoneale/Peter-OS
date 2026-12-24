use crate::{
    suggest, typing::{self, Line},
    app::{App, Dialog},
    email::ByHand,
    layout::{self, Kind, Tile},
    pages::files::day,
    sheets::Sheet,
    theme::Look,
    widgets::{self, Icon, Style},
};
use chrono::{DateTime, Local};
use companion_core::browse::host;
use companion_mail::{Apps, Block, Company, Draft, Folder, GOOGLE_STEPS, Glance, How, Message, Place, Trouble};
use eframe::egui::{self, Label, Margin, RichText, Sense, Stroke, TextEdit, Ui, ViewportCommand};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};

const MOST_FOUND: usize = 12;
const GOOGLE_PAGE: &str = "https://myaccount.google.com/apppasswords";

fn when(date: Option<i64>) -> String {
    let Some(date) = date.and_then(|at| DateTime::from_timestamp(at, 0)).map(|at| at.with_timezone(&Local)) else { return String::new() };
    let day = day(date);
    if day == "today" { format!("today, {}", date.format("%-I:%M %p")) } else { day }
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => "very small".into(),
        1_000..1_000_000 => format!("{} KB", bytes / 1_000),
        _ => format!("{:.1} MB", bytes as f64 / 1_000_000.0),
    }
}

/// Large words that wrap, with the links in them ready to be pressed.
fn paragraph(ui: &mut Ui, look: &Look, block: &Block) -> Option<String> {
    let mut pressed = None;
    let size = if block.heading { 24.0 } else { 20.0 };
    let ink = if block.quoted { look.ink_soft } else { look.ink };
    if block.spans.iter().all(|span| span.link.is_none()) && block.spans.len() == 1 {
        let font = if block.heading || block.spans[0].bold { look.bold(size) } else { look.text(size) };
        ui.label(RichText::new(&block.spans[0].text).font(font).color(ink));
        return None;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for span in &block.spans {
            let font = if block.heading || span.bold { look.bold(size) } else { look.text(size) };
            let words = RichText::new(&span.text).font(font);
            match &span.link {
                None => {
                    ui.label(words.color(ink));
                }
                Some(link) => {
                    let shown = ui.add(Label::new(words.color(look.accent_words).underline()).sense(Sense::click()));
                    let site = host(link).unwrap_or(link).to_owned();
                    shown.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, format!("{}. Goes to {site}", span.text)));
                    if shown.has_focus() {
                        ui.painter().rect_stroke(shown.rect.expand(3.0), 4.0, Stroke::new(3.0, look.warning), egui::StrokeKind::Outside);
                    }
                    if shown.on_hover_text(format!("Goes to {site}")).clicked() {
                        pressed = Some(link.clone());
                    }
                }
            }
        }
    });
    pressed
}

/// The words to print or read aloud.
fn as_words(message: &Message, earlier: bool) -> String {
    message.blocks.iter().filter(|block| earlier || !block.quoted).map(Block::text).collect::<Vec<_>>().join("\n\n")
}

impl App {
    /// Changes whenever a different email screen is shown, so each keeps its own
    /// place and a new one starts at the top.
    pub fn email_place(&self) -> u64 {
        let email = &self.email;
        let mut hash = DefaultHasher::new();
        if let Some(adding) = &email.adding {
            ("adding", adding.found.is_some()).hash(&mut hash);
        } else if let Some(writing) = &email.writing {
            ("writing", writing.id, writing.choosing).hash(&mut hash);
        } else if let Some(reading) = &email.reading {
            ("reading", &reading.address, reading.glance.uid).hash(&mut hash);
        } else {
            let page = email.shown.as_ref().and_then(|shown| email.boxes.iter().find(|mailbox| mailbox.account.address == *shown)).and_then(|mailbox| Some(mailbox.list.as_ref()?.number));
            (&email.shown, &email.folder, email.searching, email.show_drafts, email.about.is_some(), page).hash(&mut hash);
        }
        hash.finish()
    }

    pub fn email_page(&mut self, ui: &mut Ui) {
        if !self.email.is_open() {
            return self.locked_page(ui, "Email");
        }
        if self.offers_pin(ui, "Email") {
            return;
        }
        if self.email.adding.is_some() {
            self.adding_page(ui);
        } else if self.email.accounts().is_empty() {
            self.first_page(ui);
        } else if self.email.about.is_some() {
            self.account_page(ui);
        } else if self.email.writing.is_some() {
            self.writing_page(ui);
        } else if self.email.reading.is_some() {
            self.reading_page(ui);
        } else {
            self.list_page(ui);
        }
    }

    fn first_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::heading(ui, &look, "Email");
        widgets::words(ui, &look, "Read and write your email here, whichever company it is with: BT, Gmail, Outlook, Yahoo, Sky, Virgin and most others.");
        if widgets::button(ui, &look, Some(Icon::Mail), "Add my email address", Style::Main).clicked() {
            self.add_account();
        }
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "How it is kept private", 22.0, true);
            for line in [
                "Your emails stay with your email company. The ones you looked at lately are also kept here, in secret code, so that they open quickly.",
                "Your password is kept in secret code on this computer, and is only ever sent to your email company.",
                "The AI can't see your email unless you say yes, each time.",
            ] {
                widgets::ink(ui, &look, &format!("•  {line}"), 20.0, false);
            }
        });
    }

    // ---- The list ---------------------------------------------------------

    fn list_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        if let Some(address) = self.email.shown.clone() {
            if widgets::heading_with_back(ui, &look, "Email", 34.0, "Change this account") {
                self.email.about = self.email.account(&address).cloned();
            }
        } else {
            widgets::heading(ui, &look, "Email");
        }
        self.account_row(ui);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, Some(Icon::Document), "Write an email", Style::Main).clicked() {
                self.write_email();
            }
            if widgets::button(ui, &look, None, "Check for new email", Style::Plain).clicked() {
                self.refresh_email();
                self.say("I am checking for new email.");
            }
            if self.email.searching {
                if widgets::button(ui, &look, None, "Show everything again", Style::Plain).clicked() {
                    let folder = self.email.folder.clone();
                    self.show_email_folder(&folder);
                }
            } else if widgets::button(ui, &look, None, "Look for an email", Style::Plain).clicked() {
                self.open_sheet(Sheet::FindEmail);
            }
            if self.email.can_undo() && widgets::button(ui, &look, None, "Put it back", Style::Plain).clicked() {
                self.put_back();
            }
        });
        self.folder_row(ui);
        if self.email.show_drafts {
            return self.draft_rows(ui);
        }
        if self.email.searching {
            let text = format!("Looking for “{}”", self.email.search.trim());
            widgets::words(ui, &look, &text);
        }
        self.troubles(ui);
        self.letter_rows(ui);
    }

    pub fn find_email(&mut self, ui: &mut Ui) {
        let look = self.look;
        let people = self.email_people();
        if widgets::search(ui, &look, "Type a word from it, or who sent it", &mut self.email.search, false, &|typed| suggest::for_letters(typed, &people)) {
            self.search_email();
            self.sheets.pop();
        }
    }

    /// One press to change between addresses.
    fn account_row(&mut self, ui: &mut Ui) {
        let look = self.look;
        let accounts: Vec<(String, String, u32)> = self.email.boxes.iter().map(|mailbox| (mailbox.account.address.clone(), mailbox.account.label.clone(), mailbox.new)).collect();
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            if accounts.len() > 1 {
                let here = self.email.shown.is_none();
                let shown = widgets::button(ui, &look, None, "All my email", if here { Style::Main } else { Style::Outline });
                ui.ctx().accesskit_node_builder(shown.id, |node| node.set_selected(here));
                if shown.clicked() {
                    chosen = Some(None);
                }
            }
            for (address, label, new) in &accounts {
                let here = self.email.shown.as_ref() == Some(address);
                // Two addresses at the same company need more than its name.
                let twin = accounts.iter().filter(|other| other.1 == *label).count() > 1;
                let mut words = if twin { address.clone() } else { label.clone() };
                if *new > 0 {
                    words += &format!(" ({new} new)");
                }
                let shown = widgets::button(ui, &look, Some(Icon::Mail), &words, if here { Style::Main } else { Style::Outline });
                ui.ctx().accesskit_node_builder(shown.id, |node| node.set_selected(here));
                if shown.clicked() {
                    chosen = Some(Some(address.clone()));
                }
            }
            if widgets::button(ui, &look, None, "Add an address", Style::Outline).clicked() {
                self.add_account();
            }
        });
        if let Some(chosen) = chosen {
            self.show_account(chosen);
        }
    }

    fn folder_row(&mut self, ui: &mut Ui) {
        let look = self.look;
        let drafts = self.email.drafts.len();
        let (mut open, mut inbox) = (None, false);
        ui.horizontal_wrapped(|ui| {
            let part = |ui: &mut Ui, label: &str, here: bool| {
                let (fill, ink) = if here { (look.surface, look.ink) } else { (look.navigation, look.on_dark) };
                let label = if here { format!("› {label}") } else { label.to_owned() };
                let shown = widgets::small(ui, &look, &label, fill, ink);
                ui.ctx().accesskit_node_builder(shown.id, |node| node.set_selected(here));
                shown.clicked()
            };
            let plain = !self.email.show_drafts;
            if let Some(shown) = self.email.shown.clone() {
                let folder = self.email.folder.clone();
                if let Some(mailbox) = self.email.mailbox(&shown) {
                    let kind = mailbox.kind(&folder);
                    for wanted in [Folder::Inbox, Folder::Sent, Folder::Spam, Folder::Bin] {
                        if let Some(found) = mailbox.folder(wanted) {
                            if part(ui, &found.label, plain && kind == wanted) {
                                open = Some(found.name.clone());
                            }
                        }
                    }
                    let own = mailbox.folders.iter().find(|found| found.name == folder).filter(|found| matches!(found.kind, Folder::Own | Folder::Archive | Folder::Drafts));
                    if let Some(own) = own {
                        part(ui, &own.label, plain);
                    }
                }
                if part(ui, "More folders", false) {
                    self.open_sheet(Sheet::EmailFolders);
                }
            } else if part(ui, "Inbox", plain) {
                inbox = true;
            }
            if drafts > 0 && part(ui, &format!("Unfinished ({drafts})"), self.email.show_drafts) {
                self.email.show_drafts = true;
            }
        });
        if inbox {
            self.show_email_folder("INBOX");
        }
        if let Some(folder) = open {
            self.show_email_folder(&folder);
        }
    }

    pub fn folder_list(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(address) = self.email.shown.clone() else { return };
        let folders = self.email.mailbox(&address).map(|mailbox| mailbox.folders.clone()).unwrap_or_default();
        let tiles: Vec<_> = folders.iter().map(|folder| Tile { icon: Some(Icon::Folder), title: &folder.label, about: "", kind: Kind::Action("Open") }).collect();
        if let Some(index) = layout::tiles(ui, &look, 210.0, 4, &tiles) {
            self.show_email_folder(&folders[index].name);
            return self.sheets.retain(|sheet| *sheet != Sheet::EmailFolders);
        }
        widgets::wording(ui, &look, "Make a new folder called", &mut self.email.new_folder, 420.0, true);
        if !self.email.new_folder.trim().is_empty() && widgets::button(ui, &look, None, "Make it", Style::Main).clicked() {
            self.make_folder();
        }
    }

    fn draft_rows(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "Emails you have started. They are kept in secret code on this computer until you send them.");
        let mut open = None;
        widgets::panel(ui, &look, |ui| {
            for kept in &self.email.drafts {
                let subject = if kept.draft.subject.trim().is_empty() { "No subject yet" } else { kept.draft.subject.trim() };
                let to = if kept.draft.to.trim().is_empty() { "Nobody yet".to_owned() } else { format!("To {}", kept.draft.to.trim()) };
                if widgets::row(ui, &look, Icon::Document, subject, &to, "Carry on").clicked() {
                    open = Some(kept.id);
                }
            }
        });
        if let Some(id) = open {
            self.go_on_writing(id);
        }
    }

    /// What went wrong with each mailbox, and the way to put it right.
    fn troubles(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let all: Vec<(String, String, Trouble)> = self
            .email
            .boxes
            .iter()
            .filter(|mailbox| self.email.shown.as_ref().is_none_or(|shown| *shown == mailbox.account.address))
            .filter_map(|mailbox| Some((mailbox.account.address.clone(), mailbox.account.label.clone(), mailbox.trouble.clone()?)))
            .collect();
        for (address, label, trouble) in all {
            let sign_in = matches!(trouble, Trouble::Refused | Trouble::SignInAgain(_));
            let answers: &[&str] = if sign_in { &["Sign in again", "Try again"] } else { &["Try again"] };
            let mut pressed = None;
            widgets::banner(ui, &look, look.alert, look.on_alert, &format!("{label}: {}", trouble.words()), answers, |index| pressed = Some(index));
            match pressed {
                Some(0) if sign_in => self.sign_in_again(&address, &ctx),
                Some(_) => self.refresh_email(),
                None => {}
            }
        }
    }

    fn letter_rows(&mut self, ui: &mut Ui) {
        let look = self.look;
        let many = self.email.shown.is_none();
        let mut rows: Vec<(String, String, Place, Glance)> = Vec::new();
        let (mut waiting, mut arrived) = (false, false);
        let mut pages = None;
        let mut sent = false;
        for mailbox in &self.email.boxes {
            if self.email.shown.as_ref().is_some_and(|shown| *shown != mailbox.account.address) {
                continue;
            }
            waiting |= mailbox.busy;
            let Some(list) = &mailbox.list else { continue };
            arrived = true;
            pages = Some((list.number, list.pages));
            sent = !many && matches!(mailbox.kind(&list.place.folder), Folder::Sent | Folder::Drafts);
            let label = if many { mailbox.account.label.clone() } else { String::new() };
            rows.extend(list.glances.iter().map(|glance| (mailbox.account.address.clone(), label.clone(), list.place.clone(), glance.clone())));
        }
        if many {
            rows.sort_by_key(|(_, _, _, glance)| std::cmp::Reverse(glance.date));
        }
        if rows.is_empty() {
            let words = match (waiting, arrived) {
                (true, _) => "Fetching your email…",
                (_, true) if self.email.searching => "Nothing was found. Try just one word.",
                (_, true) => "There is nothing in here.",
                _ => return,
            };
            return widgets::subheading(ui, &look, words);
        }
        if waiting {
            widgets::words(ui, &look, "Looking for anything newer…");
        }
        // As many as there is room for. The rest are on this mailbox's next page.
        let columns = layout::columns(ui.available_width(), 400.0 * look.scale, ui.spacing().item_spacing.x, rows.len(), 3);
        let shown = columns * layout::rows_that_fit(ui, 70.0 * look.scale + 22.0, 3, 74.0);
        let parts = rows.len().div_ceil(shown);
        let part = self.email.part.min(parts - 1);
        let these = &rows[part * shown..(part * shown + shown).min(rows.len())];
        let mut open = None;
        layout::blocks(ui, &look, these.len(), 400.0, 3, |ui, index, width| {
            let (address, label, place, glance) = &these[index];
            let who = if sent { format!("To {}", glance.to.shown()) } else { glance.from.shown().to_owned() };
            let mut about = when(glance.date);
            for (on, word) in [(glance.files, "has a file"), (glance.answered, "you replied")] {
                if on {
                    about += &format!(", {word}");
                }
            }
            if !label.is_empty() {
                about += &format!(", in {label}");
            }
            let subject = if glance.subject.trim().is_empty() { "No subject" } else { glance.subject.trim() };
            if widgets::letter(ui, &look, &who, subject, &about, glance.new, width).clicked() {
                open = Some((address.clone(), place.clone(), glance.clone()));
            }
        });
        if let Some((address, place, glance)) = open {
            return self.read_email(&address, place, glance);
        }
        let (number, pages) = pages.filter(|_| !many).unwrap_or((0, 1));
        let (before, after) = (part > 0 || number > 0, part + 1 < parts || number + 1 < pages);
        if before || after {
            ui.horizontal_wrapped(|ui| {
                ui.set_row_height(56.0);
                if before && widgets::button(ui, &look, None, "Newer", Style::Plain).clicked() {
                    if part > 0 {
                        self.email.part = part - 1;
                    } else {
                        self.turn_to(number - 1);
                        // The last part of it, whatever that turns out to be.
                        self.email.part = usize::MAX;
                    }
                }
                if after && widgets::button(ui, &look, None, "Older", Style::Plain).clicked() {
                    if part + 1 < parts {
                        self.email.part = part + 1;
                    } else {
                        self.turn_to(number + 1);
                        self.email.part = 0;
                    }
                }
            });
        }
        if many && !after {
            widgets::words(ui, &look, "These are the newest. For older ones, choose one of your addresses at the top.");
        }
    }

    // ---- Reading ----------------------------------------------------------

    fn reading_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        // Taken out while it is drawn, and put back unless something moved it on.
        let Some(mut reading) = self.email.reading.take() else { return };
        let Some(message) = reading.message.take() else {
            let mut back = false;
            widgets::heading(ui, &look, &reading.glance.subject);
            ui.horizontal(|ui| back = widgets::button(ui, &look, None, "Back to the list", Style::Outline).clicked());
            widgets::words(ui, &look, "Fetching this email…");
            if !back {
                self.email.reading = Some(reading);
            }
            return;
        };
        let mailbox = self.email.mailbox(&reading.address);
        let kind = mailbox.as_ref().map_or(Folder::Own, |mailbox| mailbox.kind(&reading.place.folder));
        let folders = mailbox.map(|mailbox| mailbox.folders.clone()).unwrap_or_default();
        let place = |kind: Folder| folders.iter().find(|folder| folder.kind == kind).map(|folder| folder.name.clone());
        #[derive(PartialEq)]
        enum Do {
            Back,
            Reply,
            ReplyAll,
            PassOn,
            Delete,
            Spam,
            NotSpam,
            New,
            Read,
            Print,
            Scam,
            Link(String),
            Open(usize),
            Save(usize),
            Move(String, String),
        }
        let mut act = None;
        let speaking = self.is_speaking();
        let subject = if message.subject.trim().is_empty() { "No subject" } else { message.subject.trim() };
        ui.horizontal_wrapped(|ui| {
            for (label, style, what) in [("Back to the list", Style::Outline, Do::Back), ("Reply", Style::Main, Do::Reply), ("Delete", Style::Plain, Do::Delete)] {
                if widgets::button(ui, &look, None, label, style).clicked() {
                    act = Some(what);
                }
            }
            if widgets::button(ui, &look, None, if speaking { "Stop reading" } else { "Read it to me" }, Style::Plain).clicked() {
                act = Some(Do::Read);
            }
            if widgets::button(ui, &look, None, "Print", Style::Plain).clicked() {
                act = Some(Do::Print);
            }
            if widgets::button(ui, &look, None, "Is this a scam?", Style::Plain).clicked() {
                act = Some(Do::Scam);
            }
        });
        if !reading.signs.is_empty() {
            egui::Frame::new().fill(look.danger_faint).stroke(Stroke::new(3.0, look.danger_words)).corner_radius(14).inner_margin(Margin::same(18)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::ink(ui, &look, "Please be careful with this email", 22.0, true);
                for sign in &reading.signs {
                    widgets::ink(ui, &look, &format!("•  {sign}"), 20.0, false);
                }
                widgets::ink(ui, &look, "Do not press its links or send money or codes until you have asked someone you trust.", 20.0, true);
            });
        }
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, subject, 28.0, true);
            let from = if message.from.name.is_empty() { message.from.address.clone() } else { format!("{} ({})", message.from.name, message.from.address) };
            widgets::ink(ui, &look, &format!("From: {from}"), 20.0, false);
            let list = |people: &[companion_mail::Person]| people.iter().map(|person| person.shown().to_owned()).collect::<Vec<_>>().join(", ");
            let mut to = list(&message.to);
            if !message.cc.is_empty() {
                to += &format!(", with a copy to {}", list(&message.cc));
            }
            widgets::ink(ui, &look, &format!("To: {to}, {}", when(message.date)), 18.0, false);
            ui.separator();
            for (index, file) in message.files.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.set_row_height(if file.is_risky() { 24.0 } else { 56.0 });
                    let about = if file.is_risky() { "this kind of file can harm a computer".to_owned() } else { size(file.bytes.len() as u64) };
                    widgets::ink(ui, &look, &format!("File: {} ({about})", file.name), 20.0, true);
                    if !file.is_risky() {
                        if widgets::named_button(ui, &look, "Open", &format!("Open {}", file.name), Style::Main).clicked() {
                            act = Some(Do::Open(index));
                        }
                        if widgets::named_button(ui, &look, "Save", &format!("Save {}", file.name), Style::Outline).clicked() {
                            act = Some(Do::Save(index));
                        }
                    }
                });
            }
            if message.partly {
                widgets::ink(ui, &look, "Its files are still arriving…", 20.0, true);
            }
            if !message.files.is_empty() && !message.partly {
                ui.separator();
            }
            ui.spacing_mut().item_spacing.y = 12.0;
            if message.blocks.is_empty() {
                widgets::ink(ui, &look, "There are no words in this email.", 20.0, false);
            }
            for block in message.blocks.iter().filter(|block| reading.earlier || !block.quoted) {
                if let Some(link) = paragraph(ui, &look, block) {
                    act = Some(Do::Link(link));
                }
            }
            if message.blocks.iter().any(|block| block.quoted) {
                let label = if reading.earlier { "Hide the earlier emails" } else { "Show the earlier emails" };
                if widgets::button(ui, &look, None, label, Style::Outline).clicked() {
                    reading.earlier = !reading.earlier;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if message.to.len() + message.cc.len() > 1 && widgets::button(ui, &look, None, "Reply to everyone", Style::Plain).clicked() {
                act = Some(Do::ReplyAll);
            }
            if widgets::button(ui, &look, None, "Send it on to someone", Style::Plain).clicked() {
                act = Some(Do::PassOn);
            }
            if widgets::button(ui, &look, Some(Icon::Folder), "Move to a folder", Style::Plain).clicked() {
                reading.moving = !reading.moving;
            }
            if kind == Folder::Spam {
                if widgets::button(ui, &look, None, "This is not spam", Style::Plain).clicked() {
                    act = Some(Do::NotSpam);
                }
            } else if place(Folder::Spam).is_some() && kind != Folder::Sent && widgets::button(ui, &look, None, "This is spam", Style::Plain).clicked() {
                act = Some(Do::Spam);
            }
            if widgets::button(ui, &look, None, "Mark as new", Style::Plain).clicked() {
                act = Some(Do::New);
            }
        });
        if reading.moving {
            widgets::subheading(ui, &look, "Where shall I put it?");
            widgets::panel(ui, &look, |ui| {
                for folder in folders.iter().filter(|folder| folder.name != reading.place.folder && !matches!(folder.kind, Folder::Sent | Folder::Drafts)) {
                    if widgets::row(ui, &look, Icon::Folder, &folder.label, "", "Move here").clicked() {
                        act = Some(Do::Move(folder.name.clone(), folder.label.clone()));
                    }
                }
            });
        }
        let words = as_words(&message, reading.earlier);
        reading.message = Some(message);
        let earlier = reading.earlier;
        self.email.reading = Some(reading);
        let file = |app: &Self, index: usize| app.email.reading.as_ref()?.message.as_ref()?.files.get(index).cloned();
        match act {
            None => {}
            Some(Do::Back) => self.finish_reading(),
            Some(Do::Reply) => self.answer_email(|message, account| Draft::reply(message, account, false)),
            Some(Do::ReplyAll) => self.answer_email(|message, account| Draft::reply(message, account, true)),
            Some(Do::PassOn) => self.answer_email(Draft::pass_on),
            Some(Do::Delete) => self.delete_email(),
            Some(Do::Spam) => {
                if let Some(spam) = place(Folder::Spam) {
                    self.move_email(&spam, "I have moved it to Spam.");
                }
            }
            Some(Do::NotSpam) => self.move_email("INBOX", "It is in your Inbox."),
            Some(Do::New) => self.mark_as_new(),
            Some(Do::Move(folder, label)) => self.move_email(&folder, &format!("It is in {label}.")),
            Some(Do::Link(link)) => self.ask_first(Dialog::OpenLink(link)),
            Some(Do::Read) if speaking => self.stop_speaking(),
            Some(Do::Read) => {
                let Some(message) = self.email.reading.as_ref().and_then(|reading| reading.message.as_ref()) else { return };
                let warning = if self.email.reading.as_ref().is_some_and(|reading| !reading.signs.is_empty()) { "Please be careful with this one. " } else { "" };
                let text = format!("{warning}From {}. {}. {words}", message.from.shown(), message.subject);
                self.read_aloud(&text);
            }
            Some(Do::Print) => {
                let Some(message) = self.email.reading.as_ref().and_then(|reading| reading.message.as_ref()) else { return };
                let subject = if message.subject.trim().is_empty() { "Email".to_owned() } else { message.subject.clone() };
                let text = format!("From: {} ({})\n\nDate: {}\n\n{}", message.from.shown(), message.from.address, when(message.date), as_words(message, earlier));
                self.print_words(Icon::Mail, "Email", &subject, true, &text, &ctx);
            }
            Some(Do::Scam) => {
                let Some(reading) = &self.email.reading else { return };
                let Some(message) = &reading.message else { return };
                let (text, known) = (format!("{}\n{}", message.subject, message.text()), reading.signs.clone());
                self.check_for_scam(companion_core::scam::How::Email, Some((text, known)), &ctx);
            }
            Some(Do::Open(index)) => {
                if let Some(file) = file(self, index) {
                    self.open_attachment(&file, &ctx);
                }
            }
            Some(Do::Save(index)) => {
                if let Some(file) = file(self, index) {
                    self.save_attachment(&file, &ctx);
                }
            }
        }
    }

    // ---- Writing ----------------------------------------------------------

    fn writing_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let width = ui.available_width();
        let sending = self.email.sending.is_some();
        let accounts: Vec<(String, String)> = self.email.accounts().iter().map(|account| (account.address.clone(), account.label.clone())).collect();
        let people = self.email.people().to_vec();
        let Some(writing) = &mut self.email.writing else { return };
        if writing.choosing {
            return self.choose_file(ui);
        }
        let title = match (writing.draft.answers.is_some(), writing.draft.quoted.is_empty()) {
            (true, _) => "Your reply",
            (false, false) => "Send it on to someone",
            _ => "Write an email",
        };
        widgets::heading(ui, &look, title);
        let mut changed = false;
        if accounts.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Send it from:").font(look.bold(18.0)).color(look.on_dark));
                for (address, label) in &accounts {
                    let here = writing.draft.from == *address;
                    let twin = accounts.iter().filter(|other| other.1 == *label).count() > 1;
                    let words = if twin { address } else { label };
                    let words = if here { format!("› {words}") } else { words.clone() };
                    let (fill, ink) = if here { (look.surface, look.ink) } else { (look.navigation, look.on_dark) };
                    let shown = widgets::small(ui, &look, &words, fill, ink);
                    ui.ctx().accesskit_node_builder(shown.id, |node| node.set_selected(here));
                    if shown.clicked() {
                        writing.draft.from = address.clone();
                        changed = true;
                    }
                }
            });
        }
        layout::beside(ui, &look, 330.0, 2, |ui, index| {
            let width = ui.available_width() - 4.0;
            changed |= if index == 0 { person_box(ui, &look, "To", &mut writing.draft.to, width, &people) } else { widgets::wording(ui, &look, "What is it about?", &mut writing.draft.subject, width, true) }.changed();
        });
        changed |= suggestions(ui, &look, &people, &mut writing.draft.to);
        if writing.copies {
            layout::beside(ui, &look, 330.0, 2, |ui, index| {
                let width = ui.available_width() - 4.0;
                changed |= if index == 0 { person_box(ui, &look, "Send a copy to", &mut writing.draft.cc, width, &people) } else { person_box(ui, &look, "Send a hidden copy, seen by nobody else", &mut writing.draft.bcc, width, &people) }.changed();
            });
        } else if widgets::small(ui, &look, "Send copies too", look.navigation, look.on_dark).clicked() {
            writing.copies = true;
        }
        let after = 80.0 + 60.0 * look.scale + if writing.draft.quoted.is_empty() { 0.0 } else { 58.0 } + 68.0 * writing.draft.files.len() as f32;
        let name = ui.label(RichText::new("Your email").font(look.bold(18.0)).color(look.on_dark));
        let rows = layout::lines_that_fit(ui, &look, after);
        let page = typing::Page { label: "Your email", named_by: Some(name.id), size: 22.0, margin: 20, rows, width };
        changed |= typing::page(ui, &look, &page, &mut writing.draft.body).changed();
        if !writing.draft.quoted.is_empty() {
            let mut leave_out = false;
            let what = if writing.draft.answers.is_some() { "The email you are answering goes underneath." } else { "The email you are sending on goes underneath." };
            ui.horizontal_wrapped(|ui| {
                ui.set_row_height(18.0 * look.scale + 20.0);
                widgets::words(ui, &look, what);
                leave_out = writing.draft.answers.is_some() && widgets::small(ui, &look, "Leave it out", look.navigation, look.on_dark).clicked();
            });
            if leave_out {
                writing.draft.quoted.clear();
                changed = true;
            }
        }
        let mut gone = None;
        for (index, file) in writing.draft.files.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.set_row_height(56.0);
                ui.label(RichText::new(format!("File: {} ({})", file.name(), size(file.size()))).font(look.bold(20.0)).color(look.on_dark));
                if widgets::named_button(ui, &look, "Take off", &format!("Take off {}", file.name()), Style::Outline).clicked() {
                    gone = Some(index);
                }
            });
        }
        if let Some(index) = gone {
            writing.draft.files.remove(index);
            changed = true;
        }
        if changed {
            writing.changed = Some(Instant::now());
            ctx.request_repaint_after(Duration::from_millis(1600));
        }
        if let Some(trouble) = &writing.trouble {
            widgets::banner(ui, &look, look.alert, look.on_alert, trouble, &[], |_| {});
        }
        let state = if sending {
            "Sending…"
        } else if writing.not_saved {
            "Not saved yet. The disk may be full. Please leave this open."
        } else if writing.changed.is_some() {
            "Saving…"
        } else {
            "It is kept as you type, and only goes when you press Send."
        };
        widgets::words(ui, &look, state);
        let text = writing.draft.body.clone();
        ui.horizontal_wrapped(|ui| {
            if sending {
                return;
            }
            if widgets::button(ui, &look, Some(Icon::Mail), "Send", Style::Main).clicked() {
                self.ask_to_send();
            }
            if widgets::button(ui, &look, None, "Add a file", Style::Plain).clicked() {
                if let Some(writing) = &mut self.email.writing {
                    writing.choosing = true;
                    writing.search.clear();
                }
                self.look_for_files(&ctx);
            }
            if self.is_speaking() {
                if widgets::button(ui, &look, None, "Stop reading", Style::Plain).clicked() {
                    self.stop_speaking();
                }
            } else if widgets::button(ui, &look, None, "Read it to me", Style::Plain).clicked() {
                self.read_aloud(&text);
            }
            if widgets::button(ui, &look, None, "Finish it later", Style::Plain).clicked() {
                self.finish_writing();
            }
            if widgets::button(ui, &look, None, "Throw it away", Style::Outline).clicked() {
                self.ask_first(Dialog::ThrowEmailAway);
            }
        });
    }

    fn choose_file(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::heading(ui, &look, "Which file shall I send?");
        let Some(writing) = &mut self.email.writing else { return };
        if widgets::button(ui, &look, None, "Back to my email", Style::Outline).clicked() {
            writing.choosing = false;
            return;
        }
        let width = ui.available_width();
        widgets::field(ui, &look, "Type a word from its name", &mut writing.search, width, true);
        let search = companion_core::files::Search { text: writing.search.clone(), ..Default::default() };
        let found: Vec<_> = self.files.iter().filter(|item| search.matches(item)).take(MOST_FOUND).cloned().collect();
        if found.is_empty() {
            let words = if self.is_looking_for_files() { "Looking through your files…" } else { "I could not find a file like that." };
            return widgets::subheading(ui, &look, words);
        }
        widgets::subheading(ui, &look, "The newest ones");
        let mut chosen = None;
        widgets::panel(ui, &look, |ui| {
            for item in &found {
                let about = format!("{} in {}, {}", item.kind.name(), item.folder, day(item.changed));
                if widgets::row(ui, &look, Icon::Document, &item.name, &about, "Add").clicked() {
                    chosen = Some(item.path.clone());
                }
            }
        });
        if let Some(path) = chosen {
            self.attach(path);
        }
    }

    // ---- Accounts ---------------------------------------------------------

    fn account_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(about) = &mut self.email.about else { return };
        widgets::heading(ui, &look, "Change this account");
        widgets::words(ui, &look, &about.address);
        widgets::field(ui, &look, "What shall I call it here?", &mut about.label, 520.0, true);
        widgets::field(ui, &look, "Your name, as other people will see it", &mut about.name, 520.0, true);
        let name = ui.label(RichText::new("Words to put at the end of every email").font(look.bold(18.0)).color(look.on_dark));
        let edit = TextEdit::multiline(&mut about.ending).font(look.text(20.0)).text_color(look.ink).margin(Margin::same(14)).desired_rows(3).desired_width(520.0);
        ui.add(edit).labelled_by(name.id);
        let address = about.address.clone();
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Save", Style::Main).clicked() {
                self.save_about(&ctx);
            }
            if widgets::button(ui, &look, None, "Go back", Style::Outline).clicked() {
                self.email.about = None;
            }
            if widgets::button(ui, &look, None, "Sign in again", Style::Outline).clicked() {
                self.email.about = None;
                self.sign_in_again(&address, &ctx);
            }
            if widgets::button(ui, &look, None, "Remove this address", Style::Outline).clicked() {
                self.ask_first(Dialog::RemoveEmailAccount(address.clone()));
            }
        });
    }

    fn adding_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(adding) = &mut self.email.adding else { return };
        widgets::heading(ui, &look, "Add an email address");
        let waiting = adding.is_waiting();
        if let Some(trouble) = adding.trouble.clone() {
            widgets::banner(ui, &look, look.alert, look.on_alert, &trouble, &[], |_| {});
        }
        if waiting {
            let words = if adding.found.is_some() { "Checking that it works. This can take a minute…" } else { "Finding out who runs that address…" };
            widgets::subheading(ui, &look, words);
        } else if let Some(found) = adding.found.clone() {
            widgets::words(ui, &look, &format!("{}, with {}", adding.address, found.name));
            self.proof(ui, &found.name, found.how);
        } else {
            let typed = typing::line(ui, &look, &Line { finder: Some(&suggest::for_address), ..Line::new("Your email address", 620.0) }, &mut adding.address);
            widgets::field(ui, &look, "Your name, as other people will see it", &mut adding.name, 620.0, true);
            let entered = typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if widgets::button(ui, &look, None, "Next", Style::Main).clicked() || entered {
                return self.look_up_address(&ctx);
            }
            if adding.not_found {
                self.who_runs_it(ui);
            } else {
                widgets::words(ui, &look, "If I don't know the company, I ask it, and Mozilla's public list, for the right settings. Only the part after the @ is sent.");
            }
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            let Some(adding) = &mut self.email.adding else { return };
            if !waiting && adding.found.is_some() && widgets::button(ui, &look, None, "Go back", Style::Outline).clicked() {
                adding.found = None;
                adding.login = None;
                adding.trouble = None;
                adding.app_password = false;
                adding.password.clear();
                return;
            }
            if widgets::button(ui, &look, None, "Cancel", Style::Outline).clicked() {
                self.email.adding = None;
                self.web.close_popup();
            }
        });
    }

    fn who_runs_it(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::subheading(ui, &look, "Who looks after this address?");
        widgets::words(ui, &look, "Addresses from work, a club or a family name are often run by one of these.");
        ui.horizontal_wrapped(|ui| {
            for (label, company) in [("Google", Company::Google), ("Microsoft", Company::Microsoft)] {
                if widgets::button(ui, &look, None, label, Style::Plain).clicked() {
                    self.is_run_by(company);
                }
            }
            if widgets::button(ui, &look, None, "Somebody else", Style::Plain).clicked() {
                if let Some(adding) = &mut self.email.adding {
                    adding.by_hand = Some(ByHand::default());
                }
            }
        });
        let Some(typed) = self.email.adding.as_mut().and_then(|adding| adding.by_hand.as_mut()) else { return };
        widgets::words(ui, &look, "The company that looks after the address can tell you these.");
        for (label, text) in [
            ("Incoming server (IMAP)", &mut typed.incoming),
            ("Its port. Usually 993", &mut typed.incoming_port),
            ("Outgoing server (SMTP)", &mut typed.outgoing),
            ("Its port. Usually 465 or 587", &mut typed.outgoing_port),
            ("User name, if it is not the email address", &mut typed.user),
        ] {
            widgets::field(ui, &look, label, text, 520.0, true);
        }
        if widgets::button(ui, &look, None, "Use these", Style::Main).clicked() {
            self.use_by_hand();
        }
    }

    /// How the user shows the company that it is them.
    fn proof(&mut self, ui: &mut Ui, name: &str, how: How) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let steps = match how {
            How::Password => {
                widgets::words(ui, &look, &format!("Type the password you use for your {name} email."));
                None
            }
            How::AppPassword { page, steps } => Some((page, steps)),
            How::Never(why) => return widgets::subheading(ui, &look, why),
            How::Page { company, or_app_password } => {
                let ready = Apps::load().knows(company);
                let separate = self.email.adding.as_ref().is_some_and(|adding| adding.app_password);
                if ready && !separate {
                    if self.email.adding.as_ref().is_some_and(|adding| adding.login.is_some()) {
                        widgets::words(ui, &look, "Waiting for you to finish signing in…");
                    } else {
                        widgets::words(ui, &look, &format!("You sign in on {}'s own page, so Companion never sees your password.", company.name()));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if widgets::button(ui, &look, None, &format!("Sign in to {}", company.name()), Style::Main).clicked() {
                            self.sign_in_on_page(company, &ctx);
                        }
                        if or_app_password && widgets::button(ui, &look, None, "Use an app password instead", Style::Outline).clicked() {
                            if let Some(adding) = &mut self.email.adding {
                                adding.app_password = true;
                                adding.login = None;
                            }
                        }
                    });
                    return;
                }
                if !or_app_password {
                    widgets::subheading(ui, &look, &format!("This copy of Companion can't sign in to {} yet", company.name()));
                    widgets::words(ui, &look, &format!("{} only lets programs in that have been registered with them. Until that is done, you can use their website.", company.name()));
                    if widgets::button(ui, &look, Some(Icon::Globe), "Open Outlook's website", Style::Main).clicked() {
                        self.visit("https://outlook.live.com/mail/", &ctx);
                    }
                    return;
                }
                if let Some(adding) = &mut self.email.adding {
                    adding.app_password = true;
                }
                Some((GOOGLE_PAGE, GOOGLE_STEPS))
            }
        };
        if let Some((page, steps)) = steps {
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, &format!("{name} wants a separate password for Companion"), 22.0, true);
                for (index, step) in steps.iter().enumerate() {
                    widgets::ink(ui, &look, &format!("{}.  {step}", index + 1), 20.0, false);
                }
            });
            if widgets::button(ui, &look, Some(Icon::Globe), &format!("Open {name}'s page"), Style::Main).clicked() {
                self.open_password_page(page, name, &ctx);
            }
        }
        let Some(adding) = &mut self.email.adding else { return };
        let label = if steps.is_some() { "The password they made for you" } else { "Your email password" };
        let field = widgets::secret(ui, &look, label, &mut adding.password, 520.0);
        if let Some(at) = adding.pasting {
            // The words arrive in the box itself, because it has the keyboard.
            if ui.input(|i| i.events.iter().any(|event| matches!(event, egui::Event::Paste(_)))) {
                adding.pasting = None;
            } else if at.elapsed() > Duration::from_secs(1) {
                adding.pasting = None;
                self.say("Nothing has been copied yet. Copy the password first, then press Paste.");
                return;
            }
        }
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut go = entered && !adding.password.is_empty();
        ui.horizontal_wrapped(|ui| {
            go |= widgets::button(ui, &look, None, "Connect", if steps.is_some() { Style::Plain } else { Style::Main }).clicked();
            if widgets::button(ui, &look, Some(Icon::Document), "Paste", Style::Plain).clicked() {
                adding.password.clear();
                adding.pasting = Some(Instant::now());
                field.request_focus();
                ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
            }
        });
        if go {
            let password = adding.password.clone();
            self.use_password(password, &ctx);
        }
    }
}

fn person_box(ui: &mut Ui, look: &Look, label: &str, text: &mut String, width: f32, people: &[companion_mail::Person]) -> egui::Response {
    typing::line(ui, look, &Line { finder: Some(&|typed| suggest::for_people(typed, people)), ..Line::new(label, width) }, text)
}

/// People whose name or address begins with what is being typed.
fn suggestions(ui: &mut Ui, look: &Look, people: &[companion_mail::Person], to: &mut String) -> bool {
    let start = to.rfind([',', ';']).map_or(0, |at| at + 1);
    let typed = to[start..].trim().to_lowercase();
    if typed.contains('<') || people.iter().any(|person| person.address.eq_ignore_ascii_case(&typed)) || typed.is_empty() && !to.is_empty() {
        return false;
    }
    let fits = |person: &&companion_mail::Person| {
        let name = person.name.to_lowercase();
        name.split_whitespace().any(|word| word.starts_with(&typed)) || name.starts_with(&typed) || person.address.to_lowercase().starts_with(&typed)
    };
    let found: Vec<_> = people.iter().filter(fits).take(5).collect();
    let mut chosen = None;
    if !found.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for person in found {
                let shown = widgets::small(ui, look, person.shown(), look.surface, look.ink);
                ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(format!("Send to {}", person.typed())));
                if shown.clicked() {
                    chosen = Some(person.typed());
                }
            }
        });
    }
    let Some(chosen) = chosen else { return false };
    to.truncate(start);
    if start > 0 {
        to.push(' ');
    }
    *to += &chosen;
    true
}
