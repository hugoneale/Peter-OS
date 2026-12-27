//! On Windows, Companion is one file that starts itself again as each of its
//! parts. This starts the real program, as Companion does. It is also why cargo
//! builds the program before the tests inside it, which start the same parts.
#![cfg(windows)]

use std::{
    fs,
    process::{Command, Stdio},
};

fn part(name: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_CompanionDesktop"));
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
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), b"secret").unwrap();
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
fn the_office_part_says_so_when_libreoffice_is_not_there() {
    let dir = tempfile::tempdir().unwrap();
    let canvas = dir.path().join("canvas");
    fs::write(&canvas, "").unwrap();
    let said = part("office").arg(dir.path().join("profile")).arg(&canvas).env("ProgramFiles", dir.path()).env("LOCALAPPDATA", dir.path()).output().unwrap();
    assert!(said.status.success(), "{said:?}");
    assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), r#"{"Failed":""}"#);
}
