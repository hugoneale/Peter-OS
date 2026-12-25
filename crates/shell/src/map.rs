//! Keeps the map: the user's places and journeys, what is on the screen, and the
//! pieces of the map, which are fetched and drawn on threads of their own.

use crate::{app::App, paper::{away, ready}, sheets::Sheet, theme::Look};
use companion_core::{
    intent::Page,
    map::{Atlas, How, Journey, Mark, Sort, Spot, Stop, Way},
    storage::Store,
};
use companion_feeds::{Trouble, maps};
use companion_map::{CLOSEST, Colours, DEEPEST, FURTHEST, Key, Name, Near, Piece, Subject};
use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions, Vec2};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant, SystemTime},
};

/// How many points across one square is, at its own size.
pub const SQUARE: f64 = 512.0;
/// How far around the user looks for toilets and benches.
pub const NEARBY: f64 = 800.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Plan,
    Places,
    Near,
    History,
}

/// What a place is being looked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Purpose {
    /// Only to see it.
    #[default]
    Look,
    /// To be this stop instead of the one that is there, or the next one.
    Stop(usize),
    /// To go between the last two.
    Between,
}

/// What pressing the map does, when it is not the usual.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pressing {
    Choose(Purpose),
    /// The place whose form was open is really here.
    Move,
    /// Each press goes on with the user's own line.
    Draw,
}

/// What is on the screen.
pub struct Sight {
    /// On the flat map of the world.
    pub centre: [f64; 2],
    pub zoom: f64,
    /// Where the zoom is going. The map is only sharp at whole steps.
    pub target: u8,
    /// What stays where it is while it goes there, in points from the middle.
    pub hold: Vec2,
    pub size: Vec2,
    pub wheel: f32,
}

impl Sight {
    pub fn points(&self) -> f64 {
        SQUARE * self.zoom.exp2()
    }

    pub fn spot(&self) -> Spot {
        Spot::from_flat(self.centre)
    }

    pub fn move_by(&mut self, points: Vec2) {
        let scale = self.points();
        self.centre = [(self.centre[0] + f64::from(points.x) / scale).clamp(0.0, 1.0), (self.centre[1] + f64::from(points.y) / scale).clamp(0.0, 1.0)];
    }

    /// Closer or further away. False at the end.
    pub fn step(&mut self, closer: bool, hold: Vec2) -> bool {
        let next = if closer { self.target + 1 } else { self.target - 1 };
        let possible = (FURTHEST..=CLOSEST).contains(&next);
        if possible {
            self.target = next;
            self.hold = hold;
        }
        possible
    }

    pub fn show(&mut self, spot: Spot, zoom: u8) {
        self.centre = spot.flat();
        self.target = zoom.clamp(FURTHEST, CLOSEST);
        self.zoom = f64::from(self.target);
    }

    /// All of these at once, as close as they fit.
    pub fn fit(&mut self, spots: impl IntoIterator<Item = Spot>) {
        let mut around: Option<[f64; 4]> = None;
        for [x, y] in spots.into_iter().map(Spot::flat) {
            let [left, top, right, bottom] = around.unwrap_or([x, y, x, y]);
            around = Some([left.min(x), top.min(y), right.max(x), bottom.max(y)]);
        }
        let Some([left, top, right, bottom]) = around else { return };
        let (wide, tall) = (f64::from(self.size.x - 110.0).max(150.0), f64::from(self.size.y - 110.0).max(150.0));
        let most = ((wide / (right - left).max(1e-9)).min(tall / (bottom - top).max(1e-9)) / SQUARE).log2().floor();
        self.show(Spot::from_flat([(left + right) / 2.0, (top + bottom) / 2.0]), most.clamp(f64::from(FURTHEST), 16.0) as u8);
    }

    /// Goes on moving closer or further away. True while it does.
    pub fn settle(&mut self, seconds: f32) -> bool {
        let left = f64::from(self.target) - self.zoom;
        if left == 0.0 {
            return false;
        }
        let before = self.points();
        self.zoom = if left.abs() < 0.01 || cfg!(test) { f64::from(self.target) } else { self.zoom + left * (1.0 - f64::from(-seconds * 14.0).exp()) };
        let change = 1.0 / before - 1.0 / self.points();
        self.centre = [self.centre[0] + f64::from(self.hold.x) * change, self.centre[1] + f64::from(self.hold.y) * change];
        true
    }
}

pub struct Map {
    pub atlas: Atlas,
    pub sight: Option<Sight>,
    pub tab: Tab,
    pub subject: Subject,
    pub pressing: Option<Pressing>,
    /// The spot that was pressed, with what is known of it.
    pub chosen: Option<Stop>,
    pub purpose: Purpose,
    /// Where the user wants to go, while they are asked where from.
    pub going: Option<Stop>,
    pub typed: String,
    pub found: Vec<Stop>,
    pub looking: Option<Receiver<Result<Vec<Stop>, Trouble>>>,
    pub not_found: Option<&'static str>,
    pub form: Mark,
    pub journey: Journey,
    pub wrong: Option<&'static str>,
    /// Whether days are being chosen, and the month that shows them.
    pub days: Option<chrono::NaiveDate>,
    pub step: usize,
    asked: Option<Receiver<(How, Vec<Stop>, Result<Way, Trouble>)>>,
    pub trouble: Option<Trouble>,
    pub pieces: Pieces,
    pub near: Option<(Spot, Subject, u64, Vec<(f64, Near)>)>,
    pub here: Option<(Spot, u64, String)>,
    unsaved: Option<Instant>,
}

impl Map {
    pub fn new(store: &Store, folder: PathBuf) -> Self {
        let atlas: Atlas = store.load("map").0;
        Self {
            atlas,
            sight: None,
            tab: Tab::default(),
            subject: Subject::Toilets,
            pressing: None,
            chosen: None,
            purpose: Purpose::default(),
            going: None,
            typed: String::new(),
            found: Vec::new(),
            looking: None,
            not_found: None,
            form: Mark::default(),
            journey: Journey::default(),
            wrong: None,
            days: None,
            step: 0,
            asked: None,
            trouble: None,
            pieces: Pieces::new(folder),
            near: None,
            here: None,
            unsaved: None,
        }
    }

    /// After anything about the stops has changed.
    pub fn plan_changed(&mut self) {
        self.atlas.plan.changed();
        self.trouble = None;
        self.step = 0;
        self.changed();
    }

    pub fn changed(&mut self) {
        self.unsaved = Some(Instant::now());
    }

    pub fn fit_plan(&mut self) {
        let plan = &self.atlas.plan;
        let spots: Vec<Spot> = plan.way.iter().flat_map(|way| way.line.0.iter().copied()).chain(plan.stops.iter().map(|stop| stop.spot)).collect();
        if let Some(sight) = &mut self.sight {
            sight.fit(spots);
        }
    }

    /// What is at a spot, from what is already on this computer. Nobody is asked.
    pub fn name_of(&self, spot: Spot) -> String {
        if let Some(mark) = self.atlas.marks.iter().filter(|mark| mark.spot.to(spot) < 40.0).min_by(|a, b| a.spot.to(spot).total_cmp(&b.spot.to(spot))) {
            return mark.name.clone();
        }
        let key = square(spot, DEEPEST);
        let road = self.pieces.piece(key).and_then(|piece| companion_map::road_at(piece, key, spot, 60.0));
        let town = companion_map::town_at(self.pieces.all(), spot);
        match (road, town) {
            (Some(road), Some(town)) => format!("{road}, {town}"),
            (Some(road), None) => road,
            (None, Some(town)) => format!("A place in or near {town}"),
            (None, None) => "A place on the map".into(),
        }
    }
}

/// The square that a spot is in.
pub fn square(spot: Spot, z: u8) -> Key {
    let across = f64::from(1u32 << z);
    let [x, y] = spot.flat().map(|side| ((side * across) as u32).min((1 << z) - 1));
    Key { z, x, y }
}

// ---- The pieces -----------------------------------------------------------

enum Job {
    Fetch,
    Draw(Arc<Piece>, u32, Colours),
}

enum Done {
    Fetched(Key, Result<Piece, Trouble>),
    Drawn(Key, u32, Colours, ColorImage, Vec<Name>),
}

#[derive(Default)]
struct Jobs {
    /// The most wanted last.
    waiting: Vec<(Key, Job)>,
    running: HashSet<(Key, bool)>,
    over: bool,
}

type Shared = Arc<(Mutex<Jobs>, Condvar)>;

struct Picture {
    texture: TextureHandle,
    names: Arc<Vec<Name>>,
    used: u64,
}

/// The pieces that are in the memory. Everything slow is done elsewhere.
pub struct Pieces {
    pub folder: PathBuf,
    shared: Shared,
    done: Option<Receiver<Done>>,
    pieces: HashMap<Key, (Arc<Piece>, u64)>,
    pictures: HashMap<Key, Picture>,
    failed: HashMap<Key, Instant>,
    pub trouble: Option<Trouble>,
    drawn_as: Option<(u32, Colours)>,
    round: u64,
    /// Goes up whenever a piece has come.
    pub come: u64,
}

/// About 150 MB of pictures at the most, on a very sharp screen.
const MOST_PICTURES: usize = 36;
const MOST_PIECES: usize = 40;
/// Handing a picture to the screen takes a moment, so they go a few at a time.
const EACH_TIME: usize = 2;
const TRY_AGAIN: Duration = Duration::from_secs(20);
const ON_DISK: u64 = 300_000_000;
const A_MONTH: Duration = Duration::from_secs(30 * 24 * 3600);

impl Drop for Pieces {
    fn drop(&mut self) {
        self.shared.0.lock().unwrap_or_else(|lock| lock.into_inner()).over = true;
        self.shared.1.notify_all();
    }
}

impl Pieces {
    fn new(folder: PathBuf) -> Self {
        Self { folder, shared: Shared::default(), done: None, pieces: HashMap::new(), pictures: HashMap::new(), failed: HashMap::new(), trouble: None, drawn_as: None, round: 0, come: 0 }
    }

    /// Those that are in the memory now, to draw on paper.
    pub fn here(&self) -> HashMap<Key, Arc<Piece>> {
        self.pieces.iter().map(|(key, (piece, _))| (*key, piece.clone())).collect()
    }

    pub fn piece(&self, key: Key) -> Option<&Piece> {
        self.pieces.get(&key).map(|(piece, _)| &**piece)
    }

    pub fn all(&self) -> impl Iterator<Item = (Key, &Piece)> {
        self.pieces.iter().map(|(key, (piece, _))| (*key, &**piece))
    }

    pub fn picture(&mut self, key: Key) -> Option<(TextureHandle, Arc<Vec<Name>>)> {
        let picture = self.pictures.get_mut(&key)?;
        picture.used = self.round;
        Some((picture.texture.clone(), picture.names.clone()))
    }

    /// Whether anything that was asked for has still to come.
    pub fn is_busy(&self) -> bool {
        let jobs = self.shared.0.lock().unwrap_or_else(|lock| lock.into_inner());
        !jobs.waiting.is_empty() || !jobs.running.is_empty()
    }

    fn start(&mut self, ctx: &Context) {
        let (send, receive) = channel();
        self.done = Some(receive);
        let net = Arc::new(maps::Pieces::default());
        for _ in 0..3 {
            let (shared, send, net, folder, ctx) = (self.shared.clone(), send.clone(), net.clone(), self.folder.clone(), ctx.clone());
            std::thread::spawn(move || work(&shared, &send, &net, &folder, &ctx));
        }
        let folder = self.folder.clone();
        std::thread::spawn(move || tidy(&folder));
    }

    /// Takes what has come, and says what is wanted now, the most wanted first.
    /// What was wanted before and is not any more is not begun.
    pub fn want(&mut self, shown: &[Key], also: &[Key], size: u32, colours: Colours, ctx: &Context) {
        if self.done.is_none() {
            self.start(ctx);
        }
        self.round += 1;
        if self.drawn_as != Some((size, colours)) {
            self.drawn_as = Some((size, colours));
            self.pictures.clear();
        }
        let mut handed = 0;
        while handed < EACH_TIME
            && let Some(done) = self.done.as_ref().and_then(|done| done.try_recv().ok())
        {
            match done {
                Done::Fetched(key, Ok(piece)) => {
                    self.failed.remove(&key);
                    self.trouble = None;
                    self.pieces.insert(key, (Arc::new(piece), self.round));
                    self.come += 1;
                }
                Done::Fetched(key, Err(why)) => {
                    self.failed.insert(key, Instant::now());
                    self.trouble = Some(why);
                }
                Done::Drawn(key, was, with, image, names) => {
                    if (was, with) == (size, colours) {
                        let texture = ctx.load_texture(format!("map {key:?}"), image, TextureOptions::LINEAR);
                        self.pictures.insert(key, Picture { texture, names: Arc::new(names), used: self.round });
                        self.come += 1;
                        handed += 1;
                    }
                }
            }
        }
        if handed == EACH_TIME {
            ctx.request_repaint();
        }
        let mut wanted: Vec<(Key, Job)> = Vec::new();
        let mut waits = false;
        let round = self.round;
        let mut fetch = |key: Key, pieces: &mut HashMap<Key, (Arc<Piece>, u64)>, wanted: &mut Vec<(Key, Job)>| {
            if let Some((piece, used)) = pieces.get_mut(&key) {
                *used = round;
                return Some(piece.clone());
            }
            if self.failed.get(&key).is_some_and(|at| at.elapsed() < TRY_AGAIN) {
                waits = true;
            } else if !wanted.iter().any(|(known, _)| *known == key) {
                wanted.push((key, Job::Fetch));
            }
            None
        };
        for key in shown {
            let piece = fetch(key.source(), &mut self.pieces, &mut wanted);
            if let Some(piece) = piece.filter(|_| !self.pictures.contains_key(key)) {
                wanted.push((*key, Job::Draw(piece, size, colours)));
            }
        }
        for key in also {
            fetch(*key, &mut self.pieces, &mut wanted);
        }
        if waits {
            ctx.request_repaint_after(TRY_AGAIN);
        } else if wanted.is_empty() {
            self.trouble = None;
        }
        let mut jobs = self.shared.0.lock().unwrap_or_else(|lock| lock.into_inner());
        wanted.retain(|(key, job)| !jobs.running.contains(&(*key, matches!(job, Job::Fetch))));
        wanted.reverse();
        let any = !wanted.is_empty();
        jobs.waiting = wanted;
        drop(jobs);
        if any {
            self.shared.1.notify_all();
        }
        forget_oldest(&mut self.pictures, MOST_PICTURES, round, |picture| picture.used);
        forget_oldest(&mut self.pieces, MOST_PIECES, round, |piece| piece.1);
    }
}

/// Never one that is on the screen now.
fn forget_oldest<T>(all: &mut HashMap<Key, T>, most: usize, now: u64, used: impl Fn(&T) -> u64) {
    while all.len() > most {
        let oldest = all.iter().map(|(key, one)| (used(one), *key)).min_by_key(|(used, _)| *used);
        let Some((_, key)) = oldest.filter(|(used, _)| *used < now) else { return };
        all.remove(&key);
    }
}

fn work(shared: &Shared, send: &Sender<Done>, net: &maps::Pieces, folder: &Path, ctx: &Context) {
    loop {
        let (key, job) = {
            let mut jobs = shared.0.lock().unwrap_or_else(|lock| lock.into_inner());
            loop {
                if jobs.over {
                    return;
                }
                if let Some((key, job)) = jobs.waiting.pop() {
                    jobs.running.insert((key, matches!(job, Job::Fetch)));
                    break (key, job);
                }
                jobs = shared.1.wait(jobs).unwrap_or_else(|lock| lock.into_inner());
            }
        };
        let fetched = matches!(job, Job::Fetch);
        let done = match job {
            Job::Fetch => Done::Fetched(key, fetch(net, folder, key)),
            Job::Draw(piece, size, colours) => {
                let names = companion_map::names(&piece, key);
                let (size, picture) = companion_map::draw(&piece, key, size, &colours);
                let image = ColorImage::from_rgba_premultiplied([size as usize; 2], &picture);
                Done::Drawn(key, size, colours, image, names)
            }
        };
        let gone = send.send(done).is_err();
        shared.0.lock().unwrap_or_else(|lock| lock.into_inner()).running.remove(&(key, fetched));
        if gone {
            return;
        }
        ctx.request_repaint();
    }
}

/// From the disk when it was fetched in the last month, and otherwise afresh. An
/// old one is better than none when there is no internet.
pub fn fetch(net: &maps::Pieces, folder: &Path, key: Key) -> Result<Piece, Trouble> {
    const STRANGE: Trouble = "Part of the map could not be read. I will try again.";
    let place = folder.join(key.z.to_string()).join(key.x.to_string());
    let file = place.join(key.y.to_string());
    let kept = || fs::read(&file).ok().and_then(|bytes| companion_map::open(&bytes));
    let fresh = fs::metadata(&file).and_then(|about| about.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age < A_MONTH));
    // The tests never ask for any.
    if (fresh || cfg!(test))
        && let Some(piece) = kept()
    {
        return Ok(piece);
    }
    if cfg!(test) {
        return Err("I can't reach the internet at the moment. I will try again later.");
    }
    match net.fetch(key.z, key.x, key.y) {
        Ok(bytes) => {
            let piece = companion_map::open(&bytes).ok_or(STRANGE)?;
            // A map that can't be kept can still be looked at.
            let half = place.join(format!("{}.saving", key.y));
            let _ = fs::create_dir_all(&place).and_then(|()| fs::write(&half, &bytes)).and_then(|()| fs::rename(&half, &file));
            Ok(piece)
        }
        Err(why) => kept().ok_or(why),
    }
}

/// Keeps the folder from growing for ever.
fn tidy(folder: &Path) {
    let inside = |folder: PathBuf| fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut files: Vec<(SystemTime, u64, PathBuf)> = inside(folder.to_owned())
        .flat_map(inside)
        .flat_map(inside)
        .filter_map(|file| {
            let about = fs::metadata(&file).ok().filter(fs::Metadata::is_file)?;
            Some((about.modified().ok()?, about.len(), file))
        })
        .collect();
    files.sort();
    let mut size: u64 = files.iter().map(|file| file.1).sum();
    for (_, length, file) in files {
        if size <= ON_DISK {
            return;
        }
        if fs::remove_file(file).is_ok() {
            size -= length;
        }
    }
}

/// The colours of a paper map, on whichever look the user has chosen.
pub fn colours(look: &Look) -> Colours {
    let rgb = |colour: Color32| [colour.r(), colour.g(), colour.b()];
    if look.background == Color32::BLACK {
        return Colours {
            land: [0, 0, 0], water: [0, 38, 110], wood: [0, 52, 20], grass: [0, 36, 14], building: [44, 44, 44], building_edge: [120, 120, 120], road: [150, 150, 150], road_edge: [0, 0, 0],
            main: [255, 255, 255], main_edge: [0, 0, 0], motorway: [255, 150, 60], path: [190, 190, 190], rail: [150, 150, 150],
        };
    }
    if look.background.intensity() < 0.5 {
        return Colours {
            land: [22, 35, 52], water: [22, 74, 112], wood: [26, 62, 52], grass: [28, 54, 52], building: [44, 59, 80], building_edge: [74, 92, 116], road: [122, 138, 158], road_edge: [16, 26, 40],
            main: [206, 176, 104], main_edge: [16, 26, 40], motorway: [222, 142, 92], path: [140, 134, 120], rail: [152, 164, 180],
        };
    }
    // Warmed or cooled a little by whatever paper it lies on.
    let paper = |colour: [u8; 3]| rgb(Color32::from_rgb(colour[0], colour[1], colour[2]).lerp_to_gamma(look.background, 0.25));
    Colours {
        land: paper([248, 244, 236]), water: paper([156, 202, 228]), wood: paper([190, 216, 170]), grass: paper([216, 232, 196]), building: paper([224, 212, 196]), building_edge: [192, 178, 160], road: [255, 255, 255], road_edge: [172, 166, 156],
        main: [255, 230, 150], main_edge: [170, 136, 64], motorway: [240, 170, 122], path: [134, 100, 70], rail: [92, 96, 104],
    }
}

// ---- What the user asks for -----------------------------------------------

impl App {
    pub fn keep_map(&mut self) -> bool {
        self.map.unsaved = None;
        if let Some(sight) = &self.map.sight {
            self.map.atlas.place = Some((sight.spot(), sight.target));
        }
        self.store.save("map", &self.map.atlas).is_ok()
    }

    /// Saves, and says so when it can't be done.
    pub fn keep_map_or_say(&mut self) -> bool {
        let kept = self.keep_map();
        if !kept {
            self.say("I could not save that. Please check that the disk is not full.");
        }
        kept
    }

    /// Before another page is opened, and before the program ends.
    pub fn leave_map(&mut self) {
        self.map.pressing = None;
        if self.map.unsaved.is_some() || self.page == Page::Map {
            self.keep_map();
        }
    }

    /// Called often.
    pub fn map_work(&mut self, ctx: &Context) {
        if let Some(answer) = ready(&mut self.map.looking) {
            match answer {
                Ok(found) => {
                    self.map.not_found = found.is_empty().then_some("I could not find that. Try the road and the town, or a postcode.");
                    // The user's own places are already in the list.
                    let known = self.map.found.clone();
                    self.map.found.extend(found.into_iter().filter(|one| !known.iter().any(|old| old.name == one.name)));
                }
                Err(why) => self.map.not_found = Some(why),
            }
        }
        if let Some((how, stops, answer)) = ready(&mut self.map.asked)
            && (how, &stops) == (self.map.atlas.plan.how, &self.map.atlas.plan.stops)
        {
            match answer {
                Ok(way) => {
                    self.map.atlas.plan.way = Some(way);
                    self.map.fit_plan();
                    self.map.changed();
                    let plan = &self.map.atlas.plan;
                    let said = format!("{}. {}.", plan.title(), plan.length().unwrap_or_default());
                    self.say(said);
                }
                Err(why) => {
                    self.map.trouble = Some(why);
                    self.say(why);
                }
            }
        }
        if self.page != Page::Map {
            return;
        }
        let map = &mut self.map;
        let plan = &map.atlas.plan;
        if plan.how.finds_way() && plan.is_ready() && plan.way.is_none() && map.trouble.is_none() && map.asked.is_none() && !cfg!(test) {
            let (how, stops) = (plan.how, plan.stops.clone());
            map.asked = Some(away(move || { let way = maps::way(how, &stops); (how, stops, way) }, ctx));
        }
        if map.unsaved.is_some_and(|at| at.elapsed() > Duration::from_secs(2)) {
            self.keep_map();
        }
    }

    /// Where the map opens: where it was left, or the user's town, or Britain.
    pub fn see_map(&mut self) -> &mut Sight {
        let (spot, zoom) = self.map.atlas.place.unwrap_or_else(|| match &self.weather.kept.place {
            Some(place) => (Spot::new(place.north, place.east), 13),
            None => (Spot::new(54.0, -2.6), 6),
        });
        self.map.sight.get_or_insert_with(|| {
            let mut sight = Sight { centre: [0.5; 2], zoom: 0.0, target: FURTHEST, hold: Vec2::ZERO, size: Vec2::new(700.0, 500.0), wheel: 0.0 };
            sight.show(spot, zoom);
            sight
        })
    }

    pub fn look_for_place(&mut self, purpose: Purpose) {
        self.map.purpose = purpose;
        if purpose != Purpose::Stop(0) {
            self.map.going = None;
        }
        self.map.typed.clear();
        self.map.found.clear();
        self.map.not_found = None;
        self.map.looking = None;
        self.open_sheet(Sheet::MapFind);
    }

    /// The user's own places and larger towns first, which nobody else is told of.
    pub fn find_on_map(&mut self, further: bool, ctx: &Context) {
        let typed = self.map.typed.trim().to_owned();
        self.map.not_found = None;
        self.map.found = self.map.atlas.find(&typed);
        self.map.found.extend(companion_core::weather::towns(&typed).into_iter().map(|place| Stop { name: place.name, spot: Spot::new(place.north, place.east) }));
        if typed.is_empty() || !further && !self.map.found.is_empty() || cfg!(test) {
            return;
        }
        // Only when the map shows a part of the country, and not all of it.
        let near = self.map.sight.as_ref().filter(|sight| sight.target > 8).map(Sight::spot);
        self.map.looking = Some(away(move || maps::find(&typed, near), ctx));
    }

    /// A place was found, or pressed on the map.
    pub fn use_place(&mut self, place: Stop, purpose: Purpose, ctx: &Context) {
        self.map.pressing = None;
        self.see_map();
        if purpose == Purpose::Look {
            if let Some(sight) = &mut self.map.sight {
                sight.show(place.spot, 16);
            }
            self.map.chosen = Some(place);
            self.close_sheets(ctx);
            return self.open_sheet(Sheet::MapSpot);
        }
        self.close_sheets(ctx);
        if self.map.atlas.plan.how == How::Own {
            self.map.atlas.plan = Journey::default();
        }
        if purpose != Purpose::Stop(0) && self.map.atlas.plan.stops.is_empty() {
            // People usually set off from home. Anybody else is asked.
            let home = self.map.atlas.marks.iter().find(|mark| mark.sort == Sort::Home && mark.spot != place.spot);
            match home.map(|mark| Stop { name: mark.name.clone(), spot: mark.spot }) {
                Some(home) => self.map.atlas.plan.stops.push(home),
                None => {
                    let name = companion_core::map::short(&place.name).to_owned();
                    self.look_for_place(Purpose::Stop(0));
                    self.map.going = Some(place);
                    return self.say(format!("Going to {name}. Where do you set off?"));
                }
            }
        }
        let plan = &mut self.map.atlas.plan;
        let name = companion_core::map::short(&place.name).to_owned();
        let count = plan.stops.len();
        let said = match purpose {
            Purpose::Stop(index) if index < count => {
                plan.stops[index] = place;
                format!("Changed to {name}.")
            }
            Purpose::Between if count > 1 => {
                plan.stops.insert(count - 1, place);
                format!("On the way you will stop at {name}.")
            }
            _ => {
                plan.stops.push(place);
                let going = self.map.going.take().filter(|_| count == 0);
                if let Some(going) = going {
                    let to = companion_core::map::short(&going.name).to_owned();
                    plan.stops.push(going);
                    format!("From {name} to {to}.")
                } else if count == 0 { format!("Starting from {name}. Now choose where to go.") } else { format!("Going to {name}.") }
            }
        };
        self.map.tab = Tab::Plan;
        self.map.plan_changed();
        self.map.fit_plan();
        self.say(said);
    }

    /// "Directions to the hospital", or only "open the map".
    pub fn plan_journey(&mut self, how: Option<How>, to: &str, ctx: &Context) {
        self.go(Page::Map, ctx);
        self.see_map();
        if let Some(how) = how {
            self.map.atlas.plan = Journey { how, ..Journey::default() };
            self.map.plan_changed();
            self.map.tab = Tab::Plan;
        }
        if to.is_empty() {
            return self.say("Here is the map. Press Where from? or Where to? to begin.");
        }
        self.look_for_place(match how {
            Some(_) => Purpose::Stop(1),
            None => Purpose::Look,
        });
        self.map.typed = to.to_owned();
        self.find_on_map(false, ctx);
        self.say(if self.map.found.is_empty() { "I am looking for it." } else { "Choose the right one." });
    }

    pub fn keep_journey(&mut self, ctx: &Context) {
        let mut journey = self.map.journey.clone();
        journey.name = journey.title();
        let name = journey.name.clone();
        let id = self.map.atlas.keep_journey(journey.clone());
        self.map.atlas.plan = Journey { id, ..journey };
        if self.keep_map_or_say() {
            self.close_sheets(ctx);
            self.say(format!("Kept: {name}."));
        }
    }

    pub fn keep_mark(&mut self, ctx: &Context) {
        if self.map.form.name.trim().is_empty() {
            self.map.wrong = Some("Please give it a name.");
            return self.say("Please give it a name.");
        }
        let mut mark = self.map.form.clone();
        mark.name = mark.name.trim().to_owned();
        let name = mark.name.clone();
        self.map.atlas.keep_mark(mark);
        if self.keep_map_or_say() {
            self.map.tab = Tab::Places;
            self.close_sheets(ctx);
            self.say(format!("{name} is on your map."));
        }
    }

    /// Opens a journey that was kept, to look at or to change.
    pub fn open_journey(&mut self, id: u64) {
        self.map.going = None;
        let Some(journey) = self.map.atlas.journey(id).cloned() else { return };
        self.map.atlas.plan = journey;
        self.map.trouble = None;
        self.map.step = 0;
        self.map.tab = Tab::Plan;
        self.map.pressing = None;
        self.map.changed();
        self.map.fit_plan();
        let said = self.map.atlas.plan.title();
        self.say(format!("Here is {said}."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sight() -> Sight {
        let mut sight = Sight { centre: [0.5; 2], zoom: 0.0, target: 10, hold: Vec2::ZERO, size: Vec2::new(700.0, 500.0), wheel: 0.0 };
        sight.show(Spot::new(53.96, -1.08), 13);
        sight
    }

    #[test]
    fn what_is_under_the_pointer_stays_there() {
        let mut sight = sight();
        let hold = Vec2::new(200.0, -90.0);
        let under = |sight: &Sight| [0, 1].map(|side| sight.centre[side] + f64::from(hold[side]) / sight.points());
        let before = under(&sight);
        assert!(sight.step(true, hold) && sight.settle(0.1));
        let after = under(&sight);
        assert!((0..2).all(|side| (before[side] - after[side]).abs() < 1e-12), "{before:?} {after:?}");
        assert!(!sight.settle(0.1));
        while sight.step(true, hold) {}
        assert_eq!(sight.target, CLOSEST);
    }

    #[test]
    fn a_journey_fits_on_the_map() {
        let mut sight = sight();
        let (york, leeds) = (Spot::new(53.9583, -1.0932), Spot::new(53.7947, -1.5478));
        sight.fit([york, leeds]);
        for spot in [york, leeds] {
            let flat = spot.flat();
            let away = [0, 1].map(|side| ((flat[side] - sight.centre[side]) * sight.points()).abs());
            assert!(away[0] < 350.0 && away[1] < 250.0, "{away:?}");
        }
        assert!(sight.target >= 9);
        sight.fit([york]);
        assert_eq!(sight.target, 16);
    }

    #[test]
    fn the_oldest_go_first_and_never_what_is_shown() {
        let mut all: HashMap<Key, u64> = (0..10).map(|x| (Key { z: 9, x, y: 0 }, u64::from(x))).collect();
        forget_oldest(&mut all, 4, 7, |used| *used);
        assert_eq!(all.len(), 4, "those in use now, and one more");
        assert!(all.values().all(|used| *used >= 6));
        forget_oldest(&mut all, 0, 7, |used| *used);
        assert_eq!(all.len(), 3);
    }
}
