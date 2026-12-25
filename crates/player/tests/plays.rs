//! Plays small films made on the spot, without a loudspeaker.
#![cfg(target_os = "linux")]

mod playing;

use companion_core::player::{Command, Event};
use gst::prelude::*;
use playing::Playing;
use std::path::{Path, PathBuf};

fn make(line: &str) {
    gst::init().unwrap();
    let made = gst::parse::launch(line).unwrap();
    made.set_state(gst::State::Playing).unwrap();
    let bus = made.bus().unwrap();
    let end = bus.timed_pop_filtered(gst::ClockTime::from_seconds(30), &[gst::MessageType::Eos, gst::MessageType::Error]).expect("it ends");
    made.set_state(gst::State::Null).unwrap();
    assert!(end.type_() == gst::MessageType::Eos, "{end:?}");
}

/// Twelve seconds, 640 by 360, with sound.
fn film(folder: &Path) -> PathBuf {
    let film = folder.join("Garden film.webm");
    make(&format!(
        "webmmux name=out ! filesink location=\"{}\" videotestsrc num-buffers=180 pattern=smpte ! video/x-raw,width=640,height=360,framerate=15/1 ! vp8enc deadline=1 cpu-used=8 ! out. audiotestsrc num-buffers=517 volume=0.1 ! audio/x-raw,rate=44100 ! audioconvert ! vorbisenc ! out.",
        film.display()
    ));
    film
}

#[test]
fn a_film_plays_with_its_words_and_goes_where_it_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let film = film(folder.path());
    let words = folder.path().join("Garden film.srt");
    std::fs::write(&words, "1\n00:00:01,000 --> 00:00:03,000\n<i>Good morning</i> & welcome.\n\n2\n00:00:08,000 --> 00:00:09,500\nThe roses are out.\n").unwrap();
    let mut player = Playing::start();
    player.tell(&Command::Room(320, 200));
    player.tell(&Command::Clear(true));
    player.tell(&Command::Loud(0.8));
    player.tell(&Command::Open { path: film, at: 0.0, words: Some(words) });
    let Event::Opened { length, film: true, sounds, words } = player.until("opening", |event| matches!(event, Event::Opened { .. })) else { panic!() };
    assert!((length - 12.0).abs() < 0.3 && sounds.len() == 1 && words.len() == 1, "{length} {sounds:?} {words:?}");
    let Event::Frame { width, height } = player.until("a picture", |event| matches!(event, Event::Frame { .. })) else { panic!() };
    assert_eq!((width, height), (320, 180), "it fits, and keeps its shape");
    let picture = std::fs::read(player.folder.path().join("picture")).unwrap();
    assert!(picture.len() >= 320 * 180 * 4 && picture.iter().any(|part| *part > 100));
    let said = player.until("words", |event| matches!(event, Event::Say { text, .. } if !text.is_empty()));
    assert!(matches!(&said, Event::Say { text, until } if text == "Good morning & welcome." && (until - 3.0).abs() < 0.1), "{said:?}");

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
fn a_song_says_what_it_is_and_a_letter_is_not_a_song() {
    let folder = tempfile::tempdir().unwrap();
    let song = folder.path().join("song.ogg");
    make(&format!("audiotestsrc num-buffers=130 volume=0.1 ! audio/x-raw,rate=44100 ! audioconvert ! taginject tags=\"title=\\\"Blue Skies\\\",artist=\\\"The Band\\\"\" ! vorbisenc ! oggmux ! filesink location=\"{}\"", song.display()));
    let mut player = Playing::start();
    player.tell(&Command::Open { path: song, at: 0.0, words: None });
    let about = player.until("its name", |event| matches!(event, Event::About { title, by, .. } if !title.is_empty() && !by.is_empty()));
    assert!(matches!(&about, Event::About { title, by, .. } if title == "Blue Skies" && by == "The Band"));
    player.until("the end", |event| *event == Event::End);
    let letter = folder.path().join("letter.mp3");
    std::fs::write(&letter, "Dear Margaret, this is not music at all.").unwrap();
    player.tell(&Command::Open { path: letter, at: 0.0, words: None });
    player.until("saying so", |event| matches!(event, Event::Failed(_)));
}

#[test]
fn a_film_has_a_picture_for_the_list() {
    let folder = tempfile::tempdir().unwrap();
    let (film, still) = (film(folder.path()), folder.path().join("still.jpg"));
    let done = std::process::Command::new(env!("CARGO_BIN_EXE_companion-player")).arg("still").args([&film, &still]).status().unwrap();
    assert!(done.success());
    let picture = std::fs::read(still).unwrap();
    assert!(picture.starts_with(&[0xff, 0xd8]) && picture.len() > 1000);
}
