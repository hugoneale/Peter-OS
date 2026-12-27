//! Slides as their file has them, and what is on each one once the slide, its
//! layout and its master have all had their say.

use crate::{
    canvas::{Area, BLACK, Canvas, Colour, Picture, WHITE},
    chart,
    colours::{Theme, lit, mixed},
    docx::colour_name,
    flow::{self, Known, Laid},
    pack::{Pack, Trouble},
    shapes,
    story::{Block, Cell, Change, Dialect, Para, Story, Table, TableRow, paths},
    text::{Align, Edge, LINE, Letter, Look, Shape, Spacing, Stop, Style, THING, Tab, in_letters, in_roman, missing},
    words::CellLook,
    xml::{Element, Node},
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub const EMU: f64 = 12_700.0;

#[derive(Clone)]
pub struct Slide {
    pub part: Rc<str>,
    pub root: Rc<Element>,
    pub layout: Rc<str>,
    /// Not shown when all of them are.
    pub hidden: bool,
}

/// A layout with its master.
struct Behind {
    layout: Element,
    master: Element,
    master_part: Rc<str>,
    theme: Theme,
}

pub struct Deck {
    pub pack: Pack,
    main: String,
    pub root: Element,
    pub slides: Vec<Slide>,
    came: Vec<Slide>,
    pub size: (f64, f64),
    behind: RefCell<HashMap<Rc<str>, Rc<Behind>>>,
    pictures: RefCell<HashMap<String, Option<Rc<Picture>>>>,
}

/// How the words of a box keep to its place.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fit {
    Free,
    /// The letters get smaller.
    Shrink,
    /// The box gets taller.
    Grow,
}

pub enum Kind {
    Words,
    Table,
    Picture(Option<Rc<Picture>>, [f64; 4]),
    Chart(Option<Rc<Element>>),
    Other,
}

/// Something on a slide.
pub struct Item {
    /// Where its element is in the slide, step by step.
    pub path: Vec<usize>,
    pub kind: Kind,
    pub area: Area,
    pub turn: f64,
    pub flip: (bool, bool),
    /// What kind of place in the layout it fills.
    pub place: Option<String>,
    pub name: String,
    about: Option<Element>,
    fill: Option<Colour>,
    edge: Option<Edge>,
    picture: Option<(Rc<Picture>, [f64; 4])>,
    pub story: Story,
    /// The same with letters as small as they have to be.
    pub shown: Story,
    pub laid: Laid,
    pub fit: Fit,
    pub shrunk: f64,
    /// Left, top, right and bottom, round the words.
    pub room: [f64; 4],
    theme: Rc<Theme>,
}

impl Item {
    pub fn is_words(&self) -> bool {
        matches!(self.kind, Kind::Words | Kind::Table)
    }

    pub fn is_empty(&self) -> bool {
        matches!(self.kind, Kind::Words) && paths(&self.story).iter().all(|path| crate::story::para(&self.story, path).is_none_or(Para::is_empty))
    }

    /// What to say on an empty place, for somebody who has not filled it yet.
    pub fn prompt(&self) -> Option<&'static str> {
        if !self.is_empty() {
            return None;
        }
        Some(match self.place.as_deref()? {
            "title" | "ctrTitle" => "Type a title here",
            "subTitle" => "Type a few more words here",
            "dt" | "ftr" | "sldNum" => return None,
            _ => "Type here",
        })
    }

    pub fn says(&self) -> &'static str {
        match (&self.kind, self.place.as_deref()) {
            (Kind::Picture(..), _) => "Picture",
            (Kind::Chart(_), _) => "Chart",
            (Kind::Table, _) => "Table",
            (Kind::Other, _) => "Drawing",
            (_, Some("title" | "ctrTitle")) => "Title",
            (_, Some("subTitle")) => "Words under the title",
            _ => "Words",
        }
    }
}

fn emu(element: &Element, name: &str) -> Option<f64> {
    element.number(name).map(|value| value / EMU)
}

/// The master calls some places by another name.
fn on_master(kind: &str) -> &str {
    match kind {
        "ctrTitle" | "title" => "title",
        "dt" | "ftr" | "sldNum" => kind,
        _ => "body",
    }
}

fn place_of(shape: &Element) -> Option<(String, Option<String>)> {
    let place = shape.elements().find_map(|about| about.at("p:nvPr/p:ph"))?;
    Some((place.attr("type").unwrap_or("obj").into(), place.attr("idx").map(Into::into)))
}

fn about(shape: &Element) -> Option<&Element> {
    shape.child("p:spPr").or_else(|| shape.child("p:grpSpPr"))
}

/// The things in a group or on a slide, with those that newer files say twice
/// only once.
fn things(tree: &Element) -> Vec<(Vec<usize>, &Element)> {
    let mut all = Vec::new();
    for (index, kid) in tree.kids.iter().enumerate() {
        let Node::Element(element) = kid else { continue };
        if element.name == "mc:AlternateContent" {
            let pick = element.kids.iter().enumerate().filter_map(|(at, kid)| if let Node::Element(kid) = kid { Some((at, kid)) } else { None }).max_by_key(|(_, kid)| kid.name == "mc:Fallback" && !kid.kids.is_empty());
            if let Some((at, pick)) = pick {
                all.extend(things(pick).into_iter().map(|(path, element)| ([vec![index, at], path].concat(), element)));
            }
        } else {
            all.push((vec![index], element));
        }
    }
    all
}

pub fn at_path<'a>(root: &'a Element, path: &[usize]) -> Option<&'a Element> {
    path.iter().try_fold(root, |element, at| if let Some(Node::Element(kid)) = element.kids.get(*at) { Some(kid) } else { None })
}

pub fn at_path_mut<'a>(root: &'a mut Element, path: &[usize]) -> Option<&'a mut Element> {
    path.iter().try_fold(root, |element, at| if let Some(Node::Element(kid)) = element.kids.get_mut(*at) { Some(kid) } else { None })
}

impl Deck {
    pub fn read(pack: Pack) -> Result<Self, Trouble> {
        let main = pack.linked("", "officeDocument").filter(|name| pack.has(name)).or_else(|| pack.has("ppt/presentation.xml").then(|| "ppt/presentation.xml".to_owned())).ok_or(Trouble::Other)?;
        let root = pack.xml(&main).filter(|root| root.name == "p:presentation").ok_or(Trouble::Damaged)?;
        let links = pack.links(&main);
        let mut slides = Vec::new();
        for id in root.child("p:sldIdLst").map(|list| list.all("p:sldId").collect::<Vec<_>>()).unwrap_or_default() {
            let Some(link) = id.attr("r:id").and_then(|id| links.iter().find(|link| link.id == id)) else { continue };
            let own = pack.xml(&link.to).ok_or(Trouble::Damaged)?;
            let layout = pack.linked(&link.to, "slideLayout").ok_or(Trouble::Damaged)?;
            slides.push(Slide { part: link.to.as_str().into(), hidden: own.attr("show") == Some("0"), root: Rc::new(own), layout: layout.into() });
        }
        let size = root.child("p:sldSz").map_or((720.0, 540.0), |size| (emu(size, "cx").unwrap_or(720.0), emu(size, "cy").unwrap_or(540.0)));
        let mut deck = Self { pack, main, root, came: slides.clone(), slides, size: (size.0.clamp(50.0, 5000.0), size.1.clamp(50.0, 5000.0)), behind: RefCell::default(), pictures: RefCell::default() };
        if deck.slides.is_empty() {
            deck.add(0, "title").ok_or(Trouble::Damaged)?;
        }
        Ok(deck)
    }

    fn behind(&self, layout: &Rc<str>) -> Rc<Behind> {
        if let Some(known) = self.behind.borrow().get(layout) {
            return known.clone();
        }
        let own = self.pack.xml(layout).unwrap_or_else(|| Element::new("p:sldLayout"));
        let master_part = self.pack.linked(layout, "slideMaster").unwrap_or_default();
        let master = self.pack.xml(&master_part).unwrap_or_else(|| Element::new("p:sldMaster"));
        let theme = Theme::read(self.pack.linked(&master_part, "theme").and_then(|part| self.pack.xml(&part)).as_ref());
        let theme = match own.at("p:clrMapOvr/a:overrideClrMapping").or(master.child("p:clrMap")) {
            Some(map) => theme.with_names(map),
            None => theme,
        };
        let made = Rc::new(Behind { layout: own, master, master_part: master_part.into(), theme });
        self.behind.borrow_mut().insert(layout.clone(), made.clone());
        made
    }

    fn picture(&self, part: &str, id: &str) -> Option<Rc<Picture>> {
        let to = self.pack.links(part).into_iter().find(|link| link.id == id && !link.outside)?.to;
        self.pictures.borrow_mut().entry(to).or_insert_with_key(|to| self.pack.part(to).and_then(Picture::read).map(Rc::new)).clone()
    }

    /// Every layout of the master that this slide has, with its kind.
    fn layouts(&self, like: &Rc<str>) -> Vec<(String, Rc<str>)> {
        let master = self.behind(like).master_part.clone();
        let links = self.pack.links(&master);
        let order: Vec<String> = self.pack.xml(&master).and_then(|master| Some(master.child("p:sldLayoutIdLst")?.elements().filter_map(|id| id.attr("r:id").map(str::to_owned)).collect())).unwrap_or_default();
        order.iter().filter_map(|id| links.iter().find(|link| link.id == *id)).filter_map(|link| Some((self.pack.xml(&link.to)?.attr("type").unwrap_or("cust").to_owned(), Rc::from(link.to.as_str())))).collect()
    }

    /// The layout that is most like the one that is asked for.
    pub fn layout_like(&self, like: Option<&Rc<str>>, kind: &str) -> Option<Rc<str>> {
        let first = || {
            let master = self.pack.links(&self.main).into_iter().find(|link| link.kind == "slideMaster")?.to;
            self.pack.linked(&master, "slideLayout").map(Rc::from)
        };
        let like = like.cloned().or_else(first)?;
        let all = self.layouts(&like);
        let others: &[&str] = match kind {
            "obj" => &["obj", "tx", "objTx", "txObj"],
            "twoObj" => &["twoObj", "twoColTx", "twoTxTwoObj"],
            kind => &[kind],
        };
        others.iter().find_map(|kind| all.iter().find(|(own, _)| own == kind)).map(|(_, part)| part.clone())
    }

    /// Puts in a new slide, and gives its number.
    pub fn add(&mut self, at: usize, kind: &str) -> Option<usize> {
        let like = self.slides.get(at.saturating_sub(1)).map(|slide| slide.layout.clone());
        let layout = self.layout_like(like.as_ref(), kind).or_else(|| like.clone()).or_else(|| self.layout_like(None, "title"))?;
        let part = self.pack.unused("ppt/slides/slide", "xml");
        let mut root = Element::with("p:sld", &[("xmlns:a", "http://schemas.openxmlformats.org/drawingml/2006/main"), ("xmlns:r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"), ("xmlns:p", "http://schemas.openxmlformats.org/presentationml/2006/main")]);
        root.push(Element::new("p:cSld").holding([Element::new("p:spTree").holding([
            Element::new("p:nvGrpSpPr").holding([Element::with("p:cNvPr", &[("id", "1"), ("name", "")]), Element::new("p:cNvGrpSpPr"), Element::new("p:nvPr")]),
            Element::new("p:grpSpPr"),
        ])]));
        root.push(Element::new("p:clrMapOvr").holding([Element::new("a:masterClrMapping")]));
        self.fill_places(&mut root, &layout);
        self.pack.put(&part, root.write());
        self.pack.kind(&part, "application/vnd.openxmlformats-officedocument.presentationml.slide+xml");
        self.pack.link(&part, "slideLayout", &layout, false);
        let at = at.min(self.slides.len());
        self.slides.insert(at, Slide { part: part.into(), root: Rc::new(root), layout, hidden: false });
        Some(at)
    }

    pub fn copy(&mut self, at: usize) {
        let mut new = self.slides[at].clone();
        let part = self.pack.unused("ppt/slides/slide", "xml");
        self.pack.put(&part, new.root.write());
        self.pack.kind(&part, "application/vnd.openxmlformats-officedocument.presentationml.slide+xml");
        self.pack.copy_links(&new.part, &part);
        // What was said about the first one belongs to that one alone.
        for link in self.pack.links(&part).into_iter().filter(|link| matches!(link.kind.as_str(), "notesSlide" | "comments")) {
            self.pack.unlink(&part, &link.id);
        }
        new.part = part.into();
        self.slides.insert(at + 1, new);
    }

    /// Gives a slide every place that its layout has and it does not.
    fn fill_places(&self, root: &mut Element, layout: &Rc<str>) {
        let behind = self.behind(layout);
        let wanted: Vec<(String, Option<String>, String)> = behind
            .layout
            .at("p:cSld/p:spTree")
            .map(|tree| tree.all("p:sp").filter_map(|shape| {
                let (kind, idx) = place_of(shape)?;
                let name = shape.elements().find_map(|about| about.child("p:cNvPr")).and_then(|about| about.attr("name")).unwrap_or("Words").to_owned();
                (!matches!(kind.as_str(), "dt" | "ftr" | "sldNum" | "hdr" | "pic")).then_some((kind, idx, name))
            }).collect())
            .unwrap_or_default();
        let Some(tree) = root.at_mut("p:cSld/p:spTree") else { return };
        for (kind, idx, name) in wanted {
            if tree.elements().filter_map(place_of).any(|(own, own_idx)| own_idx == idx && on_master(&own) == on_master(&kind)) {
                continue;
            }
            let mut place = Element::new("p:ph");
            if kind != "obj" {
                place.set("type", kind);
            }
            if let Some(idx) = idx {
                place.set("idx", idx);
            }
            let id = next_id(tree);
            tree.push(Element::new("p:sp").holding([
                Element::new("p:nvSpPr").holding([Element::with("p:cNvPr", &[("id", &id), ("name", &name)]), Element::new("p:cNvSpPr").holding([Element::with("a:spLocks", &[("noGrp", "1")])]), Element::new("p:nvPr").holding([place])]),
                Element::new("p:spPr"),
                Element::new("p:txBody").holding([Element::new("a:bodyPr"), Element::new("a:lstStyle"), Element::new("a:p").holding([Element::with("a:endParaRPr", &[("lang", "en-GB")])])]),
            ]));
        }
    }

    /// Gives a slide another layout. What is on it goes to the places that fit.
    pub fn set_layout(&mut self, at: usize, layout: Rc<str>) {
        let items = self.items(at);
        let mut root = self.slides[at].root.as_ref().clone();
        let behind = self.behind(&layout);
        let mut places: Vec<(String, Option<String>)> = behind.layout.at("p:cSld/p:spTree").map(|tree| tree.elements().filter_map(place_of).collect()).unwrap_or_default();
        let mut gone = Vec::new();
        for item in &items {
            let (Some(kind), Some(shape)) = (&item.place, at_path_mut(&mut root, &item.path)) else { continue };
            if matches!(kind.as_str(), "dt" | "ftr" | "sldNum") {
                continue;
            }
            if item.is_empty() {
                gone.push(item.path.clone());
                continue;
            }
            let fits = places.iter().position(|(own, _)| on_master(own) == on_master(kind)).or_else(|| (kind == "subTitle").then(|| places.iter().position(|(own, _)| on_master(own) == "body")).flatten());
            let about = shape.elements_mut().find_map(|about| about.child_mut("p:nvPr"));
            match (fits, about) {
                (Some(fits), Some(about)) => {
                    let (kind, idx) = places.remove(fits);
                    let mut place = Element::new("p:ph");
                    if kind != "obj" {
                        place.set("type", kind);
                    }
                    if let Some(idx) = idx {
                        place.set("idx", idx);
                    }
                    about.remove("p:ph");
                    about.kids.insert(0, Node::Element(place));
                    // It goes where the new layout has it.
                    if let Some(about) = shape.child_mut("p:spPr") {
                        about.remove("a:xfrm");
                    }
                }
                // There is no place for it, so it stays where it was.
                _ => set_area(shape, item.area),
            }
        }
        for path in gone.iter().rev() {
            if let (Some(last), Some(parent)) = (path.last(), at_path_mut(&mut root, &path[..path.len() - 1])) {
                parent.kids.remove(*last);
            }
        }
        self.fill_places(&mut root, &layout);
        self.slides[at].root = Rc::new(root);
        self.slides[at].layout = layout;
    }

    /// The colour or the picture that all of a slide is on.
    fn paper(&self, at: usize) -> (Colour, Option<Rc<Picture>>) {
        let slide = &self.slides[at];
        let behind = self.behind(&slide.layout);
        for (root, part) in [(slide.root.as_ref(), &slide.part), (&behind.layout, &slide.layout), (&behind.master, &behind.master_part)] {
            let Some(paper) = root.at("p:cSld/p:bg") else { continue };
            if let Some(about) = paper.child("p:bgPr") {
                let picture = about.at("a:blipFill/a:blip").and_then(|blip| blip.attr("r:embed")).and_then(|id| self.picture(part, id));
                return (filled(about, &behind.theme, None).flatten().unwrap_or(WHITE), picture);
            }
            if let Some(colour) = paper.child("p:bgRef").and_then(|says| behind.theme.inside(says, None)) {
                return (colour.0, None);
            }
        }
        (WHITE, None)
    }

    /// Everything on a slide itself, from the back to the front.
    pub fn items(&self, at: usize) -> Vec<Item> {
        let slide = &self.slides[at];
        let behind = self.behind(&slide.layout);
        let mut theme = behind.theme.clone();
        if let Some(map) = slide.root.at("p:clrMapOvr/a:overrideClrMapping") {
            theme = theme.with_names(map);
        }
        let reading = Reading { deck: self, part: &slide.part, behind: &behind, theme: Rc::new(theme), number: at + 1, on_slide: true };
        reading.tree(&slide.root)
    }

    /// What the layout and the master put behind every slide.
    fn items_behind(&self, at: usize) -> Vec<Item> {
        let slide = &self.slides[at];
        let behind = self.behind(&slide.layout);
        let shows = |root: &Element| root.attr("showMasterSp") != Some("0");
        let mut all = Vec::new();
        for (root, part, on) in [(&behind.master, &behind.master_part, shows(&behind.layout) && shows(&slide.root)), (&behind.layout, &slide.layout, shows(&slide.root))] {
            if on {
                let reading = Reading { deck: self, part, behind: &behind, theme: Rc::new(behind.theme.clone()), number: at + 1, on_slide: false };
                all.extend(reading.tree(root).into_iter().filter(|item| item.place.is_none()));
            }
        }
        all
    }

    /// Draws a slide. `editing` is the thing that is being typed in, if there is
    /// one, and `prompts` is whether empty places say what they are for.
    pub fn draw(&self, canvas: &mut dyn Canvas, at: usize, items: &[Item], editing: Option<usize>, prompts: bool) {
        let whole = [0.0, 0.0, self.size.0, self.size.1];
        let (colour, picture) = self.paper(at);
        canvas.rect(whole, colour);
        if let Some(picture) = picture {
            canvas.picture(&picture, whole, [0.0; 4]);
        }
        let page = (at + 1, self.slides.len());
        for item in self.items_behind(at) {
            item.draw(canvas, false, false, page);
        }
        for (index, item) in items.iter().enumerate() {
            item.draw(canvas, editing == Some(index), prompts, page);
        }
    }

    pub fn bytes(&self) -> Option<Vec<u8>> {
        let mut pack = self.pack.clone();
        let mut root = self.root.clone();
        let mut list = Element::new("p:sldIdLst");
        let links = pack.links(&self.main);
        let old: Vec<(String, String)> = root.child("p:sldIdLst").map(|list| list.all("p:sldId").filter_map(|id| Some((id.attr("r:id")?.to_owned(), id.attr("id")?.to_owned()))).collect()).unwrap_or_default();
        let mut next = old.iter().filter_map(|(_, id)| id.parse::<u32>().ok()).fold(255, u32::max);
        for slide in &self.slides {
            let same = self.came.iter().any(|came| came.part == slide.part && Rc::ptr_eq(&came.root, &slide.root));
            if !same {
                pack.put(&slide.part, slide.root.write());
            }
            if pack.linked(&slide.part, "slideLayout").as_deref() != Some(&slide.layout) {
                for link in pack.links(&slide.part).into_iter().filter(|link| link.kind == "slideLayout") {
                    pack.unlink(&slide.part, &link.id);
                }
                pack.link(&slide.part, "slideLayout", &slide.layout, false);
            }
            let link = pack.link(&self.main, "slide", &slide.part, false);
            let id = old.iter().find(|(own, _)| *own == link).map_or_else(
                || {
                    next += 1;
                    next.to_string()
                },
                |(_, id)| id.clone(),
            );
            list.push(Element::with("p:sldId", &[("id", &id), ("r:id", &link)]));
        }
        // Slides that were taken out, and new ones that were not kept.
        let kept = |part: &str| self.slides.iter().any(|slide| *slide.part == *part);
        for link in links.iter().filter(|link| link.kind == "slide" && !kept(&link.to)) {
            pack.unlink(&self.main, &link.id);
        }
        for part in pack.names("ppt/slides/slide") {
            if !kept(&part) {
                // What was written to go with it goes too.
                if let Some(notes) = pack.linked(&part, "notesSlide") {
                    pack.drop_part(&notes);
                }
                pack.drop_part(&part);
            }
        }
        let order = ["p:sldMasterIdLst", "p:notesMasterIdLst", "p:handoutMasterIdLst", "p:sldIdLst", "p:sldSz", "p:notesSz"];
        root.put(list, &order);
        // Groups of slides name them by number, and those may be gone.
        if self.slides.len() != self.came.len() || self.slides.iter().zip(&self.came).any(|(a, b)| a.part != b.part) {
            if let Some(more) = root.child_mut("p:extLst") {
                more.kids.retain(|kid| !matches!(kid, Node::Element(ext) if ext.elements().any(|own| own.name.ends_with(":sectionLst"))));
            }
            if root.child("p:extLst").is_some_and(|more| more.kids.is_empty()) {
                root.remove("p:extLst");
            }
        }
        pack.put(&self.main, root.write());
        pack.bytes()
    }

    /// What a slide is about, for a list of them.
    pub fn title(&self, at: usize) -> String {
        let Some(tree) = self.slides[at].root.at("p:cSld/p:spTree") else { return String::new() };
        let said = |shape: &Element| {
            let mut all = String::new();
            shape.each(&mut |element| match element.name.as_str() {
                "a:t" => all.push_str(&element.text()),
                "a:br" | "a:p" => all.push(' '),
                _ => {}
            });
            all.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let title = tree.all("p:sp").find(|shape| place_of(shape).is_some_and(|(kind, _)| on_master(&kind) == "title")).map(said).filter(|title| !title.is_empty());
        title.or_else(|| tree.all("p:sp").map(said).find(|words| !words.is_empty())).unwrap_or_default()
    }

    pub fn link(&self, at: usize, id: &str) -> Option<String> {
        self.pack.links(&self.slides[at].part).into_iter().find(|link| link.id == id && link.outside).map(|link| link.to)
    }
}

pub fn next_id(tree: &Element) -> String {
    let mut most: f64 = 1.0;
    tree.each(&mut |element| {
        if element.name.ends_with(":cNvPr") {
            most = most.max(element.number("id").unwrap_or(0.0));
        }
    });
    (most + 1.0).to_string()
}

/// Says where something is.
pub fn set_area(shape: &mut Element, [x, y, w, h]: Area) {
    let said = |value: f64| ((value * EMU).round() as i64).to_string();
    let (off, ext) = (Element::with("a:off", &[("x", &said(x)), ("y", &said(y))]), Element::with("a:ext", &[("cx", &said(w)), ("cy", &said(h))]));
    const PLACES: [&str; 4] = ["a:off", "a:ext", "a:chOff", "a:chExt"];
    let place = if shape.name == "p:graphicFrame" {
        shape.need("p:xfrm", &["p:nvGraphicFramePr", "p:xfrm", "a:graphic"])
    } else {
        let name = if shape.name == "p:grpSp" { "p:grpSpPr" } else { "p:spPr" };
        shape.need(name, &["p:nvSpPr", "p:nvPicPr", "p:nvCxnSpPr", "p:nvGrpSpPr", "p:blipFill", "p:spPr", "p:grpSpPr", "p:style", "p:txBody"]).need("a:xfrm", &["a:xfrm", "a:custGeom", "a:prstGeom", "a:noFill", "a:solidFill", "a:gradFill", "a:blipFill", "a:pattFill", "a:grpFill", "a:ln"])
    };
    place.put(off, &PLACES);
    place.put(ext, &PLACES);
}

/// What fills something. The outer one is whether anything is said about it.
fn filled(about: &Element, theme: &Theme, own: Option<Colour>) -> Option<Option<Colour>> {
    let solid = |(colour, shows): (Colour, f64)| (shows > 0.05).then(|| mixed(WHITE, colour, shows));
    for one in about.elements() {
        match one.name.as_str() {
            "a:noFill" => return Some(None),
            "a:solidFill" => return Some(theme.inside(one, own).and_then(solid)),
            "a:gradFill" => {
                // The colour in the middle of all of them.
                let stops: Vec<(Colour, f64)> = one.child("a:gsLst").map(|list| list.elements().filter_map(|stop| theme.inside(stop, own)).collect()).unwrap_or_default();
                let first = *stops.first()?;
                let last = *stops.last()?;
                return Some(solid((mixed(first.0, last.0, 0.5), first.1.max(last.1))));
            }
            "a:pattFill" => return Some(one.child("a:fgClr").and_then(|colour| theme.inside(colour, own)).and_then(|(colour, _)| solid((colour, 0.5)))),
            _ => {}
        }
    }
    None
}

fn edge_of(about: &Element, theme: &Theme, own: Option<Colour>) -> Option<Option<Edge>> {
    let line = about.child("a:ln")?;
    let width = emu(line, "w").unwrap_or(0.75).max(0.25);
    let colour = filled(line, theme, own)?;
    Some(colour.map(|colour| Edge { width, colour, dash: line.child("a:prstDash").is_some_and(|dash| dash.attr("val") != Some("solid")) }))
}

/// A dot or a number in front of a paragraph.
#[derive(Clone, Default)]
struct Bullet {
    kind: Option<Point>,
    font: Option<String>,
    colour: Option<Colour>,
    size: Option<f64>,
}

#[derive(Clone)]
enum Point {
    None,
    Sign(String),
    Number(String, u32),
}

/// Everything that says how the words of one box look, the last word last.
struct Says<'a> {
    lists: Vec<&'a Element>,
    theme: &'a Theme,
    colour: Option<Colour>,
    title: bool,
}

struct Around {
    shape: Shape,
    look: Look,
    bullet: Bullet,
}

impl Says<'_> {
    fn para(&self, around: &mut Around, about: &Element) {
        let shape = &mut around.shape;
        match about.attr("algn") {
            Some("ctr") => shape.align = Align::Middle,
            Some("r") => shape.align = Align::Right,
            Some("just" | "dist") => shape.align = Align::Both,
            Some(_) => shape.align = Align::Left,
            None => {}
        }
        for (name, slot) in [("marL", &mut shape.left), ("marR", &mut shape.right), ("indent", &mut shape.first)] {
            if let Some(value) = emu(about, name) {
                *slot = value;
            }
        }
        let spacing = |name: &str| {
            let says = about.child(name)?;
            says.child("a:spcPct").and_then(|part| part.attr("val")?.trim_end_matches('%').parse::<f64>().ok()).map(|part| (true, if part > 1000.0 { part / 100_000.0 } else { part / 100.0 })).or_else(|| says.child("a:spcPts").and_then(|points| points.number("val")).map(|points| (false, points / 100.0)))
        };
        match spacing("a:lnSpc") {
            Some((true, part)) => shape.spacing = Spacing::Times(part),
            Some((false, points)) => shape.spacing = Spacing::Exactly(points),
            None => {}
        }
        for (name, slot) in [("a:spcBef", &mut shape.before), ("a:spcAft", &mut shape.after)] {
            match spacing(name) {
                // Worked out from the letters later, and kept as less than nothing until then.
                Some((true, part)) => *slot = -part,
                Some((false, points)) => *slot = points,
                None => {}
            }
        }
        if let Some(tabs) = about.child("a:tabLst") {
            shape.tabs = tabs.all("a:tab").filter_map(|tab| Some(Tab { at: emu(tab, "pos")?, stop: match tab.attr("algn") { Some("ctr") => Stop::Middle, Some("r") => Stop::Right, _ => Stop::Left }, fill: None })).collect();
        }
        let bullet = &mut around.bullet;
        for one in about.elements() {
            match one.name.as_str() {
                "a:buNone" => bullet.kind = Some(Point::None),
                "a:buChar" => bullet.kind = Some(Point::Sign(one.attr("char").unwrap_or("•").into())),
                "a:buBlip" => bullet.kind = Some(Point::Sign("•".into())),
                "a:buAutoNum" => bullet.kind = Some(Point::Number(one.attr("type").unwrap_or("arabicPeriod").into(), one.number("startAt").unwrap_or(1.0) as u32)),
                "a:buFont" => bullet.font = one.attr("typeface").map(|name| self.theme.font(name).to_owned()),
                "a:buFontTx" => bullet.font = None,
                "a:buClr" => bullet.colour = self.theme.inside(one, None).map(|(colour, _)| colour),
                "a:buClrTx" => bullet.colour = None,
                "a:buSzPct" => bullet.size = one.number("val").map(|part| part / 100_000.0),
                _ => {}
            }
        }
        if let Some(run) = about.child("a:defRPr") {
            self.run(&mut around.look, run);
        }
    }

    fn run(&self, look: &mut Look, about: &Element) {
        run_look(look, about, self.theme);
    }

    /// How a paragraph on this level starts out.
    fn level(&self, level: usize) -> Around {
        let mut around = Around { shape: Shape::default(), look: Look { size: 18.0, font: self.theme.font("+mn-lt").into(), ..Look::default() }, bullet: Bullet::default() };
        if let Some(colour) = self.theme.named("tx1") {
            around.look.colour = colour;
        }
        if self.title {
            around.look.font = self.theme.font("+mj-lt").into();
        }
        let name = format!("a:lvl{}pPr", level + 1);
        for (index, list) in self.lists.iter().enumerate() {
            // A shape can bring its own colour, which only its own words come after.
            if let Some(colour) = self.colour.filter(|_| index + 1 == self.lists.len()) {
                around.look.colour = colour;
            }
            for about in ["a:defPPr", name.as_str()].iter().filter_map(|name| list.child(name)) {
                self.para(&mut around, about);
            }
        }
        around
    }

    fn read(&self, body: &Element, number: usize) -> Story {
        let mut story: Story = body.all("a:p").map(|para| Rc::new(Block::Para(self.read_para(para, number)))).collect();
        if story.is_empty() {
            story.push(Rc::new(Block::Para(self.read_para(&Element::new("a:p"), number))));
        }
        number_story(&mut story);
        story
    }

    fn read_para(&self, para: &Element, number: usize) -> Para {
        let raw = para.child("a:pPr").cloned().unwrap_or_else(|| Element::new("a:pPr"));
        let level = raw.number("lvl").unwrap_or(0.0).clamp(0.0, 8.0) as usize;
        let mut around = self.level(level);
        self.para(&mut around, &raw);
        let style = |about: Option<&Element>, inside: Option<Rc<Element>>| {
            let raw = about.cloned().unwrap_or_else(|| Element::with("a:rPr", &[("lang", "en-GB")]));
            let mut look = around.look.clone();
            self.run(&mut look, &raw);
            Rc::new(Style { raw: Element { name: "a:rPr".into(), ..raw }, inside, look, thing: None })
        };
        let mut letters: Vec<Letter> = Vec::new();
        for one in para.elements() {
            match one.name.as_str() {
                "a:r" | "a:fld" => {
                    let is_field = one.name == "a:fld";
                    let style = style(one.child("a:rPr"), is_field.then(|| Rc::new(Element { kids: Vec::new(), ..one.clone() })));
                    let said = one.child("a:t").map(Element::text).unwrap_or_default();
                    // The number of the slide is worked out, whatever the file says.
                    let said = if is_field && one.attr("type") == Some("slidenum") { number.to_string() } else { said };
                    letters.extend(said.chars().map(|c| Letter { c: if c == '\u{b}' { LINE } else { c }, style: style.clone() }));
                }
                "a:br" => letters.push(Letter { c: LINE, style: style(one.child("a:rPr"), None) }),
                _ => {}
            }
        }
        let end = match para.child("a:endParaRPr").or_else(|| para.all("a:r").last().and_then(|run| run.child("a:rPr"))) {
            Some(about) => style(Some(about), None),
            None => style(None, None),
        };
        let mut shape = around.shape.clone();
        let size = letters.iter().map(|letter| letter.style.look.size).fold(0.0, f64::max);
        let size = if size > 0.0 { size } else { end.look.size };
        for slot in [&mut shape.before, &mut shape.after] {
            if *slot < 0.0 {
                *slot *= -size * 1.2;
            }
        }
        let first = letters.first().map_or(&end.look, |letter| &letter.style.look).clone();
        let look = |sign: bool| Look {
            font: around.bullet.font.clone().filter(|_| sign).map_or_else(|| first.font.clone(), Into::into),
            colour: around.bullet.colour.unwrap_or(first.colour),
            size: first.size * around.bullet.size.unwrap_or(1.0),
            underline: false,
            strike: false,
            bold: first.bold && !sign,
            ..first.clone()
        };
        match &around.bullet.kind {
            Some(Point::Sign(sign)) => {
                shape.label = Some((sign.chars().map(crate::fonts::plain_symbol).collect::<String>().into(), look(true)));
                shape.list = Some((1, level as u8));
            }
            Some(Point::Number(kind, start)) => {
                // The number itself is put in once all of them are known.
                shape.label = Some((format!("{kind}/{start}").into(), look(false)));
                shape.list = Some((2, level as u8));
                shape.numbered = true;
            }
            _ => {}
        }
        // An empty line shows no dot.
        if letters.is_empty() && !shape.numbered {
            shape.label = None;
        }
        Para { letters, raw, shape, end, came: Some(Rc::new(para.clone())), beside: Vec::new() }
    }
}

fn run_look(look: &mut Look, about: &Element, theme: &Theme) {
    let on = |name: &str| about.attr(name).map(|on| on == "1" || on == "true");
    if let Some(size) = about.number("sz") {
        look.size = (size / 100.0).clamp(1.0, 4000.0);
    }
    look.bold = on("b").unwrap_or(look.bold);
    look.italic = on("i").unwrap_or(look.italic);
    if let Some(kind) = about.attr("u") {
        look.underline = kind != "none";
    }
    if let Some(kind) = about.attr("strike") {
        look.strike = kind != "noStrike";
    }
    if let Some(raised) = about.number("baseline") {
        look.raised = if raised > 0.0 { 1 } else { -i8::from(raised < 0.0) };
    }
    if let Some(kind) = about.attr("cap") {
        (look.capitals, look.small_capitals) = (kind == "all", kind == "small");
    }
    if let Some(name) = about.child("a:latin").and_then(|font| font.attr("typeface")) {
        look.font = theme.font(name).into();
    }
    if let Some(Some(colour)) = filled(about, theme, None) {
        look.colour = colour;
    }
    if about.child("a:hlinkClick").is_some_and(|link| link.attr("r:id").is_some_and(|id| !id.is_empty())) {
        look.underline = true;
        look.colour = theme.named("hlink").unwrap_or(look.colour);
    }
}

/// Puts the right number in front of each line of a list.
fn number_story(story: &mut Story) {
    let mut counts: [Option<u32>; 9] = [None; 9];
    for block in story {
        let Block::Para(para) = block.as_ref() else { continue };
        let level = para.shape.list.map_or(0, |(_, level)| usize::from(level));
        if !para.shape.numbered {
            counts[level..].fill(None);
            continue;
        }
        if para.letters.is_empty() {
            continue;
        }
        let Some((says, look)) = para.shape.label.clone() else { continue };
        let Some((kind, start)) = says.split_once('/') else { continue };
        let number = counts[level].map_or_else(|| start.parse().unwrap_or(1), |last| last + 1);
        counts[level] = Some(number);
        counts[level + 1..].fill(None);
        let text = if kind.starts_with("alphaLc") { in_letters(number) } else if kind.starts_with("alphaUc") { in_letters(number).to_uppercase() } else if kind.starts_with("romanLc") { in_roman(number) } else if kind.starts_with("romanUc") { in_roman(number).to_uppercase() } else { number.to_string() };
        let text = if kind.ends_with("ParenBoth") { format!("({text})") } else if kind.ends_with("ParenR") { format!("{text})") } else if kind.ends_with("Plain") { text } else { format!("{text}.") };
        if let Block::Para(para) = Rc::make_mut(block) {
            para.shape.label = Some((text.into(), look));
        }
    }
}

struct Reading<'a> {
    deck: &'a Deck,
    part: &'a Rc<str>,
    behind: &'a Behind,
    theme: Rc<Theme>,
    number: usize,
    on_slide: bool,
}

/// From places in a group to places on the slide.
#[derive(Clone, Copy)]
struct Map {
    x: f64,
    y: f64,
    across: f64,
    down: f64,
}

impl Reading<'_> {
    fn tree(&self, root: &Element) -> Vec<Item> {
        let mut all = Vec::new();
        let Some(sheet) = root.kids.iter().position(|kid| matches!(kid, Node::Element(kid) if kid.name == "p:cSld")) else { return all };
        let Some(Node::Element(own)) = root.kids.get(sheet) else { return all };
        let Some(tree) = own.kids.iter().position(|kid| matches!(kid, Node::Element(kid) if kid.name == "p:spTree")) else { return all };
        if let Some(Node::Element(own)) = own.kids.get(tree) {
            self.group(own, &[sheet, tree], Map { x: 0.0, y: 0.0, across: 1.0, down: 1.0 }, None, &mut all);
        }
        all
    }

    fn group(&self, tree: &Element, before: &[usize], map: Map, fill: Option<Colour>, all: &mut Vec<Item>) {
        for (path, shape) in things(tree) {
            let path = [before, &path].concat();
            if path.len() > 40 || shape.elements().find_map(|about| about.child("p:cNvPr")).is_some_and(|about| about.attr("hidden") == Some("1")) {
                continue;
            }
            match shape.name.as_str() {
                "p:grpSp" => {
                    let place = shape.at("p:grpSpPr/a:xfrm");
                    let part = |name: &str, side: &str| place.and_then(|place| place.child(name)).and_then(|own| emu(own, side));
                    let (x, y) = (part("a:off", "x").unwrap_or(0.0), part("a:off", "y").unwrap_or(0.0));
                    let (in_x, in_y) = (part("a:chOff", "x").unwrap_or(x), part("a:chOff", "y").unwrap_or(y));
                    let by = |outer: &str, inner: &str| part("a:ext", outer).zip(part("a:chExt", inner)).filter(|(_, inner)| *inner > 0.0).map_or(1.0, |(outer, inner)| outer / inner);
                    let (across, down) = (by("cx", "cx") * map.across, by("cy", "cy") * map.down);
                    let inner = Map { x: map.x + x * map.across - in_x * across, y: map.y + y * map.down - in_y * down, across, down };
                    let fill = shape.child("p:grpSpPr").and_then(|about| filled(about, &self.theme, fill)).flatten().or(fill);
                    self.group(shape, &path, inner, fill, all);
                }
                "p:sp" | "p:cxnSp" | "p:pic" => all.extend(self.shape(shape, path, map, fill)),
                "p:graphicFrame" => self.frame(shape, path, map, all),
                _ => {}
            }
        }
    }

    /// The same place on the layout and on the master.
    fn places(&self, shape: &Element) -> (Option<(String, Option<String>)>, Vec<&Element>) {
        let Some((kind, idx)) = place_of(shape) else { return (None, Vec::new()) };
        let mut found = Vec::new();
        let mut kind_there = kind.clone();
        let find = |root: &Element, fits: &dyn Fn(&str, Option<&str>) -> bool| -> Option<Vec<usize>> {
            let tree = root.at("p:cSld/p:spTree")?;
            tree.kids.iter().position(|kid| matches!(kid, Node::Element(kid) if place_of(kid).is_some_and(|(kind, idx)| fits(&kind, idx.as_deref())))).map(|at| vec![at])
        };
        if self.on_slide {
            let layout = &self.behind.layout;
            let at = find(layout, &|_, own| idx.is_some() && own == idx.as_deref()).or_else(|| find(layout, &|own, _| own == kind)).or_else(|| find(layout, &|own, _| on_master(own) == on_master(&kind)));
            if let Some(own) = at.and_then(|at| at_path(layout.at("p:cSld/p:spTree")?, &at)) {
                if let Some((own, _)) = place_of(own) {
                    kind_there = own;
                }
                found.push(own);
            }
        }
        let master = &self.behind.master;
        if *self.part != self.behind.master_part {
            let wanted = on_master(&kind_there).to_owned();
            if let Some(own) = find(master, &|own, _| on_master(own) == wanted).and_then(|at| at_path(master.at("p:cSld/p:spTree")?, &at)) {
                found.push(own);
            }
        }
        let kind = if kind == "obj" && kind_there != "obj" { kind_there } else { kind };
        (Some((kind, idx)), found)
    }

    fn shape(&self, shape: &Element, path: Vec<usize>, map: Map, group: Option<Colour>) -> Option<Item> {
        let (place, others) = self.places(shape);
        let empty = Element::new("p:spPr");
        let own = about(shape).unwrap_or(&empty);
        let xfrm = own.child("a:xfrm").or_else(|| others.iter().find_map(|other| about(other)?.child("a:xfrm")));
        let part = |name: &str, side: &str| xfrm.and_then(|place| place.child(name)).and_then(|own| emu(own, side));
        let area = match (part("a:off", "x"), part("a:ext", "cx")) {
            (Some(x), Some(w)) => [map.x + x * map.across, map.y + part("a:off", "y").unwrap_or(0.0) * map.down, w * map.across, part("a:ext", "cy").unwrap_or(0.0) * map.down],
            // Nothing says where, so it goes in the middle.
            _ => [self.deck.size.0 * 0.1, self.deck.size.1 * 0.25, self.deck.size.0 * 0.8, self.deck.size.1 * 0.5],
        };
        let turn = xfrm.and_then(|place| place.number("rot")).unwrap_or(0.0) / 60_000.0;
        let flip = |name: &str| xfrm.is_some_and(|place| matches!(place.attr(name), Some("1" | "true")));
        let named = shape.elements().find_map(|about| about.child("p:cNvPr"));
        let name = named.and_then(|about| about.attr("descr").filter(|words| !words.trim().is_empty()).or(about.attr("name"))).unwrap_or_default().to_owned();
        // The style of a shape gives colours to what does not say its own.
        let styled = |name: &str| {
            let says = shape.child("p:style")?.child(name)?;
            Some((says.number("idx").unwrap_or(1.0), self.theme.inside(says, None).map(|(colour, _)| colour)?))
        };
        let style_fill = styled("a:fillRef").filter(|(idx, _)| *idx > 0.0).map(|(_, colour)| colour);
        let style_edge = styled("a:lnRef").filter(|(idx, _)| *idx > 0.0).map(|(idx, colour)| Edge { width: [0.5, 1.0, 1.5][(idx as usize).clamp(1, 3) - 1], colour, dash: false });
        let abouts: Vec<&Element> = std::iter::once(own).chain(others.iter().filter_map(|other| about(other))).collect();
        let fill = if own.child("a:grpFill").is_some() { group } else { abouts.iter().find_map(|about| filled(about, &self.theme, style_fill)).unwrap_or(style_fill) };
        let edge = match abouts.iter().find_map(|about| edge_of(about, &self.theme, style_edge.as_ref().map(|edge| edge.colour))) {
            Some(edge) => edge,
            None => style_edge.map(|edge| Edge { width: own.child("a:ln").and_then(|line| emu(line, "w")).unwrap_or(edge.width), ..edge }),
        };
        let blip = |about: &Element, name: &str| {
            let says = about.child(name)?;
            let picture = says.child("a:blip").and_then(|blip| blip.attr("r:embed")).and_then(|id| self.deck.picture(self.part, id));
            let crop = says.child("a:srcRect").map_or([0.0; 4], |crop| ["l", "t", "r", "b"].map(|side| crop.number(side).unwrap_or(0.0) / 100_000.0));
            Some((picture, crop))
        };
        let is_picture = shape.name == "p:pic";
        let kind = if is_picture {
            let (picture, crop) = blip(shape, "p:blipFill").unwrap_or((None, [0.0; 4]));
            Kind::Picture(picture, crop)
        } else if shape.name == "p:cxnSp" || shape.child("p:txBody").is_none() && place.is_none() && !self.on_slide {
            Kind::Other
        } else {
            Kind::Words
        };
        let mut item = Item {
            path,
            kind,
            area,
            turn,
            flip: (flip("flipH"), flip("flipV")),
            name,
            about: own.child("a:prstGeom").or(own.child("a:custGeom")).map(|_| own.clone()).or_else(|| others.iter().filter_map(|other| about(other)).find(|about| about.child("a:prstGeom").is_some() || about.child("a:custGeom").is_some()).cloned()),
            fill,
            edge,
            picture: blip(own, "a:blipFill").and_then(|(picture, crop)| Some((picture?, crop))),
            story: Vec::new(),
            shown: Vec::new(),
            laid: Laid::default(),
            fit: Fit::Free,
            shrunk: 1.0,
            room: [7.2, 3.6, 7.2, 3.6],
            theme: self.theme.clone(),
            place: place.as_ref().map(|(kind, _)| kind.clone()),
        };
        if matches!(item.kind, Kind::Words) {
            self.words(&mut item, shape, &others, styled("a:fontRef").map(|(_, colour)| colour));
        }
        Some(item)
    }

    fn words(&self, item: &mut Item, shape: &Element, others: &[&Element], colour: Option<Colour>) {
        let none = Element::new("a:lstStyle");
        let kind = item.place.as_deref().map(on_master);
        let usual = match kind {
            Some("title") => "p:titleStyle",
            Some("body") => "p:bodyStyle",
            _ => "p:otherStyle",
        };
        let mut lists: Vec<&Element> = Vec::new();
        if kind.is_none() {
            lists.extend(self.deck.root.child("p:defaultTextStyle"));
        } else {
            lists.extend(self.behind.master.at(&format!("p:txStyles/{usual}")));
        }
        lists.extend(others.iter().rev().filter_map(|other| other.at("p:txBody/a:lstStyle")));
        lists.push(shape.at("p:txBody/a:lstStyle").unwrap_or(&none));
        let says = Says { lists, theme: &self.theme, colour, title: kind == Some("title") };
        let body = shape.child("p:txBody");
        item.story = says.read(body.unwrap_or(&none), self.number);
        let abouts: Vec<&Element> = std::iter::once(shape).chain(others.iter().copied()).filter_map(|shape| shape.at("p:txBody/a:bodyPr")).collect();
        let said = |name: &str| abouts.iter().find_map(|about| about.attr(name));
        for (slot, name) in item.room.iter_mut().zip(["lIns", "tIns", "rIns", "bIns"]) {
            if let Some(value) = said(name).and_then(|value| value.parse::<f64>().ok()) {
                *slot = value / EMU;
            }
        }
        item.fit = abouts
            .iter()
            .find_map(|about| {
                about.elements().find_map(|one| match one.name.as_str() {
                    "a:normAutofit" => Some(Fit::Shrink),
                    "a:spAutoFit" => Some(Fit::Grow),
                    "a:noAutofit" => Some(Fit::Free),
                    _ => None,
                })
            })
            .unwrap_or(Fit::Free);
        let down = match said("anchor") {
            Some("ctr") => Align::Middle,
            Some("b") => Align::Right,
            _ => Align::Left,
        };
        item.set_out(down, said("wrap") == Some("none"));
    }

    fn frame(&self, shape: &Element, path: Vec<usize>, map: Map, all: &mut Vec<Item>) {
        let place = shape.child("p:xfrm");
        let part = |name: &str, side: &str| place.and_then(|place| place.child(name)).and_then(|own| emu(own, side)).unwrap_or(0.0);
        let area = [map.x + part("a:off", "x") * map.across, map.y + part("a:off", "y") * map.down, part("a:ext", "cx") * map.across, part("a:ext", "cy") * map.down];
        let data = shape.at("a:graphic/a:graphicData");
        let name = shape.at("p:nvGraphicFramePr/p:cNvPr").and_then(|about| about.attr("descr").or(about.attr("name"))).unwrap_or_default().to_owned();
        let mut item = Item {
            path,
            kind: Kind::Other,
            area,
            turn: 0.0,
            flip: (false, false),
            place: None,
            name,
            about: None,
            fill: None,
            edge: None,
            picture: None,
            story: Vec::new(),
            shown: Vec::new(),
            laid: Laid::default(),
            fit: Fit::Free,
            shrunk: 1.0,
            room: [0.0; 4],
            theme: self.theme.clone(),
        };
        if let Some(table) = data.and_then(|data| data.child("a:tbl")) {
            item.kind = Kind::Table;
            item.story = vec![Rc::new(Block::Table(self.table(table)))];
            item.set_out(Align::Left, false);
            item.area[3] = item.area[3].max(item.laid.height);
        } else if let Some(chart) = data.and_then(|data| data.child("c:chart")) {
            let part = chart.attr("r:id").and_then(|id| self.deck.pack.links(self.part).into_iter().find(|link| link.id == id));
            item.kind = Kind::Chart(part.and_then(|link| self.deck.pack.xml(&link.to)).map(Rc::new));
        } else if data.and_then(|data| data.attr("uri")).is_some_and(|kind| kind.ends_with("diagram")) {
            // Drawn already by the program that made it.
            let before = all.iter().filter(|item| item.name == "\u{0}diagram").count();
            let drawing = self.deck.pack.links(self.part).into_iter().filter(|link| link.kind == "diagramDrawing").nth(before).and_then(|link| self.deck.pack.part(&link.to).map(<[u8]>::to_vec));
            let text = drawing.and_then(|bytes| String::from_utf8(bytes).ok()).map(|text| text.replace("<dsp:", "<p:").replace("</dsp:", "</p:"));
            if let Some(root) = text.and_then(|text| Element::read(text.as_bytes())) {
                if let Some(tree) = root.child("p:spTree") {
                    let mut inner = Vec::new();
                    self.group(tree, &item.path, Map { x: area[0], y: area[1], across: map.across, down: map.down }, None, &mut inner);
                    for mut one in inner {
                        // It can be looked at and moved, but the words in it stay as they are.
                        one.kind = Kind::Other;
                        one.path.clone_from(&item.path);
                        all.push(one);
                    }
                }
                item.name = "\u{0}diagram".into();
            }
        }
        all.push(item);
    }

    fn table(&self, table: &Element) -> Table {
        let about = table.child("a:tblPr");
        let on = |name: &str| about.is_some_and(|about| matches!(about.attr(name), Some("1" | "true")));
        let styled = about.is_some_and(|about| about.child("a:tableStyleId").is_some_and(|id| !id.text().contains("2D5ABB26") && !id.text().contains("5940675A")));
        let main = self.theme.named("accent1").unwrap_or(BLACK);
        let columns = table.child("a:tblGrid").map(|grid| grid.all("a:gridCol").map(|column| emu(column, "w").unwrap_or(72.0)).collect()).unwrap_or_default();
        let base = self.deck.root.child("p:defaultTextStyle");
        let none = Element::new("a:lstStyle");
        let mut rows = Vec::new();
        for (index, row) in table.all("a:tr").enumerate() {
            let is_head = on("firstRow") && index == 0 && styled;
            let striped = on("bandRow") && styled && (index + usize::from(!on("firstRow"))) % 2 == 1;
            let mut cells = Vec::new();
            for cell in row.all("a:tc").filter(|cell| !matches!(cell.attr("hMerge"), Some("1" | "true"))) {
                let colour = if is_head { self.theme.named("bg1") } else { None };
                let says = Says { lists: base.into_iter().chain([&none]).collect(), theme: &self.theme, colour, title: false };
                let mut story = says.read(cell.child("a:txBody").unwrap_or(&none), self.number);
                if is_head {
                    embolden(&mut story);
                }
                let look = cell.child("a:tcPr");
                let side = |name: &str| look.and_then(|look| look.child(name));
                let mut edges = ["a:lnT", "a:lnB", "a:lnL", "a:lnR"].map(|name| side(name).and_then(|line| Some(Edge { width: emu(line, "w").unwrap_or(1.0).max(0.25), colour: filled(line, &self.theme, None)??, dash: false })));
                if styled {
                    for (edge, name) in edges.iter_mut().zip(["a:lnT", "a:lnB", "a:lnL", "a:lnR"]) {
                        if edge.is_none() && side(name).is_none() {
                            *edge = Some(Edge { width: 1.0, colour: WHITE, dash: false });
                        }
                    }
                }
                let usual = if is_head { Some(main) } else if styled { Some(lit(WHITE, main, if striped { 0.4 } else { 0.2 })) } else { None };
                let margin = |name: &str, usual: f64| look.and_then(|look| emu(look, name)).unwrap_or(usual);
                cells.push(Cell {
                    raw: Element::default(),
                    story,
                    across: cell.number("gridSpan").unwrap_or(1.0).clamp(1.0, 100.0) as usize,
                    under: matches!(cell.attr("vMerge"), Some("1" | "true")),
                    looks: CellLook {
                        edges,
                        margins: [margin("marT", 3.6), margin("marB", 3.6), margin("marL", 7.2), margin("marR", 7.2)],
                        behind: look.and_then(|look| filled(look, &self.theme, None)).unwrap_or(usual),
                        middle: match look.and_then(|look| look.attr("anchor")) {
                            Some("ctr") => Align::Middle,
                            Some("b") => Align::Right,
                            _ => Align::Left,
                        },
                    },
                });
            }
            rows.push(TableRow { raw: Element::default(), cells, height: emu(row, "h"), exact: false, skip: 0 });
        }
        Table { raw: Vec::new(), columns, rows, came: None, left: 0.0, align: Align::Left }
    }
}

fn embolden(story: &mut Story) {
    for block in story {
        if let Block::Para(para) = Rc::make_mut(block) {
            let bold = |style: &Rc<Style>| if style.raw.attr("b").is_some() { style.clone() } else { Rc::new(Style { look: Look { bold: true, ..style.look.clone() }, ..style.as_ref().clone() }) };
            para.letters.iter_mut().for_each(|letter| letter.style = bold(&letter.style));
            para.end = bold(&para.end);
        }
    }
}

/// The same words with smaller letters.
fn shrunk(story: &Story, by: f64) -> Story {
    let mut made: HashMap<*const Style, Rc<Style>> = HashMap::new();
    let mut small = |style: &Rc<Style>| made.entry(Rc::as_ptr(style)).or_insert_with(|| Rc::new(Style { look: Look { size: style.look.size * by, ..style.look.clone() }, ..style.as_ref().clone() })).clone();
    story
        .iter()
        .map(|block| {
            let mut block = block.as_ref().clone();
            if let Block::Para(para) = &mut block {
                para.letters.iter_mut().for_each(|letter| letter.style = small(&letter.style));
                para.end = small(&para.end);
                para.shape.before *= by;
                para.shape.after *= by;
                if let Some((_, look)) = &mut para.shape.label {
                    look.size *= by;
                }
                if let (Spacing::Times(times), true) = (&mut para.shape.spacing, by < 0.95) {
                    *times = (*times * 0.95).max(0.8);
                }
            }
            Rc::new(block)
        })
        .collect()
}

impl Item {
    /// Sets out its words, with smaller letters if they have to be.
    fn set_out(&mut self, down: Align, one_line: bool) {
        let [x, y, w, h] = self.area;
        // Words are where the shape is wide enough for them.
        let inside = shapes::words(self.about.as_ref(), (w, h));
        let [left, top, right, bottom] = std::array::from_fn(|side| self.room[side] + inside[side]);
        let wide = if one_line { 4000.0 } else { (w - left - right).max(8.0) };
        let tall = h - top - bottom;
        // The first line starts right at the top.
        if let Some(Block::Para(para)) = self.story.first_mut().map(Rc::make_mut) {
            para.shape.before = 0.0;
        }
        let lay = |story: &Story| flow::flow(story, &[], &mut flow::Box { left: 0.0, wide }, &mut Known::default());
        self.shown = self.story.clone();
        self.laid = lay(&self.shown);
        while self.fit == Fit::Shrink && self.laid.height > tall + 0.5 && self.shrunk > 0.25 {
            self.shrunk = ((self.shrunk - 0.075) * 1000.0).round() / 1000.0;
            self.shown = shrunk(&self.story, self.shrunk);
            self.laid = lay(&self.shown);
        }
        let mut from_x = x + left;
        if one_line {
            // As wide as its words, and about the same middle.
            let need = self.laid.lines.iter().map(|line| line.row().at(line.row().to) - line.row().at(line.row().from)).fold(0.0, f64::max) + 1.0;
            self.laid = flow::flow(&self.shown, &[], &mut flow::Box { left: 0.0, wide: need.max(8.0) }, &mut Known::default());
            let first = crate::story::para(&self.shown, &[0]).map(|para| para.shape.align).unwrap_or_default();
            from_x = match first {
                Align::Middle => x + (w - need) / 2.0,
                Align::Right => x + w - right - need,
                _ => from_x,
            };
        }
        let from_y = y + top
            + match down {
                Align::Middle => (tall - self.laid.height) / 2.0,
                Align::Right => tall - self.laid.height,
                _ => 0.0,
            };
        self.laid = std::mem::take(&mut self.laid).at(from_x, from_y, 0);
    }

    pub fn draw(&self, canvas: &mut dyn Canvas, editing: bool, prompts: bool, page: (usize, usize)) {
        let [x, y, w, h] = self.area;
        let turned = !editing && (self.turn != 0.0 || self.flip != (false, false));
        let middle = (x + w / 2.0, y + h / 2.0);
        if turned {
            canvas.turn(self.turn, middle, self.flip.0, self.flip.1);
        }
        match &self.kind {
            Kind::Picture(picture, crop) => {
                match picture {
                    Some(picture) => canvas.picture(picture, self.area, *crop),
                    None => missing(canvas, self.area, "A picture that I can't show"),
                }
                if let (Some(edge), Some((path, _))) = (&self.edge, shapes::outline(None, self.area)) {
                    canvas.shape(&path, None, Some((edge.colour, edge.width, edge.dash)));
                }
            }
            Kind::Chart(Some(root)) => chart::draw(canvas, self.area, root, &self.theme, &|_| None),
            Kind::Chart(None) => missing(canvas, self.area, "A chart"),
            Kind::Other if self.about.is_none() && self.name != "\u{0}diagram" && w > 1.0 && h > 1.0 => missing(canvas, self.area, "A drawing"),
            Kind::Table => {}
            _ => {
                if let Some((path, can_fill)) = shapes::outline(self.about.as_ref(), self.area) {
                    let edge = self.edge.as_ref().map(|edge| (edge.colour, edge.width, edge.dash));
                    if self.fill.is_some() && can_fill || edge.is_some() {
                        canvas.shape(&path, self.fill.filter(|_| can_fill), edge);
                    }
                }
                if let Some((picture, crop)) = &self.picture {
                    canvas.picture(picture, self.area, *crop);
                }
                self.arrow(canvas);
            }
        }
        // Words are never the wrong way round.
        if turned && self.flip != (false, false) {
            canvas.back();
            canvas.turn(self.turn, middle, false, false);
        }
        if !self.shown.is_empty() {
            flow::draw(canvas, &self.laid, &self.shown, (f64::MIN, f64::MAX), 0, page.1);
        }
        if turned {
            canvas.back();
        }
        if let Some(prompt) = self.prompt().filter(|_| prompts) {
            for (from, to) in [((x, y), (x + w, y)), ((x, y + h), (x + w, y + h)), ((x, y), (x, y + h)), ((x + w, y), (x + w, y + h))] {
                canvas.line(from, to, 0.75, [120, 120, 120], Some([5.0, 4.0]));
            }
            if !editing && let Some(line) = self.laid.lines.first() {
                let own = crate::story::para(&self.shown, &line.path);
                let look = own.map(|para| Look { colour: [95, 95, 95], ..para.end.look.clone() }).unwrap_or_default();
                let row = line.row();
                let wide = crate::text::measure(prompt, &look);
                let at = match own.map(|para| para.shape.align) {
                    Some(Align::Middle) => x + (w - wide) / 2.0,
                    Some(Align::Right) => x + w - self.room[2] - wide,
                    _ => line.x + row.x,
                };
                crate::text::write(canvas, prompt, &look, at, line.y + row.base);
            }
        }
    }

    /// The point at the end of a line.
    fn arrow(&self, canvas: &mut dyn Canvas) {
        let (Some(line), Some(edge)) = (self.about.as_ref().and_then(|about| about.child("a:ln")), &self.edge) else { return };
        if !self.about.as_ref().and_then(|about| about.child("a:prstGeom")).and_then(|kind| kind.attr("prst")).is_some_and(|kind| kind == "line" || kind.contains("onnector")) {
            return;
        }
        let [x, y, w, h] = self.area;
        let long = w.hypot(h).max(0.01);
        let (dx, dy) = (w / long, h / long);
        for (name, tip, way) in [("a:tailEnd", (x + w, y + h), 1.0), ("a:headEnd", (x, y), -1.0)] {
            if line.child(name).and_then(|end| end.attr("type")).is_none_or(|kind| kind == "none") {
                continue;
            }
            let size = (edge.width * 3.5).max(5.0);
            let back = (tip.0 - dx * size * way, tip.1 - dy * size * way);
            let mut path = tiny_skia::PathBuilder::new();
            path.move_to(tip.0 as f32, tip.1 as f32);
            path.line_to((back.0 - dy * size * 0.5) as f32, (back.1 + dx * size * 0.5) as f32);
            path.line_to((back.0 + dy * size * 0.5) as f32, (back.1 - dx * size * 0.5) as f32);
            path.close();
            if let Some(path) = path.finish() {
                canvas.shape(&path, Some(edge.colour), None);
            }
        }
    }
}

/// How slides say what letters look like.
impl Dialect for Item {
    fn changed(&self, _: &Para, style: &Style, change: &Change) -> Style {
        let mut raw = style.raw.clone();
        const ORDER: [&str; 14] = ["a:ln", "a:noFill", "a:solidFill", "a:gradFill", "a:blipFill", "a:effectLst", "a:highlight", "a:uLnTx", "a:latin", "a:ea", "a:cs", "a:sym", "a:hlinkClick", "a:extLst"];
        let switch = |on: bool| if on { "1" } else { "0" };
        match change {
            Change::Bold(on) => raw.set("b", switch(*on)),
            Change::Italic(on) => raw.set("i", switch(*on)),
            Change::Underline(on) => raw.set("u", if *on { "sng" } else { "none" }),
            Change::Size(size) => raw.set("sz", ((size * 100.0).round() as i64).to_string()),
            Change::Font(name) => raw.put(Element::with("a:latin", &[("typeface", name)]), &ORDER),
            Change::Colour(colour) => {
                for name in ["a:noFill", "a:gradFill", "a:blipFill", "a:pattFill"] {
                    raw.remove(name);
                }
                raw.put(Element::new("a:solidFill").holding([Element::with("a:srgbClr", &[("val", &colour_name(*colour))])]), &ORDER);
            }
        }
        let mut look = style.look.clone();
        run_look(&mut look, &raw, &self.theme);
        Style { raw, inside: style.inside.clone(), look, thing: None }
    }

    fn plain(&self, para: &Para, _: &Style) -> Style {
        Style { inside: None, thing: None, ..para.end.as_ref().clone() }
    }
}

/// Paragraphs in the file's own words.
pub fn written(story: &Story) -> Vec<Node> {
    let mut all = Vec::new();
    for block in story {
        let Block::Para(para) = block.as_ref() else { continue };
        if let Some(came) = &para.came {
            all.push(Node::Element(came.as_ref().clone()));
            continue;
        }
        let mut element = Element::new("a:p");
        if !para.raw.attrs.is_empty() || !para.raw.kids.is_empty() {
            element.push(Element { name: "a:pPr".into(), ..para.raw.clone() });
        }
        let mut from = 0;
        while from < para.letters.len() {
            let style = &para.letters[from].style;
            let run = |inside: &str| Element { name: inside.into(), ..style.raw.clone() };
            if para.letters[from].c == LINE {
                element.push(Element::new("a:br").holding([run("a:rPr")]));
                from += 1;
                continue;
            }
            let to = para.letters[from..].iter().position(|letter| letter.c == LINE || !Rc::ptr_eq(&letter.style, style) && (letter.style.raw != style.raw || letter.style.inside != style.inside)).map_or(para.letters.len(), |count| from + count);
            let said: String = para.letters[from..to].iter().map(|letter| letter.c).filter(|c| *c != THING).collect();
            let mut own = style.inside.as_ref().map_or_else(|| Element::new("a:r"), |inside| inside.as_ref().clone());
            own.kids = Vec::new();
            own.push(run("a:rPr"));
            own.push(Element::new("a:t").saying(&said));
            element.push(own);
            from = to;
        }
        let mut end = para.end.raw.clone();
        end.name = "a:endParaRPr".into();
        end.remove("a:hlinkClick");
        element.push(end);
        all.push(Node::Element(element));
    }
    all
}

/// Puts the words of a thing back in the slide.
pub fn put_words(shape: &mut Element, item: &Item) {
    if let (Kind::Table, Some(Block::Table(table))) = (&item.kind, item.story.first().map(Rc::as_ref)) {
        let Some(own) = shape.at_mut("a:graphic/a:graphicData/a:tbl") else { return };
        for (row, line) in own.elements_mut().filter(|element| element.name == "a:tr").zip(&table.rows) {
            for (cell, new) in row.elements_mut().filter(|cell| cell.name == "a:tc" && !matches!(cell.attr("hMerge"), Some("1" | "true"))).zip(&line.cells) {
                if cell.child("a:txBody").is_none() {
                    cell.kids.insert(0, Node::Element(Element::new("a:txBody").holding([Element::new("a:bodyPr"), Element::new("a:lstStyle")])));
                }
                put_in(cell.child_mut("a:txBody"), &new.story);
            }
        }
        return;
    }
    if shape.child("p:txBody").is_none() {
        shape.put(Element::new("p:txBody").holding([Element::new("a:bodyPr"), Element::new("a:lstStyle")]), &["p:nvSpPr", "p:spPr", "p:style", "p:txBody", "p:extLst"]);
    }
    put_in(shape.child_mut("p:txBody"), &item.story);
}

fn put_in(body: Option<&mut Element>, story: &Story) {
    let Some(body) = body else { return };
    body.remove("a:p");
    body.kids.extend(written(story));
}

/// New slides: a plain white design with large dark letters.
pub fn new() -> Pack {
    const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
    const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
    const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const KIND: &str = "application/vnd.openxmlformats-officedocument.presentationml";
    let mut pack = Pack::default();
    let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    let spaces = format!(r#"xmlns:a="{A}" xmlns:r="{R}" xmlns:p="{P}""#);
    let links = |all: &[(&str, &str)]| {
        let list: String = all.iter().enumerate().map(|(at, (kind, to))| format!(r#"<Relationship Id="rId{}" Type="{R}/{kind}" Target="{to}"/>"#, at + 1)).collect();
        format!(r#"{xml}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#).into_bytes()
    };
    const GROUP: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#;
    // A place for words, in points.
    let place = |id: u32, name: &str, about: &str, area: [i64; 4], body: &str, words: &str| {
        let [x, y, w, h] = area.map(|side| side * 12_700);
        format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph {about}/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody>{body}<a:p><a:r><a:rPr lang="en-GB"/><a:t>{words}</a:t></a:r></a:p></p:txBody></p:sp>"#)
    };
    let plain = r#"<a:bodyPr/><a:lstStyle/>"#;
    let layouts = [
        ("title", "Opening", [
            place(2, "Title", r#"type="ctrTitle""#, [60, 130, 840, 150], r#"<a:bodyPr anchor="b"><a:normAutofit/></a:bodyPr><a:lstStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="6000" b="1"/></a:lvl1pPr></a:lstStyle>"#, "Title"),
            place(3, "Words under the title", r#"type="subTitle" idx="1""#, [60, 300, 840, 110], r#"<a:bodyPr><a:normAutofit/></a:bodyPr><a:lstStyle><a:lvl1pPr marL="0" indent="0" algn="ctr"><a:buNone/><a:defRPr sz="3200"/></a:lvl1pPr></a:lstStyle>"#, "More words"),
        ].concat()),
        ("obj", "Title and words", [
            place(2, "Title", r#"type="title""#, [50, 30, 860, 100], plain, "Title"),
            place(3, "Words", r#"idx="1""#, [50, 145, 860, 355], plain, "Words"),
        ].concat()),
        ("twoObj", "Two lists", [
            place(2, "Title", r#"type="title""#, [50, 30, 860, 100], plain, "Title"),
            place(3, "Words on the left", r#"sz="half" idx="1""#, [50, 145, 420, 355], plain, "Words"),
            place(4, "Words on the right", r#"sz="half" idx="2""#, [490, 145, 420, 355], plain, "Words"),
        ].concat()),
        ("titleOnly", "Title", place(2, "Title", r#"type="title""#, [50, 30, 860, 100], plain, "Title")),
        ("blank", "Empty", String::new()),
    ];
    let mut kinds = String::new();
    let mut ids = String::new();
    let mut to_layouts: Vec<(String, String)> = Vec::new();
    for (at, (kind, name, shapes)) in layouts.iter().enumerate() {
        let part = format!("ppt/slideLayouts/slideLayout{}.xml", at + 1);
        pack.put(&part, format!(r#"{xml}<p:sldLayout {spaces} type="{kind}" preserve="1"><p:cSld name="{name}"><p:spTree>{GROUP}{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#).into_bytes());
        pack.put(&format!("ppt/slideLayouts/_rels/slideLayout{}.xml.rels", at + 1), links(&[("slideMaster", "../slideMasters/slideMaster1.xml")]));
        kinds.push_str(&format!(r#"<Override PartName="/{part}" ContentType="{KIND}.slideLayout+xml"/>"#));
        ids.push_str(&format!(r#"<p:sldLayoutId id="{}" r:id="rId{}"/>"#, 2_147_483_649_u32 + at as u32, at + 1));
        to_layouts.push(("slideLayout".into(), format!("../slideLayouts/slideLayout{}.xml", at + 1)));
    }
    let font = |size: u32, more: &str, kind: &str| format!(r#"<a:defRPr sz="{size}" {more}kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+{kind}-lt"/><a:ea typeface="+{kind}-ea"/><a:cs typeface="+{kind}-cs"/></a:defRPr>"#);
    let levels: String = [3200, 2800, 2400, 2000, 2000, 2000, 2000, 2000, 2000]
        .iter()
        .enumerate()
        .map(|(at, size)| format!(r#"<a:lvl{0}pPr marL="{1}" indent="-342900" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:spcBef><a:spcPts val="900"/></a:spcBef><a:buFont typeface="Arial"/><a:buChar char="•"/>{2}</a:lvl{0}pPr>"#, at + 1, 342_900 + at * 457_200, font(*size, "", "mn")))
        .collect();
    let others: String = (1..=9).map(|at| format!(r#"<a:lvl{at}pPr marL="{0}" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1">{1}</a:lvl{at}pPr>"#, (at - 1) * 457_200, font(2400, "", "mn"))).collect();
    let shapes = [
        place(2, "Title", r#"type="title""#, [50, 30, 860, 100], r#"<a:bodyPr anchor="ctr"><a:normAutofit/></a:bodyPr><a:lstStyle/>"#, "Title"),
        place(3, "Words", r#"type="body" idx="1""#, [50, 145, 860, 355], r#"<a:bodyPr><a:normAutofit/></a:bodyPr><a:lstStyle/>"#, "Words"),
    ]
    .concat();
    pack.put("ppt/slideMasters/slideMaster1.xml", format!(r#"{xml}<p:sldMaster {spaces}><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{GROUP}{shapes}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst>{ids}</p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:spcBef><a:spcPct val="0"/></a:spcBef><a:buNone/>{}</a:lvl1pPr></p:titleStyle><p:bodyStyle>{levels}</p:bodyStyle><p:otherStyle>{others}</p:otherStyle></p:txStyles></p:sldMaster>"#, font(4400, "b=\"1\" ", "mj")).into_bytes());
    to_layouts.push(("theme".into(), "../theme/theme1.xml".into()));
    pack.put("ppt/slideMasters/_rels/slideMaster1.xml.rels", links(&to_layouts.iter().map(|(kind, to)| (kind.as_str(), to.as_str())).collect::<Vec<_>>()));
    let colour = |name: &str, value: &str| format!(r#"<a:{name}><a:srgbClr val="{value}"/></a:{name}>"#);
    let colours: String = [("dk1", "000000"), ("lt1", "FFFFFF"), ("dk2", "1F3864"), ("lt2", "E7E6E6"), ("accent1", "1F4E9E"), ("accent2", "B8560F"), ("accent3", "2E7D32"), ("accent4", "7B1FA2"), ("accent5", "00707C"), ("accent6", "8A6D00"), ("hlink", "0B57D0"), ("folHlink", "6A1B9A")].iter().map(|(name, value)| colour(name, value)).collect();
    let own = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    let line = |width: u32| format!(r#"<a:ln w="{width}" cap="flat" cmpd="sng" algn="ctr">{own}<a:prstDash val="solid"/></a:ln>"#);
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    pack.put("ppt/theme/theme1.xml", format!(r#"{xml}<a:theme xmlns:a="{A}" name="Plain"><a:themeElements><a:clrScheme name="Plain">{colours}</a:clrScheme><a:fontScheme name="Plain"><a:majorFont><a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="Plain"><a:fillStyleLst>{own}{own}{own}</a:fillStyleLst><a:lnStyleLst>{}{}{}</a:lnStyleLst><a:effectStyleLst>{effect}{effect}{effect}</a:effectStyleLst><a:bgFillStyleLst>{own}{own}{own}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#, line(9525), line(19050), line(28575)).into_bytes());
    pack.put("ppt/presentation.xml", format!(r#"{xml}<p:presentation {spaces}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst/><p:sldSz cx="12192000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/><p:defaultTextStyle>{others}</p:defaultTextStyle></p:presentation>"#).into_bytes());
    pack.put("ppt/_rels/presentation.xml.rels", links(&[("slideMaster", "slideMasters/slideMaster1.xml"), ("theme", "theme/theme1.xml"), ("tableStyles", "tableStyles.xml")]));
    pack.put("ppt/tableStyles.xml", format!(r#"{xml}<a:tblStyleLst xmlns:a="{A}" def="{{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}}"/>"#).into_bytes());
    pack.put("_rels/.rels", links(&[("officeDocument", "ppt/presentation.xml")]));
    pack.put("[Content_Types].xml", format!(r#"{xml}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/ppt/presentation.xml" ContentType="{KIND}.presentation.main+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="{KIND}.slideMaster+xml"/><Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/><Override PartName="/ppt/tableStyles.xml" ContentType="{KIND}.tableStyles+xml"/>{kinds}</Types>"#).into_bytes());
    pack
}
