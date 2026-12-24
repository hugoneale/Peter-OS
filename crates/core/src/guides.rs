//! Add-ons for the store. An add-on is only words: a list of entries, read from
//! one file. It can't run anything, reach the internet or see what the user has.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Guide {
    Plants,
    Cooking,
    Technology,
    Entertainment,
}

impl Guide {
    pub const ALL: [Self; 4] = [Self::Plants, Self::Cooking, Self::Technology, Self::Entertainment];

    pub fn name(self) -> &'static str {
        match self {
            Self::Plants => "Plant guide",
            Self::Cooking => "Cook book",
            Self::Technology => "Technology guide",
            Self::Entertainment => "Entertainment hub",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Plants => "What to grow, and what to do each month",
            Self::Cooking => "Simple recipes, and room for your own",
            Self::Technology => "The modern world in plain words",
            Self::Entertainment => "Television, films, radio and talking books",
        }
    }

    /// What somebody gets, for the store.
    pub fn brings(self) -> &'static str {
        match self {
            Self::Plants => "How to look after each plant, the jobs for every month, and a list of the ones you grow, so that you see only your own jobs.",
            Self::Cooking => "Recipes with short steps, for as many people as you like. See one step at a time while you cook, print them large, and add your own.",
            Self::Technology => "What new words and gadgets mean, how to use them, and how to stay safe. Written for people who didn't grow up with them.",
            Self::Entertainment => "What each service has, what it costs, and one button that opens it on the whole screen.",
        }
    }

    fn file(self) -> &'static str {
        match self {
            Self::Plants => include_str!("../guides/plants.txt"),
            Self::Cooking => include_str!("../guides/cooking.txt"),
            Self::Technology => include_str!("../guides/technology.txt"),
            Self::Entertainment => include_str!("../guides/entertainment.txt"),
        }
    }

    pub fn entries(self) -> &'static [Entry] {
        static READ: OnceLock<[Vec<Entry>; 4]> = OnceLock::new();
        &READ.get_or_init(|| Self::ALL.map(|guide| read(guide.file())))[self as usize]
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Entry {
    pub name: String,
    pub section: String,
    pub about: String,
    /// What to do in each month, for a plant.
    pub jobs: Vec<(u32, String)>,
    /// How many people a recipe is for.
    pub serves: u32,
    pub time: String,
    pub contains: String,
    /// A website that goes with it.
    pub web: String,
    pub parts: Vec<Part>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Part {
    pub heading: String,
    pub lines: Vec<String>,
}

pub const NEEDED: &str = "You will need";
pub const STEPS: &str = "What to do";

fn read(text: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(first) = line.strip_prefix("= ") {
            let mut parts = first.split('|').map(|part| part.trim().to_owned());
            let mut next = || parts.next().unwrap_or_default();
            entries.push(Entry { name: next(), section: next(), about: next(), ..Entry::default() });
            continue;
        }
        let Some(entry) = entries.last_mut() else { continue };
        if let Some(fact) = line.strip_prefix('@') {
            let (name, said) = fact.split_once(' ').unwrap_or((fact, ""));
            match name {
                "month" => {
                    if let Some((month, job)) = said.split_once(' ') {
                        entry.jobs.push((month.parse().unwrap_or(0), job.to_owned()));
                    }
                }
                "serves" => entry.serves = said.parse().unwrap_or(0),
                "time" => entry.time = said.to_owned(),
                "contains" => entry.contains = said.to_owned(),
                "web" => entry.web = said.to_owned(),
                _ => {}
            }
        } else if let Some(heading) = line.strip_prefix("## ") {
            entry.parts.push(Part { heading: heading.to_owned(), lines: Vec::new() });
        } else if let Some(part) = entry.parts.last_mut() {
            part.lines.push(line.to_owned());
        }
    }
    entries
}

impl Entry {
    pub fn part(&self, heading: &str) -> Option<&Part> {
        self.parts.iter().find(|part| part.heading == heading)
    }

    /// The job for this month, if there is one.
    pub fn job(&self, month: u32) -> Option<&str> {
        self.jobs.iter().find(|(when, _)| *when == month).map(|(_, job)| job.as_str())
    }

    pub fn is_recipe(&self) -> bool {
        self.serves > 0
    }

    /// All of it as plain writing, to print, read aloud or give to the AI.
    pub fn words(&self, people: u32) -> String {
        let mut text = String::new();
        let mut line = |words: &str| {
            text += words;
            text.push('\n');
        };
        if !self.about.is_empty() {
            line(&format!("{}.", self.about.trim_end_matches('.')));
        }
        if self.is_recipe() {
            line(&format!("For {}.", people_said(people)));
        }
        if !self.time.is_empty() {
            line(&format!("Takes {}.", self.time));
        }
        if !self.contains.is_empty() {
            line(&format!("Contains: {}.", self.contains));
        }
        for part in &self.parts {
            line("");
            line(&format!("{}:", part.heading));
            for (index, said) in part.lines.iter().enumerate() {
                match part.heading.as_str() {
                    NEEDED if self.is_recipe() => line(&amount_for(said, self.serves, people)),
                    STEPS if self.is_recipe() => line(&format!("{}. {said}", index + 1)),
                    _ => line(said),
                }
            }
        }
        if !self.jobs.is_empty() {
            line("");
            line("Through the year:");
            for (month, job) in &self.jobs {
                line(&format!("{}: {job}", month_name(*month)));
            }
        }
        text.trim_end().to_owned()
    }

    fn matches(&self, words: &[String]) -> bool {
        let all = format!("{} {} {}", self.name, self.section, self.about).to_lowercase();
        words.iter().all(|word| all.contains(word.as_str()))
    }
}

pub fn month_name(month: u32) -> &'static str {
    const NAMES: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    NAMES.get((month as usize).wrapping_sub(1)).copied().unwrap_or("")
}

pub fn people_said(people: u32) -> String {
    if people == 1 { "1 person".into() } else { format!("{people} people") }
}

/// "200 g flour" for four people is "100 g flour" for two. Things counted by the
/// piece come out in halves and quarters.
pub fn amount_for(line: &str, serves: u32, people: u32) -> String {
    let line = line.trim_start_matches("- ");
    let (first, rest) = line.split_once(' ').unwrap_or((line, ""));
    let amount = match first.split_once('/') {
        Some((top, bottom)) => top.parse::<f64>().ok().zip(bottom.parse::<f64>().ok()).filter(|(_, bottom)| *bottom > 0.0).map(|(top, bottom)| top / bottom),
        None => first.parse::<f64>().ok(),
    };
    // Something like "a pinch of salt", or nothing to change.
    let Some(amount) = amount.filter(|_| serves > 0 && people > 0 && serves != people) else { return line.to_owned() };
    let new = amount * f64::from(people) / f64::from(serves);
    let unit = rest.split(' ').next().unwrap_or("");
    let shown = match unit {
        "g" | "ml" => {
            let step = if new >= 100.0 { 10.0 } else { 5.0 };
            format!("{}", ((new / step).round() * step).max(1.0))
        }
        "litre" | "litres" if new < 1.0 => return format!("{} ml{}", (new * 20.0).round() * 50.0, &rest[unit.len()..]),
        "litre" | "litres" | "kg" => format!("{}", (new * 10.0).round() / 10.0),
        _ => {
            let quarters = (new * 4.0).round().max(1.0) as u32;
            let part = [None, Some("1/4"), Some("1/2"), Some("3/4")][quarters as usize % 4];
            match (quarters / 4, part) {
                (whole, None) => whole.to_string(),
                (0, Some(part)) => part.to_owned(),
                (whole, Some(part)) => format!("{whole} and {part}"),
            }
        }
    };
    format!("{shown} {rest}")
}

/// What the user chose, and what they wrote themselves.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Shelf {
    pub added: Vec<Guide>,
    /// The names of the plants they grow.
    pub mine: Vec<String>,
    pub recipes: Vec<Recipe>,
}

/// One the user wrote or was given.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Recipe {
    pub id: u64,
    pub name: String,
    pub serves: u32,
    pub needed: String,
    pub steps: String,
}

impl Recipe {
    pub fn entry(&self) -> Entry {
        let lines = |text: &str| text.lines().map(|line| line.trim().to_owned()).filter(|line| !line.is_empty()).collect::<Vec<_>>();
        let part = |heading: &str, text: &str| Part { heading: heading.to_owned(), lines: lines(text) };
        Entry { name: self.name.clone(), section: "My recipes".into(), about: "One of your own".into(), serves: self.serves.max(1), parts: vec![part(NEEDED, &self.needed), part(STEPS, &self.steps)], ..Entry::default() }
    }
}

impl Shelf {
    pub fn has(&self, guide: Guide) -> bool {
        self.added.contains(&guide)
    }

    /// Everything in a guide, the user's own first.
    pub fn entries(&self, guide: Guide) -> Vec<Entry> {
        let own = if guide == Guide::Cooking { self.recipes.iter().map(Recipe::entry).collect() } else { Vec::new() };
        own.into_iter().chain(guide.entries().iter().cloned()).collect()
    }

    /// Entries with all of these words in their name, or about them.
    pub fn find(&self, guide: Guide, typed: &str) -> Vec<Entry> {
        let words: Vec<String> = typed.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '+' && c != '-').filter(|word| !word.is_empty()).map(|word| if word.len() > 3 { word.trim_end_matches('s').to_owned() } else { word.to_owned() }).collect();
        let mut found: Vec<Entry> = self.entries(guide).into_iter().filter(|entry| entry.matches(&words)).collect();
        // Those with the words in their name come first.
        found.sort_by_key(|entry| !words.iter().all(|word| entry.name.to_lowercase().contains(word.as_str())));
        found
    }

    /// The jobs for a month: only for the user's own plants, once there are any.
    pub fn jobs(&self, date: NaiveDate) -> Vec<(&'static str, &'static str)> {
        let all = Guide::Plants.entries().iter().filter(|entry| self.mine.is_empty() || self.mine.contains(&entry.name));
        all.filter_map(|entry| Some((entry.name.as_str(), entry.job(date.month())?))).collect()
    }

    pub fn keep(&mut self, mut recipe: Recipe) {
        if let Some(old) = self.recipes.iter_mut().find(|old| old.id == recipe.id && recipe.id != 0) {
            *old = recipe;
            return;
        }
        recipe.id = self.recipes.iter().map(|old| old.id).max().unwrap_or(0) + 1;
        self.recipes.push(recipe);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_guide_can_be_read() {
        for guide in Guide::ALL {
            let entries = guide.entries();
            assert!(entries.len() >= 16, "{guide:?}");
            for entry in entries {
                assert!(!entry.name.is_empty() && !entry.section.is_empty() && !entry.about.is_empty(), "{entry:?}");
                assert!(entry.parts.iter().all(|part| !part.lines.is_empty()) && entry.parts.len() >= 2, "{}", entry.name);
                assert!(entry.jobs.iter().all(|(month, job)| (1..=12).contains(month) && !job.is_empty()), "{}", entry.name);
                assert!(entry.web.is_empty() || entry.web.starts_with("https://"));
                assert_eq!(entries.iter().filter(|other| other.name == entry.name).count(), 1);
                if guide == Guide::Cooking {
                    assert!(entry.is_recipe() && !entry.time.is_empty() && !entry.contains.is_empty(), "{}", entry.name);
                    assert!(entry.part(NEEDED).is_some() && entry.part(STEPS).is_some(), "{}", entry.name);
                }
            }
        }
        // There is something to do in the garden in every month.
        for month in 1..=12 {
            assert!(!Shelf::default().jobs(NaiveDate::from_ymd_opt(2026, month, 1).unwrap()).is_empty(), "{month}");
        }
    }

    #[test]
    fn amounts_change_with_the_number_of_people() {
        assert_eq!(amount_for("- 200 g plain flour", 4, 2), "100 g plain flour");
        assert_eq!(amount_for("- 1 onion", 4, 2), "1/2 onion");
        assert_eq!(amount_for("- 1/2 lemon", 2, 6), "1 and 1/2 lemon");
        assert_eq!(amount_for("- 1 litre boiling water", 4, 2), "500 ml boiling water");
        assert_eq!(amount_for("- 1.2 litres whole milk", 4, 8), "2.4 litres whole milk");
        assert_eq!(amount_for("a pinch of salt", 4, 2), "a pinch of salt");
        assert_eq!(amount_for("- 200 g flour", 4, 4), "200 g flour");
    }

    #[test]
    fn plants_and_recipes_are_found() {
        let mut shelf = Shelf::default();
        assert_eq!(shelf.find(Guide::Plants, "tomatoes")[0].name, "Tomatoes");
        assert_eq!(shelf.find(Guide::Cooking, "apple")[0].name, "Apple crumble");
        shelf.keep(Recipe { name: "Gran's stew".into(), serves: 2, needed: "500 g beef\n\n2 carrots".into(), steps: "Chop.\nCook for hours.".into(), ..Recipe::default() });
        let stew = shelf.find(Guide::Cooking, "stew").remove(0);
        assert!(stew.words(4).contains("1000 g beef") && stew.words(4).contains("2. Cook for hours."));
        shelf.mine.push("Roses".into());
        assert_eq!(shelf.jobs(NaiveDate::from_ymd_opt(2026, 2, 3).unwrap()).len(), 1);
    }
}
