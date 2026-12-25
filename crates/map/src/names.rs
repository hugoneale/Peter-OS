//! What is written on the map, and what can be found near a place.

use crate::{
    Key,
    piece::{Feature, Layer, Piece, Shape},
};
use companion_core::map::Spot;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Country,
    City,
    Town,
    Village,
    /// A part of a town.
    Quarter,
    Road,
    Water,
    /// The number of a house.
    House,
    Thing(Subject),
}

/// What a person may be looking for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Subject {
    Travel,
    Toilets,
    Food,
    Health,
    Shops,
    Parking,
    Rest,
    History,
}

impl Subject {
    pub const ALL: [Self; 8] = [Self::Travel, Self::Toilets, Self::Food, Self::Health, Self::Shops, Self::Parking, Self::Rest, Self::History];

    pub fn name(self) -> &'static str {
        match self {
            Self::Travel => "Buses and trains",
            Self::Toilets => "Toilets",
            Self::Food => "Food and drink",
            Self::Health => "Health",
            Self::Shops => "Shops and banks",
            Self::Parking => "Parking",
            Self::Rest => "Benches and parks",
            Self::History => "History",
        }
    }
}

/// Something to write on the map.
#[derive(Clone, PartialEq, Debug)]
pub struct Name {
    pub text: String,
    /// On the flat map of the world.
    pub at: [f64; 2],
    pub class: Class,
    /// Among the others of its class. The least is the most important.
    pub rank: f32,
    /// How a road runs, in radians, never upside down.
    pub angle: f32,
    /// How long the straight part of the road is, on the flat map.
    pub room: f64,
}

/// Something worth knowing about near a place.
#[derive(Clone, PartialEq, Debug)]
pub struct Near {
    /// Empty when it has none, as most benches have.
    pub name: String,
    pub what: &'static str,
    pub subject: Subject,
    pub spot: Spot,
}

/// English where there is an English name, as abroad.
fn called<'a>(layer: &'a Layer, feature: &'a Feature) -> Option<&'a str> {
    ["name:en", "name_en", "name:latin", "name"].into_iter().filter_map(|key| layer.words(feature, key)).map(str::trim).find(|name| !name.is_empty())
}

fn world(source: Key, [x, y]: [f32; 2]) -> [f64; 2] {
    let across = f64::from(1u32 << source.z);
    [(f64::from(source.x) + f64::from(x)) / across, (f64::from(source.y) + f64::from(y)) / across]
}

/// What it is in ordinary words, from OpenStreetMap's.
fn thing(class: &str, subclass: &str) -> Option<(Subject, &'static str)> {
    use Subject::*;
    Some(match (class, subclass) {
        (_, "bus_station") => (Travel, "Bus station"),
        (_, "bus_stop") | ("bus", _) => (Travel, "Bus stop"),
        (_, "tram_stop") => (Travel, "Tram stop"),
        (_, "subway") => (Travel, "Underground station"),
        ("railway", _) => (Travel, "Railway station"),
        (_, "taxi") => (Travel, "Taxis"),
        (_, "ferry_terminal") => (Travel, "Ferry"),
        ("toilets", _) | (_, "toilets") => (Toilets, "Toilets"),
        ("cafe", _) => (Food, "Café"),
        ("restaurant", _) => (Food, "Restaurant"),
        ("fast_food", _) => (Food, "Takeaway"),
        ("beer", _) => (Food, "Pub"),
        ("bar", "bar") => (Food, "Bar"),
        (_, "nursing_home") => (Health, "Care home"),
        (_, "clinic") => (Health, "Clinic"),
        ("hospital", _) => (Health, "Hospital"),
        ("pharmacy", _) => (Health, "Pharmacy"),
        ("doctors" | "doctor", _) => (Health, "Doctor"),
        ("dentist", _) => (Health, "Dentist"),
        ("grocery", "supermarket") => (Shops, "Supermarket"),
        ("grocery", _) => (Shops, "Food shop"),
        (_, "post_office") => (Shops, "Post office"),
        (_, "post_box") => (Shops, "Post box"),
        ("bank", _) => (Shops, "Bank"),
        ("atm", _) => (Shops, "Cash machine"),
        (_, "optician") => (Shops, "Optician"),
        (_, "hearing_aids") => (Shops, "Hearing aids"),
        (_, "chemist") => (Shops, "Chemist"),
        ("bakery", _) => (Shops, "Baker"),
        ("butcher", _) => (Shops, "Butcher"),
        ("hairdresser", _) => (Shops, "Hairdresser"),
        ("shop" | "clothing_store", _) => (Shops, "Shop"),
        ("library", "library") => (Shops, "Library"),
        ("bicycle_parking", _) | (_, "bicycle_parking") => return None,
        ("parking", _) => (Parking, "Car park"),
        (_, "charging_station") => (Parking, "Electric car charger"),
        ("fuel", _) => (Parking, "Petrol station"),
        ("bench", _) | (_, "bench") => (Rest, "Bench"),
        ("park", "park") => (Rest, "Park"),
        ("garden", _) => (Rest, "Garden"),
        (_, "shelter") => (Rest, "Shelter"),
        (_, "drinking_water") => (Rest, "Drinking water"),
        (_, "viewpoint") => (Rest, "Viewpoint"),
        (_, "ruins") => (History, "Ruins"),
        ("castle", _) => (History, "Castle"),
        ("museum", _) => (History, "Museum"),
        ("monument", _) | (_, "monument") => (History, "Monument"),
        (_, "memorial") => (History, "Memorial"),
        (_, "archaeological_site") => (History, "Ancient site"),
        ("place_of_worship", _) => (History, "Place of worship"),
        ("art_gallery", "gallery") => (History, "Gallery"),
        ("attraction", _) => (History, "Sight to see"),
        ("cemetery", _) => (History, "Graveyard"),
        _ => return None,
    })
}

fn things(piece: &Piece) -> impl Iterator<Item = (&Layer, &Feature, Subject, &'static str)> {
    piece.layer("poi").into_iter().flat_map(|layer| {
        layer.features.iter().filter(|feature| feature.shape == Shape::Points).filter_map(move |feature| {
            let class = layer.words(feature, "class").unwrap_or_default();
            let (subject, what) = thing(class, layer.words(feature, "subclass").unwrap_or_default())?;
            Some((layer, feature, subject, what))
        })
    })
}

/// What can be written on this square, in no order.
pub fn names(piece: &Piece, key: Key) -> Vec<Name> {
    let source = key.source();
    let across = (1u32 << (key.z - source.z)) as f32;
    let (left, top) = ((key.x - (source.x << (key.z - source.z))) as f32 / across, (key.y - (source.y << (key.z - source.z))) as f32 / across);
    // Each name belongs to one square, so that it is not written twice.
    let here = |[x, y]: [f32; 2]| (left..left + 1.0 / across).contains(&x) && (top..top + 1.0 / across).contains(&y);
    let mut all = Vec::new();
    let mut add = |text: &str, at: [f32; 2], class: Class, rank: f32| all.push(Name { text: text.to_owned(), at: world(source, at), class, rank, angle: 0.0, room: 0.0 });
    let points = |name: &str| piece.layer(name).into_iter().flat_map(|layer| layer.features.iter().filter(|feature| feature.shape == Shape::Points).filter_map(move |feature| Some((layer, feature, *feature.parts.first()?.first()?))));
    for (layer, feature, at) in points("place").filter(|(.., at)| here(*at)) {
        let Some(name) = called(layer, feature) else { continue };
        let class = match layer.words(feature, "class").unwrap_or_default() {
            "country" if key.z < 7 => Class::Country,
            "city" if key.z < 15 => Class::City,
            "town" if key.z > 6 && key.z < 16 => Class::Town,
            "village" if key.z > 9 && key.z < 17 => Class::Village,
            "suburb" if key.z > 11 && key.z < 17 => Class::Quarter,
            "hamlet" | "quarter" | "neighbourhood" | "isolated_dwelling" if key.z > 13 && key.z < 18 => Class::Quarter,
            _ => continue,
        };
        add(name, at, class, layer.number(feature, "rank").unwrap_or(50.0) as f32);
    }
    for (layer, feature, at) in points("water_name").filter(|(.., at)| here(*at)) {
        if let Some(name) = called(layer, feature) {
            add(name, at, Class::Water, 0.0);
        }
    }
    if key.z > 16 {
        for (layer, feature, at) in points("housenumber").filter(|(.., at)| here(*at)) {
            if let Some(number) = layer.words(feature, "housenumber").filter(|number| number.len() < 8) {
                add(number, at, Class::House, 0.0);
            }
        }
    }
    for (layer, feature, subject, what) in things(piece) {
        let Some(at) = feature.parts.first().and_then(|part| part.first()).copied().filter(|at| here(*at)) else { continue };
        let rank = layer.number(feature, "rank").unwrap_or(100.0) as f32;
        let station = ["Railway station", "Underground station", "Bus station", "Hospital", "Castle"].contains(&what);
        // The closer the map, the more there is room for.
        let shown = match key.z {
            ..13 => false,
            13 => station,
            14 => station || rank < 5.0,
            15 => station || rank < 20.0,
            16 => rank < 80.0,
            _ => true,
        };
        if shown && !["Bench", "Post box"].contains(&what) {
            add(called(layer, feature).unwrap_or(what), at, Class::Thing(subject), if station { -1.0 } else { rank });
        }
    }
    if key.z > 11
        && let Some(layer) = piece.layer("transportation_name")
    {
        for feature in layer.features.iter().filter(|feature| feature.shape == Shape::Lines) {
            let class = layer.words(feature, "class").unwrap_or_default();
            let rank = ["motorway", "trunk", "primary", "secondary", "tertiary", "minor"].iter().position(|name| *name == class).unwrap_or(9) as f32;
            if rank > 4.0 && key.z < 15 || rank > 5.0 && key.z < 16 {
                continue;
            }
            let Some(name) = called(layer, feature).or_else(|| layer.words(feature, "ref")) else { continue };
            // The longest stretch of it on this square.
            let runs = feature.parts.iter().flat_map(|part| part.split(|point| !here(*point)));
            let long = |run: &[[f32; 2]]| run.windows(2).map(|pair| away(pair[0], pair[1])).sum::<f32>();
            let whole = || feature.parts.iter().flat_map(|part| part.windows(2)).filter(|pair| here(middle(pair[0], pair[1])));
            let best = runs.chain(whole()).map(|run| (long(run), run)).filter(|(long, _)| *long > 0.0).max_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, run)) = best else { continue };
            let Some((from, to)) = straightest(run) else { continue };
            let angle = (to[1] - from[1]).atan2(to[0] - from[0]);
            let half = std::f32::consts::FRAC_PI_2;
            let angle = if angle > half { angle - 2.0 * half } else if angle < -half { angle + 2.0 * half } else { angle };
            let room = f64::from(away(from, to)) / f64::from(1u32 << source.z);
            all.push(Name { text: name.to_owned(), at: world(source, middle(from, to)), class: Class::Road, rank, angle, room });
        }
    }
    all
}

/// Where on the picture a name goes.
pub struct Placed<'a, T> {
    pub name: &'a Name,
    /// The middle of its words.
    pub middle: [f32; 2],
    /// The thing itself, when it is drawn as a dot above its name.
    pub dot: Option<[f32; 2]>,
    /// Whatever the measuring gave.
    pub words: T,
}

/// Chooses the names that fit, the most important first. One that would lie on
/// another, or on what is `taken` (left, top, right and bottom), is left out.
/// `points` is how wide the whole world is on this picture.
pub fn place<'a, T>(names: impl IntoIterator<Item = &'a Name>, at: impl Fn([f64; 2]) -> [f32; 2], points: f64, inside: [f32; 4], mut taken: Vec<[f32; 4]>, mut measure: impl FnMut(&Name) -> ([f32; 2], T)) -> Vec<Placed<'a, T>> {
    let order = |class: Class| match class {
        Class::Country => 0,
        Class::City => 1,
        Class::Town => 2,
        Class::Village => 3,
        Class::Road => 4,
        Class::Quarter => 5,
        Class::Water => 6,
        Class::Thing(_) => 7,
        Class::House => 8,
    };
    let mut names: Vec<&Name> = names.into_iter().collect();
    names.sort_by(|a, b| order(a.class).cmp(&order(b.class)).then(a.rank.total_cmp(&b.rank)));
    let mut placed: Vec<Placed<T>> = Vec::new();
    for name in names {
        let there = at(name.at);
        if there[0] < inside[0] || there[0] > inside[2] || there[1] < inside[1] || there[1] > inside[3] {
            continue;
        }
        let again = if name.class == Class::Road { 330.0 } else { 260.0 };
        if placed.iter().any(|one| one.name.text == name.text && away(one.dot.unwrap_or(one.middle), there) < again) {
            continue;
        }
        let ([wide, tall], words) = measure(name);
        if name.class == Class::Road && f64::from(wide) > name.room * points {
            continue;
        }
        let dot = matches!(name.class, Class::Thing(_)).then_some(there);
        let middle = if dot.is_some() { [there[0], there[1] + 7.0 + tall / 2.0] } else { there };
        let (sin, cos) = name.angle.sin_cos();
        let half = [(wide * cos.abs() + tall * sin.abs()) / 2.0 + 4.0, (wide * sin.abs() + tall * cos.abs()) / 2.0 + 1.0];
        let mut area = [middle[0] - half[0], middle[1] - half[1], middle[0] + half[0], middle[1] + half[1]];
        if dot.is_some() {
            area[1] = there[1] - 5.0;
        }
        if taken.iter().any(|other| area[0] < other[2] && area[2] > other[0] && area[1] < other[3] && area[3] > other[1]) {
            continue;
        }
        taken.push(area);
        placed.push(Placed { name, middle, dot, words });
    }
    placed
}

/// The town, city or village that a spot is in, as well as can be told from where
/// their names are written.
pub fn town_at<'a>(pieces: impl IntoIterator<Item = (Key, &'a Piece)>, spot: Spot) -> Option<String> {
    let mut best: Option<(f64, String)> = None;
    for (key, piece) in pieces {
        let Some(layer) = piece.layer("place") else { continue };
        for feature in &layer.features {
            // The middle of a city is further from its edges than that of a village.
            let reach = match layer.words(feature, "class") {
                Some("city") => 9000.0,
                Some("town") => 4000.0,
                Some("village") => 1500.0,
                _ => continue,
            };
            let (Some(at), Some(name)) = (feature.parts.first().and_then(|part| part.first()), called(layer, feature)) else { continue };
            let far = spot.to(Spot::from_flat(world(key, *at))) / reach;
            if far < 1.5 && best.as_ref().is_none_or(|(known, _)| far < *known) {
                best = Some((far, name.to_owned()));
            }
        }
    }
    best.map(|(_, name)| name)
}

fn away(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn middle(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

/// The ends of the longest part that hardly bends, so that a name can lie on it.
fn straightest(run: &[[f32; 2]]) -> Option<([f32; 2], [f32; 2])> {
    let mut best = None;
    let mut most = 0.0;
    let mut start = 0;
    let mut long = 0.0;
    for end in 1..run.len() {
        long += away(run[end - 1], run[end]);
        while start + 1 < end && away(run[start], run[end]) < long * 0.985 {
            long -= away(run[start], run[start + 1]);
            start += 1;
        }
        if long > most {
            (most, best) = (long, Some((run[start], run[end])));
        }
    }
    best
}

/// What is within this many metres, the nearest first.
pub fn near<'a>(pieces: impl IntoIterator<Item = (Key, &'a Piece)>, spot: Spot, metres: f64, subject: Subject) -> Vec<(f64, Near)> {
    let mut found: Vec<(f64, Near)> = Vec::new();
    for (key, piece) in pieces {
        for (layer, feature, of, what) in things(piece).filter(|(_, _, of, _)| *of == subject) {
            let Some(at) = feature.parts.first().and_then(|part| part.first()) else { continue };
            let there = Spot::from_flat(world(key, *at));
            let far = spot.to(there);
            if far <= metres {
                let name = called(layer, feature).filter(|name| !name.eq_ignore_ascii_case(what)).unwrap_or_default().to_owned();
                found.push((far, Near { name, what, subject: of, spot: there }));
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Things on the edge of a piece are in the next one too, and a bus stop has two sides.
    let mut kept: Vec<(f64, Near)> = Vec::new();
    for (far, one) in found {
        let again = |known: &Near| known.what == one.what && known.name == one.name && known.spot.to(one.spot) < if one.name.is_empty() { 5.0 } else if one.subject == Subject::Travel { 150.0 } else { 60.0 };
        if !kept.iter().any(|(_, known)| again(known)) {
            kept.push((far, one));
        }
        if kept.len() >= 60 {
            break;
        }
    }
    kept
}

/// The nearest road with a name, if there is one within `metres`.
pub fn road_at(piece: &Piece, key: Key, spot: Spot, metres: f64) -> Option<String> {
    let [x, y] = spot.flat();
    let across = f64::from(1u32 << key.z);
    let point = [(x * across - f64::from(key.x)) as f32, (y * across - f64::from(key.y)) as f32];
    // How many metres the piece is across, here.
    let wide = 40_075_016.7 * spot.north.to_radians().cos() / across;
    let layer = piece.layer("transportation_name")?;
    let nearest = |feature: &Feature| feature.parts.iter().flat_map(|part| part.windows(2)).map(|pair| beside(point, pair[0], pair[1])).fold(f32::MAX, f32::min);
    let roads = layer.features.iter().filter(|feature| feature.shape == Shape::Lines).filter_map(|feature| Some((nearest(feature), called(layer, feature)?)));
    let (far, name) = roads.min_by(|a, b| a.0.total_cmp(&b.0))?;
    (f64::from(far) * wide <= metres).then(|| name.to_owned())
}

fn beside(point: [f32; 2], from: [f32; 2], to: [f32; 2]) -> f32 {
    let (ex, ey) = (to[0] - from[0], to[1] - from[1]);
    let long = ex * ex + ey * ey;
    let part = if long > 0.0 { (((point[0] - from[0]) * ex + (point[1] - from[1]) * ey) / long).clamp(0.0, 1.0) } else { 0.0 };
    away(point, [from[0] + part * ex, from[1] + part * ey])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{open, piece::tests::layer};

    fn zig(value: i64) -> u64 {
        ((value << 1) ^ (value >> 63)) as u64
    }

    fn point(x: i64, y: i64) -> [u64; 3] {
        [1 << 3 | 1, zig(x), zig(y)]
    }

    const KEY: Key = Key { z: 14, x: 8142, y: 5264 };

    #[test]
    fn a_road_is_written_along_itself_and_never_upside_down() {
        // From right to left, with a corner near its end.
        let road = [1 << 3 | 1, zig(3000), zig(2000), 2 << 3 | 2, zig(-2000), zig(0), zig(0), zig(300)];
        let piece = open(&layer("transportation_name", 2, &road, &[("name", "Mill Lane"), ("class", "primary")])).unwrap();
        let all = names(&piece, KEY);
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].text.as_str(), all[0].class), ("Mill Lane", Class::Road));
        assert!(all[0].angle.abs() < 0.01 && (all[0].room * 16384.0 - 2000.0 / 4096.0).abs() < 1e-6, "{:?}", all[0]);
        let spot = Spot::from_flat(world(KEY, [2000.0 / 4096.0, 2010.0 / 4096.0]));
        assert_eq!(road_at(&piece, KEY, spot, 30.0).as_deref(), Some("Mill Lane"));
        assert_eq!(road_at(&piece, KEY, Spot::from_flat(world(KEY, [0.1, 0.9])), 30.0), None);
    }

    #[test]
    fn what_is_near_is_found_once_in_ordinary_words() {
        let bytes = |x: i64, y: i64, class: &str, name: &str| layer("poi", 1, &point(x, y), &[("class", class), ("subclass", class), ("name", name)]);
        let pieces = [bytes(100, 100, "museum", "Railway Museum"), bytes(4196, 100, "museum", "Railway Museum"), bytes(200, 100, "museum", "Castle Museum"), bytes(100, 100, "toilets", "")].map(|bytes| open(&bytes).unwrap());
        let left = Key { x: KEY.x - 1, ..KEY };
        let here = Spot::from_flat(world(KEY, [0.0, 100.0 / 4096.0]));
        let all = near([(KEY, &pieces[0]), (left, &pieces[1]), (KEY, &pieces[2]), (KEY, &pieces[3])], here, 500.0, Subject::History);
        let names: Vec<_> = all.iter().map(|(_, one)| (one.name.as_str(), one.what)).collect();
        assert_eq!(names, [("Railway Museum", "Museum"), ("Castle Museum", "Museum")]);
        let toilets = near([(KEY, &pieces[3])], here, 500.0, Subject::Toilets);
        assert_eq!((toilets[0].1.name.as_str(), toilets[0].1.what), ("", "Toilets"));
        assert!(near([(KEY, &pieces[3])], here, 5.0, Subject::Toilets).is_empty());
    }
}
