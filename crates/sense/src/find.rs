//! Finds the user's own things by what is meant, without any AI service: other
//! words for the same thing, words that are only begun, and words spelt wrong.
//! Nothing is kept. It looks at what it is given, and forgets it again.

use crate::{
    index::{Found, Index, telling},
    meaning::{self, likeness, weight, words},
};
use std::{collections::HashMap, sync::LazyLock};

/// Everyday words for the same thing, which matter more here than what a large
/// list of numbers says about them. Each is written without its last "s".
const SAME: [&str; 45] = [
    "electricity energy electric gas power fuel utility",
    "bill invoice statement",
    "receipt proof purchase",
    "doctor gp surgery physician",
    "hospital clinic infirmary ward",
    "appointment visit booking",
    "chemist pharmacy pharmacist prescription",
    "medicine medication tablet pill prescription",
    "dentist dental teeth tooth",
    "optician glasse eye eyesight spectacle",
    "telephone phone mobile landline ring number",
    "email mail inbox",
    "address live postcode home",
    "television telly tv",
    "film movie video",
    "music song tune album record",
    "photograph photo picture snap image",
    "car motor vehicle mot garage",
    "holiday trip vacation getaway travel",
    "beach seaside sea coast",
    "garden gardening plant flower allotment",
    "recipe cooking cook baking bake",
    "cake sponge baking bake",
    "rubbish bin refuse recycling waste",
    "internet wifi broadband wi-fi network online",
    "sound volume loud quiet louder quieter",
    "password pin passcode security private privacy",
    "writing text font print size bigger larger",
    "voice speak speaking talk talking aloud",
    "colour theme background wallpaper dark",
    "backup copy spare",
    "bank banking money finance",
    "pension retirement",
    "will probate testament solicitor",
    "lawyer solicitor legal",
    "insurance policy cover",
    "house home property",
    "tv licence television",
    "grandson granddaughter grandchild grandchildren grandkid",
    "son daughter child children kid",
    "mum mother mam mom",
    "dad father",
    "puzzle game",
    "diary calendar journal",
    "christmas xmas",
];

/// The first thirty-odd letters are plenty, and keep a made-up word from costing much.
const LONG: usize = 32;

/// Without the end that says there are several.
fn one(word: &str) -> &str {
    word.strip_suffix('s').filter(|one| one.len() > 2 && !one.ends_with('s')).unwrap_or(word)
}

static GROUPS: LazyLock<HashMap<&'static str, Vec<usize>>> = LazyLock::new(|| {
    let mut groups: HashMap<&str, Vec<usize>> = HashMap::new();
    for (at, line) in SAME.iter().enumerate() {
        line.split(' ').for_each(|word| groups.entry(one(word)).or_default().push(at));
    }
    groups
});

/// Names, places, days and relations are near each other in meaning, but Linda
/// is no answer to Susan and Spain is none to France. These have to be the same word.
static EXACT: LazyLock<[(meaning::Meaning, f32); 4]> = LazyLock::new(|| {
    [
        ("susan john mary david margaret peter anne michael robert helen george patricia", 0.36),
        ("france spain italy germany scotland england wales london paris norwich yorkshire", 0.4),
        ("monday tuesday friday january march october november", 0.42),
        ("mother father daughter son brother sister wife husband grandson", 0.55),
    ]
    .map(|(like, least)| (meaning::meaning(like), least))
});

/// How many letters are wrong, missing, extra or the wrong way round.
fn slips(a: &str, b: &str, most: usize) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > most || a.len() > LONG || b.len() > LONG {
        return false;
    }
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let mut least = (last[j] + 1).min(row[j - 1] + 1).min(last[j - 1] + usize::from(a[i - 1] != b[j - 1]));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(before[j - 2] + 1);
            }
            row.push(least);
        }
        before = std::mem::replace(&mut last, row);
    }
    last[b.len()] <= most
}

fn slips_allowed(word: &str) -> usize {
    match word.chars().count() {
        0..=4 => 0,
        5..=7 => 1,
        _ => 2,
    }
}

/// Without second letters, because "Ana" is often Anna.
fn single(word: &str) -> String {
    let mut letters: Vec<char> = word.chars().collect();
    letters.dedup();
    letters.into_iter().collect()
}

/// The word that was probably meant, when this is not one.
fn spelt(word: &str) -> Option<String> {
    let most = slips_allowed(word);
    if most == 0 || meaning::is_word(word) || GROUPS.contains_key(one(word)) || word.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    // One wrong letter is likelier than two, and a common word likelier than a rare one.
    (1..=most).find_map(|slip| meaning::commonest(|known| known.chars().next() == word.chars().next() && slips(word, known, slip)))
}

struct Term {
    word: String,
    meant: Option<String>,
    share: f32,
    sense: meaning::Meaning,
    /// What each other word has turned out to be worth.
    known: HashMap<String, f32>,
}

impl Term {
    fn new(word: String) -> Self {
        let meant = spelt(&word);
        let real = meant.as_deref().unwrap_or(&word);
        let sense = meaning::meaning(real);
        let exact = real.chars().any(|c| c.is_ascii_digit()) || EXACT.iter().any(|(like, least)| likeness(like, &sense) > *least);
        Self { share: weight(real), sense: if exact { Vec::new() } else { sense }, meant, word, known: HashMap::new() }
    }

    /// From 0 to 1, how well another word answers this one.
    fn like(&mut self, other: &str) -> f32 {
        if let Some(known) = self.known.get(other) {
            return *known;
        }
        let score = self.work_out(other);
        self.known.insert(other.to_owned(), score);
        score
    }

    fn work_out(&self, other: &str) -> f32 {
        let same = |word: &str| one(word) == one(other);
        if same(&self.word) {
            return 1.0;
        }
        let begun = |word: &str| word.chars().count() > 2 && other.starts_with(word);
        if begun(&self.word) {
            return 0.9;
        }
        // Only a word that nobody knows is taken for a mistake: "walk" is not "talk".
        let odd = self.meant.is_some() || !meaning::is_word(&self.word) || !meaning::is_word(other);
        let first = |word: &str| word.chars().next();
        if self.word.len() > 2 && other.len() > 2 && single(&self.word) == single(other) {
            return 0.85;
        }
        if odd && first(&self.word) == first(other) && slips_allowed(&self.word) > 0 && slips(&self.word, other, slips_allowed(&self.word)) {
            return 0.85;
        }
        let real = self.meant.as_deref().unwrap_or(&self.word);
        let groups = |word: &str| GROUPS.get(one(word));
        if same(real) || groups(real).is_some_and(|mine| groups(other).is_some_and(|theirs| mine.iter().any(|group| theirs.contains(group)))) {
            return 0.82;
        }
        if self.sense.is_empty() || other.len() < 3 {
            return 0.0;
        }
        let near = likeness(&self.sense, &meaning::meaning(other));
        if near < 0.5 { 0.0 } else { 0.35 + near * 0.5 }
    }
}

/// What somebody is looking for.
pub struct Wanted {
    terms: Vec<Term>,
}

/// A thing has to be at least this good an answer to be shown.
pub const LEAST: f32 = 0.55;
/// The name of a thing says more than what is written about it.
const ABOUT: f32 = 0.9;
/// Any long letter has some word that is a little like any other.
const SURE: f32 = 0.72;

impl Wanted {
    pub fn new(question: &str) -> Self {
        let mut said = telling(question);
        // "The letters" is only made of words that say little, but they are all there is.
        if said.is_empty() {
            said = words(question).collect();
        }
        said.dedup();
        said.truncate(12);
        let mut terms: Vec<Term> = said.into_iter().map(|word| Term::new(word.chars().take(LONG).collect())).collect();
        let whole: f32 = terms.iter().map(|term| term.share.max(0.05)).sum();
        terms.iter_mut().for_each(|term| term.share = term.share.max(0.05) / whole);
        Self { terms }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    fn score(&mut self, title: &str, about: &str, least: f32) -> f32 {
        let (title, about): (Vec<String>, Vec<String>) = (words(title).collect(), words(about).collect());
        let mut all = 0.0;
        for term in &mut self.terms {
            let mut best = title.iter().map(|word| term.like(word)).fold(0.0, f32::max);
            if best < ABOUT {
                best = about.iter().map(|word| term.like(word)).filter(|like| *like >= least).map(|like| like * ABOUT).fold(best, f32::max);
            }
            all += best * term.share;
        }
        all
    }

    /// How good an answer a thing is, by its name and a few words about it.
    pub fn suits(&mut self, title: &str, about: &str) -> f32 {
        self.score(title, about, 0.0)
    }

    /// Documents with the answer inside them, the best passage of each and how good it is.
    pub fn inside(&mut self, index: &Index, most: usize) -> Vec<Found> {
        let mut found = Vec::new();
        for (path, entry) in &index.entries {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let mut best: Option<(f32, usize)> = None;
            for (at, passage) in entry.passages.iter().enumerate() {
                let score = self.score(&name, &passage.text, SURE);
                if score >= best.map_or(LEAST, |best| best.0 + 0.001) {
                    best = Some((score, at));
                }
            }
            if let Some((score, at)) = best {
                let passage = &entry.passages[at];
                found.push(Found { path: path.clone(), page: passage.page, text: passage.text.clone(), score, date: entry.date });
            }
        }
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        found.truncate(most);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::Entry;
    use chrono::NaiveDate;

    fn best<'a>(question: &str, things: &[(&'a str, &str)]) -> Vec<&'a str> {
        let mut wanted = Wanted::new(question);
        let mut found: Vec<(f32, &str)> = things.iter().map(|(title, about)| (wanted.suits(title, about), *title)).filter(|(score, _)| *score >= LEAST).collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let top = found.first().map_or(0.0, |one| one.0);
        found.into_iter().filter(|one| one.0 > top * 0.75).map(|one| one.1).collect()
    }

    const THINGS: [(&str, &str); 14] = [
        ("Electricity bill March", "document"),
        ("Car insurance 2025", "document"),
        ("Letter to the council", "document"),
        ("Susan", "Daughter telephone phone number email"),
        ("Linda", "Friend telephone phone number"),
        ("Dr Patel", "Doctor telephone phone number"),
        ("Beach", "photograph picture Cornwall 2019"),
        ("Dentist", "appointment calendar"),
        ("Banana bread", "recipe cook book"),
        ("Internet, sound and screen", "Wi-Fi, how loud, and how bright"),
        ("Size and reading", "Bigger writing, clearer letters, your name"),
        ("Holiday in Spain", "film video"),
        ("Tomato", "plant guide"),
        ("Christmas dinner list", "document"),
    ];

    #[test]
    fn things_are_found_by_what_is_meant() {
        for (question, answer) in [
            ("power bill", "Electricity bill March"),
            ("energy", "Electricity bill March"),
            ("vehicle insurance", "Car insurance 2025"),
            ("seaside", "Beach"),
            ("teeth", "Dentist"),
            ("GP", "Dr Patel"),
            ("wifi", "Internet, sound and screen"),
            ("volume", "Internet, sound and screen"),
            ("font", "Size and reading"),
            ("what is Susan's phone number", "Susan"),
            ("the letter I sent to the council", "Letter to the council"),
            ("xmas", "Christmas dinner list"),
        ] {
            assert_eq!(best(question, &THINGS).first(), Some(&answer), "{question}: {:?}", best(question, &THINGS));
        }
    }

    #[test]
    fn words_begun_or_spelt_wrong_are_still_found() {
        for (question, answer) in [("electrisity", "Electricity bill March"), ("elec", "Electricity bill March"), ("insurence", "Car insurance 2025"), ("Suasn", "Susan"), ("dentits", "Dentist"), ("bananna bread", "Banana bread"), ("enrgy bill", "Electricity bill March")] {
            assert_eq!(best(question, &THINGS).first(), Some(&answer), "{question}: {:?}", best(question, &THINGS));
        }
    }

    #[test]
    fn what_is_not_here_is_not_made_up() {
        for question in ["Margaret", "France", "tractor engine oil", "capital of Peru", "weather in Paris", "football results", "cheap flights to Greece", "who won the election", "", "?"] {
            assert!(best(question, &THINGS).is_empty(), "{question}: {:?}", best(question, &THINGS));
        }
        assert_eq!(best("Susan", &THINGS), ["Susan"]);
        assert_eq!(best("Spain", &THINGS), ["Holiday in Spain"]);
    }

    #[test]
    fn documents_are_found_by_what_is_inside_them() {
        let mut index = Index::default();
        let mut add = |name: &str, text: &str| index.entries.insert(name.into(), Entry::read(0, &[text.lines().map(str::to_owned).collect()], NaiveDate::from_ymd_opt(2025, 6, 1).unwrap()));
        add("/d/Scan 12.pdf", "Northern Power\nYour electricity and gas statement\nTotal to pay £84.20");
        add("/d/Scan 13.pdf", "Your appointment at the eye clinic is on Tuesday 4 March at 10.30. Please bring your glasses.");
        add("/d/Scan 14.pdf", "Dear Susan, thank you for the lovely flowers and the birthday cake. Love, Mum");
        let first = |question: &str| Wanted::new(question).inside(&index, 5).first().map(|one| one.path.to_string_lossy().into_owned());
        assert_eq!(first("enrgy bill").as_deref(), Some("/d/Scan 12.pdf"));
        assert_eq!(first("optician").as_deref(), Some("/d/Scan 13.pdf"));
        assert_eq!(first("birthday flowers").as_deref(), Some("/d/Scan 14.pdf"));
        assert_eq!(first("weather in Paris"), None);
        assert_eq!(first("tractor engine"), None);
    }

    #[test]
    #[ignore = "only says how long it takes"]
    fn how_long_it_takes() {
        let text = (0..3000).map(|at| ["your", "electricity", "statement", "garden", "council", "Tuesday", "payment", "Norwich"][at * 7 % 8]).collect::<Vec<_>>().chunks(12).map(|line| line.join(" ")).collect::<Vec<_>>();
        let entry = Entry::read(0, &[text], NaiveDate::from_ymd_opt(2025, 6, 1).unwrap());
        let mut index = Index::default();
        (0..1000).for_each(|at| { index.entries.insert(format!("/d/{at}.pdf").into(), entry.clone()); });
        let begun = std::time::Instant::now();
        Wanted::new("optishun appointment letter").inside(&index, 20);
        println!("inside a thousand documents of 3000 words: {:?}", begun.elapsed());
        let begun = std::time::Instant::now();
        let mut wanted = Wanted::new("holiday photos seaside");
        (0..20_000).for_each(|at| { wanted.suits(&format!("IMG {at} beach walk"), "photograph picture Holiday 2019"); });
        println!("twenty thousand names: {:?}", begun.elapsed());
    }
}
