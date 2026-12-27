//! Whole documents: opened, changed, saved and opened again. The files were made
//! by other programs, and are in `tests/files`.

use crate::{editor::Editor, open, pack::Pack};
use companion_core::office::{Act, Layout, List, Move, Sort, Sum};
use std::path::Path;

fn files() -> Vec<(String, Vec<u8>)> {
    let pack = Pack::read(include_bytes!("../tests/files/documents.zip")).unwrap();
    pack.names("").into_iter().map(|name| (name.clone(), pack.part(&name).unwrap().to_vec())).collect()
}

fn opened(bytes: &[u8]) -> (Box<dyn Editor>, Sort) {
    open::open(bytes, Path::new("file")).unwrap()
}

fn again(editor: &mut dyn Editor) -> Box<dyn Editor> {
    opened(&editor.bytes().unwrap()).0
}

#[test]
fn every_kind_of_file_says_the_same_and_can_be_changed_and_saved() {
    let files = files();
    assert_eq!(files.len(), 10);
    for (name, bytes) in files {
        let (mut editor, sort) = opened(&bytes);
        let words = editor.words();
        let expected: &[&str] = match sort {
            Sort::Words => &["Our club", "We met on Tuesday at the café, for €5.", "• Spades", "1. Dig", "2. Plant"],
            Sort::Sheet => &["What, Cost", "Tea, 2.5", "Total, £6.50", "Joined"],
            Sort::Slides => &["Our garden", "• Dig", "• Plant", "The end"],
        };
        for said in expected {
            assert!(words.contains(said), "{name} does not say {said}: {words}");
        }
        assert_eq!(sort, if name.starts_with("letter") { Sort::Words } else if name.starts_with("budget") { Sort::Sheet } else { Sort::Slides }, "{name}");
        editor.type_in("New ");
        if sort == Sort::Sheet {
            editor.enter(false);
        }
        assert!(again(editor.as_mut()).words().contains("New"), "{name}");
        editor.act(&Act::Undo);
        assert_eq!(editor.words(), words, "{name}");
        assert!(editor.print().is_some_and(|pdf| pdf.starts_with(b"%PDF")), "{name}");
    }
}

#[test]
fn damaged_files_are_refused_and_never_stop_the_program() {
    // Not chance, so that what fails once fails again.
    let mut seed = 7_u64;
    let mut next = move |most: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % most.max(1)
    };
    for (name, bytes) in files() {
        let is_zip = bytes.starts_with(b"PK");
        for round in 0..if name.ends_with("ppt") { 12 } else { 40 } {
            let mut bad = if is_zip {
                // Inside of the parts, or the zip itself would be all that is tried.
                let mut pack = Pack::read(&bytes).unwrap();
                let names: Vec<String> = pack.names("").into_iter().filter(|name| name.ends_with(".xml") || name.ends_with(".rels")).collect();
                let part = names[next(names.len())].clone();
                let mut own = pack.part(&part).unwrap().to_vec();
                for _ in 0..4 {
                    let at = next(own.len());
                    own[at] = b"0<>\"/9-x"[next(8)];
                }
                pack.put(&part, own);
                pack.bytes().unwrap()
            } else {
                bytes.clone()
            };
            if !is_zip {
                for _ in 0..1 + round {
                    let at = next(bad.len());
                    bad[at] = [0, 0xff, 0x7f, 0x80, next(256) as u8][next(5)];
                }
            }
            if round % 5 == 0 {
                bad.truncate(next(bad.len()));
            }
            if let Ok((mut editor, _)) = open::open(&bad, Path::new(&name)) {
                let _ = editor.words();
                let _ = editor.bytes();
            }
        }
    }
}

#[test]
fn a_letter_is_written_with_the_keyboard_alone() {
    let mut words = open::new(Sort::Words);
    words.type_in("Shopping");
    words.enter(false);
    words.act(&Act::List(List::Numbers));
    words.type_in("Milk");
    words.enter(false);
    words.type_in("Bread");
    words.enter(false);
    words.enter(false);
    words.act(&Act::Table { across: 2, down: 1 });
    words.type_in("Shop");
    words.tab(false);
    words.type_in("Price");
    let said = again(words.as_mut()).words();
    assert!(said.starts_with("Shopping\n1. Milk\n2. Bread\n"), "{said}");
    assert!(said.contains("Shop\nPrice\n"), "{said}");
    words.go(Move::Start, false);
    assert!(words.find("bread"));
    words.act(&Act::Bold);
    assert!(again(words.as_mut()).words().contains("Bread"));
    words.put_right("Bread", "Rolls");
    assert!(words.words().contains("2. Rolls"));
}

#[test]
fn a_spreadsheet_is_added_up_with_the_keyboard_alone() {
    let mut sheet = open::new(Sort::Sheet);
    for number in ["12.5", "7", "£3"] {
        sheet.type_in(number);
        sheet.enter(false);
    }
    sheet.act(&Act::Sum(Sum::Total));
    assert!(sheet.told().spoken.contains("22.5"), "{}", sheet.told().spoken);
    sheet.act(&Act::GoTo("A1".into()));
    sheet.type_in("20");
    sheet.enter(false);
    let mut sheet = again(sheet.as_mut());
    sheet.act(&Act::GoTo("A4".into()));
    assert!(sheet.told().spoken.contains("30"), "{}", sheet.told().spoken);
    assert_eq!(sheet.told().cell.map(|(_, _, holds)| holds).as_deref(), Some("=SUM(A1:A3)"));
}

#[test]
fn slides_are_made_and_moved_with_the_keyboard_alone() {
    let mut slides = open::new(Sort::Slides);
    slides.type_in("Our year");
    slides.tab(false);
    slides.type_in("2026");
    slides.act(&Act::NewSlide);
    slides.type_in("Spring");
    slides.tab(false);
    slides.type_in("Lambs");
    slides.enter(false);
    slides.type_in("Rain");
    assert_eq!(slides.told().parts, ["Our year", "Spring"]);
    slides.act(&Act::Layout(Layout::TwoLists));
    slides.act(&Act::NewBox);
    slides.type_in("By Ann");
    slides.escape();
    let before = slides.told().object.unwrap();
    slides.go(Move::Right, false);
    let after = slides.told().object.unwrap();
    assert!(after[0] > before[0] && slides.told().spoken.contains("right"));
    slides.act(&Act::MoveSlide(-1));
    let made = again(slides.as_mut());
    assert_eq!(made.told().parts, ["Spring", "Our year"]);
    assert!(made.words().contains("• Lambs\n• Rain\nBy Ann\n"), "{}", made.words());
    slides.act(&Act::TakeSlide);
    slides.act(&Act::TakeSlide);
    assert_eq!(slides.told().parts, [""]);
    for _ in 0..100 {
        slides.act(&Act::Undo);
    }
    assert_eq!(slides.words(), open::new(Sort::Slides).words());
}
