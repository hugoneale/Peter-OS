//! The complete list of what the AI may ask the program to do. There is no way
//! to run a command, open a program file, send anything or move money.

use companion_core::{
    files::{Kind, Search},
    intent::{Intent, Page},
};
use serde_json::{Value, json};

#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    Do(Intent),
    /// Shown to the user to check. Nothing is written down until they agree.
    AddMoney { what: String, pence: i64, money_in: bool },
    /// Read one more part of the context tree.
    LookCloser(String),
}

const PAGES: [(&str, Page); 12] = [
    ("home", Page::Home),
    ("internet", Page::Internet),
    ("money", Page::Money),
    ("documents", Page::Documents),
    ("spreadsheets", Page::Spreadsheets),
    ("presentations", Page::Presentations),
    ("photos", Page::Photos),
    ("email", Page::Email),
    ("files", Page::Files),
    ("help", Page::Help),
    ("scam", Page::Scam),
    ("settings", Page::Settings),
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
        assert_eq!(act("add_money", json!({"what": "Tea", "pounds": -3, "direction": "spent"})), None);
    }

    #[test]
    fn every_action_offered_is_understood() {
        let details = json!({"page": "home", "words": "a", "bigger": true, "part": "letter", "what": "a", "pounds": 1, "direction": "spent"});
        for tool in list().as_array().unwrap() {
            let name = tool.pointer("/function/name").unwrap().as_str().unwrap();
            assert!(act(name, details.clone()).is_some(), "{name}");
        }
    }
}
