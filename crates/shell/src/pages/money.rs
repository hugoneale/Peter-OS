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
    money::{BANKS, Bank, Bill, Direction, Entry, Every, INCOME, KINDS, kind_of, parse_amount, pounds},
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
    Banks,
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
    bank_name: String,
    bank_address: String,
}

impl MoneyForm {
    pub fn clear(&mut self) {
        *self = Self { section: self.section, back: self.back, ..Self::default() };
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
    ui.painter().rect_filled(filled, 6.0, if over { look.danger } else { look.good });
    ui.painter().rect_stroke(area, 6.0, Stroke::new(1.5, look.ink_soft), StrokeKind::Inside);
}

/// A row of choices where one is on, in a panel.
pub fn pick(ui: &mut Ui, look: &Look, label: &str, choices: &[(&str, bool)]) -> Option<usize> {
    let mut picked = None;
    widgets::ink(ui, look, label, 18.0, true);
    ui.horizontal_wrapped(|ui| {
        for (index, (name, on)) in choices.iter().enumerate() {
            let words = if *on { format!("• {name}") } else { (*name).to_owned() };
            let shown = widgets::small(ui, look, &words, if *on { look.accent } else { look.surface }, look.ink);
            shown.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, *on, *name));
            if shown.clicked() {
                picked = Some(index);
            }
        }
    });
    picked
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
        widgets::heading(ui, &look, "My Money");
        if self.web.bank.is_none() {
            self.bank_row(ui);
        }
        ui.horizontal_wrapped(|ui| {
            for (name, section) in [
                ("This month", Section::Month),
                ("Regular payments", Section::Bills),
                ("Budget", Section::Budget),
                ("Savings", Section::Savings),
                ("Looking back", Section::Before),
            ] {
                let here = self.money.section == section;
                let words = if here { format!("• {name}") } else { name.to_owned() };
                let shown = widgets::small(ui, &look, &words, if here { look.surface } else { look.navigation }, if here { look.ink } else { look.on_dark });
                shown.widget_info(|| WidgetInfo::selected(Role::Tab, true, here, name));
                if shown.clicked() {
                    self.money = MoneyForm { section, ..MoneyForm::default() };
                    self.list_page = 0;
                }
            }
        });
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
            } else if self.sheets.is_empty() {
                // Closed by mistake, perhaps. What was typed is still there.
                let mut answer = None;
                let text = format!("You had not finished: {}", self.money_form_title());
                widgets::banner(ui, &look, look.warning, look.ink, &text, &["Carry on", "Forget it"], |index| answer = Some(index));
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

    fn this_month(&mut self, ui: &mut Ui) {
        let look = self.look;
        let today = today();
        let month = self.ledger.month(today);
        let coming = self.ledger.still_to_come(today);
        widgets::panel(ui, &look, |ui| {
            ui.columns(2, |side| {
                widgets::ink(&mut side[0], &look, "Money in", 20.0, false);
                widgets::ink(&mut side[0], &look, &pounds(month.money_in), 34.0, true);
                widgets::ink(&mut side[1], &look, "Money out", 20.0, false);
                widgets::ink(&mut side[1], &look, &pounds(month.money_out), 34.0, true);
            });
            if let Some(budget) = self.ledger.monthly_budget {
                let left = budget - month.money_out;
                let text = if left >= 0 { format!("{} left of your {} budget", pounds(left), pounds(budget)) } else { format!("{} over your {} budget", pounds(-left), pounds(budget)) };
                widgets::ink(ui, &look, &text, 20.0, true);
                bar(ui, &look, month.money_out as f32 / budget.max(1) as f32, left < 0, &text);
                if coming.money_out > 0 {
                    let free = self.ledger.left_to_spend(today).unwrap_or_default();
                    let text = if free >= 0 { format!("{} of that is for bills still to come, so {} is free to spend.", pounds(coming.money_out), pounds(free)) } else { format!("{} of bills are still to come, which is {} more than your budget.", pounds(coming.money_out), pounds(-free)) };
                    widgets::ink(ui, &look, &text, 20.0, false);
                }
            } else if coming.money_out > 0 {
                widgets::ink(ui, &look, &format!("{} of bills are still to come this month.", pounds(coming.money_out)), 20.0, false);
            }
        });
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Add money spent", Style::Main).clicked() {
                self.money.open(Form::Entry { old: None, received: false });
            }
            if widgets::button(ui, &look, None, "Add money received", Style::Plain).clicked() {
                self.money.open(Form::Entry { old: None, received: true });
            }
            self.undo_button(ui);
        });
        let due: Vec<Bill> = self.ledger.bills.iter().filter(|bill| !bill.by_itself && bill.next <= today).cloned().collect();
        if !due.is_empty() {
            widgets::subheading(ui, &look, "Has this been paid?");
            self.bill_rows(ui, &due, true);
        }
        let entries: Vec<_> = self.ledger.in_month(today).into_iter().cloned().collect();
        if entries.is_empty() {
            return widgets::words(ui, &look, "Nothing is written down for this month yet.");
        }
        widgets::subheading(ui, &look, "Written down this month");
        self.entry_rows(ui, &entries);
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
            self.money.open(Form::Entry { old: Some(entry.id), received: entry.direction == Direction::In });
            self.money.kind = Some(entry.kind().to_owned());
            self.money.what = entry.what;
            self.money.amount = pounds(entry.pence).trim_start_matches('£').replace(',', "");
            self.money.date = entry.date.format("%-d %B %Y").to_string();
        }
    }

    // ---- Regular payments -------------------------------------------------

    fn bills(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "Bills, direct debits and pensions. I remind you when each is due, and allow for it in what is left to spend.");
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Add a regular bill", Style::Main).clicked() {
                self.money.open(Form::Bill { id: 0, received: false });
            }
            if widgets::button(ui, &look, None, "Add regular income", Style::Plain).clicked() {
                self.money.open(Form::Bill { id: 0, received: true });
            }
            self.undo_button(ui);
        });
        let bills = self.ledger.bills.clone();
        if bills.is_empty() {
            return widgets::words(ui, &look, "None are written down yet.");
        }
        self.bill_rows(ui, &bills, false);
    }

    fn bill_rows(&mut self, ui: &mut Ui, bills: &[Bill], only_due: bool) {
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
                        let shown = widgets::small(ui, &look, label, if style { look.accent } else { look.surface }, look.ink);
                        ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(format!("{label}: {}", bill.what)));
                        if shown.clicked() {
                            act = Some((what, bill.clone()));
                        }
                    };
                    press(ui, paid, Do::Paid);
                    press(ui, "Not this time", Do::Skip);
                    if !only_due {
                        press(ui, "Change", Do::Change);
                        press(ui, "Remove", Do::Remove);
                    }
                });
            });
        });
        let Some((what, bill)) = act else { return };
        let said = match what {
            Do::Paid => {
                self.ledger.paid(bill.id);
                format!("I have written down {} for “{}”.", pounds(bill.pence), bill.what)
            }
            Do::Skip => {
                self.ledger.skip(bill.id);
                format!("I have left “{}” out this time.", bill.what)
            }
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
        let budget = self.ledger.monthly_budget;
        ui.horizontal_wrapped(|ui| {
            let label = if budget.is_some() { "Change my monthly budget" } else { "Set a monthly budget" };
            if widgets::button(ui, &look, None, label, Style::Main).clicked() {
                self.money.open(Form::Budget);
            }
            self.undo_button(ui);
        });
        let kinds = self.ledger.by_kind(today);
        let mut change = None;
        widgets::panel(ui, &look, |ui| {
            match budget {
                Some(budget) => widgets::ink(ui, &look, &format!("Your budget is {} a month", pounds(budget)), 24.0, true),
                None => widgets::ink(ui, &look, "You have not set a budget yet", 24.0, true),
            }
            let set: i64 = self.ledger.limits.values().sum();
            if let Some(budget) = budget.filter(|_| set > 0) {
                let words = if set > budget { format!("The amounts below come to {}, which is {} more than that.", pounds(set), pounds(set - budget)) } else { format!("The amounts below come to {}.", pounds(set)) };
                widgets::ink(ui, &look, &words, 20.0, false);
            }
            widgets::ink(ui, &look, "You can also set an amount for each kind of thing. This is how much you have spent so far this month.", 18.0, false);
        });
        let others = KINDS.iter().filter(|kind| !kinds.iter().any(|(name, _, _)| name == *kind)).map(|kind| ((*kind).to_owned(), 0, None));
        let all: Vec<_> = kinds.iter().cloned().chain(others).collect();
        layout::blocks(ui, &look, all.len(), 215.0, 5, |ui, index, width| {
            let (kind, spent, limit) = &all[index];
            ui.vertical(|ui| {
                ui.set_width(width);
                Frame::new().fill(look.surface).stroke(Stroke::new(look.outline, look.ink)).corner_radius(13).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 7.0;
                    widgets::ink(ui, &look, kind, 19.0, true);
                    let words = match limit {
                        Some(limit) if spent > limit => format!("{} spent, {} over", pounds(*spent), pounds(spent - limit)),
                        Some(limit) => format!("{} of {}", pounds(*spent), pounds(*limit)),
                        None => format!("{} spent", pounds(*spent)),
                    };
                    widgets::ink(ui, &look, &words, 18.0, false);
                    match limit {
                        Some(limit) => bar(ui, &look, *spent as f32 / (*limit).max(1) as f32, spent > limit, &format!("{kind}: {words}")),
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
        if let Some(kind) = change {
            self.money.open(Form::Limit(kind));
        }
    }

    // ---- Savings ----------------------------------------------------------

    fn savings(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "Keep a note of what you are putting by, and what for. The money itself stays wherever you keep it.");
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Start saving for something", Style::Main).clicked() {
                self.money.open(Form::Pot);
            }
            self.undo_button(ui);
        });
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
                        let shown = widgets::small(ui, &look, label, if out == Some(false) { look.accent } else { look.surface }, look.ink);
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
        layout::beside(ui, &look, 330.0, 2, |ui, side| {
            if side == 1 {
                widgets::panel(ui, &look, |ui| {
                    widgets::ink(ui, &look, &name, 22.0, true);
                    let left = total.money_in - total.money_out;
                    let ending = if left >= 0 { format!("{} more came in than went out.", pounds(left)) } else { format!("{} more went out than came in.", pounds(-left)) };
                    widgets::ink(ui, &look, &format!("{} in, {} out. {ending}", pounds(total.money_in), pounds(total.money_out)), 20.0, true);
                    for (kind, spent, _) in self.ledger.by_kind(month).iter().filter(|(_, spent, _)| *spent > 0) {
                        let words = format!("{kind}: {}", pounds(*spent));
                        widgets::ink(ui, &look, &words, 18.0, false);
                        bar(ui, &look, *spent as f32 / total.money_out.max(1) as f32, false, &words);
                    }
                });
                return;
            }
            widgets::panel(ui, &look, |ui| {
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
                        ui.painter().rect_stroke(column, 8.0, Stroke::new(2.5, if *start == month { look.good } else { look.accent_soft }), StrokeKind::Inside);
                    }
                    let floor = area.top() + tall;
                    let thick = (column.width() * 0.3).min(44.0);
                    // Outlined and filled, so that the two are not told apart by colour alone.
                    for (side, amount) in [(-1.0, total.money_in), (1.0, total.money_out)] {
                        let high = (tall - 14.0) * amount as f32 / most;
                        let middle = column.center().x + side * (thick / 2.0 + 2.0);
                        let block = Rect::from_min_max(pos2(middle - thick / 2.0, floor - high), pos2(middle + thick / 2.0, floor));
                        if side < 0.0 {
                            ui.painter().rect(block, 3.0, look.surface, Stroke::new(3.0, look.good), StrokeKind::Inside);
                        } else {
                            ui.painter().rect_filled(block, 3.0, look.good);
                        }
                    }
                    ui.painter().text(pos2(column.center().x, floor + 6.0), egui::Align2::CENTER_TOP, start.format("%b").to_string(), look.bold(17.0), look.ink);
                    if shown.on_hover_text(&words).clicked() {
                        chosen = Some(months.len() as u32 - 1 - index as u32);
                    }
                }
                widgets::ink(ui, &look, "Outlined is money in. Filled is money out. Press a month to see it.", 18.0, false);
            });
        });
        if let Some(back) = chosen {
            self.money.back = back;
        }
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Month before", Style::Plain).clicked() {
                self.money.back += 1;
            }
            if self.money.back > 0 && widgets::button(ui, &look, None, "Month after", Style::Plain).clicked() {
                self.money.back -= 1;
            }
            if widgets::button(ui, &look, None, &format!("Print {name}"), Style::Outline).clicked() {
                let text = self.month_in_words(month);
                self.print_words(Icon::Money, "My Money", &format!("My money, {name}"), true, &text, &ctx);
            }
        });
        let entries: Vec<_> = self.ledger.in_month(month).into_iter().cloned().collect();
        if !entries.is_empty() {
            self.entry_rows(ui, &entries);
        }
    }

    fn month_in_words(&self, month: NaiveDate) -> String {
        let total = self.ledger.month(month);
        let mut text = format!("Money in: {}\n\nMoney out: {}\n\n", pounds(total.money_in), pounds(total.money_out));
        for (kind, spent, limit) in self.ledger.by_kind(month) {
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
            Form::None | Form::Banks => return,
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

    fn bank_row(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            ui.set_row_height(18.0 * look.scale + 20.0);
            ui.label(RichText::new("My bank:").font(look.bold(18.0)).color(look.on_dark));
            for bank in self.banks() {
                let shown = widgets::small(ui, &look, &bank.name, look.surface, look.ink);
                ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(format!("Open {}'s own website", bank.name)));
                if shown.clicked() {
                    self.open_bank(&bank, &ctx);
                }
            }
            if widgets::small(ui, &look, "Choose my banks", look.navigation, look.on_dark).clicked() {
                self.money.open(Form::Banks);
            }
        });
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
                if widgets::small(ui, &look, "Show the bank again", look.accent, look.ink).clicked() {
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
