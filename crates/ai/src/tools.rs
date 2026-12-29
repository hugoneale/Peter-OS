//! The complete list of what the AI may ask the program to do. There is no way
//! to run a command, open a program file, send anything or move money.

use companion_core::{
    files::{Kind, Search},
    intent::{Intent, Page, Playing},
    watch::{Service, Wanted, Watching},
};
use serde_json::{Value, json};

#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    Do(Intent),
    /// Shown to the user to check. Nothing is written down until they agree.
    AddMoney { what: String, pence: i64, money_in: bool },
    /// Read one more part of the context tree.
    LookCloser(String),
    /// A few lines from the user's own documents, after they agree.
    LookInside(String),
    /// Found and shown on this computer. The AI is not told what was found.
    ShowPhotos(String),
    OrganisePhotos(String),
    /// Email or money records, which are asked about every time.
    LookIn { email: bool, words: String },
}

const PAGES: [(&str, Page); 17] = [
    ("home", Page::Home),
    ("internet", Page::Internet),
    ("money", Page::Money),
    ("documents", Page::Documents),
    ("spreadsheets", Page::Spreadsheets),
    ("presentations", Page::Presentations),
    ("photos", Page::Photos),
    ("email", Page::Email),
    ("contacts", Page::People),
    ("files", Page::Files),
    ("help", Page::Help),
    ("scam", Page::Scam),
    ("settings", Page::Settings),
    ("music_and_films", Page::Player),
    ("games", Page::Games),
    ("map", Page::Map),
    ("watch", Page::Watch),
];

const KINDS: [(&str, Kind); 6] = [
    ("photo", Kind::Photo),
    ("document", Kind::Document),
    ("spreadsheet", Kind::Spreadsheet),
    ("presentation", Kind::Presentation),
    ("film", Kind::Film),
    ("music", Kind::Music),
];

pub(crate) fn list() -> Value {
    let tool = |name: &str, about: &str, properties: Value, required: &[&str]| {
        json!({"type": "function", "function": {"name": name, "description": about,
            "parameters": {"type": "object", "properties": properties, "required": required}}})
    };
    let pages = PAGES.map(|(name, _)| name);
    let kinds = KINDS.map(|(name, _)| name);
    json!([
        tool("open_page", "Show one of the screens of this desktop.", json!({"page": {"type": "string", "enum": pages}}), &["page"]),
        tool("find_files", "Look for a file or photo on this computer. The user sees the results.",
            json!({"words": {"type": "string", "description": "One or two words likely to be in its name"}, "kind": {"type": "string", "enum": kinds}}), &["words"]),
        tool("search_my_files", "Read the few lines of the user's own documents that answer a question, such as what a bill or a letter says. The user is asked first.",
            json!({"question": {"type": "string", "description": "What to look for, such as: latest energy bill total"}}), &["question"]),
        tool("show_photos", "Show the user their own photographs, by person, year or place.",
            json!({"words": {"type": "string", "description": "Such as: of Tom, or from 2015, or of my grandson last summer"}}), &["words"]),
        tool("organise_photos", "Show the user which folders their photographs could go into. Nothing moves until they agree.",
            json!({"words": {"type": "string", "description": "Such as: of my children, or by year"}}), &["words"]),
        tool("play", "Play music or a film from this computer, or control what is playing.",
            json!({"what": {"type": "string", "enum": ["something", "pause", "go_on", "next", "previous", "stop"]}, "words": {"type": "string", "description": "For something: words from its name, or nothing for any music"}}), &["what"]),
        tool("watch", "Find a television programme, film or online video on the user's streaming services and show it, go on with what they were watching, or show what is on today.",
            json!({"what": {"type": "string", "enum": ["find", "carry_on", "suggest"]}, "words": {"type": "string", "description": "For find: only the name of the programme or film"}, "season": {"type": "integer"}, "episode": {"type": "integer"}, "service": {"type": "string", "description": "Only if the user named one, such as iPlayer"}}), &["what"]),
        tool("look_in_email", "Look for emails about something. The user is asked first.", json!({"words": {"type": "string", "description": "One or two words likely to be in the email"}}), &["words"]),
        tool("look_in_money", "Add up what the user wrote down spending on something. The user is asked first.", json!({"words": {"type": "string", "description": "Such as: food"}}), &["words"]),
        tool("write_letter", "Start a new letter for the user to fill in.", json!({}), &[]),
        tool("search_web", "Put a search on the internet screen, ready for the user to press Search.", json!({"words": {"type": "string"}}), &["words"]),
        tool("show_spending", "Tell the user how much they have spent this month.", json!({}), &[]),
        tool("add_money", "Offer to write down money spent or received. The user must check it and agree.",
            json!({"what": {"type": "string"}, "pounds": {"type": "number"}, "direction": {"type": "string", "enum": ["spent", "received"]}}), &["what", "pounds", "direction"]),
        tool("change_text_size", "Make the writing on the screen bigger or smaller.", json!({"bigger": {"type": "boolean"}}), &["bigger"]),
        tool("what_was_i_doing", "Take the user back to the last thing they were working on.", json!({}), &[]),
        tool("return_to_normal_desktop", "Ask the user whether to leave this program.", json!({}), &[]),
        tool("turn_off_computer", "Ask the user whether to turn the computer off.", json!({}), &[]),
        tool("look_closer", "Read one more part of the context tree. Use it only when the answer needs it. Private parts first ask the user.",
            json!({"part": {"type": "string", "description": "The name of the part, as listed in the tree"}}), &["part"]),
    ])
}

/// Turns a request from the AI into an action, or refuses it.
pub fn action(call: &crate::Call) -> Option<Action> {
    let text = |name: &str| {
        let text = call.arguments[name].as_str()?;
        let clean: String = text.chars().filter(|c| !c.is_control()).take(200).collect();
        (!clean.trim().is_empty()).then(|| clean.trim().to_owned())
    };
    Some(Action::Do(match call.name.as_str() {
        "open_page" => Intent::Go(PAGES.iter().find(|(name, _)| *name == text("page").unwrap_or_default())?.1),
        "find_files" => {
            let kind = text("kind").and_then(|kind| KINDS.iter().find(|(name, _)| *name == kind).map(|(_, kind)| *kind));
            Intent::Find(Search { text: text("words")?.to_lowercase(), kind, when: None })
        }
        "write_letter" => Intent::NewLetter,
        "search_web" => Intent::SearchWeb(text("words")?),
        "show_spending" => Intent::SpentThisMonth,
        "change_text_size" => Intent::TextSize { bigger: call.arguments["bigger"].as_bool()? },
        "what_was_i_doing" => Intent::WhatWasIDoing,
        "return_to_normal_desktop" => Intent::ReturnToWindows,
        "turn_off_computer" => Intent::TurnOff,
        "add_money" => {
            let pounds = call.arguments["pounds"].as_f64().filter(|p| *p > 0.0 && *p < 1_000_000.0)?;
            let money_in = match call.arguments["direction"].as_str()? {
                "received" => true,
                "spent" => false,
                _ => return None,
            };
            return Some(Action::AddMoney { what: text("what")?, pence: (pounds * 100.0).round() as i64, money_in });
        }
        "search_my_files" => return Some(Action::LookInside(text("question")?)),
        "show_photos" => return Some(Action::ShowPhotos(text("words")?)),
        "organise_photos" => return Some(Action::OrganisePhotos(text("words")?)),
        "play" => Intent::Play(match text("what")?.as_str() {
            "pause" => Playing::Pause,
            "go_on" => Playing::GoOn,
            "next" => Playing::Next,
            "previous" => Playing::Before,
            "stop" => Playing::Stop,
            _ => Playing::Some(text("words").unwrap_or_default()),
        }),
        "watch" => Intent::Watch(match text("what")?.as_str() {
            "carry_on" => Watching::CarryOn,
            "suggest" => Watching::Suggest,
            // It goes to a list of programmes on the internet, so it is only ever a name.
            _ => {
                let number = |name: &str| call.arguments[name].as_u64().and_then(|number| u32::try_from(number).ok()).filter(|number| *number < 3000);
                let words = text("words")?.chars().take(80).collect();
                Watching::Find(Wanted { words, season: number("season"), episode: number("episode"), service: text("service").and_then(|name| Service::named(&name)) })
            }
        }),
        "look_in_email" => return Some(Action::LookIn { email: true, words: text("words")? }),
        "look_in_money" => return Some(Action::LookIn { email: false, words: text("words")? }),
        "look_closer" => return Some(Action::LookCloser(text("part")?)),
        _ => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(name: &str, arguments: Value) -> Option<Action> {
        action(&crate::Call { id: String::new(), name: name.into(), arguments })
    }

    #[test]
    fn only_known_actions_with_sensible_details_are_accepted() {
        assert_eq!(act("open_page", json!({"page": "photos"})), Some(Action::Do(Intent::Go(Page::Photos))));
        assert_eq!(act("open_page", json!({"page": "/etc"})), None);
        assert_eq!(act("run_command", json!({"command": "rm"})), None);
        assert_eq!(act("find_files", Value::Null), None);
        assert_eq!(act("add_money", json!({"what": "Tea", "pounds": 1.15, "direction": "spent"})), Some(Action::AddMoney { what: "Tea".into(), pence: 115, money_in: false }));
        assert_eq!(act("watch", json!({"what": "find", "words": "Vera", "season": 3, "service": "ITVX"})), Some(Action::Do(Intent::Watch(Watching::Find(Wanted { words: "Vera".into(), season: Some(3), episode: None, service: Some(Service::Itvx) })))));
        assert_eq!(act("watch", json!({"what": "find"})), None);
        assert_eq!(act("add_money", json!({"what": "Tea", "pounds": -3, "direction": "spent"})), None);
    }

    #[test]
    fn every_action_offered_is_understood() {
        let details = json!({"page": "home", "words": "a", "bigger": true, "part": "letter", "question": "a", "what": "a", "pounds": 1, "direction": "spent"});
        for tool in list().as_array().unwrap() {
            let name = tool.pointer("/function/name").unwrap().as_str().unwrap();
            assert!(act(name, details.clone()).is_some(), "{name}");
        }
    }
}
