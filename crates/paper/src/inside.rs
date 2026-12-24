//! The words inside letters, spreadsheets and slides, read straight from the
//! file. It is much quicker than drawing them, and is only used for searching.

use std::{
    fs::File,
    io::Read,
    path::Path,
};
use zip::ZipArchive;

/// More than any ordinary letter. A file that claims to be larger is not read.
const MOST: u64 = 40_000_000;

fn part(archive: &mut ZipArchive<File>, name: &str) -> Option<String> {
    let mut text = String::new();
    archive.by_name(name).ok()?.take(MOST).read_to_string(&mut text).ok()?;
    Some(text)
}

/// Every piece of writing under these, joined for each `line`.
fn lines(xml: &str, line: &str, piece: Option<&str>) -> Vec<String> {
    let Ok(document) = roxmltree::Document::parse(xml) else { return Vec::new() };
    let mut found = Vec::new();
    for node in document.descendants().filter(|node| node.tag_name().name() == line) {
        // A paragraph inside another, such as in a text box, is counted by itself.
        let mut text = String::new();
        for inside in node.descendants().skip(1) {
            let name = inside.tag_name().name();
            if inside.is_text() && piece.is_none_or(|piece| inside.parent().is_some_and(|parent| parent.tag_name().name() == piece)) {
                text += inside.text().unwrap_or_default();
            } else if matches!(name, "tab" | "br" | "s" | "table-cell" | "line-break" | "tc") && !text.ends_with(' ') {
                text.push(' ');
            }
        }
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            found.push(text);
        }
    }
    found
}

fn sheet_rows(xml: &str, shared: &[String]) -> Vec<String> {
    let Ok(document) = roxmltree::Document::parse(xml) else { return Vec::new() };
    let rows = document.descendants().filter(|node| node.tag_name().name() == "row");
    rows.filter_map(|row| {
        let cells: Vec<String> = row
            .children()
            .filter(|cell| cell.tag_name().name() == "c")
            .filter_map(|cell| {
                let value = cell.descendants().find(|node| matches!(node.tag_name().name(), "v" | "t"))?.text()?;
                if cell.attribute("t") == Some("s") { shared.get(value.parse::<usize>().ok()?).cloned() } else { Some(value.to_owned()) }
            })
            .collect();
        (!cells.is_empty()).then(|| cells.join(" "))
    })
    .collect()
}

/// The lines of each page or slide. A letter is all one page, because where its
/// pages end is only known once it has been drawn. None if this kind of file
/// can't be read this way.
pub fn inside(path: &Path) -> Option<Vec<Vec<String>>> {
    let ending = path.extension()?.to_string_lossy().to_lowercase();
    if !matches!(ending.as_str(), "docx" | "odt" | "ods" | "odp" | "xlsx" | "pptx") {
        return None;
    }
    let mut archive = ZipArchive::new(File::open(path).ok()?).ok()?;
    Some(match ending.as_str() {
        "docx" => vec![lines(&part(&mut archive, "word/document.xml")?, "p", Some("t"))],
        "odt" | "odp" => vec![lines(&part(&mut archive, "content.xml")?, "p", None)],
        "ods" => vec![lines(&part(&mut archive, "content.xml")?, "table-row", None)],
        "xlsx" => {
            let shared = part(&mut archive, "xl/sharedStrings.xml").map(|xml| lines(&xml, "si", Some("t"))).unwrap_or_default();
            (1..=20).map_while(|number| part(&mut archive, &format!("xl/worksheets/sheet{number}.xml"))).map(|xml| sheet_rows(&xml, &shared)).collect()
        }
        _ => (1..=200).map_while(|number| part(&mut archive, &format!("ppt/slides/slide{number}.xml"))).map(|xml| lines(&xml, "p", Some("t"))).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_is_joined_by_line_and_row() {
        let letter = r#"<d xmlns:w="w"><w:p><w:r><w:t>Total to</w:t></w:r><w:r><w:t> pay</w:t><w:tab/><w:t>£42</w:t></w:r></w:p><w:p/></d>"#;
        assert_eq!(lines(letter, "p", Some("t")), ["Total to pay £42"]);
        let sheet = r#"<s><row><c t="s"><v>1</v></c><c><v>12.5</v></c></row></s>"#;
        assert_eq!(sheet_rows(sheet, &["Name".into(), "Gas".into()]), ["Gas 12.5"]);
    }
}
