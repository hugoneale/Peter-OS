//! An update must never lose what the user has kept. `tests/saved` holds records
//! exactly as each published version wrote them, about people who don't exist, and
//! this version has to open every one of them and find the same things inside.

use companion_core::{
    browse::Favourites,
    calendar::Calendar,
    details::Details,
    favourites::Files,
    memory::{Card, Jobs, Phrases, Things},
    money::Ledger,
    people::People,
    settings::Settings,
    storage::{Loaded, Store},
    vault::{Unlock, Vault},
    watch::Shelf,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const PIN: &str = "4826";
/// What the version that wrote the records read back from them.
const INSIDE: &str = "inside";

fn settings(changes: Value) -> Value {
    let mut all = json!({
        "setup_done": true, "name": "Arthur", "text_scale": 1.25, "zoom": 1.5, "own_picture": "C:\\Users\\Arthur\\Pictures\\Garden.jpg",
        "speak": true, "speech_rate": -2, "voice": "Alba", "guided": true, "ai_reads_web": true, "ai_sees_web": true,
        "never_save": ["bank.example"], "robot_checks": ["shop.example"], "web_size": 1.25, "signed_in": ["post.example"],
        "reading": { "words": true, "size": 32.0, "tint": "Dark", "spaced": true },
        "needs": { "steady": "Most", "rest_to_press": 1.5, "pointer": "VeryLarge", "band": true, "point_to_hear": true, "page_colours": "Stronger", "flash": true, "take_turns": 2.5 },
        "typing": { "large": true, "words": false, "spelling": false, "searches": false, "live": false, "keys": true },
        "lock_on_leaving": false, "know_files": false, "look_in": ["D:\\Letters"], "not_in": ["D:\\Private"], "know_faces": true,
        "lock_minutes": 7, "pin_offered": true, "seen_paper": true,
        "hard": { "seeing": true, "blind": true, "hearing": true, "memory": true, "hands": true, "one_button": true, "speaking": true, "reading": true, "new": true },
        "simple": { "on": true, "places": ["Pictures", "Games"] },
    });
    all.as_object_mut().unwrap().extend(changes.as_object().unwrap().clone());
    all
}

fn samples() -> Value {
    let entry = |id: u64, what: &str, pence: i64, direction: &str| json!({ "id": id, "date": "2026-12-03", "what": what, "pence": pence, "direction": direction, "kind": "Food and drink" });
    let bill = |id: u64, what: &str, every: &str| json!({ "id": id, "what": what, "pence": 1299, "direction": "Out", "kind": "Home", "every": every, "next": "2027-01-31", "day": 31, "by_itself": true });
    json!({
        "favourites": [{ "name": "The allotment", "address": "https://allotment.example/" }, { "name": "Cricket", "address": "https://cricket.example/scores" }],
        "favourite-files": ["C:\\Users\\Arthur\\Documents\\Letter to Jean.docx", "C:\\Users\\Arthur\\Pictures\\Garden.jpg"],
        "people": [
            { "id": 1, "name": "Jean Example", "who": "wife", "phone": "01632 960001", "mobile": "07700 900001", "email": "jean@example.com", "more_emails": ["jean@example.org"],
              "address": "1 Example Lane, Exampleton", "born": { "day": 29, "month": 2, "year": 1944 }, "ties": [{ "to": 2, "how": "mother" }], "room": "https://zoom.us/j/123456789", "helper": true },
            { "id": 2, "name": "Tom Example", "who": "son", "born": { "day": 4, "month": 7, "year": null }, "ties": [{ "to": 1, "how": "son" }, { "to": 3, "how": "grandson" }] },
            { "id": 3, "name": "Albert Example", "who": "father", "born_in": 1912, "gone": true, "died": 1990, "ties": [{ "to": 2, "how": "grandfather" }] },
        ],
        "calendar": {
            "events": [
                { "id": 1, "sort": "Medicine", "title": "Blood pressure tablet", "date": "2026-12-01", "time": "08:30:00", "repeat": "Daily", "warn": "HalfAnHour", "note": "With food", "done": ["2026-12-02"], "ticked": { "2026-12-02": "08:41:00" }, "not_on": ["2026-12-25"], "with": [1] },
                { "id": 2, "sort": "Birthday", "title": "Tom's birthday", "date": "2026-07-04", "repeat": "Yearly", "warn": "DayBefore", "birthday_of": 2 },
                { "id": 3, "sort": "ToDo", "title": "Bins", "date": "2026-12-04", "repeat": "Fortnightly", "warn": "Never" },
            ],
            "reminded": "2026-12-03T09:00:00",
            "later": [[1, "2026-12-03", "2026-12-03T09:10:00"]],
        },
        "help-card": { "name": "Arthur Example", "born": "3 May 1942", "address": "1 Example Lane, Exampleton", "getting_in": "By the side door", "illnesses": "Asthma", "allergies": "Penicillin", "medicines": "A blue inhaler", "doctor": "Example Surgery", "know": "I am deaf" },
        "things": [{ "what": "keys", "place": "in the blue bowl", "when": "2026-12-02T18:05:00" }],
        "everyday": [{ "name": "Feeding the cat", "steps": ["Open a tin", "Put it in the bowl"] }],
        "phrases": ["Yes", "Please speak slowly"],
        "watch": {
            "on": true,
            "services": ["Iplayer", "Itvx", "Channel4", "Five", "YouTube", "Disney", "Netflix", "Prime", "Facebook"],
            "begun": [
                {
                    "show": { "source": "Programmes", "id": "101", "name": "The Harbour Nurse", "year": 2012, "about": "A nurse by the sea.", "sorts": ["Drama"], "channel": "BBC One", "picture": "https://pictures.example/small.jpg", "large": "https://pictures.example/large.jpg", "page": ["Iplayer", "https://www.bbc.co.uk/iplayer/episodes/p0118t80"], "on": ["Iplayer"] },
                    "service": "Iplayer", "address": "https://www.bbc.co.uk/iplayer/episode/m001h2x4",
                    "episode": { "season": 2, "number": 1, "name": "The first letter", "about": "A letter comes.", "shown": "2023-03-06", "picture": "https://pictures.example/letter.jpg" },
                    "next": { "season": 2, "number": 2, "name": "The second letter", "about": "Another comes.", "shown": "2023-03-13", "picture": null },
                    "at": 1500.5, "length": 3600.0, "exact": true, "when": "2026-12-02T20:15:00Z"
                },
                { "show": { "source": "Video", "id": "abcdefghijk", "name": "How to knit a tea cosy" }, "service": "YouTube", "address": "https://www.youtube.com/watch?v=abcdefghijk", "at": 40.0, "length": 600.0, "exact": true, "when": "2026-12-01T10:00:00Z" },
            ],
            "later": [{ "source": "Films", "id": "202", "name": "The Long Walk Home", "year": 1955, "on": ["Netflix"] }],
            "known": ["Iplayer", "YouTube"],
            "film_key": true,
            "video_key": true,
        },
        "money": {
            "entries": [entry(1, "Pension", 88_000, "In"), entry(2, "Bread and milk", 435, "Out")],
            "monthly_budget": 60_000,
            "limits": { "Food and drink": 25_000 },
            "bills": [bill(3, "Water", "Month"), bill(4, "Milkman", "Week"), bill(5, "Telephone", "FourWeeks"), bill(6, "Gas", "ThreeMonths"), bill(7, "Television licence", "Year")],
            "pots": [{ "id": 8, "name": "Holiday", "saved": 12_000, "goal": 50_000 }],
            "banks": [{ "name": "Example Bank", "address": "https://bank.example/" }],
            "next_id": 9,
            "undo": [{ "Added": entry(2, "Bread and milk", 435, "Out") }, { "Budget": 55_000 }, { "Limit": ["Food and drink", null] }, { "Paid": [1, [bill(3, "Water", "Month")]] }],
        },
        "details": { "title": "Mr", "first": "Arthur", "last": "Example", "email": "arthur@example.com", "mobile": "07700 900002", "landline": "01632 960001",
            "line1": "1 Example Lane", "line2": "Upper End", "town": "Exampleton", "county": "Exampleshire", "postcode": "EX1 1AA", "born": "3 May 1942" },
        "settings": settings(json!({ "profile": "LowVision", "spacing": "Roomy", "theme": "Strong", "background": "Own", "lettering": "Dyslexia", "menu": "ColourBlind", "start_mode": "InsteadOfWindows" })),
        "settings-2": settings(json!({ "profile": "Hearing", "spacing": "Close", "theme": "Evening", "background": "Plain", "lettering": "Familiar", "menu": "Plain", "start_mode": "OverWindows" })),
        "settings-3": settings(json!({ "profile": "Reading", "spacing": "Normal", "theme": "Daylight", "background": "Farm", "lettering": "Clear", "menu": "Pastel", "start_mode": "OverWindows" })),
    })
}

/// One kind of record: how it is written, and how it is read.
struct Kind {
    name: &'static str,
    save: fn(&Path, &str, &Value),
    load: fn(&Path, &str) -> Value,
}

fn plain<T: Serialize + DeserializeOwned + Default>(name: &'static str) -> Kind {
    Kind {
        name,
        save: |folder, name, value| Store::new(folder).save(name, &T::deserialize(value).unwrap()).unwrap(),
        load: |folder, name| {
            let (value, state) = Store::new(folder).load::<T>(name);
            assert_eq!(state, Loaded::Normal, "{name} can't be read");
            serde_json::to_value(value).unwrap()
        },
    }
}

fn private<T: Serialize + DeserializeOwned + Default>(name: &'static str) -> Kind {
    Kind {
        name,
        save: |folder, name, value| open(folder).save(name, &T::deserialize(value).unwrap()).unwrap(),
        load: |folder, name| {
            let (value, state) = open(folder).load::<T>(name).expect("it is not locked");
            assert_eq!(state, Loaded::Normal, "{name} can't be read");
            serde_json::to_value(value).unwrap()
        },
    }
}

fn open(folder: &Path) -> Vault {
    let mut vault = Vault::open(folder);
    if vault.is_locked() {
        assert!(matches!(vault.unlock(PIN), Unlock::Open), "the PIN no longer opens it");
    }
    vault
}

fn kinds() -> [Kind; 14] {
    [
        plain::<Favourites>("favourites"),
        plain::<Files>("favourite-files"),
        plain::<People>("people"),
        plain::<Calendar>("calendar"),
        plain::<Card>("help-card"),
        plain::<Things>("things"),
        plain::<Jobs>("everyday"),
        plain::<Phrases>("phrases"),
        plain::<Shelf>("watch"),
        private::<Ledger>("money"),
        private::<Details>("details"),
        plain::<Settings>("settings"),
        plain::<Settings>("settings-2"),
        plain::<Settings>("settings-3"),
    ]
}

/// Writes everything down as this version does, with a PIN or without.
fn write(folder: &Path, pin: bool) {
    fs::create_dir_all(folder).unwrap();
    if pin {
        Vault::open(folder).set_pin(PIN).unwrap();
    }
    let samples = samples();
    let mut inside = Map::new();
    for kind in kinds() {
        (kind.save)(folder, kind.name, &samples[kind.name]);
        inside.insert(kind.name.to_owned(), (kind.load)(folder, kind.name));
    }
    Store::new(folder).save(INSIDE, &inside).unwrap();
}

/// Every place where something that was there before is missing or different.
/// Anything new beside it is fine.
fn lost(before: &Value, now: &Value, at: &str, found: &mut Vec<String>) {
    match (before, now) {
        (Value::Object(before), Value::Object(now)) => {
            for (name, value) in before {
                match now.get(name) {
                    Some(now) => lost(value, now, &format!("{at}.{name}"), found),
                    None => found.push(format!("{at}.{name} is gone")),
                }
            }
        }
        (Value::Array(before), Value::Array(now)) if before.len() == now.len() => {
            for (place, (before, now)) in before.iter().zip(now).enumerate() {
                lost(before, now, &format!("{at}[{place}]"), found);
            }
        }
        _ if before == now => {}
        _ => found.push(format!("{at} was {before} and is now {now}")),
    }
}

fn saved() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/saved")
}

/// The folder of each version, the oldest first.
fn versions() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = fs::read_dir(saved()).unwrap().map(|entry| entry.unwrap().path()).collect();
    all.sort_by_key(|path| path.file_name().unwrap().to_str().unwrap().split('.').map(|part| part.parse().unwrap()).collect::<Vec<u32>>());
    all
}

#[test]
fn what_every_version_saved_still_opens_unchanged() {
    let versions = versions();
    assert!(versions.len() >= 2);
    for version in versions {
        for lock in ["no pin", "pin"] {
            // Opening may write, so the kept ones are never opened themselves.
            let folder = tempfile::tempdir().unwrap();
            for file in fs::read_dir(version.join(lock)).unwrap() {
                let file = file.unwrap();
                fs::write(folder.path().join(file.file_name()), fs::read(file.path()).unwrap()).unwrap();
            }
            let inside: Map<String, Value> = Store::new(folder.path()).load(INSIDE).0;
            assert!(!inside.is_empty());
            let mut found = Vec::new();
            for kind in kinds().iter().filter(|kind| inside.contains_key(kind.name)) {
                let before = &inside[kind.name];
                let now = (kind.load)(folder.path(), kind.name);
                lost(before, &now, kind.name, &mut found);
                // It is still all there after this version has saved it.
                (kind.save)(folder.path(), kind.name, &now);
                lost(before, &(kind.load)(folder.path(), kind.name), kind.name, &mut found);
            }
            assert!(found.is_empty(), "This version would lose what {} saved ({lock}):\n{}", version.display(), found.join("\n"));
        }
    }
}

/// When something new is kept, records with it in are needed too, or a later
/// version could lose it without anybody noticing.
#[test]
fn the_newest_saved_records_have_everything_in_them() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), false);
    let now: Value = Store::new(folder.path()).load(INSIDE).0;
    let newest = versions().pop().unwrap();
    let kept: Value = Store::new(newest.join("no pin")).load(INSIDE).0;
    let mut found = Vec::new();
    lost(&now, &kept, "", &mut found);
    assert!(
        found.is_empty(),
        "What is kept has changed since {}:\n{}\nGive the new parts a value in samples(), run\n  COMPANION_SAVE_AS=<the next version> cargo test -p companion_core --test saved -- --ignored\nand commit the new folder. Never change an old one.",
        newest.display(),
        found.join("\n")
    );
}

#[test]
#[ignore = "writes the records of this version, to be kept"]
fn write_the_records_of_this_version() {
    let folder = saved().join(std::env::var("COMPANION_SAVE_AS").expect("COMPANION_SAVE_AS is the version, such as 0.19.0"));
    assert!(!folder.exists(), "{} is already there", folder.display());
    write(&folder.join("no pin"), false);
    write(&folder.join("pin"), true);
}

/// For `scripts/try-real-update.py`: what a real computer had saved before an
/// update, and has now.
#[test]
#[ignore = "compares two folders from a real computer"]
fn two_folders_hold_the_same() {
    let folder = |name: &str| PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("{name} is the folder")));
    let (before, after) = (folder("COMPANION_BEFORE"), folder("COMPANION_AFTER"));
    // The version before may not have kept every kind yet, and then there is nothing
    // of it to lose. Private records have more after their name.
    let files: Vec<String> = fs::read_dir(&before).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    let was_there = |name: &str| files.iter().any(|file| file.strip_prefix(name).is_some_and(|rest| rest == ".json" || rest.starts_with("-locked")));
    let kinds: Vec<Kind> = kinds().into_iter().filter(|kind| was_there(kind.name)).collect();
    assert!(kinds.len() >= 9, "only {} kinds of record were there before", kinds.len());
    let mut found = Vec::new();
    for kind in kinds {
        let mut had = (kind.load)(&before, kind.name);
        if let Some(calendar) = had.as_object_mut().filter(|_| kind.name == "calendar") {
            // Which reminders have been given goes on changing by itself.
            calendar.retain(|name, _| name == "events");
        }
        lost(&had, &(kind.load)(&after, kind.name), kind.name, &mut found);
    }
    assert!(found.is_empty(), "This was lost:\n{}", found.join("\n"));
}
