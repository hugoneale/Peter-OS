//! Writes real PDFs and reads them back with the same tools the program uses.
#![cfg(not(windows))]

use companion_paper::{Changes, Fonts, Ink, Paragraph, Pdf, Sheets, Size, Source, Style, Trouble, words};

const FONTS: Fonts = Fonts {
    regular: include_bytes!("../../../assets/AtkinsonHyperlegible-Regular.ttf"),
    bold: include_bytes!("../../../assets/AtkinsonHyperlegible-Bold.ttf"),
    spare: include_bytes!("../../../assets/LiberationSans-Regular.ttf"),
};

fn letter() -> Vec<Paragraph> {
    let mut letter = Paragraph::from_text(Some("Your electricity bill"), "Dear Margaret,\nThe amount due is £42.10. Θάλασσα.\n");
    letter.push(Paragraph { text: "Please read this carefully, as it explains what to do next. ".repeat(60), heading: false, cells: Vec::new() });
    letter
}

#[test]
fn a_letter_goes_to_paper_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("letter.pdf");
    std::fs::write(&file, words("Bill", &letter(), &Style { fonts: FONTS, size: 14.0, line: 1.4 })).unwrap();
    let pdf = Pdf::open(&file).unwrap();
    assert_eq!(pdf.pages, 2);
    let text = pdf.words(0);
    assert_eq!(text[0], Paragraph { text: "Your electricity bill".into(), heading: true, cells: Vec::new() });
    assert!(text.iter().any(|p| p.text.contains("£42.10. Θάλασσα")), "{text:?}");
    assert!(text.last().unwrap().text.len() > 1500, "the long paragraph is one paragraph: {text:?}");
    let drawn = pdf.draw(0, 600).unwrap();
    assert!(drawn.width() == 600 && drawn.height() > 840 && drawn.pixels().any(|p| p.0[0] < 40));
}

#[test]
fn every_change_makes_pages_that_can_be_printed() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("letter.pdf");
    std::fs::write(&file, words("Bill", &letter(), &Style { fonts: FONTS, size: 14.0, line: 1.4 })).unwrap();
    let source = Source::Pdf(file);
    let count = |size, ink, colours_apart| {
        let sheets = Sheets::new("Bill", &source, Changes { size, ink, colours_apart, ..Changes::default() }, FONTS, dir.path()).unwrap();
        let out = dir.path().join("out.pdf");
        let all: Vec<usize> = (0..sheets.count()).collect();
        sheets.save(&out, &all).unwrap();
        let made = Pdf::open(&out).unwrap();
        assert_eq!(made.pages, sheets.count());
        // Something is printed on every sheet.
        assert!(all.iter().all(|page| made.draw(*page, 300).unwrap().pixels().any(|p| p.0[0] < 120)));
        sheets.save(&out, &[1]).unwrap();
        assert_eq!(Pdf::open(&out).unwrap().pages, 1);
        sheets.count()
    };
    assert_eq!(count(Size::AsItIs, Ink::AsItIs, false), 2);
    assert_eq!(count(Size::FillPage, Ink::Stronger, true), 2);
    assert_eq!(count(Size::TwoSheets, Ink::BlackOnly, false), 4);
    assert!(count(Size::LargePrint(28.0), Ink::AsItIs, false) > 4);
}

#[test]
fn damaged_and_locked_files_are_said_to_be_so() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.pdf");
    std::fs::write(&file, b"%PDF-1.7 nonsense").unwrap();
    assert_eq!(Pdf::open(&file).err(), Some(Trouble::Broken));
    std::fs::write(&file, words("Bill", &letter(), &Style { fonts: FONTS, size: 14.0, line: 1.4 })).unwrap();
    let locked = dir.path().join("locked.pdf");
    let made = std::process::Command::new("qpdf").args(["--encrypt", "secret", "owner", "256", "--"]).arg(&file).arg(&locked).status();
    if made.is_err() {
        return eprintln!("qpdf is not here, so locked files were not tried");
    }
    assert_eq!(Pdf::open(&locked).err(), Some(Trouble::Locked));
    assert_eq!(Pdf::unlock(&locked, "wrong", dir.path()).err(), Some(Trouble::Locked));
    assert_eq!(Pdf::unlock(&locked, "secret", dir.path()).unwrap().pages, 2);
}

#[test]
fn a_wide_table_turns_the_paper_and_very_large_print_becomes_a_list() {
    let heads = ["Date", "Temperature", "Rainfall", "Recorded daylight", "Real daylight", "Humidity", "Wind speed", "Note"];
    let mut table = vec![Paragraph { text: "My weather journal".into(), heading: true, cells: Vec::new() }, Paragraph::row(heads.map(String::from).to_vec(), true)];
    for day in 1..=30 {
        table.push(Paragraph::row([&format!("Thu {day} Apr 2026"), "12.5 °C", "3.2 mm", "7 h 30", "13 h 05", "81%", "12 mph", "A robin came back to the bird table today"].map(|text| text.to_string()).to_vec(), false));
    }
    let folder = tempfile::tempdir().unwrap();
    for (size, name) in [(12.0, "table"), (24.0, "list")] {
        let path = std::env::var("SCREENS").map_or(folder.path().to_owned(), Into::into).join(format!("{name}.pdf"));
        std::fs::write(&path, words("My weather journal", &table, &Style { fonts: FONTS, size, line: 1.4 })).unwrap();
        let pdf = Pdf::open(&path).unwrap();
        let page = pdf.draw(0, 800).unwrap();
        assert_eq!(page.width() > page.height(), size == 12.0, "{name}");
        let all: String = (0..pdf.pages).flat_map(|page| pdf.words(page)).map(|paragraph| paragraph.text + "\n").collect();
        assert!(all.contains("30 Apr 2026") && all.contains("13 h 05"), "{all}");
        assert_eq!(all.contains("Rainfall: 3.2 mm"), size == 24.0);
    }
}
