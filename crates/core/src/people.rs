//! The people a user trusts, how to reach them, and where their video calls are.

use crate::browse::host;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct Person {
    pub id: u64,
    pub name: String,
    /// Such as "daughter" or "next door".
    pub who: String,
    pub phone: String,
    pub email: String,
    /// The address of the video room they share.
    pub room: String,
    /// Somebody who may be asked when the computer is being difficult.
    pub helper: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct People(pub Vec<Person>);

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

    /// Adds somebody, or puts the changes in their place.
    pub fn keep(&mut self, mut person: Person) -> u64 {
        for text in [&mut person.name, &mut person.who, &mut person.phone, &mut person.email, &mut person.room] {
            *text = text.trim().to_owned();
        }
        match self.0.iter_mut().find(|known| known.id == person.id && person.id != 0) {
            Some(known) => *known = person.clone(),
            None => {
                person.id = self.0.iter().map(|person| person.id).max().unwrap_or(0) + 1;
                self.0.push(person.clone());
            }
        }
        // Helpers first, and then by name.
        self.0.sort_by_key(|person| (!person.helper, person.name.to_lowercase()));
        person.id
    }

    pub fn remove(&mut self, id: u64) {
        self.0.retain(|person| person.id != id);
    }

    pub fn helpers(&self) -> impl Iterator<Item = &Person> {
        self.0.iter().filter(|person| person.helper)
    }

    /// Somebody mentioned in a request, such as "call Anna" or "ring my daughter".
    pub fn mentioned(&self, text: &str) -> Option<&Person> {
        let said = crate::intent::words(text);
        let named = |names: &str| {
            let names = crate::intent::words(names);
            let first = names.first().filter(|name| name.len() > 1)?;
            said.contains(first).then_some(())
        };
        self.0.iter().find(|person| named(&person.name).is_some()).or_else(|| self.0.iter().find(|person| named(&person.who).is_some()))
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
        assert_eq!(people.0[0].id, bob);
        assert_eq!(people.mentioned("please ring Ann").map(|person| person.id), Some(ann));
        assert_eq!(people.mentioned("call my son").map(|person| person.id), Some(bob));
        assert!(people.mentioned("call the bank").is_none());
        people.keep(Person { phone: "01234".into(), ..people.get(ann).unwrap().clone() });
        assert_eq!((people.0.len(), people.get(ann).unwrap().phone.as_str()), (2, "01234"));
    }

    #[test]
    fn a_letter_to_a_helper_says_what_it_adds() {
        let letter = asking("Bob Smith", "Margaret", "The printer does nothing.", Some(&["Battery: 40%".into()]));
        assert!(letter.starts_with("Hello Bob,") && letter.contains("Companion wrote this part:\n- Battery: 40%") && letter.ends_with("Thank you,\nMargaret"));
        assert!(!asking("Bob", "", "x", None).contains("Companion"));
    }
}
