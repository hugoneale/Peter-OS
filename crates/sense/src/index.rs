//! What is inside the user's documents, kept as short passages with numbers for
//! their meaning, and the faces in their photographs. It is made and used on
//! this computer only.

use crate::{
    faces::Face,
    meaning::{self, Meaning, likeness, weight, words},
};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Passage {
    /// The first page is 0.
    pub page: usize,
    pub text: String,
    meaning: Meaning,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// When the file was last changed, in seconds, to see if it has to be read again.
    pub changed: i64,
    pub passages: Vec<Passage>,
    /// None until the faces have been looked for.
    pub faces: Option<Vec<Face>>,
    /// The date written in it, such as the date of a bill.
    pub date: Option<NaiveDate>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Index {
    pub entries: BTreeMap<PathBuf, Entry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    pub page: usize,
    pub text: String,
    pub score: f32,
    /// Written in it, or else when it was changed.
    pub date: Option<NaiveDate>,
}

/// An amount of money in a document, and the words it was found with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Amount {
    pub pence: i64,
    /// As it is written, such as "£84.20".
    pub written: String,
    pub page: usize,
    /// Whether the words beside it say that it is what has to be paid.
    pub sure: bool,
}

const LONGEST: usize = 60;
/// Far more than any letter. A whole book is found by its beginning.
const MOST: usize = 400;

impl Entry {
    /// `pages` holds the lines of each page.
    pub fn read(changed: i64, pages: &[Vec<String>], today: NaiveDate) -> Self {
        let mut passages: Vec<Passage> = Vec::new();
        for (page, lines) in pages.iter().enumerate() {
            let (mut text, mut count) = (String::new(), 0);
            for line in lines.iter().map(|line| line.trim()).filter(|line| !line.is_empty()) {
                let long = line.split_whitespace().count();
                if count > 0 && count + long > LONGEST {
                    passages.push(Passage::new(page, std::mem::take(&mut text)));
                    count = 0;
                }
                text += if text.is_empty() { "" } else { "\n" };
                text.extend(line.chars().take(2000));
                count += long;
            }
            if !text.is_empty() {
                passages.push(Passage::new(page, text));
            }
            if passages.len() >= MOST {
                break;
            }
        }
        let date = passages.iter().take(8).find_map(|passage| date_in(&passage.text, today));
        Self { changed, passages, faces: None, date }
    }

    pub fn amount(&self) -> Option<Amount> {
        let mut best: Option<(i32, Amount)> = None;
        for passage in &self.passages {
            let mut before = "";
            for line in passage.text.lines() {
                for (pence, written) in amounts(line) {
                    let beside = |line: &str| {
                        let line = line.to_lowercase();
                        let has = |words: &[&str]| words.iter().any(|word| line.contains(word));
                        if has(&["last bill", "previous", "opening balance", "payments received", "thank you", "credit", "refund", "saving"]) {
                            -3
                        } else if has(&["to pay", "amount due", "total due", "please pay", "balance due", "payment due", "amount payable", "new balance", "total charges", "you owe", "amount to be"]) {
                            6
                        } else if has(&["total", "balance"]) {
                            4
                        } else if has(&["vat", "per unit", "per day", "standing", "a day"]) {
                            -2
                        } else {
                            0
                        }
                    };
                    let own = beside(line);
                    // The name of an amount is often on the line above it.
                    let score = if own == 0 { beside(before) * 2 / 3 } else { own };
                    let amount = Amount { pence, written, page: passage.page, sure: score >= 2 };
                    if best.as_ref().is_none_or(|(top, other)| (score, pence) > (*top, other.pence)) {
                        best = Some((score, amount));
                    }
                }
                before = line;
            }
        }
        best.map(|(_, amount)| amount)
    }
}

impl Passage {
    fn new(page: usize, text: String) -> Self {
        Self { page, meaning: meaning::meaning(&text), text }
    }
}

/// Every amount in pounds in a line.
fn amounts(line: &str) -> Vec<(i64, String)> {
    line.match_indices('£')
        .filter_map(|(at, _)| {
            let rest = &line[at + '£'.len_utf8()..];
            let end = rest.trim_start().find(|c: char| !c.is_ascii_digit() && c != ',' && c != '.').unwrap_or(rest.trim_start().len());
            let number = rest.trim_start()[..end].trim_end_matches(['.', ',']);
            let (pounds, pence) = number.split_once('.').unwrap_or((number, "0"));
            let pounds: i64 = pounds.replace(',', "").parse().ok()?;
            let pence: i64 = format!("{pence:0<2}").get(..2)?.parse().ok()?;
            Some((pounds.checked_mul(100)?.checked_add(pence)?, format!("£{number}")))
        })
        .collect()
}

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

pub fn month(word: &str) -> Option<u32> {
    let word = word.to_lowercase();
    let at = MONTHS.iter().position(|month| *month == word || word.len() == 3 && month.starts_with(&word) || word == "sept" && *month == "september")?;
    Some(at as u32 + 1)
}

/// The first whole date, such as "12 March 2025", "March 12, 2025" or "12/03/2025".
pub fn date_in(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    let sensible = |date: &NaiveDate| date.year() >= 1950 && *date <= today + chrono::Days::new(400);
    let parts: Vec<&str> = text.split(|c: char| c.is_whitespace() || c == ',').filter(|part| !part.is_empty()).collect();
    for (at, part) in parts.iter().enumerate() {
        let day = |word: &str| word.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse::<u32>().ok().filter(|day| (1..=31).contains(day));
        let year = |word: &str| word.trim_matches(|c: char| !c.is_ascii_digit()).parse::<i32>().ok().filter(|year| (1950..2100).contains(year));
        let next = |more: usize| parts.get(at + more).copied().unwrap_or_default();
        let said = month(next(1)).and_then(|month| NaiveDate::from_ymd_opt(year(next(2))?, month, day(part)?)).or_else(|| NaiveDate::from_ymd_opt(year(next(2))?, month(part)?, day(next(1))?));
        let numbers: Vec<&str> = part.trim_matches(|c: char| !c.is_ascii_digit()).split(['/', '-', '.']).collect();
        let short = || {
            let [first, middle, last] = numbers[..] else { return None };
            if first.len() == 4 {
                return NaiveDate::from_ymd_opt(first.parse().ok()?, middle.parse().ok()?, last.parse().ok()?);
            }
            let year: i32 = last.parse().ok().filter(|_| last.len() == 4 || last.len() == 2)?;
            NaiveDate::from_ymd_opt(if year < 100 { 2000 + year } else { year }, middle.parse().ok()?, first.parse().ok()?)
        };
        if let Some(date) = said.or_else(short).filter(sensible) {
            return Some(date);
        }
    }
    None
}

/// Words that say nothing about what is being looked for.
const EMPTY: [&str; 75] = [
    "a", "an", "the", "my", "our", "your", "me", "i", "we", "you", "is", "was", "are", "were", "be", "been", "do", "does", "did", "have", "has", "had", "can", "could", "would", "will", "please", "of", "on", "in", "at",
    "to", "for", "from", "with", "and", "or", "it", "that", "this", "there", "what", "when", "where", "who", "which", "how", "why", "much", "many", "see", "show", "find", "look", "get", "tell", "say", "said", "about",
    "want", "like", "need", "all", "any", "some", "out", "up", "by", "letter", "document", "latest", "last", "newest", "file", "s",
];

pub fn telling(text: &str) -> Vec<String> {
    words(text).filter(|word| !EMPTY.contains(&word.as_str())).collect()
}

impl Index {
    /// The best passage of each file, best first.
    pub fn search(&self, question: &str, most: usize) -> Vec<Found> {
        let wanted = telling(question);
        let sense = meaning::meaning(&wanted.join(" "));
        let whole: f32 = wanted.iter().map(|word| weight(word)).sum::<f32>().max(0.1);
        let mut found: Vec<Found> = Vec::new();
        let stem = |word: &str| word.strip_suffix('s').filter(|stem| stem.len() > 2).unwrap_or(word).to_owned();
        let wanted: Vec<(String, f32)> = wanted.iter().map(|word| (stem(word), weight(word) / whole)).collect();
        for (path, entry) in &self.entries {
            let name = path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
            let mut best: Option<(f32, &Passage)> = None;
            for passage in &entry.passages {
                let text = passage.text.to_lowercase();
                let there: f32 = wanted.iter().filter(|(word, _)| text.contains(word.as_str())).map(|(_, share)| share).sum();
                let score = likeness(&sense, &passage.meaning) + there;
                if best.is_none_or(|(top, _)| score > top) {
                    best = Some((score, passage));
                }
            }
            let named: f32 = wanted.iter().filter(|(word, _)| name.contains(word.as_str())).map(|(_, share)| share).sum();
            if let Some((score, passage)) = best {
                found.push(Found { path: path.clone(), page: passage.page, text: passage.text.clone(), score: score + named * 0.6, date: entry.date });
            }
        }
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        let top = found.first().map_or(0.0, |found| found.score);
        found.retain(|one| one.score > 0.62 && one.score > top * 0.6);
        found.truncate(most);
        found
    }

    /// Those as good as the best, with the newest first.
    pub fn newest(&self, question: &str) -> Vec<Found> {
        let mut found = self.search(question, 60);
        let top = found.first().map_or(0.0, |found| found.score);
        found.retain(|one| one.score > top * 0.75);
        let day = |one: &Found| one.date.or_else(|| chrono::DateTime::from_timestamp(self.entries.get(&one.path)?.changed, 0).map(|at| at.date_naive()));
        found.sort_by_key(|one| std::cmp::Reverse(day(one)));
        found
    }

    /// Forgets files that have gone. Says which have to be read, or read again.
    pub fn catch_up<'a>(&mut self, files: impl Iterator<Item = (&'a Path, i64)>) -> Vec<PathBuf> {
        let files: HashMap<&Path, i64> = files.collect();
        self.entries.retain(|path, _| files.contains_key(path.as_path()));
        let mut stale: Vec<(i64, PathBuf)> = files.iter().filter(|(path, changed)| self.entries.get(**path).is_none_or(|entry| entry.changed != **changed)).map(|(path, changed)| (*changed, path.to_path_buf())).collect();
        stale.sort_by(|a, b| b.cmp(a));
        stale.into_iter().map(|(_, path)| path).collect()
    }
}

/// Somebody whose face the user has named.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Named {
    pub name: String,
    /// Faces the user said are this person, and faces they said are not.
    pub yes: Vec<Face>,
    pub no: Vec<Face>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Names(pub Vec<Named>);

/// How alike two faces have to be before Companion says they are the same person.
const ALIKE: f32 = 0.52;

impl Names {
    /// Who this looks like, and whether the user said so themselves.
    pub fn who(&self, face: &Face) -> Option<(&str, bool)> {
        let same = |known: &Vec<Face>| known.iter().any(|one| one.distance(face) < 0.01);
        if let Some(named) = self.0.iter().find(|named| same(&named.yes)) {
            return Some((&named.name, true));
        }
        let near = |named: &Named| named.yes.iter().map(|one| one.distance(face)).fold(f32::MAX, f32::min);
        let best = self.0.iter().filter(|named| !same(&named.no)).map(|named| (near(named), named)).min_by(|a, b| a.0.total_cmp(&b.0))?;
        (best.0 < ALIKE).then_some((best.1.name.as_str(), false))
    }

    pub fn name(&mut self, face: &Face, name: &str) {
        let name = name.trim();
        self.not(face, None);
        if name.is_empty() {
            return;
        }
        match self.0.iter_mut().find(|named| named.name.eq_ignore_ascii_case(name)) {
            Some(named) => {
                named.no.retain(|one| one.distance(face) >= 0.01);
                named.yes.push(face.clone());
            }
            None => self.0.push(Named { name: name.into(), yes: vec![face.clone()], no: Vec::new() }),
        }
    }

    /// This face is not that person. With no name, it is nobody that was said before.
    pub fn not(&mut self, face: &Face, name: Option<&str>) {
        for named in &mut self.0 {
            if name.is_none_or(|name| named.name.eq_ignore_ascii_case(name)) {
                named.yes.retain(|one| one.distance(face) >= 0.01);
                if name.is_some() {
                    named.no.push(face.clone());
                }
            }
        }
        self.0.retain(|named| !named.yes.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faces::Place;

    const TODAY: NaiveDate = NaiveDate::from_ymd_opt(2025, 6, 1).unwrap();

    fn page(text: &str) -> Vec<Vec<String>> {
        vec![text.lines().map(str::to_owned).collect()]
    }

    #[test]
    fn a_bill_is_found_by_what_it_means_and_its_total_is_read() {
        let mut index = Index::default();
        let mut add = |name: &str, text: &str| index.entries.insert(name.into(), Entry::read(0, &page(text), TODAY));
        add("/d/Scan 12.pdf", "Northern Power\nYour electricity and gas statement\nBill date: 12 March 2025\nLast bill £91.00\nPayments received, thank you £91.00\nElectricity used 210 units £55.10\nVAT at 5% £4.01\nTotal to pay\n£84.20\nPlease pay by 2 April 2025");
        add("/d/Scan 3.pdf", "Northern Power\nYour electricity and gas statement\nBill date: 11 December 2024\nTotal to pay £91.00");
        add("/d/Birthday.txt", "Dear Susan, thank you for the lovely flowers and the birthday cake. Love, Mum");
        add("/d/Clinic.txt", "Your appointment at the eye clinic is on Tuesday 4 March at 10.30. Please bring your glasses.");
        let bills = index.newest("what was the price on my latest energy bill");
        assert_eq!(bills[0].path, Path::new("/d/Scan 12.pdf"), "{bills:?}");
        assert!(bills.iter().all(|bill| bill.path != Path::new("/d/Birthday.txt")));
        let amount = index.entries[&bills[0].path].amount().unwrap();
        assert_eq!((amount.pence, amount.written.as_str(), amount.sure), (8420, "£84.20", true));
        assert_eq!(index.search("when is my hospital appointment", 5)[0].path, Path::new("/d/Clinic.txt"));
        assert!(index.search("tractor engine oil", 5).is_empty());
        assert_eq!(index.catch_up([(Path::new("/d/Clinic.txt"), 0), (Path::new("/d/New.txt"), 5)].into_iter()), [PathBuf::from("/d/New.txt")]);
        assert_eq!(index.entries.len(), 1);
    }

    #[test]
    fn dates_are_read_the_british_way() {
        let date = |text: &str| date_in(text, TODAY);
        assert_eq!(date("Date: 03/04/2025"), NaiveDate::from_ymd_opt(2025, 4, 3));
        assert_eq!(date("on the 3rd April 2025."), NaiveDate::from_ymd_opt(2025, 4, 3));
        assert_eq!(date("Call 0300 123 2040 about 99/99/2025"), None);
    }

    #[test]
    fn a_face_is_named_and_a_wrong_guess_is_put_right() {
        let face = |first: i8| Face { place: Place { left: 0.0, top: 0.0, width: 1.0, height: 1.0 }, numbers: std::iter::once(first).chain([10; 127]).collect() };
        let mut names = Names::default();
        names.name(&face(0), "Tom");
        assert_eq!(names.who(&face(60)), Some(("Tom", false)));
        assert_eq!(names.who(&face(0)), Some(("Tom", true)));
        names.not(&face(60), Some("Tom"));
        assert_eq!(names.who(&face(60)), None);
        names.name(&face(60), "Ben");
        assert_eq!(names.who(&face(60)), Some(("Ben", true)));
        names.name(&face(0), "");
        assert_eq!(names.0.len(), 1);
    }
}
