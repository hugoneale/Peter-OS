//! Writes real PDFs and reads them back with the same tools the program uses.

use companion_paper::{Changes, Fonts, Ink, Paragraph, Pdf, Sheets, Size, Source, Style, Trouble, words};

const FONTS: Fonts = Fonts {
    regular: include_bytes!("../../../assets/AtkinsonHyperlegible-Regular.ttf"),
    bold: include_bytes!("../../../assets/AtkinsonHyperlegible-Bold.ttf"),
    spare: include_bytes!("../../../assets/LiberationSans-Regular.ttf"),
};

/// On Windows the program that reads PDFs is Companion itself. A test is not, so
/// it uses the small one in `examples`, which `cargo test` builds beside it.
fn ready() {
    #[cfg(windows)]
    {
        static SET: std::sync::Once = std::sync::Once::new();
        SET.call_once(|| {
            let test = std::env::current_exe().unwrap();
            let part = test.ancestors().map(|folder| folder.join("examples").join("pdf_part.exe")).find(|part| part.is_file()).expect("examples/pdf_part.exe has been built");
            // SAFETY: changing these is safe on Windows, whatever else is running.
            unsafe { std::env::set_var("COMPANION_PDF_PART", part) };
        });
    }
}

fn letter() -> Vec<Paragraph> {
    let mut letter = Paragraph::from_text(Some("Your electricity bill"), "Dear Margaret,\nThe amount due is £42.10. Θάλασσα.\n");
    letter.push(Paragraph { text: "Please read this carefully, as it explains what to do next. ".repeat(60), heading: false, cells: Vec::new() });
    letter
}

#[test]
fn a_letter_goes_to_paper_and_back() {
    ready();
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
    ready();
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
    ready();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.pdf");
    std::fs::write(&file, b"%PDF-1.7 nonsense").unwrap();
    assert_eq!(Pdf::open(&file).err(), Some(Trouble::Broken));
    // A short letter locked by qpdf, with “secret” to open it.
    let locked = dir.path().join("locked.pdf");
    std::fs::write(&locked, include_bytes!("files/locked.pdf")).unwrap();
    assert_eq!(Pdf::open(&locked).err(), Some(Trouble::Locked));
    assert_eq!(Pdf::unlock(&locked, "wrong", dir.path()).err(), Some(Trouble::Locked));
    let open = Pdf::unlock(&locked, "secret", dir.path()).unwrap();
    assert_eq!(open.pages, 1);
    assert!(open.words(0).iter().any(|p| p.text.contains("£42.10")));
    assert!(open.draw(0, 300).unwrap().pixels().any(|p| p.0[0] < 120));
}

/// A PDF made by hand from these objects, the first being the catalogue.
fn by_hand(objects: &[String]) -> Vec<u8> {
    let mut pdf = String::from("%PDF-1.7\n");
    let mut at = Vec::new();
    for (number, object) in objects.iter().enumerate() {
        at.push(pdf.len());
        pdf += &format!("{} 0 obj\n{object}\nendobj\n", number + 1);
    }
    let table = pdf.len();
    pdf += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    pdf.extend(at.iter().map(|at| format!("{at:010} 00000 n \n")));
    pdf += &format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n", objects.len() + 1);
    pdf.into_bytes()
}

fn stream(text: &str) -> String {
    format!("<< /Length {} >>\nstream\n{text}\nendstream", text.len())
}

#[test]
fn columns_sideways_pages_forms_and_notes_are_read_and_drawn() {
    ready();
    let line = |matrix: &str, x: i32, y: i32, text: &str| format!("BT /F 12 Tf {matrix} {x} {y} Tm ({text}) Tj ET\n");
    let upright = |x: i32, y: i32, text: String| line("1 0 0 1", x, y, &text);
    let mut columns = upright(50, 750, "Both columns are under this one long heading, which goes across".into());
    for (row, y) in [700, 685, 670].into_iter().enumerate() {
        columns += &upright(50, y, format!("The left side, line {row}"));
        columns += &upright(320, y, format!("The right side, line {row}"));
    }
    columns += &upright(50, 640, "A word cut at the end of a long line, one that goes further across than any, as when we came to exam-".into());
    columns += &upright(50, 627, "ine it, is put back together.".into());
    // Written on its side on a page that is shown turned, so it reads upright.
    let turned = line("0 1 -1 0", 100, 100, "This page is shown turned round");
    let page = |content: u32, more: &str| format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F 5 0 R >> >> /Contents {content} 0 R {more} >>");
    let pdf = by_hand(&[
        "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [8 0 R] /NeedAppearances true /DA (/F 14 Tf 0 g) /DR << /Font << /F 5 0 R >> >> >> >>".into(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".into(),
        page(6, "/Annots [8 0 R 9 0 R]"),
        page(7, "/Rotate 90"),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
        stream(&columns),
        stream(&turned),
        // A box of a form that has been filled in, and a red square stuck on the page.
        "<< /Type /Annot /Subtype /Widget /FT /Tx /T (name) /V (Margaret Smith) /Rect [50 300 250 330] /DA (/F 14 Tf 0 g) /F 4 /P 3 0 R >>".into(),
        "<< /Type /Annot /Subtype /Square /Rect [400 300 500 400] /C [1 0 0] /IC [1 0 0] /F 4 >>".into(),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("made.pdf");
    std::fs::write(&file, pdf).unwrap();
    let pdf = Pdf::open(&file).unwrap();
    assert_eq!(pdf.pages, 2);

    let all: String = pdf.words(0).into_iter().map(|paragraph| paragraph.text + "\n").collect();
    let at = |text: &str| all.find(text).unwrap_or_else(|| panic!("no {text:?} in {all}"));
    assert!(at("long heading") < at("left side, line 0") && at("left side, line 2") < at("right side, line 0"), "{all}");

    assert!(all.contains("came to examine it"), "{all}");
    assert!(all.contains("Margaret Smith"), "what was typed in the form: {all}");

    let turned: String = pdf.words(1).into_iter().map(|paragraph| paragraph.text).collect();
    assert_eq!(turned, "This page is shown turned round");
    let [[left, top, width, height]] = pdf.places(1, "shown turned")[..] else { panic!("{:?}", pdf.places(1, "shown turned")) };
    assert!(left > 0.1 && left < 0.3 && top > 0.1 && top < 0.2 && width > 2.0 * height, "{left} {top} {width} {height}");

    let drawn = pdf.draw(0, 595).unwrap();
    assert!(drawn.get_pixel(450, 842 - 350).0[0] > 200 && drawn.get_pixel(450, 842 - 350).0[1] < 60, "the square");
    let filled = (52..248).flat_map(|x| (515..540).map(move |y| (x, y))).any(|(x, y)| drawn.get_pixel(x, y).0[0] < 100);
    assert!(filled, "what was typed in the form");
    let sideways = pdf.draw(1, 842).unwrap();
    assert!(sideways.width() > sideways.height());
    if cfg!(windows) {
        // Poppler gives the width asked for to the other side of a turned page.
        assert_eq!((sideways.width(), sideways.height()), (842, 595));
    }
}

#[test]
fn a_wide_table_turns_the_paper_and_very_large_print_becomes_a_list() {
    ready();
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
