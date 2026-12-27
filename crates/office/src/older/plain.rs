//! What an old file says, in a way that is the same for all of them, and how that
//! is put in a new file.

use crate::{
    book::Book,
    canvas::{Area, Colour},
    deck,
    docx::{self, colour_name},
    formula::Value,
    pack::Pack,
    text::{Align, Edge, LINE, Look, PAGE, Shape, Spacing, Stop},
    xml::{Element, Node},
};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub enum Piece {
    Words { look: Look, text: String, link: Option<String> },
    Picture { bytes: Vec<u8>, size: (f64, f64), words: String },
    PageNumber(Look),
    PageCount(Look),
}

/// How the lines of a list start: what is written, with `%1` where the number
/// goes, and what kind of number it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub text: String,
    pub kind: &'static str,
    pub start: u32,
}

impl Mark {
    pub fn dot() -> Self {
        Self { text: "•".into(), kind: "bullet", start: 1 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Lines {
    pub shape: Shape,
    pub pieces: Vec<Piece>,
    /// The looks of an empty line.
    pub end: Look,
    pub mark: Option<Mark>,
}

impl Lines {
    pub fn say(&mut self, look: &Look, text: &str, link: Option<&str>) {
        if text.is_empty() || look.hidden {
            return;
        }
        if let Some(Piece::Words { look: own, text: said, link: to }) = self.pieces.last_mut()
            && own == look
            && to.as_deref() == link
        {
            said.push_str(text);
            return;
        }
        self.pieces.push(Piece::Words { look: look.clone(), text: text.into(), link: link.map(Into::into) });
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub parts: Vec<Part>,
    pub across: usize,
    /// It carries on from the one above.
    pub under: bool,
    /// Others carry on from it.
    pub over: bool,
    pub behind: Option<Colour>,
    /// Top, bottom, left and right.
    pub edges: [Option<Edge>; 4],
}

#[derive(Clone, Debug)]
pub enum Part {
    Lines(Lines),
    Table { columns: Vec<f64>, rows: Vec<Vec<Cell>> },
}

pub struct Paper {
    pub size: (f64, f64),
    /// Left, top, right and bottom.
    pub margins: [f64; 4],
    /// How far the words at the top and the bottom are from the edge.
    pub from_edge: [f64; 2],
    pub top: Vec<Part>,
    pub bottom: Vec<Part>,
}

impl Default for Paper {
    fn default() -> Self {
        Self { size: (595.3, 841.9), margins: [56.7; 4], from_edge: [28.35; 2], top: Vec::new(), bottom: Vec::new() }
    }
}

/// Any kind of picture as one that every program can show.
pub fn as_png(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.starts_with(&[0xff, 0xd8]) || bytes.starts_with(b"\x89PNG") {
        return Some(bytes.to_vec());
    }
    let mut made = std::io::Cursor::new(Vec::new());
    image::load_from_memory(bytes).ok()?.write_to(&mut made, image::ImageFormat::Png).ok()?;
    Some(made.into_inner())
}

/// Letters that no file can have.
fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || *c == '\t').collect()
}

fn twips(points: f64) -> String {
    ((points * 20.0).round() as i64).to_string()
}

fn one(name: &str, value: &str) -> Element {
    Element::with(name, &[("w:val", value)])
}

struct Writer {
    pack: Pack,
    part: String,
    pictures: usize,
    /// The levels of each list that has been used.
    lists: BTreeMap<u32, BTreeMap<u8, (Mark, f64, f64)>>,
}

fn run_of(look: &Look) -> Element {
    let mut run = Element::new("w:rPr");
    run.push(Element::with("w:rFonts", &[("w:ascii", &look.font), ("w:hAnsi", &look.font), ("w:cs", &look.font)]));
    for (name, on) in [("w:b", look.bold), ("w:i", look.italic), ("w:caps", look.capitals), ("w:smallCaps", look.small_capitals), ("w:strike", look.strike)] {
        // A heading is bold unless it is said not to be.
        if on || name == "w:b" {
            run.push(if on { Element::new(name) } else { one(name, "0") });
        }
    }
    run.push(one("w:color", &colour_name(look.colour)));
    let half = ((look.size * 2.0).round() as i64).to_string();
    run.push(one("w:sz", &half));
    run.push(one("w:szCs", &half));
    if look.underline {
        run.push(one("w:u", "single"));
    }
    if let Some(behind) = look.behind {
        run.push(Element::with("w:shd", &[("w:val", "clear"), ("w:color", "auto"), ("w:fill", &colour_name(behind))]));
    }
    match look.raised {
        0 => {}
        1.. => run.push(one("w:vertAlign", "superscript")),
        _ => run.push(one("w:vertAlign", "subscript")),
    }
    run
}

fn edges_of(name: &str, edges: &[Option<Edge>; 4], order: [(usize, &str); 4]) -> Option<Element> {
    let all: Vec<Element> = order
        .iter()
        .filter_map(|(at, side)| edges[*at].as_ref().map(|edge| Element::with(&format!("w:{side}"), &[("w:val", if edge.dash { "dashed" } else { "single" }), ("w:sz", &((edge.width * 8.0).round().clamp(2.0, 96.0) as i64).to_string()), ("w:space", if name == "w:pBdr" { "1" } else { "0" }), ("w:color", &colour_name(edge.colour))])))
        .collect();
    (!all.is_empty()).then(|| Element::new(name).holding(all))
}

impl Writer {
    fn lines(&mut self, lines: &Lines, width: f64) -> Element {
        let shape = &lines.shape;
        let mut about = Element::new("w:pPr");
        if shape.heading > 0 {
            about.push(one("w:pStyle", &format!("Heading{}", shape.heading.min(9))));
        }
        if shape.keep_next {
            about.push(Element::new("w:keepNext"));
        }
        if shape.page_before {
            about.push(Element::new("w:pageBreakBefore"));
        }
        if let (Some((id, level)), Some(mark)) = (shape.list, &lines.mark) {
            let level = level.min(8);
            self.lists.entry(id).or_default().entry(level).or_insert_with(|| (mark.clone(), shape.left, shape.first));
            about.push(Element::new("w:numPr").holding([one("w:ilvl", &level.to_string()), one("w:numId", &id.to_string())]));
        }
        about.kids.extend(edges_of("w:pBdr", &shape.edges, [(0, "top"), (2, "left"), (1, "bottom"), (3, "right")]).map(Node::Element));
        if let Some(behind) = shape.behind {
            about.push(Element::with("w:shd", &[("w:val", "clear"), ("w:color", "auto"), ("w:fill", &colour_name(behind))]));
        }
        if !shape.tabs.is_empty() {
            about.push(Element::new("w:tabs").holding(shape.tabs.iter().map(|tab| {
                let stop = match tab.stop {
                    Stop::Left => "left",
                    Stop::Middle => "center",
                    Stop::Right => "right",
                };
                let mut own = Element::with("w:tab", &[("w:val", stop), ("w:pos", &twips(tab.at))]);
                if tab.fill.is_some() {
                    own.set("w:leader", "dot");
                }
                own
            })));
        }
        let (rule, line) = match shape.spacing {
            Spacing::Times(times) => ("auto", ((times * 240.0).round() as i64).to_string()),
            Spacing::Exactly(points) => ("exact", twips(points)),
            Spacing::AtLeast(points) => ("atLeast", twips(points)),
        };
        about.push(Element::with("w:spacing", &[("w:before", &twips(shape.before.max(0.0))), ("w:after", &twips(shape.after.max(0.0))), ("w:line", &line), ("w:lineRule", rule)]));
        about.push(Element::with("w:ind", &[("w:left", &twips(shape.left)), ("w:right", &twips(shape.right)), (if shape.first < 0.0 { "w:hanging" } else { "w:firstLine" }, &twips(shape.first.abs()))]));
        about.push(one(
            "w:jc",
            match shape.align {
                Align::Left => "left",
                Align::Middle => "center",
                Align::Right => "right",
                Align::Both => "both",
            },
        ));
        about.push(run_of(&lines.end));
        let mut para = Element::new("w:p").holding([about]);
        for piece in &lines.pieces {
            match piece {
                Piece::Words { look, text, link } => {
                    let run = self.run(look, text);
                    para.push(match link {
                        Some(link) => {
                            let id = self.pack.link(&self.part, "hyperlink", link, true);
                            Element::with("w:hyperlink", &[("r:id", &id)]).holding([run])
                        }
                        None => run,
                    });
                }
                Piece::Picture { bytes, size, words } => {
                    let Some(bytes) = as_png(bytes) else { continue };
                    let by = (width / size.0.max(1.0)).min(1.0);
                    let id = self.pack.picture(&self.part, &bytes);
                    self.pictures += 1;
                    para.push(docx::picture_xml(&id, (size.0 * by, size.1 * by), self.pictures, words));
                }
                Piece::PageNumber(look) | Piece::PageCount(look) => {
                    let what = if matches!(piece, Piece::PageNumber(_)) { " PAGE " } else { " NUMPAGES " };
                    para.push(Element::with("w:fldSimple", &[("w:instr", what)]).holding([self.run(look, "1")]));
                }
            }
        }
        para
    }

    fn run(&self, look: &Look, text: &str) -> Element {
        let mut run = Element::new("w:r").holding([run_of(look)]);
        let mut said = String::new();
        let say = |said: &mut String, run: &mut Element| {
            if !said.is_empty() {
                run.push(Element::with("w:t", &[("xml:space", "preserve")]).saying(said));
                said.clear();
            }
        };
        for c in text.chars() {
            let other = match c {
                LINE => Element::new("w:br"),
                PAGE => Element::with("w:br", &[("w:type", "page")]),
                '\t' => Element::new("w:tab"),
                '\u{1e}' => Element::new("w:noBreakHyphen"),
                c if c.is_control() => continue,
                c => {
                    said.push(c);
                    continue;
                }
            };
            say(&mut said, &mut run);
            run.push(other);
        }
        say(&mut said, &mut run);
        run
    }

    fn parts(&mut self, parts: &[Part], width: f64) -> Vec<Node> {
        let mut all = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            match part {
                Part::Lines(lines) if lines.shape.close => {
                    // No space between the lines of one list.
                    let is_same = |other: Option<&Part>| matches!(other, Some(Part::Lines(other)) if other.shape.close && other.shape.list.map(|(id, _)| id) == lines.shape.list.map(|(id, _)| id));
                    let mut own = lines.clone();
                    if is_same(index.checked_sub(1).and_then(|before| parts.get(before))) {
                        own.shape.before = 0.0;
                    }
                    if is_same(parts.get(index + 1)) {
                        own.shape.after = 0.0;
                    }
                    all.push(self.lines(&own, width));
                }
                Part::Lines(lines) => all.push(self.lines(lines, width)),
                Part::Table { columns, rows } => {
                    // Two tables are one unless something is between them.
                    if index > 0 && matches!(parts[index - 1], Part::Table { .. }) {
                        all.push(self.lines(&Lines::default(), width));
                    }
                    all.push(self.table(columns, rows));
                }
            }
        }
        if !matches!(parts.last(), Some(Part::Lines(_))) {
            all.push(self.lines(&Lines::default(), width));
        }
        all.into_iter().map(Node::Element).collect()
    }

    fn table(&mut self, columns: &[f64], rows: &[Vec<Cell>]) -> Element {
        let whole: f64 = columns.iter().sum();
        let mut table = Element::new("w:tbl").holding([
            Element::new("w:tblPr").holding([
                Element::with("w:tblW", &[("w:w", &twips(whole)), ("w:type", "dxa")]),
                Element::with("w:tblLayout", &[("w:type", "fixed")]),
                Element::new("w:tblCellMar").holding(["left", "right"].map(|side| Element::with(&format!("w:{side}"), &[("w:w", "108"), ("w:type", "dxa")]))),
            ]),
            Element::new("w:tblGrid").holding(columns.iter().map(|column| Element::with("w:gridCol", &[("w:w", &twips(*column))]))),
        ]);
        for row in rows {
            let mut own = Element::new("w:tr");
            let mut at = 0;
            for cell in row {
                let across = cell.across.max(1);
                let wide: f64 = columns.iter().skip(at).take(across).sum();
                at += across;
                let mut about = Element::new("w:tcPr").holding([Element::with("w:tcW", &[("w:w", &twips(wide)), ("w:type", "dxa")])]);
                if across > 1 {
                    about.push(one("w:gridSpan", &across.to_string()));
                }
                if cell.under {
                    about.push(Element::new("w:vMerge"));
                } else if cell.over {
                    about.push(one("w:vMerge", "restart"));
                }
                about.kids.extend(edges_of("w:tcBorders", &cell.edges, [(0, "top"), (2, "left"), (1, "bottom"), (3, "right")]).map(Node::Element));
                if let Some(behind) = cell.behind {
                    about.push(Element::with("w:shd", &[("w:val", "clear"), ("w:color", "auto"), ("w:fill", &colour_name(behind))]));
                }
                let mut one = Element::new("w:tc").holding([about]);
                one.kids.extend(self.parts(&cell.parts, (wide - 10.8).max(10.0)));
                own.push(one);
            }
            if !row.is_empty() {
                table.push(own);
            }
        }
        table
    }

    fn numbering(&self) -> Element {
        let mut root = Element::with("w:numbering", &[("xmlns:w", "http://schemas.openxmlformats.org/wordprocessingml/2006/main")]);
        for (id, levels) in &self.lists {
            let mut own = Element::with("w:abstractNum", &[("w:abstractNumId", &id.to_string())]).holding([one("w:multiLevelType", "hybridMultilevel")]);
            for level in 0..9_u8 {
                let last = levels.range(..=level).next_back().or_else(|| levels.iter().next());
                let Some((_, (mark, left, first))) = last else { continue };
                let deeper = if levels.contains_key(&level) { 0.0 } else { 18.0 * f64::from(level) };
                let text = if levels.contains_key(&level) || mark.kind == "bullet" { mark.text.clone() } else { format!("%{}.", level + 1) };
                own.push(Element::with("w:lvl", &[("w:ilvl", &level.to_string())]).holding([
                    one("w:start", &mark.start.to_string()),
                    one("w:numFmt", mark.kind),
                    one("w:lvlText", &text),
                    one("w:lvlJc", "left"),
                    Element::new("w:pPr").holding([Element::with("w:ind", &[("w:left", &twips(left + deeper)), ("w:hanging", &twips((-first).max(0.0)))])]),
                ]));
                // The dot of some letters is too small to see.
                if mark.kind == "bullet" && let Some(level) = own.elements_mut().last() {
                    level.push(Element::new("w:rPr").holding([Element::with("w:rFonts", &[("w:ascii", "Arial"), ("w:hAnsi", "Arial"), ("w:cs", "Arial")])]));
                }
            }
            root.push(own);
        }
        for id in self.lists.keys() {
            root.push(Element::with("w:num", &[("w:numId", &id.to_string())]).holding([one("w:abstractNumId", &id.to_string())]));
        }
        root
    }
}

/// A new letter that says all this.
pub fn letter(parts: &[Part], paper: &Paper) -> Option<Pack> {
    const MAIN: &str = "word/document.xml";
    let mut writer = Writer { pack: docx::new(), part: MAIN.into(), pictures: 0, lists: BTreeMap::new() };
    let width = (paper.size.0 - paper.margins[0] - paper.margins[2]).max(20.0);
    let mut root = writer.pack.xml(MAIN)?;
    // The headings that are used, each with the looks that Word gives them.
    let mut styles = writer.pack.xml("word/styles.xml")?;
    for level in 2..=9_u8 {
        styles.push(Element::with("w:style", &[("w:type", "paragraph"), ("w:styleId", &format!("Heading{level}"))]).holding([
            one("w:name", &format!("heading {level}")),
            one("w:basedOn", "Normal"),
            one("w:next", "Normal"),
            Element::new("w:qFormat"),
            Element::new("w:pPr").holding([one("w:outlineLvl", &(level - 1).to_string())]),
            Element::new("w:rPr").holding([Element::new("w:b")]),
        ]));
    }
    writer.pack.put("word/styles.xml", styles.write());
    let written = writer.parts(parts, width);
    let mut section = Element::new("w:sectPr");
    for (edge, tag, kind) in [(&paper.top, "w:hdr", "header"), (&paper.bottom, "w:ftr", "footer")] {
        if edge.is_empty() {
            continue;
        }
        let part = format!("word/{kind}1.xml");
        writer.part.clone_from(&part);
        let mut own = Element::with(tag, &root.attrs.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect::<Vec<_>>());
        own.kids = writer.parts(edge, width);
        writer.pack.put(&part, own.write());
        writer.pack.kind(&part, &format!("application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml"));
        let id = writer.pack.link(MAIN, kind, &part, false);
        section.push(Element::with(&format!("w:{kind}Reference"), &[("w:type", "default"), ("r:id", &id)]));
    }
    let [left, top, right, bottom] = paper.margins.map(twips);
    let mut size = Element::with("w:pgSz", &[("w:w", &twips(paper.size.0)), ("w:h", &twips(paper.size.1))]);
    if paper.size.0 > paper.size.1 {
        size.set("w:orient", "landscape");
    }
    section.push(size);
    section.push(Element::with("w:pgMar", &[("w:top", &top), ("w:right", &right), ("w:bottom", &bottom), ("w:left", &left), ("w:header", &twips(paper.from_edge[0])), ("w:footer", &twips(paper.from_edge[1])), ("w:gutter", "0")]));
    let body = root.child_mut("w:body")?;
    body.kids = written;
    body.push(section);
    writer.pack.put(MAIN, root.write());
    writer.pack.put("word/numbering.xml", writer.numbering().write());
    Some(writer.pack)
}

// Spreadsheets.

#[derive(Clone, Debug, PartialEq, Default)]
pub struct BoxLook {
    pub look: Look,
    /// As Excel says it, such as `0.00`. Empty for the usual one.
    pub format: String,
    pub align: Option<Align>,
    /// 0 is at the bottom, 1 in the middle and 2 at the top.
    pub high: u8,
    pub wrap: bool,
    pub behind: Option<Colour>,
    pub edges: [Option<Edge>; 4],
}

#[derive(Clone, Debug, Default)]
pub struct Filled {
    pub value: Value,
    /// Without the sign in front.
    pub sum: Option<String>,
    pub look: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub name: String,
    /// The first and last of them, and how wide they are in points.
    pub columns: Vec<(u32, u32, f64, bool)>,
    pub heights: BTreeMap<u32, f64>,
    pub hidden_rows: Vec<u32>,
    pub boxes: BTreeMap<(u32, u32), Filled>,
    pub joined: Vec<[u32; 4]>,
    pub hidden: bool,
}

/// A new spreadsheet with all this in it.
pub fn book(pages: &[Page], looks: &[BoxLook], names: &[(String, String)]) -> Option<Pack> {
    const MAIN: &str = "xl/workbook.xml";
    const LINKS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let mut pack = Pack::read(&Book::new().bytes(0)?).ok()?;
    let space = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let mut root = pack.xml(MAIN)?;
    let one = |name: &str, value: &str| Element::with(name, &[("val", value)]);
    let rgb = |colour: Colour| format!("FF{}", colour_name(colour));
    let mut styles = pack.xml("xl/styles.xml")?;
    let (mut fonts, mut fills, mut borders, mut formats, mut all) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let usual = BoxLook::default();
    for own in looks.iter().chain(looks.is_empty().then_some(&usual)) {
        let look = &own.look;
        let mut font = Element::new("font");
        for (name, on) in [("b", look.bold), ("i", look.italic), ("strike", look.strike), ("u", look.underline)] {
            if on {
                font.push(Element::new(name));
            }
        }
        font.push(one("sz", &look.size.to_string()));
        font.push(Element::with("color", &[("rgb", &rgb(look.colour))]));
        font.push(one("name", &look.font));
        let fill = own.behind.map(|behind| Element::new("fill").holding([Element::with("patternFill", &[("patternType", "solid")]).holding([Element::with("fgColor", &[("rgb", &rgb(behind))]), Element::with("bgColor", &[("indexed", "64")])])]));
        let sides = [(2, "left"), (3, "right"), (0, "top"), (1, "bottom")].map(|(at, side)| match &own.edges[at] {
            Some(edge) => Element::with(side, &[("style", if edge.dash { "dashed" } else if edge.width > 2.0 { "thick" } else if edge.width > 1.2 { "medium" } else { "thin" })]).holding([Element::with("color", &[("rgb", &rgb(edge.colour))])]),
            None => Element::new(side),
        });
        let border = Element::new("border").holding(sides.into_iter().chain([Element::new("diagonal")]));
        let number = |list: &mut Vec<Element>, one: Element, first: usize| {
            let at = list.iter().position(|own| *own == one).unwrap_or_else(|| {
                list.push(one);
                list.len() - 1
            });
            (at + first).to_string()
        };
        let font = number(&mut fonts, font, 0);
        let fill = fill.map_or_else(|| "0".into(), |fill| number(&mut fills, fill, 2));
        let border = number(&mut borders, border, 0);
        let format = if own.format.is_empty() || own.format.eq_ignore_ascii_case("general") {
            "0".into()
        } else {
            let at = formats.iter().position(|format| *format == own.format).unwrap_or_else(|| {
                formats.push(own.format.clone());
                formats.len() - 1
            });
            (at + 164).to_string()
        };
        let mut xf = Element::with("xf", &[("numFmtId", &format), ("fontId", &font), ("fillId", &fill), ("borderId", &border), ("xfId", "0"), ("applyNumberFormat", "1"), ("applyFont", "1"), ("applyFill", "1"), ("applyBorder", "1"), ("applyAlignment", "1")]);
        let mut align = Element::new("alignment");
        if let Some(side) = own.align {
            align.set(
                "horizontal",
                match side {
                    Align::Left => "left",
                    Align::Middle => "center",
                    Align::Right => "right",
                    Align::Both => "justify",
                },
            );
        }
        if own.high > 0 {
            align.set("vertical", if own.high == 1 { "center" } else { "top" });
        }
        if own.wrap {
            align.set("wrapText", "1");
        }
        if !align.attrs.is_empty() {
            xf.push(align);
        }
        all.push(xf);
    }
    const ORDER: [&str; 11] = ["numFmts", "fonts", "fills", "borders", "cellStyleXfs", "cellXfs", "cellStyles", "dxfs", "tableStyles", "colors", "extLst"];
    if let Some(none) = styles.child("fills") {
        let mut whole = none.elements().take(2).cloned().collect::<Vec<_>>();
        whole.append(&mut fills);
        fills = whole;
    }
    let formats = formats.iter().enumerate().map(|(at, format)| Element::with("numFmt", &[("numFmtId", &(at + 164).to_string()), ("formatCode", format)])).collect::<Vec<_>>();
    for (name, list) in [("numFmts", formats), ("fonts", fonts), ("fills", fills), ("borders", borders), ("cellXfs", all)] {
        if !list.is_empty() {
            styles.put(Element::with(name, &[("count", &list.len().to_string())]).holding(list), &ORDER);
        }
    }
    pack.put("xl/styles.xml", styles.write());
    let mut list = Element::new("sheets");
    for (index, page) in pages.iter().enumerate() {
        let part = format!("xl/worksheets/sheet{}.xml", index + 1);
        let mut sheet = Element::with("worksheet", &[("xmlns", space), ("xmlns:r", LINKS)]).holding([Element::with("sheetFormatPr", &[("defaultRowHeight", "15")])]);
        if !page.columns.is_empty() {
            sheet.push(Element::new("cols").holding(page.columns.iter().map(|(from, to, wide, hidden)| {
                // About seven pixels to a letter, which is what Excel counts in.
                let letters = format!("{:.2}", (wide / 0.75 / 7.0).clamp(0.0, 255.0));
                let mut own = Element::with("col", &[("min", &(from + 1).to_string()), ("max", &(to + 1).to_string()), ("width", &letters), ("customWidth", "1")]);
                if *hidden {
                    own.set("hidden", "1");
                }
                own
            })));
        }
        let mut data = Element::new("sheetData");
        let mut rows: BTreeMap<u32, Element> = BTreeMap::new();
        let row_of = |rows: &mut BTreeMap<u32, Element>, row: u32| {
            rows.entry(row).or_insert_with(|| Element::with("row", &[("r", &(row + 1).to_string())]));
        };
        for (row, height) in &page.heights {
            row_of(&mut rows, *row);
            if let Some(own) = rows.get_mut(row) {
                own.set("ht", format!("{height:.2}"));
                own.set("customHeight", "1");
            }
        }
        for row in &page.hidden_rows {
            row_of(&mut rows, *row);
            if let Some(own) = rows.get_mut(row) {
                own.set("hidden", "1");
            }
        }
        for ((row, column), filled) in &page.boxes {
            let mut cell = Element::with("c", &[("r", &crate::formula::spot_name(*row, *column)), ("s", &filled.look.to_string())]);
            if let Some(sum) = &filled.sum {
                cell.push(Element::new("f").saying(&clean(sum)));
            }
            match &filled.value {
                Value::Empty => {}
                Value::Number(number) => cell.push(Element::new("v").saying(&number.to_string())),
                Value::Is(is) => {
                    cell.set("t", "b");
                    cell.push(Element::new("v").saying(if *is { "1" } else { "0" }));
                }
                Value::Error(wrong) => {
                    cell.set("t", "e");
                    cell.push(Element::new("v").saying(wrong.name()));
                }
                Value::Text(text) => {
                    let text: String = text.chars().filter(|c| !c.is_control() || matches!(*c, '\n' | '\t')).collect();
                    if filled.sum.is_some() {
                        cell.set("t", "str");
                        cell.push(Element::new("v").saying(&text));
                    } else {
                        cell.set("t", "inlineStr");
                        cell.push(Element::new("is").holding([Element::with("t", &[("xml:space", "preserve")]).saying(&text)]));
                    }
                }
            }
            row_of(&mut rows, *row);
            if let Some(own) = rows.get_mut(row) {
                own.push(cell);
            }
        }
        data.kids.extend(rows.into_values().map(Node::Element));
        sheet.push(data);
        if !page.joined.is_empty() {
            sheet.push(Element::with("mergeCells", &[("count", &page.joined.len().to_string())]).holding(page.joined.iter().map(|[top, left, bottom, right]| Element::with("mergeCell", &[("ref", &format!("{}:{}", crate::formula::spot_name(*top, *left), crate::formula::spot_name(*bottom, *right)))]))));
        }
        pack.put(&part, sheet.write());
        pack.kind(&part, "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml");
        let id = pack.link(MAIN, "worksheet", &part, false);
        let mut own = Element::with("sheet", &[("name", &page.name), ("sheetId", &(index + 1).to_string()), ("r:id", &id)]);
        if page.hidden && pages.iter().any(|page| !page.hidden) {
            own.set("state", "hidden");
        }
        list.push(own);
    }
    const SHEETS: [&str; 6] = ["workbookPr", "bookViews", "sheets", "definedNames", "calcPr", "extLst"];
    root.put(list, &SHEETS);
    if !names.is_empty() {
        root.put(Element::new("definedNames").holding(names.iter().map(|(name, what)| Element::with("definedName", &[("name", name)]).saying(what))), &SHEETS);
    }
    pack.put(MAIN, root.write());
    Some(pack)
}

// Slides.

#[derive(Clone, Debug)]
pub enum What {
    /// Words in a shape, which is called as PowerPoint calls it.
    Words { lines: Vec<Lines>, shape: String, fill: Option<Colour>, edge: Option<Edge>, high: Align },
    Picture(Vec<u8>),
    Table { columns: Vec<f64>, rows: Vec<Vec<Cell>> },
}

#[derive(Clone, Debug)]
pub struct Thing {
    pub what: What,
    pub area: Area,
    pub turn: f64,
    pub flip: (bool, bool),
    pub name: String,
    /// "title", "subTitle" or "body" when it is one of the usual places.
    pub place: Option<&'static str>,
}

impl Thing {
    /// Says that there was something here that could not be brought along.
    pub fn lost(what: &str, area: Area) -> Self {
        let mut lines = Lines { shape: Shape { align: Align::Middle, ..Shape::default() }, ..Lines::default() };
        lines.say(&Look { size: 16.0, ..Look::default() }, &format!("{what} was here. It is still in the old file."), None);
        Self { what: What::Words { lines: vec![lines], shape: String::new(), fill: Some([238, 238, 238]), edge: Some(Edge { width: 1.0, colour: [120, 120, 120], dash: true }), high: Align::Middle }, area, turn: 0.0, flip: (false, false), name: what.into(), place: None }
    }
}

#[derive(Clone, Debug, Default)]
pub struct OneSlide {
    pub things: Vec<Thing>,
    pub behind: Option<Colour>,
    pub picture: Option<Vec<u8>>,
}

fn emu(points: f64) -> String {
    ((points * 12_700.0).round() as i64).to_string()
}

fn solid(colour: Colour) -> Element {
    Element::new("a:solidFill").holding([Element::with("a:srgbClr", &[("val", &colour_name(colour))])])
}

fn slide_run(name: &str, look: &Look, link: Option<&str>) -> Element {
    let mut run = Element::with(name, &[("lang", "en-GB"), ("sz", &((look.size * 100.0).round().clamp(100.0, 400_000.0) as i64).to_string())]);
    for (name, on) in [("b", look.bold), ("i", look.italic)] {
        run.set(name, if on { "1" } else { "0" });
    }
    if look.underline {
        run.set("u", "sng");
    }
    if look.strike {
        run.set("strike", "sngStrike");
    }
    if look.raised != 0 {
        run.set("baseline", if look.raised > 0 { "30000" } else { "-25000" });
    }
    run.push(solid(look.colour));
    run.push(Element::with("a:latin", &[("typeface", &look.font)]));
    if let Some(link) = link {
        run.push(Element::with("a:hlinkClick", &[("r:id", link)]));
    }
    run
}

impl Writer {
    fn slide_lines(&mut self, lines: &[Lines]) -> Vec<Element> {
        let mut all = Vec::new();
        for own in lines {
            let shape = &own.shape;
            let mut about = Element::with("a:pPr", &[("marL", &emu(shape.left)), ("indent", &emu(shape.first)), ("algn", match shape.align {
                Align::Left => "l",
                Align::Middle => "ctr",
                Align::Right => "r",
                Align::Both => "just",
            })]);
            if let Some((_, level)) = shape.list.filter(|(_, level)| *level > 0) {
                about.set("lvl", level.min(8).to_string());
            }
            let part = |name: &str, spacing: Spacing| {
                Element::new(name).holding([match spacing {
                    Spacing::Times(times) => Element::with("a:spcPct", &[("val", &((times * 100_000.0).round() as i64).to_string())]),
                    Spacing::Exactly(points) | Spacing::AtLeast(points) => Element::with("a:spcPts", &[("val", &((points * 100.0).round() as i64).to_string())]),
                }])
            };
            about.push(part("a:lnSpc", shape.spacing));
            about.push(part("a:spcBef", Spacing::Exactly(shape.before.max(0.0))));
            about.push(part("a:spcAft", Spacing::Exactly(shape.after.max(0.0))));
            if own.mark.as_ref().is_some_and(|mark| mark.kind == "bullet") {
                about.push(Element::with("a:buFont", &[("typeface", "Arial")]));
            }
            about.push(match &own.mark {
                None => Element::new("a:buNone"),
                Some(mark) if mark.kind == "bullet" => Element::with("a:buChar", &[("char", &mark.text)]),
                Some(mark) => {
                    let kind = match mark.kind {
                        "lowerLetter" => "alphaLc",
                        "upperLetter" => "alphaUc",
                        "lowerRoman" => "romanLc",
                        "upperRoman" => "romanUc",
                        _ => "arabic",
                    };
                    let mut number = Element::with("a:buAutoNum", &[("type", &format!("{kind}{}", if mark.text.ends_with(')') { "ParenR" } else { "Period" }))]);
                    if mark.start > 1 {
                        number.set("startAt", mark.start.to_string());
                    }
                    number
                }
            });
            let mut para = Element::new("a:p").holding([about]);
            for piece in &own.pieces {
                match piece {
                    Piece::Words { look, text, link } => {
                        let link = link.as_ref().map(|link| self.pack.link(&self.part, "hyperlink", link, true));
                        for (index, line) in text.split([LINE, PAGE]).enumerate() {
                            if index > 0 {
                                para.push(Element::new("a:br").holding([slide_run("a:rPr", look, None)]));
                            }
                            let line = clean(line);
                            if !line.is_empty() {
                                para.push(Element::new("a:r").holding([slide_run("a:rPr", look, link.as_deref()), Element::new("a:t").saying(&line)]));
                            }
                        }
                    }
                    Piece::PageNumber(look) => para.push(Element::with("a:fld", &[("id", "{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}"), ("type", "slidenum")]).holding([slide_run("a:rPr", look, None), Element::new("a:t").saying("1")])),
                    Piece::PageCount(_) | Piece::Picture { .. } => {}
                }
            }
            para.push(slide_run("a:endParaRPr", &own.end, None));
            all.push(para);
        }
        if all.is_empty() {
            all.push(Element::new("a:p"));
        }
        all
    }

    fn thing(&mut self, thing: &Thing, id: usize, place: Option<Element>) -> Option<Element> {
        let id = id.to_string();
        let about = Element::with("p:cNvPr", &[("id", &id), ("name", &thing.name)]);
        let mut shape = match &thing.what {
            What::Words { lines, shape, fill, edge, high } => {
                let mut looks = Element::new("p:spPr").holding([Element::with("a:prstGeom", &[("prst", if shape.is_empty() { "rect" } else { shape })]).holding([Element::new("a:avLst")]), fill.map_or_else(|| Element::new("a:noFill"), solid)]);
                looks.push(match edge {
                    Some(edge) => {
                        let mut line = Element::with("a:ln", &[("w", &emu(edge.width))]).holding([solid(edge.colour)]);
                        if edge.dash {
                            line.push(Element::with("a:prstDash", &[("val", "dash")]));
                        }
                        line
                    }
                    None => Element::new("a:ln").holding([Element::new("a:noFill")]),
                });
                let anchor = match high {
                    Align::Middle => "ctr",
                    Align::Right => "b",
                    _ => "t",
                };
                let mut body = Element::new("p:txBody").holding([Element::with("a:bodyPr", &[("wrap", "square"), ("anchor", anchor)]).holding([Element::new("a:normAutofit")]), Element::new("a:lstStyle")]);
                body.kids.extend(self.slide_lines(lines).into_iter().map(Node::Element));
                Element::new("p:sp").holding([Element::new("p:nvSpPr").holding([about, Element::new("p:cNvSpPr"), Element::new("p:nvPr").holding(place)]), looks, body])
            }
            What::Picture(bytes) => {
                let link = self.pack.picture(&self.part, &as_png(bytes)?);
                Element::new("p:pic").holding([
                    Element::new("p:nvPicPr").holding([about, Element::new("p:cNvPicPr"), Element::new("p:nvPr")]),
                    Element::new("p:blipFill").holding([Element::with("a:blip", &[("r:embed", &link)]), Element::new("a:stretch").holding([Element::new("a:fillRect")])]),
                    Element::new("p:spPr").holding([Element::with("a:prstGeom", &[("prst", "rect")]).holding([Element::new("a:avLst")])]),
                ])
            }
            What::Table { columns, rows } => {
                let mut table = Element::new("a:tbl").holding([Element::new("a:tblPr"), Element::new("a:tblGrid").holding(columns.iter().map(|column| Element::with("a:gridCol", &[("w", &emu(*column))])))]);
                let height = thing.area[3] / rows.len().max(1) as f64;
                for row in rows {
                    let mut own = Element::with("a:tr", &[("h", &emu(height))]);
                    for cell in row {
                        let lines: Vec<Lines> = cell.parts.iter().filter_map(|part| if let Part::Lines(lines) = part { Some(lines.clone()) } else { None }).collect();
                        let mut body = Element::new("a:txBody").holding([Element::new("a:bodyPr"), Element::new("a:lstStyle")]);
                        body.kids.extend(self.slide_lines(&lines).into_iter().map(Node::Element));
                        let mut looks = Element::new("a:tcPr");
                        for (at, name) in [(2, "a:lnL"), (3, "a:lnR"), (0, "a:lnT"), (1, "a:lnB")] {
                            if let Some(edge) = &cell.edges[at] {
                                looks.push(Element::with(name, &[("w", &emu(edge.width))]).holding([solid(edge.colour)]));
                            }
                        }
                        looks.push(cell.behind.map_or_else(|| Element::new("a:noFill"), solid));
                        let mut one = Element::new("a:tc").holding([body, looks]);
                        if cell.across > 1 {
                            one.set("gridSpan", cell.across.to_string());
                        }
                        if cell.under {
                            one.set("vMerge", "1");
                        }
                        own.push(one);
                        for _ in 1..cell.across {
                            own.push(Element::with("a:tc", &[("hMerge", "1")]).holding([Element::new("a:txBody").holding([Element::new("a:bodyPr"), Element::new("a:lstStyle"), Element::new("a:p")]), Element::new("a:tcPr")]));
                        }
                    }
                    table.push(own);
                }
                // The first of joined boxes says how many there are.
                let counts: Vec<Vec<usize>> = rows.iter().enumerate().map(|(at, row)| (0..row.len()).map(|cell| 1 + if row[cell].over { rows[at + 1..].iter().take_while(|below| below.get(cell).is_some_and(|cell| cell.under)).count() } else { 0 }).collect()).collect();
                for (row, counts) in table.elements_mut().filter(|own| own.name == "a:tr").zip(counts) {
                    for (cell, count) in row.elements_mut().filter(|cell| cell.attr("hMerge").is_none()).zip(counts) {
                        if count > 1 {
                            cell.set("rowSpan", count.to_string());
                        }
                    }
                }
                Element::new("p:graphicFrame").holding([
                    Element::new("p:nvGraphicFramePr").holding([about, Element::new("p:cNvGraphicFramePr"), Element::new("p:nvPr")]),
                    Element::new("p:xfrm"),
                    Element::new("a:graphic").holding([Element::with("a:graphicData", &[("uri", "http://schemas.openxmlformats.org/drawingml/2006/table")]).holding([table])]),
                ])
            }
        };
        deck::set_area(&mut shape, thing.area);
        if let Some(place) = shape.at_mut("p:spPr/a:xfrm") {
            if thing.turn != 0.0 {
                place.set("rot", ((thing.turn * 60_000.0).round() as i64).to_string());
            }
            for (name, on) in [("flipH", thing.flip.0), ("flipV", thing.flip.1)] {
                if on {
                    place.set(name, "1");
                }
            }
        }
        Some(shape)
    }
}

/// New slides with all this on them.
pub fn slides(slides: &[OneSlide], size: (f64, f64)) -> Option<Pack> {
    const MAIN: &str = "ppt/presentation.xml";
    let mut writer = Writer { pack: deck::new(), part: String::new(), pictures: 0, lists: BTreeMap::new() };
    let mut root = writer.pack.xml(MAIN)?;
    let paper = root.child_mut("p:sldSz")?;
    paper.set("cx", emu(size.0));
    paper.set("cy", emu(size.1));
    // The places on our own layouts are for a slide of another size.
    let (across, down) = (size.0 / 960.0, size.1 / 540.0);
    if (across - 1.0).abs() + (down - 1.0).abs() > 0.001 {
        for part in writer.pack.names("ppt/slideLayouts/slideLayout").into_iter().chain(["ppt/slideMasters/slideMaster1.xml".to_owned()]) {
            let Some(mut own) = writer.pack.xml(&part) else { continue };
            if let Some(tree) = own.at_mut("p:cSld/p:spTree") {
                for place in tree.elements_mut().filter_map(|shape| shape.at_mut("p:spPr/a:xfrm")) {
                    for side in place.elements_mut() {
                        for (name, by) in [("x", across), ("y", down), ("cx", across), ("cy", down)] {
                            if let Some(value) = side.number(name) {
                                side.set(name, ((value * by).round() as i64).to_string());
                            }
                        }
                    }
                }
            }
            writer.pack.put(&part, own.write());
        }
    }
    let mut list = Element::new("p:sldIdLst");
    for (index, slide) in slides.iter().enumerate() {
        let part = format!("ppt/slides/slide{}.xml", index + 1);
        writer.part.clone_from(&part);
        writer.pack.put(&part, Vec::new());
        writer.pack.kind(&part, "application/vnd.openxmlformats-officedocument.presentationml.slide+xml");
        let has = |place: &str| slide.things.iter().filter(|thing| thing.place == Some(place)).count();
        // Our own layouts, in the order that they are written.
        let layout = match (has("title"), has("subTitle"), has("body")) {
            (1.., 1.., 0) => 1,
            (1.., _, 0) => 4,
            (1.., _, 1) => 2,
            (1.., _, 2..) => 3,
            _ => 5,
        };
        writer.pack.link(&part, "slideLayout", &format!("ppt/slideLayouts/slideLayout{layout}.xml"), false);
        let mut sheet = Element::new("p:cSld");
        let paper = match &slide.picture {
            Some(picture) => as_png(picture).map(|bytes| {
                let link = writer.pack.picture(&part, &bytes);
                Element::new("a:blipFill").holding([Element::with("a:blip", &[("r:embed", &link)]), Element::new("a:stretch").holding([Element::new("a:fillRect")])])
            }),
            None => slide.behind.map(solid),
        };
        if let Some(paper) = paper {
            sheet.push(Element::new("p:bg").holding([Element::new("p:bgPr").holding([paper, Element::new("a:effectLst")])]));
        }
        let mut tree = Element::new("p:spTree").holding([Element::new("p:nvGrpSpPr").holding([Element::with("p:cNvPr", &[("id", "1"), ("name", "")]), Element::new("p:cNvGrpSpPr"), Element::new("p:nvPr")]), Element::new("p:grpSpPr")]);
        let mut bodies = 0;
        for (at, thing) in slide.things.iter().enumerate() {
            let place = thing.place.and_then(|place| match (place, layout) {
                ("title", 1) => Some(Element::with("p:ph", &[("type", "ctrTitle")])),
                ("title", 2..=4) => Some(Element::with("p:ph", &[("type", "title")])),
                ("subTitle", 1) => Some(Element::with("p:ph", &[("type", "subTitle"), ("idx", "1")])),
                ("body", 2 | 3) => {
                    bodies += 1;
                    (bodies < layout).then(|| Element::with("p:ph", &[("idx", &bodies.to_string())]))
                }
                _ => None,
            });
            tree.kids.extend(writer.thing(thing, at + 2, place).map(Node::Element));
        }
        sheet.push(tree);
        let own = Element::with("p:sld", &[("xmlns:a", "http://schemas.openxmlformats.org/drawingml/2006/main"), ("xmlns:r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"), ("xmlns:p", "http://schemas.openxmlformats.org/presentationml/2006/main")]).holding([sheet, Element::new("p:clrMapOvr").holding([Element::new("a:masterClrMapping")])]);
        writer.pack.put(&part, own.write());
        let link = writer.pack.link(MAIN, "slide", &part, false);
        list.push(Element::with("p:sldId", &[("id", &(256 + index).to_string()), ("r:id", &link)]));
    }
    root.put(list, &["p:sldMasterIdLst", "p:sldIdLst", "p:sldSz", "p:notesSz"]);
    writer.pack.put(MAIN, root.write());
    Some(writer.pack)
}
