//! Family trees: where everything goes on a chart, the small portraits, and the
//! chart that is printed for the wall. The page is in `pages/tree.rs`.

use crate::{app::App, pages::photos, theme, widgets::Icon};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use companion_core::{
    family::{Family, ME, Tree},
    files::Item,
    intent::today,
};
use companion_paper::Source;
use eframe::egui::{self, ColorImage, Context, Pos2, Rect, TextureHandle, TextureOptions, Vec2, pos2, vec2};
use image::{RgbImage, RgbaImage, imageops::FilterType};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{Receiver, Sender, channel},
};

/// The place on a chart for a mother and father who are not known yet.
pub const UNKNOWN: u64 = u64::MAX;

/// How big a portrait is, in dots.
const PORTRAIT: (u32, u32) = (240, 300);

/// Where everything goes. The screen and the printed page both draw from this.
pub struct Chart {
    pub plates: Vec<(u64, Rect)>,
    /// The two people that each double line joins.
    pub couples: Vec<[Pos2; 2]>,
    pub lines: Vec<[Pos2; 2]>,
    /// Where a line down from parents meets the line across to their children.
    pub joints: Vec<Pos2>,
}

impl Chart {
    /// Fills `area` with a tree. No plate is larger than `most`, and `gap` is left
    /// between two of them.
    pub fn new(tree: &Tree, area: Rect, most: Vec2, gap: Vec2) -> Self {
        let step = vec2((area.width() / tree.width.max(1.0)).min(most.x * 1.3 + gap.x), area.height() / tree.rows.max(1) as f32);
        let plate = (step - gap).min(most);
        let left = area.center().x - tree.width * step.x / 2.0;
        let at = |x: f32, row: usize| pos2(left + x * step.x, area.top() + (row as f32 + 0.5) * step.y);
        let place = |id: u64| tree.spots.iter().find(|spot| spot.id == id).map(|spot| at(spot.x, spot.row));
        let mut chart = Self { plates: tree.spots.iter().map(|spot| (spot.id, Rect::from_center_size(at(spot.x, spot.row), plate))).collect(), couples: Vec::new(), lines: Vec::new(), joints: Vec::new() };
        for (one, other) in &tree.couples {
            chart.couples.extend(place(*one).zip(place(*other)).map(|(one, other)| [one, other]));
        }
        let mut bars: Vec<(f32, f32, f32)> = Vec::new();
        for descent in &tree.descents {
            let from: Vec<Pos2> = descent.from.iter().filter_map(|id| place(*id)).collect();
            let to: Vec<Pos2> = descent.to.iter().filter_map(|id| place(*id)).collect();
            let Some(row) = to.first().map(|to| to.y) else { continue };
            let start = (!from.is_empty()).then(|| from.iter().map(|at| at.x).sum::<f32>() / from.len() as f32);
            let ends = || to.iter().map(|to| to.x).chain(start);
            let (first, last) = (ends().fold(f32::MAX, f32::min), ends().fold(f32::MIN, f32::max));
            // The children of two marriages have a line each, one above the other.
            let mut y = row - step.y / 2.0;
            while bars.iter().any(|(there, from, to)| (there - y).abs() < 1.0 && first < *to && *from < last) {
                y -= gap.y * 0.2;
            }
            bars.push((y, first, last));
            chart.lines.push([pos2(first, y), pos2(last, y)]);
            chart.lines.extend(to.iter().map(|to| [pos2(to.x, y), pos2(to.x, row - plate.y / 2.0)]));
            if let Some(x) = start {
                // From the middle of a couple's double line, or from under one parent.
                let top = from[0].y + if from.len() > 1 { 0.0 } else { plate.y / 2.0 };
                chart.lines.push([pos2(x, top), pos2(x, y)]);
                chart.joints.push(pos2(x, y));
            }
        }
        chart
    }
}

/// A tree with a place above somebody whose parents are not known.
pub fn with_unknown_parents(mut tree: Tree, centre: u64) -> Tree {
    let Some(x) = tree.spots.iter().find(|spot| spot.id == centre).map(|spot| spot.x) else { return tree };
    let row = tree.spots.iter().filter(|spot| spot.id == centre).map(|spot| spot.row).next().unwrap_or(0);
    if row == 0 {
        tree.spots.iter_mut().for_each(|spot| spot.row += 1);
        tree.rows += 1;
    }
    tree.spots.insert(0, companion_core::family::Spot { id: UNKNOWN, x, row: 0 });
    match tree.descents.iter_mut().find(|descent| descent.from.is_empty()) {
        Some(descent) => descent.from = vec![UNKNOWN],
        None => tree.descents.push(companion_core::family::Descent { from: vec![UNKNOWN], to: vec![centre] }),
    }
    tree
}

struct Portrait {
    of: PathBuf,
    /// Nothing until it has been read, or when it could not be.
    ready: Option<(TextureHandle, RgbaImage)>,
}

pub struct Trees {
    portraits: HashMap<u64, Portrait>,
    done: (Sender<(u64, RgbaImage)>, Receiver<(u64, RgbaImage)>),
    oak: Option<TextureHandle>,
    /// Whose place was last brought to the middle of a wide tree.
    pub shown: Option<u64>,
}

impl Default for Trees {
    fn default() -> Self {
        Self { portraits: HashMap::new(), done: channel(), oak: None, shown: None }
    }
}

impl Trees {
    /// The tree behind the chart, white so that it can be tinted.
    pub fn oak(&mut self, ctx: &Context) -> TextureHandle {
        self.oak
            .get_or_insert_with(|| {
                let oak = image::load_from_memory(include_bytes!("../../../assets/oak.png")).map(|oak| oak.into_luma8()).unwrap_or_default();
                let dots = oak.pixels().map(|dot| egui::Color32::from_white_alpha(dot.0[0])).collect();
                ctx.load_texture("oak", ColorImage::new([oak.width() as usize, oak.height() as usize], dots), TextureOptions::LINEAR)
            })
            .clone()
    }

    pub fn portrait(&self, id: u64) -> Option<&TextureHandle> {
        self.portraits.get(&id)?.ready.as_ref().map(|(texture, _)| texture)
    }
}

/// The face and what is around it, in the shape of a portrait.
fn cut_out(picture: &RgbaImage, face: companion_sense::faces::Place) -> RgbaImage {
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let shape = PORTRAIT.0 as f32 / PORTRAIT.1 as f32;
    let tall = (face.height * h * 2.0).max(face.width * w * 1.7 / shape).min(h).min(w / shape);
    let wide = tall * shape;
    let left = ((face.left + face.width / 2.0) * w - wide / 2.0).clamp(0.0, w - wide);
    let top = ((face.top + face.height / 2.0) * h - tall * 0.48).clamp(0.0, h - tall);
    let part = image::imageops::crop_imm(picture, left as u32, top as u32, (wide as u32).max(1), (tall as u32).max(1)).to_image();
    image::imageops::resize(&part, PORTRAIT.0, PORTRAIT.1, FilterType::Triangle)
}

impl App {
    /// Finds a portrait for everybody whose face has a name in Pictures.
    pub fn look_for_portraits(&mut self, ids: &[u64], ctx: &Context) {
        while let Ok((id, picture)) = self.circle.trees.done.1.try_recv() {
            if let Some(portrait) = self.circle.trees.portraits.get_mut(&id) {
                let image = ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], &picture);
                portrait.ready = Some((ctx.load_texture(format!("portrait {id}"), image, TextureOptions::LINEAR), picture));
            }
        }
        if self.recall.names.0.is_empty() {
            return self.circle.trees.portraits.clear();
        }
        let known = self.photos_of_people();
        for id in ids {
            let name = if *id == ME { &self.settings.name } else { self.circle.people.get(*id).map_or("", |person| &person.name) };
            let theirs = known.iter().find(|(known, _)| known.eq_ignore_ascii_case(name.trim())).and_then(|(_, photos)| photos.iter().find(|photo: &&Item| !photo.online_only));
            let Some(photo) = theirs else {
                self.circle.trees.portraits.remove(id);
                continue;
            };
            if self.circle.trees.portraits.get(id).is_some_and(|portrait| portrait.of == photo.path) {
                continue;
            }
            let faces = self.recall.faces(&photo.path).unwrap_or_default();
            let Some(place) = faces.iter().find(|face| self.recall.names.who(face).is_some_and(|(known, _)| known.eq_ignore_ascii_case(name.trim()))).map(|face| face.place) else { continue };
            self.circle.trees.portraits.insert(*id, Portrait { of: photo.path.clone(), ready: None });
            let (send, ctx, id, path) = (self.circle.trees.done.0.clone(), ctx.clone(), *id, photo.path.clone());
            std::thread::spawn(move || {
                // A damaged picture leaves the initials where they are.
                if let Some(picture) = std::panic::catch_unwind(|| photos::read_whole(&path, 1600)).ok().flatten() {
                    let _ = send.send((id, cut_out(&picture, place)));
                    ctx.request_repaint();
                }
            });
        }
    }

    /// The name on a plate. The user is not in their own contacts.
    pub fn name_on_tree(&self, id: u64) -> String {
        match self.circle.people.get(id) {
            Some(person) => person.name.clone(),
            None if self.settings.name.trim().is_empty() => "You".to_owned(),
            None => self.settings.name.trim().to_owned(),
        }
    }

    pub fn family_title(&self, centre: u64) -> String {
        if centre == ME && self.settings.name.trim().is_empty() { "My Family".to_owned() } else { format!("The Family of {}", self.name_on_tree(centre)) }
    }

    /// Makes the chart for the wall and shows it before it is printed.
    pub fn print_tree(&mut self, centre: u64, ctx: &Context) {
        let title = self.family_title(centre);
        let tree = Family::of(&self.circle.people).tree(centre);
        let people: HashMap<u64, Plate> = tree
            .spots
            .iter()
            .map(|spot| {
                let person = self.circle.people.get(spot.id);
                let years = person.map(|person| person.years()).unwrap_or_default();
                let portrait = self.circle.trees.portraits.get(&spot.id).and_then(|portrait| portrait.ready.as_ref()).map(|(_, picture)| picture);
                (spot.id, Plate { name: self.name_on_tree(spot.id), years, gone: person.is_some_and(|person| !person.is_living()), portrait })
            })
            .collect();
        let path = self.scratch.join("family-tree.jpg");
        let made = for_the_wall(&title, &tree, &people).and_then(|page| page.save(&path).ok());
        if made.is_none() {
            return self.say("I could not make the page. The disk may be full.");
        }
        self.print(Icon::People, "the family tree", &title, Source::Picture(path), ctx);
    }
}

pub fn initials(name: &str) -> String {
    let mut words = name.split_whitespace().filter(|word| !["mr", "mrs", "miss", "ms", "dr"].contains(&word.trim_end_matches('.').to_lowercase().as_str()));
    let first = words.next().and_then(|word| word.chars().next());
    let last = words.next_back().and_then(|word| word.chars().next());
    first.into_iter().chain(last).flat_map(char::to_uppercase).collect()
}

/// What the printed page says about one person.
struct Plate<'a> {
    name: String,
    years: String,
    gone: bool,
    portrait: Option<&'a RgbaImage>,
}

const INK: [u8; 3] = [0x23, 0x1c, 0x14];
const LINE: [u8; 3] = [0x4a, 0x38, 0x24];
const GOLD: [u8; 3] = [0xb3, 0x92, 0x4e];
const CREAM: [u8; 3] = [0xfd, 0xf6, 0xea];
const TAN: [u8; 3] = [0xe9, 0xdf, 0xc4];
const OVAL: [u8; 3] = [0xd8, 0xc8, 0xa0];

struct Page<'a> {
    picture: RgbImage,
    printed: FontRef<'a>,
    plain: FontRef<'a>,
}

impl Page<'_> {
    fn dot(&mut self, x: i64, y: i64, colour: [u8; 3], much: f32) {
        if x >= 0 && y >= 0 && x < i64::from(self.picture.width()) && y < i64::from(self.picture.height()) {
            let dot = self.picture.get_pixel_mut(x as u32, y as u32);
            for (part, new) in dot.0.iter_mut().zip(colour) {
                *part = (f32::from(*part) * (1.0 - much) + f32::from(new) * much).round() as u8;
            }
        }
    }

    fn fill(&mut self, area: Rect, colour: [u8; 3]) {
        for y in area.top().round() as i64..area.bottom().round() as i64 {
            for x in area.left().round() as i64..area.right().round() as i64 {
                self.dot(x, y, colour, 1.0);
            }
        }
    }

    fn framed(&mut self, area: Rect, colour: [u8; 3]) {
        self.fill(area.expand(4.0), LINE);
        self.fill(area, colour);
    }

    /// Lines across and down, with a pale edge so that they show on the oak.
    fn lines(&mut self, lines: &[[Pos2; 2]]) {
        for (width, colour) in [(7.0, CREAM), (3.0, LINE)] {
            for [from, to] in lines {
                self.fill(Rect::from_two_pos(*from, *to).expand(width), colour);
            }
        }
    }

    fn joint(&mut self, at: Pos2) {
        for y in -18..=18_i64 {
            for x in -18..=18_i64 {
                let far = x.abs() + y.abs();
                if far <= 18 {
                    self.dot(at.x as i64 + x, at.y as i64 + y, if far > 14 { LINE } else { GOLD }, 1.0);
                }
            }
        }
    }

    /// Letters that the printed face does not have come from the plain one.
    fn font(&self, words: &str, printed: bool) -> &FontRef<'_> {
        let has = |font: &FontRef| words.chars().all(|letter| font.glyph_id(letter).0 != 0);
        if printed && has(&self.printed) { &self.printed } else { &self.plain }
    }

    fn wide(&self, words: &str, size: f32, printed: bool) -> f32 {
        let font = self.font(words, printed).as_scaled(PxScale::from(size));
        words.chars().map(|letter| font.h_advance(font.glyph_id(letter))).sum()
    }

    /// Words made small enough for the room. `at` is the middle of their left edge,
    /// or of the whole when they are centred.
    fn words(&mut self, at: Pos2, words: &str, size: f32, room: f32, printed: bool, centred: bool) {
        let size = size * (room / self.wide(words, size, printed).max(1.0)).min(1.0);
        let wide = self.wide(words, size, printed);
        let mut glyphs = Vec::new();
        {
            let font = self.font(words, printed);
            let scaled = font.as_scaled(PxScale::from(size));
            let mut x = if centred { at.x - wide / 2.0 } else { at.x };
            let base = at.y + (scaled.ascent() + scaled.descent()) / 2.0;
            for letter in words.chars() {
                let mut glyph = scaled.scaled_glyph(letter);
                glyph.position = point(x, base);
                x += scaled.h_advance(glyph.id);
                glyphs.extend(font.outline_glyph(glyph));
            }
        }
        for outline in glyphs {
            let place = outline.px_bounds();
            outline.draw(|x, y, much| self.dot(place.min.x as i64 + i64::from(x), place.min.y as i64 + i64::from(y), INK, much.min(1.0)));
        }
    }

    fn oval(&mut self, area: Rect, plate: &Plate) {
        let half = area.size() / 2.0;
        let picture = plate.portrait.map(|picture| image::imageops::resize(picture, area.width() as u32 + 1, area.height() as u32 + 1, FilterType::Triangle));
        for y in 0..area.height() as u32 {
            for x in 0..area.width() as u32 {
                let far = vec2((x as f32 - half.x) / half.x, (y as f32 - half.y) / half.y).length();
                // Soft over one dot, so that the edge is smooth.
                let much = ((1.0 - far) * half.x).clamp(0.0, 1.0);
                let colour = if (1.0 - far) * half.x < 7.0 { GOLD } else { picture.as_ref().map_or(OVAL, |picture| [0, 1, 2].map(|part| picture.get_pixel(x, y).0[part])) };
                self.dot(area.left() as i64 + i64::from(x), area.top() as i64 + i64::from(y), colour, much);
            }
        }
        if picture.is_none() {
            self.words(area.center(), &initials(&plate.name), area.width() * 0.46, area.width() * 0.8, true, true);
        }
    }
}

/// A sheet of A4 on its side, at 254 dots to the inch.
fn for_the_wall(title: &str, tree: &Tree, people: &HashMap<u64, Plate>) -> Option<RgbImage> {
    let picture = image::load_from_memory(include_bytes!("../../../assets/tree-to-print.jpg")).ok()?.into_rgb8();
    let printed = FontRef::try_from_slice(include_bytes!("../../../assets/LibreBaskerville-Bold.ttf")).ok()?;
    let plain = FontRef::try_from_slice(theme::letters(companion_core::settings::Lettering::Clear).0).ok()?;
    let mut page = Page { picture, printed, plain };
    // The box for the title is part of the picture.
    page.words(pos2(1485.0, 208.0), title, 82.0, 1280.0, true, true);
    let years: Vec<i32> = people.values().flat_map(|plate| plate.years.split_whitespace().filter_map(|word| word.parse().ok()).collect::<Vec<i32>>()).collect();
    const HOW_MANY: [&str; 5] = ["", "One generation", "Two generations", "Three generations", "Four generations"];
    let mut under = HOW_MANY[tree.rows.min(4)].to_owned();
    if let (Some(first), Some(last)) = (years.iter().min(), years.iter().max())
        && first < last
    {
        under += &format!(", {first} to {last}");
    }
    page.words(pos2(1485.0, 289.0), &under, 36.0, 1280.0, true, true);
    // One or two rows would look lost if they were spread over the whole sheet.
    let tall = (tree.rows as f32 * 410.0).min(1590.0);
    let area = Rect::from_center_size(pos2(1485.0, 1135.0), vec2(2570.0, tall));
    let chart = Chart::new(tree, area, vec2(530.0, 246.0), vec2(56.0, 130.0));
    let double = |[one, other]: [Pos2; 2]| [-7.0, 7.0].map(|apart| [one + vec2(0.0, apart), other + vec2(0.0, apart)]);
    page.lines(&chart.couples.iter().flat_map(|couple| double(*couple)).chain(chart.lines.iter().copied()).collect::<Vec<_>>());
    chart.joints.iter().for_each(|at| page.joint(*at));
    for (id, area) in &chart.plates {
        let Some(plate) = people.get(id) else { continue };
        page.framed(*area, if plate.gone { TAN } else { CREAM });
        let mut left = area.left() + 22.0;
        if area.width() > 330.0 {
            let oval = Rect::from_center_size(pos2(left + 76.0, area.center().y), vec2(152.0, 190.0));
            page.oval(oval, plate);
            left = oval.right() + 20.0;
        }
        let room = area.right() - 18.0 - left;
        let parts: Vec<&str> = plate.name.split_whitespace().collect();
        // A long name goes on two lines before it is made smaller.
        let lines = if page.wide(&plate.name, 46.0, true) > room && parts.len() > 1 { vec![parts[..parts.len() - 1].join(" "), parts[parts.len() - 1].to_owned()] } else { vec![plate.name.clone()] };
        let whole = lines.len() as f32 * 50.0 + if plate.years.is_empty() { 0.0 } else { 44.0 };
        let mut y = area.center().y - whole / 2.0 + 25.0;
        for line in lines {
            page.words(pos2(left, y), &line, 46.0, room, true, false);
            y += 50.0;
        }
        page.words(pos2(left, y - 3.0), &plate.years, 38.0, room, false, false);
    }
    let made = format!("Drawn by Companion, {}", today().format("%B %Y"));
    let wide = page.wide(&made, 32.0, true);
    page.fill(Rect::from_center_size(pos2(1485.0, 1968.0), vec2(wide + 50.0, 50.0)), TAN);
    page.words(pos2(1485.0, 1968.0), &made, 32.0, 900.0, true, true);
    Some(page.picture)
}

#[cfg(test)]
mod tests {
    use super::*;
    use companion_core::people::{People, Person, Tie};

    #[test]
    fn lines_meet_the_plates_and_no_two_plates_touch() {
        let person = |id, who: &str, ties: &[(u64, &str)]| Person { id, name: format!("P{id}"), who: who.into(), ties: ties.iter().map(|(to, how)| Tie { to: *to, how: (*how).into() }).collect(), ..Person::default() };
        let people = People(vec![person(1, "Husband", &[]), person(2, "Daughter", &[]), person(3, "Son", &[]), person(4, "", &[(2, "son")]), person(5, "", &[(3, "wife")]), person(6, "Sister", &[])]);
        let tree = with_unknown_parents(Family::of(&people).tree(ME), ME);
        assert_eq!((tree.rows, tree.spots[0].id), (4, UNKNOWN));
        let area = Rect::from_min_size(pos2(10.0, 10.0), vec2(1000.0, 500.0));
        let chart = Chart::new(&tree, area, vec2(270.0, 118.0), vec2(30.0, 40.0));
        for (index, (_, one)) in chart.plates.iter().enumerate() {
            assert!(area.contains_rect(*one));
            assert!(chart.plates[index + 1..].iter().all(|(_, other)| !one.intersects(*other)));
        }
        // Every line goes straight across or straight down.
        assert!(chart.lines.iter().all(|[from, to]| (from.x - to.x).abs() < 0.01 || (from.y - to.y).abs() < 0.01));
    }

    #[test]
    fn initials_leave_out_titles() {
        assert_eq!([initials("Mrs Patel"), initials("Anna Jane Smith"), initials("Dr. Okafor"), initials("")], ["P", "AS", "O", ""]);
    }
}
