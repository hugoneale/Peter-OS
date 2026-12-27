//! OpenDocument files, which LibreOffice and others write.

use super::plain::{self, BoxLook, Cell, Filled, Lines, Mark, OneSlide, Page, Paper, Part, Piece, Thing, What};
use crate::{
    canvas::{Area, Colour, WHITE},
    formula::Value,
    pack::{Pack, Trouble},
    text::{Align, Edge, LINE, Look, Shape, Spacing, Stop, Tab},
    xml::{Element, Node},
};
use std::collections::HashMap;

/// A length in points.
fn length(said: &str) -> Option<f64> {
    let said = said.trim();
    let end = said.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(said.len());
    let number: f64 = said[..end].parse().ok()?;
    Some(
        number
            * match &said[end..] {
                "cm" => 72.0 / 2.54,
                "mm" => 7.2 / 2.54,
                "in" | "inch" => 72.0,
                "pc" | "pica" => 12.0,
                "px" => 0.75,
                "pt" | "" => 1.0,
                _ => return None,
            },
    )
}

fn colour(said: &str) -> Option<Colour> {
    let said = said.trim().strip_prefix('#')?;
    let byte = |at: usize| u8::from_str_radix(said.get(at..at + 2)?, 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// Such as "0.5pt solid #000000".
fn edge(said: &str) -> Option<Edge> {
    let width = said.split_whitespace().find_map(length)?;
    if said.contains("none") || said.contains("hidden") || width <= 0.0 {
        return None;
    }
    Some(Edge { width: width.max(0.25), colour: said.split_whitespace().find_map(colour).unwrap_or_default(), dash: said.contains("dash") || said.contains("dotted") })
}

/// How a list looks on each level.
type Levels = HashMap<u8, (Mark, f64, f64)>;

struct Styles<'a> {
    named: HashMap<(&'a str, &'a str), &'a Element>,
    usual: HashMap<&'a str, &'a Element>,
    fonts: HashMap<&'a str, &'a str>,
    lists: HashMap<&'a str, Levels>,
    formats: HashMap<&'a str, &'a Element>,
    fills: HashMap<&'a str, &'a Element>,
    layouts: HashMap<&'a str, &'a Element>,
    masters: Vec<&'a Element>,
}

impl<'a> Styles<'a> {
    fn read(files: &[&'a Element]) -> Self {
        let mut own = Self { named: HashMap::new(), usual: HashMap::new(), fonts: HashMap::new(), lists: HashMap::new(), formats: HashMap::new(), fills: HashMap::new(), layouts: HashMap::new(), masters: Vec::new() };
        for file in files {
            for font in file.child("office:font-face-decls").into_iter().flat_map(Element::elements) {
                if let (Some(name), Some(family)) = (font.attr("style:name"), font.attr("svg:font-family")) {
                    own.fonts.insert(name, family);
                }
            }
            for group in file.elements().filter(|group| matches!(group.name.as_str(), "office:styles" | "office:automatic-styles" | "office:master-styles")) {
                for style in group.elements() {
                    let name = style.attr("style:name").or_else(|| style.attr("draw:name")).unwrap_or_default();
                    match style.name.as_str() {
                        "style:style" => {
                            own.named.insert((style.attr("style:family").unwrap_or_default(), name), style);
                        }
                        "style:default-style" => {
                            own.usual.insert(style.attr("style:family").unwrap_or_default(), style);
                        }
                        "text:list-style" => {
                            own.lists.insert(name, levels(style));
                        }
                        "style:page-layout" => {
                            own.layouts.insert(name, style);
                        }
                        "style:master-page" => own.masters.push(style),
                        "draw:fill-image" => {
                            own.fills.insert(name, style);
                        }
                        kind if kind.starts_with("number:") => {
                            own.formats.insert(name, style);
                        }
                        _ => {}
                    }
                }
            }
        }
        own
    }

    /// A style and all that it comes from, the first one first.
    fn line(&self, family: &str, name: Option<&str>) -> Vec<&'a Element> {
        let mut all = Vec::new();
        let mut next = name;
        while let Some(style) = next.and_then(|name| self.named.get(&(family, name))).filter(|_| all.len() < 30) {
            all.push(*style);
            next = style.attr("style:parent-style-name");
        }
        all.extend(self.usual.get(family).copied());
        all.reverse();
        all
    }

    fn look(&self, look: &mut Look, style: &Element) {
        let Some(about) = style.child("style:text-properties") else { return };
        for (name, value) in &about.attrs {
            match name.as_str() {
                "style:font-name" => look.font = self.fonts.get(value.as_str()).copied().unwrap_or(value).trim_matches(['\'', '"']).into(),
                "fo:font-family" => look.font = value.split(',').next().unwrap_or(value).trim_matches(['\'', '"', ' ']).into(),
                "fo:font-size" => {
                    if let Some(part) = value.strip_suffix('%').and_then(|part| part.parse::<f64>().ok()) {
                        look.size *= part / 100.0;
                    } else if let Some(size) = length(value) {
                        look.size = size.clamp(1.0, 1000.0);
                    }
                }
                "fo:font-weight" => look.bold = value == "bold" || value.parse::<u32>().is_ok_and(|weight| weight >= 600),
                "fo:font-style" => look.italic = value == "italic" || value == "oblique",
                "style:text-underline-style" => look.underline = value != "none",
                "style:text-line-through-style" => look.strike = value != "none",
                "fo:color" => look.colour = colour(value).unwrap_or(look.colour),
                "fo:background-color" => look.behind = colour(value),
                "style:text-position" => {
                    let part = value.split_whitespace().next().unwrap_or("0%");
                    look.raised = if part == "super" { 1 } else if part == "sub" || part.starts_with('-') { -1 } else { i8::from(!part.starts_with('0')) };
                }
                "fo:text-transform" => look.capitals = value == "uppercase",
                "fo:font-variant" => look.small_capitals = value == "small-caps",
                "text:display" => look.hidden = value == "none",
                _ => {}
            }
        }
    }

    fn shape(shape: &mut Shape, style: &Element) {
        if let Some(level) = style.number("style:default-outline-level") {
            shape.heading = level.clamp(0.0, 9.0) as u8;
        }
        let Some(about) = style.child("style:paragraph-properties") else { return };
        for (name, value) in &about.attrs {
            let points = || length(value).unwrap_or(0.0);
            match name.as_str() {
                "fo:margin" => (shape.left, shape.right, shape.before, shape.after) = (points(), points(), points(), points()),
                "fo:margin-left" => shape.left = points(),
                "fo:margin-right" => shape.right = points(),
                "fo:margin-top" => shape.before = points(),
                "fo:margin-bottom" => shape.after = points(),
                "fo:text-indent" => shape.first = points(),
                "fo:text-align" => {
                    shape.align = match value.as_str() {
                        "center" => Align::Middle,
                        "end" | "right" => Align::Right,
                        "justify" => Align::Both,
                        _ => Align::Left,
                    }
                }
                "fo:line-height" => {
                    if let Some(part) = value.strip_suffix('%').and_then(|part| part.parse::<f64>().ok()) {
                        shape.spacing = Spacing::Times((part / 100.0).clamp(0.2, 10.0));
                    } else if let Some(size) = length(value) {
                        shape.spacing = Spacing::Exactly(size);
                    }
                }
                "style:line-height-at-least" => shape.spacing = Spacing::AtLeast(points()),
                "fo:break-before" => shape.page_before = value == "page",
                "style:contextual-spacing" => shape.close = value == "true",
                "fo:keep-with-next" => shape.keep_next = value == "always",
                "fo:background-color" => shape.behind = colour(value),
                "fo:border" => shape.edges = std::array::from_fn(|_| edge(value)),
                "fo:border-top" => shape.edges[0] = edge(value),
                "fo:border-bottom" => shape.edges[1] = edge(value),
                "fo:border-left" => shape.edges[2] = edge(value),
                "fo:border-right" => shape.edges[3] = edge(value),
                _ => {}
            }
        }
        if let Some(tabs) = about.child("style:tab-stops") {
            shape.tabs = tabs.elements().filter_map(|tab| Some(Tab { at: length(tab.attr("style:position")?)?, stop: match tab.attr("style:type") { Some("center") => Stop::Middle, Some("right") => Stop::Right, _ => Stop::Left }, fill: tab.attr("style:leader-style").filter(|kind| *kind != "none").map(|_| '.') })).collect();
        }
    }
}

fn levels(style: &Element) -> Levels {
    let mut all = Levels::new();
    for level in style.elements() {
        let Some(own) = level.number("text:level") else { continue };
        let number = own.clamp(1.0, 9.0) as u8;
        let about = level.child("style:list-level-properties");
        let get = |name: &str| about.and_then(|about| about.attr(name).or_else(|| about.child("style:list-level-label-alignment")?.attr(name))).and_then(length);
        let (left, first) = match get("fo:margin-left") {
            Some(left) => (left, get("fo:text-indent").unwrap_or(0.0)),
            None => {
                let wide = get("text:min-label-width").unwrap_or(0.0);
                (get("text:space-before").unwrap_or(0.0) + wide, -wide)
            }
        };
        let mark = match level.attr("style:num-format") {
            _ if level.name.ends_with("bullet") => Mark { text: level.attr("text:bullet-char").map(|sign| sign.chars().map(crate::fonts::plain_symbol).collect()).unwrap_or_else(|| "•".into()), ..Mark::dot() },
            Some(kind) if !kind.is_empty() => Mark {
                text: format!("{}%{number}{}", level.attr("style:num-prefix").unwrap_or_default(), level.attr("style:num-suffix").unwrap_or_default()),
                kind: match kind {
                    "a" => "lowerLetter",
                    "A" => "upperLetter",
                    "i" => "lowerRoman",
                    "I" => "upperRoman",
                    _ => "decimal",
                },
                start: level.number("text:start-value").unwrap_or(1.0).max(0.0) as u32,
            },
            _ => continue,
        };
        all.insert(number - 1, (mark, left, first));
    }
    all
}

struct Reader<'a> {
    pack: &'a Pack,
    styles: Styles<'a>,
    /// Lists that have been begun: how many, and the last one of each style.
    lists: u32,
    last_lists: HashMap<String, u32>,
    notes: Vec<Part>,
}

/// The list that a paragraph is in.
#[derive(Clone, Copy)]
struct In<'b> {
    id: u32,
    level: u8,
    levels: Option<&'b Levels>,
    /// Only the first paragraph of an item has the dot.
    marked: bool,
}

/// What the paragraphs of a box come from, when it is not only their own style.
#[derive(Clone, Copy, Default)]
struct From<'b> {
    family: &'b str,
    name: Option<&'b str>,
}

impl<'a> Reader<'a> {
    fn base(&self, from: From, level: u8) -> (Look, Shape) {
        let mut look = Look::default();
        let mut shape = Shape::default();
        if let Some(name) = from.name {
            // The points of an outline have a style for each level.
            let deeper = |name: &str| name.strip_suffix("outline1").map(|start| format!("{start}outline{}", level + 1));
            let mut line = self.styles.line(from.family, Some(name));
            if level > 0 {
                let deep = line.iter().find_map(|style| deeper(style.attr("style:name")?)).map(|name| self.styles.line(from.family, Some(&name))).unwrap_or_default();
                let own = line.pop();
                line = deep.into_iter().chain(own).collect();
            }
            for style in line {
                self.styles.look(&mut look, style);
                Styles::shape(&mut shape, style);
            }
        }
        (look, shape)
    }

    fn para(&mut self, para: &'a Element, from: From, list: Option<In>) -> (Lines, Vec<Part>) {
        let (mut look, mut shape) = self.base(from, list.map_or(0, |list| list.level));
        let boxed = from.name.is_some();
        for (index, style) in self.styles.line("paragraph", para.attr("text:style-name")).into_iter().enumerate() {
            // What all paragraphs have is already in the style of the box.
            if boxed && index == 0 && style.name == "style:default-style" {
                continue;
            }
            self.styles.look(&mut look, style);
            Styles::shape(&mut shape, style);
        }
        shape.heading = if para.name == "text:h" { para.number("text:outline-level").unwrap_or(1.0).clamp(1.0, 9.0) as u8 } else { 0 };
        let mut lines = Lines { end: look.clone(), ..Lines::default() };
        if let Some(list) = list {
            let own = list.levels.and_then(|levels| levels.get(&list.level));
            if let Some((mark, left, first)) = own {
                // The list says how far in, unless the paragraph itself does.
                (shape.left, shape.first) = (*left, *first);
                if list.marked {
                    lines.mark = Some(mark.clone());
                    shape.list = Some((list.id, list.level));
                } else {
                    shape.first = 0.0;
                }
            }
        }
        lines.shape = shape;
        let mut after = Vec::new();
        self.words(para, &look, None, &mut lines, &mut after);
        (lines, after)
    }

    fn words(&mut self, inside: &'a Element, look: &Look, link: Option<&str>, lines: &mut Lines, after: &mut Vec<Part>) {
        for kid in &inside.kids {
            let element = match kid {
                Node::Text(text) => {
                    // Spaces and new lines in the file are one space, as on a web page.
                    let mut said = String::new();
                    for c in text.chars() {
                        let c = if c.is_ascii_whitespace() { ' ' } else { c };
                        if c != ' ' || !said.ends_with(' ') {
                            said.push(c);
                        }
                    }
                    lines.say(look, &said, link);
                    continue;
                }
                Node::Element(element) => element,
            };
            match element.name.as_str() {
                "text:s" => lines.say(look, &" ".repeat(element.number("text:c").unwrap_or(1.0).clamp(1.0, 1000.0) as usize), link),
                "text:tab" => lines.say(look, "\t", link),
                "text:line-break" => lines.say(look, &LINE.to_string(), link),
                "text:span" => {
                    let mut own = look.clone();
                    for style in self.styles.line("text", element.attr("text:style-name")).into_iter().filter(|style| style.name == "style:style") {
                        self.styles.look(&mut own, style);
                    }
                    self.words(element, &own, link, lines, after);
                }
                "text:a" => {
                    let to = element.attr("xlink:href").filter(|to| to.contains(':') && !to.starts_with('#'));
                    self.words(element, look, to.or(link), lines, after);
                }
                "text:page-number" => lines.pieces.push(Piece::PageNumber(look.clone())),
                "text:page-count" => lines.pieces.push(Piece::PageCount(look.clone())),
                "text:note" => {
                    let sign = element.child("text:note-citation").map(Element::text).unwrap_or_default();
                    lines.say(&Look { raised: 1, ..look.clone() }, &sign, None);
                    if let Some(body) = element.child("text:note-body") {
                        let mut own = self.parts(body, From::default());
                        if let Some(Part::Lines(first)) = own.first_mut() {
                            first.pieces.insert(0, Piece::Words { look: first.end.clone(), text: format!("{sign}. "), link: None });
                        }
                        self.notes.extend(own);
                    }
                }
                "draw:frame" | "draw:a" => {
                    let frame = if element.name == "draw:a" { element.child("draw:frame").unwrap_or(element) } else { element };
                    let size = |name: &str| frame.attr(name).and_then(length).unwrap_or(120.0);
                    if let Some(bytes) = self.picture(frame) {
                        let words = frame.child("svg:desc").or_else(|| frame.child("svg:title")).map(Element::text).unwrap_or_default();
                        lines.pieces.push(Piece::Picture { bytes, size: (size("svg:width"), size("svg:height")), words });
                    } else if let Some(own) = frame.child("draw:text-box") {
                        after.extend(self.parts(own, From::default()));
                    } else {
                        lines.say(look, " (A picture or a chart was here. It is still in the old file.) ", None);
                    }
                }
                "office:annotation" | "office:annotation-end" | "text:bookmark" | "text:bookmark-start" | "text:bookmark-end" | "text:soft-page-break" | "text:change" | "text:change-start" | "text:change-end" => {}
                name if name.starts_with("draw:") => after.extend(self.parts(element, From::default())),
                _ => self.words(element, look, link, lines, after),
            }
        }
    }

    fn picture(&self, frame: &Element) -> Option<Vec<u8>> {
        frame.all("draw:image").find_map(|image| {
            let part = image.attr("xlink:href")?;
            plain::as_png(self.pack.part(part.trim_start_matches("./"))?)
        })
    }

    fn parts(&mut self, inside: &'a Element, from: From) -> Vec<Part> {
        let mut all = Vec::new();
        for element in inside.elements() {
            match element.name.as_str() {
                "text:p" | "text:h" => {
                    let (lines, after) = self.para(element, from, None);
                    all.push(Part::Lines(lines));
                    all.extend(after);
                }
                "text:list" => self.list(element, from, None, &mut all),
                "table:table" => all.push(self.table(element, from)),
                "text:tracked-changes" | "office:forms" | "text:sequence-decls" | "svg:title" | "svg:desc" => {}
                _ => all.extend(self.parts(element, from)),
            }
        }
        all
    }

    fn list(&mut self, list: &'a Element, from: From, outer: Option<(u32, u8, &str)>, all: &mut Vec<Part>) {
        let name = list.attr("text:style-name").or(outer.map(|(_, _, name)| name)).unwrap_or_default();
        let level = outer.map_or(0, |(_, level, _)| level + 1).min(8);
        let id = match outer {
            Some((id, ..)) => id,
            None if list.attr("text:continue-numbering") == Some("true") || list.attr("text:continue-list").is_some() => self.last_lists.get(name).copied().unwrap_or(0),
            None => 0,
        };
        let id = if id == 0 {
            self.lists += 1;
            self.lists
        } else {
            id
        };
        self.last_lists.insert(name.into(), id);
        let levels = self.styles.lists.get(name).cloned().or_else(|| {
            // A box can have the list in its own style.
            let line = self.styles.line(from.family, from.name);
            line.iter().rev().find_map(|style| style.at("style:graphic-properties/text:list-style")).map(levels)
        });
        for item in list.elements().filter(|item| matches!(item.name.as_str(), "text:list-item" | "text:list-header")) {
            let mut marked = item.name == "text:list-item";
            for element in item.elements() {
                match element.name.as_str() {
                    "text:p" | "text:h" => {
                        let (lines, after) = self.para(element, from, Some(In { id, level, levels: levels.as_ref(), marked }));
                        marked = false;
                        all.push(Part::Lines(lines));
                        all.extend(after);
                    }
                    "text:list" => self.list(element, from, Some((id, level, name)), all),
                    _ => {}
                }
            }
        }
    }

    fn table(&mut self, table: &'a Element, from: From) -> Part {
        let mut columns = Vec::new();
        for element in all_columns(table) {
            let wide = self.styles.line("table-column", element.attr("table:style-name")).iter().rev().find_map(|style| length(style.child("style:table-column-properties")?.attr("style:column-width")?)).unwrap_or(72.0);
            let count = element.number("table:number-columns-repeated").unwrap_or(1.0).clamp(1.0, 100.0) as usize;
            columns.extend(std::iter::repeat_n(wide, count));
        }
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        // Boxes that go on down: how many rows more, and how many columns.
        let mut under: HashMap<usize, (usize, usize)> = HashMap::new();
        for row in all_rows(table) {
            let mut cells = Vec::new();
            let mut at = 0;
            for cell in row.elements().filter(|cell| cell.name.ends_with("table-cell")) {
                let number = |name: &str| cell.number(name).unwrap_or(1.0).clamp(1.0, 200.0) as usize;
                for _ in 0..number("table:number-columns-repeated") {
                    if cell.name == "table:covered-table-cell" {
                        if let Some((left, across)) = under.get_mut(&at).filter(|(left, _)| *left > 0) {
                            *left -= 1;
                            cells.push(Cell { across: *across, under: true, ..Cell::default() });
                        }
                        at += 1;
                        continue;
                    }
                    let (across, down) = (number("table:number-columns-spanned"), number("table:number-rows-spanned"));
                    under.insert(at, (down - 1, across));
                    let mut own = Cell { parts: self.parts(cell, from), across, over: down > 1, ..Cell::default() };
                    for style in self.styles.line("table-cell", cell.attr("table:style-name").or(row.attr("table:default-cell-style-name"))) {
                        if let Some(about) = style.child("style:table-cell-properties").or_else(|| style.child("style:graphic-properties")).or_else(|| style.child("loext:graphic-properties")) {
                            edges(&mut own.edges, about);
                            own.behind = about.attr("fo:background-color").or_else(|| about.attr("draw:fill-color").filter(|_| about.attr("draw:fill") != Some("none"))).map_or(own.behind, colour);
                        }
                        if let Some(about) = style.child("style:paragraph-properties").filter(|_| from.name.is_none() && !own.parts.is_empty()) {
                            edges(&mut own.edges, about);
                        }
                    }
                    cells.push(own);
                    at += 1;
                }
            }
            rows.push(cells);
        }
        Part::Table { columns, rows }
    }

    fn paper(&mut self, master: Option<&'a Element>) -> Paper {
        let mut paper = Paper::default();
        let Some(master) = master else { return paper };
        if let Some(layout) = master.attr("style:page-layout-name").and_then(|name| self.styles.layouts.get(name)) {
            if let Some(about) = layout.child("style:page-layout-properties") {
                let get = |name: &str| about.attr(name).and_then(length);
                paper.size = (get("fo:page-width").unwrap_or(595.3), get("fo:page-height").unwrap_or(841.9));
                let all = get("fo:margin").unwrap_or(56.7);
                paper.margins = ["fo:margin-left", "fo:margin-top", "fo:margin-right", "fo:margin-bottom"].map(|name| get(name).unwrap_or(all));
            }
        }
        let read = |own: &mut Self, name: &str| master.child(name).filter(|edge| edge.attr("style:display") != Some("false")).map(|edge| own.parts(edge, From::default())).unwrap_or_default();
        paper.top = read(self, "style:header");
        paper.bottom = read(self, "style:footer");
        // The margin is above the words at the top, and the page itself starts under them.
        paper.from_edge = [paper.margins[1], paper.margins[3]];
        let layout = master.attr("style:page-layout-name").and_then(|name| self.styles.layouts.get(name));
        for (name, margin, is_used) in [("style:header-style", 1, !paper.top.is_empty()), ("style:footer-style", 3, !paper.bottom.is_empty())] {
            let about = layout.and_then(|layout| layout.child(name)?.child("style:header-footer-properties"));
            let tall = about.and_then(|about| about.attr("fo:min-height").or_else(|| about.attr("svg:height"))).and_then(length);
            if is_used {
                paper.margins[margin] += tall.unwrap_or(14.0).max(14.0);
            }
        }
        paper
    }
}

fn all_columns(table: &Element) -> Vec<&Element> {
    table
        .elements()
        .flat_map(|element| match element.name.as_str() {
            "table:table-column" => vec![element],
            "table:table-header-columns" | "table:table-columns" | "table:table-column-group" => all_columns(element),
            _ => Vec::new(),
        })
        .collect()
}

fn all_rows(table: &Element) -> Vec<&Element> {
    table
        .elements()
        .flat_map(|element| match element.name.as_str() {
            "table:table-row" => vec![element],
            "table:table-header-rows" | "table:table-rows" | "table:table-row-group" => all_rows(element),
            _ => Vec::new(),
        })
        .collect()
}

fn edges(edges: &mut [Option<Edge>; 4], about: &Element) {
    if let Some(all) = about.attr("fo:border") {
        *edges = std::array::from_fn(|_| edge(all));
    }
    for (slot, name) in edges.iter_mut().zip(["fo:border-top", "fo:border-bottom", "fo:border-left", "fo:border-right"]) {
        if let Some(own) = about.attr(name) {
            *slot = edge(own);
        }
    }
}

pub fn read(pack: &Pack, kind: &str) -> Result<Pack, Trouble> {
    if pack.part("META-INF/manifest.xml").is_some_and(|list| list.windows(15).any(|part| part == b"encryption-data")) {
        return Err(Trouble::Locked);
    }
    let content = pack.xml("content.xml").ok_or(Trouble::Damaged)?;
    let styles = pack.xml("styles.xml").unwrap_or_else(|| Element::new("office:document-styles"));
    let body = content.child("office:body").ok_or(Trouble::Damaged)?;
    let mut reader = Reader { pack, styles: Styles::read(&[&styles, &content]), lists: 0, last_lists: HashMap::new(), notes: Vec::new() };
    let made = match kind.trim_start_matches("application/vnd.oasis.opendocument.").trim_end_matches("-template") {
        "text" => {
            let body = body.child("office:text").ok_or(Trouble::Damaged)?;
            let mut parts = reader.parts(body, From::default());
            parts.append(&mut reader.notes);
            let master = reader.styles.masters.iter().find(|master| master.attr("style:name") == Some("Standard")).or(reader.styles.masters.first()).copied();
            let paper = reader.paper(master);
            plain::letter(&parts, &paper)
        }
        "spreadsheet" => sheets(&mut reader, body.child("office:spreadsheet").ok_or(Trouble::Damaged)?),
        "presentation" => slides(&mut reader, body.child("office:presentation").ok_or(Trouble::Damaged)?),
        _ => return Err(Trouble::Other),
    };
    made.ok_or(Trouble::Damaged)
}

// Spreadsheets.

/// A sum as Excel writes it.
fn sum(said: &str) -> String {
    let said = said.split_once(":=").map_or(said, |(_, sum)| sum).trim_start_matches('=');
    let mut made = String::new();
    let mut rest = said;
    while let Some(c) = rest.chars().next() {
        match c {
            '"' => {
                let end = rest[1..].find('"').map_or(rest.len(), |end| end + 2);
                made.push_str(&rest[..end]);
                rest = &rest[end..];
            }
            '[' => {
                let end = rest.find(']').unwrap_or(rest.len());
                let own = &rest[1.min(end)..end];
                rest = rest.get(end + 1..).unwrap_or_default();
                // The two corners, each with its sheet or without.
                let mut corners = Vec::new();
                let mut quoted = false;
                let mut start = 0;
                for (at, c) in own.char_indices() {
                    quoted ^= c == '\'';
                    if c == ':' && !quoted {
                        corners.push(&own[start..at]);
                        start = at + 1;
                    }
                }
                corners.push(&own[start..]);
                for (index, corner) in corners.iter().enumerate() {
                    let (sheet, spot) = corner.rsplit_once('.').unwrap_or(("", corner));
                    if index > 0 {
                        made.push(':');
                    } else if !sheet.is_empty() {
                        made.push_str(sheet.trim_start_matches('$'));
                        made.push('!');
                    }
                    made.push_str(spot);
                }
            }
            c => {
                made.push(if c == ';' { ',' } else { c });
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    for old in ["COM.MICROSOFT.", "ORG.OPENOFFICE.", "ORG.LIBREOFFICE."] {
        made = made.replace(old, "");
    }
    made
}

/// How numbers are shown, as Excel says it.
fn format(style: &Element) -> String {
    let mut all = String::new();
    let quoted = |text: &str| if text.is_empty() || text.chars().all(|c| " -/:.,()".contains(c)) { text.to_owned() } else { format!("\"{}\"", text.replace('"', "")) };
    let is_long = |element: &Element| element.attr("number:style") == Some("long");
    for element in style.elements() {
        match element.name.as_str() {
            "number:number" | "number:scientific-number" => {
                let whole = element.number("number:min-integer-digits").unwrap_or(1.0).clamp(0.0, 20.0) as usize;
                let Some(places) = element.number("number:decimal-places").or_else(|| element.number("number:min-decimal-places")) else {
                    all.push_str("General");
                    continue;
                };
                if element.attr("number:grouping") == Some("true") {
                    all.push_str("#,##");
                }
                all.push_str(&"0".repeat(whole.max(1)));
                if places > 0.0 {
                    all.push('.');
                    all.push_str(&"0".repeat(places.min(20.0) as usize));
                }
                if element.name.contains("scientific") {
                    all.push_str("E+00");
                }
            }
            "number:fraction" => all.push_str("# ?/?"),
            "number:currency-symbol" => all.push_str(&format!("\"{}\"", element.text())),
            "number:text" => all.push_str(&if element.text() == "%" { "%".into() } else { quoted(&element.text()) }),
            "number:text-content" => all.push('@'),
            "number:day" => all.push_str(if is_long(element) { "dd" } else { "d" }),
            "number:day-of-week" => all.push_str(if is_long(element) { "dddd" } else { "ddd" }),
            "number:month" => all.push_str(match (element.attr("number:textual") == Some("true"), is_long(element)) {
                (true, true) => "mmmm",
                (true, false) => "mmm",
                (false, true) => "mm",
                _ => "m",
            }),
            "number:year" => all.push_str(if is_long(element) { "yyyy" } else { "yy" }),
            "number:hours" => all.push_str(match (style.attr("number:truncate-on-overflow") == Some("false"), is_long(element)) {
                (true, _) => "[h]",
                (_, true) => "hh",
                _ => "h",
            }),
            "number:minutes" => all.push_str(if is_long(element) { "mm" } else { "m" }),
            "number:seconds" => all.push_str(if is_long(element) { "ss" } else { "s" }),
            "number:am-pm" => all.push_str("AM/PM"),
            _ => {}
        }
    }
    if all == "General" { String::new() } else { all }
}

/// Days since the end of 1899, as spreadsheets count them.
fn day(said: &str) -> Option<f64> {
    let (date, time) = said.split_once('T').unwrap_or((said, ""));
    let date = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let start = chrono::NaiveDate::from_ymd_opt(1899, 12, 30)?;
    let mut parts = time.trim_end_matches('Z').split(':').map(|part| part.parse::<f64>().unwrap_or(0.0));
    let mut next = || parts.next().unwrap_or(0.0);
    Some((date - start).num_days() as f64 + (next() * 3600.0 + next() * 60.0 + next()) / 86_400.0)
}

/// Such as PT08H30M00S.
fn time(said: &str) -> Option<f64> {
    let mut seconds = 0.0;
    let mut number = String::new();
    for c in said.trim_start_matches('-').strip_prefix("PT")?.chars() {
        match c {
            'H' | 'M' | 'S' => {
                seconds += number.replace(',', ".").parse::<f64>().ok()? * if c == 'H' { 3600.0 } else if c == 'M' { 60.0 } else { 1.0 };
                number.clear();
            }
            c => number.push(c),
        }
    }
    Some(seconds / 86_400.0 * if said.starts_with('-') { -1.0 } else { 1.0 })
}

fn sheets<'a>(reader: &mut Reader<'a>, body: &'a Element) -> Option<Pack> {
    let mut looks: Vec<BoxLook> = Vec::new();
    let mut known: HashMap<String, usize> = HashMap::new();
    let mut look_of = |reader: &Reader, name: Option<&str>| -> usize {
        let key = name.unwrap_or_default().to_owned();
        if let Some(at) = known.get(&key) {
            return *at;
        }
        let mut own = BoxLook { look: Look { size: 10.0, ..Look::default() }, ..BoxLook::default() };
        for style in reader.styles.line("table-cell", name.or(Some("Default"))) {
            reader.styles.look(&mut own.look, style);
            if let Some(about) = style.child("style:table-cell-properties") {
                edges(&mut own.edges, about);
                own.behind = about.attr("fo:background-color").map_or(own.behind, colour);
                own.wrap = about.attr("fo:wrap-option").map_or(own.wrap, |wrap| wrap == "wrap");
                own.high = match about.attr("style:vertical-align") {
                    Some("middle") => 1,
                    Some("top") => 2,
                    Some(_) => 0,
                    None => own.high,
                };
            }
            if let Some(side) = style.child("style:paragraph-properties").and_then(|about| about.attr("fo:text-align")) {
                own.align = match side {
                    "center" => Some(Align::Middle),
                    "end" | "right" => Some(Align::Right),
                    "justify" => Some(Align::Both),
                    _ => Some(Align::Left),
                };
            }
            if let Some(format_of) = style.attr("style:data-style-name").and_then(|name| reader.styles.formats.get(name)) {
                own.format = format(format_of);
            }
        }
        let at = looks.iter().position(|look| *look == own).unwrap_or_else(|| {
            looks.push(own);
            looks.len() - 1
        });
        known.insert(key, at);
        at
    };
    // The first one is for boxes that say nothing.
    look_of(reader, None);
    let mut pages = Vec::new();
    for table in body.all("table:table") {
        let mut page = Page { name: table.attr("table:name").unwrap_or("Sheet").into(), ..Page::default() };
        page.hidden = reader.styles.line("table", table.attr("table:style-name")).iter().rev().find_map(|style| style.child("style:table-properties")?.attr("table:display")) == Some("false");
        let mut usual: Vec<(u32, u32, Option<&str>)> = Vec::new();
        let mut at = 0_u32;
        for element in all_columns(table) {
            if at >= 16_384 {
                break;
            }
            let count = element.number("table:number-columns-repeated").unwrap_or(1.0).clamp(1.0, 16_384.0) as u32;
            let last = (at + count - 1).min(16_383);
            let wide = reader.styles.line("table-column", element.attr("table:style-name")).iter().rev().find_map(|style| length(style.child("style:table-column-properties")?.attr("style:column-width")?));
            let hidden = matches!(element.attr("table:visibility"), Some("collapse" | "filter"));
            if let Some(wide) = wide {
                page.columns.push((at, last, wide, hidden));
            }
            usual.push((at, last, element.attr("table:default-cell-style-name")));
            at = last + 1;
        }
        let mut row = 0_u32;
        for own in all_rows(table) {
            let count = own.number("table:number-rows-repeated").unwrap_or(1.0).clamp(1.0, 1_048_576.0) as u32;
            let height = reader.styles.line("table-row", own.attr("table:style-name")).iter().rev().find_map(|style| {
                let about = style.child("style:table-row-properties")?;
                (about.attr("style:use-optimal-row-height") != Some("true")).then(|| about.attr("style:row-height").and_then(length))?
            });
            let mut cells: Vec<(u32, u32, Filled, [u32; 2])> = Vec::new();
            let mut column = 0_u32;
            for cell in own.elements().filter(|cell| cell.name.ends_with("table-cell")) {
                let across = cell.number("table:number-columns-repeated").unwrap_or(1.0).clamp(1.0, 16_384.0) as u32;
                let text = || {
                    let mut all = Vec::new();
                    for para in cell.all("text:p") {
                        let (mut lines, mut after) = (Lines::default(), Vec::new());
                        reader_words(para, &mut lines, &mut after);
                        all.push(lines.pieces.iter().map(|piece| if let Piece::Words { text, .. } = piece { text.as_str() } else { "" }).collect::<String>());
                    }
                    all.join("\n")
                };
                let value = match cell.attr("office:value-type").or_else(|| cell.attr("calcext:value-type")) {
                    _ if cell.attr("calcext:value-type") == Some("error") => crate::formula::Wrong::of(&text()).map_or(Value::Empty, Value::Error),
                    Some("float" | "percentage" | "currency") => cell.number("office:value").map_or(Value::Empty, Value::Number),
                    Some("date") => cell.attr("office:date-value").and_then(day).map_or(Value::Empty, Value::Number),
                    Some("time") => cell.attr("office:time-value").and_then(time).map_or(Value::Empty, Value::Number),
                    Some("boolean") => Value::Is(cell.attr("office:boolean-value") == Some("true")),
                    Some(_) => Value::Text(text().into()),
                    None => Value::Empty,
                };
                let named = cell.attr("table:style-name").or_else(|| usual.iter().find(|(from, to, _)| (*from..=*to).contains(&column)).and_then(|(.., name)| *name));
                let look = look_of(reader, named);
                let sum = cell.attr("table:formula").map(sum);
                let filled = Filled { value, sum, look };
                let span = ["table:number-rows-spanned", "table:number-columns-spanned"].map(|name| cell.number(name).unwrap_or(1.0).clamp(1.0, 10_000.0) as u32);
                let is_bare = filled.value == Value::Empty && filled.sum.is_none();
                // Whole rows and columns that only have a look are not written box by box.
                if !(is_bare && (across > 200 || count > 500 || look == 0 && span == [1, 1])) {
                    cells.push((column, across.min(2000), filled, span));
                }
                column = (column + across).min(16_384);
            }
            let rows = if cells.is_empty() { count.min(200) } else { count.min(5000) };
            for step in 0..rows {
                let row = row + step;
                if let Some(height) = height.filter(|_| count <= 500) {
                    page.heights.insert(row, height);
                }
                if matches!(own.attr("table:visibility"), Some("collapse" | "filter")) {
                    page.hidden_rows.push(row);
                }
                for (column, across, filled, [down, wide]) in &cells {
                    for step in 0..*across {
                        page.boxes.insert((row, column + step), filled.clone());
                    }
                    if *down > 1 || *wide > 1 {
                        page.joined.push([row, *column, row + down - 1, column + wide - 1]);
                    }
                }
            }
            row = row.saturating_add(count);
            if row >= 1_048_576 {
                break;
            }
        }
        pages.push(page);
    }
    let names: Vec<(String, String)> = body
        .child("table:named-expressions")
        .into_iter()
        .flat_map(Element::elements)
        .filter_map(|one| Some((one.attr("table:name")?.to_owned(), sum(&match one.attr("table:cell-range-address") {
            Some(area) => format!("[{area}]"),
            None => one.attr("table:expression")?.to_owned(),
        }))))
        .collect();
    plain::book(&pages, &looks, &names)
}

/// Only the words of a paragraph in a box.
fn reader_words(inside: &Element, lines: &mut Lines, after: &mut Vec<Part>) {
    let look = Look::default();
    for kid in &inside.kids {
        match kid {
            Node::Text(text) => lines.say(&look, text, None),
            Node::Element(element) => match element.name.as_str() {
                "text:s" => lines.say(&look, &" ".repeat(element.number("text:c").unwrap_or(1.0).clamp(1.0, 1000.0) as usize), None),
                "text:tab" => lines.say(&look, "\t", None),
                "text:line-break" => lines.say(&look, "\n", None),
                "office:annotation" => {}
                _ => reader_words(element, lines, after),
            },
        }
    }
}

// Slides.

/// Turned by this much in degrees, and moved to here.
fn moved(said: &str, (w, h): (f64, f64)) -> (f64, Area) {
    let mut turn: f64 = 0.0;
    let (mut x, mut y) = (0.0, 0.0);
    for step in said.split(')') {
        let Some((name, values)) = step.split_once('(') else { continue };
        let mut values = values.split([' ', ',']).filter(|value| !value.is_empty());
        match name.trim() {
            "rotate" => turn = values.next().and_then(|value| value.parse().ok()).unwrap_or(0.0),
            "translate" => (x, y) = (values.next().and_then(length).unwrap_or(0.0), values.next().and_then(length).unwrap_or(0.0)),
            _ => {}
        }
    }
    let (sin, cos) = (-turn).sin_cos();
    let middle = (x + w / 2.0 * cos - h / 2.0 * sin, y + w / 2.0 * sin + h / 2.0 * cos);
    ((-turn).to_degrees(), [middle.0 - w / 2.0, middle.1 - h / 2.0, w, h])
}

/// PowerPoint's name for a shape.
fn shape_name(kind: &str) -> &str {
    let kind = kind.strip_prefix("ooxml-").unwrap_or(kind);
    match kind {
        "round-rectangle" => "roundRect",
        "isosceles-triangle" => "triangle",
        "right-triangle" => "rtTriangle",
        "right-arrow" => "rightArrow",
        "left-arrow" => "leftArrow",
        "up-arrow" => "upArrow",
        "down-arrow" => "downArrow",
        "pentagon-right" => "homePlate",
        "cross" => "plus",
        "rectangle" | "non-primitive" | "mso-spt202" | "" => "rect",
        "circle" => "ellipse",
        kind if kind.contains('-') => "rect",
        kind => kind,
    }
}

impl<'a> Reader<'a> {
    fn things(&mut self, inside: &'a Element, on_master: bool, all: &mut Vec<Thing>) {
        for shape in inside.elements() {
            if shape.name == "draw:g" || shape.name == "draw:a" {
                self.things(shape, on_master, all);
                continue;
            }
            let class = shape.attr("presentation:class");
            if !matches!(shape.name.as_str(), "draw:frame" | "draw:custom-shape" | "draw:rect" | "draw:ellipse" | "draw:circle" | "draw:line" | "draw:connector") || on_master && class.is_some() || shape.attr("presentation:placeholder") == Some("true") && matches!(class, Some("notes" | "page" | "graphic" | "chart" | "table" | "object")) {
                continue;
            }
            let get = |name: &str| shape.attr(name).and_then(length);
            let size = (get("svg:width").unwrap_or(0.0), get("svg:height").unwrap_or(0.0));
            let (mut turn, mut area) = (0.0, [get("svg:x").unwrap_or(0.0), get("svg:y").unwrap_or(0.0), size.0, size.1]);
            if let Some(said) = shape.attr("draw:transform") {
                (turn, area) = moved(said, size);
            }
            let mut flip = (false, false);
            let is_line = matches!(shape.name.as_str(), "draw:line" | "draw:connector");
            if is_line {
                let [x1, y1, x2, y2] = ["svg:x1", "svg:y1", "svg:x2", "svg:y2"].map(|name| get(name).unwrap_or(0.0));
                flip = (x2 < x1, y2 < y1);
                area = [x1.min(x2), y1.min(y2), (x2 - x1).abs(), (y2 - y1).abs()];
            }
            let from = match (shape.attr("presentation:style-name"), shape.attr("draw:style-name")) {
                (Some(name), _) => From { family: "presentation", name: Some(name) },
                (_, name) => From { family: "graphic", name },
            };
            let mut fill = None;
            let mut line = None;
            let mut filled = false;
            let mut lined = false;
            let mut high = Align::Left;
            for about in self.styles.line(from.family, from.name).iter().filter_map(|style| style.child("style:graphic-properties")) {
                filled = about.attr("draw:fill").map_or(filled, |fill| fill != "none");
                fill = about.attr("draw:fill-color").map_or(fill, colour);
                lined = about.attr("draw:stroke").map_or(lined, |stroke| stroke != "none");
                let old = line.get_or_insert(Edge { width: 0.75, ..Edge::default() });
                old.colour = about.attr("svg:stroke-color").and_then(colour).unwrap_or(old.colour);
                old.width = about.attr("svg:stroke-width").and_then(length).map_or(old.width, |width| width.max(0.5));
                old.dash = about.attr("draw:stroke").map_or(old.dash, |stroke| stroke == "dash");
                high = match about.attr("draw:textarea-vertical-align") {
                    Some("middle") => Align::Middle,
                    Some("bottom") => Align::Right,
                    Some(_) => Align::Left,
                    None => high,
                };
            }
            // Pictures and charts are kept as they were last drawn.
            let picture = self.picture(shape);
            let words = |own: &mut Self, inside: &'a Element| own.parts(inside, from).into_iter().filter_map(|part| if let Part::Lines(lines) = part { Some(lines) } else { None }).collect::<Vec<_>>();
            let what = if let Some(table) = shape.child("table:table") {
                let Part::Table { columns, rows } = self.table(table, from) else { continue };
                What::Table { columns, rows }
            } else if let Some(bytes) = picture {
                What::Picture(bytes)
            } else {
                let own = shape.child("draw:text-box").unwrap_or(shape);
                let lines = words(self, own);
                let kind = match shape.name.as_str() {
                    "draw:ellipse" | "draw:circle" => "ellipse",
                    "draw:line" | "draw:connector" => "line",
                    "draw:custom-shape" => shape.child("draw:enhanced-geometry").and_then(|about| about.attr("draw:type")).map_or("rect", shape_name),
                    _ => "rect",
                };
                if shape.name == "draw:frame" && shape.child("draw:text-box").is_none() {
                    all.push(Thing::lost("A picture or a chart", area));
                    continue;
                }
                What::Words { lines, shape: kind.into(), fill: fill.filter(|_| filled && !is_line), edge: line.filter(|_| lined || is_line), high }
            };
            all.push(Thing {
                what,
                area,
                turn,
                flip,
                name: shape.attr("draw:name").or(class).unwrap_or("Shape").into(),
                place: match class {
                    Some("title") => Some("title"),
                    Some("subtitle") => Some("subTitle"),
                    Some("outline" | "text") => Some("body"),
                    _ => None,
                },
            });
        }
    }

    fn behind(&self, name: Option<&str>) -> (Option<Colour>, Option<Vec<u8>>) {
        let (mut colour_of, mut picture, mut kind) = (None, None, None);
        for about in self.styles.line("drawing-page", name).iter().filter_map(|style| style.child("style:drawing-page-properties")) {
            kind = about.attr("draw:fill").or(kind);
            colour_of = about.attr("draw:fill-color").and_then(colour).or(colour_of);
            picture = about.attr("draw:fill-image-name").or(picture);
        }
        match kind {
            Some("solid") => (colour_of, None),
            Some("bitmap") => (None, picture.and_then(|name| self.styles.fills.get(name)).and_then(|fill| self.pack.part(fill.attr("xlink:href")?.trim_start_matches("./"))).map(<[u8]>::to_vec)),
            _ => (None, None),
        }
    }
}

fn slides<'a>(reader: &mut Reader<'a>, body: &'a Element) -> Option<Pack> {
    let mut all = Vec::new();
    let mut size = (720.0, 540.0);
    for page in body.all("draw:page") {
        let master = reader.styles.masters.iter().find(|master| master.attr("style:name") == page.attr("draw:master-page-name")).copied();
        let mut slide = OneSlide::default();
        (slide.behind, slide.picture) = reader.behind(page.attr("draw:style-name"));
        if let Some(master) = master {
            size = reader.paper(Some(master)).size;
            if slide.behind.is_none() && slide.picture.is_none() {
                (slide.behind, slide.picture) = reader.behind(master.attr("draw:style-name"));
            }
            reader.things(master, true, &mut slide.things);
        }
        reader.things(page, false, &mut slide.things);
        slide.behind = slide.behind.filter(|colour| *colour != WHITE);
        all.push(slide);
    }
    plain::slides(&all, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_and_lengths_are_said_in_the_new_way() {
        assert_eq!(sum("of:=SUM([.A1:.B$2];[$'My sheet'.C3])&\"a;b\""), "SUM(A1:B$2,'My sheet'!C3)&\"a;b\"");
        assert_eq!(length("2.54cm").map(f64::round), Some(72.0));
        assert_eq!((day("1900-03-01T12:00:00"), time("PT06H00M00S")), (Some(61.5), Some(0.25)));
        assert_eq!(edge("0.5pt dashed #ff0000"), Some(Edge { width: 0.5, colour: [255, 0, 0], dash: true }));
    }
}
