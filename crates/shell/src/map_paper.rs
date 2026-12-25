//! Sets the map and a journey out on paper. It is drawn afresh for printing,
//! with a white ground to save ink, and not copied from the screen.

use crate::{
    app::App,
    map,
    pages::map::{been, letter, scale_bar},
    widgets::Icon,
};
use companion_core::map::{How, Journey, Mark as Place, Spot, short};
use companion_feeds::maps;
use companion_map::{CLOSEST, Class, Colours, FURTHEST, Key, Name, Piece};
use companion_paper::{A4, Changes, Fonts, Ink, Mark, Page, Paragraph, Plan, RgbImage, Ruler, Show, Source};
use eframe::egui::Context;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// Most printers can't reach nearer to the edge than this, in points.
const EDGE: f32 = 26.0;
/// Dots in an inch.
const FINE: f64 = 230.0;
/// How many places can have their names beside the map.
const MOST_PLACES: usize = 40;
const WAY: [u8; 3] = [150, 10, 80];
const PLACE: [u8; 3] = [20, 60, 120];

/// Everything that is drawn, copied so that it can be done on another thread.
struct Drawing {
    title: String,
    about: String,
    how: How,
    stops: Vec<(String, Spot)>,
    way: Vec<Spot>,
    places: Vec<Place>,
    /// The left, top, right and bottom of what has to be on the paper, on the flat map.
    seen: [f64; 4],
    /// Streets where it starts and ends, when the whole map is too small for them.
    ends: bool,
    words: Vec<Paragraph>,
    fonts: Fonts,
    folder: PathBuf,
    net: maps::Pieces,
    pieces: Mutex<HashMap<Key, Arc<Piece>>>,
}

fn plain(text: String) -> Paragraph {
    Paragraph { text, heading: false, cells: Vec::new() }
}

fn heading(text: &str) -> Paragraph {
    Paragraph { text: text.to_owned(), heading: true, cells: Vec::new() }
}

/// The box around all of these on the flat map.
fn around(spots: impl IntoIterator<Item = Spot>) -> [f64; 4] {
    let mut seen = [1.0f64, 1.0, 0.0, 0.0];
    for [x, y] in spots.into_iter().map(Spot::flat) {
        seen = [seen[0].min(x), seen[1].min(y), seen[2].max(x), seen[3].max(y)];
    }
    seen
}

fn journey_words(plan: &Journey) -> Vec<Paragraph> {
    let mut words = vec![heading(&plan.title())];
    words.extend(plan.length().map(plain));
    if plan.how != How::Own {
        words.extend(plan.stops.iter().enumerate().map(|(index, stop)| plain(format!("{}.  {}", letter(index), stop.name))));
    }
    let note = plan.note.trim();
    if !note.is_empty() {
        words.push(heading("Your note"));
        words.extend(note.lines().map(|line| plain(line.to_owned())));
    }
    let steps: Vec<_> = plan.way.iter().flat_map(|way| &way.steps).collect();
    if !steps.is_empty() {
        words.push(heading("The way, step by step"));
        words.extend(steps.iter().enumerate().map(|(index, step)| plain(format!("{}.  {}", index + 1, step.said()))));
    }
    words.push(plain(format!("The way is worked out from OpenStreetMap ({}). Where the signs differ, please follow the signs.", maps::ABOUT)));
    words
}

fn place_words(places: &[Place]) -> Vec<Paragraph> {
    let mut words = vec![heading("Your places on this map")];
    for place in places {
        words.push(plain(place.name.clone()));
        let note = place.note.trim();
        words.extend((!note.is_empty()).then(|| plain(format!("     {}", note.replace('\n', " ")))));
        words.extend(place.went.last().map(|day| plain(format!("     You were here on {}.", been(*day)))));
    }
    words
}

/// Pale enough that words and the way stand out, and that little ink is used.
fn colours(ink: Ink) -> Colours {
    if ink == Ink::BlackOnly {
        // Every grey comes out much darker, so only the roads and the water are left.
        return Colours {
            land: [255; 3], water: [218; 3], wood: [255; 3], grass: [255; 3], building: [255; 3], building_edge: [255; 3], road: [255; 3], road_edge: [178; 3],
            main: [255; 3], main_edge: [100; 3], motorway: [212; 3], path: [205; 3], rail: [120; 3],
        };
    }
    if ink == Ink::Stronger {
        // These come out twice as dark, so they begin paler. Anything above 238 turns
        // white, so none is close to that. Buildings are left out.
        return Colours {
            land: [255; 3], water: [212, 230, 250], wood: [216, 230, 208], grass: [230, 233, 222], building: [255; 3], building_edge: [230, 227, 222], road: [255; 3], road_edge: [186, 183, 178],
            main: [255, 230, 180], main_edge: [186, 160, 110], motorway: [250, 212, 184], path: [198, 182, 166], rail: [160, 163, 168],
        };
    }
    Colours {
        land: [255; 3], water: [196, 224, 242], wood: [216, 234, 206], grass: [233, 243, 224], building: [234, 229, 222], building_edge: [205, 197, 186], road: [255; 3], road_edge: [150, 146, 140],
        main: [255, 226, 130], main_edge: [150, 116, 40], motorway: [244, 166, 112], path: [150, 120, 92], rail: [90, 94, 102],
    }
}

/// One map in a box on the paper.
struct Frame {
    at: (f32, f32),
    size: (f32, f32),
    centre: [f64; 2],
    /// How wide the whole world would be, in points of the paper.
    points: f64,
    /// How large the letters are, compared with ordinary print.
    large: f32,
    /// How close the squares are that it is made of.
    z: u8,
}

impl Frame {
    /// As close as everything fits, but never closer than `closest`.
    fn new(at: (f32, f32), size: (f32, f32), seen: [f64; 4], large: f32, closest: f64) -> Self {
        // Words and roads are a little smaller on paper than on the screen.
        let square = map::SQUARE * 0.72 * f64::from(large);
        let room = [size.0 - 70.0 * large, size.1 - 76.0 * large].map(|side| f64::from(side.max(60.0)));
        let fit = (room[0] / (seen[2] - seen[0]).max(1e-12)).min(room[1] / (seen[3] - seen[1]).max(1e-12));
        let close = (fit / square).log2().clamp(f64::from(FURTHEST), closest);
        Self {
            at,
            size,
            centre: [(seen[0] + seen[2]) / 2.0, (seen[1] + seen[3]) / 2.0],
            points: square * close.exp2(),
            large,
            z: (close.round() as u8).clamp(FURTHEST, CLOSEST),
        }
    }

    fn place(&self, flat: [f64; 2]) -> (f32, f32) {
        let side = |index: usize, at: f32, size: f32| at + size / 2.0 + ((flat[index] - self.centre[index]) * self.points) as f32;
        (side(0, self.at.0, self.size.0), side(1, self.at.1, self.size.1))
    }

    fn holds(&self, (x, y): (f32, f32), beyond: f32) -> bool {
        x > self.at.0 - beyond && x < self.at.0 + self.size.0 + beyond && y > self.at.1 - beyond && y < self.at.1 + self.size.1 + beyond
    }

    fn squares(&self) -> Vec<Key> {
        let across = 1u32 << self.z;
        let range = |side: usize, size: f32| {
            let half = f64::from(size) / 2.0 / self.points;
            let edge = |at: f64| ((at.clamp(0.0, 1.0) * f64::from(across)) as u32).min(across - 1);
            edge(self.centre[side] - half)..=edge(self.centre[side] + half)
        };
        range(1, self.size.1).flat_map(|y| range(0, self.size.0).map(move |x| Key { z: self.z, x, y })).collect()
    }
}

impl Drawing {
    /// From the memory, the disk or the internet, in that order.
    fn piece(&self, key: Key) -> Option<Arc<Piece>> {
        let known = |pieces: &Mutex<HashMap<Key, Arc<Piece>>>| pieces.lock().unwrap_or_else(|lock| lock.into_inner()).get(&key).cloned();
        if let Some(piece) = known(&self.pieces) {
            return Some(piece);
        }
        let piece = Arc::new(map::fetch(&self.net, &self.folder, key).ok()?);
        self.pieces.lock().unwrap_or_else(|lock| lock.into_inner()).insert(key, piece.clone());
        Some(piece)
    }

    /// The map without words, what is written on it, and whether all of it is there.
    fn ground(&self, frame: &Frame, ink: Ink) -> (RgbImage, Vec<Name>, bool) {
        let keys = frame.squares();
        let across = f64::from(1u32 << frame.z);
        let square = ((frame.points / across / 72.0 * FINE) as u32).clamp(256, 2048);
        // So many dots for each point, with every square a whole number of dots.
        let dots = f64::from(square) * across / frame.points;
        let [wide, tall] = [frame.size.0, frame.size.1].map(|side| (f64::from(side) * dots).round() as u32);
        let colours = colours(ink);
        let mut picture = RgbImage::from_vec(wide, tall, colours.land.repeat(wide as usize * tall as usize)).unwrap_or_default();
        let (mut names, mut whole) = (Vec::new(), true);
        for some in keys.chunks(4) {
            // Each square takes about half a second.
            let drawn: Vec<_> = std::thread::scope(|scope| {
                let work: Vec<_> = some
                    .iter()
                    .map(|key| {
                        scope.spawn(move || {
                            let piece = self.piece(key.source())?;
                            Some((companion_map::draw(&piece, *key, square, &colours), companion_map::names(&piece, *key)))
                        })
                    })
                    .collect();
                work.into_iter().map(|one| one.join().ok().flatten()).collect()
            });
            for (key, one) in some.iter().zip(drawn) {
                let Some(((size, colours), mut written)) = one else {
                    whole = false;
                    continue;
                };
                names.append(&mut written);
                let corner = |index: usize, at: u32, side: u32| ((f64::from(at) / across - frame.centre[index]) * frame.points * dots + f64::from(side) / 2.0).round() as i64;
                paste(&mut picture, &colours, size, (corner(0, key.x, wide), corner(1, key.y, tall)));
            }
        }
        (picture, names, whole)
    }

    /// A map in its box, with the way, the stops, the names and how far a mile is.
    fn map(&self, frame: &Frame, ink: Ink, ruler: &Ruler) -> Mark {
        let large = frame.large;
        let (picture, names, whole) = self.ground(frame, ink);
        let mut marks = vec![Mark::Picture { at: frame.at, size: frame.size, picture: Arc::new(picture) }];
        let colour = |colour: [u8; 3]| match ink {
            Ink::AsItIs => colour,
            Ink::Stronger => colour.map(|part: u8| 255 - (255 - part) / 2),
            Ink::BlackOnly => [0; 3],
        };

        let straight: Vec<Spot> = self.stops.iter().map(|(_, spot)| *spot).collect();
        let (line, dashed) = if self.way.len() > 1 { (&self.way, false) } else { (&straight, true) };
        let mut points: Vec<(f32, f32)> = Vec::new();
        for spot in line {
            let at = frame.place(spot.flat());
            if points.last().is_none_or(|last| (last.0 - at.0).hypot(last.1 - at.1) > 0.8) {
                points.push(at);
            }
        }
        if points.len() > 1 {
            marks.push(Mark::Way { points, thick: 3.4 * large, colour: colour(WAY), dashed });
        }

        // Where the letters are, and what is written beside them, before the streets.
        let across = 17.0 * large;
        let mut taken: Vec<[f32; 4]> = Vec::new();
        let mut spots: Vec<(String, (f32, f32), &str, [u8; 3])> = Vec::new();
        if self.how != How::Own {
            spots.extend(self.stops.iter().enumerate().map(|(index, (name, spot))| (letter(index), frame.place(spot.flat()), name.as_str(), WAY)));
        } else if let Some((name, spot)) = self.stops.first() {
            spots.push((letter(0), frame.place(spot.flat()), name, WAY));
        }
        for place in &self.places {
            // One that is a stop as well has its letter already.
            if !self.stops.iter().any(|(_, spot)| spot.to(place.spot) < 15.0) {
                spots.push((String::new(), frame.place(place.spot.flat()), &place.name, PLACE));
            }
        }
        spots.retain(|(_, at, ..)| frame.holds(*at, 0.0));
        taken.extend(spots.iter().map(|(_, at, ..)| [at.0 - across / 2.0, at.1 - across / 2.0, at.0 + across / 2.0, at.1 + across / 2.0]));
        let mut labels = Vec::new();
        for (index, (_, at, name, _)) in spots.iter().enumerate() {
            let (name, size) = (short(name), 12.5 * large);
            let half = [ruler.width(name, size, true) / 2.0 + 2.0, size * 0.62];
            // Under it, above it, or on either side: wherever there is room.
            let below = across / 2.0 + half[1] + 1.0;
            let beside = across / 2.0 + half[0] + 2.0;
            let choices = [(0.0, below), (0.0, -below), (beside, 0.0), (-beside, 0.0)].map(|(x, y)| (at.0 + x, at.1 + y));
            let free = choices.into_iter().find_map(|(x, y)| {
                let area = [x - half[0], y - half[1], x + half[0], y + half[1]];
                let inside = area[0] > frame.at.0 && area[2] < frame.at.0 + frame.size.0 && area[1] > frame.at.1 && area[3] < frame.at.1 + frame.size.1;
                let hits = taken.iter().enumerate().any(|(other, one)| other != index && area[0] < one[2] && area[2] > one[0] && area[1] < one[3] && area[3] > one[1]);
                (inside && !hits).then_some(((x, y), area))
            });
            if let Some((middle, area)) = free {
                taken.push(area);
                labels.push(Mark::Label { middle, size, bold: true, text: name.to_owned(), angle: 0.0 });
            }
        }
        // The corner with the scale is kept free as well.
        let foot = frame.at.1 + frame.size.1;
        taken.push([frame.at.0, foot - 30.0 * large, frame.at.0 + 130.0 * large, foot]);

        // A name that is cut off at the edge helps nobody.
        let (right, far) = (frame.at.0 + frame.size.0, 1000.0);
        taken.extend([[-far, -far, frame.at.0, far * 2.0], [right, -far, far * 2.0, far * 2.0], [-far, -far, far * 2.0, frame.at.1], [-far, foot, far * 2.0, far * 2.0], [right - 27.0 * large, frame.at.1, right, frame.at.1 + 36.0 * large]]);

        let style = |class: Class| match class {
            Class::Country | Class::City => (16.0, true),
            Class::Town => (14.0, true),
            Class::Village => (12.0, true),
            Class::Quarter => (11.5, true),
            Class::Road | Class::Water => (10.5, false),
            Class::Thing(_) => (10.0, false),
            Class::House => (9.0, false),
        };
        let at = |flat| frame.place(flat).into();
        let edges = [frame.at.0, frame.at.1, frame.at.0 + frame.size.0, foot];
        let names = names.iter().filter(|name| name.class != Class::House || frame.z > 17);
        for one in companion_map::place(names, at, frame.points, edges, taken, |name| {
            let (size, bold) = style(name.class);
            let size = size * large;
            ([ruler.width(&name.text, size, bold), size * 1.25], (size, bold))
        }) {
            if let Some(dot) = one.dot {
                marks.push(Mark::Spot { middle: dot.into(), across: 5.0 * large, colour: [70; 3], text: String::new() });
            }
            let (size, bold) = one.words;
            marks.push(Mark::Label { middle: one.middle.into(), size, bold, text: one.name.text.clone(), angle: one.name.angle });
        }
        marks.extend(spots.iter().map(|(text, middle, _, own)| Mark::Spot { middle: *middle, across: if text.is_empty() { across * 0.7 } else { across }, colour: colour(*own), text: text.clone() }));
        marks.append(&mut labels);

        // A round number of yards or miles, about an inch and a half long.
        let long = 105.0 * large;
        let metres = Spot::from_flat(frame.centre).to(Spot::from_flat([frame.centre[0] + f64::from(long) / frame.points, frame.centre[1]]));
        let (round, text) = scale_bar(metres);
        let long = (round / metres) as f32 * long;
        let (left, base) = (frame.at.0 + 9.0, foot - 9.0);
        let size = 10.5 * large;
        marks.push(Mark::Box { at: (left - 9.0, base - size - 9.0), size: (long.max(ruler.width(&text, size, true)) + 18.0, size + 18.0), grey: 255 });
        marks.push(Mark::Words { middle: (left + long / 2.0, base - 5.0 - size / 2.0), size, bold: true, text });
        marks.push(Mark::Line { from: (left, base), to: (left + long, base), thick: 1.8 });
        marks.extend([left, left + long].map(|x| Mark::Line { from: (x, base - 5.0), to: (x, base), thick: 1.8 }));
        // North is always at the top.
        let (x, top) = (frame.at.0 + frame.size.0 - 13.0 * large, frame.at.1 + 6.0);
        marks.push(Mark::Box { at: (x - 9.0 * large, frame.at.1), size: (22.0 * large, 34.0 * large), grey: 255 });
        marks.extend([-1.0, 1.0].map(|side| Mark::Line { from: (x, top), to: (x + side * 4.0 * large, top + 6.0 * large), thick: 1.5 }));
        marks.push(Mark::Line { from: (x, top), to: (x, top + 14.0 * large), thick: 1.5 });
        marks.push(Mark::Words { middle: (x, top + 20.5 * large), size: 10.0 * large, bold: true, text: "N".into() });
        if !whole {
            let middle = (frame.at.0 + frame.size.0 / 2.0, frame.at.1 + 20.0 * large);
            marks.push(Mark::Label { middle, size: 12.0 * large, bold: true, text: "Part of the map could not be fetched. Is the internet on?".into(), angle: 0.0 });
        }
        Mark::Inside { at: frame.at, size: frame.size, marks }
    }

    fn pages(&self, changes: Changes) -> Vec<Page> {
        let mut pages = Vec::new();
        if changes.show != Show::Words {
            let ruler = Ruler::new(self.fonts);
            let paper = if changes.upright { A4 } else { (A4.1, A4.0) };
            let large = (changes.letters() / 13.0).sqrt().max(1.0) * if changes.letters() > 13.0 { 1.12 } else { 1.0 };
            let wide = paper.0 - 2.0 * EDGE;
            // Who made the map is named on every page that has one.
            let credit = Mark::Words { middle: (paper.0 / 2.0, paper.1 - EDGE + 1.0), size: 9.5, bold: false, text: format!("{}, {}", maps::CREDIT, maps::ABOUT.trim_start_matches("https://www.")) };
            let end = paper.1 - EDGE - 9.0;
            let title = |text: &str, about: &str, top: f32| {
                let size = 17.0 * large;
                let lines = (ruler.width(text, size, true) / wide * 1.08).ceil().clamp(1.0, 2.0);
                let mut words = vec![(text.to_owned(), true)];
                words.extend((!about.is_empty()).then(|| (about.to_owned(), false)));
                let tall = size * (0.7 + 1.35 * lines) + if about.is_empty() { 2.0 } else { size * 1.7 };
                (Mark::Column { at: (EDGE, top - size * 0.6), room: (wide, tall), size, text: words }, top - size * 0.6 + tall + 5.0)
            };
            let (words, top) = title(&self.title, &self.about, EDGE);
            let whole = Frame::new((EDGE, top), (wide, end - top), self.seen, large, 16.3);
            let far = whole.z < 14;
            pages.push(Page::Drawing(vec![words, self.map(&whole, changes.ink, &ruler), credit.clone()]));
            if let (true, true, Some(first), Some(last)) = (self.ends, far, self.stops.first(), self.stops.last()) {
                let gap = 14.0;
                let mut marks = vec![credit];
                let half = if changes.upright { (wide, (end - EDGE - gap) / 2.0) } else { ((wide - gap) / 2.0, end - EDGE) };
                for (index, (at, what, (name, spot))) in [((EDGE, EDGE), "Where you set off", first), (if changes.upright { (EDGE, EDGE + half.1 + gap) } else { (EDGE + half.0 + gap, EDGE) }, "Where you arrive", last)].into_iter().enumerate() {
                    let size = 13.0 * large;
                    let text = format!("{}: {}. {}", what, letter(if index == 0 { 0 } else { self.stops.len() - 1 }), short(name));
                    marks.push(Mark::Column { at: (at.0, at.1 - size * 0.7), room: (half.0, size * 2.8), size, text: vec![(text, true)] });
                    let head = size * 2.0;
                    let [x, y] = spot.flat();
                    let frame = Frame::new((at.0, at.1 + head), (half.0, half.1 - head), [x, y, x, y], large, 15.6);
                    marks.push(self.map(&frame, changes.ink, &ruler));
                }
                pages.push(Page::Drawing(marks));
            }
        }
        if changes.show != Show::Picture && !self.words.is_empty() {
            pages.push(Page::Words(self.words.clone()));
        }
        pages
    }
}

/// Copies a square onto the picture. What is over the edges is left out.
fn paste(picture: &mut RgbImage, square: &[u8], size: u32, (left, top): (i64, i64)) {
    let (wide, tall) = (i64::from(picture.width()), i64::from(picture.height()));
    let (from, to) = (left.max(0), (left + i64::from(size)).min(wide));
    if from >= to {
        return;
    }
    for y in top.max(0)..(top + i64::from(size)).min(tall) {
        let row = &square[(((y - top) * i64::from(size) + from - left) * 4) as usize..][..((to - from) * 4) as usize];
        let there = ((y * wide + from) * 3) as usize;
        let line = &mut picture.as_flat_samples_mut().samples[there..there + ((to - from) * 3) as usize];
        for (to, from) in line.chunks_exact_mut(3).zip(row.chunks_exact(4)) {
            to.copy_from_slice(&from[..3]);
        }
    }
}

impl App {
    /// The journey that is planned: all of it on a map, and then in words.
    pub fn print_journey(&mut self, ctx: &Context) {
        let plan = &self.map.atlas.plan;
        let seen = around(plan.way.iter().flat_map(|way| way.line.0.iter().copied()).chain(plan.stops.iter().map(|stop| stop.spot)));
        let (title, words) = (plan.title(), journey_words(plan));
        self.print_drawing(&title, seen, None, words, ctx);
    }

    /// What the map shows now, with the user's own places and their notes.
    pub fn print_map(&mut self, ctx: &Context) {
        let sight = self.see_map();
        let (centre, points) = (sight.centre, sight.points());
        let half = [sight.size.x, sight.size.y].map(|side| f64::from(side) / 2.0 / points);
        // The edges are left free on paper, so a little less than all of it has to fit inside them.
        let seen = [centre[0] - half[0] * 0.84, centre[1] - half[1] * 0.84, centre[0] + half[0] * 0.84, centre[1] + half[1] * 0.84];
        let inside = |spot: Spot| (0..2).all(|side| (spot.flat()[side] - centre[side]).abs() < half[side]);
        let places: Vec<Place> = self.map.atlas.marks.iter().filter(|mark| inside(mark.spot)).take(MOST_PLACES).cloned().collect();
        let name = self.map.name_of(Spot::from_flat(centre));
        let title = if name.starts_with("A place on the map") { "My map".to_owned() } else { format!("Map of {}", name.trim_start_matches("A place in or near ")) };
        let words = if places.is_empty() { Vec::new() } else { place_words(&places) };
        self.print_drawing(&title, seen, Some(places), words, ctx);
    }

    /// Without `places` it is all about the journey.
    fn print_drawing(&mut self, title: &str, seen: [f64; 4], places: Option<Vec<Place>>, words: Vec<Paragraph>, ctx: &Context) {
        let (plan, both, ends) = (&self.map.atlas.plan, !words.is_empty(), places.is_none());
        let drawing = Drawing {
            title: title.to_owned(),
            about: plan.length().filter(|_| ends).unwrap_or_default(),
            how: plan.how,
            stops: plan.stops.iter().map(|stop| (stop.name.clone(), stop.spot)).collect(),
            way: plan.way.iter().flat_map(|way| way.line.0.iter().copied()).collect(),
            places: places.unwrap_or_default(),
            seen,
            ends,
            words,
            fonts: self.fonts(),
            folder: self.map.pieces.folder.clone(),
            net: maps::Pieces::default(),
            pieces: Mutex::new(self.map.pieces.here()),
        };
        let plan = Plan { make: Arc::new(move |changes| drawing.pages(changes)), both };
        self.print(Icon::Map, "Map", title, Source::Plan(plan), ctx);
    }
}
