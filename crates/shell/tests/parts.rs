//! On Windows, Companion is one file that starts itself again as each of its
//! parts. This starts the real program, as Companion does. It is also why cargo
//! builds the program before the tests inside it, which start the same parts.
#![cfg(windows)]

use companion_core::office::{Command, Event, Sort};
use std::{
    fs,
    io::Write,
    process::{Command as Program, Stdio},
};

fn part(name: &str) -> Program {
    let mut command = Program::new(env!("CARGO_BIN_EXE_CompanionDesktop"));
    command.args(["--part", name]).stdin(Stdio::null());
    command
}

#[test]
fn the_pdf_part_reads_a_document() {
    let dir = tempfile::tempdir().unwrap();
    let (locked, open) = (concat!(env!("CARGO_MANIFEST_DIR"), "/../paper/tests/files/locked.pdf"), dir.path().join("open.pdf"));
    // It is locked, and nobody gave a password.
    assert!(!part("pdf").arg("pages").arg(locked).output().unwrap().status.success());
    let mut child = part("pdf").arg("unlock").arg(locked).arg(&open).stdin(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"secret").unwrap();
    assert!(child.wait().unwrap().success());
    let pages = part("pdf").arg("pages").arg(&open).output().unwrap();
    assert!(pages.status.success() && !pages.stdout.is_empty(), "{pages:?}");
}

#[test]
fn the_player_part_takes_a_picture_from_a_film() {
    let dir = tempfile::tempdir().unwrap();
    let still = dir.path().join("still");
    let film = concat!(env!("CARGO_MANIFEST_DIR"), "/../player/tests/files/garden.mp4");
    assert!(part("player").arg("still").arg(film).arg(&still).status().unwrap().success());
    assert!(fs::metadata(still).unwrap().len() > 1000);
}

#[test]
fn the_office_part_writes_a_letter_and_makes_a_pdf_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let (canvas, letter, paper) = (dir.path().join("canvas"), dir.path().join("Letter.docx"), dir.path().join("Letter.pdf"));
    fs::write(&canvas, "").unwrap();
    let mut child = part("office").arg(&canvas).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut to = child.stdin.take().unwrap();
    for command in [Command::New(Sort::Words), Command::Type("Dear Margaret".into()), Command::Save(letter.clone())] {
        writeln!(to, "{}", serde_json::to_string(&command).unwrap()).unwrap();
    }
    // It ends when nothing more can be asked of it.
    drop(to);
    let said = child.wait_with_output().unwrap();
    assert!(said.status.success(), "{said:?}");
    let events: Vec<Event> = String::from_utf8(said.stdout).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert!(events.contains(&Event::Saved { path: letter.clone(), ok: true }), "{events:?}");
    assert!(part("office").arg("pages").arg(&letter).arg(&paper).status().unwrap().success());
    assert!(fs::read(paper).unwrap().starts_with(b"%PDF"));
}
