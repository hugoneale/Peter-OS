//! Plays small films that come with these tests, without a loudspeaker. They
//! were made with ffmpeg: coloured bars with two sounds and words inside, a
//! film held sideways (red above blue before it is turned), and a song.
#![cfg(windows)]

mod playing;

use companion_core::player::{Command, Event};
use playing::Playing;
use std::path::PathBuf;

fn file(name: &str) -> PathBuf {
    std::path::absolute(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("files").join(name)).unwrap()
}

fn opened(event: &Event) -> bool {
    matches!(event, Event::Opened { .. })
}

#[test]
fn a_film_plays_with_its_words_and_goes_where_it_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let words = folder.path().join("garden.srt");
    std::fs::write(&words, "1\n00:00:01,000 --> 00:00:03,000\n<i>Good morning</i> & welcome.\n\n2\n00:00:08,000 --> 00:00:09,500\nThe roses are out.\n").unwrap();
    let mut player = Playing::start();
    player.tell(&Command::Room(320, 200));
    player.tell(&Command::Clear(true));
    player.tell(&Command::Loud(1.2));
    player.tell(&Command::Open { path: file("garden.mp4"), at: 0.0, words: Some(words) });
    let Event::Opened { length, film: true, sounds, words } = player.until("opening", opened) else { panic!() };
    assert!((length - 12.0).abs() < 0.3 && sounds == ["English", "Welsh"] && words[0] == "From the file beside it", "{length} {sounds:?} {words:?}");
    let Event::Frame { width, height } = player.until("a picture", |event| matches!(event, Event::Frame { .. })) else { panic!() };
    assert_eq!((width, height), (320, 180), "it fits, and keeps its shape");
    let picture = std::fs::read(player.folder.path().join("picture")).unwrap();
    assert!(picture.len() >= 320 * 180 * 4 && picture.iter().any(|part| *part > 100));
    let said = player.until("words", |event| matches!(event, Event::Say { text, .. } if !text.is_empty()));
    assert!(matches!(&said, Event::Say { text, until } if text == "Good morning & welcome." && (until - 3.0).abs() < 0.1), "{said:?}");

    player.tell(&Command::Sound(1));
    player.tell(&Command::Go(7.0));
    player.until("going on", |event| matches!(event, Event::At { seconds, .. } if *seconds >= 7.0));
    player.tell(&Command::Speed(0.75));
    player.until("the next words", |event| matches!(event, Event::Say { text, .. } if text == "The roses are out."));
    player.tell(&Command::Pause);
    let Event::At { seconds, .. } = player.until("stopping", |event| matches!(event, Event::At { playing: false, .. })) else { panic!() };
    assert!((7.5..10.0).contains(&seconds));
    player.tell(&Command::Go(11.5));
    player.tell(&Command::Play);
    player.until("the end", |event| *event == Event::End);
}

#[test]
fn words_inside_a_film_are_shown() {
    let mut player = Playing::start();
    player.tell(&Command::Open { path: file("garden.mp4"), at: 0.0, words: None });
    let Event::Opened { words, .. } = player.until("opening", opened) else { panic!() };
    assert_eq!(words, ["English"]);
    player.until("the words", |event| matches!(event, Event::Say { text, .. } if text == "Inside the film."));
}

#[test]
fn a_film_held_sideways_is_turned() {
    let mut player = Playing::start();
    player.tell(&Command::Open { path: file("turned.mp4"), at: 0.0, words: None });
    let Event::Frame { width, height } = player.until("a picture", |event| matches!(event, Event::Frame { .. })) else { panic!() };
    assert_eq!((width, height), (180, 320));
    let picture = std::fs::read(player.folder.path().join("picture")).unwrap();
    let dot = |x: usize| &picture[(160 * 180 + x) * 4..][..3];
    assert!(dot(20)[0] > 200 && dot(160)[2] > 200, "{:?} {:?}", dot(20), dot(160));
}

/// A server has nothing to play a song through, and Companion must say so. Any other fault still fails here.
fn has_no_loudspeakers(event: &Event) -> bool {
    let Event::Failed(why) = event else { return false };
    assert!(why.contains("loudspeakers"), "{why}");
    eprintln!("This computer has no loudspeakers, so only that was tested.");
    true
}

#[test]
fn a_song_says_what_it_is_and_a_letter_is_not_a_song() {
    let folder = tempfile::tempdir().unwrap();
    let mut player = Playing::start();
    player.tell(&Command::Open { path: file("song.mp3"), at: 0.0, words: None });
    let about = player.until("its name", |event| matches!(event, Event::About { .. } | Event::Failed(_)));
    if has_no_loudspeakers(&about) {
        return;
    }
    assert!(matches!(&about, Event::About { title, by, album, cover: true } if title == "Blue Skies" && by == "The Band" && album == "Evenings"), "{about:?}");
    assert!(std::fs::read(player.folder.path().join("cover")).unwrap().len() > 300);
    player.until("the end", |event| *event == Event::End);
    let letter = folder.path().join("letter.mp3");
    std::fs::write(&letter, "Dear Margaret, this is not music at all.").unwrap();
    player.tell(&Command::Open { path: letter, at: 0.0, words: None });
    player.until("saying so", |event| matches!(event, Event::Failed(_)));
}

#[test]
fn a_song_on_a_disc_plays_and_goes_where_it_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let image = folder.path().join("disc");
    // Twelve seconds of a low hum, as it lies on a disc.
    let hum: Vec<u8> = (0..12 * 44_100u32).flat_map(|at| { let height = ((f64::from(at) * 0.03).sin() * 8_000.0) as i16; [height, height] }).flat_map(i16::to_le_bytes).collect();
    std::fs::write(&image, hum).unwrap();
    let mut player = Playing::start_with(&[("COMPANION_DISC_IMAGE", &image)]);
    // No such file has to be there, as some discs do not show their songs.
    player.tell(&Command::Open { path: "Q:\\Track01.cda".into(), at: 0.0, words: None });
    let first = player.until("opening", |event| opened(event) || matches!(event, Event::Failed(_)));
    if has_no_loudspeakers(&first) {
        return;
    }
    let Event::Opened { length, film: false, .. } = first else { panic!("{first:?}") };
    assert!((length - 12.0).abs() < 0.1, "{length}");
    player.until("playing", |event| matches!(event, Event::At { seconds, playing: true } if *seconds > 1.0));
    player.tell(&Command::Go(10.5));
    player.until("going on", |event| matches!(event, Event::At { seconds, .. } if *seconds >= 10.5));
    player.until("the end", |event| *event == Event::End);
    // The next song is opened by the same player.
    player.tell(&Command::Open { path: "Q:\\Track02.cda".into(), at: 0.0, words: None });
    player.until("the next song", opened);
}

#[test]
fn a_disc_that_is_not_there_is_explained() {
    let mut player = Playing::start();
    player.tell(&Command::Open { path: "Q:\\Track01.cda".into(), at: 0.0, words: None });
    let failed = player.until("saying so", |event| matches!(event, Event::Failed(_)));
    assert!(matches!(&failed, Event::Failed(why) if why.contains("can't read this disc")), "{failed:?}");
}

#[test]
fn a_film_has_a_picture_for_the_list() {
    let folder = tempfile::tempdir().unwrap();
    let still = folder.path().join("still.part");
    let done = std::process::Command::new(env!("CARGO_BIN_EXE_companion-player")).arg("still").args([&file("garden.mp4"), &still]).status().unwrap();
    assert!(done.success());
    let picture = std::fs::read(still).unwrap();
    assert!(picture.starts_with(&[0xff, 0xd8]) && picture.len() > 1000);
}
