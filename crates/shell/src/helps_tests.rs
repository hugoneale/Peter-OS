//! Help for people who find something hard, used through the real screens.

use crate::{
    app::App,
    helps::SPOTS,
    needs::Helper,
    sheets::Sheet,
    tests::{Computer, WINDOWS, press, ready, settle},
};
use companion_core::{
    calendar::{Event, Repeat, Sort},
    intent::{Page, today},
    settings::{Need, Settings, Simple},
};
use companion_voice::Heard;
use eframe::egui::{self, Key, Modifiers, accesskit::Role};
use egui_kittest::{Harness, kittest::Queryable};

fn with(need: Need) -> Settings {
    let mut settings = ready();
    settings.set_need(need, true);
    settings
}

fn key(harness: &mut Harness<'_, App>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    settle(harness);
}

#[test]
fn somebody_who_cannot_see_can_begin_with_the_space_bar() {
    let computer = Computer::new(Settings::default());
    let mut h = computer.open();
    key(&mut h, Modifiers::NONE, Key::Space);
    let app = h.state();
    assert!(app.settings.hard.is(Need::Blind) && app.settings.speak && app.settings.needs.point_to_hear);
    assert_eq!(app.setup_step, 1);
    assert!(app.caption().contains("Press Tab"), "{}", app.caption());
    // More than one thing can be hard.
    h.get_by_role_and_label(Role::CheckBox, Need::Hearing.name()).click();
    settle(&mut h);
    assert!(h.state().settings.needs.flash && h.state().settings.speak);
    press(&mut h, "Next");
    assert!(h.state().caption().contains("Step 3 of 8"), "{}", h.state().caption());
    key(&mut h, Modifiers::NONE, Key::F1);
    assert!(h.state().caption().contains("Step 3 of 8"));
    // It is a choice only on the first two screens, so a space is a space later.
    let computer = Computer::new(Settings::default());
    let mut h = computer.open();
    press(&mut h, "Next");
    press(&mut h, "Next");
    key(&mut h, Modifiers::NONE, Key::Space);
    assert!(!h.state().settings.hard.is(Need::Blind));
}

#[test]
fn every_place_has_a_key() {
    let computer = Computer::new(with(Need::Blind));
    let mut h = computer.open();
    key(&mut h, Modifiers::ALT, Key::Num5);
    assert_eq!(h.state().page, Page::Photos);
    key(&mut h, Modifiers::NONE, Key::F1);
    assert!(h.state().caption().starts_with("You are in Pictures."), "{}", h.state().caption());
    key(&mut h, Modifiers::NONE, Key::F1);
    assert_eq!(h.state().sheets.last(), Some(&Sheet::Keys));
    key(&mut h, Modifiers::NONE, Key::Escape);
    key(&mut h, Modifiers::ALT, Key::H);
    assert_eq!(h.state().sheets.last(), Some(&Sheet::HelpNow));
}

#[test]
fn the_simpler_home_has_little_on_it_and_a_way_back() {
    let computer = Computer::new(with(Need::Memory));
    let mut h = computer.open();
    let day = today();
    h.state_mut().days.all.events.push(Event { id: 7, sort: Sort::Medicine, title: "White tablet".into(), repeat: Repeat::Daily, ..Event::new(day) });
    settle(&mut h);
    assert!(h.query_by_label("My Files").is_none() && h.query_by_label("Settings").is_none());
    h.get_by_label_contains("It is ");
    h.get_by_label("White tablet");
    press(&mut h, "I have taken it");
    assert!(h.state().days.all.events[0].done.contains(&day) && h.state().days.all.events[0].ticked.contains_key(&day));
    h.get_by_label("Nothing else today.");
    // Each place keeps the same spot in the list, and Home always leads back.
    let home = h.get_by_role_and_label(Role::Button, "Home").rect();
    press(&mut h, "Calendar");
    assert_eq!((h.state().page, h.get_by_role_and_label(Role::Button, "Home").rect()), (Page::Calendar, home));
    press(&mut h, "Home");
    press(&mut h, "Help now");
    assert_eq!(h.state().sheets.last(), Some(&Sheet::HelpNow));
    h.get_by_label_contains("Companion can't ring for you");
    press(&mut h, "Close");
    press(&mut h, "Help");
    h.get_by_label_contains("bring back everything").click_accesskit();
    settle(&mut h);
    assert_eq!(h.state().page, Page::Settings);
    h.get_by_label_contains("What is hard for me").click_accesskit();
    settle(&mut h);
    h.get_by_role_and_label(Role::CheckBox, "Show the simpler Home").click_accesskit();
    settle(&mut h);
    h.get_by_role_and_label(Role::Button, "My Files");
    // Every name that is chosen from is one that is known.
    assert!(Simple::default().places.iter().all(|name| SPOTS.iter().any(|spot| spot.name == name)));
}

#[test]
fn nothing_is_added_for_whoever_does_not_need_it() {
    let computer = Computer::new(ready());
    let h = computer.open();
    assert!(h.query_by_label("Help now").is_none() && h.query_by_label("Where I put things").is_none());
    let computer = Computer::new(with(Need::Hearing));
    let h = computer.open();
    h.get_by_role_and_label(Role::Button, "Talk with somebody");
}

#[test]
fn it_remembers_where_things_are() {
    let computer = Computer::new(ready());
    let mut h = computer.open();
    let ctx = h.ctx.clone();
    h.state_mut().search_everything("where did I put my keys?", &ctx);
    assert!(h.state().caption().contains("You have not told me"), "{}", h.state().caption());
    h.state_mut().search_everything("I put my keys in the blue bowl", &ctx);
    h.state_mut().search_everything("did I take my tablets?", &ctx);
    assert!(h.state().caption().contains("don't take it again"), "{}", h.state().caption());
    drop(h);
    // The next day, after the computer was turned off.
    let mut h = computer.open();
    let ctx = h.ctx.clone();
    h.state_mut().request("where are my keys", &ctx);
    assert!(h.state().caption().contains("in the blue bowl"), "{}", h.state().caption());
    // A letter is looked for among the files, as before.
    h.state_mut().search_everything("where did I put my letter to the council", &ctx);
    assert!(!h.state().caption().contains("You have not told me"), "{}", h.state().caption());
    h.state_mut().request("I've fallen over", &ctx);
    assert_eq!(h.state().sheets.last(), Some(&Sheet::HelpNow));
}

#[test]
fn the_help_card_and_jobs_are_kept() {
    let computer = Computer::new(ready());
    let mut h = computer.open();
    h.state_mut().open_sheet(Sheet::HelpNow);
    settle(&mut h);
    press(&mut h, "Fill it in");
    h.get_by_label("Allergies").click();
    settle(&mut h);
    h.get_by_label("Allergies").type_text("Penicillin");
    settle(&mut h);
    press(&mut h, "Done");
    h.get_by_label("Penicillin");
    h.state_mut().open_sheet(Sheet::Everyday);
    settle(&mut h);
    h.get_by_label_contains("Going out").click();
    settle(&mut h);
    assert_eq!(h.state().caption(), "Is the cooker off?");
    press(&mut h, "Done. Next step");
    assert_eq!(h.state().caption(), "Do you have your keys?");
    press(&mut h, "Change this job");
    h.state_mut().helps.job_steps = "Take the bus pass".into();
    press(&mut h, "Save");
    drop(h);
    let h = computer.open();
    assert_eq!(h.state().helps.card.allergies, "Penicillin");
    assert_eq!(h.state().helps.jobs.0[0].steps, ["Take the bus pass"]);
}

#[test]
fn what_people_say_is_shown_and_not_kept() {
    let computer = Computer::new(with(Need::Hearing));
    let mut h = computer.open();
    press(&mut h, "Talk with somebody");
    h.state_mut().heard_beside(Heard::Words("Would you like some tea?".into()));
    settle(&mut h);
    h.get_by_label("Would you like some tea?");
    h.state_mut().helps.mine = "Yes please, with milk".into();
    settle(&mut h);
    press(&mut h, "Show it large");
    let shown = h.get_by_label("Yes please, with milk").rect();
    assert!(shown.height() > 300.0, "{shown:?}");
    press(&mut h, "Back");
    press(&mut h, "Close");
    assert!(h.state().helps.hearing.said.is_empty());
    let kept = std::fs::read_dir(computer.data()).unwrap().flatten().filter(|file| file.path().is_file());
    assert!(!kept.into_iter().any(|file| String::from_utf8_lossy(&std::fs::read(file.path()).unwrap()).contains("some tea")));
}

/// Without an AI, because most people have none.
#[test]
fn a_reminder_can_be_agreed_to_by_saying_so() {
    let computer = Computer::new(ready());
    let mut h = computer.open();
    let ctx = h.ctx.clone();
    assert!(!h.state().brain.is_connected());
    h.state_mut().pretend_to_listen();
    let say = |h: &mut Harness<'_, App>, words: &str| {
        h.state_mut().heard(Heard::Words(words.into()), &ctx);
        settle(h);
    };
    say(&mut h, "Remind me to ring Susan tomorrow at 3 pm");
    assert_eq!(h.state().sheets, [Sheet::CheckEvent]);
    let asked = h.state().caption().to_owned();
    assert!(asked.contains("usan") && asked.contains("3:00 PM") && asked.contains("say yes"), "{asked}");
    // Half an answer adds nothing.
    say(&mut h, "Yes but at four");
    assert!(h.state().sheets == [Sheet::CheckEvent] && h.state().days.all.events.is_empty());
    say(&mut h, "Yes please.");
    assert!(h.state().sheets.is_empty() && h.state().days.all.events.len() == 1, "{}", h.state().caption());
    say(&mut h, "Remind me to ring Anna tomorrow at 4 pm");
    say(&mut h, "No thank you");
    assert!(h.state().sheets.is_empty() && h.state().days.all.events.len() == 1);
    say(&mut h, "Remind me to ring Anna tomorrow at 4 pm");
    say(&mut h, "Change it");
    assert!(h.state().sheets == [Sheet::Event] && h.state().days.all.events.len() == 1);
}

fn lit(h: &Harness<'_, App>) -> Option<String> {
    h.ctx.with_plugin(|helper: &mut Helper| helper.turns.words()).flatten()
}

/// Waits for this to light up, and presses the one button.
fn take(h: &mut Harness<'_, App>, wanted: &str) {
    for _ in 0..2000 {
        h.step();
        if lit(h).is_some_and(|lit| lit.contains(wanted)) {
            h.key_press(Key::Space);
            h.run_steps(3);
            return;
        }
    }
    panic!("“{wanted}” never lit up. The last was {:?}", lit(h));
}

#[test]
fn one_button_is_enough() {
    let mut settings = with(Need::OneButton);
    settings.needs.take_turns = 0.5;
    let computer = Computer::new(settings);
    let mut h = computer.open();
    // The row it is in, and then the thing itself.
    take(&mut h, "Weather");
    take(&mut h, "Calendar.");
    settle(&mut h);
    assert_eq!(h.state().page, Page::Calendar);
    // Only what is in a pop-up can be reached while it is open, and it can be left.
    h.state_mut().open_sheet(Sheet::Keys);
    settle(&mut h);
    take(&mut h, "Close");
    assert!(h.state().sheets.is_empty());
}

#[test]
fn letters_can_be_pressed_on_the_screen() {
    let mut settings = ready();
    settings.typing.keys = true;
    settings.typing.large = true;
    let computer = Computer::new(settings);
    let mut h = computer.open();
    h.state_mut().open_sheet(Sheet::Things);
    settle(&mut h);
    h.get_by_label("What is it? Such as “keys”").click();
    settle(&mut h);
    for letter in ["Capital", "H", "a", "x", "Rub out", "t", "Space", "2"] {
        press(&mut h, letter);
    }
    assert_eq!(h.state().helps.what, "Hat 2");
    let screen = h.ctx.content_rect();
    let last = h.get_by_role_and_label(Role::Button, "Done  (Enter)").rect();
    assert!(screen.contains_rect(last), "{last:?}");
    h.key_press(Key::Escape);
    settle(&mut h);
    // On a page of writing it is along the bottom, and has a key for a new line.
    h.state_mut().open_sheet(Sheet::EverydayForm);
    settle(&mut h);
    h.get_by_label("The steps, each on a line of its own").click();
    settle(&mut h);
    for letter in ["a", "New line", "b"] {
        press(&mut h, letter);
    }
    assert_eq!(h.state().helps.job_steps, "a\nb");
}

#[test]
fn a_reminder_lights_up_the_screen_slowly() {
    let computer = Computer::new(with(Need::Hearing));
    let mut h = computer.open();
    let now = crate::calendar::now();
    h.state_mut().days.all.reminded = Some(now - chrono::Duration::minutes(5));
    h.state_mut().days.all.events.push(Event { id: 9, title: "Dentist".into(), time: Some((now - chrono::Duration::minutes(1)).time()), ..Event::new((now - chrono::Duration::minutes(1)).date()) });
    let ctx: egui::Context = h.ctx.clone();
    h.state_mut().give_reminders(now, &ctx);
    settle(&mut h);
    assert!(h.state().helps.lit_up.is_some() && !h.state().days.ringing.is_empty());
}

/// `SCREENS=folder cargo test -p companion_shell pictures_of_helps -- --ignored`
#[test]
#[ignore = "needs a graphics driver"]
fn pictures_of_helps() {
    let out = std::path::PathBuf::from(std::env::var("SCREENS").unwrap_or_else(|_| "screens".into()));
    std::fs::create_dir_all(&out).unwrap();
    let which = std::env::var("WINDOW").ok().and_then(|text| text.parse::<usize>().ok());
    for (index, (size, zoom, text)) in WINDOWS.into_iter().enumerate().filter(|(index, _)| which.is_none_or(|which| which == *index)) {
        let snap = |h: &mut Harness<'_, App>, name: &str| {
            settle(h);
            let over = h.ctx.data(|data| data.get_temp::<f32>(egui::Id::unique("too tall by"))).unwrap_or_default();
            if over > 0.5 {
                println!("{index}-{name} is too tall by {over}");
            }
            h.render().unwrap().save(out.join(format!("{index}-{name}.png"))).unwrap();
        };
        let sized = |settings: Settings| Settings { zoom, text_scale: text, name: "Margaret".into(), ..settings };
        let computer = Computer::new(Settings { zoom, text_scale: text, ..Settings::default() });
        let mut h = computer.open_at(size, false);
        snap(&mut h, "setup-1");
        press(&mut h, "Next");
        snap(&mut h, "setup-2");

        let computer = Computer::new(sized(with(Need::Memory)));
        let mut h = computer.open_at(size, false);
        let ctx = h.ctx.clone();
        snap(&mut h, "simple-nothing-on");
        let day = today();
        h.state_mut().days.all.events.push(Event { id: 7, sort: Sort::Medicine, title: "White tablet".into(), repeat: Repeat::Daily, ..Event::new(day) });
        h.state_mut().days.all.events.push(Event { id: 8, title: "Tea with Rose".into(), time: chrono::NaiveTime::from_hms_opt(23, 30, 0), ..Event::new(day) });
        snap(&mut h, "simple");
        h.state_mut().go(Page::Help, &ctx);
        snap(&mut h, "simple-help");

        let mut settings = sized(ready());
        for need in [Need::Hearing, Need::Speaking, Need::OneButton] {
            settings.set_need(need, true);
        }
        settings.needs.take_turns = 3.0;
        let computer = Computer::new(settings);
        let mut h = computer.open_at(size, false);
        let ctx = h.ctx.clone();
        snap(&mut h, "home-turns");
        for (name, words) in [("keys", "in the blue bowl"), ("glasses", "beside the bed"), ("passport", "in the desk, in the top drawer")] {
            h.state_mut().ask_memory(&format!("I put my {name} {words}"));
        }
        h.state_mut().helps.card = companion_core::memory::Card { name: "Margaret Hill".into(), address: "12 Mill Lane, Greenfield".into(), allergies: "Penicillin".into(), ..Default::default() };
        h.state_mut().open_settings(crate::pages::settings::Part::Hard, &ctx);
        snap(&mut h, "settings-hard");
        h.state_mut().open_settings(crate::pages::settings::Part::Needs, &ctx);
        snap(&mut h, "settings-needs");
        h.state_mut().go(Page::Help, &ctx);
        snap(&mut h, "help");
        for sheet in [Sheet::HelpNow, Sheet::HelpCard, Sheet::Beside, Sheet::Large, Sheet::Phrases, Sheet::Things, Sheet::Everyday, Sheet::EverydayStep, Sheet::EverydayForm, Sheet::Keys, Sheet::SimplePlaces] {
            h.state_mut().sheets.clear();
            if sheet == Sheet::Beside {
                h.state_mut().helps.hearing.said = vec!["Good morning, how are you feeling today?".into(), "The doctor can see you at half past ten.".into()];
                h.state_mut().helps.mine = "Please write it down for me.".into();
            }
            h.state_mut().open_sheet(sheet);
            snap(&mut h, &format!("{sheet:?}"));
        }

        let mut settings = sized(ready());
        settings.typing.keys = true;
        settings.typing.large = true;
        let computer = Computer::new(settings);
        let mut h = computer.open_at(size, false);
        h.state_mut().open_sheet(Sheet::Things);
        settle(&mut h);
        h.get_by_label("What is it? Such as “keys”").click();
        snap(&mut h, "keyboard");
        h.key_press(Key::Escape);
        settle(&mut h);
        press(&mut h, "Close");
        let ctx = h.ctx.clone();
        h.state_mut().go(Page::Documents, &ctx);
        settle(&mut h);
        press(&mut h, "Write a letter");
        snap(&mut h, "keyboard-letter");
    }
}
