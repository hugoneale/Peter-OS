//! Drives the real interface through the same names a screen reader uses.

use crate::app::App;
use companion_core::{
    intent::Page,
    money::Direction,
    settings::{Profile, Settings},
    storage::Store,
};
use companion_platform::Folders;
use eframe::egui;
use egui_kittest::{Harness, kittest::Queryable};
use std::{fs, path::Path, time::Duration};

const PLACES: [&str; 11] = [
    "Home", "SafeSerf", "My Money", "Documents", "Pictures", "Email", "My Files", "Help", "Settings",
    "Turn off", companion_platform::LEAVE_BUTTON,
];

struct Computer {
    dir: tempfile::TempDir,
}

impl Computer {
    fn new(settings: Settings) -> Self {
        let dir = tempfile::tempdir().unwrap();
        Store::new(dir.path().join("data")).save("settings", &settings).unwrap();
        for name in ["Documents/Electricity bill March.pdf", "Documents/Letter to the council.docx", "Documents/Household.xlsx", "Documents/setup.exe", "Pictures/note.txt"] {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"x").unwrap();
        }
        for (i, name) in ["Garden", "Beach", "Birthday", "Walk", "Christmas", "Grandchildren", "Boat"].iter().enumerate() {
            let shade = |x: u32, y: u32| {
                let sky = y < 180 + ((x as f32 / 60.0 + i as f32).sin() * 40.0) as u32;
                let base = if sky { [120 + 15 * i as u8, 170, 220] } else { [60, 110 + 12 * i as u8, 70] };
                image::Rgb(base.map(|c| c.saturating_add((y / 12) as u8)))
            };
            image::RgbImage::from_fn(600, 400, shade).save(dir.path().join(format!("Pictures/{name}.png"))).unwrap();
        }
        Self { dir }
    }

    fn open(&self) -> Harness<'static, App> {
        let root = self.dir.path().to_owned();
        let folder = |name: &str| Some(root.join(name));
        let folders = Folders { documents: folder("Documents"), pictures: folder("Pictures"), downloads: None, desktop: None };
        let data = root.join("data");
        let mut harness = Harness::builder()
            .with_size([1280.0, 760.0])
            .with_max_steps(8)
            .build_eframe(move |cc| App::new(&cc.egui_ctx, &data, folders, false));
        settle(&mut harness);
        harness
    }

    fn data(&self) -> std::path::PathBuf {
        self.dir.path().join("data")
    }
}

/// Some work happens on other threads, so a fixed number of frames is used.
fn settle(harness: &mut Harness<'_, App>) {
    for _ in 0..40 {
        harness.run_steps(2);
        if !harness.state().is_looking_for_files() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    harness.run_steps(3);
}

fn press(harness: &mut Harness<'_, App>, label: &str) {
    harness.get_by_role_and_label(egui::accesskit::Role::Button, label).scroll_to_me();
    harness.run_steps(3);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, label).click();
    settle(harness);
}

fn ready() -> Settings {
    Settings { setup_done: true, ..Settings::default() }
}

#[test]
fn navigation_never_moves() {
    for profile in Profile::ALL {
        let mut settings = ready();
        settings.apply_profile(profile);
        let computer = Computer::new(settings);
        let mut harness = computer.open();
        let places = |h: &Harness<'_, App>| {
            PLACES.map(|name| h.get_by_role_and_label(egui::accesskit::Role::Button, name).rect())
        };
        let at_first = places(&harness);
        assert!(at_first.iter().all(|rect| rect.bottom() <= 760.0 && rect.height() >= 36.0), "{profile:?}: {at_first:?}");
        assert!(at_first.windows(2).all(|pair| pair[0].bottom() <= pair[1].top()));
        for name in &PLACES[..9] {
            press(&mut harness, name);
            assert_eq!(places(&harness), at_first, "{profile:?} on {name}");
            // The assistant stays along the bottom, and the page keeps its room.
            let bar = harness.get_by_label_contains("Your assistant:").rect();
            assert!(bar.width() > 150.0 && bar.top() > 580.0 && bar.bottom() < 760.0, "{profile:?} on {name}: {bar:?}");
        }
    }
}

#[test]
fn normal_windows_is_two_presses_from_every_screen() {
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    for name in &PLACES[..9] {
        press(&mut harness, name);
        press(&mut harness, companion_platform::LEAVE_BUTTON);
        press(&mut harness, "Stay here");
    }
    press(&mut harness, companion_platform::LEAVE_BUTTON);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Yes, go back").click();
    harness.step();
    let commands = &harness.output().viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(commands.contains(&egui::ViewportCommand::Close), "{commands:?}");
}

#[test]
fn money_is_saved_and_can_be_undone() {
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    press(&mut harness, "My Money");
    press(&mut harness, "Add money spent");
    harness.get_by_label("What was it for?").focus();
    harness.run_steps(2);
    harness.get_by_label("What was it for?").type_text("Groceries");
    harness.run_steps(2);
    harness.get_by_label("How much, in pounds?").focus();
    harness.run_steps(2);
    harness.get_by_label("How much, in pounds?").type_text("42.50");
    settle(&mut harness);
    press(&mut harness, "Save");
    let saved = fs::read_to_string(computer.data().join("money-locked.json")).unwrap();
    assert!(!saved.contains("Groceries") && !saved.contains("4250"), "{saved}");
    assert!(!computer.data().join("money.json").exists());
    drop(harness);

    let mut harness = computer.open();
    press(&mut harness, "My Money");
    assert_eq!(harness.state().ledger.entries[0].pence, 4250);
    press(&mut harness, "Undo");
    assert!(harness.state().ledger.entries.is_empty());
}

#[test]
fn a_letter_saves_itself_and_comes_back() {
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    press(&mut harness, "Documents");
    press(&mut harness, "Write a letter");
    harness.get_by_label("Your letter").focus();
    harness.run_steps(2);
    harness.get_by_label("Your letter").type_text("My bins were missed.");
    harness.run_steps(2);
    // Leaving the screen saves straight away.
    press(&mut harness, "Home");
    let folder = computer.dir.path().join("Documents/Companion Letters");
    let letter = fs::read_dir(folder).unwrap().next().unwrap().unwrap().path();
    assert!(fs::read_to_string(letter).unwrap().contains("My bins were missed."));
    drop(harness);

    let mut harness = computer.open();
    press(&mut harness, "Help");
    press(&mut harness, "What was I doing?");
    assert!(harness.state().letter.is_some() && harness.state().page == Page::Documents);
}

#[test]
fn asking_in_words_finds_a_file_and_never_a_program() {
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    let ctx = harness.ctx.clone();
    harness.state_mut().request("Where did I save my electricity bill?", &ctx);
    settle(&mut harness);
    harness.get_by_label("Open Electricity bill March");
    assert!(harness.query_by_label("Open Household").is_none());
    assert!(harness.state().files.iter().all(|file| file.name != "setup"));
}

#[test]
fn a_pin_protects_money_and_a_code_gets_back_in() {
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    press(&mut harness, "Settings");
    let card = |h: &mut Harness<'_, App>, name: &str| {
        h.get_by_label_contains(name).click();
        settle(h);
    };
    card(&mut harness, "Privacy and PIN.");
    press(&mut harness, "Yes, choose a PIN");
    let pin = |h: &mut Harness<'_, App>, digits: &str| {
        for digit in digits.chars() {
            press(h, &digit.to_string());
        }
        press(h, "OK");
    };
    pin(&mut harness, "2580");
    pin(&mut harness, "2580");
    let code = harness.get_by(|node| node.role() == egui::accesskit::Role::Label && node.value().is_some_and(|text| text.len() == 24 && text.matches('-').count() == 4));
    use egui_kittest::kittest::NodeT;
    let code = code.accesskit_node().value().unwrap();
    press(&mut harness, "I have it safely");
    drop(harness);

    let mut harness = computer.open();
    press(&mut harness, "My Money");
    assert!(!harness.state().money_is_open());
    pin(&mut harness, "1357");
    assert!(!harness.state().money_is_open());
    pin(&mut harness, "2580");
    assert!(harness.state().money_is_open());
    // Nothing private stays loaded on other screens.
    press(&mut harness, "Home");
    assert!(!harness.state().money_is_open());
    drop(harness);

    let mut harness = computer.open();
    press(&mut harness, "My Money");
    press(&mut harness, "I have forgotten my PIN");
    harness.get_by_label("Recovery code").focus();
    harness.run_steps(2);
    harness.get_by_label("Recovery code").type_text(&code);
    harness.run_steps(2);
    press(&mut harness, "Open my records");
    assert!(harness.state().money_is_open());
}

/// A pretend AI service on another computer, as far as the program knows.
#[test]
fn the_ai_must_ask_before_it_reads_a_letter() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let look = r#"{"choices":[{"message":{"content":null,"tool_calls":[{"id":"1","type":"function","function":{"name":"look_closer","arguments":"{\"part\":\"letter\"}"}}]}}]}"#;
    let done = r#"{"choices":[{"message":{"content":"It reads well."}}]}"#;
    let server = std::thread::spawn(move || {
        [look, done, look, done].map(|answer| {
            let (mut stream, _) = listener.accept().unwrap();
            let (mut got, mut buffer) = (String::new(), [0; 65536]);
            while !got.ends_with('}') {
                let count = stream.read(&mut buffer).unwrap();
                got += &String::from_utf8_lossy(&buffer[..count]);
            }
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).unwrap();
            got
        })
    });
    let mut settings = ready();
    settings.name = "Margaret".into();
    let computer = Computer::new(settings);
    let mut harness = computer.open();
    let ctx = harness.ctx.clone();
    let services = &mut harness.state_mut().brain.services;
    services.add("Test", &format!("http://127.0.0.1:{port}/v1")).unwrap();
    services.on = true;
    services.current_mut().unwrap().model = "m".into();
    harness.state_mut().new_letter(&ctx);
    let wait = |h: &mut Harness<'_, App>| {
        for _ in 0..200 {
            h.run_steps(1);
            if !h.state().brain.is_thinking() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        h.run_steps(3);
    };
    // This one is on the same computer, so nothing leaves and no question is needed.
    harness.state_mut().request("Is the letter I am writing polite enough to send?", &ctx);
    wait(&mut harness);
    wait(&mut harness);
    harness.get_by_label("It reads well.");
    harness.state_mut().brain.pretend_online = true;
    harness.state_mut().request("Is the letter I am writing polite enough to send?", &ctx);
    wait(&mut harness);
    press(&mut harness, "No, keep it private");
    wait(&mut harness);
    drop(harness);
    let sent = server.join().unwrap();
    assert!(sent.iter().all(|text| !text.contains("Margaret, ") && !text.contains("name is")));
    assert!(sent[1].contains("Dear") && !sent[2].contains("Dear") && !sent[3].contains("Dear"));
    assert!(sent[3].contains("The user said no"));
}

#[test]
fn favourites_can_be_taken_out_and_stay_out() {
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    press(&mut harness, "SafeSerf");
    harness.get_by_label_contains("NHS, favourite");
    press(&mut harness, "Remove NHS");
    drop(harness);
    let mut harness = computer.open();
    press(&mut harness, "SafeSerf");
    assert!(harness.query_by_label_contains("NHS, favourite").is_none());
    harness.get_by_label_contains("GOV.UK, favourite");
}

#[test]
fn private_web_pages_need_a_yes_and_no_page_is_offered_when_turned_off() {
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    press(&mut harness, "SafeSerf");
    let mut show = |address: &str, private: bool| {
        let app = harness.state_mut();
        app.web.pages = vec![crate::web::Page { tab: 1, address: address.into(), title: "Secret title".into(), private, ..Default::default() }];
        app.web.current = Some(1);
        (app.part("web-page").map(|part| part.private), app.part("web-picture").map(|part| part.private), app.web_place())
    };
    assert_eq!(show("https://www.bbc.co.uk/news", false).0, Some(false));
    assert_eq!(show("https://www.bbc.co.uk/news", true).0, Some(true));
    assert_eq!(show("https://online.lloydsbank.co.uk/", false).0, Some(true));
    assert_eq!(show("https://email.bt.com/mail/", false).0, Some(true));
    assert_eq!(show("https://www.bbc.co.uk/news", false).1, None);
    harness.state_mut().settings.ai_sees_web = true;
    assert_eq!(harness.state().part("web-picture").map(|part| part.private), Some(true));
    harness.state_mut().settings.ai_reads_web = false;
    assert!(harness.state().part("web-page").is_none());
}

#[test]
fn every_button_has_a_name() {
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    for name in &PLACES[..9] {
        press(&mut harness, name);
        for node in harness.query_all_by(|node| node.role() == egui::accesskit::Role::Button) {
            use egui_kittest::kittest::NodeT;
            let label = node.accesskit_node().label().unwrap_or_default();
            assert!(!label.trim().is_empty(), "a button on {name} has no name");
        }
    }
}

fn stick(place: &Path) -> companion_platform::Device {
    companion_platform::Device {
        id: "stick".into(),
        kind: companion_platform::DeviceKind::Stick,
        name: "HOLIDAY".into(),
        place: Some(place.into()),
        size: Some(16_000_000_000),
        free: Some(9_000_000_000),
        drive: Some("ABCD-1234".into()),
        read_only: false,
        wireless: false,
        known: true,
        connected: true,
        battery: None,
        trouble: None,
    }
}

/// Waits for copying and other slow work.
fn wait_for(harness: &mut Harness<'_, App>, ready: impl Fn(&App) -> bool) {
    for _ in 0..300 {
        harness.run_steps(1);
        if ready(harness.state()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(ready(harness.state()), "it took too long: {}", harness.state().caption());
    settle(harness);
}

#[test]
fn a_usb_stick_can_be_looked_at_and_copied_from() {
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    let ctx = harness.ctx.clone();
    let place = computer.dir.path().join("stick");
    fs::create_dir_all(place.join("DCIM")).unwrap();
    fs::write(place.join("DCIM/Lake.jpg"), b"lake").unwrap();
    fs::copy(computer.dir.path().join("Pictures/Garden.png"), place.join("DCIM/P1.png")).unwrap();
    fs::write(place.join("Recipe.docx"), b"soup").unwrap();
    fs::write(place.join("virus.exe"), b"no").unwrap();
    harness.state_mut().devices_changed(vec![]);
    harness.state_mut().devices_changed(vec![stick(&place)]);
    press(&mut harness, "My Files");
    harness.get_by_label_contains("HOLIDAY. USB stick").click();
    wait_for(&mut harness, |app| app.devices.browse.as_ref().is_some_and(|browse| browse.entries.is_some()));
    assert!(harness.query_by_label_contains("virus").is_none());
    press(&mut harness, "Copy Recipe.docx to this computer");
    wait_for(&mut harness, |app| app.devices.copying.is_none());
    assert_eq!(fs::read(computer.dir.path().join("Documents/Recipe.docx")).unwrap(), b"soup");
    // The list is read again after a copy.
    wait_for(&mut harness, |app| app.devices.browse.as_ref().is_some_and(|browse| browse.entries.is_some()));
    settle(&mut harness);
    // Only the photograph that is not already in Pictures is copied.
    press(&mut harness, "Open DCIM. Folder");
    wait_for(&mut harness, |app| app.devices.browse.as_ref().is_some_and(|browse| browse.entries.is_some()));
    press(&mut harness, "HOLIDAY");
    wait_for(&mut harness, |app| app.devices.browse.as_ref().is_some_and(|browse| browse.entries.is_some()));
    harness.state_mut().copy_new_photos(&ctx);
    wait_for(&mut harness, |app| !app.devices.is_busy());
    let album = fs::read_dir(computer.dir.path().join("Pictures")).unwrap().flatten().find(|entry| entry.path().is_dir()).unwrap().path();
    assert!(album.file_name().unwrap().to_string_lossy().starts_with("From HOLIDAY"));
    assert!(album.join("Lake.jpg").exists() && !album.join("P1.png").exists());
    // Putting a file on it.
    press(&mut harness, "Put files on it");
    press(&mut harness, "Copy Electricity bill March");
    wait_for(&mut harness, |app| app.devices.copying.is_none());
    assert!(place.join("Electricity bill March.pdf").exists(), "{}", harness.state().caption());
    // Pulled out without warning.
    harness.state_mut().devices_changed(vec![]);
    settle(&mut harness);
    harness.get_by_label_contains("was taken out before it was ready");
}

#[test]
fn backups_are_made_and_lost_files_come_back() {
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    let ctx = harness.ctx.clone();
    let place = computer.dir.path().join("stick");
    fs::create_dir_all(&place).unwrap();
    harness.state_mut().devices_changed(vec![stick(&place)]);
    harness.state_mut().open_settings(crate::pages::settings::Part::Backups, &ctx);
    settle(&mut harness);
    harness.get_by_label_contains("Use this HOLIDAY").click();
    wait_for(&mut harness, |app| app.devices.plan.last.is_some());
    let letter = computer.dir.path().join("Documents/Letter to the council.docx");
    assert!(place.join("Companion Backup/Latest").exists());
    fs::remove_file(&letter).unwrap();
    press(&mut harness, "See what is missing here");
    wait_for(&mut harness, |app| app.devices.missing.is_some());
    harness.get_by_label_contains("Letter to the council.docx, in Documents");
    press(&mut harness, "Bring these back");
    wait_for(&mut harness, |app| app.devices.missing.is_none() && !app.devices.is_busy());
    assert!(letter.exists());
    // A month later there is a reminder on Home.
    harness.state_mut().devices.plan.last = Some(companion_core::intent::today() - chrono::TimeDelta::days(40));
    harness.state_mut().devices_changed(vec![]);
    press(&mut harness, "Home");
    harness.get_by_label_contains("Your backup is getting old");
}

#[test]
fn photographs_go_into_albums_and_can_go_back() {
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    let pictures = computer.dir.path().join("Pictures");
    press(&mut harness, "Pictures");
    press(&mut harness, "Choose photographs");
    let tick = |h: &mut Harness<'_, App>, name: &str| {
        h.get_by_label_contains(&format!("Photograph {name},")).click();
        settle(h);
    };
    tick(&mut harness, "Boat");
    tick(&mut harness, "Walk");
    press(&mut harness, "Add to an album");
    press(&mut harness, "Put them in a new album");
    harness.get_by_label("Name of the album").focus();
    harness.run_steps(2);
    harness.get_by_label("Name of the album").type_text("Christmas 2025");
    harness.run_steps(2);
    press(&mut harness, "Save the name");
    press(&mut harness, "Move them");
    assert!(pictures.join("Christmas 2025/Boat.png").exists() && !pictures.join("Boat.png").exists());
    press(&mut harness, "Undo that");
    assert!(pictures.join("Boat.png").exists() && !pictures.join("Christmas 2025/Boat.png").exists());
    press(&mut harness, "Albums");
    press(&mut harness, "Christmas 2025, 0 photographs");
    press(&mut harness, "Change its name");
    harness.get_by_label("Name of the album").focus();
    harness.run_steps(2);
    harness.get_by_label("Name of the album").type_text(" party");
    harness.run_steps(2);
    press(&mut harness, "Save the name");
    assert!(pictures.join("Christmas 2025 party").is_dir());
    press(&mut harness, "Remove this album");
    press(&mut harness, "Yes, remove the album");
    assert!(!pictures.join("Christmas 2025 party").exists());
    assert_eq!(fs::read_dir(&pictures).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "png")).count(), 7);
}

/// Saves a picture of every screen. Run with:
/// `SCREENS=folder cargo test -p companion_shell -- --ignored`
#[test]
#[ignore = "needs a graphics driver"]
fn pictures_of_every_screen() {
    let out = std::env::var("SCREENS").unwrap_or_else(|_| "screens".into());
    fs::create_dir_all(&out).unwrap();
    let snap = |harness: &mut Harness<'_, App>, name: &str| {
        harness.run_steps(2);
        harness.render().unwrap().save(Path::new(&out).join(format!("{name}.png"))).unwrap();
    };
    let computer = Computer::new(Settings::default());
    let mut harness = computer.open();
    snap(&mut harness, "0-welcome");
    press(&mut harness, "Next");
    snap(&mut harness, "0-start");

    for profile in Profile::ALL {
        let mut settings = ready();
        settings.name = "Margaret".into();
        settings.apply_profile(profile);
        let computer = Computer::new(settings);
        let mut harness = computer.open();
        let day = companion_core::intent::today();
        press(&mut harness, "My Money");
        let ledger = &mut harness.state_mut().ledger;
        ledger.add(day, "Pension", 92_000, Direction::In);
        ledger.add(day, "Electricity", 8_640, Direction::Out);
        ledger.add(day, "Groceries", 5_215, Direction::Out);
        ledger.set_budget(Some(60_000));
        assert!(harness.state_mut().money_changed());
        for name in &PLACES[..9] {
            press(&mut harness, name);
            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(10));
                harness.run_steps(1);
            }
            snap(&mut harness, &format!("{profile:?}-{name}"));
        }
        press(&mut harness, companion_platform::LEAVE_BUTTON);
        snap(&mut harness, &format!("{profile:?}-dialog-yellow"));
        press(&mut harness, "Stay here");
        press(&mut harness, "Turn off");
        snap(&mut harness, &format!("{profile:?}-dialog-red"));
        press(&mut harness, "Stay here");
        press(&mut harness, "Documents");
        press(&mut harness, "Write a letter");
        snap(&mut harness, &format!("{profile:?}-letter"));
        use crate::pages::settings::Part;
        let ctx = harness.ctx.clone();
        for part in [Part::Reading, Part::Looks, Part::Voice, Part::Assistant, Part::Privacy, Part::Backups, Part::Starting] {
            harness.state_mut().open_settings(part, &ctx);
            settle(&mut harness);
            snap(&mut harness, &format!("{profile:?}-Settings-{part:?}"));
        }
    }
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    let ctx = harness.ctx.clone();
    let place = computer.dir.path().join("stick");
    fs::create_dir_all(place.join("Holiday photographs")).unwrap();
    for name in ["Recipe.docx", "Garden plan.pdf", "Brass band.mp3"] {
        fs::write(place.join(name), b"x").unwrap();
    }
    let kinds = [("HOLIDAY", companion_platform::DeviceKind::Stick), ("Canon camera", companion_platform::DeviceKind::Camera), ("Pixel phone", companion_platform::DeviceKind::Phone)];
    let mut list: Vec<_> = kinds.map(|(name, kind)| companion_platform::Device { id: name.into(), name: name.into(), kind, ..stick(&place) }).into();
    list.push(companion_platform::Device { id: "h".into(), name: "Sony headphones".into(), kind: companion_platform::DeviceKind::Headphones, wireless: true, battery: Some(80), ..stick(&place) });
    harness.state_mut().devices_changed(list);
    press(&mut harness, "My Files");
    snap(&mut harness, "files-devices");
    press(&mut harness, "Connected devices");
    snap(&mut harness, "connected-devices");
    press(&mut harness, "Back to My Files");
    harness.get_by_label_contains("HOLIDAY. USB stick").click();
    wait_for(&mut harness, |app| app.devices.browse.as_ref().is_some_and(|browse| browse.entries.is_some()));
    snap(&mut harness, "stick-open");
    harness.state_mut().open_settings(crate::pages::settings::Part::Backups, &ctx);
    settle(&mut harness);
    harness.get_by_label_contains("Use this HOLIDAY").click();
    wait_for(&mut harness, |app| app.devices.plan.last.is_some());
    snap(&mut harness, "backups");
    let pictures = computer.dir.path().join("Pictures");
    for (album, name) in [("Christmas 2025", "Christmas"), ("Holidays/Wales", "Beach"), ("Family", "Birthday")] {
        fs::create_dir_all(pictures.join(album)).unwrap();
        fs::rename(pictures.join(format!("{name}.png")), pictures.join(album).join(format!("{name}.png"))).unwrap();
    }
    harness.state_mut().look_for_files(&ctx);
    settle(&mut harness);
    press(&mut harness, "Pictures");
    press(&mut harness, "Choose photographs");
    let pause = |h: &mut Harness<'_, App>| for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        h.run_steps(1);
    };
    harness.get_by_label_contains("Photograph Boat,").click();
    pause(&mut harness);
    snap(&mut harness, "pictures-choosing");
    press(&mut harness, "Albums");
    pause(&mut harness);
    snap(&mut harness, "albums");
    press(&mut harness, "Christmas 2025, 1 photograph");
    pause(&mut harness);
    snap(&mut harness, "album");

    use companion_core::settings::{Lettering, MenuColours, Theme};
    let looks = [
        ("daylight", Theme::Daylight, MenuColours::Pastel, Lettering::Clear),
        ("colour-blind", Theme::Evening, MenuColours::ColourBlind, Lettering::Familiar),
        ("dyslexia", Theme::Evening, MenuColours::Pastel, Lettering::Dyslexia),
    ];
    for (name, theme, menu, lettering) in looks {
        let computer = Computer::new(Settings { theme, menu, lettering, ..ready() });
        snap(&mut computer.open(), &format!("look-{name}"));
    }
}

#[test]
fn a_new_tab_keeps_what_is_typed_in_its_search_box() {
    let computer = Computer::new(ready());
    let mut harness = computer.open();
    press(&mut harness, "SafeSerf");
    let app = harness.state_mut();
    app.web.pages = vec![crate::web::Page { tab: 1, address: "https://example.com/".into(), ..Default::default() }, crate::web::Page { tab: 3, ..Default::default() }];
    app.web.current = Some(1);
    settle(&mut harness);
    harness.get_by_role_and_label(egui::accesskit::Role::Tab, "New page").click();
    settle(&mut harness);
    for word in ["tea", " cakes"] {
        harness.event(egui::Event::Text(word.into()));
        settle(&mut harness);
    }
    assert_eq!(harness.state().web.looking_for, "tea cakes");
    // The address at the top is a different box, and one does not empty the other.
    harness.get_by_label("Address, or words to look for").click();
    settle(&mut harness);
    harness.event(egui::Event::Text("example.org".into()));
    settle(&mut harness);
    assert_eq!((harness.state().web.typed.as_str(), harness.state().web.looking_for.as_str()), ("example.org", "tea cakes"));
}
