//! The user's own details, for filling in forms on websites. Kept only in the
//! vault. Only what a form asks for, and the user agrees to, is ever sent to it.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
#[serde(default)]
pub struct Details {
    pub title: String,
    pub first: String,
    pub last: String,
    pub email: String,
    pub mobile: String,
    pub landline: String,
    pub line1: String,
    pub line2: String,
    pub town: String,
    pub county: String,
    pub postcode: String,
    /// As it was typed. See [`birth`].
    pub born: String,
}

/// Never written into a fault report.
impl std::fmt::Debug for Details {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Details")
    }
}

/// What one box of a form is for.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Ask {
    Title,
    First,
    Last,
    /// The whole name in one box.
    Name,
    Email,
    Phone,
    Mobile,
    Landline,
    /// The whole address, without the postcode, in one box.
    Address,
    Line1,
    Line2,
    /// Only the number or name of the house, and only the road.
    House,
    Street,
    Town,
    County,
    Postcode,
    Country,
    Birth,
    Day,
    Month,
    Year,
}

/// A form on the page that these details belong in.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct Form {
    pub asks: Vec<Ask>,
    /// It wants a new password to be made up.
    pub password: bool,
    /// The longest password it takes, or 0 if it does not say.
    #[serde(default)]
    pub longest: u32,
}

/// The parts of the details as people think of them. Each can be left out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Name,
    Email,
    Phone,
    Address,
    Born,
}

impl Part {
    pub const ALL: [Self; 5] = [Self::Name, Self::Email, Self::Phone, Self::Address, Self::Born];

    pub fn name(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Email => "Email address",
            Self::Phone => "Phone number",
            Self::Address => "Address",
            Self::Born => "Date of birth",
        }
    }
}

impl Ask {
    pub fn part(self) -> Part {
        match self {
            Self::Title | Self::First | Self::Last | Self::Name => Part::Name,
            Self::Email => Part::Email,
            Self::Phone | Self::Mobile | Self::Landline => Part::Phone,
            Self::Birth | Self::Day | Self::Month | Self::Year => Part::Born,
            _ => Part::Address,
        }
    }
}

impl Details {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What goes in a box, or nothing if it is not known.
    pub fn answer(&self, ask: Ask) -> Option<String> {
        let join = |parts: &[&str], between: &str| parts.iter().map(|part| part.trim()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(between);
        let either = |first: &str, second: &str| if first.trim().is_empty() { second.to_owned() } else { first.to_owned() };
        let born = || birth(&self.born);
        let (house, street) = house_and_street(&self.line1);
        let text = match ask {
            Ask::Title => self.title.clone(),
            Ask::First => self.first.clone(),
            Ask::Last => self.last.clone(),
            Ask::Name => join(&[&self.first, &self.last], " "),
            Ask::Email => self.email.clone(),
            Ask::Mobile => either(&self.mobile, ""),
            Ask::Phone => either(&self.mobile, &self.landline),
            Ask::Landline => self.landline.clone(),
            Ask::Address => join(&[&self.line1, &self.line2, &self.town, &self.county], ", "),
            Ask::Line1 => self.line1.clone(),
            Ask::Line2 => self.line2.clone(),
            Ask::House => house.to_owned(),
            Ask::Street => street.to_owned(),
            Ask::Town => self.town.clone(),
            Ask::County => self.county.clone(),
            Ask::Postcode => self.postcode.to_uppercase(),
            // Only once there is an address for it to belong to.
            Ask::Country => if self.postcode.trim().is_empty() { String::new() } else { "United Kingdom".into() },
            Ask::Birth => born()?.format("%Y-%m-%d").to_string(),
            Ask::Day => born()?.day().to_string(),
            Ask::Month => born()?.month().to_string(),
            Ask::Year => born()?.year().to_string(),
        };
        let text = text.trim().to_owned();
        (!text.is_empty()).then_some(text)
    }

    /// Everything this form would be given for one part, in words, exactly as it
    /// would be sent. Empty when it asks for nothing that is known.
    pub fn shown(&self, form: &Form, part: Part) -> String {
        let mut asks: Vec<Ask> = Vec::new();
        for ask in form.asks.iter().copied().filter(|ask| ask.part() == part) {
            if !asks.contains(&ask) {
                asks.push(ask);
            }
        }
        if part == Part::Born {
            let Some(date) = birth(&self.born) else { return String::new() };
            return if asks.is_empty() { String::new() } else { date.format("%-d %B %Y").to_string() };
        }
        let mut said: Vec<String> = Vec::new();
        for text in asks.into_iter().filter_map(|ask| self.answer(ask)) {
            if !said.contains(&text) {
                said.push(text);
            }
        }
        said.join(if part == Part::Name { " " } else { ", " })
    }

    /// The answers for the boxes of this form, without the parts left out.
    pub fn answers(&self, form: &Form, left_out: &[Part]) -> Vec<(Ask, String)> {
        let mut answers: Vec<(Ask, String)> = Vec::new();
        for ask in form.asks.iter().copied().filter(|ask| !left_out.contains(&ask.part())) {
            if !answers.iter().any(|(known, _)| *known == ask) {
                answers.extend(self.answer(ask).map(|text| (ask, text)));
            }
        }
        answers
    }
}

/// "12a Rose Lane" and "The Cottage, Rose Lane" in two pieces.
fn house_and_street(line: &str) -> (&str, &str) {
    let line = line.trim();
    if let Some((house, street)) = line.split_once(',') {
        return (house.trim(), street.trim());
    }
    match line.split_once(' ') {
        Some((house, street)) if house.starts_with(|c: char| c.is_ascii_digit()) => (house, street.trim()),
        _ => ("", line),
    }
}

/// A date of birth in the ways people write one: "4 March 1942", "4th Mar 1942",
/// "4/3/1942" or "04.03.42". The day always comes before the month.
pub fn birth(text: &str) -> Option<NaiveDate> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let text = text.to_lowercase();
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty() && *word != "of").collect();
    let number = |word: &str| word.trim_end_matches(|c: char| c.is_alphabetic()).parse::<u32>().ok();
    let month = |word: &str| MONTHS.iter().position(|month| word.starts_with(month)).map(|index| index as u32 + 1);
    let [first, second, year] = words[..] else { return None };
    let (day, month) = match (month(first), month(second)) {
        (Some(month), None) => (number(second)?, month),
        (None, Some(month)) => (number(first)?, month),
        _ => (number(first)?, second.parse().ok()?),
    };
    let year: i32 = year.parse().ok()?;
    let this = chrono::Local::now().date_naive();
    // Nobody types "42" and means the future.
    let year = if year < 100 { if year + 2000 > this.year() - 16 { year + 1900 } else { year + 2000 } } else { year };
    NaiveDate::from_ymd_opt(year, month, day).filter(|date| *date <= this && year >= this.year() - 125)
}

/// A password nobody could guess, in letters that are hard to mix up. It has a
/// capital, a small letter, a number and a dash, as most websites insist.
pub fn new_password(longest: u32) -> io::Result<String> {
    const SMALL: &[u8] = b"abcdefghjkmnpqrstuvwxyz";
    const CAPITAL: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    const NUMBER: &[u8] = b"23456789";
    let length = if longest == 0 { 17 } else { longest.min(17) as usize };
    if length < 8 {
        return Err(io::Error::other("too short to be safe"));
    }
    let all = [SMALL, CAPITAL, NUMBER].concat();
    loop {
        let mut password = String::new();
        while password.len() < length {
            // A dash after every five, but never at the end.
            if password.len() % 6 == 5 && password.len() + 1 < length {
                password.push('-');
                continue;
            }
            let mut byte = [0u8];
            getrandom::fill(&mut byte).map_err(|_| io::Error::other("no random numbers"))?;
            // Those left over at the end would make some letters likelier.
            if usize::from(byte[0]) < 256 / all.len() * all.len() {
                password.push(char::from(all[usize::from(byte[0]) % all.len()]));
            }
        }
        if [SMALL, CAPITAL, NUMBER].iter().all(|kind| password.bytes().any(|b| kind.contains(&b))) {
            return Ok(password);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn margaret() -> Details {
        Details {
            title: "Mrs".into(), first: "Margaret".into(), last: "Hill".into(), email: "margaret@example.org".into(), mobile: "07700 900123".into(),
            line1: "12a Rose Lane".into(), town: "Leeds".into(), postcode: "ls1 4ap".into(), born: "4th March 1942".into(), ..Details::default()
        }
    }

    #[test]
    fn a_form_gets_only_what_it_asks_for_and_what_was_shown() {
        let form = Form { asks: vec![Ask::First, Ask::Last, Ask::Mobile, Ask::Line1, Ask::Line2, Ask::Postcode, Ask::Birth, Ask::First], password: true, longest: 0 };
        let me = margaret();
        assert_eq!(me.shown(&form, Part::Name), "Margaret Hill");
        assert_eq!(me.shown(&form, Part::Address), "12a Rose Lane, LS1 4AP");
        assert_eq!(me.shown(&form, Part::Born), "4 March 1942");
        assert_eq!(me.shown(&form, Part::Email), "", "it did not ask");
        let sent = me.answers(&form, &[Part::Born]);
        assert_eq!(sent.iter().map(|(ask, _)| *ask).collect::<Vec<_>>(), [Ask::First, Ask::Last, Ask::Mobile, Ask::Line1, Ask::Postcode]);
        assert_eq!((me.answer(Ask::House).unwrap(), me.answer(Ask::Street).unwrap()), ("12a".into(), "Rose Lane".into()));
        assert!(!format!("{me:?}").contains("Margaret"));
    }

    #[test]
    fn a_date_of_birth_is_read_however_it_is_written() {
        let right = NaiveDate::from_ymd_opt(1942, 3, 4);
        for text in ["4 March 1942", "4th of March, 1942", "March 4 1942", "4/3/1942", "04.03.42", "4-mar-1942"] {
            assert_eq!(birth(text), right, "{text}");
        }
        for text in ["", "1942", "31 February 1942", "4 March 2999", "4 March 1702", "soon", "4/13/1942"] {
            assert_eq!(birth(text), None, "{text}");
        }
    }

    #[test]
    fn made_passwords_are_long_different_and_fit() {
        let one = new_password(0).unwrap();
        assert_eq!(one.len(), 17);
        assert_ne!(one, new_password(0).unwrap());
        for longest in 8..24 {
            let made = new_password(longest).unwrap();
            assert!(made.len() <= longest as usize && !made.ends_with('-') && made.contains('-'), "{longest}");
        }
        assert!(new_password(6).is_err());
    }
}
