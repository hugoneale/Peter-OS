//! The simple household record behind My Money. Amounts are whole pence, never
//! floating point.

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What money is spent on. The names are kept in the records, so a name that is
/// changed here would lose its history.
pub const KINDS: [&str; 10] = ["Food", "Home", "Heating and power", "Phone and TV", "Travel", "Health", "Clothes", "Gifts and family", "Going out and hobbies", "Other"];
pub const INCOME: [&str; 4] = ["Pension", "Benefits", "Savings and interest", "Other"];

/// A guess from the words, which the user can change.
pub fn kind_of(what: &str, direction: Direction) -> &'static str {
    const SPENT: &[(&str, &[&str])] = &[
        ("Food", &["food", "groceries", "shopping", "tesco", "sainsbury", "asda", "morrisons", "aldi", "lidl", "waitrose", "co-op", "bakery", "butcher", "milk", "iceland"]),
        ("Heating and power", &["gas", "electric", "electricity", "energy", "heating", "oil", "coal", "edf", "octopus"]),
        ("Phone and TV", &["phone", "mobile", "internet", "broadband", "tv", "licence", "sky", "netflix", "virgin"]),
        ("Home", &["rent", "council", "mortgage", "water", "insurance", "plumber", "cleaner", "garden", "gardener", "repairs", "window"]),
        ("Travel", &["bus", "train", "taxi", "petrol", "diesel", "car", "parking", "mot", "fuel"]),
        ("Health", &["chemist", "pharmacy", "dentist", "glasses", "optician", "prescription", "hearing", "podiatrist", "boots"]),
        ("Clothes", &["clothes", "shoes", "coat", "marks"]),
        ("Gifts and family", &["present", "presents", "gift", "gifts", "birthday", "christmas", "charity", "grandchildren", "card", "cards"]),
        ("Going out and hobbies", &["lunch", "cafe", "coffee", "pub", "cinema", "theatre", "club", "bingo", "holiday", "book", "books", "wool", "restaurant"]),
    ];
    const RECEIVED: &[(&str, &[&str])] = &[
        ("Pension", &["pension"]),
        ("Benefits", &["benefit", "allowance", "credit", "attendance", "winter", "payment"]),
        ("Savings and interest", &["interest", "savings", "premium", "bond", "bonds", "dividend"]),
    ];
    let what = what.to_lowercase();
    let list = if direction == Direction::In { RECEIVED } else { SPENT };
    let words: Vec<&str> = what.split(|c: char| !c.is_alphanumeric() && c != '-').collect();
    list.iter().find(|(_, signs)| words.iter().any(|word| signs.contains(word))).map_or("Other", |(kind, _)| kind)
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Every {
    Week,
    FourWeeks,
    Month,
    ThreeMonths,
    Year,
}

impl Every {
    pub const ALL: [Self; 5] = [Self::Week, Self::FourWeeks, Self::Month, Self::ThreeMonths, Self::Year];

    pub fn name(self) -> &'static str {
        match self {
            Self::Week => "Every week",
            Self::FourWeeks => "Every four weeks",
            Self::Month => "Every month",
            Self::ThreeMonths => "Every three months",
            Self::Year => "Every year",
        }
    }
}

/// Money that comes or goes regularly.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Bill {
    pub id: u64,
    pub what: String,
    pub pence: i64,
    pub direction: Direction,
    pub kind: String,
    pub every: Every,
    pub next: NaiveDate,
    /// The day it was first due, so that the 31st comes back after February.
    pub day: u32,
    /// Written down without asking, for direct debits and pensions.
    pub by_itself: bool,
}

impl Bill {
    fn after(&self, date: NaiveDate) -> NaiveDate {
        let months = match self.every {
            Every::Week => return date + Days::new(7),
            Every::FourWeeks => return date + Days::new(28),
            Every::Month => 1,
            Every::ThreeMonths => 3,
            Every::Year => 12,
        };
        let first = date.with_day(1).unwrap_or(date) + Months::new(months);
        (0..4).find_map(|less| first.with_day(self.day.saturating_sub(less).max(1))).unwrap_or(first)
    }

    /// Every date from the next one on that falls between the two, both included.
    fn dates(&self, from: NaiveDate, until: NaiveDate) -> Vec<NaiveDate> {
        // Far more than anybody could be behind with, so that it always ends.
        std::iter::successors(Some(self.next), |date| Some(self.after(*date))).take(2000).take_while(|date| *date <= until).filter(|date| *date >= from).collect()
    }

    /// Whether the user is to be asked if it has been paid or has arrived.
    pub fn is_asked(&self, today: NaiveDate) -> bool {
        !self.by_itself && self.next <= today
    }

    pub fn kind(&self) -> &str {
        if self.kind.is_empty() { kind_of(&self.what, self.direction) } else { &self.kind }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Pot {
    pub id: u64,
    pub name: String,
    pub saved: i64,
    pub goal: Option<i64>,
}

/// A bank's own website, opened by a button. No password is kept with it.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Bank {
    pub name: String,
    pub address: String,
}

/// Checked in December 2026 against the list the Financial Conduct Authority
/// publishes: fca.org.uk, "mandated and voluntary information on current account
/// services". The first four are the ones shown before anything is chosen.
pub const BANKS: [(&str, &str); 16] = [
    ("HSBC", "https://www.hsbc.co.uk/"),
    ("Lloyds Bank", "https://www.lloydsbank.com/"),
    ("First Direct", "https://www.firstdirect.com/"),
    ("Santander", "https://www.santander.co.uk/"),
    ("Bank of Scotland", "https://www.bankofscotland.co.uk/"),
    ("Barclays", "https://www.barclays.co.uk/"),
    ("Co-operative Bank", "https://www.co-operativebank.co.uk/"),
    ("Halifax", "https://www.halifax.co.uk/"),
    ("Metro Bank", "https://www.metrobankonline.co.uk/"),
    ("Monzo", "https://monzo.com/"),
    ("Nationwide", "https://www.nationwide.co.uk/"),
    ("NatWest", "https://www.natwest.com/"),
    ("Royal Bank of Scotland", "https://www.rbs.co.uk/"),
    ("Starling Bank", "https://www.starlingbank.com/"),
    ("TSB", "https://www.tsb.co.uk/"),
    ("Virgin Money", "https://uk.virginmoney.com/"),
];

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    In,
    Out,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    pub id: u64,
    pub date: NaiveDate,
    pub what: String,
    pub pence: i64,
    pub direction: Direction,
    /// Empty in records from before there were kinds.
    #[serde(default)]
    pub kind: String,
}

impl Entry {
    pub fn kind(&self) -> &str {
        if self.kind.is_empty() { kind_of(&self.what, self.direction) } else { &self.kind }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
enum Change {
    Added(Entry),
    Removed(Entry),
    Budget(Option<i64>),
    /// How it was before.
    Changed(Entry),
    Limit(String, Option<i64>),
    Bills(Vec<Bill>),
    Pots(Vec<Pot>),
    /// An entry that was written down from a bill, and the bills before.
    Paid(u64, Vec<Bill>),
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct Ledger {
    pub entries: Vec<Entry>,
    pub monthly_budget: Option<i64>,
    /// How much may be spent in a month on each kind of thing.
    pub limits: BTreeMap<String, i64>,
    pub bills: Vec<Bill>,
    pub pots: Vec<Pot>,
    /// `None` until the user has chosen.
    pub banks: Option<Vec<Bank>>,
    next_id: u64,
    undo: Vec<Change>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Month {
    pub money_in: i64,
    pub money_out: i64,
}

/// What one kind of thing has cost in a month.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct KindTotal {
    pub kind: String,
    pub spent: i64,
    /// Regular bills of this kind that are still due in the month.
    pub to_come: i64,
    pub limit: Option<i64>,
}

impl KindTotal {
    /// Spent, or already promised to a bill.
    pub fn used(&self) -> i64 {
        self.spent + self.to_come
    }

    /// How far over its amount it is, if it is.
    pub fn over(&self) -> Option<i64> {
        self.limit.map(|limit| self.used() - limit).filter(|over| *over > 0)
    }
}

/// Every figure about this month. All the screens, and what is said aloud, take
/// their amounts from here and work nothing out for themselves, so that two of
/// them can never disagree. The kinds always add up to `used`, and `used` and
/// `free` always add up to the budget.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Totals {
    pub money_in: i64,
    pub money_out: i64,
    /// Bills still due before the month ends.
    pub to_come: i64,
    pub budget: Option<i64>,
    /// The amounts for each kind of thing, added together.
    pub set: i64,
    pub kinds: Vec<KindTotal>,
}

impl Totals {
    pub fn used(&self) -> i64 {
        self.money_out + self.to_come
    }

    /// The budget, less what has been spent and the bills still to be paid. It is
    /// below nothing when they come to more than the budget.
    pub fn free(&self) -> Option<i64> {
        self.budget.map(|budget| budget - self.used())
    }

    /// What is free, for a sentence: "£20.00 is free to spend".
    pub fn free_in_words(&self) -> Option<String> {
        let after = if self.to_come > 0 { " after bills still to come" } else { "" };
        self.free().map(|free| if free >= 0 { format!("{} is free to spend{after}", pounds(free)) } else { format!("you are {} over your budget{after}", pounds(-free)) })
    }
}

/// The first and last days of the month that a day is in.
fn whole_month(day: NaiveDate) -> (NaiveDate, NaiveDate) {
    let first = day.with_day(1).unwrap_or(day);
    (first, first + Months::new(1) - Days::new(1))
}

impl Ledger {
    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id - 1
    }

    fn write(&mut self, date: NaiveDate, what: &str, pence: i64, direction: Direction, kind: &str) -> Entry {
        let entry = Entry { id: self.new_id(), date, what: what.trim().to_owned(), pence, direction, kind: kind.to_owned() };
        self.entries.push(entry.clone());
        entry
    }

    pub fn add(&mut self, date: NaiveDate, what: &str, pence: i64, direction: Direction) {
        self.add_kind(date, what, pence, direction, kind_of(what, direction));
    }

    pub fn add_kind(&mut self, date: NaiveDate, what: &str, pence: i64, direction: Direction, kind: &str) {
        let entry = self.write(date, what, pence, direction, kind);
        self.remember(Change::Added(entry));
    }

    pub fn remove(&mut self, id: u64) {
        if let Some(at) = self.entries.iter().position(|entry| entry.id == id) {
            let entry = self.entries.remove(at);
            self.remember(Change::Removed(entry));
        }
    }

    pub fn change(&mut self, new: Entry) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == new.id) {
            let old = std::mem::replace(entry, new);
            self.remember(Change::Changed(old));
        }
    }

    pub fn set_limit(&mut self, kind: &str, pence: Option<i64>) {
        let old = match pence {
            Some(pence) => self.limits.insert(kind.to_owned(), pence),
            None => self.limits.remove(kind),
        };
        self.remember(Change::Limit(kind.to_owned(), old));
    }

    // ---- Regular money ----------------------------------------------------

    pub fn keep_bill(&mut self, mut bill: Bill) {
        self.remember(Change::Bills(self.bills.clone()));
        match self.bills.iter_mut().find(|old| old.id == bill.id && bill.id != 0) {
            Some(old) => *old = bill,
            None => {
                // 0 means a new one, so no bill may have it.
                self.next_id = self.next_id.max(1);
                bill.id = self.new_id();
                self.bills.push(bill);
            }
        }
        self.bills.sort_by_key(|bill| bill.next);
    }

    pub fn remove_bill(&mut self, id: u64) {
        self.remember(Change::Bills(self.bills.clone()));
        self.bills.retain(|bill| bill.id != id);
    }

    /// Writes down that a bill has been paid, and moves it on to its next date.
    pub fn paid(&mut self, id: u64) {
        let before = self.bills.clone();
        if let Some(entry) = self.settle(id) {
            self.remember(Change::Paid(entry, before));
        }
    }

    fn settle(&mut self, id: u64) -> Option<u64> {
        let bill = self.bills.iter().find(|bill| bill.id == id)?.clone();
        let entry = self.write(bill.next, &bill.what, bill.pence, bill.direction, &bill.kind);
        let next = bill.after(bill.next);
        if let Some(bill) = self.bills.iter_mut().find(|bill| bill.id == id) {
            bill.next = next;
        }
        self.bills.sort_by_key(|bill| bill.next);
        Some(entry.id)
    }

    /// Moves a bill on without anything being paid.
    pub fn skip(&mut self, id: u64) {
        self.remember(Change::Bills(self.bills.clone()));
        if let Some(bill) = self.bills.iter_mut().find(|bill| bill.id == id) {
            bill.next = bill.after(bill.next);
        }
        self.bills.sort_by_key(|bill| bill.next);
    }

    /// Writes down everything that happens by itself and is now due. Gives back
    /// what it wrote, so that the user can be told.
    pub fn catch_up(&mut self, today: NaiveDate) -> Vec<String> {
        let mut done = Vec::new();
        while let Some(bill) = self.bills.iter().find(|bill| bill.by_itself && bill.next <= today).cloned() {
            if done.len() >= 200 {
                break;
            }
            let before = self.bills.clone();
            if let Some(entry) = self.settle(bill.id) {
                self.remember(Change::Paid(entry, before));
            }
            done.push(bill.what);
        }
        done
    }

    /// Every payment still due in this month, the earliest first. One that comes
    /// each week is there once for each time. One left over from an earlier month
    /// is not, because it is written down on the day it was due, and so belongs to
    /// that month.
    pub fn coming(&self, today: NaiveDate) -> Vec<(NaiveDate, &Bill)> {
        let (first, last) = whole_month(today);
        let mut all: Vec<_> = self.bills.iter().flat_map(|bill| bill.dates(first, last).into_iter().map(move |date| (date, bill))).collect();
        all.sort_by_key(|(date, bill)| (*date, bill.id));
        all
    }

    /// Bills from an earlier month that nobody has said were paid.
    pub fn left_over(&self, today: NaiveDate) -> Vec<&Bill> {
        let (first, _) = whole_month(today);
        self.bills.iter().filter(|bill| bill.is_asked(today) && bill.next < first).collect()
    }

    pub fn totals(&self, today: NaiveDate) -> Totals {
        let Month { money_in, money_out } = self.month(today);
        let coming: Vec<_> = self.coming(today).into_iter().map(|(_, bill)| bill).filter(|bill| bill.direction == Direction::Out).collect();
        Totals {
            money_in,
            money_out,
            to_come: coming.iter().map(|bill| bill.pence).sum(),
            budget: self.monthly_budget,
            set: self.limits.values().sum(),
            kinds: self.kinds(today, &coming),
        }
    }

    // ---- Savings ----------------------------------------------------------

    pub fn keep_pot(&mut self, name: &str, goal: Option<i64>) {
        self.remember(Change::Pots(self.pots.clone()));
        let id = self.new_id();
        self.pots.push(Pot { id, name: name.trim().to_owned(), saved: 0, goal });
    }

    /// A minus takes money out. It never goes below nothing.
    pub fn save_in(&mut self, id: u64, pence: i64) -> bool {
        let Some(pot) = self.pots.iter().position(|pot| pot.id == id && pot.saved + pence >= 0) else { return false };
        self.remember(Change::Pots(self.pots.clone()));
        self.pots[pot].saved += pence;
        true
    }

    pub fn remove_pot(&mut self, id: u64) {
        self.remember(Change::Pots(self.pots.clone()));
        self.pots.retain(|pot| pot.id != id);
    }

    pub fn set_budget(&mut self, pence: Option<i64>) {
        self.remember(Change::Budget(self.monthly_budget));
        self.monthly_budget = pence;
    }

    /// Reverses the most recent change and says in words what was reversed.
    pub fn undo(&mut self) -> Option<String> {
        Some(match self.undo.pop()? {
            Change::Added(entry) => {
                self.entries.retain(|other| other.id != entry.id);
                format!("I have taken out “{}”, {}.", entry.what, pounds(entry.pence))
            }
            Change::Removed(entry) => {
                let text = format!("I have put back “{}”, {}.", entry.what, pounds(entry.pence));
                self.entries.push(entry);
                text
            }
            Change::Changed(old) => {
                let text = format!("“{}” is back to how it was.", old.what);
                if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == old.id) {
                    *entry = old;
                }
                text
            }
            Change::Limit(kind, old) => {
                let text = format!("Your budget for {} is back to what it was.", kind.to_lowercase());
                match old {
                    Some(pence) => self.limits.insert(kind, pence),
                    None => self.limits.remove(&kind),
                };
                text
            }
            Change::Bills(old) => {
                self.bills = old;
                "Your regular payments are back to how they were.".to_owned()
            }
            Change::Pots(old) => {
                self.pots = old;
                "Your savings are back to how they were.".to_owned()
            }
            Change::Paid(id, old) => {
                let what = self.entries.iter().find(|entry| entry.id == id).map(|entry| entry.what.clone()).unwrap_or_default();
                self.entries.retain(|entry| entry.id != id);
                self.bills = old;
                format!("“{what}” is waiting to be paid again.")
            }
            Change::Budget(old) => {
                self.monthly_budget = old;
                "Your monthly budget is back to what it was.".to_owned()
            }
        })
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn month(&self, day: NaiveDate) -> Month {
        let mut month = Month { money_in: 0, money_out: 0 };
        for entry in self.in_month(day) {
            match entry.direction {
                Direction::In => month.money_in += entry.pence,
                Direction::Out => month.money_out += entry.pence,
            }
        }
        month
    }

    /// This month's entries, newest first.
    pub fn in_month(&self, day: NaiveDate) -> Vec<&Entry> {
        let mut entries: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| (entry.date.year(), entry.date.month()) == (day.year(), day.month()))
            .collect();
        entries.sort_by_key(|entry| std::cmp::Reverse((entry.date, entry.id)));
        entries
    }

    /// What was spent on each kind of thing in a month, with its budget, the
    /// largest first. A kind with a budget is listed even if nothing was spent.
    pub fn by_kind(&self, day: NaiveDate) -> Vec<KindTotal> {
        self.kinds(day, &[])
    }

    fn kinds(&self, day: NaiveDate, coming: &[&Bill]) -> Vec<KindTotal> {
        let mut kinds: BTreeMap<&str, (i64, i64)> = self.limits.keys().map(|kind| (kind.as_str(), (0, 0))).collect();
        for entry in self.in_month(day).into_iter().filter(|entry| entry.direction == Direction::Out) {
            kinds.entry(entry.kind()).or_default().0 += entry.pence;
        }
        for bill in coming {
            kinds.entry(bill.kind()).or_default().1 += bill.pence;
        }
        let mut kinds: Vec<_> = kinds.into_iter().map(|(kind, (spent, to_come))| KindTotal { kind: kind.to_owned(), spent, to_come, limit: self.limits.get(kind).copied() }).collect();
        kinds.sort_by_key(|kind| std::cmp::Reverse(kind.used()));
        kinds
    }

    /// What was spent in the year up to the end of this month on things that
    /// `wanted` picks out, the newest first.
    pub fn spent_lately(&self, today: NaiveDate, mut wanted: impl FnMut(&Entry) -> bool) -> Vec<&Entry> {
        let (since, (_, last)) = (today - Days::new(365), whole_month(today));
        let mut entries: Vec<_> = self.entries.iter().filter(|entry| entry.direction == Direction::Out && entry.date > since && entry.date <= last && wanted(entry)).collect();
        entries.sort_by_key(|entry| std::cmp::Reverse((entry.date, entry.id)));
        entries
    }

    /// The first day of each of the last few months, newest last, with totals.
    pub fn months(&self, today: NaiveDate, count: u32) -> Vec<(NaiveDate, Month)> {
        let first = today.with_day(1).unwrap_or(today);
        (0..count).rev().map(|back| first - Months::new(back)).map(|month| (month, self.month(month))).collect()
    }

    fn remember(&mut self, change: Change) {
        self.undo.push(change);
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
    }
}

/// Reads "12", "£12.50" or "1,250.00". Returns None for anything unclear, rather
/// than guessing at somebody's money.
pub fn parse_amount(text: &str) -> Option<i64> {
    let text = text.trim().trim_start_matches('£').trim();
    let (whole, part) = text.split_once('.').unwrap_or((text, "0"));
    let groups: Vec<&str> = whole.split(',').collect();
    if groups.len() > 1 && (groups[1..].iter().any(|g| g.len() != 3) || groups[0].len() > 3) {
        return None;
    }
    let whole = groups.concat();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(&whole) || !digits(part) || part.len() > 2 || whole.len() > 9 {
        return None;
    }
    let part: i64 = if part.len() == 1 {
        part.parse::<i64>().ok()? * 10
    } else {
        part.parse().ok()?
    };
    let pence = whole.parse::<i64>().ok()? * 100 + part;
    (pence > 0).then_some(pence)
}

pub fn pounds(pence: i64) -> String {
    let whole = (pence.abs() / 100).to_string();
    let mut grouped = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let sign = if pence < 0 { "-" } else { "" };
    format!("{sign}£{grouped}.{:02}", pence.abs() % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    #[test]
    fn amounts() {
        for (text, pence) in [("12", 1200), ("£12.5", 1250), ("1,250.05", 125_005), (" £ 3.99 ", 399)] {
            assert_eq!(parse_amount(text), Some(pence), "{text}");
        }
        for text in ["", "0", "-5", "12.345", "1,2", "12,50", "abc", "1.2.3", ".", "£", "99999999999"] {
            assert_eq!(parse_amount(text), None, "{text}");
        }
        assert_eq!(pounds(123_456_789), "£1,234,567.89");
        assert_eq!(pounds(-5), "-£0.05");
    }

    fn bill(what: &str, pence: i64, every: Every, next: NaiveDate, by_itself: bool) -> Bill {
        Bill { id: 0, what: what.into(), pence, direction: Direction::Out, kind: "Home".into(), every, next, day: next.day(), by_itself }
    }

    #[test]
    fn regular_payments_keep_their_dates() {
        let monthly = bill("Rent", 100, Every::Month, day(1, 31), false);
        assert_eq!(monthly.dates(day(1, 1), day(5, 31)), [day(1, 31), day(2, 28), day(3, 31), day(4, 30), day(5, 31)]);
        let four = bill("Pension", 100, Every::FourWeeks, day(12, 4), false);
        assert_eq!(four.dates(day(12, 1), NaiveDate::from_ymd_opt(2027, 1, 31).unwrap()).len(), 3);
    }

    #[test]
    fn what_is_left_allows_for_bills() {
        let mut ledger = Ledger::default();
        ledger.set_budget(Some(100_000));
        ledger.add(day(12, 2), "Tesco", 5_000, Direction::Out);
        ledger.keep_bill(bill("Window cleaner", 1_000, Every::Week, day(12, 10), false));
        ledger.keep_bill(bill("Rent", 40_000, Every::Month, day(12, 5), true));
        // The rent, and the cleaner on the 10th, 17th, 24th and 31st.
        assert_eq!(ledger.totals(day(12, 3)).free(), Some(100_000 - 5_000 - 40_000 - 4_000));
        assert_eq!(ledger.catch_up(day(12, 6)), ["Rent"]);
        assert_eq!(ledger.month(day(12, 6)).money_out, 45_000);
        assert!(ledger.catch_up(day(12, 6)).is_empty());
        let cleaner = ledger.bills.iter().find(|bill| bill.what == "Window cleaner").unwrap().id;
        ledger.paid(cleaner);
        assert_eq!(ledger.totals(day(12, 10)).free(), Some(51_000));
        ledger.undo().unwrap();
        assert_eq!((ledger.month(day(12, 10)).money_out, ledger.bills.iter().find(|bill| bill.id == cleaner).unwrap().next), (45_000, day(12, 10)));
        assert_eq!(ledger.by_kind(day(12, 6))[1], KindTotal { kind: "Food".into(), spent: 5_000, to_come: 0, limit: None });
    }

    /// The kinds come to what is used, and that and what is free to the budget.
    fn agree(ledger: &Ledger, today: NaiveDate) -> Totals {
        let totals = ledger.totals(today);
        assert_eq!(totals.kinds.iter().map(KindTotal::used).sum::<i64>(), totals.used());
        assert_eq!(totals.kinds.iter().map(|kind| kind.spent).sum::<i64>(), totals.money_out);
        assert_eq!(totals.budget.zip(totals.free()).map(|(budget, free)| budget - free), totals.budget.map(|_| totals.used()));
        let listed: i64 = ledger.coming(today).iter().filter(|(_, bill)| bill.direction == Direction::Out).map(|(_, bill)| bill.pence).sum();
        assert_eq!(listed, totals.to_come);
        let month = ledger.month(today);
        assert_eq!((month.money_in, month.money_out), (totals.money_in, totals.money_out));
        totals
    }

    #[test]
    fn the_figures_agree_and_paying_a_bill_changes_nothing_that_is_free() {
        let mut ledger = Ledger::default();
        ledger.set_budget(Some(60_000));
        ledger.set_limit("Home", Some(5_000));
        ledger.set_limit("Travel", Some(3_000));
        ledger.add(day(12, 2), "Tesco", 9_240, Direction::Out);
        ledger.add(day(12, 3), "Pension", 90_000, Direction::In);
        ledger.keep_bill(bill("Window cleaner", 1_000, Every::Week, day(12, 4), false));
        ledger.keep_bill(Bill { direction: Direction::In, ..bill("Pension", 90_000, Every::FourWeeks, day(12, 31), false) });
        ledger.keep_bill(Bill { kind: String::new(), ..bill("Electricity", 8_600, Every::Month, day(12, 28), true) });
        let today = day(12, 25);
        let before = agree(&ledger, today);
        // The cleaner on the 4th, 11th, 18th and 25th.
        assert_eq!((before.to_come, before.free(), before.set), (12_600, Some(60_000 - 9_240 - 12_600), 8_000));
        assert_eq!(before.kinds.iter().find(|kind| kind.kind == "Heating and power").map(KindTotal::used), Some(8_600));
        let cleaner = ledger.bills.iter().find(|bill| bill.what == "Window cleaner").unwrap().id;
        for _ in 0..4 {
            ledger.paid(cleaner);
            assert_eq!(agree(&ledger, today).free(), before.free());
        }
        assert_eq!(ledger.totals(today).to_come, 8_600);
        // Next month's, paid early, belongs to next month.
        ledger.paid(cleaner);
        assert_eq!(agree(&ledger, today).free(), before.free());
        ledger.set_budget(Some(10_000));
        assert_eq!(agree(&ledger, today).free_in_words().unwrap(), "you are £118.40 over your budget after bills still to come");
    }

    #[test]
    fn a_bill_left_over_from_last_month_belongs_to_last_month() {
        let mut ledger = Ledger::default();
        ledger.set_budget(Some(10_000));
        ledger.keep_bill(bill("Rent", 4_000, Every::Month, day(11, 28), false));
        let today = day(12, 2);
        assert_eq!((agree(&ledger, today).to_come, ledger.left_over(today).len()), (4_000, 1));
        ledger.paid(ledger.bills[0].id);
        assert_eq!((agree(&ledger, today).free(), ledger.month(day(11, 1)).money_out), (Some(6_000), 4_000));
        assert!(ledger.left_over(today).is_empty());
        // Even one that nobody has answered for years is counted in this month.
        ledger.keep_bill(bill("Milk", 100, Every::Week, day(12, 4) - Months::new(60), false));
        assert!((400..=500).contains(&(agree(&ledger, today).to_come - 4_000)));
    }

    #[test]
    fn records_from_before_still_open() {
        let old = r#"{"entries":[{"id":0,"date":"2026-12-01","what":"Gas bill","pence":500,"direction":"Out"}],"monthly_budget":9,"next_id":1,"undo":[{"Budget":null}]}"#;
        let ledger: Ledger = serde_json::from_str(old).unwrap();
        assert_eq!((ledger.entries[0].kind(), ledger.monthly_budget, ledger.bills.len()), ("Heating and power", Some(9), 0));
        let mut ledger = ledger;
        ledger.keep_pot("Holiday", Some(100));
        let id = ledger.pots[0].id;
        assert!(ledger.save_in(id, 50) && !ledger.save_in(id, -60) && ledger.pots[0].saved == 50);
    }

    #[test]
    fn bank_addresses_are_safe_ones() {
        for (name, address) in BANKS {
            assert!(address.starts_with("https://") && crate::safety::site_warning(crate::browse::host(address).unwrap()).is_none(), "{name}");
        }
    }

    #[test]
    fn totals_only_count_this_month() {
        let mut ledger = Ledger::default();
        ledger.add(day(11, 30), "Old", 999, Direction::Out);
        ledger.add(day(12, 1), "Pension", 80_000, Direction::In);
        ledger.add(day(12, 2), "Food", 4_050, Direction::Out);
        assert_eq!(ledger.month(day(12, 23)), Month { money_in: 80_000, money_out: 4_050 });
    }

    #[test]
    fn every_change_can_be_undone() {
        let mut ledger = Ledger::default();
        ledger.add(day(12, 1), "Food", 100, Direction::Out);
        let id = ledger.entries[0].id;
        ledger.set_budget(Some(5));
        ledger.remove(id);
        ledger.undo().unwrap();
        assert_eq!(ledger.entries.len(), 1);
        ledger.undo().unwrap();
        assert_eq!(ledger.monthly_budget, None);
        ledger.undo().unwrap();
        assert!(ledger.entries.is_empty() && ledger.undo().is_none());
    }
}
