//! One dictionary for everything that is typed: which word is probably meant,
//! which one may come next, and which are not known. All of it stays on this
//! computer, and nothing is learned from what somebody writes.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{ops::Range, sync::OnceLock};

/// How many words are offered at once.
pub const OFFERED: usize = 4;

struct Entry {
    word: &'static str,
    /// In small letters, for finding it.
    key: Box<str>,
    common: i32,
    offered: bool,
    /// Such as "you:140 for:120".
    next: &'static str,
}

/// Sorted by key.
static WORDS: OnceLock<Vec<Entry>> = OnceLock::new();

fn all() -> &'static [Entry] {
    WORDS.get_or_init(|| {
        let line = |line: &'static str| {
            let mut parts = line.split('\t');
            let word = parts.next()?;
            let (word, offered) = word.strip_suffix('!').map_or((word, true), |word| (word, false));
            Some(Entry { word, key: word.to_lowercase().into(), common: parts.next()?.parse().ok()?, offered, next: parts.next().unwrap_or_default() })
        };
        let mut all: Vec<Entry> = include_str!("../data/words.txt").lines().filter_map(line).collect();
        all.sort_by(|a, b| a.key.cmp(&b.key));
        all
    })
}

/// A word that Companion never writes by itself.
pub fn is_rude(word: &str) -> bool {
    find(&word.to_lowercase()).is_some_and(|entry| !entry.offered)
}

/// Reads the words ahead of time, so that the first letter typed is not slow.
pub fn warm() {
    all();
}

fn find(key: &str) -> Option<&'static Entry> {
    let all = all();
    all.binary_search_by(|entry| (*entry.key).cmp(key)).ok().map(|at| &all[at])
}

/// The words somebody has added.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct Dictionary(pub Vec<String>);

impl Dictionary {
    /// Returns whether it was added, which it is not when it is there already.
    pub fn add(&mut self, word: &str) -> bool {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        let good = !word.is_empty() && word.chars().count() <= 40 && word.chars().all(|c| in_word(c) || c == '-' || c.is_ascii_digit());
        if !good || self.has(&word.to_lowercase()) {
            return false;
        }
        self.0.push(word.to_owned());
        self.0.sort_by_key(|word| word.to_lowercase());
        true
    }

    pub fn remove(&mut self, word: &str) {
        self.0.retain(|own| own != word);
    }

    fn has(&self, key: &str) -> bool {
        self.0.iter().any(|own| own.to_lowercase() == key)
    }
}

fn in_word(c: char) -> bool {
    c.is_alphabetic() || c == '\'' || c == '’'
}

fn plain(word: &str) -> String {
    word.to_lowercase().replace('’', "'")
}

/// Where the word that is being typed begins.
pub fn beginning(before: &str) -> usize {
    let start = before.char_indices().rev().take_while(|(_, c)| in_word(*c)).last().map_or(before.len(), |(at, _)| at);
    // An opening quotation mark is not part of the word.
    start + before[start..].len() - before[start..].trim_start_matches(['\'', '’']).len()
}

fn starts_sentence(before: &str) -> bool {
    let before = before.trim_end_matches([' ', '"', '“', '(']);
    before.is_empty() || before.ends_with(['.', '!', '?', '\n'])
}

/// Writes a word the way the one being typed was begun.
fn in_the_style_of(word: &str, typed: &str, first: bool) -> String {
    let mut letters = typed.chars().filter(|c| c.is_alphabetic());
    let large = letters.next().is_some_and(char::is_uppercase);
    if large && typed.chars().count() > 1 && letters.all(char::is_uppercase) {
        word.to_uppercase()
    } else if large || first {
        let mut letters = word.chars();
        letters.next().map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
    } else {
        word.to_owned()
    }
}

fn followers(before: &str) -> Vec<(&'static str, i32)> {
    // Nothing follows on from the sentence before.
    let trimmed = before.trim_end_matches(' ');
    let previous = plain(&trimmed[beginning(trimmed)..]);
    let next = find(&previous).map_or("", |entry| entry.next);
    next.split(' ').filter_map(|pair| pair.split_once(':')).filter_map(|(word, common)| Some((word, common.parse().ok()?))).collect()
}

/// The words that may be meant, best first, given everything before the cursor.
/// The first is the one that the Tab key puts in.
pub fn suggest(before: &str, own: &Dictionary) -> Vec<String> {
    let start = beginning(before);
    let (earlier, typed) = before.split_at(start);
    let next = if earlier.is_empty() || earlier.ends_with(' ') { followers(earlier) } else { Vec::new() };
    if typed.is_empty() {
        return next.into_iter().take(OFFERED).map(|(word, _)| word.to_owned()).collect();
    }
    // Part of an address, a price or a file name.
    if earlier.ends_with(|c: char| c.is_ascii_digit() || "@./\\_#:&=".contains(c)) && !earlier.ends_with(". ") {
        return Vec::new();
    }
    let key = plain(typed);
    let entries = all();
    let from = entries.partition_point(|entry| *entry.key < *key);
    let mut found: Vec<(i32, &str)> = entries[from..]
        .iter()
        .take_while(|entry| entry.key.starts_with(&key))
        .filter(|entry| entry.offered && entry.common > 0 && *entry.key != *key)
        .map(|entry| {
            let expected = next.iter().find(|(word, _)| *word == entry.word).map_or(0, |(_, common)| 24 + common / 8);
            (entry.common + expected, entry.word)
        })
        .collect();
    found.extend(own.0.iter().filter(|word| plain(word).starts_with(&key) && plain(word) != key).map(|word| (200, word.as_str())));
    found.sort_by(|a, b| b.cmp(a));
    let first = starts_sentence(earlier) && typed.starts_with(char::is_uppercase);
    let mut words: Vec<String> = Vec::new();
    for (_, word) in found {
        let word = in_the_style_of(word, typed, first);
        if !words.contains(&word) {
            words.push(word);
        }
        if words.len() == OFFERED {
            break;
        }
    }
    if words.is_empty() && key.chars().count() > 3 && !is_known(typed, own) {
        return correct(typed, own);
    }
    words
}

pub fn is_known(word: &str, own: &Dictionary) -> bool {
    let key = plain(word);
    let key = key.trim_matches('\'');
    let base = key.strip_suffix("'s").unwrap_or(key);
    key.is_empty() || find(key).is_some() || find(base).is_some() || own.has(key) || own.has(base)
}

/// How many slips of the finger lie between two words, when that is no more than `most`.
fn slips(a: &[char], b: &[char], most: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    let mut earlier = vec![0; b.len() + 1];
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let same = usize::from(a[i - 1] != b[j - 1]);
            row[j] = (last[j] + 1).min(row[j - 1] + 1).min(last[j - 1] + same);
            // Two letters the wrong way round is one slip.
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(earlier[j - 2] + 1);
            }
        }
        if row.iter().all(|slips| *slips > most) {
            return None;
        }
        earlier = std::mem::replace(&mut last, row);
    }
    Some(last[b.len()]).filter(|slips| *slips <= most)
}

/// What a word that is not known may have been meant to be.
pub fn correct(word: &str, own: &Dictionary) -> Vec<String> {
    let key: Vec<char> = plain(word).chars().collect();
    let most = if key.len() < 4 { 1 } else { 2 };
    if key.is_empty() || key.len() > 30 {
        return Vec::new();
    }
    let bare: String = key.iter().filter(|c| **c != '\'').collect();
    let own = own.0.iter().map(|word| (word.as_str(), plain(word), 90));
    let known = all().iter().filter(|entry| entry.offered && entry.common > 40).map(|entry| (entry.word, entry.key.to_string(), entry.common));
    let mut letters = Vec::new();
    let mut found: Vec<(i32, &str)> = own
        .chain(known)
        .filter_map(|(shown, other, common)| {
            letters.clear();
            letters.extend(other.chars());
            let slips = slips(&key, &letters, most)? as i32;
            let start = if letters.first() == key.first() { 0 } else { 22 };
            // "dont" for "don't" is hardly a slip at all.
            let mark = if other.contains('\'') && other.replace('\'', "") == bare { -60 } else { 0 };
            Some((slips * 46 + start + mark - common, shown))
        })
        .collect();
    found.sort();
    found.into_iter().take(OFFERED).map(|(_, found)| in_the_style_of(found, word, false)).collect()
}

/// Where the words are that may be spelt wrongly.
pub fn unknown(text: &str, own: &Dictionary) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    for piece in text.split_inclusive(char::is_whitespace) {
        let start = at;
        at += piece.len();
        // Web and email addresses, file names and numbers are left alone.
        let inner = piece.trim_matches(|c: char| !c.is_alphanumeric());
        if inner.contains(['@', '/', '\\', '_']) || inner.contains('.') && !inner.contains("..") || inner.contains(|c: char| c.is_numeric()) {
            continue;
        }
        let mut from = 0;
        while let Some(begin) = piece[from..].find(char::is_alphabetic).map(|at| at + from) {
            let end = piece[begin..].find(|c| !in_word(c)).map_or(piece.len(), |at| at + begin);
            let word = piece[begin..end].trim_end_matches(['\'', '’']);
            from = end;
            let large = word.starts_with(char::is_uppercase);
            // Names of people and places are not in any dictionary.
            let name = large && !starts_sentence(&text[..start + begin]) || word.chars().count() > 1 && word.chars().all(|c| !c.is_lowercase());
            if !name && word.chars().count() > 1 && !is_known(word, own) {
                found.push(start + begin..start + begin + word.len());
            }
        }
    }
    found
}

/// Which box something was looked for in.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Where {
    Web,
    Home,
    Files,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Search {
    pub place: Where,
    pub text: String,
    pub times: u32,
    pub last: DateTime<Utc>,
}

/// A page that has been open.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Visit {
    pub name: String,
    pub address: String,
    pub times: u32,
    pub last: DateTime<Utc>,
}

/// What has been looked for, so that it can be offered again.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Before {
    pub searches: Vec<Search>,
    pub visits: Vec<Visit>,
}

const KEPT: usize = 300;

/// Often and lately both count.
fn worth(times: u32, last: DateTime<Utc>, now: DateTime<Utc>) -> f64 {
    f64::from(times).ln_1p() - (now - last).num_days().max(0) as f64 / 30.0
}

/// Whether every word typed begins a word in this text.
pub fn fits(text: &str, typed: &str) -> bool {
    let text = text.to_lowercase();
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric() && c != '\'').collect();
    let typed = typed.to_lowercase();
    text.starts_with(typed.trim()) || typed.split_whitespace().all(|part| words.iter().any(|word| word.starts_with(part)))
}

impl Before {
    pub fn searched(&mut self, place: Where, text: &str, now: DateTime<Utc>) {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        // Long numbers may be a card or an account.
        let digits = text.chars().filter(char::is_ascii_digit).count();
        if text.is_empty() || text.chars().count() > 120 || digits > 6 {
            return;
        }
        if let Some(old) = self.searches.iter_mut().find(|old| old.place == place && old.text.eq_ignore_ascii_case(&text)) {
            (old.times, old.last) = (old.times + 1, now);
        } else {
            self.searches.push(Search { place, text, times: 1, last: now });
        }
        self.searches.sort_by_key(|search| std::cmp::Reverse(search.last));
        self.searches.truncate(KEPT);
    }

    /// Only the site and the page are kept, and not what comes after a question
    /// mark, which often says who somebody is.
    pub fn visited(&mut self, name: &str, address: &str, now: DateTime<Utc>) {
        let address = address.split(['?', '#']).next().unwrap_or_default();
        let Some(host) = crate::browse::host(address) else { return };
        // A search is remembered by its words instead.
        if address.ends_with("/search") || address.len() > 200 {
            return;
        }
        let name: String = if name.trim().is_empty() { host.trim_start_matches("www.").to_owned() } else { name.trim().chars().take(80).collect() };
        if let Some(old) = self.visits.iter_mut().find(|old| old.address == address) {
            (old.name, old.times, old.last) = (name, old.times + 1, now);
        } else {
            self.visits.push(Visit { name, address: address.to_owned(), times: 1, last: now });
        }
        self.visits.sort_by_key(|visit| std::cmp::Reverse(visit.last));
        self.visits.truncate(KEPT);
    }

    pub fn searches(&self, place: Where, typed: &str, now: DateTime<Utc>) -> Vec<String> {
        let mut found: Vec<&Search> = self.searches.iter().filter(|old| old.place == place && fits(&old.text, typed) && !old.text.eq_ignore_ascii_case(typed.trim())).collect();
        found.sort_by(|a, b| worth(b.times, b.last, now).total_cmp(&worth(a.times, a.last, now)));
        found.into_iter().map(|old| old.text.clone()).collect()
    }

    pub fn visits(&self, typed: &str, now: DateTime<Utc>) -> Vec<Visit> {
        let mut found: Vec<&Visit> = self.visits.iter().filter(|old| fits(&old.name, typed) || fits(old.address.trim_start_matches("https://").trim_start_matches("www."), typed)).collect();
        found.sort_by(|a, b| worth(b.times, b.last, now).total_cmp(&worth(a.times, a.last, now)));
        found.into_iter().cloned().collect()
    }

    pub fn forget(&mut self, place: Where, text: &str) {
        self.searches.retain(|old| old.place != place || old.text != text);
    }

    pub fn forget_visit(&mut self, address: &str) {
        self.visits.retain(|old| old.address != address);
    }

    pub fn forget_web(&mut self) {
        self.visits.clear();
        self.searches.retain(|old| old.place != Where::Web);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own() -> Dictionary {
        Dictionary::default()
    }

    #[test]
    fn words_are_finished_and_the_next_one_is_offered() {
        let first = |before: &str| suggest(before, &own()).first().cloned().unwrap_or_default();
        assert_eq!(first("Happy birt"), "birthday");
        assert_eq!(first("I am looking forw"), "forward");
        assert_eq!(first("Tomor"), "Tomorrow");
        assert_eq!(first("GARDE"), "GARDEN");
        assert!(suggest("Thank ", &own()).contains(&"you".to_owned()));
        assert!(suggest("Thank you.", &own()).is_empty());
        // A slip in the middle of a word is mended.
        assert_eq!(first("I will recieve"), "receive");
        // Addresses and prices are nobody's words.
        assert!(suggest("www.gard", &own()).is_empty() && suggest("margaret@gma", &own()).is_empty() && suggest("£12.50p", &own()).is_empty());
        for rude in ["fuc", "shi", "por"] {
            assert!(suggest(rude, &own()).iter().all(|word| !word.starts_with("fuck") && !word.starts_with("shit") && !word.starts_with("porn")), "{rude}");
        }
    }

    #[test]
    fn slips_are_found_and_mended() {
        let text = "Dear Siobhan, I hvae recieved teh colour chart. It’s at www.exmaple.com, and I dont mind. Hwo are you? NHS 2nd";
        let wrong: Vec<&str> = unknown(text, &own()).into_iter().map(|range| &text[range]).collect();
        assert_eq!(wrong, ["hvae", "recieved", "teh", "dont", "Hwo"]);
        let best = |word: &str| correct(word, &own()).first().cloned().unwrap_or_default();
        assert_eq!([best("hvae"), best("recieved"), best("teh"), best("dont"), best("Hwo")], ["have", "received", "the", "don't", "How"]);
        assert_eq!([best("color"), best("definately"), best("tommorow"), best("neccessary")], ["colour", "definitely", "tomorrow", "necessary"]);
    }

    #[test]
    fn added_words_are_known_and_offered() {
        let mut own = own();
        assert!(!is_known("zumbafit", &own));
        assert!(own.add(" Zumbafit. ") && !own.add("zumbafit") && !own.add("two words") && !own.add("…"));
        assert!(is_known("zumbafit", &own) && is_known("Zumbafit's", &own));
        assert_eq!(suggest("I go to zumb", &own)[0], "Zumbafit");
        own.remove("Zumbafit");
        assert!(own.0.is_empty());
    }

    #[test]
    fn earlier_searches_come_back_without_anything_private() {
        let now = Utc::now();
        let mut before = Before::default();
        before.searched(Where::Web, "roses  for shade", now - chrono::Duration::days(90));
        for _ in 0..3 {
            before.searched(Where::Web, "Rose pruning", now);
        }
        before.searched(Where::Web, "4929 1234 5678 9012", now);
        before.searched(Where::Home, "rosemary's photos", now);
        assert_eq!(before.searches(Where::Web, "ros", now), ["Rose pruning", "roses for shade"]);
        assert_eq!(before.searches(Where::Web, "shade", now), ["roses for shade"]);
        assert!(before.searches(Where::Web, "4929", now).is_empty());
        before.visited("BBC News", "https://www.bbc.co.uk/news?user=margaret", now);
        before.visited("Results", "https://www.google.com/search?q=x", now);
        assert_eq!(before.visits("bbc", now)[0].address, "https://www.bbc.co.uk/news");
        assert_eq!(before.visits.len(), 1);
        before.forget_web();
        assert!(before.visits.is_empty() && before.searches.len() == 1);
    }

    #[test]
    fn it_is_quick_enough_for_every_key() {
        warm();
        let start = std::time::Instant::now();
        for _ in 0..20 {
            suggest("I a", &own());
        }
        correct("definately", &own());
        assert!(start.elapsed().as_millis() < 1500, "{:?}", start.elapsed());
        eprintln!("twenty suggestions and one correction: {:?}", start.elapsed());
    }
}
