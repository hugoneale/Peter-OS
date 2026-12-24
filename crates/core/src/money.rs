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

    /// Every date up to and including `until`, starting with the next one.
    fn dates(&self, until: NaiveDate) -> Vec<NaiveDate> {
        let mut dates = Vec::new();
        let mut date = self.next;
        while date <= until && dates.len() < 60 {
            dates.push(date);
            date = self.after(date);
        }
        dates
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

    /// What is still due in the rest of this month, as money in and money out.
    pub fn still_to_come(&self, today: NaiveDate) -> Month {
        let end = today.with_day(1).map_or(today, |first| first + Months::new(1) - Days::new(1));
        let mut month = Month { money_in: 0, money_out: 0 };
        for bill in &self.bills {
            let all = bill.pence * bill.dates(end).len() as i64;
            match bill.direction {
                Direction::In => month.money_in += all,
                Direction::Out => month.money_out += all,
            }
        }
        month
    }

    /// The budget, less what has been spent and the bills still to be paid.
    pub fn left_to_spend(&self, today: NaiveDate) -> Option<i64> {
        Some(self.monthly_budget? - self.month(today).money_out - self.still_to_come(today).money_out)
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
    pub fn by_kind(&self, day: NaiveDate) -> Vec<(String, i64, Option<i64>)> {
        let mut kinds: BTreeMap<String, i64> = self.limits.keys().map(|kind| (kind.clone(), 0)).collect();
        for entry in self.in_month(day).into_iter().filter(|entry| entry.direction == Direction::Out) {
            *kinds.entry(entry.kind().to_owned()).or_default() += entry.pence;
        }
        let mut kinds: Vec<_> = kinds.into_iter().map(|(kind, spent)| (kind.clone(), spent, self.limits.get(&kind).copied())).collect();
        kinds.sort_by_key(|(_, spent, _)| std::cmp::Reverse(*spent));
        kinds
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
        assert_eq!(monthly.dates(day(5, 31)), [day(1, 31), day(2, 28), day(3, 31), day(4, 30), day(5, 31)]);
        let four = bill("Pension", 100, Every::FourWeeks, day(12, 4), false);
        assert_eq!(four.dates(NaiveDate::from_ymd_opt(2027, 1, 31).unwrap()).len(), 3);
    }

    #[test]
    fn what_is_left_allows_for_bills() {
        let mut ledger = Ledger::default();
        ledger.set_budget(Some(100_000));
        ledger.add(day(12, 2), "Tesco", 5_000, Direction::Out);
        ledger.keep_bill(bill("Window cleaner", 1_000, Every::Week, day(12, 10), false));
        ledger.keep_bill(bill("Rent", 40_000, Every::Month, day(12, 5), true));
        // The rent, and the cleaner on the 10th, 17th, 24th and 31st.
        assert_eq!(ledger.left_to_spend(day(12, 3)), Some(100_000 - 5_000 - 40_000 - 4_000));
        assert_eq!(ledger.catch_up(day(12, 6)), ["Rent"]);
        assert_eq!(ledger.month(day(12, 6)).money_out, 45_000);
        assert!(ledger.catch_up(day(12, 6)).is_empty());
        let cleaner = ledger.bills.iter().find(|bill| bill.what == "Window cleaner").unwrap().id;
        ledger.paid(cleaner);
        assert_eq!(ledger.left_to_spend(day(12, 10)), Some(51_000));
        ledger.undo().unwrap();
        assert_eq!((ledger.month(day(12, 10)).money_out, ledger.bills.iter().find(|bill| bill.id == cleaner).unwrap().next), (45_000, day(12, 10)));
        assert_eq!(ledger.by_kind(day(12, 6))[1], ("Food".into(), 5_000, None));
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
