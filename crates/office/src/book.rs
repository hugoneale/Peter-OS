//! A spreadsheet as its file has it. Sheets that are not changed are written
//! back exactly as they came, and so is everything that is not understood here.

use crate::{
    canvas::{BLACK, Colour},
    colours::Theme,
    docx::colour_name,
    formula::{self, MOST_COLUMNS, MOST_ROWS, Node as Said, Shift, Value, Wrong, area_name, read_area, read_spot, spot_name},
    numbers,
    pack::{Pack, Trouble},
    sums::{Known, Span, table_part},
    text::{Align, Edge, Look},
    xml::{Element, Node},
};
use std::{cell::RefCell, collections::{BTreeMap, HashMap}, rc::Rc};

const ROWS: &str = "@@rows@@";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const LINKS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// What is worked out in a box.
#[derive(Clone, PartialEq, Debug)]
pub struct Sum {
    /// Without the equals sign, as files have it.
    pub text: Rc<str>,
    /// Nothing when it can't be read here, and then its last answer stays.
    pub node: Option<Said>,
    /// The boxes that its answers fill, when there are several.
    pub spread: Option<[u32; 4]>,
    /// The file's own way to say it, for kinds that are only kept.
    raw: Option<Element>,
    /// A number that newer files have with sums that fill several boxes.
    mark: Option<Rc<str>>,
}

impl Sum {
    pub fn new(text: &str) -> Self {
        Self { node: formula::read(text), text: text.into(), spread: None, raw: None, mark: None }
    }

    /// The same one with other words.
    pub fn saying(&self, text: &str) -> Self {
        Self { node: formula::read(text), text: text.into(), ..self.clone() }
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Cell {
    pub value: Value,
    pub style: u32,
    pub sum: Option<Rc<Sum>>,
    /// Where the file keeps words that have more than one look.
    pub rich: Option<u32>,
}

impl Cell {
    pub fn is_empty(&self) -> bool {
        self.value == Value::Empty && self.sum.is_none()
    }

    pub fn put(&mut self, value: Value) {
        *self = Self { value, style: self.style, sum: None, rich: None };
    }
}

#[derive(Clone, Default)]
pub struct Line {
    pub height: Option<f64>,
    /// Somebody chose the height, so it does not change by itself.
    pub fixed: bool,
    pub hidden: bool,
    pub style: Option<u32>,
    other: Vec<(String, String)>,
    pub cells: BTreeMap<u32, Cell>,
}

/// Columns next to each other that are the same.
#[derive(Clone, PartialEq, Debug)]
pub struct Columns {
    pub from: u32,
    pub to: u32,
    /// In letters, as files have it.
    pub width: Option<f64>,
    pub hidden: bool,
    pub style: Option<u32>,
    other: Vec<(String, String)>,
}

#[derive(Clone)]
pub struct Sheet {
    pub name: Rc<str>,
    pub hidden: bool,
    /// Its line in the list of sheets.
    raw: Element,
    /// Its part of the file, or nothing while it is new.
    part: Option<Rc<str>>,
    pub root: Rc<Element>,
    pub lines: BTreeMap<u32, Rc<Line>>,
    pub columns: Vec<Columns>,
    pub merges: Vec<[u32; 4]>,
    pub usual_height: f64,
    pub usual_width: f64,
    pub grid: bool,
    /// Tables, notes, pictures and charts, each by its part of the file.
    pub others: Vec<(Rc<str>, Rc<Element>)>,
}

/// How a box looks.
#[derive(Clone, Debug)]
pub struct Style {
    pub look: Look,
    pub fill: Option<Colour>,
    /// Top, bottom, left and right.
    pub edges: [Option<Edge>; 4],
    pub format: Rc<str>,
    /// Nothing means that numbers go to the right and words to the left.
    pub align: Option<Align>,
    /// Left is the top, and right is the bottom.
    pub down: Align,
    pub wrap: bool,
    pub indent: f64,
    pub turn: f64,
}

/// One thing that is different about a look.
#[derive(Clone, PartialEq, Debug)]
pub enum Restyle {
    Bold(bool),
    Italic(bool),
    Underline(bool),
    Size(f64),
    Font(String),
    Colour(Colour),
    Behind(Option<Colour>),
    Align(Align),
    Wrap(bool),
    Format(String),
}

/// What a rule changes about a box.
#[derive(Clone, Default)]
pub struct Touch {
    pub colour: Option<Colour>,
    pub bold: Option<bool>,
    pub fill: Option<Colour>,
}

#[derive(Default)]
pub struct Styles {
    part: String,
    root: Element,
    pub all: Vec<Rc<Style>>,
    pub touches: Vec<Touch>,
    made: HashMap<(u32, String), u32>,
    changed: bool,
}

#[derive(Default)]
struct Strings {
    part: Option<String>,
    root: Element,
    count: u32,
    places: HashMap<Rc<str>, u32>,
    changed: bool,
}

pub struct Book {
    pack: Pack,
    main: String,
    pub root: Rc<Element>,
    /// As they were in the file.
    came: Vec<Rc<Sheet>>,
    pub sheets: Vec<Rc<Sheet>>,
    pub styles: Styles,
    strings: RefCell<Strings>,
    pub theme: Theme,
    from_1904: bool,
    names: RefCell<HashMap<(String, usize), Option<Rc<Said>>>>,
}

fn is_on(element: &Element, name: &str) -> bool {
    matches!(element.attr(name), Some("1" | "true"))
}

fn flag(element: &Element, name: &str) -> bool {
    element.child(name).is_some_and(|child| !matches!(child.attr("val"), Some("0" | "false" | "none")))
}

/// The words of a string, without the hints for reading that some languages have.
fn words(element: &Element) -> String {
    let mut all = String::new();
    for part in element.elements() {
        match part.name.as_str() {
            "t" => all.push_str(&part.text()),
            "r" => all.push_str(&part.child("t").map(Element::text).unwrap_or_default()),
            _ => {}
        }
    }
    all.replace("_x000D_", "").replace("\r\n", "\n")
}

impl Sheet {
    fn read(name: &str, raw: Element, part: &str, pack: &Pack, strings: &[(Rc<str>, bool)], own: &RefCell<Strings>) -> Option<Self> {
        let bytes = pack.part(part)?;
        let mut sheet = Self::empty(name);
        sheet.raw = raw;
        sheet.hidden = sheet.raw.attr("state").is_some_and(|state| state != "visible");
        sheet.part = Some(part.into());
        // Row by row, because the whole of a large one would need a great deal of memory.
        let cut = std::str::from_utf8(bytes).ok().and_then(|text| {
            let from = text.find("<sheetData>")? + 11;
            let to = text.rfind("</sheetData>")?;
            Some((text.get(..from)?, text.get(from..to)?, text.get(to..)?))
        });
        let mut root = match cut {
            Some((before, rows, after)) => {
                let mut rest = rows;
                while let Some(from) = rest.find("<row") {
                    let end = from + rest[from..].find('>')?;
                    let to = if rest[..end].ends_with('/') { end + 1 } else { from + rest[from..].find("</row>")? + 6 };
                    sheet.read_row(&Element::read(rest[from..to].as_bytes())?, strings, own);
                    rest = &rest[to..];
                }
                Element::read(format!("{before}{after}").as_bytes())?
            }
            None => {
                let mut root = Element::read(bytes)?;
                if let Some(rows) = root.child_mut("sheetData").map(|rows| std::mem::replace(rows, Element::new("sheetData"))) {
                    rows.all("row").for_each(|row| sheet.read_row(row, strings, own));
                }
                root
            }
        };
        if root.name != "worksheet" {
            return None;
        }
        sheet.unshare();
        if let Some(format) = root.child("sheetFormatPr") {
            sheet.usual_height = format.number("defaultRowHeight").unwrap_or(15.0).clamp(1.0, 409.0);
            sheet.usual_width = format.number("defaultColWidth").or_else(|| format.number("baseColWidth").map(|width| width + 0.71)).unwrap_or(sheet.usual_width);
        }
        if let Some(columns) = root.child("cols") {
            for run in columns.all("col") {
                let (Some(from), Some(to)) = (run.number("min"), run.number("max")) else { continue };
                if from < 1.0 || to < from {
                    continue;
                }
                sheet.columns.push(Columns {
                    from: from as u32 - 1,
                    to: (to as u32).min(MOST_COLUMNS) - 1,
                    width: run.number("width"),
                    hidden: is_on(run, "hidden"),
                    style: run.number("style").map(|style| style as u32),
                    other: run.attrs.iter().filter(|(name, _)| !matches!(name.as_str(), "min" | "max" | "width" | "hidden" | "style")).cloned().collect(),
                });
            }
        }
        sheet.merges = root.child("mergeCells").map(|merges| merges.all("mergeCell").filter_map(|merge| read_area(merge.attr("ref")?)).collect()).unwrap_or_default();
        sheet.grid = !root.at("sheetViews/sheetView").is_some_and(|view| view.attr("showGridLines").is_some_and(|on| on == "0" || on == "false"));
        if let Some(rows) = root.child_mut("sheetData") {
            rows.kids = vec![Node::Text(ROWS.into())];
        }
        sheet.root = Rc::new(root);
        // Its tables and its pictures, and the charts that are in those.
        let mut parts: Vec<String> = Vec::new();
        for link in pack.links(part).into_iter().filter(|link| !link.outside && matches!(link.kind.as_str(), "table" | "comments" | "drawing" | "vmlDrawing" | "threadedComment")) {
            parts.extend(pack.links(&link.to).into_iter().filter(|chart| chart.kind == "chart").map(|chart| chart.to));
            parts.push(link.to);
        }
        sheet.others = parts.iter().filter_map(|part| Some((Rc::from(part.as_str()), Rc::new(pack.xml(part)?)))).collect();
        Some(sheet)
    }

    fn empty(name: &str) -> Self {
        let root = Element::with("worksheet", &[("xmlns", MAIN), ("xmlns:r", LINKS)]).holding([
            Element::new("sheetViews").holding([Element::with("sheetView", &[("workbookViewId", "0")])]),
            Element::with("sheetFormatPr", &[("defaultRowHeight", "18"), ("customHeight", "1")]),
            Element::new("sheetData").saying(ROWS),
            Element::with("pageMargins", &[("left", "0.5"), ("right", "0.5"), ("top", "0.6"), ("bottom", "0.6"), ("header", "0.3"), ("footer", "0.3")]),
            Element::with("pageSetup", &[("paperSize", "9"), ("orientation", "portrait")]),
        ]);
        Self {
            name: name.into(),
            hidden: false,
            raw: Element::new("sheet"),
            part: None,
            root: Rc::new(root),
            lines: BTreeMap::new(),
            columns: Vec::new(),
            merges: Vec::new(),
            usual_height: 15.0,
            usual_width: 9.14,
            grid: true,
            others: Vec::new(),
        }
    }

    fn read_row(&mut self, row: &Element, strings: &[(Rc<str>, bool)], own: &RefCell<Strings>) {
        let index = row.number("r").map_or_else(|| self.lines.keys().next_back().map_or(0, |last| last + 1), |row| (row as u32).max(1) - 1);
        if index >= MOST_ROWS {
            return;
        }
        let mut line = Line {
            height: row.number("ht"),
            fixed: is_on(row, "customHeight"),
            hidden: is_on(row, "hidden"),
            style: row.number("s").filter(|_| is_on(row, "customFormat")).map(|style| style as u32),
            other: row.attrs.iter().filter(|(name, _)| !matches!(name.as_str(), "r" | "ht" | "customHeight" | "hidden" | "s" | "customFormat" | "spans")).cloned().collect(),
            cells: BTreeMap::new(),
        };
        let mut next = 0;
        for cell in row.all("c") {
            let column = cell.attr("r").and_then(read_spot).map_or(next, |spot| spot.column);
            next = column + 1;
            let said = cell.child("v").map(Element::text);
            let mut new = Cell { style: cell.number("s").unwrap_or(0.0) as u32, ..Cell::default() };
            new.value = match (cell.attr("t"), said) {
                (Some("s"), Some(said)) => match said.trim().parse::<usize>().ok().and_then(|at| Some((at, strings.get(at)?))) {
                    Some((at, (text, rich))) => {
                        new.rich = rich.then_some(at as u32);
                        Value::Text(text.clone())
                    }
                    None => Value::Empty,
                },
                (Some("inlineStr"), _) => match cell.child("is") {
                    Some(said) => {
                        if said.child("r").is_some() {
                            new.rich = Some(own.borrow_mut().add(Element { name: "si".into(), ..said.clone() }));
                        }
                        Value::Text(words(said).into())
                    }
                    None => Value::Empty,
                },
                (Some("str"), Some(said)) => Value::Text(said.into()),
                (Some("b"), Some(said)) => Value::Is(said.trim() == "1" || said.trim() == "true"),
                (Some("e"), Some(said)) => Value::Error(Wrong::of(said.trim()).unwrap_or(Wrong::Value)),
                (Some("d"), Some(said)) => numbers::read_date(said.split('T').next().unwrap_or_default()).map_or_else(|| Value::Text(said.as_str().into()), |date| Value::Number(numbers::from_date(date))),
                (_, Some(said)) => said.trim().parse().map_or(Value::Empty, Value::Number),
                (_, None) => Value::Empty,
            };
            if let Some(sum) = cell.child("f") {
                let text = sum.text();
                let kind = sum.attr("t").unwrap_or("normal");
                let mut own = Sum { raw: None, spread: None, mark: cell.attr("cm").map(Into::into), node: None, text: text.as_str().into() };
                match kind {
                    "dataTable" => own.raw = Some(sum.clone()),
                    // The first of several that are alike. The others are filled in later.
                    "shared" => own.raw = Some(sum.clone()),
                    kind => {
                        own.node = formula::read(&text);
                        own.spread = if kind == "array" { sum.attr("ref").and_then(read_area) } else { None };
                    }
                }
                new.sum = Some(Rc::new(own));
            }
            if !new.is_empty() || new.style != 0 {
                line.cells.insert(column, new);
            }
        }
        self.lines.insert(index, Rc::new(line));
    }

    /// Gives every box its own sum, where the file only said it once for many.
    fn unshare(&mut self) {
        let mut firsts: HashMap<String, (Rc<str>, u32, u32)> = HashMap::new();
        for (row, line) in &mut self.lines {
            if !line.cells.values().any(|cell| cell.sum.as_ref().is_some_and(|sum| sum.raw.is_some())) {
                continue;
            }
            for (column, cell) in &mut Rc::make_mut(line).cells {
                let Some(sum) = cell.sum.as_ref().filter(|sum| sum.raw.as_ref().is_some_and(|raw| raw.attr("t") == Some("shared"))) else { continue };
                let id = sum.raw.as_ref().and_then(|raw| raw.attr("si")).unwrap_or_default().to_owned();
                let text: Rc<str> = if sum.text.is_empty() {
                    let Some((text, from, left)) = firsts.get(&id) else {
                        cell.sum = None;
                        continue;
                    };
                    formula::copied(text, i64::from(*row) - i64::from(*from), i64::from(*column) - i64::from(*left)).into()
                } else {
                    firsts.insert(id, (sum.text.clone(), *row, *column));
                    sum.text.clone()
                };
                cell.sum = Some(Rc::new(Sum::new(&text)));
            }
        }
    }

    pub fn cell(&self, row: u32, column: u32) -> Option<&Cell> {
        self.lines.get(&row)?.cells.get(&column)
    }

    pub fn value(&self, row: u32, column: u32) -> Value {
        self.cell(row, column).map(|cell| cell.value.clone()).unwrap_or_default()
    }

    pub fn column(&self, column: u32) -> Option<&Columns> {
        self.columns.iter().find(|run| (run.from..=run.to).contains(&column))
    }

    /// How it looks, from the box itself, its row or its column.
    pub fn style(&self, row: u32, column: u32) -> u32 {
        let line = self.lines.get(&row);
        line.and_then(|line| line.cells.get(&column).map(|cell| cell.style).or(line.style)).or_else(|| self.column(column)?.style).unwrap_or(0)
    }

    pub fn line_mut(&mut self, row: u32) -> &mut Line {
        Rc::make_mut(self.lines.entry(row).or_default())
    }

    /// The box, made if there is none.
    pub fn cell_mut(&mut self, row: u32, column: u32) -> &mut Cell {
        let style = self.style(row, column);
        self.line_mut(row).cells.entry(column).or_insert_with(|| Cell { style, ..Cell::default() })
    }

    /// Changes one column, which may have been the same as those beside it.
    pub fn change_column(&mut self, column: u32, change: impl FnOnce(&mut Columns)) {
        let at = self.columns.iter().position(|run| run.to >= column).unwrap_or(self.columns.len());
        let mut new = match self.columns.get(at).filter(|run| run.from <= column).cloned() {
            Some(run) => {
                let (mut before, mut after) = (run.clone(), run.clone());
                before.to = column.wrapping_sub(1);
                after.from = column + 1;
                let kept = [(run.from < column).then_some(before), Some(Columns { from: column, to: column, ..run.clone() }), (run.to > column).then_some(after)];
                let own = at + usize::from(run.from < column);
                self.columns.splice(at..=at, kept.into_iter().flatten());
                self.columns.remove(own)
            }
            None => Columns { from: column, to: column, width: None, hidden: false, style: None, other: Vec::new() },
        };
        change(&mut new);
        let at = self.columns.iter().position(|run| run.from > column).unwrap_or(self.columns.len());
        self.columns.insert(at, new);
    }

    /// How many rows and columns have something in them.
    pub fn used(&self) -> (u32, u32) {
        let rows = self.lines.iter().rev().find(|(_, line)| line.cells.values().any(|cell| !cell.is_empty())).map_or(0, |(row, _)| row + 1);
        let columns = self.lines.values().filter_map(|line| line.cells.iter().rev().find(|(_, cell)| !cell.is_empty()).map(|(column, _)| column + 1)).max().unwrap_or(0);
        (rows, columns)
    }

    pub fn merge_at(&self, row: u32, column: u32) -> Option<[u32; 4]> {
        self.merges.iter().copied().find(|[top, left, bottom, right]| (*top..=*bottom).contains(&row) && (*left..=*right).contains(&column))
    }

    /// Its tables: the name, the area, the names of the columns, and how many
    /// rows are headings and totals.
    fn tables(&self) -> impl Iterator<Item = (&str, [u32; 4], Vec<String>, u32, u32)> {
        self.others.iter().filter(|(_, root)| root.name == "table").filter_map(|(_, table)| {
            let count = |name: &str, usual: u32| table.number(name).map_or(usual, |count| count as u32);
            let columns = table.child("tableColumns")?.all("tableColumn").map(|column| column.attr("name").unwrap_or_default().replace("_x000a_", "\n")).collect();
            Some((table.attr("displayName").or(table.attr("name"))?, read_area(table.attr("ref")?)?, columns, count("headerRowCount", 1), count("totalsRowCount", 0)))
        })
    }

    /// What the style of a table gives to a box in it.
    pub fn table_touch(&self, row: u32, column: u32, theme: &Theme) -> Option<Touch> {
        self.others.iter().filter(|(_, root)| root.name == "table").find_map(|(_, table)| {
            let [top, left, bottom, right] = read_area(table.attr("ref")?)?;
            if !(top..=bottom).contains(&row) || !(left..=right).contains(&column) {
                return None;
            }
            let style = table.child("tableStyleInfo")?;
            let name = style.attr("name")?.strip_prefix("TableStyle")?;
            let number: usize = name.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().ok()?;
            let main = match (number + 6) % 7 {
                0 => theme.named("dk1"),
                accent => theme.named(&format!("accent{accent}")),
            }?;
            let light = name.starts_with("Light");
            let heads = table.number("headerRowCount").unwrap_or(1.0) as u32;
            if row < top + heads {
                return Some(if light { Touch { bold: Some(true), ..Touch::default() } } else { Touch { colour: Some(crate::canvas::WHITE), bold: Some(true), fill: Some(main) } });
            }
            if row + table.number("totalsRowCount").unwrap_or(0.0) as u32 > bottom {
                return Some(Touch { bold: Some(true), ..Touch::default() });
            }
            let striped = is_on(style, "showRowStripes") && (row - top - heads).is_multiple_of(2);
            striped.then(|| Touch { fill: Some(crate::colours::mixed(crate::canvas::WHITE, main, 0.2)), ..Touch::default() })
        })
    }

    fn write(&self, strings: &mut Strings) -> Option<Vec<u8>> {
        let mut root = self.root.as_ref().clone();
        const ORDER: [&str; 38] = [
            "sheetPr", "dimension", "sheetViews", "sheetFormatPr", "cols", "sheetData", "sheetCalcPr", "sheetProtection", "protectedRanges", "scenarios", "autoFilter", "sortState", "dataConsolidate", "customSheetViews", "mergeCells", "phoneticPr", "conditionalFormatting", "dataValidations", "hyperlinks",
            "printOptions", "pageMargins", "pageSetup", "headerFooter", "rowBreaks", "colBreaks", "customProperties", "cellWatches", "ignoredErrors", "smartTags", "drawing", "legacyDrawing", "legacyDrawingHF", "drawingHF", "picture", "oleObjects", "controls", "webPublishItems", "tableParts",
        ];
        root.remove("dimension");
        root.remove("cols");
        root.remove("mergeCells");
        let columns: Vec<Element> = self
            .columns
            .iter()
            .map(|run| {
                let mut column = Element::with("col", &[("min", &(run.from + 1).to_string()), ("max", &(run.to + 1).to_string())]);
                column.set("width", run.width.unwrap_or(self.usual_width).to_string());
                if let Some(style) = run.style {
                    column.set("style", style.to_string());
                }
                if run.hidden {
                    column.set("hidden", "1");
                }
                column.attrs.extend(run.other.iter().cloned());
                column
            })
            .collect();
        if !columns.is_empty() {
            root.put(Element::new("cols").holding(columns), &ORDER);
        }
        if !self.merges.is_empty() {
            let merges = self.merges.iter().map(|merge| Element::with("mergeCell", &[("ref", &area_name(*merge))]));
            root.put(Element::with("mergeCells", &[("count", &self.merges.len().to_string())]).holding(merges), &ORDER);
        }
        let mut rows = String::new();
        for (row, line) in &self.lines {
            let mut element = Element::with("row", &[("r", &(row + 1).to_string())]);
            if let Some(style) = line.style {
                element.set("s", style.to_string());
                element.set("customFormat", "1");
            }
            if let Some(height) = line.height {
                element.set("ht", height.to_string());
            }
            for (name, on) in [("customHeight", line.fixed), ("hidden", line.hidden)] {
                if on {
                    element.set(name, "1");
                }
            }
            element.attrs.extend(line.other.iter().cloned());
            element.kids = line.cells.iter().filter(|(_, cell)| !cell.is_empty() || cell.style != 0 || line.style.is_some()).map(|(column, cell)| Node::Element(cell.write(*row, *column, strings))).collect();
            if element.attrs.len() > 1 || !element.kids.is_empty() {
                element.write_to(&mut rows);
            }
        }
        let text = String::from_utf8(root.write()).ok()?;
        text.contains(ROWS).then(|| text.replacen(ROWS, &rows, 1).into_bytes())
    }
}

impl Cell {
    fn write(&self, row: u32, column: u32, strings: &mut Strings) -> Element {
        let mut element = Element::with("c", &[("r", &spot_name(row, column))]);
        if self.style != 0 {
            element.set("s", self.style.to_string());
        }
        let said = match &self.value {
            Value::Empty => None,
            Value::Number(number) => Some(number.to_string()),
            Value::Text(text) if self.sum.is_some() => {
                element.set("t", "str");
                Some(text.to_string())
            }
            Value::Text(text) => {
                element.set("t", "s");
                Some(self.rich.unwrap_or_else(|| strings.place(text)).to_string())
            }
            Value::Is(is) => {
                element.set("t", "b");
                Some(u8::from(*is).to_string())
            }
            Value::Error(wrong) => {
                element.set("t", "e");
                Some(if *wrong == Wrong::Circle { Wrong::Place } else { *wrong }.name().into())
            }
        };
        if let Some(sum) = &self.sum {
            if let Some(mark) = &sum.mark {
                element.set("cm", mark.as_ref());
            }
            element.push(match (&sum.raw, sum.spread) {
                (Some(raw), _) => raw.clone(),
                (None, Some(spread)) => Element::with("f", &[("t", "array"), ("ref", &area_name(spread))]).saying(&sum.text),
                _ => Element::new("f").saying(&sum.text),
            });
        }
        if let Some(said) = said {
            element.push(Element::new("v").saying(&said));
        }
        element
    }
}

impl Strings {
    fn add(&mut self, element: Element) -> u32 {
        self.root.push(element);
        self.changed = true;
        self.count += 1;
        self.count - 1
    }

    fn place(&mut self, text: &Rc<str>) -> u32 {
        if let Some(place) = self.places.get(text) {
            return *place;
        }
        let mut said = Element::new("t").saying(text);
        if text.starts_with(char::is_whitespace) || text.ends_with(char::is_whitespace) || text.contains('\n') {
            said.set("xml:space", "preserve");
        }
        let place = self.add(Element::new("si").holding([said]));
        self.places.insert(text.clone(), place);
        place
    }
}

impl Styles {
    fn read(part: String, root: Element, theme: &Theme) -> Self {
        let list = |name: &str| root.child(name).map(|list| list.elements().collect::<Vec<_>>()).unwrap_or_default();
        let fonts: Vec<Look> = list("fonts").into_iter().map(|font| look(font, theme)).collect();
        let fills: Vec<Option<Colour>> = list("fills").into_iter().map(|fill| filled(fill, theme, false)).collect();
        let edges: Vec<[Option<Edge>; 4]> = list("borders").into_iter().map(|border| ["top", "bottom", "left", "right"].map(|name| edge(border.child(name)?, theme))).collect();
        let formats: HashMap<u32, Rc<str>> = list("numFmts").into_iter().filter_map(|format| Some((format.number("numFmtId")? as u32, format.attr("formatCode")?.into()))).collect();
        let all = list("cellXfs")
            .into_iter()
            .map(|xf| {
                let id = |name: &str| xf.number(name).unwrap_or(0.0) as usize;
                let place = xf.child("alignment");
                let said = |name: &str| place.and_then(|place| place.attr(name));
                Rc::new(Style {
                    look: fonts.get(id("fontId")).cloned().unwrap_or_default(),
                    fill: fills.get(id("fillId")).copied().flatten(),
                    edges: edges.get(id("borderId")).cloned().unwrap_or_default(),
                    format: formats.get(&(id("numFmtId") as u32)).cloned().unwrap_or_else(|| numbers::known(id("numFmtId") as u32).into()),
                    align: match said("horizontal") {
                        Some("left" | "fill" | "justify" | "distributed") => Some(Align::Left),
                        Some("center" | "centerContinuous") => Some(Align::Middle),
                        Some("right") => Some(Align::Right),
                        _ => None,
                    },
                    down: match said("vertical") {
                        Some("top") => Align::Left,
                        Some("center" | "justify" | "distributed") => Align::Middle,
                        _ => Align::Right,
                    },
                    wrap: place.is_some_and(|place| is_on(place, "wrapText")) || said("horizontal") == Some("justify"),
                    indent: place.and_then(|place| place.number("indent")).unwrap_or(0.0) * 7.0,
                    turn: match place.and_then(|place| place.number("textRotation")) {
                        Some(turn) if turn <= 90.0 => -turn,
                        Some(turn) if turn <= 180.0 => turn - 90.0,
                        _ => 0.0,
                    },
                })
            })
            .collect();
        let touches = list("dxfs")
            .into_iter()
            .map(|touch| Touch {
                colour: touch.at("font/color").and_then(|colour| theme.of_sheet(colour)),
                bold: touch.child("font").filter(|font| font.child("b").is_some()).map(|font| flag(font, "b")),
                fill: touch.child("fill").and_then(|fill| filled(fill, theme, true)),
            })
            .collect();
        Self { part, root, all, touches, made: HashMap::new(), changed: false }
    }

    pub fn get(&self, style: u32) -> Rc<Style> {
        self.all.get(style as usize).or(self.all.first()).cloned().unwrap_or_else(|| Rc::new(Style { look: Look::default(), fill: None, edges: Default::default(), format: "General".into(), align: None, down: Align::Right, wrap: false, indent: 0.0, turn: 0.0 }))
    }

    /// Puts something in one of the lists, unless the same is in it already.
    fn listed(&mut self, list: &str, new: Element) -> usize {
        const ORDER: [&str; 10] = ["numFmts", "fonts", "fills", "borders", "cellStyleXfs", "cellXfs", "cellStyles", "dxfs", "tableStyles", "colors"];
        let list = self.root.need(list, &ORDER);
        if let Some(at) = list.elements().position(|other| *other == new) {
            return at;
        }
        list.push(new);
        let count = list.elements().count();
        list.set("count", count.to_string());
        count - 1
    }

    /// The number of a look that is like this one but for one thing.
    pub fn with(&mut self, style: u32, change: &Restyle) -> u32 {
        let style = if (style as usize) < self.all.len() { style } else { 0 };
        let key = (style, format!("{change:?}"));
        if let Some(made) = self.made.get(&key) {
            return *made;
        }
        let Some(mut xf) = self.root.child("cellXfs").and_then(|list| list.elements().nth(style as usize)).cloned() else { return style };
        let mut new = self.get(style).as_ref().clone();
        const FONT: [&str; 15] = ["b", "i", "strike", "condense", "extend", "outline", "shadow", "u", "vertAlign", "sz", "color", "name", "family", "charset", "scheme"];
        let at = |xf: &Element, name: &str| xf.number(name).unwrap_or(0.0) as usize;
        match change {
            Restyle::Format(format) => {
                new.format = format.as_str().into();
                let known = (0..50).find(|id| numbers::known(*id) == format && *id != 0).or_else(|| (format == "General").then_some(0));
                let own = self.root.child("numFmts").and_then(|list| list.all("numFmt").find(|other| other.attr("formatCode") == Some(format))).and_then(|other| other.number("numFmtId")).map(|id| id as u32);
                let id = own.or(known).unwrap_or_else(|| {
                    let last = self.root.child("numFmts").map_or(163, |list| list.all("numFmt").filter_map(|other| other.number("numFmtId")).fold(163.0, f64::max) as u32);
                    self.listed("numFmts", Element::with("numFmt", &[("numFmtId", &(last + 1).to_string()), ("formatCode", format)]));
                    last + 1
                });
                xf.set("numFmtId", id.to_string());
                xf.set("applyNumberFormat", "1");
            }
            Restyle::Behind(fill) => {
                new.fill = *fill;
                let pattern = match fill {
                    Some(colour) => Element::with("patternFill", &[("patternType", "solid")]).holding([Element::with("fgColor", &[("rgb", &format!("FF{}", colour_name(*colour)))]), Element::with("bgColor", &[("indexed", "64")])]),
                    None => Element::with("patternFill", &[("patternType", "none")]),
                };
                let id = self.listed("fills", Element::new("fill").holding([pattern]));
                xf.set("fillId", id.to_string());
                xf.set("applyFill", "1");
            }
            Restyle::Align(align) => {
                new.align = Some(*align);
                let place = xf.need("alignment", &["alignment", "protection"]);
                place.set("horizontal", match align {
                    Align::Middle => "center",
                    Align::Right => "right",
                    _ => "left",
                });
                xf.set("applyAlignment", "1");
            }
            Restyle::Wrap(on) => {
                new.wrap = *on;
                xf.need("alignment", &["alignment", "protection"]).set("wrapText", if *on { "1" } else { "0" });
                xf.set("applyAlignment", "1");
            }
            change => {
                let mut font = self.root.child("fonts").and_then(|list| list.elements().nth(at(&xf, "fontId"))).cloned().unwrap_or_else(|| Element::new("font"));
                let mut on = |name: &str, on: bool| {
                    font.remove(name);
                    if on {
                        font.put(Element::new(name), &FONT);
                    }
                };
                match change {
                    Restyle::Bold(is) => {
                        new.look.bold = *is;
                        on("b", *is);
                    }
                    Restyle::Italic(is) => {
                        new.look.italic = *is;
                        on("i", *is);
                    }
                    Restyle::Underline(is) => {
                        new.look.underline = *is;
                        on("u", *is);
                    }
                    Restyle::Size(size) => {
                        new.look.size = *size;
                        font.put(Element::with("sz", &[("val", &size.to_string())]), &FONT);
                    }
                    Restyle::Font(name) => {
                        new.look.font = name.as_str().into();
                        font.put(Element::with("name", &[("val", name)]), &FONT);
                        font.remove("scheme");
                    }
                    Restyle::Colour(colour) => {
                        new.look.colour = *colour;
                        font.put(Element::with("color", &[("rgb", &format!("FF{}", colour_name(*colour)))]), &FONT);
                    }
                    _ => {}
                }
                let id = self.listed("fonts", font);
                xf.set("fontId", id.to_string());
                xf.set("applyFont", "1");
            }
        }
        let place = self.listed("cellXfs", xf);
        if place == self.all.len() {
            self.all.push(Rc::new(new));
        }
        self.changed = true;
        self.made.insert(key, place as u32);
        place as u32
    }
}

fn look(font: &Element, theme: &Theme) -> Look {
    let said = |name: &str| font.child(name).and_then(|child| child.attr("val"));
    Look {
        font: said("name").unwrap_or("Calibri").into(),
        size: font.child("sz").and_then(|size| size.number("val")).unwrap_or(11.0).clamp(1.0, 409.0),
        bold: flag(font, "b"),
        italic: flag(font, "i"),
        underline: flag(font, "u"),
        strike: flag(font, "strike"),
        colour: font.child("color").and_then(|colour| theme.of_sheet(colour)).unwrap_or(BLACK),
        raised: match said("vertAlign") {
            Some("superscript") => 1,
            Some("subscript") => -1,
            _ => 0,
        },
        ..Look::default()
    }
}

/// Rules have their colour the other way round.
fn filled(fill: &Element, theme: &Theme, rule: bool) -> Option<Colour> {
    if let Some(blend) = fill.child("gradientFill") {
        return blend.find("color").and_then(|colour| theme.of_sheet(colour));
    }
    let pattern = fill.child("patternFill")?;
    let (front, back) = (pattern.child("fgColor").and_then(|colour| theme.of_sheet(colour)), pattern.child("bgColor").and_then(|colour| theme.of_sheet(colour)));
    match pattern.attr("patternType") {
        None | Some("solid") if rule => back.or(front),
        None | Some("none") => None,
        Some("solid") => front,
        Some(_) => Some(crate::colours::mixed(back.unwrap_or(crate::canvas::WHITE), front.unwrap_or(BLACK), 0.25)),
    }
}

fn edge(border: &Element, theme: &Theme) -> Option<Edge> {
    let kind = border.attr("style").filter(|kind| *kind != "none")?;
    let width = match kind {
        "hair" => 0.4,
        "medium" | "mediumDashed" | "mediumDashDot" | "mediumDashDotDot" | "slantDashDot" => 1.5,
        "thick" | "double" => 2.25,
        _ => 0.75,
    };
    Some(Edge { width, colour: border.child("color").and_then(|colour| theme.of_sheet(colour)).unwrap_or(BLACK), dash: kind.to_lowercase().contains("dash") || kind == "dotted" })
}

impl Book {
    pub fn read(pack: Pack) -> Result<Self, Trouble> {
        let main = pack.linked("", "officeDocument").filter(|name| pack.has(name)).or_else(|| pack.has("xl/workbook.xml").then(|| "xl/workbook.xml".to_owned())).ok_or(Trouble::Other)?;
        let root = pack.xml(&main).filter(|root| root.name == "workbook").ok_or(Trouble::Damaged)?;
        let links = pack.links(&main);
        let part = |kind: &str| links.iter().find(|link| link.kind == kind).map(|link| link.to.clone());
        let theme = Theme::read(part("theme").and_then(|name| pack.xml(&name)).as_ref());
        let styles = part("styles").and_then(|name| Some(Styles::read(name.clone(), pack.xml(&name)?, &theme))).unwrap_or_default();
        let mut strings = Strings { root: Element::with("sst", &[("xmlns", MAIN)]), ..Strings::default() };
        let mut said: Vec<(Rc<str>, bool)> = Vec::new();
        if let Some(name) = part("sharedStrings") {
            if let Some(root) = pack.xml(&name) {
                for (at, one) in root.all("si").enumerate() {
                    let text: Rc<str> = words(one).into();
                    let rich = one.child("r").is_some() || one.child("rPh").is_some();
                    if !rich {
                        strings.places.entry(text.clone()).or_insert(at as u32);
                    }
                    said.push((text, rich));
                }
                strings.root = root;
            }
            strings.part = Some(name);
        }
        strings.count = said.len() as u32;
        let strings = RefCell::new(strings);
        let mut sheets = Vec::new();
        for sheet in root.child("sheets").ok_or(Trouble::Damaged)?.all("sheet") {
            let Some(link) = sheet.attr("r:id").and_then(|id| links.iter().find(|link| link.id == id)) else { continue };
            let name = sheet.attr("name").unwrap_or("Sheet");
            if link.kind == "worksheet" {
                sheets.push(Rc::new(Sheet::read(name, sheet.clone(), &link.to, &pack, &said, &strings).ok_or(Trouble::Damaged)?));
            } else {
                // A whole sheet that is a chart, which is only kept.
                sheets.push(Rc::new(Sheet { raw: sheet.clone(), hidden: true, part: Some(link.to.as_str().into()), ..Sheet::empty(name) }));
            }
        }
        if !sheets.iter().any(|sheet| !sheet.hidden) {
            return Err(Trouble::Damaged);
        }
        let from_1904 = root.child("workbookPr").is_some_and(|about| is_on(about, "date1904"));
        Ok(Self { pack, main, root: Rc::new(root), came: sheets.clone(), sheets, styles, strings, theme, from_1904, names: RefCell::default() })
    }

    pub fn new() -> Self {
        let mut pack = Pack::default();
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
        let kind = "application/vnd.openxmlformats-officedocument.spreadsheetml";
        pack.put("[Content_Types].xml", format!(r#"{xml}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{kind}.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="{kind}.styles+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="{kind}.worksheet+xml"/></Types>"#).into_bytes());
        pack.put("_rels/.rels", format!(r#"{xml}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{LINKS}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#).into_bytes());
        pack.put("xl/workbook.xml", format!(r#"{xml}<workbook xmlns="{MAIN}" xmlns:r="{LINKS}"><bookViews><workbookView activeTab="0"/></bookViews><sheets><sheet name="Sheet 1" sheetId="1" r:id="rId1"/></sheets></workbook>"#).into_bytes());
        pack.put("xl/_rels/workbook.xml.rels", format!(r#"{xml}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{LINKS}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{LINKS}/styles" Target="styles.xml"/></Relationships>"#).into_bytes());
        pack.put("xl/styles.xml", format!(r#"{xml}<styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="12"/><color rgb="FF000000"/><name val="Arial"/><family val="2"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#).into_bytes());
        let mut sheet = Sheet::empty("Sheet 1");
        sheet.usual_height = 18.0;
        pack.put("xl/worksheets/sheet1.xml", sheet.write(&mut Strings::default()).unwrap_or_default());
        Self::read(pack).unwrap_or_else(|_| unreachable!("our own sheet can be read"))
    }

    /// Puts another sheet after this one.
    pub fn add_sheet(&mut self, name: &str, after: usize) {
        let mut sheet = Sheet::empty(name);
        sheet.usual_height = 18.0;
        let id = self.sheets.iter().chain(&self.came).filter_map(|sheet| sheet.raw.number("sheetId")).fold(0.0, f64::max) + 1.0;
        sheet.raw.set("sheetId", id.to_string());
        let at = (after + 1).min(self.sheets.len());
        self.sheets.insert(at, Rc::new(sheet));
        self.renumber(&|place| Some(if place >= at { place + 1 } else { place }));
    }

    pub fn take_sheet(&mut self, at: usize) {
        let gone = self.sheets.remove(at);
        self.each_sum(&mut |text, _| formula::renamed(text, &gone.name, None));
        self.renumber(&|place| if place == at { None } else { Some(if place > at { place - 1 } else { place }) });
    }

    pub fn name_sheet(&mut self, at: usize, name: &str) {
        let old = self.sheets[at].name.clone();
        Rc::make_mut(&mut self.sheets[at]).name = name.into();
        self.each_sum(&mut |text, _| formula::renamed(text, &old, Some(name)));
    }

    /// Names that belong to one sheet count which it is.
    fn renumber(&mut self, to: &dyn Fn(usize) -> Option<usize>) {
        self.names.borrow_mut().clear();
        let root = Rc::make_mut(&mut self.root);
        if let Some(names) = root.child_mut("definedNames") {
            names.kids.retain_mut(|kid| {
                let Node::Element(name) = kid else { return true };
                match name.number("localSheetId").map(|at| to(at as usize)) {
                    None => true,
                    Some(None) => false,
                    Some(Some(at)) => {
                        name.set("localSheetId", at.to_string());
                        true
                    }
                }
            });
        }
        root.remove("calcPr");
    }

    /// Changes every sum there is, wherever it is written. The second is the sheet
    /// that it is on, if it is on one.
    fn each_sum(&mut self, change: &mut dyn FnMut(&str, Option<&str>) -> Option<String>) {
        for sheet in &mut self.sheets {
            let name = sheet.name.clone();
            let mut found = Vec::new();
            for (row, line) in &sheet.lines {
                for (column, cell) in &line.cells {
                    if let Some(sum) = &cell.sum
                        && let Some(new) = change(&sum.text, Some(&name))
                    {
                        found.push((*row, *column, Rc::new(sum.saying(&new))));
                    }
                }
            }
            for (row, column, sum) in found {
                if let Some(cell) = Rc::make_mut(sheet).line_mut(row).cells.get_mut(&column) {
                    cell.sum = Some(sum);
                }
            }
            // Rules, choices and charts.
            const SAYS: [&str; 6] = ["formula", "formula1", "formula2", "c:f", "calculatedColumnFormula", "totalsRowFormula"];
            let mut roots = vec![sheet.root.clone()];
            roots.extend(sheet.others.iter().map(|(_, root)| root.clone()));
            for (at, root) in roots.into_iter().enumerate() {
                let mut any = false;
                root.each(&mut |element| any |= SAYS.contains(&element.name.as_str()) && change(&element.text(), Some(&name)).is_some());
                if !any {
                    continue;
                }
                let mut new = root.as_ref().clone();
                each_mut(&mut new, &mut |element| {
                    if SAYS.contains(&element.name.as_str())
                        && let Some(text) = change(&element.text(), Some(&name))
                    {
                        element.kids = vec![Node::Text(text)];
                    }
                });
                let sheet = Rc::make_mut(sheet);
                if at == 0 { sheet.root = Rc::new(new) } else { sheet.others[at - 1].1 = Rc::new(new) }
            }
        }
        self.names.borrow_mut().clear();
        if self.root.child("definedNames").is_some_and(|names| names.elements().any(|name| change(&name.text(), None).is_some()))
            && let Some(names) = Rc::make_mut(&mut self.root).child_mut("definedNames")
        {
            for name in names.elements_mut() {
                if let Some(text) = change(&name.text(), None) {
                    name.kids = vec![Node::Text(text)];
                }
            }
        }
    }

    /// Puts rows or columns in, or takes them out, and moves all that is after.
    /// Says why when it can't be done.
    pub fn shift(&mut self, at: usize, shift: Shift) -> Result<(), &'static str> {
        let whole = |[top, left, bottom, right]: [u32; 4]| if shift.rows { (top, bottom) } else { (left, right) };
        let last = |sheet: &Sheet| if shift.rows { sheet.used().0 } else { sheet.used().1 };
        if shift.by > 0 && i64::from(last(&self.sheets[at])) + shift.by > i64::from(if shift.rows { MOST_ROWS } else { MOST_COLUMNS }) {
            return Err("There is no more room on this sheet.");
        }
        let to = i64::from(shift.at) - shift.by.min(0);
        for (_, [top, left, bottom, right], _, heads, _) in self.sheets[at].tables() {
            // The names of the columns of a table can't be taken away without it.
            let (from, end) = whole([top, left, bottom, right]);
            let all = i64::from(from) >= i64::from(shift.at) && i64::from(end) < to;
            if shift.rows && shift.by < 0 && !all && heads > 0 && top >= shift.at && i64::from(top) < to {
                return Err("This row has the names of the columns, so it has to stay.");
            }
        }
        for cell in self.sheets[at].lines.values().flat_map(|line| line.cells.values()) {
            if let Some(spread) = cell.sum.as_ref().and_then(|sum| sum.spread) {
                let (from, end) = whole(spread);
                if from < end && shift.at > from && shift.at <= end {
                    return Err("One sum fills several of these boxes, so I can't change them.");
                }
            }
        }
        let name = self.sheets[at].name.clone();
        let sheet = Rc::make_mut(&mut self.sheets[at]);
        if shift.rows {
            // A new row looks like the one above it.
            let like = shift.at.checked_sub(1).and_then(|above| sheet.lines.get(&above)).cloned();
            sheet.lines = std::mem::take(&mut sheet.lines).into_iter().filter_map(|(row, line)| Some((shift.one(row)?, line))).collect();
            if let Some(like) = like.filter(|_| shift.by > 0) {
                let cells: BTreeMap<u32, Cell> = like.cells.iter().filter(|(_, cell)| cell.style != 0).map(|(column, cell)| (*column, Cell { style: cell.style, ..Cell::default() })).collect();
                for row in 0..shift.by as u32 {
                    sheet.lines.insert(shift.at + row, Rc::new(Line { cells: cells.clone(), height: like.height, fixed: like.fixed, style: like.style, ..Line::default() }));
                }
            }
        } else {
            for line in sheet.lines.values_mut() {
                let like = shift.at.checked_sub(1).and_then(|before| line.cells.get(&before)).map_or(0, |cell| cell.style);
                if line.cells.keys().next_back().is_none_or(|last| *last < shift.at) && like == 0 {
                    continue;
                }
                let line = Rc::make_mut(line);
                line.cells = std::mem::take(&mut line.cells).into_iter().filter_map(|(column, cell)| Some((shift.one(column)?, cell))).collect();
                if like != 0 {
                    for column in 0..shift.by.max(0) as u32 {
                        line.cells.insert(shift.at + column, Cell { style: like, ..Cell::default() });
                    }
                }
            }
            let mut columns = Vec::new();
            for run in std::mem::take(&mut sheet.columns) {
                if let Some((from, to)) = shift.both(run.from, run.to) {
                    columns.push(Columns { from, to, ..run });
                }
            }
            sheet.columns = columns;
        }
        sheet.merges = sheet.merges.iter().filter_map(|merge| shift.area(*merge)).filter(|merge| (merge[0], merge[1]) != (merge[2], merge[3])).collect();
        for line in sheet.lines.values_mut() {
            if line.cells.values().any(|cell| cell.sum.as_ref().is_some_and(|sum| sum.spread.is_some())) {
                for cell in Rc::make_mut(line).cells.values_mut() {
                    if let Some(sum) = &mut cell.sum
                        && let Some(spread) = sum.spread
                    {
                        Rc::make_mut(sum).spread = shift.area(spread);
                    }
                }
            }
        }
        // Everything that says where it is.
        let mut root = sheet.root.as_ref().clone();
        shift_places(&mut root, shift);
        sheet.root = Rc::new(root);
        let mut gone = Vec::new();
        for (index, (part, other)) in sheet.others.iter_mut().enumerate() {
            let mut new = other.as_ref().clone();
            match new.name.as_str() {
                "table" => {
                    let Some(area) = new.attr("ref").and_then(read_area) else { continue };
                    let Some(moved) = shift.area(area) else {
                        gone.push((index, part.clone()));
                        continue;
                    };
                    if !shift.rows {
                        shift_table_columns(&mut new, area, shift, &mut sheet.lines);
                    }
                    shift_places(&mut new, shift);
                    new.set("ref", area_name(moved));
                }
                "comments" | "ThreadedComments" => shift_places(&mut new, shift),
                name if name.ends_with(":wsDr") => {
                    let (which, offset) = if shift.rows { ("xdr:row", "xdr:rowOff") } else { ("xdr:col", "xdr:colOff") };
                    each_mut(&mut new, &mut |element| {
                        if let Some(place) = element.child(which).and_then(|place| place.text().trim().parse::<u32>().ok()) {
                            let to = shift.one(place).unwrap_or_else(|| {
                                if let Some(offset) = element.child_mut(offset) {
                                    offset.kids = vec![Node::Text("0".into())];
                                }
                                shift.at
                            });
                            if let Some(place) = element.child_mut(which) {
                                place.kids = vec![Node::Text(to.to_string())];
                            }
                        }
                    });
                }
                "xml" => {
                    let which = if shift.rows { "x:Row" } else { "x:Column" };
                    each_mut(&mut new, &mut |element| {
                        if element.name == which
                            && let Some(to) = element.text().trim().parse().ok().and_then(|place| shift.one(place))
                        {
                            element.kids = vec![Node::Text(to.to_string())];
                        }
                    });
                }
                _ => continue,
            }
            if new != **other {
                *other = Rc::new(new);
            }
        }
        for (index, part) in gone.into_iter().rev() {
            sheet.others.remove(index);
            let link = sheet.part.as_ref().and_then(|own| self.pack.links(own).into_iter().find(|link| *link.to == *part));
            if let (Some(link), Some(tables)) = (link, Rc::make_mut(&mut sheet.root).child_mut("tableParts")) {
                tables.kids.retain(|kid| !matches!(kid, Node::Element(table) if table.attr("r:id") == Some(&link.id)));
                let count = tables.elements().count();
                tables.set("count", count.to_string());
            }
        }
        if sheet.root.child("tableParts").is_some_and(|tables| tables.kids.is_empty()) {
            Rc::make_mut(&mut sheet.root).remove("tableParts");
        }
        self.each_sum(&mut |text, own| formula::shifted(text, shift, &name, own == Some(&name)));
        Ok(())
    }

    /// The file, ready to be written.
    pub fn bytes(&self, shown: usize) -> Option<Vec<u8>> {
        let mut pack = self.pack.clone();
        let mut strings = self.strings.borrow_mut();
        let mut root = self.root.as_ref().clone();
        let mut list = Element::new("sheets");
        for sheet in &self.sheets {
            let mut raw = sheet.raw.clone();
            raw.set("name", sheet.name.as_ref());
            let same = self.came.iter().any(|came| Rc::ptr_eq(came, sheet));
            let part = match &sheet.part {
                Some(part) => part.to_string(),
                None => {
                    let part = pack.unused("xl/worksheets/sheet", "xml");
                    pack.put(&part, Vec::new());
                    pack.kind(&part, "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml");
                    raw.set("r:id", pack.link(&self.main, "worksheet", &part, false));
                    part
                }
            };
            list.push(raw);
            if same {
                continue;
            }
            pack.put(&part, sheet.write(&mut strings)?);
            let came = self.came.iter().find(|came| came.part == sheet.part);
            for (part, other) in &sheet.others {
                if !came.is_some_and(|came| came.others.iter().any(|(_, old)| Rc::ptr_eq(old, other))) {
                    pack.put(part, other.write());
                }
            }
            for (part, _) in came.iter().flat_map(|came| &came.others).filter(|(part, other)| other.name == "table" && !sheet.others.iter().any(|(own, _)| own == part)) {
                pack.drop_part(part);
                for link in pack.links(sheet.part.as_deref().unwrap_or_default()).into_iter().filter(|link| *link.to == **part) {
                    pack.unlink(sheet.part.as_deref().unwrap_or_default(), &link.id);
                }
            }
        }
        for came in self.came.iter().filter(|came| !self.sheets.iter().any(|sheet| sheet.part == came.part)) {
            if let (Some(part), Some(id)) = (&came.part, came.raw.attr("r:id")) {
                pack.drop_part(part);
                pack.unlink(&self.main, id);
            }
        }
        *root.child_mut("sheets")? = list;
        if let Some(view) = root.at_mut("bookViews/workbookView") {
            view.set("activeTab", shown.to_string());
            view.unset("firstSheet");
        }
        pack.put(&self.main, root.write());
        if self.styles.changed {
            pack.put(&self.styles.part, self.styles.root.write());
        }
        if strings.changed {
            let part = match &strings.part {
                Some(part) => part.clone(),
                None => {
                    let part = "xl/sharedStrings.xml".to_owned();
                    pack.put(&part, Vec::new());
                    pack.kind(&part, "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml");
                    pack.link(&self.main, "sharedStrings", &part, false);
                    part
                }
            };
            let mut root = strings.root.clone();
            root.unset("count");
            root.unset("uniqueCount");
            pack.put(&part, root.write());
        }
        // The order of the sums has changed, and Excel works that out again by itself.
        for link in pack.links(&self.main).into_iter().filter(|link| link.kind == "calcChain") {
            pack.drop_part(&link.to);
            pack.unlink(&self.main, &link.id);
        }
        pack.bytes()
    }

    /// The sheet that was shown when it was saved.
    pub fn first_shown(&self) -> usize {
        let at = self.root.at("bookViews/workbookView").and_then(|view| view.number("activeTab")).unwrap_or(0.0) as usize;
        if self.sheets.get(at).is_some_and(|sheet| !sheet.hidden) { at } else { self.sheets.iter().position(|sheet| !sheet.hidden).unwrap_or(0) }
    }

    /// A picture that is on a sheet.
    pub fn picture(&self, drawing: &str, id: &str) -> Option<&[u8]> {
        let link = self.pack.links(drawing).into_iter().find(|link| link.id == id)?;
        self.pack.part(&link.to)
    }

    pub fn link(&self, sheet: usize, id: &str) -> Option<String> {
        self.pack.links(self.sheets[sheet].part.as_ref()?).into_iter().find(|link| link.id == id && link.outside).map(|link| link.to)
    }

    /// The part of the file that something in a drawing is in.
    pub fn linked(&self, part: &str, id: &str) -> Option<String> {
        self.pack.links(part).into_iter().find(|link| link.id == id).map(|link| link.to)
    }
}

fn each_mut(element: &mut Element, what: &mut dyn FnMut(&mut Element)) {
    what(element);
    element.elements_mut().for_each(|kid| each_mut(kid, what));
}

/// Moves every place that is said in `ref` and `sqref`. What is about boxes that
/// are gone goes too.
fn shift_places(root: &mut Element, shift: Shift) {
    root.kids.retain_mut(|kid| {
        let Node::Element(element) = kid else { return true };
        let mut stays = true;
        for (name, value) in &mut element.attrs {
            if !matches!(name.as_str(), "ref" | "sqref" | "activeCell" | "topLeftCell") {
                continue;
            }
            let moved: Vec<String> = value.split_whitespace().filter_map(|area| Some(area_said(area, shift.area(read_area(area)?)?))).collect();
            if !moved.is_empty() {
                *value = moved.join(" ");
            } else if matches!(name.as_str(), "activeCell" | "topLeftCell") || element.name == "selection" {
                *value = "A1".into();
            } else {
                stays = false;
            }
        }
        shift_places(element, shift);
        stays && !(element.kids.is_empty() && matches!(element.name.as_str(), "hyperlinks" | "dataValidations" | "mergeCells"))
    });
}

/// Whole columns stay whole columns.
fn area_said(old: &str, area: [u32; 4]) -> String {
    if old.contains(':') && !old.contains(|c: char| c.is_ascii_digit()) { format!("{}:{}", formula::column_name(area[1]), formula::column_name(area[3])) } else { area_name(area) }
}

/// A table has a name for each of its columns, and they have to be right.
fn shift_table_columns(table: &mut Element, area: [u32; 4], shift: Shift, lines: &mut BTreeMap<u32, Rc<Line>>) {
    let heads = table.number("headerRowCount").unwrap_or(1.0) > 0.0;
    let Some(columns) = table.child_mut("tableColumns") else { return };
    let [top, left, _, right] = area;
    if shift.by < 0 {
        let mut place = left;
        columns.kids.retain(|_| {
            place += 1;
            shift.one(place - 1).is_some()
        });
    } else if shift.at > left && shift.at <= right {
        let mut names: Vec<String> = columns.elements().filter_map(|column| column.attr("name")).map(str::to_lowercase).collect();
        let mut id = columns.elements().filter_map(|column| column.number("id")).fold(0.0, f64::max);
        for by in 0..shift.by as u32 {
            let name = (1..).map(|number| format!("Column {number}")).find(|name| !names.contains(&name.to_lowercase())).unwrap_or_default();
            names.push(name.to_lowercase());
            id += 1.0;
            columns.kids.insert((shift.at - left + by) as usize, Node::Element(Element::with("tableColumn", &[("id", &id.to_string()), ("name", &name)])));
            if heads && let Some(line) = lines.get_mut(&top) {
                Rc::make_mut(line).cells.entry(shift.at + by).or_default().value = Value::Text(name.into());
            }
        }
    }
    let count = columns.elements().count();
    columns.set("count", count.to_string());
}

impl Known for Book {
    fn value(&self, sheet: usize, row: u32, column: u32) -> Value {
        self.sheets[sheet].value(row, column)
    }

    fn sheet(&self, name: &str) -> Option<usize> {
        self.sheets.iter().position(|sheet| sheet.name.to_lowercase() == name.to_lowercase())
    }

    fn used(&self, sheet: usize) -> (u32, u32) {
        let sheet = &self.sheets[sheet];
        (sheet.lines.keys().next_back().map_or(0, |last| last + 1), sheet.lines.values().filter_map(|line| line.cells.keys().next_back()).max().map_or(0, |last| last + 1))
    }

    fn name(&self, name: &str, sheet: usize) -> Option<Rc<Said>> {
        let key = (name.to_lowercase(), sheet);
        if let Some(known) = self.names.borrow().get(&key) {
            return known.clone();
        }
        let mut found = None;
        for one in self.root.child("definedNames")?.elements().filter(|one| one.attr("name").is_some_and(|own| own.to_lowercase() == key.0)) {
            match one.number("localSheetId") {
                Some(at) if at as usize == sheet => {
                    found = Some(one);
                    break;
                }
                None => found = Some(one),
                _ => {}
            }
        }
        let node = found.and_then(|one| formula::read(&one.text())).map(Rc::new);
        self.names.borrow_mut().insert(key, node.clone());
        node
    }

    fn part(&self, table: &str, part: &str, here: (usize, u32, u32)) -> Option<Span> {
        self.sheets.iter().enumerate().find_map(|(sheet, own)| {
            own.tables().find_map(|(name, area, columns, heads, totals)| {
                let is_here = if table.is_empty() { sheet == here.0 && (area[0]..=area[2]).contains(&here.1) && (area[1]..=area[3]).contains(&here.2) } else { name.eq_ignore_ascii_case(table) };
                is_here.then(|| table_part(part, &columns, area, heads, totals, here.1))
            })?
            .map(|area| Span { sheet, area })
        })
    }

    fn from_1904(&self) -> bool {
        self.from_1904
    }

    fn has_sum(&self, sheet: usize, row: u32, column: u32) -> bool {
        self.sheets[sheet].cell(row, column).is_some_and(|cell| cell.sum.is_some())
    }
}
