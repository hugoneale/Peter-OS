//! The simple household record behind My Money. Amounts are whole pence, never
//! floating point.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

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
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
enum Change {
    Added(Entry),
    Removed(Entry),
    Budget(Option<i64>),
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct Ledger {
    pub entries: Vec<Entry>,
    pub monthly_budget: Option<i64>,
    next_id: u64,
    undo: Vec<Change>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Month {
    pub money_in: i64,
    pub money_out: i64,
}

impl Ledger {
    pub fn add(&mut self, date: NaiveDate, what: &str, pence: i64, direction: Direction) {
        let entry = Entry {
            id: self.next_id,
            date,
            what: what.trim().to_owned(),
            pence,
            direction,
        };
        self.next_id += 1;
        self.remember(Change::Added(entry.clone()));
        self.entries.push(entry);
    }

    pub fn remove(&mut self, id: u64) {
        if let Some(at) = self.entries.iter().position(|entry| entry.id == id) {
            let entry = self.entries.remove(at);
            self.remember(Change::Removed(entry));
        }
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
