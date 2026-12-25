use crate::{
    app::{App, Dialog},
    layout::{self, Kind, Tile},
    sheets::Sheet,
    theme::Look,
    widgets::{self, Icon, Style},
};
use chrono::{Datelike, Months, NaiveDate};
use companion_core::{
    browse::host,
    intent::today,
    money::{BANKS, Bank, Bill, Direction, Entry, Every, INCOME, KINDS, KindTotal, kind_of, parse_amount, pounds},
    safety,
};
use eframe::egui::{self, Align, Color32, Context, Frame, Layout, Margin, Rect, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Section {
    #[default]
    Month,
    Bills,
    Budget,
    Savings,
    Before,
}

#[derive(Default, Clone, PartialEq, Eq)]
enum Form {
    #[default]
    None,
    Entry {
        /// An entry being put right, rather than a new one.
        old: Option<u64>,
        received: bool,
    },
    Bill {
        id: u64,
        received: bool,
    },
    Budget,
    Limit(String),
    Pot,
    Save {
        id: u64,
        out: bool,
    },
    /// Choosing which banks are listed.
    Banks,
    /// Opening one of them.
    Bank,
}

#[derive(Default)]
pub struct MoneyForm {
    pub section: Section,
    form: Form,
    /// The pop-up for it has been opened.
    shown: bool,
    what: String,
    amount: String,
    date: String,
    kind: Option<String>,
    every: Option<Every>,
    by_itself: bool,
    /// Months back from this one.
    back: u32,
    /// Everything written down this month, and not only the newest.
    all: bool,
    bank_name: String,
    bank_address: String,
}

impl MoneyForm {
    pub fn clear(&mut self) {
        *self = Self { section: self.section, back: self.back, all: self.all, ..Self::default() };
    }

    fn open(&mut self, form: Form) {
        self.clear();
        self.form = form;
    }
}

/// How the budget and the bank's website share the page.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Share {
    #[default]
    Both,
    Budget,
    Bank,
}

/// Reads "3", "3 January", "3/1" or "03/01/2027". The year is the nearest one.
fn parse_date(text: &str, today: NaiveDate, ahead: bool) -> Option<NaiveDate> {
    let text = text.trim().to_lowercase();
    match text.as_str() {
        "" | "today" => return Some(today),
        "yesterday" => return today.pred_opt(),
        "tomorrow" => return today.succ_opt(),
        _ => {}
    }
    const NAMES: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let parts: Vec<&str> = text.split([' ', '/', '-', '.', ',']).filter(|part| !part.is_empty()).collect();
    let day: u32 = parts.first()?.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse().ok()?;
    let month = match parts.get(1) {
        Some(part) => Some(part.parse().ok().or_else(|| NAMES.iter().position(|name| part.starts_with(name)).map(|at| at as u32 + 1))?),
        None => None,
    };
    if let Some(year) = parts.get(2) {
        let year: i32 = year.parse().ok()?;
        return NaiveDate::from_ymd_opt(if year < 100 { 2000 + year } else { year }, month?, day);
    }
    let near = |date: NaiveDate| if ahead { date >= today } else { date <= today };
    match month {
        Some(month) => [0, 1, -1].into_iter().filter_map(|add| NaiveDate::from_ymd_opt(today.year() + add, month, day)).find(|date| near(*date)),
        None => {
            let step = |add: u32| if ahead { today.with_day(1)? + Months::new(add) } else { today.with_day(1)? - Months::new(add) }.with_day(day);
            (0..3).filter_map(step).find(|date| near(*date))
        }
    }
}

fn bar(ui: &mut Ui, look: &Look, part: f32, over: bool, words: &str) {
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, words));
    let filled = Rect::from_min_size(area.min, vec2(area.width() * part.clamp(0.0, 1.0), area.height()));
    ui.painter().rect_filled(filled, 6.0, if over { look.danger_words } else { look.accent });
    ui.painter().rect_stroke(area, 6.0, Stroke::new(1.5, look.ink_soft), StrokeKind::Inside);
}

/// What one kind of thing has used this month, bills still to come included.
fn used_in_words(kind: &KindTotal) -> String {
    let used = pounds(kind.used());
    match kind.limit {
        Some(limit) => format!("{used} of {}", pounds(limit)),
        None if kind.to_come == 0 => format!("{used} spent"),
        None if kind.spent == 0 => format!("{used} to come"),
        None => format!("{used} with bills"),
    }
}

/// A name at one end and an amount at the other.
fn kind_and_amount(ui: &mut Ui, look: &Look, kind: &str, amount: &str) {
    let amount = ui.painter().layout_no_wrap(amount.to_owned(), look.text(18.0), look.ink);
    let mut job = egui::text::LayoutJob::simple_singleline(kind.to_owned(), look.bold(18.0), look.ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((ui.available_width() - amount.size().x - 12.0).max(20.0));
    let kind = ui.painter().layout_job(job);
    // The bar beneath says both to a screen reader.
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), kind.size().y), Sense::hover());
    ui.painter().galley(pos2(rect.right() - amount.size().x, rect.top()), amount, look.ink);
    ui.painter().galley(rect.min, kind, look.ink);
}

/// A row of choices where one is on, in a panel.
pub fn pick(ui: &mut Ui, look: &Look, label: &str, choices: &[(&str, bool)]) -> Option<usize> {
    widgets::ink(ui, look, label, 18.0, true);
    widgets::segments(ui, look, Role::RadioButton, choices)
}

impl App {
    /// The budget, and beside it the bank's own website if one is open. Nothing
    /// passes between the two.
    pub fn money_page(&mut self, ui: &mut Ui) {
        if !self.money_is_open() {
            return self.locked_page(ui, "My Money");
        }
        if self.offers_pin(ui, "My Money") {
            return;
        }
        let look = self.look;
        self.money_header(ui);
        const PARTS: [(&str, Section); 5] = [("This month", Section::Month), ("Regular payments", Section::Bills), ("Budget", Section::Budget), ("Savings", Section::Savings), ("Looking back", Section::Before)];
        let parts = PARTS.map(|(name, section)| (name, self.money.section == section));
        const BANK: &str = "Open my bank";
        let wide = if self.web.bank.is_none() { widgets::small_width(ui, &look, true, BANK) } else { 0.0 };
        let mut bank = false;
        let part = widgets::segments_beside(ui, &look, Role::Tab, &parts, wide, |ui| {
            bank = wide > 0.0 && widgets::small_with(ui, &look, Some(Icon::Lock), BANK, look.surface, look.ink).clicked();
        });
        if let Some(index) = part {
            self.show_money(PARTS[index].1);
        }
        if bank {
            self.money.open(Form::Bank);
        }
        if self.money.form != Form::None {
            // Beside the bank it stays on the page, so that the bank can be read
            // while typing. Otherwise it is a pop-up.
            if self.web.bank.is_some() {
                let title = self.money_form_title();
                widgets::subheading(ui, &look, &title);
                return self.money_form(ui);
            }
            if !std::mem::replace(&mut self.money.shown, true) {
                self.open_sheet(Sheet::Money);
            } else if self.sheets.is_empty() && matches!(self.money.form, Form::Bank | Form::Banks) {
                // Nothing was being typed.
                self.money.clear();
            } else if self.sheets.is_empty() {
                // Closed by mistake, perhaps. What was typed is still there.
                let mut answer = None;
                let text = format!("You had not finished: {}", self.money_form_title());
                widgets::banner(ui, &look, look.alert, look.on_alert, &text, &["Carry on", "Forget it"], |index| answer = Some(index));
                match answer {
                    Some(0) => self.open_sheet(Sheet::Money),
                    Some(_) => self.money.clear(),
                    None => {}
                }
            }
        }
        match self.money.section {
            Section::Month => self.this_month(ui),
            Section::Bills => self.bills(ui),
            Section::Budget => self.budget(ui),
            Section::Savings => self.savings(ui),
            Section::Before => self.looking_back(ui),
        }
    }

    /// Its name, and what can be written down in the part that is open.
    fn money_header(&mut self, ui: &mut Ui) {
        let look = self.look;
        let month = today().format("%B %Y").to_string();
        let buttons: &[(&str, Form)] = match self.money.section {
            Section::Month => &[("Add money received", Form::Entry { old: None, received: true }), ("Add money spent", Form::Entry { old: None, received: false })],
            Section::Bills => &[("Add regular income", Form::Bill { id: 0, received: true }), ("Add a regular bill", Form::Bill { id: 0, received: false })],
            Section::Budget if self.ledger.monthly_budget.is_some() => &[("Change my monthly budget", Form::Budget)],
            Section::Budget => &[("Set a monthly budget", Form::Budget)],
            Section::Savings => &[("Start saving for something", Form::Pot)],
            Section::Before => &[],
        };
        widgets::header(ui, &look, "My Money", &month, |ui| {
            self.undo_button(ui);
            for (index, (label, form)) in buttons.iter().enumerate() {
                let main = index + 1 == buttons.len();
                if widgets::button(ui, &look, main.then_some(Icon::Add), label, if main { Style::Main } else { Style::Plain }).clicked() {
                    self.money.open(form.clone());
                }
            }
        });
    }

    fn undo_button(&mut self, ui: &mut Ui) {
        let look = self.look;
        if self.ledger.can_undo() && widgets::button(ui, &look, None, "Undo", Style::Outline).clicked() {
            if let Some(text) = self.ledger.undo() {
                if self.money_changed() {
                    self.say(text);
                }
            }
        }
    }

    // ---- This month -------------------------------------------------------

    fn show_money(&mut self, section: Section) {
        self.money = MoneyForm { section, ..MoneyForm::default() };
        self.list_page = 0;
    }

    fn this_month(&mut self, ui: &mut Ui) {
        let look = self.look;
        let today = today();
        let entries: Vec<_> = self.ledger.in_month(today).into_iter().cloned().collect();
        if self.money.all && !entries.is_empty() {
            return self.whole_month(ui, "this month", &entries);
        }
        self.month_figures(ui, &entries);
        // Three across, or all under each other. Two and one looks like a mistake.
        let gap = ui.spacing().item_spacing.x;
        let across = ui.available_width() >= 3.0 * 270.0 * look.scale + 2.0 * gap;
        let tall = if across { layout::room_left(ui, 20.0).max(260.0) } else { 38.0 };
        let least = if across { 200.0 } else { ui.available_width() / look.scale };
        layout::beside(ui, &look, least, 3, |ui, index| {
            let bottom = ui.cursor().top() + tall - 18.0;
            widgets::panel(ui, &look, |ui| {
                ui.set_min_height((tall - 38.0).max(0.0));
                ui.spacing_mut().item_spacing.y = 6.0;
                match index {
                    0 => self.budget_panel(ui, bottom),
                    1 => self.bills_panel(ui, bottom),
                    _ => self.lately_panel(ui, bottom, &entries),
                }
            });
        });
    }

    /// Everything written down in a month, a page at a time.
    fn whole_month(&mut self, ui: &mut Ui, month: &str, entries: &[Entry]) {
        let look = self.look;
        if widgets::small_with(ui, &look, Some(Icon::Back), "Go back", look.surface, look.ink).clicked() {
            self.money.all = false;
        }
        widgets::subheading(ui, &look, &format!("Everything written down in {month}").replace("in this", "this"));
        self.entry_rows(ui, entries);
    }

    /// The month in four figures.
    fn month_figures(&self, ui: &mut Ui, entries: &[Entry]) {
        let today = today();
        let totals = self.ledger.totals(today);
        let coming = totals.to_come;
        let end = today.with_day(1).map_or(today, |first| first + Months::new(1));
        let count = |direction, one: &str| match entries.iter().filter(|entry| entry.direction == direction).count() {
            0 => "nothing yet".to_owned(),
            1 => format!("1 {one}"),
            many => format!("{many} {one}s"),
        };
        let free = totals.free().map(|free| {
            let name = if free >= 0 { "Free to spend" } else { "Over your budget" };
            let about = if coming > 0 { "after bills still to come" } else { "of this month's budget" };
            widgets::Figure { name, amount: pounds(free.abs()), about: about.into(), main: true }
        });
        let rest = [
            widgets::Figure { name: "Money in", amount: pounds(totals.money_in), about: count(Direction::In, "amount"), main: false },
            widgets::Figure { name: "Money out", amount: pounds(totals.money_out), about: count(Direction::Out, "payment"), main: false },
            widgets::Figure { name: "Bills to come", amount: pounds(coming), about: format!("until {}", (end - chrono::Days::new(1)).format("%-d %B")), main: false },
        ];
        let all: Vec<_> = free.into_iter().chain(rest).collect();
        widgets::figures(ui, &self.look, &all);
    }

    /// How much of the budget is left, and of the amount for each kind of thing.
    fn budget_panel(&mut self, ui: &mut Ui, bottom: f32) {
        let look = self.look;
        let totals = self.ledger.totals(today());
        widgets::title(ui, &look, "Budget");
        let (Some(budget), Some(free)) = (totals.budget, totals.free()) else {
            widgets::ink(ui, &look, "Set one, and I will tell you what is free to spend.", 18.0, false);
            if widgets::at_foot(ui, "budget", bottom, |ui| widgets::link(ui, &look, "Set a monthly budget").clicked()) {
                self.money.open(Form::Budget);
            }
            return;
        };
        let words = if free >= 0 { format!("{} free of {}", pounds(free), pounds(budget)) } else { format!("{} over your {}", pounds(-free), pounds(budget)) };
        widgets::ink(ui, &look, &words, 18.0, false);
        let mut kinds = totals.kinds.clone();
        // The ones with an amount set come first.
        kinds.sort_by_key(|kind| kind.limit.is_none());
        if self.ledger.limits.is_empty() {
            bar(ui, &look, totals.used() as f32 / budget.max(1) as f32, free < 0, &words);
        }
        let each = 18.0 * look.scale * 1.35 + 22.0 + 12.0 + 8.0;
        let room = ((bottom - ui.cursor().top() - 50.0) / each).floor().max(0.0) as usize;
        for kind in kinds.iter().take(room.max(3)) {
            ui.add_space(4.0);
            let amount = kind.over().map_or_else(|| used_in_words(kind), |over| format!("{} over", pounds(over)));
            kind_and_amount(ui, &look, &kind.kind, &amount);
            bar(ui, &look, kind.used() as f32 / kind.limit.unwrap_or(budget).max(1) as f32, kind.over().is_some(), &format!("{}: {amount}", kind.kind));
        }
        if widgets::at_foot(ui, "budget", bottom, |ui| widgets::link(ui, &look, "See my budget").clicked()) {
            self.show_money(Section::Budget);
        }
    }

    /// What is due, with the ones to be answered first.
    fn bills_panel(&mut self, ui: &mut Ui, bottom: f32) {
        let look = self.look;
        let today = today();
        let old = self.ledger.left_over(today).into_iter().map(|bill| (bill.next, bill.clone()));
        let coming = self.ledger.coming(today).into_iter().filter(|(date, bill)| bill.direction == Direction::Out || bill.is_asked(today) && *date == bill.next);
        let bills: Vec<(NaiveDate, Bill)> = old.chain(coming.map(|(date, bill)| (date, bill.clone()))).collect();
        widgets::title(ui, &look, "Bills to come");
        if bills.is_empty() {
            widgets::ink(ui, &look, "Nothing more is due this month.", 18.0, false);
        }
        let line = widgets::line_height(ui, &look) + 6.0;
        let mut room = (bottom - ui.cursor().top() - 50.0).max(3.0 * line);
        let mut act = None;
        let mut shown = 0;
        for (index, (date, bill)) in bills.iter().enumerate() {
            // One that is due several times is answered one time after another.
            let answers = bill.is_asked(today) && *date == bill.next;
            let need = if answers { line + 18.0 * look.scale * 1.35 + 28.0 } else { line };
            if index > 0 && room < need {
                break;
            }
            room -= need;
            shown = index + 1;
            let when = match (*date - today).num_days() {
                ..0 if (date.year(), date.month()) != (today.year(), today.month()) => date.format("Left from %-d %B").to_string(),
                ..0 => format!("Was due on {}", date.format("%-d %B")),
                0 => "Due today".to_owned(),
                1 => "Tomorrow".to_owned(),
                _ => date.format("%-d %B").to_string(),
            };
            let amount = format!("{}{}", pounds(bill.pence), if bill.direction == Direction::In { " in" } else { "" });
            widgets::line(ui, &look, &bill.what, &when, &amount, &format!("{}: {amount}. {when}", bill.what), false, !answers && index + 1 < bills.len());
            if !answers {
                continue;
            }
            ui.horizontal_wrapped(|ui| {
                let (word, long) = if bill.direction == Direction::In { ("Arrived", "It has arrived") } else { ("Paid", "It has been paid") };
                for (label, long, paid) in [(word, long, true), ("Not this time", "Not this time", false)] {
                    let (fill, ink) = look.accent_if(paid);
                    let shown = widgets::small(ui, &look, label, fill, ink);
                    ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(format!("{long}: {}", bill.what)));
                    if shown.clicked() {
                        act = Some((bill.clone(), paid));
                    }
                }
            });
        }
        // So that the list can be seen to come to the figure above.
        let rest: Vec<_> = bills[shown..].iter().filter(|(_, bill)| bill.direction == Direction::Out).collect();
        if !rest.is_empty() {
            widgets::ink(ui, &look, &format!("And {} more, {}", rest.len(), pounds(rest.iter().map(|(_, bill)| bill.pence).sum())), 18.0, false);
        }
        if widgets::at_foot(ui, "bills", bottom, |ui| widgets::link(ui, &look, "See regular payments").clicked()) {
            self.show_money(Section::Bills);
        }
        match act {
            Some((bill, true)) => self.bill_is_paid(&bill),
            Some((bill, false)) => self.bill_is_skipped(&bill),
            None => {}
        }
    }

    /// The newest things written down. Each can be pressed to put it right.
    fn lately_panel(&mut self, ui: &mut Ui, bottom: f32, entries: &[Entry]) {
        let look = self.look;
        widgets::title(ui, &look, "Written down lately");
        if entries.is_empty() {
            return widgets::ink(ui, &look, "Nothing is written down for this month yet.", 18.0, false);
        }
        let room = ((bottom - ui.cursor().top() - 50.0) / (widgets::line_height(ui, &look) + 6.0)).floor().max(0.0) as usize;
        let shown = room.max(3).min(entries.len());
        let mut open = None;
        for (index, entry) in entries.iter().take(shown).enumerate() {
            let when = match (today() - entry.date).num_days() {
                0 => "Today".to_owned(),
                1 => "Yesterday".to_owned(),
                _ => entry.date.format("%A %-d %B").to_string(),
            };
            let word = if entry.direction == Direction::In { "in" } else { "out" };
            let amount = format!("{}{}", pounds(entry.pence), if entry.direction == Direction::In { " in" } else { "" });
            let name = format!("{}: {} {word}. {when}. Change it", entry.what, pounds(entry.pence));
            if widgets::line(ui, &look, &entry.what, &when, &amount, &name, true, index + 1 < shown).clicked() {
                open = Some(entry.clone());
            }
        }
        let label = format!("See all {}", entries.len());
        if entries.len() > shown && widgets::at_foot(ui, "lately", bottom, |ui| widgets::link(ui, &look, &label).clicked()) {
            self.money.all = true;
            self.list_page = 0;
        }
        if let Some(entry) = open {
            self.change_entry(entry);
        }
    }

    fn entry_rows(&mut self, ui: &mut Ui, entries: &[Entry]) {
        let look = self.look;
        // As many as there is room for, and the rest on the next page.
        let columns = layout::columns(ui.available_width(), 280.0 * look.scale, ui.spacing().item_spacing.x, entries.len(), 4);
        let shown = columns * layout::rows_that_fit(ui, 48.0 * look.scale + 30.0, 2, 62.0);
        let start = self.list_page.min((entries.len() - 1) / shown) * shown;
        let these = &entries[start..(start + shown).min(entries.len())];
        let words: Vec<_> = these
            .iter()
            .map(|entry| {
                let word = if entry.direction == Direction::In { "in" } else { "out" };
                (format!("{} {word}: {}", pounds(entry.pence), entry.what), format!("{}, {}", entry.date.format("%a %-d %B"), entry.kind()))
            })
            .collect();
        let tiles: Vec<_> = these.iter().zip(&words).map(|(entry, (title, about))| Tile { icon: Some(if entry.direction == Direction::In { Icon::Money } else { Icon::Card }), title, about, kind: Kind::Open }).collect();
        let open = layout::tiles(ui, &look, 280.0, 4, &tiles).map(|index| these[index].clone());
        layout::page_turner(ui, &look, &mut self.list_page, entries.len().div_ceil(shown));
        if let Some(entry) = open {
            self.change_entry(entry);
        }
    }

    fn change_entry(&mut self, entry: Entry) {
        self.money.open(Form::Entry { old: Some(entry.id), received: entry.direction == Direction::In });
        self.money.kind = Some(entry.kind().to_owned());
        self.money.what = entry.what;
        self.money.amount = pounds(entry.pence).trim_start_matches('£').replace(',', "");
        self.money.date = entry.date.format("%-d %B %Y").to_string();
    }

    fn bill_is_paid(&mut self, bill: &Bill) {
        self.ledger.paid(bill.id);
        if self.money_changed() {
            self.say(format!("I have written down {} for “{}”.", pounds(bill.pence), bill.what));
        }
    }

    fn bill_is_skipped(&mut self, bill: &Bill) {
        self.ledger.skip(bill.id);
        if self.money_changed() {
            self.say(format!("I have left “{}” out this time.", bill.what));
        }
    }

    // ---- Regular payments -------------------------------------------------

    fn bills(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "Bills, direct debits and pensions. I remind you when each is due, and allow for it in what is left to spend.");
        let bills = self.ledger.bills.clone();
        if bills.is_empty() {
            return widgets::words(ui, &look, "None are written down yet.");
        }
        self.bill_rows(ui, &bills);
    }

    fn bill_rows(&mut self, ui: &mut Ui, bills: &[Bill]) {
        let look = self.look;
        let today = today();
        enum Do {
            Paid,
            Skip,
            Change,
            Remove,
        }
        let mut act = None;
        layout::beside(ui, &look, 300.0, bills.len(), |ui, index| {
            let bill = &bills[index];
            widgets::panel(ui, &look, |ui| {
                let word = if bill.direction == Direction::In { "in" } else { "out" };
                widgets::ink(ui, &look, &format!("{}: {} {word}", bill.what, pounds(bill.pence)), 22.0, true);
                let when = match (bill.next - today).num_days() {
                    ..0 => format!("was due on {}", bill.next.format("%-d %B")),
                    0 => "due today".to_owned(),
                    1 => "due tomorrow".to_owned(),
                    _ => format!("next on {}", bill.next.format("%A %-d %B")),
                };
                let itself = if bill.by_itself { ". Written down by itself" } else { "" };
                widgets::ink(ui, &look, &format!("{}, {when}{itself}", bill.every.name()), 18.0, false);
                ui.horizontal_wrapped(|ui| {
                    let paid = if bill.direction == Direction::In { "It has arrived" } else { "It has been paid" };
                    let mut press = |ui: &mut Ui, label: &str, what: Do| {
                        let style = matches!(what, Do::Paid);
                        let shown = widgets::small(ui, &look, label, look.accent_if(style).0, look.accent_if(style).1);
                        ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(format!("{label}: {}", bill.what)));
                        if shown.clicked() {
                            act = Some((what, bill.clone()));
                        }
                    };
                    press(ui, paid, Do::Paid);
                    press(ui, "Not this time", Do::Skip);
                    press(ui, "Change", Do::Change);
                    press(ui, "Remove", Do::Remove);
                });
            });
        });
        let Some((what, bill)) = act else { return };
        let said = match what {
            Do::Paid => return self.bill_is_paid(&bill),
            Do::Skip => return self.bill_is_skipped(&bill),
            Do::Remove => {
                self.ledger.remove_bill(bill.id);
                format!("I will not remind you about “{}” any more. Press Undo to put it back.", bill.what)
            }
            Do::Change => {
                self.money.open(Form::Bill { id: bill.id, received: bill.direction == Direction::In });
                self.money.what = bill.what;
                self.money.amount = pounds(bill.pence).trim_start_matches('£').replace(',', "");
                self.money.date = bill.next.format("%-d %B %Y").to_string();
                self.money.kind = Some(bill.kind);
                self.money.every = Some(bill.every);
                self.money.by_itself = bill.by_itself;
                return;
            }
        };
        if self.money_changed() {
            self.say(said);
        }
    }

    // ---- Budget -----------------------------------------------------------

    fn budget(&mut self, ui: &mut Ui) {
        let look = self.look;
        let today = today();
        let totals = self.ledger.totals(today);
        let (kinds, set) = (&totals.kinds, totals.set);
        let mut change = None;
        // Short, so that it stays on one line above the blocks.
        let after = if totals.to_come > 0 { " after bills" } else { "" };
        let mut words = match (totals.budget, totals.free()) {
            (Some(budget), Some(free)) if free >= 0 => format!("{} of your {} budget is free to spend{after}.", pounds(free), pounds(budget)),
            (Some(budget), Some(free)) => format!("You are {} over your {} budget{after}.", pounds(-free), pounds(budget)),
            _ => "You have not set a budget yet.".to_owned(),
        };
        words += &if set == 0 { " You can also set an amount for each kind of thing.".to_owned() } else { format!(" The amounts below come to {}.", pounds(set)) };
        widgets::words(ui, &look, &words);
        // The two are brought together by a press, and never without one.
        if set > totals.budget.unwrap_or(0) && widgets::small(ui, &look, &format!("Make my budget {}", pounds(set)), look.surface, look.ink).clicked() {
            self.ledger.set_budget(Some(set));
            if self.money_changed() {
                self.say(format!("Your budget is now {} a month.", pounds(set)));
            }
        }
        let others = KINDS.iter().filter(|kind| !kinds.iter().any(|known| known.kind == **kind)).map(|kind| KindTotal { kind: (*kind).to_owned(), spent: 0, to_come: 0, limit: None });
        let all: Vec<_> = kinds.iter().cloned().chain(others).collect();
        // As many as there is room for, and the rest on the next page.
        let columns = layout::columns(ui.available_width(), 215.0 * look.scale, ui.spacing().item_spacing.x, all.len(), 5);
        let shown = columns * layout::rows_that_fit(ui, 27.0 * look.scale * 3.0 + 84.0, 2, 62.0);
        let start = self.list_page.min((all.len() - 1) / shown) * shown;
        let these = &all[start..(start + shown).min(all.len())];
        layout::blocks(ui, &look, these.len(), 215.0, 5, |ui, index, width| {
            let KindTotal { kind, limit, .. } = &these[index];
            ui.vertical(|ui| {
                ui.set_width(width);
                Frame::new().fill(look.surface).stroke(look.edge()).corner_radius(13).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 7.0;
                    kind_and_amount(ui, &look, kind, "");
                    let (used, over) = (these[index].used(), these[index].over());
                    let words = over.map_or_else(|| used_in_words(&these[index]), |over| format!("{}, {} over", pounds(used), pounds(over)));
                    widgets::ink(ui, &look, &words, 18.0, false);
                    match limit {
                        Some(limit) => bar(ui, &look, used as f32 / (*limit).max(1) as f32, over.is_some(), &format!("{kind}: {words}")),
                        // Kept free, so every block is as tall as the others.
                        None => ui.add_space(29.0),
                    }
                    let shown = widgets::small(ui, &look, if limit.is_some() { "Change" } else { "Set an amount" }, look.surface, look.ink);
                    ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(format!("Set an amount for {kind}")));
                    if shown.clicked() {
                        change = Some(kind.clone());
                    }
                });
            });
        });
        layout::page_turner(ui, &look, &mut self.list_page, all.len().div_ceil(shown));
        if let Some(kind) = change {
            self.money.open(Form::Limit(kind));
        }
    }

    // ---- Savings ----------------------------------------------------------

    fn savings(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "Keep a note of what you are putting by, and what for. The money itself stays wherever you keep it, and this does not change your budget.");
        let pots = self.ledger.pots.clone();
        let mut act = None;
        layout::beside(ui, &look, 300.0, pots.len(), |ui, index| {
            let pot = &pots[index];
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, &pot.name, 24.0, true);
                let words = match pot.goal {
                    Some(goal) if pot.saved >= goal => format!("{} saved. You have reached your {}!", pounds(pot.saved), pounds(goal)),
                    Some(goal) => format!("{} saved, {} to go", pounds(pot.saved), pounds(goal - pot.saved)),
                    None => format!("{} saved", pounds(pot.saved)),
                };
                widgets::ink(ui, &look, &words, 20.0, false);
                if let Some(goal) = pot.goal {
                    bar(ui, &look, pot.saved as f32 / goal.max(1) as f32, false, &words);
                }
                ui.horizontal_wrapped(|ui| {
                    for (label, out) in [("Add to it", Some(false)), ("Take some out", Some(true)), ("Remove", None)] {
                        let shown = widgets::small(ui, &look, label, look.accent_if(out == Some(false)).0, look.accent_if(out == Some(false)).1);
                        ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(format!("{label}: {}", pot.name)));
                        if shown.clicked() {
                            act = Some((pot.clone(), out));
                        }
                    }
                });
            });
        });
        match act {
            Some((pot, Some(out))) => self.money.open(Form::Save { id: pot.id, out }),
            Some((pot, None)) => {
                self.ledger.remove_pot(pot.id);
                if self.money_changed() {
                    self.say(format!("I have taken “{}” off the list. Press Undo to put it back.", pot.name));
                }
            }
            None => {}
        }
    }

    // ---- Looking back -----------------------------------------------------

    fn looking_back(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let first = today().with_day(1).unwrap_or_else(today);
        let month = first - Months::new(self.money.back);
        let name = month.format("%B %Y").to_string();
        let months = self.ledger.months(first, 6);
        let mut chosen = None;
        let total = self.ledger.month(month);
        let entries: Vec<_> = self.ledger.in_month(month).into_iter().cloned().collect();
        if self.money.all && !entries.is_empty() {
            return self.whole_month(ui, &name, &entries);
        }
        let (mut back, mut print, mut all) = (None, false, false);
        let across = ui.available_width() >= 2.0 * 400.0 * look.scale;
        let tall = if across { layout::room_left(ui, 20.0).max(300.0) } else { 38.0 };
        layout::beside(ui, &look, 400.0, 2, |ui, side| {
            let bottom = ui.cursor().top() + tall - 18.0;
            if side == 1 {
                widgets::panel(ui, &look, |ui| {
                    ui.set_min_height((tall - 38.0).max(0.0));
                    ui.spacing_mut().item_spacing.y = 7.0;
                    widgets::ink(ui, &look, &name, 22.0, true);
                    let left = total.money_in - total.money_out;
                    let ending = if left >= 0 { format!("{} more came in than went out.", pounds(left)) } else { format!("{} more went out than came in.", pounds(-left)) };
                    widgets::ink(ui, &look, &format!("{} in, {} out. {ending}", pounds(total.money_in), pounds(total.money_out)), 20.0, true);
                    let each = 18.0 * look.scale * 1.35 + 22.0 + 14.0;
                    let room = ((bottom - ui.cursor().top() - 56.0) / each).floor().max(3.0) as usize;
                    for KindTotal { kind, spent, .. } in self.ledger.by_kind(month).iter().filter(|kind| kind.spent > 0).take(room) {
                        kind_and_amount(ui, &look, kind, &pounds(*spent));
                        bar(ui, &look, *spent as f32 / total.money_out.max(1) as f32, false, &format!("{kind}: {}", pounds(*spent)));
                    }
                    if !entries.is_empty() {
                        let label = if entries.len() == 1 { "See what was written down".to_owned() } else { format!("See all {} written down", entries.len()) };
                        all = widgets::at_foot(ui, "month", bottom, |ui| widgets::link(ui, &look, &label).clicked());
                    }
                });
                return;
            }
            widgets::panel(ui, &look, |ui| {
                ui.set_min_height((tall - 38.0).max(0.0));
                widgets::ink(ui, &look, "The last six months", 22.0, true);
                let most = months.iter().map(|(_, total)| total.money_in.max(total.money_out)).max().unwrap_or(0).max(1) as f32;
                let tall = 150.0;
                let line = 24.0 * look.scale;
                let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall + line + 8.0), Sense::hover());
                let wide = area.width() / months.len() as f32;
                for (index, (start, total)) in months.iter().enumerate() {
                    let left = area.left() + wide * index as f32;
                    let column = Rect::from_min_size(pos2(left, area.top()), vec2(wide, area.height())).shrink2(vec2(4.0, 0.0));
                    let shown = ui.interact(column, ui.scope_id().with(("month", index)), Sense::click());
                    let words = format!("{}: {} in, {} out", start.format("%B"), pounds(total.money_in), pounds(total.money_out));
                    shown.widget_info(|| WidgetInfo::selected(Role::Button, true, *start == month, &words));
                    if *start == month || shown.hovered() || shown.has_focus() {
                        ui.painter().rect_stroke(column, 8.0, Stroke::new(2.5, if *start == month { look.accent_words } else { look.accent_soft }), StrokeKind::Inside);
                    }
                    let floor = area.top() + tall;
                    let thick = (column.width() * 0.3).min(44.0);
                    // Outlined and filled, so that the two are not told apart by colour alone.
                    for (side, amount) in [(-1.0, total.money_in), (1.0, total.money_out)] {
                        let high = (tall - 14.0) * amount as f32 / most;
                        let middle = column.center().x + side * (thick / 2.0 + 2.0);
                        let block = Rect::from_min_max(pos2(middle - thick / 2.0, floor - high), pos2(middle + thick / 2.0, floor));
                        if side < 0.0 {
                            ui.painter().rect(block, 3.0, look.surface, Stroke::new(3.0, look.accent_words), StrokeKind::Inside);
                        } else {
                            ui.painter().rect_filled(block, 3.0, look.accent);
                        }
                    }
                    ui.painter().text(pos2(column.center().x, floor + 6.0), egui::Align2::CENTER_TOP, start.format("%b").to_string(), look.bold(17.0), look.ink);
                    if shown.on_hover_text(&words).clicked() {
                        chosen = Some(months.len() as u32 - 1 - index as u32);
                    }
                }
                widgets::ink(ui, &look, "Outlined is money in. Filled is money out. Press a month to see it.", 18.0, false);
                widgets::at_foot(ui, "months", bottom, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let press = |ui: &mut Ui, label: &str| widgets::small(ui, &look, label, look.surface, look.ink).clicked();
                        if press(ui, "Month before") {
                            back = Some(self.money.back + 1);
                        }
                        if self.money.back > 0 && press(ui, "Month after") {
                            back = Some(self.money.back - 1);
                        }
                        print = press(ui, &format!("Print {name}"));
                    });
                });
            });
        });
        if let Some(back) = chosen.or(back) {
            self.money.back = back;
        }
        if all {
            self.money.all = true;
            self.list_page = 0;
        }
        if print {
            let text = self.month_in_words(month);
            self.print_words(Icon::Money, "My Money", &format!("My money, {name}"), true, &text, &ctx);
        }
    }

    fn month_in_words(&self, month: NaiveDate) -> String {
        let total = self.ledger.month(month);
        let mut text = format!("Money in: {}\n\nMoney out: {}\n\n", pounds(total.money_in), pounds(total.money_out));
        for KindTotal { kind, spent, limit, .. } in self.ledger.by_kind(month) {
            let of = limit.map(|limit| format!(" of {}", pounds(limit))).unwrap_or_default();
            text += &format!("{kind}: {}{of}\n\n", pounds(spent));
        }
        for entry in self.ledger.in_month(month).into_iter().rev() {
            let word = if entry.direction == Direction::In { "in" } else { "out" };
            text += &format!("{}: {}, {} {word}\n\n", entry.date.format("%-d %B"), entry.what, pounds(entry.pence));
        }
        text
    }

    // ---- Writing things down ----------------------------------------------

    pub fn money_form_title(&self) -> String {
        match &self.money.form {

            Form::Entry { old: Some(_), .. } => "Put this right".to_owned(),
            Form::Entry { received: true, .. } => "Add money received".into(),
            Form::Entry { .. } => "Add money spent".into(),
            Form::Bill { id: 0, received: true } => "Add regular income".into(),
            Form::Bill { id: 0, .. } => "Add a regular bill".into(),
            Form::Bill { .. } => "Change this payment".into(),
            Form::Budget => "Set a monthly budget".into(),
            Form::Limit(kind) => format!("How much a month for {}?", kind.to_lowercase()),
            Form::Pot => "What are you saving for?".into(),
            Form::Bank => "Open my bank".into(),
            Form::Banks => "Which banks do you use?".into(),
            Form::Save { out: true, .. } => "Take some out".into(),
            _ => "Add to it".into(),
        }
    }

    pub fn money_form(&mut self, ui: &mut Ui) {
        let look = self.look;
        let form = self.money.form.clone();
        if form == Form::None {
            return self.sheets.retain(|sheet| *sheet != Sheet::Money);
        }
        if form == Form::Banks {
            return self.choose_banks(ui);
        }
        if form == Form::Bank {
            return self.open_a_bank(ui);
        }
        let today = today();
        let mut remove = false;
        widgets::panel(ui, &look, |ui| {
            let money = &mut self.money;
            let what = match &form {
                Form::Entry { received: true, .. } | Form::Bill { received: true, .. } => Some("Who was it from?"),
                Form::Entry { .. } | Form::Bill { .. } => Some("What was it for?"),
                Form::Pot => Some("Its name, such as Holiday"),
                _ => None,
            };
            let amount = if form == Form::Pot { "How much will you need? You can leave this empty." } else { "How much, in pounds?" };
            let bill = matches!(form, Form::Bill { .. });
            let date = matches!(form, Form::Entry { .. } | Form::Bill { .. }).then_some(if bill { "When is it next due?" } else { "When was it?" });
            let boxes: Vec<(&str, usize)> = [(what, 0), (Some(amount), 1), (date, 2)].into_iter().filter_map(|(label, which)| Some((label?, which))).collect();
            // Side by side, with the boxes level even when one label is longer.
            layout::beside(ui, &look, 240.0, boxes.len(), |ui, index| {
                let (label, which) = boxes[index];
                let text = [&mut money.what, &mut money.amount, &mut money.date].into_iter().nth(which);
                let width = ui.available_width() - 4.0;
                if let Some(text) = text {
                    if which == 0 { widgets::wording(ui, &look, label, text, width, false) } else { widgets::field(ui, &look, label, text, width, false) };
                }
            });
            if date.is_some() {
                let empty = if bill { "For the day, type something like 28, or 3 January." } else { "Leave the day empty for today, or type yesterday, 3, or 3 January." };
                let words = if money.date.trim().is_empty() { empty.to_owned() } else { parse_date(&money.date, today, bill).map_or("I can't read that date yet.".to_owned(), |date| date.format("That is %A %-d %B %Y.").to_string()) };
                widgets::ink(ui, &look, &words, 18.0, false);
            }
            if let Form::Entry { received, .. } | Form::Bill { received, .. } = form {
                let direction = if received { Direction::In } else { Direction::Out };
                let kinds: &[&str] = if received { &INCOME } else { &KINDS };
                let kind = money.kind.clone().unwrap_or_else(|| kind_of(&money.what, direction).to_owned());
                let list: Vec<_> = kinds.iter().map(|name| (*name, kind == *name)).collect();
                if let Some(index) = pick(ui, &look, "What kind of thing?", &list) {
                    money.kind = Some(kinds[index].to_owned());
                }
                if bill {
                    let every = money.every.unwrap_or(Every::Month);
                    if let Some(index) = pick(ui, &look, "How often?", &Every::ALL.map(|other| (other.name(), other == every))) {
                        money.every = Some(Every::ALL[index]);
                    }
                    let about = if received { "Good for a pension" } else { "Good for a direct debit. Otherwise I ask you each time" };
                    if widgets::choice(ui, &look, "Write it down by itself on the day", about, money.by_itself, false).clicked() {
                        money.by_itself = !money.by_itself;
                    }
                }
            }
            ui.horizontal_wrapped(|ui| {
                if widgets::button(ui, &look, Some(Icon::Money), "Save", Style::Main).clicked() {
                    self.save_money_form(&form);
                }
                if widgets::button(ui, &look, None, "Cancel", Style::Outline).clicked() {
                    self.money.clear();
                }
                let old = matches!(form, Form::Entry { old: Some(_), .. });
                remove = old && widgets::button(ui, &look, None, "Remove it", Style::Outline).clicked();
                if let Form::Limit(kind) = &form {
                    if self.ledger.limits.contains_key(kind) && widgets::button(ui, &look, None, "No amount", Style::Outline).clicked() {
                        self.ledger.set_limit(kind, None);
                        self.money.clear();
                        self.money_changed();
                    }
                }
            });
        });
        if let (true, Form::Entry { old: Some(id), .. }) = (remove, form) {
            self.dialog = Some(Dialog::RemoveEntry { id, what: self.money.what.clone() });
        }
    }

    fn save_money_form(&mut self, form: &Form) {
        let today = today();
        let amount = parse_amount(&self.money.amount);
        let what = self.money.what.trim().to_owned();
        let empty_goal = *form == Form::Pot && self.money.amount.trim().is_empty();
        if amount.is_none() && !empty_goal {
            return self.say("I could not read that amount. Please type it like 12.50");
        }
        let pence = amount.unwrap_or_default();
        let named = matches!(form, Form::Entry { .. } | Form::Bill { .. } | Form::Pot);
        if named && what.is_empty() {
            return self.say("Please type what it was for.");
        }
        let said = match form {
            Form::Budget => {
                self.ledger.set_budget(Some(pence));
                format!("Your budget is now {} a month.", pounds(pence))
            }
            Form::Limit(kind) => {
                self.ledger.set_limit(kind, Some(pence));
                format!("I will watch for {} a month on {}.", pounds(pence), kind.to_lowercase())
            }
            Form::Entry { old, received } => {
                let Some(date) = parse_date(&self.money.date, today, false) else {
                    return self.say("I could not read that date. Please type it like 3 January.");
                };
                let direction = if *received { Direction::In } else { Direction::Out };
                let kind = self.money.kind.clone().unwrap_or_else(|| kind_of(&what, direction).to_owned());
                match old {
                    Some(id) => {
                        self.ledger.change(Entry { id: *id, date, what: what.clone(), pence, direction, kind });
                        format!("“{what}” has been put right.")
                    }
                    None => {
                        self.ledger.add_kind(date, &what, pence, direction, &kind);
                        format!("I have written down {} for “{what}”.", pounds(pence))
                    }
                }
            }
            Form::Bill { id, received } => {
                let Some(next) = parse_date(&self.money.date, today, true) else {
                    return self.say("I could not read that date. Please type it like 3 January.");
                };
                let direction = if *received { Direction::In } else { Direction::Out };
                let kind = self.money.kind.clone().unwrap_or_else(|| kind_of(&what, direction).to_owned());
                let every = self.money.every.unwrap_or(Every::Month);
                self.ledger.keep_bill(Bill { id: *id, what: what.clone(), pence, direction, kind, every, next, day: next.day(), by_itself: self.money.by_itself });
                self.ledger.catch_up(today);
                format!("I will remember “{what}”, {}.", every.name().to_lowercase())
            }
            Form::Pot => {
                self.ledger.keep_pot(&what, amount);
                format!("You can now add money to “{what}”.")
            }
            Form::Save { id, out } => {
                if !self.ledger.save_in(*id, if *out { -pence } else { pence }) {
                    return self.say("There is not that much in it.");
                }
                let saved = self.ledger.pots.iter().find(|pot| pot.id == *id).map_or(0, |pot| pot.saved);
                format!("There is now {} in it.", pounds(saved))
            }
            Form::None | Form::Banks | Form::Bank => return,
        };
        self.money.clear();
        if self.money_changed() {
            self.say(said);
        }
    }

    // ---- The bank's own website -------------------------------------------

    fn banks(&self) -> Vec<Bank> {
        let bank = |(name, address): &(&str, &str)| Bank { name: (*name).to_owned(), address: (*address).to_owned() };
        self.ledger.banks.clone().unwrap_or_else(|| BANKS[..4].iter().map(bank).collect())
    }

    /// The user's banks, each a press away.
    fn open_a_bank(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::words(ui, &look, "Each opens the bank's own website, right here beside your budget. I can't see what you type there.");
        let banks = self.banks();
        let tiles: Vec<_> = banks.iter().map(|bank| Tile { icon: Some(Icon::Lock), title: &bank.name, about: host(&bank.address).unwrap_or_default(), kind: Kind::Action("Open") }).collect();
        let open = layout::tiles(ui, &look, 220.0, 4, &tiles);
        if widgets::button(ui, &look, None, "Choose my banks", Style::Outline).clicked() {
            self.money.form = Form::Banks;
        }
        if let Some(index) = open {
            self.money.clear();
            self.open_bank(&banks[index], &ctx);
        }
    }

    fn open_bank(&mut self, bank: &Bank, ctx: &Context) {
        if self.web.open_bank(&bank.name, &bank.address, ctx) {
            self.say(format!("This is {}'s own website. Press Log on, on their page. I can't see what you type there.", bank.name));
        } else {
            self.visit(&bank.address, ctx);
        }
    }

    fn choose_banks(&mut self, ui: &mut Ui) {
        let look = self.look;
        let mut banks = self.banks();
        widgets::words(ui, &look, "Each opens the bank's own website, right here beside your budget.");
        let known = BANKS.iter().map(|(name, address)| Bank { name: (*name).into(), address: (*address).into() });
        let added = banks.iter().filter(|bank| !BANKS.iter().any(|(_, address)| *address == bank.address)).cloned();
        let all: Vec<Bank> = known.chain(added).collect();
        let tiles: Vec<_> = all.iter().map(|bank| Tile { icon: None, title: &bank.name, about: host(&bank.address).unwrap_or_default(), kind: Kind::Switch(banks.iter().any(|on| on.address == bank.address)) }).collect();
        if let Some(index) = layout::tiles(ui, &look, 180.0, 5, &tiles) {
            let bank = &all[index];
            if banks.iter().any(|on| on.address == bank.address) {
                banks.retain(|on| on.address != bank.address);
            } else {
                banks.push(bank.clone());
            }
            self.ledger.banks = Some(banks);
            if self.money_changed() {
                self.say("Your banks are changed.");
            }
        }
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "I have finished", Style::Main).clicked() {
                self.money.clear();
            }
            if widgets::button(ui, &look, None, "A bank that is not here", Style::Outline).clicked() {
                self.open_sheet(Sheet::AddBank);
            }
        });
    }

    pub fn add_bank(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "Copy the web address from your bank card or a paper statement. Never from an email or a text message.");
        let width = ui.available_width() - 4.0;
        widgets::field(ui, &look, "The bank's name", &mut self.money.bank_name, width, true);
        widgets::field(ui, &look, "Its web address, such as www.example.co.uk", &mut self.money.bank_address, width, true);
        if widgets::button(ui, &look, None, "Add this bank", Style::Main).clicked() {
            let typed = self.money.bank_address.trim().to_lowercase();
            let typed = typed.split_once("://").map_or(typed.as_str(), |(_, rest)| rest).trim_end_matches('/').to_owned();
            let address = format!("https://{typed}/");
            let site = host(&address).unwrap_or_default().to_owned();
            let name = self.money.bank_name.trim().to_owned();
            if name.is_empty() || !site.contains('.') || site.contains(char::is_whitespace) || site.contains('@') {
                self.say("Please type the bank's name, and an address like www.example.co.uk.");
            } else if let Some(why) = safety::site_warning(&site) {
                self.say(format!("I have not added that. {why}"));
            } else {
                let said = format!("I have added {name}.");
                let mut banks = self.banks();
                banks.push(Bank { name, address });
                self.ledger.banks = Some(banks);
                self.money.bank_name.clear();
                self.money.bank_address.clear();
                self.sheets.pop();
                if self.money_changed() {
                    self.say(said);
                }
            }
        }
    }

    /// The bank's side of the page.
    pub fn bank_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(bank) = &self.web.bank else { return };
        let (name, share) = (bank.name.clone(), bank.share);
        let page = self.web.page().cloned();
        let mut close = false;
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        ui.horizontal_wrapped(|ui| {
            ui.set_row_height(18.0 * look.scale + 20.0);
            ui.label(RichText::new(&name).font(look.bold(20.0)).color(look.on_dark));
            if let Some(page) = &page {
                use companion_core::browse::Command;
                for (label, on, command) in [("Back", page.back, Command::Back { tab: page.tab }), ("Reload", true, Command::Reload { tab: page.tab })] {
                    ui.add_enabled_ui(on, |ui| {
                        if widgets::small(ui, &look, label, look.surface, look.ink).clicked() {
                            self.web.tell(&command);
                        }
                    });
                }
                for (sign, label, larger) in [("−", "Make the page smaller", 1.0 / 1.15), ("+", "Make the page larger", 1.15)] {
                    let shown = widgets::small(ui, &look, sign, look.navigation, look.on_dark);
                    shown.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
                    if shown.clicked() {
                        self.settings.web_size = (self.settings.web_size * larger).clamp(0.5, 3.0);
                        self.settings_changed(&ctx);
                    }
                }
            }
            for (label, other) in [("Side by side", Share::Both), ("Only the bank", Share::Bank), ("Only my budget", Share::Budget)] {
                if other != share && widgets::small(ui, &look, label, look.navigation, look.on_dark).clicked() {
                    if let Some(bank) = &mut self.web.bank {
                        bank.share = other;
                    }
                }
            }
            close = widgets::small(ui, &look, "Close the bank", look.danger, Color32::WHITE).clicked();
        });
        if close {
            self.web.close_bank();
            return self.say("The bank is closed. If you did not press Log off on their page first, they will do it for you after a few minutes.");
        }
        let Some(page) = page else { return };
        let site = host(&page.address).unwrap_or_default();
        ui.label(RichText::new(format!("You are at: {site}")).font(look.text(17.0)).color(look.on_dark_soft));
        if let Some(stopped) = &page.stopped {
            return self.stopped_page(ui, stopped.clone(), &ctx);
        }
        self.banners(ui, &ctx);
        let space = ui.available_rect_before_wrap();
        self.web_view(ui, page.tab, space);
        ui.allocate_rect(space, Sense::hover());
    }

    /// Both sides at once. The budget scrolls by itself.
    pub fn money_beside_bank(&mut self, ui: &mut Ui) {
        let share = self.web.bank.as_ref().map(|bank| bank.share).unwrap_or_default();
        let budget = |app: &mut Self, ui: &mut Ui| {
            let height = ui.available_height();
            egui::ScrollArea::vertical().id_salt("budget beside bank").auto_shrink(false).show(ui, |ui| {
                layout::page_starts(ui, height);
                ui.set_width(ui.available_width() - 20.0);
                app.money_page(ui);
                ui.add_space(16.0);
            });
        };
        let whole = ui.available_rect_before_wrap();
        let side = |ui: &mut Ui, area: Rect, add: &mut dyn FnMut(&mut Ui)| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)), |ui| {
                ui.set_clip_rect(area.intersect(ui.clip_rect()));
                add(ui);
            });
        };
        match share {
            Share::Bank => self.bank_page(ui),
            Share::Budget => {
                // The way back to the bank stays in the same place.
                let look = self.look;
                if widgets::small(ui, &look, "Show the bank again", look.accent, look.on_accent).clicked() {
                    if let Some(bank) = &mut self.web.bank {
                        bank.share = Share::Both;
                    }
                }
                budget(self, ui);
            }
            Share::Both => {
                let middle = whole.left() + whole.width() * 0.42;
                let left = Rect::from_min_max(whole.min, pos2(middle - 8.0, whole.bottom()));
                let right = Rect::from_min_max(pos2(middle + 8.0, whole.top()), whole.max);
                side(ui, left, &mut |ui| budget(self, ui));
                ui.painter().vline(middle, whole.y_range(), Stroke::new(2.0, self.look.accent_soft));
                side(ui, right, &mut |ui| self.bank_page(ui));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_read_the_way_people_write_them() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d);
        let today = day(2026, 12, 24).unwrap();
        for (text, ahead, expected) in [
            ("", false, day(2026, 12, 24)),
            ("Yesterday", false, day(2026, 12, 23)),
            ("3", false, day(2026, 12, 3)),
            ("28", false, day(2026, 11, 28)),
            ("28", true, day(2026, 12, 28)),
            ("3", true, day(2027, 1, 3)),
            ("31", true, day(2026, 12, 31)),
            ("3rd January", true, day(2027, 1, 3)),
            ("3 January", false, day(2026, 1, 3)),
            ("3/1/27", true, day(2027, 1, 3)),
            ("31 February", true, None),
            ("soon", true, None),
        ] {
            assert_eq!(parse_date(text, today, ahead), expected, "{text} {ahead}");
        }
    }
}
