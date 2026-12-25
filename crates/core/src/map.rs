//! Places, journeys and the arithmetic of a map. Nothing here is fetched.

use chrono::NaiveDate;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::f64::consts::PI;

/// Somewhere on the earth, in degrees.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub north: f64,
    pub east: f64,
}

/// The map ends here, short of the poles.
const EDGE: f64 = 85.0;
const EARTH: f64 = 6_371_008.8;
const MILE: f64 = 1609.344;
const YARD: f64 = 0.9144;

impl Spot {
    pub fn new(north: f64, east: f64) -> Self {
        Self { north, east }
    }

    /// `None` for numbers that are nowhere.
    pub fn checked(north: f64, east: f64) -> Option<Self> {
        ((-90.0..=90.0).contains(&north) && (-180.0..=180.0).contains(&east)).then_some(Self { north, east })
    }

    /// Where it is on a flat square map of the world, from 0 to 1 each way.
    pub fn flat(self) -> [f64; 2] {
        let north = self.north.clamp(-EDGE, EDGE).to_radians();
        [self.east / 360.0 + 0.5, 0.5 - north.tan().asinh() / (2.0 * PI)]
    }

    pub fn from_flat([x, y]: [f64; 2]) -> Self {
        let north = (PI * (1.0 - 2.0 * y.clamp(0.0, 1.0))).sinh().atan().to_degrees();
        Self { north: north.clamp(-EDGE, EDGE), east: ((x - 0.5) * 360.0).clamp(-180.0, 180.0) }
    }

    /// Metres, as the crow flies.
    pub fn to(self, other: Self) -> f64 {
        let (a, b) = (self.north.to_radians(), other.north.to_radians());
        let (up, across) = ((b - a) / 2.0, (other.east - self.east).to_radians() / 2.0);
        let part = up.sin().powi(2) + a.cos() * b.cos() * across.sin().powi(2);
        2.0 * EARTH * part.sqrt().min(1.0).asin()
    }

    /// Which way the other one is, such as "north-east".
    pub fn way_to(self, other: Self) -> &'static str {
        let (a, b) = (self.north.to_radians(), other.north.to_radians());
        let across = (other.east - self.east).to_radians();
        let angle = (across.sin() * b.cos()).atan2(a.cos() * b.sin() - a.sin() * b.cos() * across.cos());
        crate::weather::wind_from(angle.to_degrees())
    }
}

/// "150 yards" or "2.4 miles", as British road signs say it.
pub fn distance(metres: f64) -> String {
    let miles = metres / MILE;
    if metres < 10.0 {
        "a few steps".into()
    } else if miles < 0.35 {
        format!("{:.0} yards", ((metres / YARD / 10.0).round() * 10.0).max(10.0))
    } else if miles < 9.95 {
        let text = format!("{miles:.1}");
        let text = text.trim_end_matches(".0");
        format!("{text} mile{}", if text == "1" { "" } else { "s" })
    } else {
        format!("{miles:.0} miles")
    }
}

pub fn miles(metres: f64) -> f64 {
    metres / MILE
}

/// "about 25 minutes" or "about 2 hours 10 minutes".
pub fn how_long(seconds: f64) -> String {
    let minutes = (seconds / 60.0).round().max(1.0) as u64;
    // Nobody can plan a long journey to the minute.
    let minutes = if minutes > 90 { minutes.div_ceil(5) * 5 } else { minutes };
    let some = |count: u64, name: &str| format!("{count} {name}{}", if count == 1 { "" } else { "s" });
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("about {}", some(minutes, "minute")),
        (hours, 0) => format!("about {}", some(hours, "hour")),
        (hours, minutes) => format!("about {} {}", some(hours, "hour"), some(minutes, "minute")),
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum How {
    #[default]
    Drive,
    Walk,
    Cycle,
    /// By bus, train or tram.
    Ride,
    /// A line of the user's own, straight from each point to the next.
    Own,
}

impl How {
    pub const ALL: [Self; 5] = [Self::Drive, Self::Walk, Self::Cycle, Self::Ride, Self::Own];

    pub fn name(self) -> &'static str {
        match self {
            Self::Drive => "Drive",
            Self::Walk => "Walk",
            Self::Cycle => "Cycle",
            Self::Ride => "Bus or train",
            Self::Own => "Draw my own",
        }
    }

    /// Used in "A drive to York".
    pub fn journey(self) -> &'static str {
        match self {
            Self::Drive => "A drive",
            Self::Walk => "A walk",
            Self::Cycle => "A bicycle ride",
            Self::Ride => "By bus or train",
            Self::Own => "My own way",
        }
    }

    /// Whether the way is worked out along the roads and paths.
    pub fn finds_way(self) -> bool {
        matches!(self, Self::Drive | Self::Walk | Self::Cycle)
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Stop {
    pub name: String,
    pub spot: Spot,
}

/// What to do somewhere on the way.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Step {
    pub words: String,
    /// How far it is from here to the next one.
    pub metres: f64,
    pub spot: Spot,
}

/// Many points, kept as one short word, as map services do.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Line(pub Vec<Spot>);

impl Line {
    /// Google's way of writing a line, to about a metre.
    pub fn read(text: &str) -> Option<Self> {
        let mut bytes = text.bytes();
        let mut spots = Vec::new();
        let mut at = [0i64; 2];
        while bytes.len() > 0 {
            for side in &mut at {
                let mut number = 0i64;
                for shift in (0..40).step_by(5) {
                    let part = i64::from(bytes.next()?.checked_sub(63)?);
                    number |= (part & 0x1f) << shift;
                    if part < 0x20 {
                        break;
                    }
                }
                *side += (number >> 1) ^ -(number & 1);
            }
            spots.push(Spot::checked(at[0] as f64 / 1e5, at[1] as f64 / 1e5)?);
        }
        Some(Self(spots))
    }

    pub fn write(&self) -> String {
        let mut text = String::new();
        let mut before = [0i64; 2];
        for spot in &self.0 {
            let now = [spot.north, spot.east].map(|side| (side * 1e5).round() as i64);
            for (side, old) in now.iter().zip(before) {
                let change = side - old;
                let mut number = (change << 1) ^ (change >> 63);
                while number >= 0x20 {
                    text.push(char::from((number & 0x1f | 0x20) as u8 + 63));
                    number >>= 5;
                }
                text.push(char::from(number as u8 + 63));
            }
            before = now;
        }
        text
    }

    pub fn metres(&self) -> f64 {
        self.0.windows(2).map(|pair| pair[0].to(pair[1])).sum()
    }

    /// Leaves out points that nobody could see were gone.
    pub fn thinned(self, metres: f64) -> Self {
        let spots = self.0;
        if spots.len() < 3 {
            return Self(spots);
        }
        let mut kept = vec![false; spots.len()];
        kept[0] = true;
        kept[spots.len() - 1] = true;
        let mut parts = vec![(0, spots.len() - 1)];
        while let Some((from, to)) = parts.pop() {
            let furthest = (from + 1..to).map(|at| (at, beside(spots[at], spots[from], spots[to]))).max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((at, _)) = furthest.filter(|(_, away)| *away > metres) {
                kept[at] = true;
                parts.extend([(from, at), (at, to)]);
            }
        }
        Self(spots.into_iter().zip(kept).filter_map(|(spot, keep)| keep.then_some(spot)).collect())
    }
}

/// How many metres a spot is from the line between two others.
fn beside(spot: Spot, from: Spot, to: Spot) -> f64 {
    let shrink = from.north.to_radians().cos();
    let degree = EARTH.to_radians();
    let flat = |other: Spot| ((other.east - from.east) * shrink * degree, (other.north - from.north) * degree);
    let ((x, y), (ex, ey)) = (flat(spot), flat(to));
    let long = ex * ex + ey * ey;
    let part = if long > 0.0 { ((x * ex + y * ey) / long).clamp(0.0, 1.0) } else { 0.0 };
    (x - part * ex).hypot(y - part * ey)
}

impl Serialize for Line {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&self.write())
    }
}

impl<'de> Deserialize<'de> for Line {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        Self::read(&String::deserialize(from)?).ok_or_else(|| serde::de::Error::custom("not a line"))
    }
}

/// The way found between the stops.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Way {
    pub line: Line,
    pub metres: f64,
    pub seconds: f64,
    pub steps: Vec<Step>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Journey {
    /// 0 until it is kept.
    pub id: u64,
    pub name: String,
    pub how: How,
    pub stops: Vec<Stop>,
    /// Times, tickets, or anything else to remember.
    pub note: String,
    pub way: Option<Way>,
    /// The days it was made.
    pub went: Vec<NaiveDate>,
}

impl Journey {
    pub const MOST_STOPS: usize = 12;
    /// A line of one's own turns more often than there are stops.
    pub const MOST_POINTS: usize = 300;

    pub fn most(&self) -> usize {
        if self.how == How::Own { Self::MOST_POINTS } else { Self::MOST_STOPS }
    }

    /// After the stops have changed.
    pub fn changed(&mut self) {
        self.way = None;
        if self.how == How::Own && self.stops.len() > 1 {
            let line = Line(self.stops.iter().map(|stop| stop.spot).collect());
            // At an easy walking pace.
            let metres = line.metres();
            self.way = Some(Way { metres, seconds: metres / 1.25, line, steps: Vec::new() });
        }
    }

    pub fn is_ready(&self) -> bool {
        self.stops.len() > 1
    }

    /// What it is called when the user has not said.
    pub fn title(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.trim().to_owned();
        }
        match (self.how, self.stops.first(), self.stops.last()) {
            (How::Own, Some(first), _) => format!("My own way from {}", short(&first.name)),
            (how, Some(first), Some(last)) if self.is_ready() => format!("{} from {} to {}", how.journey(), short(&first.name), short(&last.name)),
            _ => "A new journey".into(),
        }
    }

    /// "12 miles, about 35 minutes".
    pub fn length(&self) -> Option<String> {
        let way = self.way.as_ref()?;
        Some(if self.how == How::Own { format!("{}, {} on foot", distance(way.metres), how_long(way.seconds)) } else { format!("{}, {}", distance(way.metres), how_long(way.seconds)) })
    }

    /// All of it in words, for reading aloud and for the AI.
    pub fn said(&self) -> String {
        let mut said = format!("{}.", self.title());
        if let Some(length) = self.length() {
            said += &format!(" {length}.");
        }
        if let Some(way) = &self.way {
            for (index, step) in way.steps.iter().enumerate() {
                said += &format!(" {}. {}", index + 1, step.said());
            }
        }
        if !self.note.trim().is_empty() {
            said += &format!(" Your note: {}", self.note.trim());
        }
        said
    }

    /// Google works out buses and trains, when it is asked at this address. It is
    /// told only where the journey begins and ends.
    pub fn times(&self) -> Option<String> {
        let (first, last) = (self.stops.first()?, self.stops.last().filter(|_| self.is_ready())?);
        let place = |stop: &Stop| format!("{:.5}%2C{:.5}", stop.spot.north, stop.spot.east);
        Some(format!("https://www.google.com/maps/dir/?api=1&origin={}&destination={}&travelmode=transit", place(first), place(last)))
    }
}

impl Step {
    pub fn said(&self) -> String {
        if self.metres < 10.0 { format!("{}.", self.words) } else { format!("{}, then go on for {}.", self.words, distance(self.metres)) }
    }
}

/// The first part of a long address.
pub fn short(name: &str) -> &str {
    name.split(',').next().unwrap_or(name).trim()
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Sort {
    Home,
    Friend,
    Health,
    Shop,
    /// Somewhere the user has been, or that means something to them.
    Memory,
    #[default]
    Other,
}

impl Sort {
    pub const ALL: [Self; 6] = [Self::Home, Self::Friend, Self::Health, Self::Shop, Self::Memory, Self::Other];

    pub fn name(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Friend => "Family or friend",
            Self::Health => "Doctor or hospital",
            Self::Shop => "Shop or café",
            Self::Memory => "A memory",
            Self::Other => "Something else",
        }
    }
}

/// A place the user has marked, with what they wrote about it.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Mark {
    pub id: u64,
    pub name: String,
    pub note: String,
    pub sort: Sort,
    pub spot: Spot,
    /// The days they went there.
    pub went: Vec<NaiveDate>,
}

impl Default for Mark {
    fn default() -> Self {
        Self { id: 0, name: String::new(), note: String::new(), sort: Sort::default(), spot: Spot::new(0.0, 0.0), went: Vec::new() }
    }
}

/// All that is kept about the map.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Atlas {
    pub marks: Vec<Mark>,
    pub journeys: Vec<Journey>,
    /// What was on the screen last, and how close.
    pub place: Option<(Spot, u8)>,
    /// The journey being planned, so that it is still there tomorrow.
    pub plan: Journey,
    last: u64,
}

/// One day in the history.
#[derive(Clone, PartialEq, Debug)]
pub enum Been {
    Journey(u64),
    Mark(u64),
}

impl Atlas {
    fn next(&mut self) -> u64 {
        let known = self.marks.iter().map(|mark| mark.id).chain(self.journeys.iter().map(|journey| journey.id)).max().unwrap_or(0);
        self.last = self.last.max(known) + 1;
        self.last
    }

    pub fn mark(&self, id: u64) -> Option<&Mark> {
        self.marks.iter().find(|mark| mark.id == id)
    }

    pub fn journey(&self, id: u64) -> Option<&Journey> {
        self.journeys.iter().find(|journey| journey.id == id)
    }

    /// Adds it, or changes the one it was. Returns its number.
    pub fn keep_mark(&mut self, mut mark: Mark) -> u64 {
        tidy(&mut mark.went);
        if mark.id == 0 {
            mark.id = self.next();
        }
        let id = mark.id;
        match self.marks.iter_mut().find(|known| known.id == id) {
            Some(known) => *known = mark,
            None => self.marks.push(mark),
        }
        self.marks.sort_by_key(|mark| mark.name.to_lowercase());
        id
    }

    pub fn keep_journey(&mut self, mut journey: Journey) -> u64 {
        tidy(&mut journey.went);
        if journey.id == 0 {
            journey.id = self.next();
        }
        let id = journey.id;
        match self.journeys.iter_mut().find(|known| known.id == id) {
            Some(known) => *known = journey,
            None => self.journeys.insert(0, journey),
        }
        id
    }

    pub fn forget(&mut self, id: u64) {
        self.marks.retain(|mark| mark.id != id);
        self.journeys.retain(|journey| journey.id != id);
        if self.plan.id == id {
            self.plan.id = 0;
        }
    }

    /// Everywhere the user has been, the newest first.
    pub fn history(&self) -> Vec<(NaiveDate, Been)> {
        let journeys = self.journeys.iter().flat_map(|journey| journey.went.iter().map(|day| (*day, Been::Journey(journey.id))));
        let marks = self.marks.iter().flat_map(|mark| mark.went.iter().map(|day| (*day, Been::Mark(mark.id))));
        let mut all: Vec<_> = journeys.chain(marks).collect();
        all.sort_by_key(|(day, _)| std::cmp::Reverse(*day));
        all
    }

    /// The user's own places with these words in their name.
    pub fn find(&self, typed: &str) -> Vec<Stop> {
        let typed = typed.trim().to_lowercase();
        let found = self.marks.iter().filter(|mark| !typed.is_empty() && (mark.name.to_lowercase().contains(&typed) || typed == "home" && mark.sort == Sort::Home));
        found.map(|mark| Stop { name: mark.name.clone(), spot: mark.spot }).collect()
    }
}

fn tidy(days: &mut Vec<NaiveDate>) {
    days.sort_unstable();
    days.dedup();
}

#[cfg(test)]
mod tests {
    use super::*;

    const YORK: Spot = Spot { north: 53.9583, east: -1.0803 };
    const LEEDS: Spot = Spot { north: 53.7947, east: -1.5478 };

    fn stop(name: &str, spot: Spot) -> Stop {
        Stop { name: name.into(), spot }
    }

    #[test]
    fn the_flat_map_and_back() {
        assert_eq!(Spot::new(0.0, 0.0).flat(), [0.5, 0.5]);
        for spot in [YORK, LEEDS, Spot::new(-33.86, 151.2), Spot::new(84.0, -179.0)] {
            let back = Spot::from_flat(spot.flat());
            assert!((back.north - spot.north).abs() < 1e-9 && (back.east - spot.east).abs() < 1e-9);
        }
        let pole = Spot::new(90.0, 0.0).flat();
        assert!(pole[1] > 0.0 && pole[1].is_finite());
        assert!(Spot::checked(f64::NAN, 0.0).is_none() && Spot::checked(91.0, 0.0).is_none());
    }

    #[test]
    fn distances_are_as_people_say_them() {
        // 35.6 kilometres between the stations.
        assert!((YORK.to(LEEDS) - 35_600.0).abs() < 200.0, "{}", YORK.to(LEEDS));
        assert_eq!((YORK.way_to(LEEDS), LEEDS.way_to(YORK)), ("south-west", "north-east"));
        assert_eq!([0.0, 100.0, 500.0, 1000.0, 1609.0, 35_600.0].map(distance), ["a few steps", "110 yards", "550 yards", "0.6 miles", "1 mile", "22 miles"]);
        assert_eq!([10.0, 60.0, 1500.0, 3600.0, 3660.0, 7990.0].map(how_long), ["about 1 minute", "about 1 minute", "about 25 minutes", "about 1 hour", "about 1 hour 1 minute", "about 2 hours 15 minutes"]);
    }

    #[test]
    fn a_line_is_kept_as_a_word() {
        // The example that Google gives.
        let line = Line::read("_p~iF~ps|U_ulLnnqC_mqNvxq`@").unwrap();
        assert_eq!(line.0, [Spot::new(38.5, -120.2), Spot::new(40.7, -120.95), Spot::new(43.252, -126.453)]);
        assert_eq!(line.write(), "_p~iF~ps|U_ulLnnqC_mqNvxq`@");
        assert_eq!(Line::read("").unwrap(), Line::default());
        for bad in ["_", "\u{1}\u{1}", "é", "~~~~~~~~~~~~~~~~~~~~~~~", "_p~iF"] {
            assert!(Line::read(bad).is_none(), "{bad}");
        }
        let kept = serde_json::to_string(&line).unwrap();
        assert_eq!(serde_json::from_str::<Line>(&kept).unwrap(), line);
    }

    #[test]
    fn a_line_is_thinned_where_it_is_straight() {
        let straight: Vec<Spot> = (0..100).map(|step| Spot::new(53.0 + f64::from(step) * 0.0001, -1.0)).collect();
        let mut bent = straight.clone();
        bent.push(Spot::new(53.0099, -0.99));
        assert_eq!(Line(straight).thinned(3.0).0.len(), 2);
        assert_eq!(Line(bent).thinned(3.0).0.len(), 3);
    }

    #[test]
    fn my_own_line_is_measured_and_others_wait_for_a_way() {
        let mut journey = Journey { how: How::Own, stops: vec![stop("Home, York", YORK), stop("", LEEDS)], ..Journey::default() };
        journey.changed();
        assert_eq!(journey.length().unwrap(), "22 miles, about 7 hours 55 minutes on foot");
        assert_eq!(journey.title(), "My own way from Home");
        journey.how = How::Drive;
        journey.stops[1].name = "Leeds station, New Station Street".into();
        journey.changed();
        assert!(journey.way.is_none());
        assert_eq!(journey.title(), "A drive from Home to Leeds station");
        assert_eq!(journey.times().unwrap(), "https://www.google.com/maps/dir/?api=1&origin=53.95830%2C-1.08030&destination=53.79470%2C-1.54780&travelmode=transit");
        assert!(Journey::default().times().is_none());
    }

    #[test]
    fn history_is_the_newest_first_and_nothing_is_numbered_twice() {
        let day = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let mut atlas = Atlas::default();
        let walk = atlas.keep_journey(Journey { went: vec![day(3), day(20), day(3)], ..Journey::default() });
        let gran = atlas.keep_mark(Mark { name: "Gran's house".into(), went: vec![day(10)], sort: Sort::Memory, ..Mark::default() });
        assert_eq!(atlas.history(), [(day(20), Been::Journey(walk)), (day(10), Been::Mark(gran)), (day(3), Been::Journey(walk))]);
        atlas.plan.id = walk;
        atlas.forget(walk);
        assert_eq!((atlas.history().len(), atlas.plan.id), (1, 0));
        atlas.forget(gran);
        assert!(atlas.keep_mark(Mark { name: "Shop".into(), sort: Sort::Home, ..Mark::default() }) > gran);
        assert_eq!((atlas.find("SHO").len(), atlas.find("home").len(), atlas.find(" ").len()), (1, 1, 0));
        let again: Atlas = serde_json::from_str(&serde_json::to_string(&atlas).unwrap()).unwrap();
        assert_eq!(again, atlas);
        // A file from before or after this version still opens.
        assert_eq!(serde_json::from_str::<Atlas>("{}").unwrap(), Atlas::default());
    }
}
