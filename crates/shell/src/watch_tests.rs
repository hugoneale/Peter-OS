//! Watch, with programmes that are made up and pictures that are drawn. Nothing
//! is asked of the internet, and no programme is opened.

use super::*;
use crate::{
    pages::watch::{View, remote, remote_size},
    sheets::Sheet,
    watch::{Key, Remote},
};
use chrono::Duration as Days;
use companion_core::{
    intent::{Intent, Page, today},
    watch::{Episode, Service, Show, Source, Wanted, Watched, Watching},
};
use companion_platform::Showing;

fn show(id: u32, name: &str, channel: &str, sort: &str) -> Show {
    Show {
        id: id.to_string(),
        name: name.into(),
        year: Some(2012),
        about: "A district nurse goes from house to house by bicycle, in a small town by the sea. She meets a new family in every episode, and they are not always pleased to see her.".into(),
        sorts: vec![sort.into()],
        channel: channel.into(),
        picture: Some(format!("poster {id}")),
        ..Show::default()
    }
}

fn nurse() -> Show {
    Show { page: Some((Service::Iplayer, "https://www.bbc.co.uk/iplayer/episodes/p0118t80".into())), large: Some("poster 1".into()), ..show(1, "The Harbour Nurse", "BBC One", "Drama") }
}

fn some_shows() -> Vec<Show> {
    let names = [("Bake for Britain", "Channel 4", "Food"), ("The Long Walk Home", "ITV1", "Drama"), ("Gardens by the Sea", "BBC Two", "Nature"), ("Mend It", "BBC One", "Craft"), ("Mystery at Mill Lane", "Netflix", "Crime"), ("The Quiet Quiz", "BBC Two", "Quiz"), ("Antiques in the Attic of an Exceptionally Long Name", "Channel 5", "Craft"), ("Otters", "Disney+", "Nature"), ("Night Trains", "", "Travel")];
    names.iter().enumerate().map(|(at, (name, channel, sort))| show(at as u32 + 2, name, channel, sort)).collect()
}

fn episodes() -> Vec<Episode> {
    let mut all: Vec<Episode> = (1..=5).flat_map(|season| (1..=8).map(move |number| Episode { season, number, name: format!("The {} letter", ["first", "second", "lost", "blue", "torn", "late", "long", "last"][number as usize - 1]), about: "A letter comes for somebody who moved away.".into(), shown: Some(today() - Days::days(i64::from(2000 - season * 300 - number * 7))), picture: None })).collect();
    all.push(Episode { season: 6, number: 1, name: "New".into(), shown: Some(today() + Days::days(9)), ..Episode::default() });
    all
}

fn drawn(at: usize, wide: bool) -> egui::ColorImage {
    let size = if wide { [480, 270] } else { [210, 295] };
    let shade = |x: usize, y: usize| {
        let sky = y as f32 / size[1] as f32;
        let hill = 0.55 + 0.12 * ((x as f32 / 40.0 + at as f32).sin());
        let sun = ((x as f32 - 150.0).powi(2) + (y as f32 - 70.0).powi(2)).sqrt() < 34.0;
        let (r, g, b) = if sky > hill { (60 + at * 9, 110, 80) } else if sun { (250, 230, 160) } else { (110 + at * 12, 150 + (sky * 60.0) as usize, 205 - at * 8) };
        egui::Color32::from_rgb(r.min(255) as u8, g.min(255) as u8, b as u8)
    };
    egui::ColorImage::new(size, (0..size[0] * size[1]).map(|at| shade(at % size[0], at / size[0])).collect())
}

/// Watch as it is for somebody who has used it for a while.
fn some_watching(app: &mut App, ctx: &egui::Context) {
    let list = episodes();
    let now = chrono::Utc::now();
    let begun = |show: Show, service, at, episode: Option<usize>| Watched { address: "https://www.bbc.co.uk/iplayer".into(), service, episode: episode.map(|at| list[at].clone()), next: episode.map(|at| list[at + 1].clone()), at, length: 3600.0, exact: false, when: now, show };
    let shelf = &mut app.watch.shelf;
    shelf.on = true;
    shelf.services = vec![Service::Iplayer, Service::Itvx, Service::Channel4, Service::YouTube, Service::Disney];
    shelf.known = shelf.services.clone();
    let others = some_shows();
    shelf.begun = vec![begun(nurse(), Service::Iplayer, 1500.0, Some(9)), begun(others[7].clone(), Service::Disney, 600.0, None)];
    shelf.later = vec![others[1].clone(), others[4].clone()];
    app.watch.set_today(others);
    for at in 1..=10 {
        app.watch.pictures.put(format!("poster {at}"), Some(drawn(at, false)), ctx);
        app.watch.pictures.put(format!("scene {at}"), Some(drawn(at, true)), ctx);
    }
}

fn look_at_nurse(app: &mut App, ctx: &egui::Context) {
    some_watching(app, ctx);
    app.go(Page::Watch, ctx);
    app.look_at_show(nurse(), None, ctx);
    app.watch.open.as_mut().unwrap().pictures = (1..=4).map(|at| format!("scene {at}")).collect();
    app.episodes_here(episodes(), ctx);
}

fn videos() -> Vec<Show> {
    (1..=6).map(|at| Show { source: Source::Video, picture: Some(format!("scene {at}")), name: format!("How to knit a tea cosy, part {at}"), channel: "Wool with Winnie".into(), page: Some((Service::YouTube, "https://www.youtube.com/watch?v=abcdefghijk".into())), ..show(at, "", "", "") }).collect()
}

fn film() -> Show {
    Show { source: Source::Films, channel: String::new(), sorts: Vec::new(), large: Some("scene 3".into()), ..show(3, "The Lighthouse Cat", "", "") }
}

type Place = (String, Box<dyn Fn(&mut App, &egui::Context)>);

/// Every screen of Watch, for the tests that look at all of them.
pub fn everywhere() -> Vec<Place> {
    let mut all: Vec<Place> = vec![
        ("Watch-off".into(), Box::new(|app, ctx| {
            app.go(Page::Watch, ctx);
            app.watch.shelf = Default::default();
        })),
        ("Watch-empty".into(), Box::new(|app, ctx| {
            app.go(Page::Watch, ctx);
            app.watch.shelf.on = true;
            app.watch.set_today(Vec::new());
        })),
    ];
    for (name, view) in [("for-me", View::ForMe), ("today", View::Today), ("later", View::Later), ("services", View::Services)] {
        all.push((format!("Watch-{name}"), Box::new(move |app, ctx| {
            some_watching(app, ctx);
            app.go(Page::Watch, ctx);
            app.watch.view = view;
        })));
    }
    all.push(("Watch-home".into(), Box::new(|app, ctx| {
        some_watching(app, ctx);
        app.go(Page::Home, ctx);
    })));
    for (name, tab) in [("found", 0), ("found-films", 1), ("found-videos", 2)] {
        all.push((format!("Watch-{name}"), Box::new(move |app, ctx| {
            some_watching(app, ctx);
            (app.watch.shelf.film_key, app.watch.shelf.video_key) = (tab > 0, tab > 0);
            app.go(Page::Watch, ctx);
            app.look_for_shows(Wanted { words: "sea".into(), ..Wanted::default() }, false, ctx);
            app.watch.search[0].found = some_shows();
            app.watch.search[1].found = vec![film()];
            app.watch.search[2].found = videos();
            app.shows_found(ctx);
            app.watch.tab = tab;
        })));
    }
    all.push(("Watch-not-found".into(), Box::new(|app, ctx| {
        some_watching(app, ctx);
        app.go(Page::Watch, ctx);
        app.look_for_shows(Wanted { words: "zebra crossing".into(), ..Wanted::default() }, false, ctx);
        app.shows_found(ctx);
    })));
    all.push(("Watch-programme".into(), Box::new(look_at_nurse)));
    all.push(("Watch-film".into(), Box::new(|app, ctx| {
        some_watching(app, ctx);
        app.go(Page::Watch, ctx);
        app.look_at_show(film(), None, ctx);
    })));
    for (name, sheet) in [("series", Sheet::WatchSeries), ("where", Sheet::WatchWhere), ("picture", Sheet::WatchPicture), ("my-services", Sheet::WatchServices), ("film-key", Sheet::WatchKey(Key::Films)), ("video-key", Sheet::WatchKey(Key::Videos))] {
        all.push((format!("Sheet-Watch-{name}"), Box::new(move |app, ctx| {
            look_at_nurse(app, ctx);
            app.watch.picture = 1;
            app.open_sheet(sheet);
        })));
    }
    all.push(("Sheet-Watch-before".into(), Box::new(|app, ctx| {
        look_at_nurse(app, ctx);
        app.watch.shelf.known.clear();
        app.watch_episode(episodes()[9].clone(), ctx);
    })));
    all.push(("Watch-off-again".into(), Box::new(|app, ctx| {
        app.watch.shelf = Default::default();
        app.go(Page::Home, ctx);
    })));
    all
}

fn open_watch(computer: &Computer) -> Harness<'static, App> {
    let mut h = computer.open();
    let ctx = h.ctx.clone();
    some_watching(h.state_mut(), &ctx);
    h.state_mut().go(Page::Watch, &ctx);
    settle(&mut h);
    h
}

#[test]
fn watch_is_not_there_until_somebody_turns_it_on() {
    let computer = Computer::new(ready());
    let mut h = computer.open();
    let button = |h: &Harness<'_, App>, name: &str| h.query_by_role_and_label(egui::accesskit::Role::Button, name).is_some();
    assert!(!button(&h, "Watch"));
    let ctx = h.ctx.clone();
    h.state_mut().request("Watch Otters", &ctx);
    settle(&mut h);
    press(&mut h, "Turn on Watch");
    assert!(!h.state().watch.shelf.on, "no service was chosen");
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "BBC iPlayer").click();
    settle(&mut h);
    press(&mut h, "Turn on Watch");
    assert!(button(&h, "Watch"));
    assert_eq!(h.state().watch.sought, "otters", "it goes on with what was asked");
    drop(h);
    // It is still there another day, and can be taken out again in Settings.
    let mut h = computer.open();
    press(&mut h, "Watch");
    assert_eq!(h.state().watch.shelf.services, [Service::Iplayer]);
    let ctx = h.ctx.clone();
    h.state_mut().open_settings(crate::pages::settings::Part::Watch, &ctx);
    settle(&mut h);
    press(&mut h, "Take Watch off the list");
    assert!(!button(&h, "Watch"));
}

#[test]
fn the_list_on_the_left_has_room_for_watch() {
    for need in Need::ALL.into_iter().filter(|need| *need != Need::Memory) {
        let mut settings = ready();
        settings.set_need(need, true);
        let computer = Computer::new(settings);
        let mut h = open_watch(&computer);
        let places = |h: &Harness<'_, App>| PLACES.iter().chain(&["Watch"]).map(|name| h.get_by_role_and_label(egui::accesskit::Role::Button, name).rect()).collect::<Vec<_>>();
        let at_first = places(&h);
        assert!(at_first.iter().all(|rect| rect.bottom() <= 760.0 && rect.height() >= 34.0), "{need:?}: {at_first:?}");
        press(&mut h, "Settings");
        assert_eq!(places(&h), at_first, "{need:?}");
    }
}

#[test]
fn the_simpler_home_gets_a_button_for_watch_when_it_is_turned_on() {
    let mut settings = ready();
    settings.set_need(Need::Memory, true);
    let computer = Computer::new(settings);
    let mut h = computer.open();
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Watch").is_none());
    let ctx = h.ctx.clone();
    h.state_mut().turn_on_watch(true, &ctx);
    settle(&mut h);
    assert!(h.state().places().iter().any(|(_, page)| *page == Page::Watch));
    h.state_mut().turn_on_watch(false, &ctx);
    settle(&mut h);
    assert!(!h.state().places().iter().any(|(_, page)| *page == Page::Watch));
}

#[test]
fn asking_for_an_episode_opens_that_one() {
    let computer = Computer::new(ready());
    let mut h = open_watch(&computer);
    let ctx = h.ctx.clone();
    let app = h.state_mut();
    app.request("Watch series 3 episode 2 of The Harbour Nurse", &ctx);
    assert!(app.page == Page::Watch && app.watch.sought == "the harbour nurse", "{}", app.watch.sought);
    app.watch.search[0].found = vec![some_shows().remove(0), nurse()];
    app.shows_found(&ctx);
    app.episodes_here(episodes(), &ctx);
    assert!(app.watch.on.is_none(), "iPlayer has to be asked where it is, so what to press is shown first");
    let plan = app.watch.plan.as_ref().unwrap();
    assert_eq!(plan.watched.place(), "Series 3, episode 2");
    assert_eq!(plan.watched.next.as_ref().unwrap().number, 3);
    assert_eq!(plan.hint, "BBC iPlayer opens at The Harbour Nurse. Choose Series 3, then episode 2.");
    settle(&mut h);
    press(&mut h, "Open BBC iPlayer");
    let app = h.state_mut();
    assert_eq!(app.watch.on.as_ref().unwrap().watched.address, "https://www.bbc.co.uk/iplayer/episodes/p0118t80");
    assert_eq!(app.watch.shelf.begun[0].place(), "Series 3, episode 2");
    // The two that were begun already are still there, each once.
    assert_eq!(app.watch.shelf.begun.len(), 2);
}

#[test]
fn an_episode_that_is_not_there_is_not_replaced_by_another() {
    let computer = Computer::new(ready());
    let mut h = open_watch(&computer);
    let ctx = h.ctx.clone();
    let app = h.state_mut();
    for (asked, said) in [("Watch series 3 episode 40 of The Harbour Nurse", "Series 3 has 8 episodes"), ("Watch series 9 of The Harbour Nurse", "This programme has 6 series")] {
        app.request(asked, &ctx);
        app.watch.search[0].found = vec![nurse()];
        app.shows_found(&ctx);
        app.episodes_here(episodes(), &ctx);
        assert!(app.caption().contains(said), "{}", app.caption());
        assert!(app.watch.on.is_none() && app.watch.plan.is_none());
    }
    app.watch_episode(episodes().pop().unwrap(), &ctx);
    assert!(app.caption().contains("not out yet"), "{}", app.caption());
    assert!(app.watch.on.is_none());
}

#[test]
fn the_place_is_kept_and_the_home_button_closes_it() {
    let computer = Computer::new(ready());
    let mut h = open_watch(&computer);
    let ctx = h.ctx.clone();
    let app = h.state_mut();
    app.request("Carry on watching", &ctx);
    let plan = app.watch.plan.take().unwrap();
    assert_eq!(plan.watched.place(), "Series 2, episode 2");
    app.open_plan(plan, &ctx);
    let remote = app.watch.on.as_ref().unwrap().remote.clone();
    let now = |at| Some(Showing { playing: true, at, length: 3500.0, can_skip: true });
    *remote.showing.lock().unwrap() = now(3400.0);
    app.watch_work(&ctx);
    *remote.showing.lock().unwrap() = now(30.0);
    app.watch_work(&ctx);
    assert_eq!(app.watch.on.as_ref().unwrap().watched.place(), "Series 2, episode 3", "the service went on by itself");
    *remote.showing.lock().unwrap() = now(700.0);
    app.watch_work(&ctx);
    app.stop_watching();
    assert!(app.watch.on.is_none());
    drop(h);
    let h = computer.open();
    let begun = &h.state().watch.shelf.begun[0];
    assert_eq!((begun.place().as_str(), begun.at), ("Series 2, episode 3", 700.0));
}

#[test]
fn words_that_are_not_about_watch_go_where_they_did() {
    let computer = Computer::new(ready());
    let mut h = open_watch(&computer);
    let ctx = h.ctx.clone();
    let app = h.state_mut();
    app.request("Listen to the radio", &ctx);
    assert!(app.page == Page::Hobbies);
    app.request("Watch YouTube", &ctx);
    assert_eq!(app.watch.on.as_ref().unwrap().watched.address, "https://www.youtube.com/");
    app.stop_watching();
    app.request("Watch television", &ctx);
    assert!(app.page == Page::Watch);
    app.carry_out(Intent::Watch(Watching::Suggest), &ctx);
    assert!(app.caption().starts_with("You might like "), "{}", app.caption());
}

#[test]
fn watch_is_part_of_the_search_on_home() {
    let computer = Computer::new(ready());
    let mut h = open_watch(&computer);
    let ctx = h.ctx.clone();
    let found = h.state_mut().find_everything("harbour nurse", None);
    assert!(found.first().is_some_and(|one| one.title == "The Harbour Nurse" && one.about.contains("Series 2, episode 2")));
    h.state_mut().open_found(found[0].to.clone(), &ctx);
    assert!(h.state().watch.open.is_some());
    // It is first among what to carry on with.
    h.state_mut().go(Page::Home, &ctx);
    settle(&mut h);
    let label = "Watch The Harbour Nurse. Series 2, episode 2";
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, label).is_some());
    // The AI is told that there is something to know, and has to ask for it.
    let part = h.state().part("watching").unwrap();
    assert!(part.private && h.state().read_part("watching").unwrap().contains("The Harbour Nurse"));
    assert!(!h.state().instructions().contains("Harbour"));
}

#[test]
fn a_programme_can_be_kept_and_its_place_forgotten() {
    let computer = Computer::new(ready());
    let mut h = computer.open();
    let ctx = h.ctx.clone();
    look_at_nurse(h.state_mut(), &ctx);
    settle(&mut h);
    press(&mut h, "Keep for later");
    assert!(h.state().watch.shelf.keeps(&nurse()));
    press(&mut h, "Forget my place");
    assert!(!h.state().watch.shelf.begun.iter().any(|one| one.show.is(&nurse())));
    press(&mut h, "Next series");
    press(&mut h, "All series");
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Series 6").click();
    settle(&mut h);
    press(&mut h, "Soon 1. New");
    assert!(h.state().watch.on.is_none());
}

#[test]
fn a_key_of_the_wrong_sort_is_noticed() {
    let computer = Computer::new(ready());
    let mut h = open_watch(&computer);
    let ctx = h.ctx.clone();
    let app = h.state_mut();
    for (key, given) in [(Key::Films, "0123456789abcdef0123456789abcdef".to_owned()), (Key::Films, "hello".into()), (Key::Videos, "hello".into()), (Key::Videos, format!("AIza{}", " ".repeat(35)))] {
        app.use_watch_key(key, given, &ctx);
        assert!(!app.watch.is_trying_key(), "{}", app.caption());
    }
}

/// The buttons on top of a programme, by themselves.
fn floating(hint: &'static str, now: Option<Showing>, wide: bool, text: f32) -> (Harness<'static>, std::sync::Arc<Remote>, std::sync::Arc<std::sync::atomic::AtomicBool>) {
    use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
    let shared = Arc::new(Remote::default());
    *shared.showing.lock().unwrap() = now;
    shared.wide.store(wide, Ordering::Relaxed);
    let look = crate::theme::Look::new(&Settings { text_scale: text, ..ready() });
    let home = Arc::new(AtomicBool::default());
    let (size, inside, pressed) = (remote_size(&look, egui::vec2(1280.0, 760.0), hint, &shared), shared.clone(), home.clone());
    let mut fresh = true;
    let mut h = Harness::builder().with_size(size + egui::Vec2::splat(16.0)).build_ui(move |ui| {
        if std::mem::take(&mut fresh) {
            crate::theme::install_fonts(ui.ctx(), companion_core::settings::Lettering::Clear, companion_core::settings::Theme::Paper);
            return;
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(look.navigation).inner_margin(egui::Margin::same(8))).show(ui, |ui| {
            if remote(ui, &look, (crate::widgets::Icon::Home, "Home"), hint, &inside) {
                pressed.store(true, Ordering::Relaxed);
            }
        });
    });
    h.run_steps(3);
    (h, shared, home)
}

const PLAYING: Option<Showing> = Some(Showing { playing: true, at: 60.0, length: 3600.0, can_skip: true });

#[test]
fn the_buttons_on_top_of_a_programme_all_fit() {
    use std::sync::atomic::Ordering;
    for text in [1.0, 1.4] {
        for (hint, now, wide) in [("Disney+ opens at Otters. Choose Series 2, then episode 4.", None, false), ("", PLAYING, false), ("", PLAYING, true), ("", None, true)] {
            let (h, ..) = floating(hint, now, wide, text);
            let window = h.ctx.content_rect().shrink(8.0);
            for button in h.query_all_by_role(egui::accesskit::Role::Button) {
                let rect = button.rect();
                assert!(window.contains_rect(rect) && rect.height() >= 44.0, "{:?} at {text}, {wide}: {rect:?} in {window:?}", button.accesskit_node().label());
            }
        }
    }
    let (mut h, shared, home) = floating("", PLAYING, false, 1.0);
    h.get_by_label("More").click();
    h.run_steps(2);
    assert!(shared.wide.load(Ordering::Relaxed) && !home.load(Ordering::Relaxed));
    let (mut h, shared, home) = floating("", PLAYING, true, 1.0);
    h.get_by_label("Louder").click();
    h.run_steps(2);
    h.get_by_label("Home").click();
    h.run_steps(2);
    assert_eq!(*shared.sound.lock().unwrap(), [true]);
    assert!(home.load(Ordering::Relaxed));
}

/// For looking at: SCREENS=folder, and run by hand.
#[test]
#[ignore = "draws pictures of every screen of Watch"]
fn pictures_of_watch() {
    let out = std::path::PathBuf::from(std::env::var("SCREENS").unwrap_or_else(|_| "screens".into()));
    fs::create_dir_all(&out).unwrap();
    for (kind, settings) in [("", ready()), ("large-", Settings { text_scale: 1.4, ..ready() })] {
        let mut settings = settings;
        settings.name = "Margaret".into();
        let computer = Computer::new(settings);
        let mut h = computer.open();
        let ctx = h.ctx.clone();
        for (name, go) in everywhere() {
            go(h.state_mut(), &ctx);
            h.run_steps(4);
            h.render().unwrap().save(out.join(format!("{kind}{name}.png"))).unwrap();
        }
    }
    for (name, hint, now, wide) in [("opening", "Disney+ opens at Otters. Choose Series 2, then episode 4.", None, false), ("playing", "", PLAYING, false), ("more", "", PLAYING, true)] {
        floating(hint, now, wide, 1.0).0.render().unwrap().save(out.join(format!("Buttons-{name}.png"))).unwrap();
    }
}
