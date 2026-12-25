//! The user's contacts: who they are, how to reach them, when their birthday is,
//! and where their video calls are.

use crate::{browse::host, calendar::MONTHS, intent::words};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

/// A birthday. The year is often not known.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Born {
    pub day: u32,
    pub month: u32,
    #[serde(default)]
    pub year: Option<i32>,
}

impl Born {
    /// Reads "5 March 1950", "March 5th", "5/3/50" or "5.3.1950". The day comes
    /// before the month, as it does in Britain.
    pub fn read(typed: &str, today: NaiveDate) -> Option<Self> {
        let typed = typed.to_lowercase();
        let parts: Vec<&str> = typed.split(|c: char| !c.is_alphanumeric()).filter(|part| !part.is_empty() && *part != "of").collect();
        let number = |part: &str| ["st", "nd", "rd", "th"].iter().find_map(|end| part.strip_suffix(end)).unwrap_or(part).parse::<u32>().ok();
        let named = |part: &str| MONTHS.iter().position(|month| part.len() >= 3 && month.starts_with(part)).map(|index| index as u32 + 1);
        let (day, month) = match (named(parts.first()?), named(parts.get(1)?)) {
            (Some(month), None) => (number(parts[1])?, month),
            (None, Some(month)) => (number(parts[0])?, month),
            _ => (number(parts[0])?, number(parts[1])?),
        };
        let year = match parts[2..] {
            [] => None,
            [year] => {
                let short = year.len() == 2;
                let year = year.parse::<i32>().ok()?;
                Some(if !short { year } else if year + 2000 > today.year() { year + 1900 } else { year + 2000 })
            }
            _ => return None,
        };
        let born = Self { day, month, year };
        let first = born.first()?;
        (year.is_none() || first <= today && first.year() > today.year() - 125).then_some(born)
    }

    /// The day itself. Without a year it is put in 2000, which had a 29 February.
    pub fn first(self) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(self.year.unwrap_or(2000), self.month, self.day)
    }

    /// The next birthday, today included.
    pub fn next(self, today: NaiveDate) -> Option<NaiveDate> {
        let within = |year| NaiveDate::from_ymd_opt(year, self.month, self.day).or_else(|| NaiveDate::from_ymd_opt(year, self.month, self.day.checked_sub(1)?));
        within(today.year()).filter(|date| *date >= today).or_else(|| within(today.year() + 1))
    }

    /// How old they are on their birthday in that year.
    pub fn turns(self, on: NaiveDate) -> Option<i32> {
        self.year.map(|year| on.year() - year).filter(|age| *age > 0)
    }

    /// "5 March 1950", which can also be typed.
    pub fn said(self) -> String {
        let month = self.first().map(|date| date.format("%B").to_string()).unwrap_or_default();
        self.year.map_or_else(|| format!("{} {month}", self.day), |year| format!("{} {month} {year}", self.day))
    }
}

/// How somebody is related to somebody else in the list: "husband" of person 3.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Tie {
    pub to: u64,
    pub how: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct Person {
    pub id: u64,
    pub name: String,
    /// Such as "daughter" or "next door".
    pub who: String,
    /// The telephone at home.
    pub phone: String,
    pub mobile: String,
    /// The one that is written to first.
    pub email: String,
    pub more_emails: Vec<String>,
    /// Where they live, on one line with commas.
    pub address: String,
    pub born: Option<Born>,
    /// The year alone, when that is all that is known.
    pub born_in: Option<i32>,
    /// Somebody who has died is on the family tree, and nowhere else.
    pub gone: bool,
    pub died: Option<i32>,
    pub ties: Vec<Tie>,
    /// The address of the video room they share.
    pub room: String,
    /// Somebody who may be asked when the computer is being difficult.
    pub helper: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct People(pub Vec<Person>);

/// What was asked about somebody in the list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Want {
    /// How to reach them: a number or an address.
    Reach,
    Birthday,
    /// An email to them.
    Write,
}

impl Person {
    pub fn first_name(&self) -> &str {
        let mut names = self.name.split_whitespace();
        let first = names.next().unwrap_or_default();
        // "Mrs Patel" is not called Mrs.
        if is_title(first) && names.next().is_some() { &self.name } else { first }
    }

    pub fn is_living(&self) -> bool {
        !self.gone && self.died.is_none()
    }

    /// "1938 – 2019" or "Born 1941", as on a family tree. Empty when no year is known.
    pub fn years(&self) -> String {
        match (self.born.and_then(|born| born.year).or(self.born_in), self.died) {
            (Some(born), Some(died)) => format!("{born} – {died}"),
            (Some(born), None) => format!("Born {born}"),
            (None, Some(died)) => format!("Died {died}"),
            (None, None) => String::new(),
        }
    }

    /// The number to ring first.
    pub fn number(&self) -> &str {
        if self.mobile.is_empty() { &self.phone } else { &self.mobile }
    }

    pub fn emails(&self) -> impl Iterator<Item = &str> {
        std::iter::once(&self.email).chain(&self.more_emails).map(String::as_str).filter(|email| !email.is_empty())
    }

    /// Whether what is typed is in anything that is kept about them.
    pub fn matches(&self, typed: &str) -> bool {
        let digits = |text: &str| text.chars().filter(char::is_ascii_digit).collect::<String>();
        let number = digits(typed);
        let is_number = number.len() > 2 && !typed.chars().any(char::is_alphabetic);
        is_number && [&self.phone, &self.mobile].iter().any(|known| digits(known).contains(&number))
            || crate::words::fits(&format!("{} {} {}", self.name, self.who, self.address), typed)
            || self.emails().any(|email| crate::words::fits(email, typed))
    }
}

fn is_title(word: &str) -> bool {
    ["mr", "mrs", "ms", "miss", "dr", "doctor", "rev", "reverend", "sir", "lady", "father", "sister", "aunt", "auntie", "uncle"].contains(&word.trim_end_matches('.').to_lowercase().as_str())
}

/// A British number with spaces in it, which is easier to read out and to dial.
/// Anything else is left as it was typed.
pub fn spaced(number: &str) -> String {
    let plain = number.len() == 11 && number.starts_with('0') && number.chars().all(|c| c.is_ascii_digit());
    if plain { format!("{} {} {}", &number[..5], &number[5..8], &number[8..]) } else { number.to_owned() }
}

/// The services that people make video rooms with. Only these are opened with
/// the camera on.
const ROOMS: [(&str, &str); 11] = [
    ("meet.google.com", "Google Meet"),
    ("zoom.us", "Zoom"),
    ("zoom.com", "Zoom"),
    ("teams.microsoft.com", "Microsoft Teams"),
    ("teams.live.com", "Microsoft Teams"),
    ("teams.cloud.microsoft", "Microsoft Teams"),
    ("facetime.apple.com", "FaceTime"),
    ("whereby.com", "Whereby"),
    ("meet.jit.si", "Jitsi"),
    ("8x8.vc", "Jitsi"),
    ("webex.com", "Webex"),
];

/// Which service a link to a video call belongs to, if it is one we know. The
/// name has to be the whole end of the address, so a copy is not taken for it.
pub fn room_service(address: &str) -> Option<&'static str> {
    let address = address.trim();
    let site = address.starts_with("https://").then(|| host(address))??.to_lowercase();
    ROOMS.iter().find(|(known, _)| site == *known || site.strip_suffix(known).is_some_and(|before| before.ends_with('.'))).map(|(_, name)| *name)
}

/// The first link to a video call in some writing, such as an email.
pub fn find_room(text: &str) -> Option<String> {
    let cut = |word: &str| word.trim_end_matches(['.', ',', ';', ':', ')', ']', '>', '”', '"', '\'']).to_owned();
    text.split(|c: char| c.is_whitespace() || c == '<' || c == '(').map(cut).find(|word| room_service(word).is_some())
}

/// What a link has to be before it is kept.
pub fn tidy_room(address: &str) -> Result<String, &'static str> {
    let address = address.trim();
    if address.is_empty() {
        return Ok(String::new());
    }
    let address = if address.contains("://") { address.to_owned() } else { format!("https://{address}") };
    room_service(&address).map(|_| address).ok_or("I don't know that video service. It can be a link from Zoom, Google Meet, FaceTime, Microsoft Teams, Webex, Whereby, Signal or Jitsi.")
}

/// The page that joins without an app being needed.
pub fn joining(address: &str) -> String {
    let Some((start, rest)) = address.split_once("/j/") else { return address.to_owned() };
    if room_service(address) == Some("Zoom") { format!("{start}/wc/join/{rest}") } else { address.to_owned() }
}

impl People {
    pub fn get(&self, id: u64) -> Option<&Person> {
        self.0.iter().find(|person| person.id == id)
    }

    /// Puts what an older version kept in its place: it had one box for every number.
    pub fn settled(mut self) -> Self {
        for person in &mut self.0 {
            let start: String = person.phone.chars().filter(|c| !c.is_whitespace()).take(4).collect();
            if person.mobile.is_empty() && (start.starts_with("07") || start == "+447") {
                person.mobile = std::mem::take(&mut person.phone);
            }
        }
        self.sort();
        self
    }

    fn sort(&mut self) {
        self.0.sort_by_key(|person| person.name.to_lowercase());
    }

    /// Adds somebody, or puts the changes in their place.
    pub fn keep(&mut self, mut person: Person) -> u64 {
        for text in [&mut person.name, &mut person.who, &mut person.phone, &mut person.mobile, &mut person.email, &mut person.address, &mut person.room].into_iter().chain(&mut person.more_emails) {
            *text = text.trim().to_owned();
        }
        person.more_emails.retain(|email| !email.is_empty());
        if person.email.is_empty() && !person.more_emails.is_empty() {
            person.email = person.more_emails.remove(0);
        }
        let id = person.id;
        match self.0.iter_mut().find(|known| known.id == id && id != 0) {
            Some(known) => *known = person,
            None => {
                person.id = self.0.iter().map(|person| person.id).max().unwrap_or(0) + 1;
                let id = person.id;
                self.0.push(person);
                self.sort();
                return id;
            }
        }
        self.sort();
        id
    }

    pub fn remove(&mut self, id: u64) {
        self.0.retain(|person| person.id != id);
        for person in &mut self.0 {
            person.ties.retain(|tie| tie.to != id);
        }
    }

    /// Everybody who can be rung, written to or have a birthday.
    pub fn living(&self) -> impl Iterator<Item = &Person> {
        self.0.iter().filter(|person| person.is_living())
    }

    pub fn helpers(&self) -> impl Iterator<Item = &Person> {
        self.living().filter(|person| person.helper)
    }

    pub fn with_email(&self, address: &str) -> Option<&Person> {
        self.living().find(|person| person.emails().any(|email| email.eq_ignore_ascii_case(address.trim())))
    }

    /// Everybody related to this person, each with a line such as "Tom is Anna's son".
    pub fn family(&self, id: u64) -> Vec<(u64, String)> {
        let line = |person: &Person, tie: &Tie| Some(format!("{} is {}'s {}", person.first_name(), self.get(tie.to)?.first_name(), tie.how));
        let mut all = Vec::new();
        for person in &self.0 {
            for tie in person.ties.iter().filter(|tie| person.id == id || tie.to == id) {
                all.extend(line(person, tie).map(|line| (if person.id == id { tie.to } else { person.id }, line)));
            }
        }
        all
    }

    /// How somebody is known to the user, as on a family tree: "Your daughter",
    /// "Friend from church", or "Tom's wife" when only that is known.
    pub fn relation(&self, id: u64) -> String {
        let Some(person) = self.get(id) else { return String::new() };
        let who = person.who.trim();
        let word = who.strip_prefix("My ").or_else(|| who.strip_prefix("my ")).unwrap_or(who);
        const CLOSE: [&str; 13] = ["mother", "father", "mum", "dad", "husband", "wife", "partner", "brother", "sister", "son", "daughter", "child", "parent"];
        if CLOSE.iter().any(|close| word.eq_ignore_ascii_case(close)) {
            return format!("Your {}", word.to_lowercase());
        }
        if !who.is_empty() {
            return who.to_owned();
        }
        let tie = person.ties.iter().find_map(|tie| Some(format!("{}'s {}", self.get(tie.to)?.first_name(), tie.how)));
        tie.unwrap_or_default()
    }

    /// Somebody mentioned in a request, such as "call Anna" or "ring my daughter".
    pub fn mentioned(&self, text: &str) -> Option<&Person> {
        let said: Vec<String> = words(text).into_iter().map(|word| word.trim_end_matches("'s").trim_end_matches("’s").to_owned()).collect();
        let all = |names: &[String]| !names.is_empty() && names.iter().all(|name| name.len() > 1 && said.contains(name));
        let named = |person: &&Person| words(&person.name);
        // The whole name first, for when there are two Annas.
        self.living().find(|person| all(&named(person))).or_else(|| {
            self.living().find(|person| named(person).iter().find(|name| !is_title(name)).is_some_and(|first| all(std::slice::from_ref(first))))
        }).or_else(|| self.living().find(|person| all(&words(&person.who))))
    }

    /// Reads "what is Anna's phone number", "when is Tom's birthday" and "email Susan".
    pub fn asked(&self, text: &str) -> Option<(u64, Want)> {
        let said = words(text);
        let has = |options: &[&str]| said.iter().any(|word| options.contains(&word.as_str()));
        if said.len() > 10 || has(&["photo", "photos", "picture", "pictures", "letter", "document", "file", "bill", "remind", "add", "from"]) {
            return None;
        }
        let first = said.first()?.as_str();
        let question = matches!(first, "what" | "what's" | "what’s" | "when" | "when's" | "when’s" | "where" | "where's" | "how" | "find" | "show" | "tell" | "give");
        let want = if has(&["birthday", "born"]) && question || said.starts_with(&["how".into(), "old".into()]) {
            Want::Birthday
        } else if matches!(first, "email" | "write" | "send") && has(&["email"]) && !has(&["address"]) {
            Want::Write
        } else if matches!(first, "contact" | "text" | "message") || has(&["phone", "telephone", "mobile", "landline", "number", "address"]) || has(&["where", "where's"]) && has(&["live", "lives"]) {
            Want::Reach
        } else {
            return None;
        };
        self.mentioned(text).map(|person| (person.id, want))
    }
}

/// The email that asks a helper for help. `facts` is about the computer, and the
/// user has read it before it goes.
pub fn asking(helper: &str, me: &str, trouble: &str, facts: Option<&[String]>) -> String {
    let first = helper.split_whitespace().next().unwrap_or("there");
    let mut letter = format!("Hello {first},\n\nPlease could you help me with my computer when you have a moment?\n\n{}\n", trouble.trim());
    if let Some(facts) = facts {
        letter += "\nThis is how my computer is now. Companion wrote this part:\n";
        for fact in facts {
            letter += &format!("- {fact}\n");
        }
    }
    letter += "\nThank you";
    if !me.trim().is_empty() {
        letter += &format!(",\n{}", me.trim());
    }
    letter
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_video_rooms_get_the_camera() {
        assert_eq!(room_service("https://us02web.zoom.us/j/123?pwd=a"), Some("Zoom"));
        assert_eq!(room_service("https://meet.google.com/abc-defg-hij"), Some("Google Meet"));
        for wrong in ["http://zoom.us/j/1", "https://zoom.us.example.com/j/1", "https://notzoom.us/j/1", "https://example.com/zoom.us", "zoom.us/j/1", "https://zoom.us@example.com/"] {
            assert_eq!(room_service(wrong), None, "{wrong}");
        }
        assert_eq!(tidy_room(" zoom.us/j/1 ").unwrap(), "https://zoom.us/j/1");
        assert!(tidy_room("https://example.com").is_err());
        assert_eq!(joining("https://us02web.zoom.us/j/123?pwd=a"), "https://us02web.zoom.us/wc/join/123?pwd=a");
        assert_eq!(find_room("Join us here: <https://meet.google.com/abc-defg-hij>.").as_deref(), Some("https://meet.google.com/abc-defg-hij"));
    }

    #[test]
    fn people_are_kept_and_found_by_name() {
        let mut people = People::default();
        let ann = people.keep(Person { name: "Ann Smith ".into(), who: "neighbour".into(), ..Person::default() });
        let bob = people.keep(Person { name: "Bob".into(), who: "son".into(), helper: true, ..Person::default() });
        assert_eq!(people.0.iter().map(|person| person.id).collect::<Vec<_>>(), [ann, bob]);
        assert_eq!(people.mentioned("please ring Ann").map(|person| person.id), Some(ann));
        assert_eq!(people.mentioned("call my son").map(|person| person.id), Some(bob));
        assert!(people.mentioned("call the bank").is_none());
        people.keep(Person { phone: "01234".into(), ..people.get(ann).unwrap().clone() });
        assert_eq!((people.0.len(), people.get(ann).unwrap().phone.as_str()), (2, "01234"));
    }

    #[test]
    fn birthdays_are_read_however_they_are_typed() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let read = |typed: &str| Born::read(typed, today).map(Born::said);
        for typed in ["5 March 1950", "5th of march, 1950", "March 5 1950", "5/3/50", "05.03.1950", "5-3-1950", "5 mar 1950"] {
            assert_eq!(read(typed).as_deref(), Some("5 March 1950"), "{typed}");
        }
        assert_eq!(read("5 March").as_deref(), Some("5 March"));
        assert_eq!(read("1/2/20").as_deref(), Some("1 February 2020"));
        for wrong in ["", "March", "31 February 1950", "5 March 2027", "5 March 1066", "50", "5/13/1950", "soon"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
        let day = |year, month, day| NaiveDate::from_ymd_opt(year, month, day).unwrap();
        let born = Born { day: 29, month: 2, year: Some(1948) };
        assert_eq!((born.next(today), born.next(day(2028, 1, 1))), (Some(day(2027, 2, 28)), Some(day(2028, 2, 29))));
        assert_eq!(born.turns(day(2027, 2, 28)), Some(79));
        assert_eq!(Born { day: 25, month: 12, year: None }.next(today), Some(today));
    }

    #[test]
    fn contacts_are_asked_about_in_ordinary_words() {
        let mut people = People::default();
        let smith = people.keep(Person { name: "Anna Smith".into(), who: "daughter".into(), ..Person::default() });
        let jones = people.keep(Person { name: "Anna Jones".into(), who: "next door".into(), ..Person::default() });
        let patel = people.keep(Person { name: "Mrs Patel".into(), email: " ".into(), more_emails: vec!["patel@garden.test ".into()], ..Person::default() });
        assert_eq!(people.asked("What is Anna Smith's phone number?"), Some((smith, Want::Reach)));
        assert_eq!(people.asked("where does my daughter live"), Some((smith, Want::Reach)));
        assert_eq!(people.asked("When is Mrs Patel’s birthday?"), Some((patel, Want::Birthday)));
        assert_eq!(people.asked("write an email to next door"), Some((jones, Want::Write)));
        for other in ["Susan's birthday 5th March", "find the email from Anna", "photos of Anna's birthday", "Mrs Brown's phone number", "what is the next number"] {
            assert_eq!(people.asked(other), None, "{other}");
        }
        assert_eq!(people.with_email("Patel@garden.test").map(|person| (person.id, person.first_name())), Some((patel, "Mrs Patel")));
        // Related to each other, and seen from both sides.
        people.keep(Person { ties: vec![Tie { to: smith, how: "neighbour".into() }], ..people.get(patel).unwrap().clone() });
        assert_eq!(people.family(smith), [(patel, "Mrs Patel is Anna's neighbour".to_owned())]);
        assert_eq!(people.family(patel)[0].0, smith);
        people.remove(smith);
        assert!(people.family(patel).is_empty());
    }

    #[test]
    fn a_list_from_an_older_version_is_still_good() {
        let old = r#"[{"id":2,"name":"Tom","who":"","phone":"07700 900118","email":"","room":"","helper":true},{"id":1,"name":"Ann","phone":"01632 960 118"}]"#;
        let people = serde_json::from_str::<People>(old).unwrap().settled();
        assert_eq!((people.0[0].name.as_str(), people.0[0].phone.as_str()), ("Ann", "01632 960 118"));
        assert_eq!((people.0[1].mobile.as_str(), people.0[1].phone.as_str()), ("07700 900118", ""));
        assert_eq!((spaced("07700900118"), spaced("+44 7700 900118")), ("07700 900 118".into(), "+44 7700 900118".into()));
        assert!(people.0[1].matches("900 118") && people.0[1].matches("to") && !people.0[1].matches("ann"));
    }

    #[test]
    fn a_letter_to_a_helper_says_what_it_adds() {
        let letter = asking("Bob Smith", "Margaret", "The printer does nothing.", Some(&["Battery: 40%".into()]));
        assert!(letter.starts_with("Hello Bob,") && letter.contains("Companion wrote this part:\n- Battery: 40%") && letter.ends_with("Thank you,\nMargaret"));
        assert!(!asking("Bob", "", "x", None).contains("Companion"));
    }

    #[test]
    fn a_relation_is_said_as_on_a_family_tree() {
        let person = |id, name: &str, who: &str, ties| Person { id, name: name.into(), who: who.into(), ties, ..Person::default() };
        let people = People(vec![person(1, "Anna Smith", "my daughter", vec![]), person(2, "Michael", "Son-in-law", vec![]), person(3, "Tom", "", vec![Tie { to: 1, how: "son".into() }]), person(4, "Joan", "", vec![])]);
        assert_eq!([1, 2, 3, 4, 9].map(|id| people.relation(id)), ["Your daughter", "Son-in-law", "Anna's son", "", ""]);
    }
}
