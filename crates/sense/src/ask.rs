//! Questions that can be answered here, from what is on this computer, without
//! any AI service.

use crate::index::{month, telling};
use crate::meaning::words;
use chrono::{Datelike, NaiveDate};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Photographs of somebody, from some time, or of somewhere.
    Photos { who: Who, from: Option<(NaiveDate, NaiveDate)>, about: Vec<String> },
    /// Folders of photographs, one for each person or year.
    Organise { who: Who },
    /// How much something was.
    Price { about: String, latest: bool },
    /// Something that a letter or document says.
    Fact { about: String, latest: bool },
    /// Something in the user's email.
    Email { about: String },
    /// Something in the user's own money records.
    Spent { about: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Who {
    /// The names of people whose faces are known.
    pub names: Vec<String>,
    /// Said, but nobody is known by it, such as "grandson".
    pub unknown: Option<String>,
}

/// Somebody the user knows: their name, and what they are, such as "grandson".
pub struct Known<'a> {
    pub name: &'a str,
    pub who: &'a str,
    pub has_face: bool,
}

const RELATIONS: [(&str, &[&str]); 9] = [
    ("grandchildren", &["grandson", "granddaughter", "grandchild"]),
    ("grandkids", &["grandson", "granddaughter", "grandchild"]),
    ("grandchild", &["grandson", "granddaughter", "grandchild"]),
    ("children", &["son", "daughter", "child"]),
    ("kids", &["son", "daughter", "child"]),
    ("parents", &["mother", "father", "mum", "dad", "mam"]),
    ("mum", &["mother", "mum", "mam"]),
    ("dad", &["father", "dad"]),
    ("family", &["son", "daughter", "child", "wife", "husband", "brother", "sister", "mother", "father", "mum", "dad"]),
];
const SINGLE: [&str; 21] = [
    "grandson", "granddaughter", "son", "daughter", "wife", "husband", "brother", "sister", "mother", "father", "niece", "nephew", "cousin", "aunt", "uncle", "friend", "neighbour", "carer", "partner", "grandad", "grandma",
];

fn who(said: &[String], known: &[Known]) -> (Who, Vec<String>) {
    let (mut found, mut used) = (Who::default(), Vec::new());
    let mut unknown = None;
    for word in said {
        let one = word.strip_suffix('s').filter(|one| SINGLE.contains(one)).unwrap_or(word);
        let kinds: Vec<&str> = match RELATIONS.iter().find(|(name, _)| *name == word) {
            Some((_, kinds)) => kinds.to_vec(),
            None if SINGLE.contains(&one) => vec![one],
            None => Vec::new(),
        };
        let mut matches: Vec<&Known> = known.iter().filter(|person| person.name.split_whitespace().next().is_some_and(|first| first.eq_ignore_ascii_case(word))).collect();
        if matches.is_empty() {
            // "Grandson" must not be taken for "son".
            matches = known.iter().filter(|person| words(person.who).any(|is| kinds.contains(&is.as_str()))).collect();
        }
        if matches.is_empty() && kinds.is_empty() {
            continue;
        }
        used.push(word.clone());
        let before = found.names.len();
        for person in matches.iter().filter(|person| person.has_face) {
            if !found.names.iter().any(|name| name == person.name) {
                found.names.push(person.name.to_owned());
            }
        }
        if found.names.len() == before {
            unknown = Some(matches.first().map_or_else(|| word.clone(), |person| person.name.to_owned()));
        }
    }
    if found.names.is_empty() {
        found.unknown = unknown;
    }
    (found, used)
}

/// The days that are meant, and the words that said so.
fn when(said: &[String], today: NaiveDate) -> (Option<(NaiveDate, NaiveDate)>, Vec<String>) {
    let whole = |year: i32| Some((NaiveDate::from_ymd_opt(year, 1, 1)?, NaiveDate::from_ymd_opt(year, 12, 31)?));
    let within = |year: i32, from: u32, to: u32| Some((NaiveDate::from_ymd_opt(year, from, 1)?, NaiveDate::from_ymd_opt(year + i32::from(to < from), to % 12 + 1, 1)?.pred_opt().filter(|_| to != 12).or_else(|| NaiveDate::from_ymd_opt(year, 12, 31))?));
    let year = said.iter().find_map(|word| word.trim_end_matches('s').parse::<i32>().ok().filter(|year| (1900..=today.year()).contains(year)));
    let has = |word: &str| said.iter().any(|other| other == word);
    let named = said.iter().find_map(|word| month(word).filter(|_| word != "may" || year.is_some()));
    let season = [("spring", 3, 5), ("summer", 6, 8), ("autumn", 9, 11), ("christmas", 12, 12)].into_iter().find(|(name, ..)| has(name));
    // Without a year it is the last one that has begun.
    let latest = |from: u32| if from <= today.month() { today.year() } else { today.year() - 1 };
    let mut used: Vec<String> = said.iter().filter(|word| word.trim_end_matches('s').parse::<i32>().is_ok() || month(word) == named && named.is_some()).cloned().collect();
    let days = match (named, season, year) {
        (Some(month), _, year) => within(year.unwrap_or_else(|| latest(month)), month, month),
        (_, Some((name, from, to)), year) => {
            used.push(name.into());
            within(year.unwrap_or_else(|| latest(from)), from, to)
        }
        (.., Some(year)) => whole(year),
        _ if has("year") && has("last") => whole(today.year() - 1),
        _ if has("year") && has("this") => whole(today.year()),
        _ if has("today") => Some((today, today)),
        _ => None,
    };
    used.extend(["year", "last", "this", "today"].map(str::to_owned));
    (days, used)
}

/// None when it isn't about anything on this computer.
pub fn understand(text: &str, known: &[Known], today: NaiveDate) -> Option<Ask> {
    let said: Vec<String> = words(text).collect();
    let has = |list: &[&str]| said.iter().any(|word| list.contains(&word.as_str()));
    let begins = |list: &[&str]| said.first().is_some_and(|word| list.contains(&word.as_str()));
    let latest = has(&["latest", "last", "newest", "recent"]);
    let telling = telling(text);
    if has(&["photo", "photos", "photograph", "photographs", "picture", "pictures", "snaps"]) && !has(&["take", "edit", "crop", "brighten", "print", "send", "email", "copy", "delete"]) {
        let (who, used) = who(&said, known);
        if has(&["organise", "organize", "sort", "tidy", "arrange", "group"]) {
            return Some(Ask::Organise { who });
        }
        let (from, dated) = when(&said, today);
        let plain = ["photo", "photos", "photograph", "photographs", "picture", "pictures", "snaps", "open", "taken", "every", "old"];
        let about: Vec<String> = telling.into_iter().filter(|word| !used.contains(word) && !dated.contains(word) && !plain.contains(&word.as_str()) && word.trim_end_matches("s'").len() > 1).collect();
        // Just "show my pictures" opens Pictures.
        return (who != Who::default() || from.is_some() || !about.is_empty()).then_some(Ask::Photos { who, from, about });
    }
    if has(&["email", "emails", "emailed"]) && !begins(&["write", "send", "open", "read", "show"]) || has(&["email", "emails"]) && has(&["from", "about"]) && !begins(&["write", "send"]) {
        let about = telling.into_iter().filter(|word| !word.starts_with("email")).collect::<Vec<_>>().join(" ");
        return (!about.is_empty()).then_some(Ask::Email { about });
    }
    let mine = has(&["my", "our", "me", "i", "we"]);
    if has(&["spend", "spent"]) && has(&["on"]) {
        let about: Vec<String> = telling.into_iter().filter(|word| !["spend", "spent", "month", "week", "year"].contains(&word.as_str())).collect();
        return (!about.is_empty()).then(|| Ask::Spent { about: about.join(" ") });
    }
    let paper = has(&["bill", "bills", "letter", "letters", "document", "documents", "statement", "invoice", "receipt", "policy", "contract", "insurance", "appointment", "quote", "will", "report", "note", "notes", "form"]);
    let price = has(&["price", "cost", "total", "amount", "owe"]) || has(&["much"]) && has(&["how"])
        // "What was my electricity bill?" is about the money, and "what does it say" is not.
        || begins(&["what", "whats", "what's"]) && has(&["bill", "bills"]) && !has(&["say", "says", "about", "for", "from", "when", "day", "date", "due"]);
    let about = || telling.iter().filter(|word| !["price", "cost", "total", "amount", "owe", "pay", "paid"].contains(&word.as_str())).cloned().collect::<Vec<_>>().join(" ");
    if price && mine && paper {
        return Some(Ask::Price { about: about(), latest });
    }
    let asking = begins(&["what", "whats", "what's", "when", "whens", "when's", "who", "where", "which", "did", "does", "do", "is", "was", "how"]);
    (asking && mine && paper && !telling.is_empty()).then(|| Ask::Fact { about: telling.join(" "), latest })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyday_questions_are_understood() {
        let today = NaiveDate::from_ymd_opt(2025, 6, 10).unwrap();
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let known = [Known { name: "Tom Hill", who: "grandson", has_face: true }, Known { name: "Susan", who: "my daughter", has_face: true }, Known { name: "Ravi", who: "son", has_face: false }];
        let ask = |text: &str| understand(text, &known, today);
        let photos = |names: &[&str], unknown: Option<&str>, from, about: &[&str]| {
            Some(Ask::Photos { who: Who { names: names.iter().map(|n| (*n).into()).collect(), unknown: unknown.map(Into::into) }, from, about: about.iter().map(|a| (*a).into()).collect() })
        };
        assert_eq!(ask("I want to see a photo of my grandson"), photos(&["Tom Hill"], None, None, &[]));
        assert_eq!(ask("Can I see photos from 2015?"), photos(&[], None, Some((day(2015, 1, 1), day(2015, 12, 31))), &[]));
        assert_eq!(ask("pictures of Susan in Wales last summer"), photos(&["Susan"], None, Some((day(2025, 6, 1), day(2025, 8, 31))), &["wales"]));
        assert_eq!(ask("photos of Tom from December 2019"), photos(&["Tom Hill"], None, Some((day(2019, 12, 1), day(2019, 12, 31))), &[]));
        assert_eq!(ask("a photo of my niece"), photos(&[], Some("niece"), None, &[]));
        assert_eq!(ask("photos of Ravi"), photos(&[], Some("Ravi"), None, &[]));
        assert_eq!(ask("show my pictures"), None);
        assert_eq!(ask("Can you organise photos of my children?"), Some(Ask::Organise { who: Who { names: vec!["Susan".into()], unknown: None } }));
        assert_eq!(ask("What was the price on my latest energy bill?"), Some(Ask::Price { about: "energy bill".into(), latest: true }));
        assert_eq!(ask("what was my electricity bill"), Some(Ask::Price { about: "electricity bill".into(), latest: false }));
        assert!(matches!(ask("what does my electricity bill say"), Some(Ask::Fact { .. })));
        assert_eq!(ask("when is my hospital appointment"), Some(Ask::Fact { about: "hospital appointment".into(), latest: false }));
        assert_eq!(ask("Did I get an email from the surgery?"), Some(Ask::Email { about: "surgery".into() }));
        assert_eq!(ask("how much did I spend on food"), Some(Ask::Spent { about: "food".into() }));
        assert_eq!(ask("what is the capital of France"), None);
        assert_eq!(ask("write an email to Susan"), None);
    }
}
