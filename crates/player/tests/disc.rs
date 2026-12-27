//! Plays the films of a small home-made disc, without a loudspeaker.
#![cfg(any(target_os = "linux", windows))]

mod playing;

use companion_core::player::{Command, Event};
use companion_disc::film::{Title, films};
use playing::Playing;
use std::path::Path;

fn titles() -> Vec<Title> {
    films(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../disc/tests/film")).unwrap()
}

fn opened(player: &mut Playing, title: &Title, at: f64) -> Vec<String> {
    player.tell(&Command::Open { path: title.path.clone(), at, words: None });
    let Event::Opened { length, film: true, sounds, words } = player.until("opening", |event| matches!(event, Event::Opened { .. })) else { panic!() };
    assert!((length - 12.0).abs() < 0.6 && words.is_empty(), "{length} {words:?}");
    sounds
}

fn at(player: &mut Playing, what: &str, playing: bool, from: f64) -> f64 {
    let Event::At { seconds, .. } = player.until(what, |event| matches!(event, Event::At { seconds, playing: now } if *now == playing && *seconds >= from)) else { panic!() };
    seconds
}

#[test]
fn a_film_on_a_disc_plays_waits_and_goes_where_it_is_told() {
    let titles = titles();
    let mut player = Playing::start();
    player.tell(&Command::Room(320, 200));
    assert_eq!(opened(&mut player, &titles[0], 0.0), ["English", "Welsh"]);
    let Event::Frame { width, height } = player.until("a picture", |event| matches!(event, Event::Frame { .. })) else { panic!() };
    assert_eq!((width, height), (267, 200), "it fits, and has the shape of a television");
    let picture = std::fs::read(player.folder.path().join("picture")).unwrap();
    assert!(picture.len() == 267 * 200 * 4 && picture.iter().any(|part| *part > 100));
    at(&mut player, "playing", true, 0.5);

    player.tell(&Command::Pause);
    let stopped = at(&mut player, "stopping", false, 0.0);
    // The picture follows while it waits.
    player.tell(&Command::Go(7.0));
    let there = at(&mut player, "going on", false, 6.9);
    assert!((there - 7.0).abs() < 0.1, "{stopped} {there}");
    player.until("the picture there", |event| matches!(event, Event::Frame { .. }));
    player.tell(&Command::Play);
    at(&mut player, "playing again", true, 7.3);

    player.tell(&Command::Sound(1));
    player.tell(&Command::Speed(1.5));
    player.tell(&Command::Clear(true));
    let start = std::time::Instant::now();
    let before = at(&mut player, "the other sound", true, 7.3);
    let after = at(&mut player, "going faster", true, before + 2.0);
    let speed = (after - before) / start.elapsed().as_secs_f64();
    assert!((1.1..1.8).contains(&speed), "{speed}");
    player.until("the end", |event| *event == Event::End);
    at(&mut player, "stopping at the end", false, 11.0);

    // It can be watched again, and then another one.
    player.tell(&Command::Go(0.0));
    player.tell(&Command::Play);
    let again = at(&mut player, "beginning again", true, 0.0);
    assert!(again < 1.0, "{again}");
    assert_eq!(opened(&mut player, &titles[1], 5.0), ["English", "French"]);
    let there = at(&mut player, "where it was left", true, 5.0);
    assert!(there < 6.0, "{there}");
    at(&mut player, "the next part of it", true, 6.5);
}

#[test]
fn a_film_from_a_disc_that_was_taken_out_says_so() {
    let mut player = Playing::start();
    player.tell(&Command::Open { path: titles()[0].path.with_file_name("Film 1 (00000000).dvd"), at: 0.0, words: None });
    let Event::Failed(why) = player.until("saying why", |event| matches!(event, Event::Failed(_))) else { panic!() };
    assert!(why.contains("disc"), "{why}");
}
