//! Watch: looking for a programme in every service at once, opening it at the
//! right place, and remembering how far somebody got. It is off until the user
//! turns it on, and nothing is fetched before that.

use crate::{
    app::App,
    pages::watch::View,
    paper::{away, ready},
    sheets::Sheet,
};
use chrono::{NaiveDate, Utc};
use companion_core::{
    files::Kind,
    intent::{Page, Playing, today},
    settings::Simple,
    storage::Store,
    watch::{Episode, Found, Gone, Service, Shelf, Show, Source, Sure, Wanted, Watched, Watching, season_name, ways},
};
use companion_feeds::{Trouble, watch as feed};
use companion_platform::{self as platform, Call, Press, Showing};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions, ViewportId};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::AtomicBool,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

/// The names of the user's own keys in the password store.
const FILM_KEY: &str = "film-pictures";
const VIDEO_KEY: &str = "youtube-search";

type Answer<T> = Result<T, Trouble>;
type Waiting<T> = Option<Receiver<Answer<T>>>;

/// What is on television on one day. Kept, so that it is asked for once a day.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Today {
    date: NaiveDate,
    shows: Vec<Show>,
}

/// One of the three catalogues, and what it said.
#[derive(Default)]
pub struct Search {
    asking: Waiting<Vec<Show>>,
    pub found: Vec<Show>,
    pub trouble: Option<Trouble>,
}

impl Search {
    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    /// Whether an answer has just come.
    fn receive(&mut self) -> bool {
        let Some(answer) = ready(&mut self.asking) else { return false };
        match answer {
            Ok(found) => (self.found, self.trouble) = (found, None),
            Err(why) => self.trouble = Some(why),
        }
        true
    }
}

/// The programme or film that is being looked at.
pub struct Open {
    pub show: Show,
    pub season: u32,
    pub episodes: Vec<Episode>,
    asking: Waiting<Vec<Episode>>,
    pub trouble: Option<Trouble>,
    /// The addresses of more pictures of it.
    pub pictures: Vec<String>,
    more: Waiting<Vec<String>>,
    on: Waiting<Vec<Service>>,
    /// Where it will be watched, once somebody has chosen.
    pub service: Option<Service>,
    /// The episode that was asked for, before the list of them is here.
    wanted: Option<Wanted>,
}

impl Open {
    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    pub fn seasons(&self) -> Vec<u32> {
        let mut seasons: Vec<u32> = self.episodes.iter().map(|one| one.season).collect();
        seasons.dedup();
        seasons
    }
}

/// About to be opened, with what the user has to press once it is.
pub struct Plan {
    pub watched: Watched,
    pub hint: String,
}

/// Shared with the small window on top and with the thread that asks what is playing.
#[derive(Default)]
pub struct Remote {
    pub showing: Mutex<Option<Showing>>,
    presses: Mutex<Option<Sender<Press>>>,
    /// Louder, or quieter.
    pub sound: Mutex<Vec<bool>>,
    /// More buttons are shown.
    pub wide: AtomicBool,
}

impl Remote {
    pub fn now(&self) -> Option<Showing> {
        *self.showing.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    pub fn press(&self, press: Press) {
        if let Some(presses) = &*self.presses.lock().unwrap_or_else(|broken| broken.into_inner()) {
            let _ = presses.send(press);
        }
    }

    /// Asks every two seconds, and straight after a press. Ends when the user leaves.
    fn follow(self: &Arc<Self>, id: u32, ctx: &Context) {
        let (send, presses) = channel();
        *self.presses.lock().unwrap_or_else(|broken| broken.into_inner()) = Some(send);
        let (remote, ctx) = (self.clone(), ctx.clone());
        std::thread::spawn(move || {
            loop {
                match presses.recv_timeout(Duration::from_secs(2)) {
                    Ok(press) => {
                        platform::press_show(id, press);
                        // The browser takes a moment to say so.
                        std::thread::sleep(Duration::from_millis(150));
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                let now = platform::showing(id);
                let mut before = remote.showing.lock().unwrap_or_else(|broken| broken.into_inner());
                if *before != now {
                    *before = now;
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
            }
        });
    }
}

/// What is open on the whole screen.
pub struct On {
    call: Option<Call>,
    pub watched: Watched,
    pub hint: String,
    pub remote: Arc<Remote>,
    kept: Instant,
}

impl Drop for On {
    fn drop(&mut self) {
        // The thread that follows it ends when nobody can press anything.
        self.remote.presses.lock().unwrap_or_else(|broken| broken.into_inner()).take();
    }
}

// ---- Pictures ------------------------------------------------------------

/// Larger than any is shown.
const SIZE: u32 = 900;
const MOST_KEPT: usize = 400;
const MOST_LOADED: usize = 120;

enum Picture {
    Asked,
    Here(TextureHandle, u64),
    None,
}

/// Pictures of programmes, fetched a few at a time and kept in a folder.
pub struct Pictures {
    all: HashMap<String, Picture>,
    ask: Sender<String>,
    come: Receiver<(String, Option<ColorImage>)>,
}

impl Pictures {
    fn new(folder: PathBuf, ctx: &Context) -> Self {
        let (ask, wanted) = channel::<String>();
        let (send, come) = channel();
        let wanted = Arc::new(Mutex::new(wanted));
        for helper in 0..3 {
            let (wanted, send, ctx, folder) = (wanted.clone(), send.clone(), ctx.clone(), folder.clone());
            std::thread::spawn(move || {
                if helper == 0 {
                    make_room(&folder);
                }
                loop {
                    let next = wanted.lock().map(|wanted| wanted.recv());
                    let Ok(Ok(address)) = next else { return };
                    let picture = fetch(&folder, &address);
                    if send.send((address, picture)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self { all: HashMap::new(), ask, come }
    }

    /// The picture if it is here. Otherwise it is on its way.
    pub fn get(&mut self, address: &str, ctx: &Context) -> Option<TextureHandle> {
        match self.all.get_mut(address) {
            Some(Picture::Here(picture, used)) => {
                *used = ctx.cumulative_pass_nr();
                Some(picture.clone())
            }
            Some(_) => None,
            None => {
                self.all.insert(address.to_owned(), Picture::Asked);
                if !cfg!(test) {
                    let _ = self.ask.send(address.to_owned());
                }
                None
            }
        }
    }

    pub fn put(&mut self, address: String, picture: Option<ColorImage>, ctx: &Context) {
        let picture = picture.map_or(Picture::None, |picture| Picture::Here(ctx.load_texture("programme", picture, TextureOptions::LINEAR), ctx.cumulative_pass_nr()));
        self.all.insert(address, picture);
    }

    fn receive(&mut self, ctx: &Context) {
        while let Ok((address, picture)) = self.come.try_recv() {
            self.put(address, picture, ctx);
        }
        if self.all.len() > MOST_LOADED {
            let now = ctx.cumulative_pass_nr();
            self.all.retain(|_, picture| matches!(picture, Picture::Asked) || matches!(picture, Picture::Here(_, used) if *used + 5 > now));
        }
    }
}

fn fetch(folder: &std::path::Path, address: &str) -> Option<ColorImage> {
    let mut name = DefaultHasher::new();
    address.hash(&mut name);
    let path = folder.join(format!("{:016x}", name.finish()));
    let kept = std::fs::read(&path).ok();
    let fresh = kept.is_none();
    let bytes = kept.or_else(|| feed::fetch_picture(address))?;
    let picture = companion_picture::read_bytes(bytes.clone(), SIZE);
    if picture.is_none() {
        let _ = std::fs::remove_file(&path);
    } else if fresh {
        let _ = std::fs::create_dir_all(folder);
        let _ = std::fs::write(&path, &bytes);
    }
    let picture = picture?;
    Some(ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], &picture))
}

/// The ones that came longest ago go first.
fn make_room(folder: &std::path::Path) {
    let Ok(all) = std::fs::read_dir(folder) else { return };
    let mut all: Vec<_> = all.flatten().filter_map(|one| Some((one.metadata().ok()?.modified().ok()?, one.path()))).collect();
    all.sort();
    let many = all.len().saturating_sub(MOST_KEPT);
    for (_, path) in &all[..many] {
        let _ = std::fs::remove_file(path);
    }
}

// ---- Everything ----------------------------------------------------------

/// Which key is being talked about.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    Films,
    Videos,
}

pub struct Watch {
    pub shelf: Shelf,
    pub view: View,
    pub typed: String,
    /// What the results are for. Empty when nothing has been looked for.
    pub sought: String,
    /// Programmes, films and videos.
    pub search: [Search; 3],
    pub tab: usize,
    /// Asked for in words, so the right one opens by itself when it is found.
    asked: Option<Wanted>,
    today: Today,
    asking_today: Waiting<Vec<Show>>,
    pub today_trouble: Option<Trouble>,
    tried: Option<Instant>,
    /// What was asked for before Watch was turned on.
    waiting: Option<Watching>,
    /// Ideas are to be said out loud when they come.
    suggesting: bool,
    pub open: Option<Open>,
    pub picture: usize,
    pub pictures: Pictures,
    finding: Option<(Plan, Receiver<Option<Found>>)>,
    pub plan: Option<Plan>,
    pub on: Option<On>,
    /// The episodes of something that is being watched, to know which is next.
    after: Option<(Show, Receiver<Answer<Vec<Episode>>>)>,
    pub key: String,
    pub pasting: Option<Instant>,
    trying: Option<(Key, String, Receiver<Answer<()>>)>,
    folder: PathBuf,
}

impl Watch {
    pub fn new(store: &Store, pictures: PathBuf, folder: PathBuf, ctx: &Context) -> Self {
        Self {
            shelf: store.load("watch").0,
            view: View::default(),
            typed: String::new(),
            sought: String::new(),
            search: Default::default(),
            tab: 0,
            asked: None,
            today: store.load("watch-today").0,
            asking_today: None,
            today_trouble: None,
            tried: None,
            waiting: None,
            suggesting: false,
            open: None,
            picture: 0,
            pictures: Pictures::new(pictures, ctx),
            finding: None,
            plan: None,
            on: None,
            after: None,
            key: String::new(),
            pasting: None,
            trying: None,
            folder,
        }
    }

    /// What is on television today, if it is known.
    pub fn on_today(&self) -> &[Show] {
        if self.today.date == today() { &self.today.shows } else { &[] }
    }

    pub fn is_asking_today(&self) -> bool {
        self.asking_today.is_some()
    }

    #[cfg(test)]
    pub fn set_today(&mut self, shows: Vec<Show>) {
        self.today = Today { date: today(), shows };
    }

    /// Something that suits, from what is on today.
    pub fn ideas(&self) -> Vec<Show> {
        self.shelf.suits(self.on_today().to_vec())
    }

    pub fn is_finding(&self) -> bool {
        self.finding.is_some()
    }

    pub fn is_trying_key(&self) -> bool {
        self.trying.is_some()
    }

    pub fn has_key(&self, key: Key) -> bool {
        match key {
            Key::Films => self.shelf.film_key,
            Key::Videos => self.shelf.video_key,
        }
    }

    /// For keeping the place on each of its pages.
    pub fn place(&self) -> (bool, bool, View) {
        (self.open.is_some(), self.sought.is_empty(), self.view)
    }

    /// Back to the first page of Watch.
    pub fn close(&mut self) {
        (self.open, self.finding, self.asked) = (None, None, None);
        self.sought.clear();
        self.typed.clear();
        self.search = Default::default();
        self.view = View::default();
        self.suggesting = false;
        self.waiting = None;
    }
}

/// The episode after this one that has been shown already.
fn next_of(episodes: &[Episode], episode: &Episode) -> Option<Episode> {
    episodes.iter().find(|one| (one.season, one.number) > (episode.season, episode.number)).filter(|one| one.is_out(today())).cloned()
}

/// What to press when a service can't be opened at the very thing.
fn hint(watched: &Watched, sure: Sure, series: bool) -> String {
    let (name, service) = (&watched.show.name, watched.service.name());
    let episode = watched.episode.as_ref();
    let then = episode.map(|episode| if series { format!("episode {}", episode.number) } else { format!("{}, then episode {}", season_name(episode.season), episode.number) });
    match (sure, then) {
        (Sure::Page, Some(then)) => format!("{service} opens at {name}. Choose {then}."),
        (Sure::Page, None) => String::new(),
        (_, then) => {
            let then = then.map(|then| format!(" Then choose {then}.")).unwrap_or_default();
            // Its search can't be opened with the words already in it.
            if watched.service == Service::Five { format!("{service} opens at its first page. Look for “{name}” there.{then}") } else { format!("{service} opens at its search. Choose “{name}”.{then}") }
        }
    }
}

impl App {
    pub fn keep_watch(&mut self) -> bool {
        let saved = self.store.save("watch", &self.watch.shelf).is_ok();
        if !saved {
            self.say("I could not save that. The disk may be full.");
        }
        saved
    }

    /// Puts Watch in the list on the left, or takes it out.
    pub fn turn_on_watch(&mut self, on: bool, ctx: &Context) {
        self.watch.shelf.on = on;
        if self.keep_watch() {
            // The simpler Home has only what was chosen for it, so it is chosen if there is room.
            let simple = &mut self.settings.simple;
            if on && simple.on && simple.places.len() < Simple::MOST && !simple.places.iter().any(|name| name == "Watch") {
                simple.places.push("Watch".into());
                self.settings_changed(ctx);
            }
            if let Some(what) = self.watch.waiting.take().filter(|_| on) {
                return self.told_to_watch(what, ctx);
            }
            self.say(if on && !self.places().iter().any(|(_, page)| *page == Page::Watch) {
                "Watch is on, but the simpler Home is full. Take a button off it in Settings, under What is hard for me, to make room."
            } else if on { "Watch is in the list on the left now. Type what you would like to see, and I will find it." } else { "Watch is gone from the list. What you were watching is kept, in case you want it back." });
        }
    }

    fn watch_key(&self, key: Key) -> Option<String> {
        self.watch.has_key(key).then(|| companion_ai::keys::load(self.store.dir(), if key == Key::Films { FILM_KEY } else { VIDEO_KEY })).flatten()
    }

    // ---- Asking in words --------------------------------------------------

    pub fn told_to_watch(&mut self, what: Watching, ctx: &Context) {
        if let Watching::Find(wanted) = &what
            && wanted.service.is_none()
            && wanted.season.is_none()
            && self.has_film(&wanted.words)
        {
            // A film of the user's own needs no service.
            return self.told_to_play(&Playing::Some(wanted.words.clone()), ctx);
        }
        if !self.go(Page::Watch, ctx) {
            return;
        }
        if !self.watch.shelf.on {
            self.watch.waiting = Some(what);
            return self.say("I can find programmes on iPlayer, YouTube, Disney+ and others. Choose the ones you have, then press Turn on Watch.");
        }
        match what {
            Watching::CarryOn => {
                let last = self.watch.shelf.carry_on().next().cloned();
                if let Some(watched) = last {
                    return self.go_on_watching(watched, ctx);
                }
                self.fetch_today(ctx);
                self.say("You are not in the middle of anything. Here are some ideas.");
            }
            Watching::Suggest => {
                self.watch.suggesting = true;
                self.fetch_today(ctx);
                self.say("Here are some ideas.");
                self.say_ideas();
            }
            Watching::Find(wanted) if wanted.words.is_empty() => match wanted.service {
                Some(service) => self.open_whole_service(service, "", ctx),
                None => self.say("Type what you would like to see, and I will find it."),
            },
            Watching::Find(wanted) => {
                self.say(format!("I am looking for {}.", wanted.words));
                self.watch.typed = wanted.words.clone();
                self.look_for_shows(wanted, true, ctx);
            }
        }
    }

    /// Television and the services in it, but not the radio.
    pub fn is_for_watch(&self, sought: &str) -> bool {
        sought.is_empty() || Service::named(sought).is_some()
    }

    fn has_film(&self, sought: &str) -> bool {
        let words = companion_core::intent::words(sought);
        !words.is_empty() && self.player.is_possible() && self.files.iter().any(|item| item.kind == Kind::Film && words.iter().all(|word| item.name.to_lowercase().contains(word.as_str())))
    }

    fn say_ideas(&mut self) {
        if !self.watch.suggesting || self.watch.on_today().is_empty() {
            return;
        }
        self.watch.suggesting = false;
        let names: Vec<String> = self.watch.ideas().into_iter().take(3).map(|show| show.name).collect();
        if let [first @ .., last] = &names[..] {
            let list = if first.is_empty() { last.clone() } else { format!("{} or {last}", first.join(", ")) };
            self.say(format!("You might like {list}. Press one to see more about it."));
        }
    }

    /// What was typed in the box on Watch.
    pub fn search_watch(&mut self, ctx: &Context) {
        let typed = self.watch.typed.trim().to_owned();
        if typed.is_empty() {
            return self.say("Type the name of a programme or a film first.");
        }
        // "Vera series 3 episode 2" and "Vera on ITV" say more than a name.
        let said = companion_core::watch::understand(&companion_core::intent::words(&format!("watch {typed}")));
        let wanted = match said {
            Some(Watching::Find(wanted)) if wanted.season.is_some() || wanted.service.is_some() => wanted,
            _ => Wanted { words: typed, ..Wanted::default() },
        };
        self.say(format!("I am looking for {}.", wanted.words));
        let open = wanted.season.is_some();
        self.look_for_shows(wanted, open, ctx);
    }

    /// Asks every catalogue at once. With `open`, the one that was meant opens by itself.
    pub fn look_for_shows(&mut self, wanted: Wanted, open: bool, ctx: &Context) {
        let (films, videos) = (self.watch_key(Key::Films), self.watch_key(Key::Videos).filter(|_| self.watch.shelf.has(Service::YouTube)));
        self.watch.open = None;
        self.watch.sought = wanted.words.clone();
        self.watch.search = Default::default();
        self.watch.tab = if wanted.service == Some(Service::YouTube) { 2 } else { 0 };
        self.list_page = 0;
        if !cfg!(test) {
            let words = wanted.words.clone();
            self.watch.search[0].asking = Some(away(move || feed::programmes(&words), ctx));
            if let Some(key) = films {
                let words = wanted.words.clone();
                self.watch.search[1].asking = Some(away(move || feed::films(&words, &key), ctx));
            }
            if let Some(key) = videos {
                let words = wanted.words.clone();
                self.watch.search[2].asking = Some(away(move || feed::videos(&words, &key), ctx));
            }
        }
        self.watch.asked = (open || wanted.service.is_some()).then_some(wanted);
    }

    /// Everything that could be found has been.
    pub fn shows_found(&mut self, ctx: &Context) {
        let asked = self.watch.asked.take();
        let [programmes, films, videos] = &self.watch.search;
        let trouble = programmes.trouble;
        let count = programmes.found.len() + films.found.len() + videos.found.len();
        if self.watch.tab == 0 && programmes.found.is_empty() {
            self.watch.tab = if !films.found.is_empty() { 1 } else if !videos.found.is_empty() { 2 } else { 0 };
        }
        if let Some(asked) = asked.filter(|asked| asked.service != Some(Service::YouTube)) {
            let named = programmes.found.iter().find(|show| asked.is_called(show)).cloned();
            let film = films.found.iter().find(|show| asked.is_called(show)).cloned();
            let one = match (named, film) {
                // It could be either, so the user chooses.
                (Some(_), Some(_)) if asked.season.is_none() => None,
                (Some(show), _) => Some(show),
                (None, Some(film)) => Some(film),
                (None, None) => None,
            };
            if let Some(show) = one {
                return self.look_at_show(show, Some(asked), ctx);
            }
        }
        self.say(match (count, trouble) {
            (0, Some(why)) => why.to_owned(),
            (0, None) => format!("I could not find “{}”. Try fewer words, or look in one of your services below.", self.watch.sought),
            (1, _) => "I found one. Press it to see more.".to_owned(),
            (n, _) => format!("I found {n}. Press one to see more."),
        });
    }

    // ---- One programme ------------------------------------------------------

    pub fn look_at_show(&mut self, show: Show, wanted: Option<Wanted>, ctx: &Context) {
        if self.page != Page::Watch && !self.go(Page::Watch, ctx) {
            return;
        }
        let begun = self.watch.shelf.begun.iter().find(|one| one.show.is(&show));
        let service = wanted.as_ref().and_then(|wanted| wanted.service).or(begun.map(|one| one.service));
        let season = begun.and_then(|one| one.episode.as_ref()).map_or(0, |one| one.season);
        let mut open = Open { season, episodes: Vec::new(), asking: None, trouble: None, pictures: Vec::new(), more: None, on: None, service, wanted, show: show.clone() };
        if !cfg!(test) {
            let key = self.watch_key(Key::Films);
            if show.source == Source::Programmes {
                let show = show.clone();
                open.asking = Some(away(move || feed::episodes(&show), ctx));
            }
            if show.source != Source::Video {
                let (show, key) = (show.clone(), key.clone());
                open.more = Some(away(move || feed::pictures(&show, key.as_deref()), ctx));
            }
            if let (Source::Films, Some(key)) = (show.source, key) {
                let show = show.clone();
                open.on = Some(away(move || feed::film_is_on(&show, &key), ctx));
            }
        }
        self.say(format!("This is {}.", show.name));
        self.watch.open = Some(open);
        self.list_page = 0;
    }

    /// The service it will be watched on: the one chosen, or the surest.
    pub fn watch_way(&self) -> Option<companion_core::watch::Way> {
        let open = self.watch.open.as_ref()?;
        let all = ways(&open.show, &self.watch.shelf.services);
        match open.service {
            Some(service) => ways(&open.show, &[service]).into_iter().find(|way| way.service == service),
            None => all.into_iter().next().filter(|way| way.sure != Sure::Look),
        }
    }

    pub fn episodes_here(&mut self, episodes: Vec<Episode>, ctx: &Context) {
        let Some(open) = &mut self.watch.open else { return };
        open.episodes = episodes;
        let seasons = open.seasons();
        let wanted = open.wanted.take();
        if let Some(season) = wanted.as_ref().and_then(|wanted| wanted.season).filter(|season| seasons.contains(season)) {
            open.season = season;
        } else if !seasons.contains(&open.season) {
            open.season = seasons.first().copied().unwrap_or(0);
        }
        let Some(wanted) = wanted else { return };
        let season = open.season;
        let episode = wanted.episode.and_then(|number| open.episodes.iter().find(|one| one.season == season && one.number == number).cloned());
        match (episode, wanted.season, wanted.episode) {
            (Some(episode), Some(_), _) if episode.is_out(today()) && self.watch_way().is_some_and(|way| way.sure != Sure::Look) => self.watch_episode(episode, ctx),
            (None, Some(asked), None) if asked == season => self.say(format!("Here is {}. Press an episode to watch it.", season_name(asked))),
            (None, Some(asked), _) => self.say(format!("I can't find that one. {} has {}.", if asked == season { season_name(asked) } else { "This programme".into() }, count_said(open_count(&self.watch, asked == season)))),
            _ => {}
        }
        // The list opens at the page that the user is on.
        self.list_page = 0;
    }

    pub fn watch_episode(&mut self, episode: Episode, ctx: &Context) {
        if !episode.is_out(today()) {
            return self.say(format!("That one is not out yet. It comes on {}.", episode.shown.map(feed::day_said).unwrap_or_default()));
        }
        self.watch_it(Some(episode), ctx);
    }

    /// Opens what is being looked at, on the service that was chosen for it.
    pub fn watch_it(&mut self, episode: Option<Episode>, ctx: &Context) {
        let Some(way) = self.watch_way() else {
            // The service comes first, and then this is asked again.
            self.open_sheet(Sheet::WatchWhere);
            return self.say("Which of your services shall I look in?");
        };
        let Some(open) = &self.watch.open else { return };
        let next = episode.as_ref().and_then(|episode| next_of(&open.episodes, episode));
        self.play_show(open.show.clone(), way.service, episode, next, ctx);
    }

    /// The one to go on with, or the first.
    pub fn next_to_watch(&self) -> Option<Episode> {
        let open = self.watch.open.as_ref()?;
        let begun = self.watch.shelf.begun.iter().find(|one| one.show.is(&open.show));
        begun.and_then(|one| if one.is_over() { one.next.clone() } else { one.episode.clone() }).or_else(|| open.episodes.iter().find(|one| one.season > 0 && one.is_out(today())).cloned())
    }

    pub fn go_on_watching(&mut self, watched: Watched, ctx: &Context) {
        if self.page != Page::Watch && !self.go(Page::Watch, ctx) {
            return;
        }
        let over = watched.is_over();
        if !over && watched.exact {
            let plan = Plan { hint: String::new(), watched };
            return self.start_or_ask(plan, ctx);
        }
        let (episode, next) = if over { (watched.next, None) } else { (watched.episode, watched.next) };
        self.play_show(watched.show, watched.service, episode, next, ctx);
    }

    fn play_show(&mut self, show: Show, service: Service, episode: Option<Episode>, next: Option<Episode>, ctx: &Context) {
        let Some(way) = ways(&show, &[service]).into_iter().next() else { return };
        let exact = way.sure == Sure::Page && (episode.is_none() || show.source != Source::Programmes);
        let watched = Watched { service: way.service, address: way.address.clone(), episode, next, at: 0.0, length: 0.0, exact, when: Utc::now(), show };
        let hint = hint(&watched, way.sure, false);
        let plan = Plan { watched, hint };
        if let (Service::Iplayer, Sure::Page, Some(episode)) = (way.service, way.sure, &plan.watched.episode)
            && !cfg!(test)
        {
            let (season, number) = (episode.season, episode.number);
            self.say(format!("I am finding {} on {}.", plan.watched.place().to_lowercase(), way.service.name()));
            self.watch.finding = Some((plan, away(move || feed::episode_page(&way.address, season, number), ctx)));
            return;
        }
        self.start_or_ask(plan, ctx);
    }

    /// iPlayer has said where the episode is, or that it does not have it.
    fn found_episode(&mut self, mut plan: Plan, found: Option<Found>, ctx: &Context) {
        match found {
            Some(Found::Episode(address)) => {
                (plan.watched.address, plan.watched.exact) = (address, true);
                plan.hint.clear();
            }
            Some(Found::Series(address)) => {
                plan.watched.address = address;
                plan.hint = hint(&plan.watched, Sure::Page, true);
            }
            None => plan.hint += " It may not be there at the moment, because they change what they have.",
        }
        self.start_or_ask(plan, ctx);
    }

    /// Opens it straight away, unless there is something to know first.
    fn start_or_ask(&mut self, plan: Plan, ctx: &Context) {
        let first = !self.watch.shelf.known.contains(&plan.watched.service);
        if plan.hint.is_empty() && !first {
            return self.open_plan(plan, ctx);
        }
        self.say(if plan.hint.is_empty() { format!("{} may ask you to sign in, because this is the first time.", plan.watched.service.name()) } else { plan.hint.clone() });
        self.watch.plan = Some(plan);
        self.open_sheet(Sheet::WatchOpen);
    }

    pub fn open_plan(&mut self, plan: Plan, ctx: &Context) {
        self.close_sheets(ctx);
        let service = plan.watched.service;
        self.watch.shelf.begin(plan.watched.clone());
        if !self.watch.shelf.known.contains(&service) {
            self.watch.shelf.known.push(service);
        }
        self.keep_watch();
        let watched = self.watch.shelf.begun[0].clone();
        self.learn_next(&watched, ctx);
        let name = watched.show.name.clone();
        self.open_on_screen(watched, plan.hint, &name, ctx);
    }

    /// Finds out which episode comes after, so that carrying on goes to it.
    fn learn_next(&mut self, watched: &Watched, ctx: &Context) {
        if watched.next.is_none() && watched.episode.is_some() && watched.show.source == Source::Programmes && !cfg!(test) {
            let show = watched.show.clone();
            self.watch.after = Some((show.clone(), away(move || feed::episodes(&show), ctx)));
        }
    }

    /// The service itself, at its first page or with these words in its search.
    pub fn open_whole_service(&mut self, service: Service, words: &str, ctx: &Context) {
        let show = Show { name: words.to_owned(), ..Show::default() };
        let watched = Watched { show, service, address: service.search(words), episode: None, next: None, at: 0.0, length: 0.0, exact: false, when: Utc::now() };
        if !self.watch.shelf.known.contains(&service) {
            self.watch.shelf.known.push(service);
            self.keep_watch();
        }
        self.close_sheets(ctx);
        self.open_on_screen(watched, String::new(), service.name(), ctx);
    }

    fn open_on_screen(&mut self, watched: Watched, hint: String, name: &str, ctx: &Context) {
        self.stop_speaking();
        // They share one folder, where the user is signed in, so there is one at a time.
        self.end_show();
        self.watch.on = None;
        if !platform::can_call() && !cfg!(test) {
            self.visit(&watched.resume(), ctx);
            return self.say("This has opened in Internet. Some programmes only play in Firefox, which a helper can install.");
        }
        // Programmes are never opened by the tests.
        let opened = if cfg!(test) { Ok(None) } else { platform::open_show(&watched.resume(), &self.watch.folder).map(Some) };
        match opened {
            Ok(call) => {
                let remote = Arc::new(Remote::default());
                if let Some(call) = &call {
                    remote.follow(call.id(), ctx);
                }
                // Not spoken over the programme.
                self.show(format!("{name} is opening. {}To come back, press the Home button on the screen.", if hint.is_empty() { String::new() } else { format!("{hint} ") }));
                self.watch.on = Some(On { call, watched, hint, remote, kept: Instant::now() });
            }
            Err(why) => self.say(why),
        }
    }

    /// Closes what is open, and keeps the place.
    pub fn stop_watching(&mut self) {
        let Some(on) = self.watch.on.take() else { return };
        let name = if on.watched.show.name.is_empty() { on.watched.service.name().to_owned() } else { on.watched.show.name.clone() };
        let kept = on.watched.at > 0.0;
        drop(on);
        self.keep_watch();
        self.show(if kept { format!("{name} is closed. I have kept your place. Say “carry on watching” to go back to it.") } else { format!("{name} is closed.") });
    }

    // ---- Fetching -----------------------------------------------------------

    pub fn fetch_today(&mut self, ctx: &Context) {
        let soon = self.watch.tried.is_some_and(|at| at.elapsed() < Duration::from_secs(300));
        if !self.watch.shelf.on || !self.watch.on_today().is_empty() || self.watch.asking_today.is_some() || soon || cfg!(test) {
            return;
        }
        self.watch.tried = Some(Instant::now());
        self.watch.asking_today = Some(away(|| feed::today(today()), ctx));
    }

    pub fn watch_again(&mut self, ctx: &Context) {
        self.watch.tried = None;
        self.watch.today_trouble = None;
        self.fetch_today(ctx);
    }

    pub fn watch_work(&mut self, ctx: &Context) {
        self.watch.pictures.receive(ctx);
        self.follow_show(ctx);
        if let Some(answer) = ready(&mut self.watch.asking_today) {
            match answer {
                Ok(shows) => {
                    self.watch.today_trouble = None;
                    self.watch.today = Today { date: today(), shows };
                    let _ = self.store.save("watch-today", &self.watch.today);
                    self.say_ideas();
                }
                Err(why) => self.watch.today_trouble = Some(why),
            }
        }
        // Every answer is taken, and the last one finishes the search.
        let come = self.watch.search.iter_mut().fold(false, |come, one| one.receive() || come);
        if come && !self.watch.search.iter().any(Search::is_asking) {
            self.shows_found(ctx);
        }
        if let Some(open) = &mut self.watch.open {
            if let Some(Ok(pictures)) = ready(&mut open.more) {
                open.pictures = pictures;
            }
            if let Some(Ok(on)) = ready(&mut open.on) {
                open.show.on = on;
            }
            match ready(&mut open.asking) {
                Some(Ok(episodes)) => self.episodes_here(episodes, ctx),
                Some(Err(why)) => open.trouble = Some(why),
                None => {}
            }
        }
        if let Some((_, waiting)) = &self.watch.finding
            && let Ok(found) = waiting.try_recv()
            && let Some((plan, _)) = self.watch.finding.take()
        {
            self.found_episode(plan, found, ctx);
        }
        if let Some((show, waiting)) = &self.watch.after
            && let Ok(answer) = waiting.try_recv()
        {
            if let (Ok(episodes), Some(one)) = (answer, self.watch.shelf.begun.iter_mut().find(|one| one.show.is(show))) {
                one.next = one.episode.as_ref().and_then(|episode| next_of(&episodes, episode));
                if let Some(on) = self.watch.on.as_mut().filter(|on| on.watched.show.is(show)) {
                    on.watched.next = one.next.clone();
                }
                self.keep_watch();
            }
            self.watch.after = None;
        }
        self.receive_key(ctx);
    }

    /// Notes how far it has got, and whether it is still open.
    fn follow_show(&mut self, ctx: &Context) {
        let Some(on) = &mut self.watch.on else { return };
        if on.call.as_mut().is_some_and(|call| !call.is_open()) {
            return self.stop_watching();
        }
        let louder = std::mem::take(&mut *on.remote.sound.lock().unwrap_or_else(|broken| broken.into_inner()));
        let mut new = None;
        if let Some(showing) = on.remote.now() {
            if on.watched.reached(showing.at, showing.length) == Gone::ToNext {
                let watched = &mut on.watched;
                watched.episode = watched.next.take();
                // Only the first address was for one episode.
                watched.exact = false;
                watched.address = ways(&watched.show, &[watched.service]).into_iter().next().map_or_else(|| watched.address.clone(), |way| way.address);
                new = Some(watched.clone());
            }
            if let Some(kept) = self.watch.shelf.begun.first_mut().filter(|one| one.show.is(&on.watched.show) && !on.watched.show.id.is_empty()) {
                *kept = on.watched.clone();
                if new.is_some() || on.kept.elapsed() > Duration::from_secs(20) {
                    on.kept = Instant::now();
                    let _ = self.store.save("watch", &self.watch.shelf);
                }
            }
        }
        for louder in louder {
            self.change_sound(if louder { companion_core::intent::Sound::Louder } else { companion_core::intent::Sound::Quieter });
        }
        if let Some(watched) = new {
            self.learn_next(&watched, ctx);
        }
    }

    // ---- Keys -----------------------------------------------------------------

    /// Tries a key before it is kept.
    pub fn use_watch_key(&mut self, key: Key, given: String, ctx: &Context) {
        let plain = given.chars().all(|c| c.is_ascii_graphic());
        let wrong = match key {
            Key::Films if plain && given.len() == 32 => Some("That is the short key. Please copy the long one beneath it, called API Read Access Token."),
            Key::Films if !plain || given.len() < 100 || given.len() > 2000 => Some("That does not look like the right key. It is one very long line of letters and numbers, called API Read Access Token."),
            Key::Videos if !plain || !given.starts_with("AIza") || given.len() != 39 => Some("That does not look like a Google key. It begins with AIza."),
            _ => None,
        };
        if let Some(wrong) = wrong {
            return self.say(wrong);
        }
        self.say("I am trying the key.");
        let tried = given.clone();
        self.watch.trying = Some((key, given, away(move || if key == Key::Films { feed::try_film_key(&tried) } else { feed::try_video_key(&tried) }, ctx)));
    }

    fn receive_key(&mut self, ctx: &Context) {
        let Some(answer) = self.watch.trying.as_ref().and_then(|(_, _, waiting)| waiting.try_recv().ok()) else { return };
        let Some((key, given, _)) = self.watch.trying.take() else { return };
        if let Err(why) = answer {
            return self.say(why);
        }
        if companion_ai::keys::save(self.store.dir(), if key == Key::Films { FILM_KEY } else { VIDEO_KEY }, &given).is_err() {
            return self.say("I could not keep the key on this computer. Please check that the disk is not full.");
        }
        self.has_watch_key(key, true);
        self.watch.key.clear();
        self.sheets.retain(|sheet| *sheet != Sheet::WatchKey(key));
        self.say(if key == Key::Films { "Thank you. I can find films now, with their pictures." } else { "Thank you. I can search YouTube for you now." });
        if !self.watch.sought.is_empty() {
            self.look_for_shows(Wanted { words: self.watch.sought.clone(), ..Wanted::default() }, false, ctx);
        }
    }

    fn has_watch_key(&mut self, key: Key, has: bool) {
        match key {
            Key::Films => self.watch.shelf.film_key = has,
            Key::Videos => self.watch.shelf.video_key = has,
        }
        self.keep_watch();
    }

    pub fn forget_watch_key(&mut self, key: Key) {
        let _ = companion_ai::keys::remove(self.store.dir(), if key == Key::Films { FILM_KEY } else { VIDEO_KEY });
        self.has_watch_key(key, false);
        self.say("The key is gone from this computer.");
    }
}

fn open_count(watch: &Watch, season: bool) -> (usize, bool) {
    let Some(open) = &watch.open else { return (0, season) };
    if season { (open.episodes.iter().filter(|one| one.season == open.season).count(), true) } else { (open.seasons().len(), false) }
}

fn count_said((count, episodes): (usize, bool)) -> String {
    match (count, episodes) {
        (1, true) => "1 episode".into(),
        (count, true) => format!("{count} episodes"),
        (1, false) => "only 1 series".into(),
        (count, false) => format!("{count} series"),
    }
}
