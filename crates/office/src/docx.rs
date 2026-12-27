//! Word's own files: what they say, and writing it back.

use crate::{
    canvas::{BLACK, Colour, Picture, Screen, WHITE},
    chart,
    colours::Theme,
    pack::{Link, Pack, Trouble},
    story::{Block, Cell, Change, Dialect, Para, Story, Table, TableRow, paths},
    text::{Align, Edge, LINE, Letter, Look, PAGE, Shape, Spacing, Stop, Style, THING, Tab, Thing, Worked, in_letters, in_roman},
    words::{Beside, CellLook, From, Inside, Where, Wrap},
    xml::{Element, Node},
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// Where the words go in something that is around them.
const HERE: &str = "#here";
/// The start and the end of something around whole paragraphs.
const OPEN: &str = "#open";
const CLOSE: &str = "#close";

/// The order that Word wants these in.
const RUN_ORDER: [&str; 40] = [
    "w:rStyle", "w:rFonts", "w:b", "w:bCs", "w:i", "w:iCs", "w:caps", "w:smallCaps", "w:strike", "w:dstrike", "w:outline", "w:shadow", "w:emboss", "w:imprint", "w:noProof", "w:snapToGrid", "w:vanish", "w:webHidden", "w:color", "w:spacing", "w:w", "w:kern",
    "w:position", "w:sz", "w:szCs", "w:highlight", "w:u", "w:effect", "w:bdr", "w:shd", "w:fitText", "w:vertAlign", "w:rtl", "w:cs", "w:em", "w:lang", "w:eastAsianLayout", "w:specVanish", "w:oMath", "w:rPrChange",
];
const PARA_ORDER: [&str; 36] = [
    "w:pStyle", "w:keepNext", "w:keepLines", "w:pageBreakBefore", "w:framePr", "w:widowControl", "w:numPr", "w:suppressLineNumbers", "w:pBdr", "w:shd", "w:tabs", "w:suppressAutoHyphens", "w:kinsoku", "w:wordWrap", "w:overflowPunct", "w:topLinePunct", "w:autoSpaceDE",
    "w:autoSpaceDN", "w:bidi", "w:adjustRightInd", "w:snapToGrid", "w:spacing", "w:ind", "w:contextualSpacing", "w:mirrorIndents", "w:suppressOverlap", "w:jc", "w:textDirection", "w:textAlignment", "w:textboxTightWrap", "w:outlineLvl", "w:divId", "w:cnfStyle",
    "w:rPr", "w:sectPr", "w:pPrChange",
];

/// Twentieths of a point, which is what Word measures in.
fn points(element: &Element, name: &str) -> Option<f64> {
    let text = element.attr(name)?.trim();
    // Newer files may say "2.5cm".
    for (unit, size) in [("pt", 1.0), ("cm", 28.3465), ("mm", 2.83465), ("in", 72.0)] {
        if let Some(number) = text.strip_suffix(unit) {
            return number.parse::<f64>().ok().map(|number| number * size);
        }
    }
    text.parse::<f64>().ok().filter(|number| number.is_finite()).map(|number| number / 20.0)
}

fn is_on(element: &Element) -> bool {
    !matches!(element.attr("w:val"), Some("0" | "false" | "off" | "none"))
}

pub fn colour(text: &str) -> Option<Colour> {
    let text = text.trim_start_matches('#');
    let part = |at: usize| u8::from_str_radix(text.get(at..at + 2)?, 16).ok();
    (text.len() == 6).then(|| Some([part(0)?, part(2)?, part(4)?])).flatten()
}

pub fn colour_name([r, g, b]: Colour) -> String {
    format!("{r:02X}{g:02X}{b:02X}")
}

fn highlight(name: &str) -> Option<Colour> {
    Some(match name {
        "yellow" => [255, 255, 0],
        "green" => [0, 255, 0],
        "cyan" => [0, 255, 255],
        "magenta" => [255, 0, 255],
        "blue" => [0, 0, 255],
        "red" => [255, 0, 0],
        "darkBlue" => [0, 0, 128],
        "darkCyan" => [0, 128, 128],
        "darkGreen" => [0, 128, 0],
        "darkMagenta" => [128, 0, 128],
        "darkRed" => [128, 0, 0],
        "darkYellow" => [128, 128, 0],
        "darkGray" => [128, 128, 128],
        "lightGray" => [192, 192, 192],
        "black" => BLACK,
        _ => return None,
    })
}

fn shading(element: &Element) -> Option<Colour> {
    element.attr("w:fill").and_then(colour)
}

fn edge(element: &Element) -> Option<Edge> {
    let kind = element.attr("w:val")?;
    if matches!(kind, "nil" | "none") {
        return None;
    }
    let width = element.number("w:sz").unwrap_or(4.0) / 8.0;
    Some(Edge { width: width.clamp(0.25, 8.0), colour: element.attr("w:color").and_then(colour).unwrap_or(BLACK), dash: kind.to_lowercase().contains("dash") || kind.contains("dot") })
}

/// The edges that are said, over the ones from before.
fn edges(element: &Element, over: &mut [Option<Option<Edge>>; 6]) {
    const NAMES: [&[&str]; 6] = [&["w:top"], &["w:bottom"], &["w:left", "w:start"], &["w:right", "w:end"], &["w:insideH", "w:between"], &["w:insideV"]];
    for (names, over) in NAMES.iter().zip(over) {
        if let Some(said) = names.iter().find_map(|name| element.child(name)) {
            *over = Some(edge(said));
        }
    }
}

#[derive(Clone, Default)]
struct StyleDef {
    name: String,
    based: Option<String>,
    next: Option<String>,
    of_letters: bool,
    raw: Element,
}

#[derive(Clone, Default)]
struct Level {
    kind: String,
    text: String,
    start: u32,
    para: Element,
    run: Element,
}

/// Everything about a file that is needed to work out how its words look.
#[derive(Clone, Default)]
pub struct Book {
    styles: HashMap<String, StyleDef>,
    usual: Option<String>,
    usual_run: Element,
    usual_para: Element,
    lists: HashMap<u32, Vec<Level>>,
    /// The letters for headings, and for the rest.
    theme: [Option<Rc<str>>; 2],
    pub links: HashMap<String, Link>,
    pictures: Rc<RefCell<HashMap<String, Option<Rc<Picture>>>>>,
    parts: Rc<HashMap<String, Vec<u8>>>,
    charts: Rc<HashMap<String, Element>>,
    hues: Rc<Theme>,
    /// Numbers of pages are worked out, as in what is at the top of each page.
    works_out: bool,
}

pub struct Read {
    pub pack: Pack,
    pub main: String,
    pub root: Element,
    pub story: Story,
    pub last_section: Element,
    pub book: Book,
}

pub fn read(pack: Pack) -> Result<Read, Trouble> {
    let main = pack.linked("", "officeDocument").filter(|name| pack.has(name)).or_else(|| pack.has("word/document.xml").then(|| "word/document.xml".to_owned())).ok_or(Trouble::Other)?;
    let mut root = pack.xml(&main).filter(|root| root.name == "w:document").ok_or(Trouble::Damaged)?;
    let book = Book::read(&pack, &main);
    let mut body = root.child_mut("w:body").map(|body| std::mem::replace(body, Element::new("w:body"))).ok_or(Trouble::Damaged)?;
    let last_section = body.child("w:sectPr").cloned().unwrap_or_else(|| Element::new("w:sectPr"));
    body.remove("w:sectPr");
    let mut story = book.blocks(&body, &Around::default());
    if paths(&story).is_empty() || !matches!(story.last().map(Rc::as_ref), Some(Block::Para(_) | Block::Kept(_))) {
        story.push(Rc::new(Block::Para(book.para(&Element::new("w:p"), &Around::default()))));
    }
    book.number(&mut story);
    Ok(Read { pack, main, root, story, last_section, book })
}

/// What a table says about what is in it.
#[derive(Clone, Default)]
struct Around {
    run: Vec<Element>,
    para: Vec<Element>,
}

impl Book {
    fn read(pack: &Pack, main: &str) -> Self {
        let mut book = Self { usual_run: Element::new("w:rPr"), usual_para: Element::new("w:pPr"), ..Self::default() };
        let links = pack.links(main);
        let part = |kind: &str| links.iter().find(|link| link.kind == kind).and_then(|link| pack.xml(&link.to));
        if let Some(theme) = part("theme") {
            for (slot, name) in book.theme.iter_mut().zip(["a:majorFont", "a:minorFont"]) {
                *slot = theme.find(name).and_then(|font| font.child("a:latin")).and_then(|font| font.attr("typeface")).filter(|name| !name.is_empty()).map(Into::into);
            }
        }
        if let Some(styles) = part("styles") {
            book.learn(&styles);
        }
        if let Some(numbering) = part("numbering") {
            book.lists = lists(&numbering);
        }
        let mut parts = HashMap::new();
        for link in links.iter().filter(|link| link.kind == "image" && !link.outside) {
            if let Some(bytes) = pack.part(&link.to) {
                parts.insert(link.id.clone(), bytes.to_vec());
            }
        }
        book.parts = Rc::new(parts);
        book.charts = Rc::new(links.iter().filter(|link| link.kind == "chart" && !link.outside).filter_map(|link| Some((link.id.clone(), pack.xml(&link.to)?))).collect());
        if !book.charts.is_empty() {
            book.hues = Rc::new(Theme::read(part("theme").as_ref()));
        }
        book.links = links.into_iter().map(|link| (link.id.clone(), link)).collect();
        book
    }

    fn learn(&mut self, styles: &Element) {
        if let Some(run) = styles.at("w:docDefaults/w:rPrDefault/w:rPr") {
            self.usual_run = run.clone();
        }
        if let Some(para) = styles.at("w:docDefaults/w:pPrDefault/w:pPr") {
            self.usual_para = para.clone();
        }
        for style in styles.all("w:style") {
            let Some(id) = style.attr("w:styleId") else { continue };
            let kind = style.attr("w:type").unwrap_or("paragraph");
            let said = |name: &str| style.child(name).and_then(|child| child.attr("w:val")).map(str::to_owned);
            if kind == "paragraph" && style.attr("w:default").is_some_and(|on| on == "1" || on == "true") {
                self.usual = Some(id.into());
            }
            self.styles.insert(id.into(), StyleDef { name: said("w:name").unwrap_or_default(), based: said("w:basedOn"), next: said("w:next"), of_letters: kind == "character", raw: style.clone() });
        }
    }

    /// The parts of a file that the top and the bottom of pages are in.
    pub fn for_edge(&self, pack: &Pack, part: &str) -> Self {
        let mut own = self.clone();
        let mut parts = HashMap::new();
        for link in pack.links(part) {
            if let Some(bytes) = pack.part(&link.to).filter(|_| link.kind == "image") {
                parts.insert(link.id.clone(), bytes.to_vec());
            }
            own.links.insert(link.id.clone(), link);
        }
        (own.parts, own.pictures, own.works_out) = (Rc::new(parts), Rc::default(), true);
        own
    }

    pub fn read_edge(&self, pack: &Pack, part: &str) -> Option<Story> {
        let mut story = self.for_edge(pack, part).blocks(&pack.xml(part)?, &Around::default());
        self.number(&mut story);
        Some(story)
    }

    pub fn learn_picture(&mut self, id: &str, bytes: &[u8]) {
        Rc::make_mut(&mut self.parts).insert(id.into(), bytes.to_vec());
        self.pictures.borrow_mut().remove(id);
    }

    fn picture(&self, id: &str) -> Option<Rc<Picture>> {
        self.pictures.borrow_mut().entry(id.into()).or_insert_with(|| self.parts.get(id).and_then(|bytes| Picture::read(bytes)).map(Rc::new)).clone()
    }

    /// A chart, drawn large enough to be sharp on paper.
    fn chart(&self, id: &str, size: (f64, f64)) -> Option<Rc<Picture>> {
        const FINER: f64 = 4.0;
        let draw = || {
            let root = self.charts.get(id)?;
            let (wide, tall) = (size.0.clamp(20.0, 1000.0), size.1.clamp(20.0, 1000.0));
            let mut screen = Screen::new((wide * FINER) as u32, (tall * FINER) as u32, 0.0, 0.0, FINER, WHITE)?;
            chart::draw(&mut screen, [0.0, 0.0, wide, tall], root, &self.hues, &|_| None);
            Picture::of(screen).map(Rc::new)
        };
        self.pictures.borrow_mut().entry(format!("chart {id}")).or_insert_with(draw).clone()
    }

    /// From the one it all starts with to the style itself.
    fn chain(&self, id: Option<&str>) -> Vec<&StyleDef> {
        let mut chain = Vec::new();
        let mut next = id;
        while let Some(style) = next.and_then(|id| self.styles.get(id)).filter(|_| chain.len() < 20) {
            chain.push(style);
            next = style.based.as_deref();
        }
        chain.reverse();
        chain
    }

    fn style_of<'a>(&'a self, para: &'a Element) -> Option<&'a str> {
        para.child("w:pStyle").and_then(|style| style.attr("w:val")).filter(|id| self.styles.contains_key(*id)).or(self.usual.as_deref())
    }

    /// The style with this name, whatever the file calls it.
    pub fn style_named(&self, name: &str) -> Option<String> {
        let same = |style: &StyleDef| !style.of_letters && style.name.eq_ignore_ascii_case(name);
        self.styles.iter().filter(|(_, style)| same(style)).map(|(id, _)| id.clone()).min()
    }

    pub fn next_style(&self, id: &str) -> Option<String> {
        self.styles.get(id)?.next.clone().filter(|next| next != id)
    }

    /// How a paragraph is set out, and the looks that its letters start from.
    fn worked_out(&self, raw: &Element, around: &Around) -> (Shape, Look) {
        let mut shape = Shape::default();
        let mut look = Look { font: "Times New Roman".into(), size: 10.0, ..Look::default() };
        self.run(&mut look, &self.usual_run);
        self.shape(&mut shape, &self.usual_para);
        around.run.iter().for_each(|run| self.run(&mut look, run));
        around.para.iter().for_each(|para| self.shape(&mut shape, para));
        let id = self.style_of(raw);
        let chain = self.chain(id);
        for style in &chain {
            if let Some(run) = style.raw.child("w:rPr") {
                self.run(&mut look, run);
            }
            if let Some(para) = style.raw.child("w:pPr") {
                if let Some(level) = self.level(para, None) {
                    self.shape(&mut shape, &level.para);
                }
                self.shape(&mut shape, para);
            }
        }
        if let Some(level) = raw.child("w:numPr").and_then(|_| self.level(raw, shape.list)) {
            self.shape(&mut shape, &level.para);
        }
        self.shape(&mut shape, raw);
        shape.style = id.unwrap_or_default().into();
        if shape.list.is_some_and(|(list, _)| list == 0) {
            shape.list = None;
        }
        let name = chain.last().map(|style| style.name.to_lowercase()).unwrap_or_default();
        if name == "title" {
            shape.heading = 1;
        } else if let Some(level) = name.strip_prefix("heading ").and_then(|level| level.parse().ok()) {
            shape.heading = level;
        }
        (shape, look)
    }

    fn level(&self, para: &Element, before: Option<(u32, u8)>) -> Option<&Level> {
        let said = para.child("w:numPr")?;
        let number = |name: &str| said.child(name).and_then(|child| child.number("w:val")).map(|number| number as u32);
        let list = number("w:numId").or(before.map(|(list, _)| list))?;
        self.lists.get(&list)?.get(number("w:ilvl").unwrap_or(0) as usize)
    }

    fn shape(&self, shape: &mut Shape, raw: &Element) {
        for said in raw.elements() {
            match said.name.as_str() {
                "w:jc" => {
                    shape.align = match said.attr("w:val") {
                        Some("center") => Align::Middle,
                        Some("right" | "end") => Align::Right,
                        Some("both" | "distribute") => Align::Both,
                        _ => Align::Left,
                    }
                }
                "w:ind" => {
                    let side = |names: [&str; 2]| names.iter().find_map(|name| points(said, name));
                    shape.left = side(["w:left", "w:start"]).unwrap_or(shape.left);
                    shape.right = side(["w:right", "w:end"]).unwrap_or(shape.right);
                    if let Some(hang) = points(said, "w:hanging") {
                        shape.first = -hang;
                    } else if let Some(first) = points(said, "w:firstLine") {
                        shape.first = first;
                    }
                }
                "w:spacing" => {
                    let auto = |name: &str| said.attr(name).is_some_and(|on| on == "1" || on == "true");
                    shape.before = if auto("w:beforeAutospacing") { 14.0 } else { points(said, "w:before").unwrap_or(shape.before) };
                    shape.after = if auto("w:afterAutospacing") { 14.0 } else { points(said, "w:after").unwrap_or(shape.after) };
                    if let Some(line) = points(said, "w:line") {
                        shape.spacing = match said.attr("w:lineRule") {
                            Some("exact") => Spacing::Exactly(line),
                            Some("atLeast") => Spacing::AtLeast(line),
                            _ => Spacing::Times((line / 12.0).clamp(0.1, 20.0)),
                        };
                    }
                }
                "w:tabs" => {
                    for tab in said.all("w:tab") {
                        let Some(at) = points(tab, "w:pos") else { continue };
                        shape.tabs.retain(|own| (own.at - at).abs() > 0.5);
                        let stop = match tab.attr("w:val") {
                            Some("clear") => continue,
                            Some("center") => Stop::Middle,
                            Some("right" | "end" | "decimal") => Stop::Right,
                            _ => Stop::Left,
                        };
                        let fill = match tab.attr("w:leader") {
                            Some("dot" | "middleDot") => Some('.'),
                            Some("hyphen") => Some('-'),
                            Some("underscore" | "heavy") => Some('_'),
                            _ => None,
                        };
                        shape.tabs.push(Tab { at, stop, fill });
                    }
                    shape.tabs.sort_by(|a, b| a.at.total_cmp(&b.at));
                }
                "w:keepNext" => shape.keep_next = is_on(said),
                "w:pageBreakBefore" => shape.page_before = is_on(said),
                "w:contextualSpacing" => shape.close = is_on(said),
                "w:outlineLvl" => shape.heading = said.number("w:val").filter(|level| *level < 9.0).map_or(0, |level| level as u8 + 1),
                "w:shd" => shape.behind = shading(said),
                "w:pBdr" => {
                    let mut own = Default::default();
                    edges(said, &mut own);
                    for (slot, own) in shape.edges.iter_mut().zip(own) {
                        if let Some(own) = own {
                            *slot = own;
                        }
                    }
                }
                "w:numPr" => {
                    let number = |name: &str| said.child(name).and_then(|child| child.number("w:val"));
                    let list = number("w:numId").map(|list| list as u32).or(shape.list.map(|(list, _)| list));
                    shape.list = list.map(|list| (list, number("w:ilvl").map_or(shape.list.map_or(0, |(_, level)| level), |level| level as u8)));
                }
                _ => {}
            }
        }
    }

    fn run(&self, look: &mut Look, raw: &Element) {
        for said in raw.elements() {
            match said.name.as_str() {
                "w:rFonts" => {
                    let theme = said.attr("w:asciiTheme").or(said.attr("w:hAnsiTheme")).and_then(|name| self.theme[usize::from(name.starts_with("minor"))].clone());
                    if let Some(font) = theme.or_else(|| said.attr("w:ascii").or(said.attr("w:hAnsi")).map(Into::into)) {
                        look.font = font;
                    }
                }
                "w:sz" => look.size = said.number("w:val").map_or(look.size, |size| (size / 2.0).clamp(1.0, 800.0)),
                "w:b" => look.bold = is_on(said),
                "w:i" => look.italic = is_on(said),
                "w:u" => look.underline = is_on(said),
                "w:strike" | "w:dstrike" => look.strike = is_on(said),
                "w:caps" => look.capitals = is_on(said),
                "w:smallCaps" => look.small_capitals = is_on(said),
                "w:vanish" => look.hidden = is_on(said),
                "w:color" => look.colour = said.attr("w:val").and_then(colour).unwrap_or(BLACK),
                "w:highlight" => look.behind = said.attr("w:val").and_then(highlight),
                "w:shd" => look.behind = shading(said).or(look.behind),
                "w:vertAlign" => {
                    look.raised = match said.attr("w:val") {
                        Some("superscript") => 1,
                        Some("subscript") => -1,
                        _ => 0,
                    }
                }
                _ => {}
            }
        }
    }

    fn letters_look(&self, base: &Look, raw: &Element) -> Look {
        let mut look = base.clone();
        for style in self.chain(raw.child("w:rStyle").and_then(|style| style.attr("w:val"))) {
            if let Some(run) = style.raw.child("w:rPr") {
                self.run(&mut look, run);
            }
        }
        self.run(&mut look, raw);
        look
    }

    fn blocks(&self, body: &Element, around: &Around) -> Story {
        let mut story = Story::new();
        self.add_blocks(body, around, &mut story);
        story
    }

    fn add_blocks(&self, body: &Element, around: &Around, story: &mut Story) {
        for element in body.elements() {
            match element.name.as_str() {
                "w:p" => story.push(Rc::new(Block::Para(self.para(element, around)))),
                "w:tbl" => story.push(Rc::new(match self.table(element, around) {
                    Some(table) => Block::Table(table),
                    None => Block::Kept(element.clone()),
                })),
                "w:sdt" | "w:ins" | "w:customXml" | "w:moveTo" if element.find("w:p").is_some() => {
                    let inside = if element.name == "w:sdt" { "w:sdtContent" } else { "" };
                    let mut shell = element.clone();
                    let hold = if inside.is_empty() { Some(&mut shell) } else { shell.child_mut(inside) };
                    let Some(hold) = hold else { continue };
                    let content = Element { kids: std::mem::replace(&mut hold.kids, vec![Node::Element(Element::new(HERE))]), ..Element::default() };
                    story.push(Rc::new(Block::Kept(Element::new(OPEN).holding([shell]))));
                    self.add_blocks(&content, around, story);
                    story.push(Rc::new(Block::Kept(Element::new(CLOSE))));
                }
                "mc:AlternateContent" => {
                    // The older way of saying it is one that every program knows.
                    let other = element.child("mc:Fallback").or(element.child("mc:Choice"));
                    if let Some(other) = other {
                        self.add_blocks(other, around, story);
                    }
                }
                _ => story.push(Rc::new(Block::Kept(element.clone()))),
            }
        }
    }

    pub fn para_from(&self, raw: Element) -> Para {
        self.para(&Element::new("w:p").holding([raw]), &Around::default())
    }

    fn para(&self, element: &Element, around: &Around) -> Para {
        let raw = element.child("w:pPr").cloned().unwrap_or_else(|| Element::new("w:pPr"));
        let (shape, base) = self.worked_out(&raw, around);
        let end_raw = raw.child("w:rPr").cloned().unwrap_or_else(|| Element::new("w:rPr"));
        let end = Rc::new(Style { look: Look { hidden: false, behind: None, ..self.letters_look(&base, &end_raw) }, raw: end_raw, inside: None, thing: None });
        let mut reading = Reading { book: self, base, letters: Vec::new(), beside: Vec::new(), field: Vec::new(), last: None };
        reading.add(element, None);
        Para { letters: reading.letters, raw, shape, end, came: Some(Rc::new(element.clone())), beside: reading.beside }
    }

    /// Works a paragraph out again, after what it says about itself was changed.
    pub fn again(&self, para: &mut Para) {
        let (shape, base) = self.worked_out(&para.raw, &Around::default());
        let label = para.shape.label.take();
        para.shape = Shape { label, ..shape };
        let mut last: Option<(Rc<Style>, Rc<Style>)> = None;
        for letter in &mut para.letters {
            let new = match &last {
                Some((old, new)) if Rc::ptr_eq(old, &letter.style) => new.clone(),
                _ if letter.style.thing.is_some() => letter.style.clone(),
                _ => Rc::new(Style { look: self.letters_look(&base, &letter.style.raw), ..letter.style.as_ref().clone() }),
            };
            last = Some((letter.style.clone(), new.clone()));
            letter.style = new;
        }
        para.end = Rc::new(Style { look: self.letters_look(&base, &para.end.raw), ..para.end.as_ref().clone() });
        para.came = None;
    }

    fn table(&self, element: &Element, outer: &Around) -> Option<Table> {
        let usual = Element::new("w:tblPr");
        let settings = element.child("w:tblPr").unwrap_or(&usual);
        let chain = self.chain(settings.child("w:tblStyle").and_then(|style| style.attr("w:val")));
        // What the style says for all of it, and then for its first row and so on.
        let mut around = outer.clone();
        let mut all: [Option<Option<Edge>>; 6] = Default::default();
        let mut margins = [0.0, 0.0, 5.4, 5.4];
        let mut parts: HashMap<&str, Vec<&Element>> = HashMap::new();
        let mut fill = None;
        let margin = |said: &Element, margins: &mut [f64; 4]| {
            for (names, slot) in [["w:top", "w:top"], ["w:bottom", "w:bottom"], ["w:left", "w:start"], ["w:right", "w:end"]].iter().zip(margins) {
                if let Some(size) = names.iter().find_map(|name| said.child(name)).and_then(|side| points(side, "w:w")) {
                    *slot = size;
                }
            }
        };
        for style in &chain {
            around.run.extend(style.raw.child("w:rPr").cloned());
            around.para.extend(style.raw.child("w:pPr").cloned());
            if let Some(own) = style.raw.child("w:tblPr") {
                own.child("w:tblBorders").inspect(|said| edges(said, &mut all));
                own.child("w:tblCellMar").inspect(|said| margin(said, &mut margins));
            }
            fill = style.raw.at("w:tcPr/w:shd").map_or(fill, shading);
            for part in style.raw.all("w:tblStylePr") {
                parts.entry(part.attr("w:type").unwrap_or_default()).or_default().push(part);
            }
        }
        settings.child("w:tblBorders").inspect(|said| edges(said, &mut all));
        settings.child("w:tblCellMar").inspect(|said| margin(said, &mut margins));
        let wants = |name: &str, bit: u32, usual: bool| {
            let Some(look) = settings.child("w:tblLook") else { return usual };
            look.attr(name).map(|on| on == "1" || on == "true").or_else(|| u32::from_str_radix(look.attr("w:val")?, 16).ok().map(|bits| bits & bit != 0)).unwrap_or(usual)
        };
        let (first_row, first_column) = (wants("w:firstRow", 0x20, true), wants("w:firstColumn", 0x80, false));
        let (last_row, banded) = (wants("w:lastRow", 0x40, false), !wants("w:noHBand", 0x200, false));

        let mut found = Vec::new();
        rows_in(element, &mut found);
        let count = found.len();
        let mut columns: Vec<f64> = element.child("w:tblGrid").map(|grid| grid.all("w:gridCol").map(|column| points(column, "w:w").unwrap_or(0.0)).collect()).unwrap_or_default();
        let mut rows = Vec::new();
        for (index, own) in found.into_iter().enumerate() {
            let about = own.child("w:trPr");
            let height = about.and_then(|about| about.child("w:trHeight"));
            let skip = about.and_then(|about| about.child("w:gridBefore")).and_then(|skip| skip.number("w:val")).map_or(0, |skip| skip as usize).min(60);
            let mut cells = Vec::new();
            let mut list = Vec::new();
            cells_in(own, &mut list);
            let mut column = skip;
            for cell in list {
                let none = Element::new("w:tcPr");
                let about = cell.child("w:tcPr").unwrap_or(&none);
                let across = about.child("w:gridSpan").and_then(|span| span.number("w:val")).map_or(1, |span| (span as usize).clamp(1, 60));
                let under = about.child("w:vMerge").is_some_and(|merge| merge.attr("w:val") != Some("restart"));
                let mut names = Vec::new();
                if banded {
                    let row = if first_row { index.wrapping_sub(1) } else { index };
                    names.push(if row.is_multiple_of(2) { "band1Horz" } else { "band2Horz" });
                }
                names.extend((first_column && column == 0).then_some("firstCol"));
                names.extend((last_row && index + 1 == count).then_some("lastRow"));
                names.extend((first_row && index == 0).then_some("firstRow"));
                let mut inner = around.clone();
                let (mut own_edges, mut behind) = (all.clone(), fill);
                for part in names.iter().filter_map(|name| parts.get(name)).flatten() {
                    inner.run.extend(part.child("w:rPr").cloned());
                    inner.para.extend(part.child("w:pPr").cloned());
                    part.at("w:tcPr/w:tcBorders").inspect(|said| edges(said, &mut own_edges));
                    behind = part.at("w:tcPr/w:shd").map_or(behind, shading);
                }
                behind = about.child("w:shd").map_or(behind, |said| shading(said).or(behind));
                let mut looks = CellLook { margins, behind, ..CellLook::default() };
                about.child("w:tcMar").inspect(|said| margin(said, &mut looks.margins));
                let mut direct: [Option<Option<Edge>>; 6] = Default::default();
                about.child("w:tcBorders").inspect(|said| edges(said, &mut direct));
                // The edges inside a table are said once for all of them.
                let outside = [index == 0, index + 1 == count, column == 0, columns.len() <= column + across];
                for (side, slot) in looks.edges.iter_mut().enumerate() {
                    let inside = if side < 2 { 4 } else { 5 };
                    *slot = direct[side].clone().or_else(|| own_edges[if outside[side] { side } else { inside }].clone()).flatten();
                }
                looks.middle = match about.child("w:vAlign").and_then(|align| align.attr("w:val")) {
                    Some("center") => Align::Middle,
                    Some("bottom") => Align::Right,
                    _ => Align::Left,
                };
                let mut story = self.blocks(cell, &inner);
                if paths(&story).is_empty() {
                    story.push(Rc::new(Block::Para(self.para(&Element::new("w:p"), &inner))));
                }
                let wide = about.child("w:tcW").filter(|wide| wide.attr("w:type") != Some("pct")).and_then(|wide| points(wide, "w:w")).unwrap_or(0.0);
                while columns.len() < column + across {
                    columns.push(wide / across as f64);
                }
                column += across;
                cells.push(Cell { raw: about.clone(), story, across, under, looks });
            }
            if cells.is_empty() {
                return None;
            }
            let raw = Element { kids: own.kids.iter().filter(|kid| matches!(kid, Node::Element(kid) if matches!(kid.name.as_str(), "w:trPr" | "w:tblPrEx"))).cloned().collect(), ..Element::new("w:tr") };
            rows.push(TableRow { raw, cells, height: height.and_then(|height| points(height, "w:val")), exact: height.is_some_and(|height| height.attr("w:hRule") == Some("exact")), skip });
        }
        if rows.is_empty() {
            return None;
        }
        let known: Vec<f64> = columns.iter().copied().filter(|wide| *wide > 1.0).collect();
        let usual = if known.is_empty() { 450.0 / columns.len() as f64 } else { known.iter().sum::<f64>() / known.len() as f64 };
        columns.iter_mut().filter(|wide| **wide <= 1.0).for_each(|wide| *wide = usual);
        let raw = element.elements().filter(|kid| matches!(kid.name.as_str(), "w:tblPr" | "w:tblGrid")).cloned().collect();
        let align = match settings.child("w:jc").and_then(|align| align.attr("w:val")) {
            Some("center") => Align::Middle,
            Some("right" | "end") => Align::Right,
            _ => Align::Left,
        };
        let left = settings.child("w:tblInd").and_then(|left| points(left, "w:w")).unwrap_or(0.0) - margins[2];
        Some(Table { raw, columns, rows, came: Some(Rc::new(element.clone())), left, align })
    }

    /// Gives every paragraph in a list its number or its dot.
    pub fn number(&self, story: &mut Story) {
        let mut counts: HashMap<u32, [u32; 9]> = HashMap::new();
        for path in paths(story) {
            let Some(para) = crate::story::para(story, &path) else { continue };
            let label = para.shape.list.and_then(|(list, level)| self.label(list, usize::from(level.min(8)), para, &mut counts));
            let same = match (&label, &para.shape.label) {
                (None, None) => true,
                (Some((text, look, numbered)), Some((old, old_look))) => text == old.as_ref() && look == old_look && *numbered == para.shape.numbered,
                _ => false,
            };
            if !same {
                set_label(story, &path, label);
            }
        }
    }

    fn label(&self, list: u32, level: usize, para: &Para, counts: &mut HashMap<u32, [u32; 9]>) -> Option<(String, Look, bool)> {
        let levels = self.lists.get(&list)?;
        let own = levels.get(level)?;
        let counts = counts.entry(list).or_insert_with(|| std::array::from_fn(|level| levels.get(level).map_or(1, |level| level.start).saturating_sub(1)));
        counts[level] += 1;
        for deeper in level + 1..9 {
            counts[deeper] = levels.get(deeper).map_or(1, |level| level.start).saturating_sub(1);
        }
        let mut look = para.end.look.clone();
        self.run(&mut look, &own.run);
        look.underline = false;
        if own.kind == "bullet" {
            let symbol = own.text.chars().next().map(|c| if look.font.starts_with("Courier") && c == 'o' { '○' } else { crate::fonts::plain_symbol(c) }).unwrap_or('•');
            // The dot of some letters is too small to see.
            look.font = "Arial".into();
            return Some((symbol.to_string(), look, false));
        }
        let mut text = String::new();
        let mut letters = own.text.chars().peekable();
        while let Some(c) = letters.next() {
            let which = (c == '%').then(|| letters.peek().and_then(|digit| digit.to_digit(10))).flatten();
            let Some(which) = which.filter(|which| (1..=9).contains(which)) else {
                text.push(c);
                continue;
            };
            letters.next();
            let number = counts[which as usize - 1].max(u32::from(which as usize <= level));
            let kind = levels.get(which as usize - 1).map_or("decimal", |level| level.kind.as_str());
            text.push_str(&match kind {
                "lowerLetter" => in_letters(number),
                "upperLetter" => in_letters(number).to_uppercase(),
                "lowerRoman" => in_roman(number),
                "upperRoman" => in_roman(number).to_uppercase(),
                "decimalZero" => format!("{number:02}"),
                "none" => String::new(),
                _ => number.to_string(),
            });
        }
        (own.kind != "none" || !text.is_empty()).then_some((text, look, true))
    }

    /// Whether a list has numbers, or dots.
    pub fn is_numbered(&self, list: u32, level: u8) -> Option<bool> {
        self.lists.get(&list)?.get(usize::from(level)).map(|level| level.kind != "bullet")
    }

    pub fn read_lists(&mut self, numbering: &Element) {
        self.lists = lists(numbering);
    }

    pub fn read_styles(&mut self, styles: &Element) {
        self.styles.clear();
        self.learn(styles);
    }
}

/// Without marking the paragraph as changed, because nothing in the file is.
fn set_label(story: &mut Story, path: &[usize], label: Option<(String, Look, bool)>) {
    let [index, rest @ ..] = path else { return };
    let Some(block) = story.get_mut(*index) else { return };
    match (Rc::make_mut(block), rest) {
        (Block::Para(para), []) => {
            para.shape.numbered = label.as_ref().is_some_and(|(.., numbered)| *numbered);
            para.shape.label = label.map(|(text, look, _)| (text.into(), look));
        }
        (Block::Table(table), [row, cell, rest @ ..]) => {
            if let Some(cell) = table.rows.get_mut(*row).and_then(|row| row.cells.get_mut(*cell)) {
                set_label(&mut cell.story, rest, label);
            }
        }
        _ => {}
    }
}

fn rows_in<'a>(element: &'a Element, found: &mut Vec<&'a Element>) {
    for kid in element.elements() {
        match kid.name.as_str() {
            "w:tr" => found.push(kid),
            "w:sdt" | "w:sdtContent" | "w:ins" | "w:customXml" => rows_in(kid, found),
            _ => {}
        }
    }
}

fn cells_in<'a>(element: &'a Element, found: &mut Vec<&'a Element>) {
    for kid in element.elements() {
        match kid.name.as_str() {
            "w:tc" => found.push(kid),
            "w:sdt" | "w:sdtContent" | "w:ins" | "w:customXml" => cells_in(kid, found),
            _ => {}
        }
    }
}

fn lists(numbering: &Element) -> HashMap<u32, Vec<Level>> {
    let level = |raw: &Element| {
        let said = |name: &str| raw.child(name).and_then(|child| child.attr("w:val"));
        Level {
            kind: said("w:numFmt").unwrap_or("decimal").into(),
            text: said("w:lvlText").unwrap_or_default().into(),
            start: said("w:start").and_then(|start| start.parse().ok()).unwrap_or(1),
            para: raw.child("w:pPr").cloned().unwrap_or_default(),
            run: raw.child("w:rPr").cloned().unwrap_or_default(),
        }
    };
    let kinds: HashMap<&str, Vec<Level>> = numbering.all("w:abstractNum").filter_map(|kind| Some((kind.attr("w:abstractNumId")?, kind.all("w:lvl").map(level).collect()))).collect();
    let mut lists = HashMap::new();
    for list in numbering.all("w:num") {
        let Some(id) = list.number("w:numId") else { continue };
        let Some(mut levels) = list.child("w:abstractNumId").and_then(|kind| kind.attr("w:val")).and_then(|kind| kinds.get(kind)).cloned() else { continue };
        for change in list.all("w:lvlOverride") {
            let Some(own) = change.number("w:ilvl").and_then(|at| levels.get_mut(at as usize)) else { continue };
            if let Some(new) = change.child("w:lvl") {
                *own = level(new);
            }
            if let Some(start) = change.child("w:startOverride").and_then(|start| start.number("w:val")) {
                own.start = start as u32;
            }
        }
        lists.insert(id as u32, levels);
    }
    lists
}

/// A paragraph that is being read.
struct Reading<'a> {
    book: &'a Book,
    base: Look,
    letters: Vec<Letter>,
    beside: Vec<Rc<Beside>>,
    /// Fields that are open: what each works out, and whether its answer has begun.
    field: Vec<(String, bool)>,
    /// The last way letters looked, which the next nearly always shares.
    last: Option<Rc<Style>>,
}

impl Reading<'_> {
    fn add(&mut self, element: &Element, inside: Option<&Rc<Element>>) {
        for kid in element.elements() {
            match kid.name.as_str() {
                "w:pPr" | "w:proofErr" | "w:lastRenderedPageBreak" => {}
                "w:r" => self.run(kid, inside),
                "w:hyperlink" | "w:ins" | "w:smartTag" | "w:sdt" | "w:fldSimple" | "w:moveTo" | "w:customXml" | "w:dir" | "w:bdo" => {
                    let instruction = kid.attr("w:instr").unwrap_or_default().to_owned();
                    if self.book.works_out && self.worked(&instruction, kid.find("w:rPr")) {
                        continue;
                    }
                    let mut shell = kid.clone();
                    let hold = if kid.name == "w:sdt" { shell.child_mut("w:sdtContent") } else { Some(&mut shell) };
                    let Some(hold) = hold else {
                        self.kept(kid.clone(), inside);
                        continue;
                    };
                    let content = Element { kids: std::mem::replace(&mut hold.kids, vec![Node::Element(Element::new(HERE))]), ..Element::default() };
                    let shell = match inside {
                        Some(outer) => filled(outer, vec![Node::Element(shell)]),
                        None => shell,
                    };
                    self.add(&content, Some(&Rc::new(shell)));
                }
                _ => self.kept(kid.clone(), inside),
            }
        }
    }

    fn kept(&mut self, raw: Element, inside: Option<&Rc<Element>>) {
        self.thing(raw, inside, Thing::Kept, self.base.clone());
    }

    fn thing(&mut self, raw: Element, inside: Option<&Rc<Element>>, thing: Thing, look: Look) {
        self.letters.push(Letter { c: THING, style: Rc::new(Style { raw, inside: inside.cloned(), look, thing: Some(thing) }) });
    }

    /// Puts in a number of pages. Returns whether this is about one.
    fn worked(&mut self, instruction: &str, run: Option<&Element>) -> bool {
        let worked = match instruction.split_whitespace().next() {
            Some("PAGE") => Worked::Page,
            Some("NUMPAGES" | "SECTIONPAGES") => Worked::Pages,
            _ => return false,
        };
        let look = run.map_or_else(|| self.base.clone(), |run| self.book.letters_look(&self.base, run));
        self.thing(Element::new("w:r"), None, Thing::Worked(worked), look);
        true
    }

    fn run(&mut self, run: &Element, inside: Option<&Rc<Element>>) {
        let raw = run.child("w:rPr").cloned().unwrap_or_else(|| Element::new("w:rPr"));
        let same = self.last.clone().filter(|last| last.raw == raw && last.inside.as_ref() == inside);
        let style = same.unwrap_or_else(|| Rc::new(Style { look: self.book.letters_look(&self.base, &raw), raw: raw.clone(), inside: inside.cloned(), thing: None }));
        self.last = Some(style.clone());
        let answer = self.book.works_out && self.field.iter().any(|(what, begun)| *begun && matches!(what.split_whitespace().next(), Some("PAGE" | "NUMPAGES" | "SECTIONPAGES")));
        let alone = |kid: &Element| {
            let mut run = Element::new("w:r");
            if !raw.kids.is_empty() {
                run.push(raw.clone());
            }
            run.push(kid.clone());
            run
        };
        for kid in run.elements() {
            let mut letter = |c: char| {
                if !answer {
                    self.letters.push(Letter { c, style: style.clone() });
                }
            };
            match kid.name.as_str() {
                "w:rPr" | "w:lastRenderedPageBreak" => {}
                "w:t" => kid.text().chars().filter(|c| *c != THING).map(|c| if matches!(c, '\n' | '\r' | '\t') { ' ' } else { c }).for_each(letter),
                "w:tab" => letter('\t'),
                "w:cr" => letter(LINE),
                "w:br" => letter(if kid.attr("w:type") == Some("page") { PAGE } else { LINE }),
                "w:noBreakHyphen" => letter('\u{2011}'),
                "w:softHyphen" => letter('\u{ad}'),
                "w:sym" => letter(kid.attr("w:char").and_then(|code| u32::from_str_radix(code, 16).ok()).and_then(char::from_u32).unwrap_or('•')),
                "w:fldChar" => {
                    match kid.attr("w:fldCharType") {
                        Some("begin") => self.field.push(Default::default()),
                        Some("separate") => {
                            if let Some((_, begun)) = self.field.last_mut() {
                                *begun = true;
                            }
                        }
                        Some("end") => {
                            if let Some((what, _)) = self.field.pop().filter(|_| self.book.works_out) {
                                self.worked(&what, Some(&raw));
                            }
                        }
                        _ => {}
                    }
                    self.kept(alone(kid), inside);
                }
                "w:instrText" => {
                    if let Some((what, _)) = self.field.last_mut() {
                        what.push_str(&kid.text());
                    }
                    self.kept(alone(kid), inside);
                }
                "w:footnoteReference" | "w:endnoteReference" => {
                    let number = 1 + self.letters.iter().filter(|letter| matches!(letter.style.thing, Some(Thing::Note(_)))).count() as u32;
                    self.thing(alone(kid), inside, Thing::Note(number), Look { raised: 0, ..style.look.clone() });
                }
                "w:drawing" | "w:pict" | "w:object" | "mc:AlternateContent" => self.drawing(kid, alone(kid), inside, &style.look),
                _ => self.kept(alone(kid), inside),
            }
        }
    }

    fn drawing(&mut self, element: &Element, raw: Element, inside: Option<&Rc<Element>>, look: &Look) {
        // Word says new things twice, the second time for older programs.
        let said = if element.name == "mc:AlternateContent" { element.child("mc:Choice").and_then(|choice| choice.child("w:drawing")).or_else(|| element.child("mc:Fallback").and_then(|other| other.elements().next())) } else { Some(element) };
        let Some(said) = said else { return self.kept(raw, inside) };
        if said.name == "w:drawing" {
            if let Some(line) = said.child("wp:inline") {
                let size = extent(line).unwrap_or((100.0, 100.0));
                let (picture, crop) = self.found_picture(line);
                return self.thing(raw, inside, Thing::Picture { picture, size, crop }, look.clone());
            }
            if let Some(anchor) = said.child("wp:anchor") {
                let beside = self.anchored(anchor, raw);
                self.beside.push(Rc::new(beside));
                return;
            }
        }
        // The old way, which is still in many letters.
        let shape = said.find("v:shape").or_else(|| said.find("v:rect"));
        let size = shape.and_then(|shape| shape.attr("style")).map(old_size);
        match (said.find("v:imagedata").and_then(|image| image.attr("r:id")), size) {
            (Some(id), Some(size)) => self.thing(raw, inside, Thing::Picture { picture: self.book.picture(id), size, crop: [0.0; 4] }, look.clone()),
            _ => self.kept(raw, inside),
        }
    }

    fn found_picture(&self, element: &Element) -> (Option<Rc<Picture>>, [f64; 4]) {
        let Some(fill) = element.find("pic:blipFill") else {
            let chart = element.find("c:chart").and_then(|chart| chart.attr("r:id"));
            return (chart.and_then(|id| self.book.chart(id, extent(element).unwrap_or((300.0, 200.0)))), [0.0; 4]);
        };
        let picture = fill.child("a:blip").and_then(|blip| blip.attr("r:embed")).and_then(|id| self.book.picture(id));
        (picture, fill.child("a:srcRect").map(crop_of).unwrap_or_default())
    }

    fn anchored(&self, anchor: &Element, raw: Element) -> Beside {
        let place = |name: &str| {
            let said = anchor.child(name);
            let from = match said.and_then(|said| said.attr("relativeFrom")) {
                Some("page") => From::Page,
                Some("margin" | "leftMargin" | "topMargin") => From::Margin,
                Some("paragraph" | "line") => From::Para,
                _ => From::Column,
            };
            let align = said.and_then(|said| said.child("wp:align")).map(|align| match align.text().as_str() {
                "center" => Align::Middle,
                "right" | "bottom" | "outside" => Align::Right,
                _ => Align::Left,
            });
            let offset = said.and_then(|said| said.child("wp:posOffset")).and_then(|offset| offset.text().trim().parse::<f64>().ok()).unwrap_or(0.0) / 12700.0;
            Where { from, offset, align }
        };
        let wrap = if anchor.child("wp:wrapTopAndBottom").is_some() {
            Wrap::Below
        } else if anchor.elements().any(|kid| matches!(kid.name.as_str(), "wp:wrapSquare" | "wp:wrapTight" | "wp:wrapThrough")) {
            Wrap::Beside
        } else {
            Wrap::None
        };
        let far = |name: &str| anchor.number(name).unwrap_or(0.0) / 12700.0;
        let (picture, crop) = self.found_picture(anchor);
        let shape = anchor.find("wps:spPr");
        let fill = shape.and_then(|shape| shape.at("a:solidFill/a:srgbClr")).and_then(|said| said.attr("val")).and_then(colour);
        let edge = shape.and_then(|shape| shape.child("a:ln")).filter(|line| line.child("a:noFill").is_none()).map(|line| Edge {
            width: line.number("w").unwrap_or(9525.0) / 12700.0,
            colour: line.at("a:solidFill/a:srgbClr").and_then(|said| said.attr("val")).and_then(colour).unwrap_or(BLACK),
            dash: line.child("a:prstDash").is_some_and(|dash| dash.attr("val") != Some("solid")),
        });
        let inside = if let Some(words) = anchor.find("w:txbxContent") {
            let mut story = self.book.blocks(words, &Around::default());
            self.book.number(&mut story);
            Inside::Words(story)
        } else if shape.is_some() && picture.is_none() {
            Inside::Nothing
        } else {
            Inside::Picture(picture, crop)
        };
        Beside {
            raw,
            inside,
            size: extent(anchor).unwrap_or((100.0, 100.0)),
            across: place("wp:positionH"),
            down: place("wp:positionV"),
            wrap,
            behind: anchor.attr("behindDoc").is_some_and(|on| on == "1" || on == "true"),
            room: [far("distT"), far("distB"), far("distL"), far("distR")],
            fill,
            edge,
        }
    }
}

pub fn crop_of(said: &Element) -> [f64; 4] {
    ["l", "t", "r", "b"].map(|side| said.number(side).unwrap_or(0.0) / 100_000.0)
}

fn extent(element: &Element) -> Option<(f64, f64)> {
    let said = element.child("wp:extent")?;
    Some((said.number("cx")? / 12700.0, said.number("cy")? / 12700.0)).filter(|(w, h)| *w > 0.0 && *h >= 0.0)
}

/// "width:120pt;height:2cm"
fn old_size(style: &str) -> (f64, f64) {
    let part = |wanted: &str| {
        let (_, value) = style.split(';').filter_map(|part| part.split_once(':')).find(|(name, _)| name.trim() == wanted)?;
        let value = value.trim();
        let number = value.trim_end_matches(char::is_alphabetic).parse::<f64>().ok()?;
        Some(number * match value.trim_start_matches(|c: char| !c.is_alphabetic()) {
            "in" => 72.0,
            "cm" => 28.35,
            "mm" => 2.835,
            "px" => 0.75,
            _ => 1.0,
        })
    };
    (part("width").unwrap_or(100.0), part("height").unwrap_or(100.0))
}

/// The same with these where the words go.
fn filled(shell: &Element, kids: Vec<Node>) -> Element {
    fn put(element: &mut Element, kids: &mut Option<Vec<Node>>) {
        if let Some(at) = element.kids.iter().position(|kid| matches!(kid, Node::Element(kid) if kid.name == HERE)) {
            if let Some(kids) = kids.take() {
                element.kids.splice(at..=at, kids);
            }
            return;
        }
        element.elements_mut().for_each(|kid| put(kid, kids));
    }
    let mut whole = shell.clone();
    put(&mut whole, &mut Some(kids));
    whole
}

// ---- Writing it back --------------------------------------------------------

pub fn written_para(para: &Para) -> Element {
    if let Some(came) = &para.came {
        return came.as_ref().clone();
    }
    let mut whole = Element::new("w:p");
    let mut raw = para.raw.clone();
    raw.remove("w:rPr");
    if !para.end.raw.kids.is_empty() {
        raw.put(para.end.raw.clone(), &PARA_ORDER);
    }
    if !raw.kids.is_empty() {
        whole.push(raw);
    }
    para.beside.iter().for_each(|beside| whole.push(beside.raw.clone()));
    let mut from = 0;
    while from < para.letters.len() {
        let inside = para.letters[from].style.inside.clone();
        let to = from + para.letters[from..].iter().take_while(|letter| letter.style.inside == inside).count();
        let kids = written_runs(&para.letters[from..to]);
        match inside {
            Some(shell) => whole.push(filled(&shell, kids)),
            None => whole.kids.extend(kids),
        }
        from = to;
    }
    whole
}

fn written_runs(letters: &[Letter]) -> Vec<Node> {
    let mut runs = Vec::new();
    let mut from = 0;
    while from < letters.len() {
        let style = &letters[from].style;
        if style.thing.is_some() {
            runs.push(Node::Element(style.raw.clone()));
            from += 1;
            continue;
        }
        let same = |letter: &&Letter| Rc::ptr_eq(&letter.style, style) || letter.style.thing.is_none() && letter.style.raw == style.raw;
        let to = from + letters[from..].iter().take_while(same).count();
        let mut run = Element::new("w:r");
        if !style.raw.kids.is_empty() {
            run.push(style.raw.clone());
        }
        let mut text = String::new();
        let finish = |text: &mut String, run: &mut Element| {
            if !text.is_empty() {
                run.push(Element::with("w:t", &[("xml:space", "preserve")]).saying(&std::mem::take(text)));
            }
        };
        for letter in &letters[from..to] {
            let other = match letter.c {
                '\t' => Element::new("w:tab"),
                LINE => Element::new("w:br"),
                PAGE => Element::with("w:br", &[("w:type", "page")]),
                '\u{2011}' => Element::new("w:noBreakHyphen"),
                '\u{ad}' => Element::new("w:softHyphen"),
                c => {
                    text.push(c);
                    continue;
                }
            };
            finish(&mut text, &mut run);
            run.push(other);
        }
        finish(&mut text, &mut run);
        runs.push(Node::Element(run));
        from = to;
    }
    runs
}

fn written_table(table: &Table) -> Element {
    if let Some(came) = &table.came {
        return came.as_ref().clone();
    }
    let mut whole = Element::new("w:tbl").holding(table.raw.iter().cloned());
    for row in &table.rows {
        let mut own = row.raw.clone();
        for cell in &row.cells {
            let mut one = Element::new("w:tc");
            if !cell.raw.kids.is_empty() {
                one.push(cell.raw.clone());
            }
            one.kids.extend(written(&cell.story));
            // A box has to end with a paragraph.
            if one.elements().next_back().is_none_or(|last| last.name != "w:p" && last.name != "w:sdt") {
                one.push(Element::new("w:p"));
            }
            own.push(one);
        }
        whole.push(own);
    }
    whole
}

pub fn written(story: &[Rc<Block>]) -> Vec<Node> {
    let mut open: Vec<(Element, Vec<Node>)> = Vec::new();
    let mut all = Vec::new();
    for block in story {
        let element = match block.as_ref() {
            Block::Para(para) => written_para(para),
            Block::Table(table) => written_table(table),
            Block::Kept(kept) if kept.name == OPEN => {
                if let Some(shell) = kept.elements().next() {
                    open.push((shell.clone(), std::mem::take(&mut all)));
                }
                continue;
            }
            Block::Kept(kept) if kept.name == CLOSE => {
                if let Some((shell, before)) = open.pop() {
                    let kids = std::mem::replace(&mut all, before);
                    all.push(Node::Element(filled(&shell, kids)));
                }
                continue;
            }
            Block::Kept(kept) => kept.clone(),
        };
        all.push(Node::Element(element));
    }
    while let Some((shell, before)) = open.pop() {
        let kids = std::mem::replace(&mut all, before);
        all.push(Node::Element(filled(&shell, kids)));
    }
    all
}

impl Dialect for Book {
    fn changed(&self, para: &Para, style: &Style, change: &Change) -> Style {
        if style.thing.is_some() {
            return style.clone();
        }
        let mut raw = style.raw.clone();
        raw.name = "w:rPr".into();
        let switch = |on: bool| if on { "1" } else { "0" };
        let mut put = |element: Element| raw.put(element, &RUN_ORDER);
        match change {
            Change::Bold(on) => put(Element::with("w:b", &[("w:val", switch(*on))])),
            Change::Italic(on) => put(Element::with("w:i", &[("w:val", switch(*on))])),
            Change::Underline(on) => put(Element::with("w:u", &[("w:val", if *on { "single" } else { "none" })])),
            Change::Size(size) => {
                let half = ((size * 2.0).round() as i64).to_string();
                put(Element::with("w:sz", &[("w:val", &half)]));
                put(Element::with("w:szCs", &[("w:val", &half)]));
            }
            Change::Font(name) => put(Element::with("w:rFonts", &[("w:ascii", name), ("w:hAnsi", name), ("w:cs", name)])),
            Change::Colour(colour) => put(Element::with("w:color", &[("w:val", &colour_name(*colour))])),
        }
        // The rest stays as it was, such as what a table says about it.
        let mut look = style.look.clone();
        if raw.child("w:rStyle").is_some() {
            look = self.letters_look(&self.worked_out(&para.raw, &Around::default()).1, &raw);
        } else {
            self.run(&mut look, &raw);
        }
        Style { raw, inside: style.inside.clone(), look, thing: None }
    }
}

/// Changes one thing that a paragraph says about itself.
pub fn say(para: &mut Para, element: Element) {
    para.raw.name = "w:pPr".into();
    para.raw.put(element, &PARA_ORDER);
}

pub fn unsay(para: &mut Para, name: &str) {
    para.raw.remove(name);
}

// ---- A new one ---------------------------------------------------------------

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

pub fn style_xml(name: &str) -> Option<&'static str> {
    Some(match name {
        "Title" => r#"<w:style xmlns:w="W" w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="120" w:after="200"/><w:jc w:val="center"/></w:pPr><w:rPr><w:b/><w:sz w:val="56"/><w:szCs w:val="56"/></w:rPr></w:style>"#,
        "Heading 1" => r#"<w:style xmlns:w="W" w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="40"/><w:szCs w:val="40"/></w:rPr></w:style>"#,
        "Normal" => r#"<w:style xmlns:w="W" w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>"#,
        _ => return None,
    })
}

/// The two lists that the buttons make: 0 is dots and 1 is numbers.
pub fn list_xml(numbers: bool, id: u32) -> Element {
    let mut list = Element::with("w:abstractNum", &[("w:abstractNumId", &id.to_string())]);
    list.push(Element::with("w:multiLevelType", &[("w:val", "hybridMultilevel")]));
    for level in 0..9_u32 {
        let (kind, text) = if numbers { ("decimal", format!("%{}.", level + 1)) } else { ("bullet", "•".to_owned()) };
        let one = |name: &str, value: &str| Element::with(name, &[("w:val", value)]);
        let indent = Element::with("w:ind", &[("w:left", &(720 * (level + 1)).to_string()), ("w:hanging", "360")]);
        list.push(Element::with("w:lvl", &[("w:ilvl", &level.to_string())]).holding([one("w:start", "1"), one("w:numFmt", kind), one("w:lvlText", &text), one("w:lvlJc", "left"), Element::new("w:pPr").holding([indent])]));
    }
    list
}

/// An A4 page with larger letters than Word would start with.
pub fn new() -> Pack {
    let mut pack = Pack::default();
    let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    pack.put("[Content_Types].xml", format!(r#"{xml}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/></Types>"#).into_bytes());
    pack.link("", "officeDocument", "word/document.xml", false);
    pack.put("word/document.xml", format!(r#"{xml}<w:document xmlns:w="{W}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><w:body><w:p/><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="567" w:footer="567" w:gutter="0"/></w:sectPr></w:body></w:document>"#).into_bytes());
    let styles = ["Normal", "Title", "Heading 1"].iter().filter_map(|name| style_xml(name)).map(|style| style.replace(" xmlns:w=\"W\"", "")).collect::<String>();
    pack.put("word/styles.xml", format!(r#"{xml}<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="28"/><w:szCs w:val="28"/><w:lang w:val="en-GB"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="288" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>{styles}</w:styles>"#).into_bytes());
    pack.put("word/numbering.xml", Element::with("w:numbering", &[("xmlns:w", W)]).write());
    pack.link("word/document.xml", "styles", "word/styles.xml", false);
    pack.link("word/document.xml", "numbering", "word/numbering.xml", false);
    pack
}

/// A picture on the line, in Word's own words.
pub fn picture_xml(id: &str, (wide, tall): (f64, f64), number: usize, words: &str) -> Element {
    let size = [("cx", ((wide * 12700.0) as i64).to_string()), ("cy", ((tall * 12700.0) as i64).to_string())];
    let size: Vec<(&str, &str)> = size.iter().map(|(name, value)| (*name, value.as_str())).collect();
    let number = number.to_string();
    let name = format!("Picture {number}");
    let about = |tag: &str| Element::with(tag, &[("id", &number), ("name", &name), ("descr", words)]);
    let picture = Element::with("pic:pic", &[("xmlns:pic", "http://schemas.openxmlformats.org/drawingml/2006/picture")]).holding([
        Element::new("pic:nvPicPr").holding([about("pic:cNvPr"), Element::new("pic:cNvPicPr")]),
        Element::new("pic:blipFill").holding([
            Element::with("a:blip", &[("xmlns:r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"), ("r:embed", id)]),
            Element::new("a:stretch").holding([Element::new("a:fillRect")]),
        ]),
        Element::new("pic:spPr").holding([
            Element::new("a:xfrm").holding([Element::with("a:off", &[("x", "0"), ("y", "0")]), Element::with("a:ext", &size)]),
            Element::with("a:prstGeom", &[("prst", "rect")]).holding([Element::new("a:avLst")]),
        ]),
    ]);
    let graphic = Element::with("a:graphic", &[("xmlns:a", "http://schemas.openxmlformats.org/drawingml/2006/main")]).holding([Element::with("a:graphicData", &[("uri", "http://schemas.openxmlformats.org/drawingml/2006/picture")]).holding([picture])]);
    let line = Element::with("wp:inline", &[("xmlns:wp", "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"), ("distT", "0"), ("distB", "0"), ("distL", "0"), ("distR", "0")]);
    Element::new("w:r").holding([Element::new("w:drawing").holding([line.holding([Element::with("wp:extent", &size), about("wp:docPr"), graphic])])])
}
