//! Home as a conversation. What was asked and answered is on the left, and the
//! photographs, document or plan it is about is on the right. Most questions
//! about the user's own files are answered here, on this computer.

use crate::{
    app::{App, Dialog},
    devices,
    find::Thing,
    reader::{self, Reader},
};
use chrono::{Datelike, NaiveDate};
use companion_ai::Call;
use companion_core::{
    albums::Moved,
    files::{Item, Kind},
    intent::{Page, today},
    money::{KINDS, Ledger, pounds},
};
use companion_sense::{
    ask::{self, Ask, Who},
    find::{LEAST, Wanted},
    index::{Found, telling},
    meaning,
};
use eframe::egui::Context;
use std::path::PathBuf;

pub struct Turn {
    pub mine: bool,
    pub text: String,
}

/// Private places that Home may look in, once, after a yes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Private {
    Email,
    Money,
}

/// A look in a private place that has been agreed to.
pub struct Looking {
    pub place: Private,
    about: String,
    /// The AI asked, and is waiting for what is found.
    call: Option<Call>,
    /// The search has been sent to each mailbox.
    asked: bool,
    /// Emails that were in the list already and mean the same.
    near: Vec<(i64, Line)>,
}

impl Looking {
    pub fn is_for_ai(&self) -> bool {
        self.call.is_some()
    }
}

/// Folders that would be made. Nothing has moved until the user says yes.
pub struct Plan {
    pub folders: Vec<(String, Vec<Item>)>,
    pub done: bool,
}

/// One line of something found in email or money.
pub struct Line {
    pub title: String,
    pub about: String,
}

#[derive(Default)]
pub enum Shown {
    #[default]
    Nothing,
    Photos { title: String, items: Vec<Item> },
    /// What was found of everything the user has, which is in `found`.
    Found,
    Paper(Box<Reader>),
    Plan(Plan),
    Lines { title: String, lines: Vec<Line>, page: Page },
    /// The PIN is needed before a private place can be looked in.
    Pin,
}

#[derive(Default)]
pub struct Chat {
    pub turns: Vec<Turn>,
    pub shown: Shown,
    /// Which page of photographs or folders is showing.
    pub at: usize,
    pub looking: Option<Looking>,
    /// Companion was asked for, before anything was said.
    pub open: bool,
    /// It has a panel at the side of the screens that are not Home.
    pub beside: bool,
    /// The first time, when it says who it is.
    pub meeting: bool,
    /// What was asked, when nothing could be made of it.
    pub unsure: Option<String>,
    /// The box for typing in is ready at once.
    pub type_now: bool,
    /// What the last search found, to go back to, and what was looked for.
    pub found: Vec<Thing>,
    pub sought: String,
    /// How many pages back in what was said.
    pub back: usize,
}

const MOST: usize = 60;

impl Chat {
    pub fn is_open(&self) -> bool {
        self.open || self.meeting || self.unsure.is_some() || !self.turns.is_empty()
    }

    pub fn add(&mut self, mine: bool, text: &str) {
        let same = self.turns.last().is_some_and(|last| last.mine == mine && last.text == text);
        if !text.trim().is_empty() && !same {
            self.turns.push(Turn { mine, text: text.trim().to_owned() });
        }
        if self.turns.len() > MOST {
            self.turns.remove(0);
        }
    }

    pub fn show(&mut self, shown: Shown) {
        self.shown = shown;
        self.at = 0;
    }
}

fn title(found: &std::path::Path) -> String {
    found.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// "from 2015", "from June 2019", or the days.
fn time_said((from, to): (NaiveDate, NaiveDate)) -> String {
    if from == to {
        "from today".into()
    } else if (from.month(), to.month(), from.year()) == (1, 12, to.year()) {
        format!("from {}", from.year())
    } else if (from.month(), from.year()) == (to.month(), to.year()) {
        from.format("from %B %Y").to_string()
    } else {
        format!("from {} to {}", from.format("%B"), to.format("%B %Y"))
    }
}

fn email_line(glance: &companion_mail::Glance) -> (i64, Line) {
    let when = glance.date.and_then(|date| chrono::DateTime::from_timestamp(date, 0)).map(|date| date.with_timezone(&chrono::Local).format("%A %-d %B %Y").to_string()).unwrap_or_default();
    (glance.date.unwrap_or_default(), Line { title: glance.subject.clone(), about: format!("From {}, {when}", glance.from.shown()) })
}

/// The line that answers best.
pub fn best_line(text: &str, question: &str) -> String {
    let wanted = telling(question);
    let sense = meaning::meaning(question);
    let score = |line: &str| {
        let lower = line.to_lowercase();
        let there = wanted.iter().filter(|word| lower.contains(word.trim_end_matches('s'))).count() as f32;
        meaning::likeness(&sense, &meaning::meaning(line)) + there * 0.5
    };
    text.lines().filter(|line| line.split_whitespace().count() > 1).max_by(|a, b| score(a).total_cmp(&score(b))).unwrap_or(text).to_owned()
}

impl App {
    /// What the AI finds is shown on Home, beside the conversation.
    pub fn go_home_to_talk(&mut self, ctx: &Context) {
        if self.page != Page::Home || !self.chat.is_open() {
            self.go(Page::Home, ctx);
            let question = self.brain.asked().to_owned();
            self.chat.add(true, &question);
        }
    }

    /// Whatever was typed or said on Home.
    pub fn ask_on_home(&mut self, text: &str) {
        (self.chat.meeting, self.chat.unsure) = (false, None);
        self.chat.found.clear();
        self.chat.add(true, text);
    }

    pub fn end_chat(&mut self) {
        let looking = self.chat.looking.take().is_some();
        self.chat = Chat { beside: self.chat.beside, ..Chat::default() };
        if looking {
            self.put_away_private();
        }
    }

    /// Answers from what is on this computer. False when it can't.
    pub fn answer_here(&mut self, text: &str, ctx: &Context) -> bool {
        if self.ask_memory(text) || self.ask_contacts(text, ctx) {
            return true;
        }
        let Some(asked) = ask::understand(text, &self.known_people(), today()) else { return false };
        match asked {
            Ask::Photos { who, from, about } => {
                self.show_photos_of(&who, from, &about);
            }
            Ask::Organise { who } => self.plan_folders(&who),
            Ask::Price { about, latest } => return self.price_of(&about, latest, ctx),
            Ask::Fact { about, latest } => return self.fact_about(&about, latest, ctx),
            Ask::Email { about } => self.may_look(Private::Email, about, None, ctx),
            Ask::Spent { about } => self.may_look(Private::Money, about, None, ctx),
        }
        true
    }

    pub fn still_learning(&self) -> &'static str {
        if self.recall.left() > 0 { " I am still looking through your files, so there may be more later." } else { "" }
    }

    // ---- Photographs --------------------------------------------------------

    /// Says who can't be recognised yet, and what to do about it.
    fn nobody_known(&mut self, who: &Who) -> bool {
        let Some(unknown) = &who.unknown else { return false };
        let person = if unknown.starts_with(char::is_uppercase) { unknown.clone() } else { format!("your {unknown}") };
        self.chat.show(Shown::Nothing);
        self.say(format!("I don't know yet what {person} looks like. Open a picture of them in Pictures and press Who is this. After that I can find the others."));
        true
    }

    fn photos_matching(&mut self, who: &Who, from: Option<(NaiveDate, NaiveDate)>) -> Vec<Item> {
        let people = self.photos_of_people();
        let mut items: Vec<Item> = if who.names.is_empty() {
            self.files.iter().filter(|item| item.kind == Kind::Photo).cloned().collect()
        } else {
            let mut items: Vec<Item> = Vec::new();
            for item in who.names.iter().filter_map(|name| people.get(name)).flatten() {
                if !items.iter().any(|known| known.path == item.path) {
                    items.push(item.clone());
                }
            }
            items
        };
        items.retain(|item| from.is_none_or(|(first, last)| (first..=last).contains(&item.taken.date_naive())));
        items.sort_by_key(|item| std::cmp::Reverse(item.taken));
        items
    }

    /// Returns whether any were found.
    pub fn show_photos_of(&mut self, who: &Who, from: Option<(NaiveDate, NaiveDate)>, about: &[String]) -> bool {
        if self.nobody_known(who) {
            return false;
        }
        let all = self.photos_matching(who, from);
        let named = |item: &&Item| {
            let words = format!("{} {}", item.name, item.path.parent().unwrap_or(&item.path).display()).to_lowercase();
            about.iter().all(|word| words.contains(word.strip_suffix('s').filter(|word| word.len() > 2).unwrap_or(word)))
        };
        let items: Vec<Item> = all.iter().filter(named).cloned().collect();
        let mut of = if who.names.is_empty() { String::new() } else { format!(" of {}", listed(&who.names)) };
        if let Some(from) = from {
            of += &format!(" {}", time_said(from));
        }
        let with = if about.is_empty() { String::new() } else { format!(" with “{}” in the name or folder", about.join(" ")) };
        // Something is better than nothing when only the last words did not match.
        let (items, missed) = if items.is_empty() && !about.is_empty() && !of.is_empty() { (all, true) } else { (items, false) };
        let more = self.still_learning();
        if items.is_empty() {
            self.chat.show(Shown::Nothing);
            let hint = if about.is_empty() { "" } else { " I can only go by names, folders, dates and people, not by what else is in a picture." };
            self.say(format!("I could not find any photographs{of}{with}.{hint}{more}"));
            return false;
        }
        let count = devices::files(items.len(), "photograph", "photographs");
        self.say(if missed {
            format!("I could not find any{with}. Here {} {count}{of}.{more}", if items.len() == 1 { "is" } else { "are" })
        } else {
            format!("Here {} {count}{of}{with}.{more}", if items.len() == 1 { "is" } else { "are" })
        });
        let title = if who.names.is_empty() { format!("Photographs{of}") } else { listed(&who.names) };
        self.chat.show(Shown::Photos { title, items });
        true
    }

    /// Shows the folders it would make. Nothing moves yet.
    pub fn plan_folders(&mut self, who: &Who) {
        if self.nobody_known(who) {
            return;
        }
        let Some(pictures) = self.folders.pictures.clone() else { return self.say("I could not find your Pictures folder.") };
        let items = self.photos_matching(who, None);
        let people = self.photos_of_people();
        let mut folders: Vec<(String, Vec<Item>)> = Vec::new();
        for item in items {
            // A picture that was put in a folder on purpose stays there.
            if item.path.parent() != Some(&pictures) {
                continue;
            }
            let name = if who.names.is_empty() {
                item.taken.year().to_string()
            } else {
                let there: Vec<String> = who.names.iter().filter(|name| people.get(*name).is_some_and(|theirs| theirs.iter().any(|one| one.path == item.path))).cloned().collect();
                listed(&there)
            };
            match folders.iter_mut().find(|(known, _)| *known == name) {
                Some((_, inside)) => inside.push(item),
                None => folders.push((name, vec![item])),
            }
        }
        if folders.is_empty() {
            self.chat.show(Shown::Nothing);
            return self.say(format!("There is nothing to tidy. Every photograph I know of is in a folder already.{}", self.still_learning()));
        }
        folders.sort_by(|a, b| a.0.cmp(&b.0));
        let count = devices::files(folders.iter().map(|folder| folder.1.len()).sum(), "photograph", "photographs");
        self.say(format!("I would put {count} into {}. Please look at them on the right. Nothing moves until you say yes.", devices::files(folders.len(), "folder", "folders")));
        self.chat.show(Shown::Plan(Plan { folders, done: false }));
    }

    pub fn agree_to_plan(&mut self, ctx: &Context) {
        let Shown::Plan(plan) = &mut self.chat.shown else { return };
        plan.done = true;
        let folders: Vec<(String, Vec<PathBuf>)> = plan.folders.iter().map(|(name, items)| (name.clone(), items.iter().map(|item| item.path.clone()).collect())).collect();
        let Some(pictures) = self.folders.pictures.clone() else { return };
        let (mut moved, mut failed) = (Moved::default(), 0);
        for (name, photos) in folders {
            let folder = pictures.join(&name);
            let folder = if folder.is_dir() { Ok(folder) } else { companion_core::albums::create(&pictures, &name) };
            match folder {
                Ok(folder) => {
                    let (these, not) = companion_core::albums::add(&photos, &folder, true);
                    moved.0.extend(these.0);
                    failed += not;
                }
                Err(_) => failed += photos.len(),
            }
        }
        let count = devices::files(moved.0.len(), "photograph is", "photographs are");
        self.say(if failed == 0 { format!("Done. {count} in the new folders. Press Undo that to put them back.") } else { format!("{count} in the new folders. {failed} could not be moved, and are where they were.") });
        self.keep_undo(moved, ctx);
    }

    pub fn undo_plan(&mut self, ctx: &Context) {
        self.undo_move(ctx);
        // The folders that were made for it are empty again.
        if let (Shown::Plan(plan), Some(pictures)) = (&mut self.chat.shown, &self.folders.pictures) {
            plan.done = false;
            for (name, _) in &plan.folders {
                // Fails, and changes nothing, when anything is inside.
                let _ = std::fs::remove_dir(pictures.join(name));
            }
        }
    }

    // ---- Documents ----------------------------------------------------------

    pub fn show_paper(&mut self, path: &std::path::Path, page: usize, mark: &str, ctx: &Context) {
        if reader::can_show(path) {
            let paper = Reader::beside(path, page, mark, &self.scratch, ctx);
            self.chat.show(Shown::Paper(Box::new(paper)));
        } else {
            self.chat.show(Shown::Nothing);
        }
    }

    fn look_inside(&self, about: &str, latest: bool) -> Vec<Found> {
        let index = self.recall.index();
        if latest { index.newest(about) } else { index.search(about, 12) }
    }

    fn price_of(&mut self, about: &str, latest: bool, ctx: &Context) -> bool {
        let found = self.look_inside(about, latest);
        let priced: Vec<_> = {
            let index = self.recall.index();
            found.iter().filter_map(|one| Some((one, index.entries.get(&one.path)?.amount()?))).collect()
        };
        let Some((paper, amount)) = priced.iter().find(|(_, amount)| amount.sure).or(priced.first()) else {
            return self.not_in_files(about);
        };
        let name = title(&paper.path);
        let dated = paper.date.map(|date| format!(", dated {},", date.format("%-d %B %Y"))).unwrap_or_default();
        let (path, page, written) = (paper.path.clone(), amount.page, amount.written.clone());
        self.say(if amount.sure {
            format!("It says {written}. That is from “{name}”{dated} which is on the right, with the place marked.")
        } else {
            format!("I am not sure. “{name}”{dated} has {written} in it, which I have marked on the right. Please check that it is the one you mean.")
        });
        self.show_paper(&path, page, &written, ctx);
        true
    }

    fn fact_about(&mut self, about: &str, latest: bool, ctx: &Context) -> bool {
        let found = self.look_inside(about, latest);
        let Some(paper) = found.first() else { return self.not_in_files(about) };
        let line = best_line(&paper.text, about);
        let said: String = line.chars().take(300).collect();
        let others = if found.len() > 1 { format!(" I also looked at {}.", listed(&found.iter().skip(1).take(2).map(|one| format!("“{}”", title(&one.path))).collect::<Vec<_>>())) } else { String::new() };
        self.say(format!("In “{}” it says: “{}”.{others}", title(&paper.path), said.trim_end_matches('.')));
        let (path, page) = (paper.path.clone(), paper.page);
        self.show_paper(&path, page, &line, ctx);
        true
    }

    /// With an AI connected, it may still know. Without one, this is the answer.
    fn not_in_files(&mut self, about: &str) -> bool {
        if self.brain.is_connected() {
            return false;
        }
        self.chat.show(Shown::Nothing);
        self.say(if self.settings.know_files {
            format!("I could not find anything about “{about}” in your documents.{} A letter that was scanned as a picture has no words that I can read.", self.still_learning())
        } else {
            "I don't look inside your documents, because that is switched off. You can change it in Settings, under Privacy and PIN.".into()
        });
        true
    }

    /// The few passages that would be sent, and the names of what they are from.
    pub fn passages_for_ai(&self, question: &str) -> Option<(String, String)> {
        let mut found = self.look_inside(question, telling_latest(question));
        found.truncate(4);
        let names: Vec<String> = found.iter().map(|one| format!("“{}”", title(&one.path))).collect();
        let text = found.iter().map(|one| format!("From “{}”, page {}{}:\n{}", title(&one.path), one.page + 1, one.date.map(|date| date.format(", dated %-d %B %Y").to_string()).unwrap_or_default(), one.text)).collect::<Vec<_>>().join("\n\n");
        (!found.is_empty()).then(|| (listed(&names), text))
    }

    /// Puts the first of what the AI was given on the right.
    pub fn show_passage(&mut self, question: &str, ctx: &Context) {
        if let Some(one) = self.look_inside(question, telling_latest(question)).first().cloned() {
            let line = best_line(&one.text, question);
            self.show_paper(&one.path, one.page, &line, ctx);
        }
    }

    // ---- Email and money ----------------------------------------------------

    pub fn may_look(&mut self, place: Private, about: String, call: Option<Call>, _: &Context) {
        self.chat.looking = Some(Looking { place, about, call, asked: false, near: Vec::new() });
        self.ask_first(Dialog::LookIn(place));
    }

    /// Whether somebody is waiting for a private place that Home was let into.
    pub fn is_looking(&self, place: Private) -> bool {
        self.chat.looking.as_ref().is_some_and(|looking| looking.place == place && self.dialog.is_none())
    }

    pub fn look_answered(&mut self, yes: bool, ctx: &Context) {
        if !yes {
            let call = self.chat.looking.take().and_then(|looking| looking.call);
            match call {
                Some(call) => self.told(call, "The user said no. Answer without it.", ctx),
                None => self.say("That is fine. I have not looked."),
            }
            return;
        }
        if self.vault.has_pin() && self.vault.is_locked() {
            self.chat.show(Shown::Pin);
            return self.say("Please type your PIN on the right, and I will look.");
        }
        self.look_now(ctx);
    }

    fn told(&mut self, call: Call, text: &str, ctx: &Context) {
        self.brain.result(&call, text);
        self.do_calls(ctx);
    }

    pub fn look_now(&mut self, ctx: &Context) {
        self.vault_used = std::time::Instant::now();
        match self.chat.looking.as_ref().map(|looking| looking.place) {
            Some(Private::Money) => self.look_in_money(ctx),
            Some(Private::Email) => {
                self.open_email(ctx);
                if self.email.accounts().is_empty() {
                    return self.found_in_email(Vec::new(), ctx);
                }
                self.chat.show(Shown::Nothing);
                self.say("I am looking in your email now.");
            }
            None => {}
        }
    }

    fn look_in_money(&mut self, ctx: &Context) {
        let Some(looking) = self.chat.looking.take() else { return };
        let mut ledger = self.vault.load::<Ledger>("money").map(|(ledger, _)| ledger).unwrap_or_default();
        // As My Money does when it opens, so that both give the same amounts. It is
        // not saved, because the user has only said yes to looking.
        ledger.catch_up(today());
        // The name of a kind means that kind, so that the budget says the same.
        let named = telling(&looking.about);
        let kind = KINDS.iter().find(|kind| telling(kind) == named);
        let mut wanted = Wanted::new(&looking.about);
        let entries = ledger.spent_lately(today(), |entry| match kind {
            Some(kind) => entry.kind() == *kind,
            None => wanted.suits(&entry.what, entry.kind()) >= LEAST,
        });
        let total: i64 = entries.iter().map(|entry| entry.pence).sum();
        let month: i64 = entries.iter().filter(|entry| (entry.date.year(), entry.date.month()) == (today().year(), today().month())).map(|entry| entry.pence).sum();
        let about = &looking.about;
        let said = if entries.is_empty() {
            format!("You have not written down any spending on {about} in the last year.")
        } else {
            format!("You have written down {} on {about} in the last year, in {}, with {} of it this month. I can only count what was entered in My Money.", pounds(total), devices::files(entries.len(), "entry", "entries"), if month == 0 { "none".into() } else { pounds(month) })
        };
        let lines: Vec<Line> = entries.iter().map(|entry| Line { title: format!("{}, {}", entry.what, pounds(entry.pence)), about: entry.date.format("%A %-d %B %Y").to_string() }).collect();
        self.chat.show(if lines.is_empty() { Shown::Nothing } else { Shown::Lines { title: "From My Money".into(), lines, page: Page::Money } });
        self.put_away_private();
        match looking.call {
            Some(call) => self.told(call, &said, ctx),
            None => self.say(said),
        }
    }

    /// Asks each mailbox once it is open, and shows what comes back.
    pub fn chat_work(&mut self, ctx: &Context) {
        if !self.is_looking(Private::Email) || !self.email.is_open() {
            return;
        }
        let Some(looking) = &mut self.chat.looking else { return };
        if !looking.asked {
            looking.asked = true;
            // The mailbox only finds the same word, so what means the same is found here.
            let mut wanted = Wanted::new(&looking.about);
            let listed = self.email.boxes.iter().filter_map(|mailbox| mailbox.list.as_ref()).flat_map(|list| &list.glances);
            looking.near = listed.filter(|glance| wanted.suits(&glance.subject, glance.from.shown()) >= LEAST).map(email_line).collect();
            // The word that says most, because every word has to be in the email.
            let word = telling(&looking.about).into_iter().max_by(|a, b| meaning::weight(a).total_cmp(&meaning::weight(b))).unwrap_or_else(|| looking.about.clone());
            self.email.shown = None;
            self.email.search = word;
            return self.search_email();
        }
        self.vault_used = std::time::Instant::now();
        let waiting = |mailbox: &crate::email::Mailbox| mailbox.trouble.is_none() && !mailbox.list.as_ref().is_some_and(|list| list.search.is_some() && !list.remembered);
        if self.email.boxes.iter().any(waiting) {
            return ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let mut found: Vec<(i64, Line)> = self.email.boxes.iter().filter_map(|mailbox| mailbox.list.as_ref()).flat_map(|list| &list.glances).map(email_line).collect();
        for near in std::mem::take(&mut looking.near) {
            if !found.iter().any(|(date, line)| *date == near.0 && line.title == near.1.title) {
                found.push(near);
            }
        }
        found.sort_by_key(|(date, _)| std::cmp::Reverse(*date));
        self.found_in_email(found.into_iter().map(|(_, line)| line).take(12).collect(), ctx);
    }

    fn found_in_email(&mut self, lines: Vec<Line>, ctx: &Context) {
        let trouble = self.email.boxes.iter().any(|mailbox| mailbox.trouble.is_some());
        let none = self.email.accounts().is_empty();
        let Some(looking) = self.chat.looking.take() else { return };
        let said = match lines.first() {
            _ if none => "You have not added an email address yet. You can do that in Email.".to_owned(),
            None if trouble => "I could not reach your email just now. Please try again in a little while.".into(),
            None => format!("I could not find an email about {} in your inbox.", looking.about),
            Some(line) => format!("I found {}. The newest is “{}”. {}.", devices::files(lines.len(), "email", "emails"), line.title, line.about),
        };
        let for_ai = lines.iter().take(8).map(|line| format!("{}. {}", line.title, line.about)).collect::<Vec<_>>().join("\n");
        self.chat.show(if lines.is_empty() { Shown::Nothing } else { Shown::Lines { title: "From your email".into(), lines, page: Page::Email } });
        self.put_away_private();
        match looking.call {
            Some(call) => self.told(call, if for_ai.is_empty() { &said } else { &for_ai }, ctx),
            None => self.say(said),
        }
    }

    /// Locked again as soon as the question has been answered.
    fn put_away_private(&mut self) {
        self.close_email();
        if self.vault.has_pin() {
            self.vault.lock();
        }
    }
}

fn telling_latest(question: &str) -> bool {
    meaning::words(question).any(|word| matches!(word.as_str(), "latest" | "last" | "newest" | "recent"))
}
