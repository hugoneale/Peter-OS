//! Watch: one box that looks in every service, pictures to choose from, and one
//! programme with its series and episodes. Everything is large and in the same
//! place, whichever service it is on.

use super::ai::paste_key;
use crate::{
    app::App,
    layout::{self, Kind, Tile},
    sheets::Sheet,
    theme::Look,
    typing::Hint,
    watch::{Key, Remote},
    widgets::{self, Icon, Style},
};
use companion_core::{
    intent::today,
    watch::{Episode, Service, Show, Source, Sure, elsewhere, season_name, ways},
};
use companion_feeds::watch as feed;
use companion_platform::Press;
use eframe::egui::{self, Align, Color32, Layout, Rect, Response, Role, RichText, Sense, StrokeKind, TextureHandle, Ui, Vec2, ViewportId, WidgetInfo, pos2, vec2};
use std::sync::atomic::Ordering;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum View {
    #[default]
    ForMe,
    Today,
    Later,
    Services,
}

const VIEWS: [(&str, View); 4] = [("For me", View::ForMe), ("On television today", View::Today), ("To watch later", View::Later), ("My services", View::Services)];

/// The shape of a poster and of a scene, as the height for each unit across.
const POSTER: f32 = 1.42;
const SCENE: f32 = 0.5625;

/// Where it can be seen, when that is known.
fn where_said(show: &Show, mine: &[Service]) -> String {
    if show.source == Source::Video {
        return show.channel.clone();
    }
    if let Some(way) = ways(show, mine).first().filter(|way| way.sure != Sure::Look) {
        return way.service.name().to_owned();
    }
    elsewhere(show, mine).map_or_else(|| show.line(), |service| service.name().to_owned())
}

/// Words cut short at the end of a line, never in the middle of the block.
fn cut(ui: &Ui, text: &str, font: egui::FontId, ink: Color32, width: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, ink, width);
    job.wrap.max_rows = rows;
    ui.painter().layout_job(job)
}

/// The picture fills its frame. A poster keeps its top, where the faces are.
fn draw_picture(ui: &Ui, look: &Look, rect: Rect, picture: Option<&TextureHandle>, round: u8) {
    match picture {
        Some(picture) => {
            let part = widgets::crop(picture.resolution_vec2(), rect.size());
            let part = part.translate(vec2(0.0, -part.top() * 0.7));
            egui::Image::new(picture).uv(part).corner_radius(round).paint_at(ui, rect);
        }
        None => {
            ui.painter().rect_filled(rect, round, look.accent_faint);
            Icon::Film.paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(rect.height().min(rect.width()) * 0.35)), look.accent_words);
        }
    }
}

/// A picture with its name beneath, pressed anywhere.
fn card(ui: &mut Ui, look: &Look, picture: Option<&TextureHandle>, title: &str, about: &str, size: Vec2, words: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{title}. {about}")));
    ui.painter().rect(rect, 13.0, widgets::shade(look.surface, &response), look.press_edge(), StrokeKind::Inside);
    let frame = Rect::from_min_max(rect.min + Vec2::splat(6.0), pos2(rect.right() - 6.0, rect.bottom() - words));
    draw_picture(ui, look, frame, picture, 9);
    let width = size.x - 20.0;
    let title_words = cut(ui, title, look.bold(18.0), look.ink, width, 2);
    let about = cut(ui, about, look.text(16.0), look.ink_soft, width, 1);
    let top = frame.bottom() + 5.0;
    let under = top + title_words.size().y;
    ui.painter().galley(pos2(rect.left() + 10.0, top), title_words, look.ink);
    ui.painter().galley(pos2(rect.left() + 10.0, under), about, look.ink_soft);
    widgets::focus_ring(ui, look, &response, 13.0);
    response.on_hover_text(title)
}

fn line_of(ui: &Ui, font: egui::FontId) -> f32 {
    ui.painter().layout_no_wrap("Ag".into(), font, Color32::BLACK).size().y
}

impl App {
    pub fn watch_page(&mut self, ui: &mut Ui) {
        if !self.watch.shelf.on {
            return self.watch_welcome(ui);
        }
        let ctx = ui.ctx().clone();
        self.fetch_today(&ctx);
        if let Some(on) = &self.watch.on {
            let look = self.look;
            let name = if on.watched.show.name.is_empty() { on.watched.service.name() } else { &on.watched.show.name };
            let mut end = false;
            widgets::banner(ui, &look, look.alert, look.on_alert, &format!("{name} is open behind this screen."), &["Close it"], |_| end = true);
            if end {
                self.stop_watching();
            }
        }
        if self.watch.is_finding() {
            let look = self.look;
            widgets::banner(ui, &look, look.accent, look.on_accent, "I am finding that episode…", &[], |_| {});
        }
        if self.watch.open.is_some() {
            return self.show_page(ui);
        }
        let look = self.look;
        // The pictures need the room more, once it is known what the box is for.
        let busy = self.watch.view == View::ForMe && self.watch.shelf.carry_on().next().is_some();
        widgets::header(ui, &look, "Watch", if busy { "" } else { "Type what you would like to see. I look in all your services." }, |_| ());
        let mut names: Vec<(String, String)> = Vec::new();
        let shelf = &self.watch.shelf;
        for (show, about) in shelf.begun.iter().map(|one| (&one.show, "You began this")).chain(shelf.later.iter().map(|show| (show, "To watch later"))).chain(self.watch.on_today().iter().map(|show| (show, "On television today"))) {
            if !names.iter().any(|(name, _)| *name == show.name) {
                names.push((show.name.clone(), about.to_owned()));
            }
        }
        let finder = |typed: &str| {
            let typed = typed.trim().to_lowercase();
            names.iter().filter(|(name, _)| !typed.is_empty() && name.to_lowercase().contains(&typed)).take(5).map(|(name, about)| Hint::new(Icon::Film, name, about)).collect()
        };
        if widgets::search(ui, &look, "The name of a programme or a film", &mut self.watch.typed, false, &finder) {
            self.search_watch(&ctx);
        }
        if !self.watch.sought.is_empty() {
            return self.watch_results(ui);
        }
        let choices = VIEWS.map(|(name, view)| (name, view == self.watch.view));
        if let Some(index) = widgets::segments(ui, &look, Role::RadioButton, &choices) {
            self.watch.view = VIEWS[index].1;
            self.list_page = 0;
        }
        match self.watch.view {
            View::ForMe => self.watch_for_me(ui),
            View::Today => {
                let shows = self.watch.on_today().to_vec();
                if shows.is_empty() { self.nothing_today(ui) } else { self.posters(ui, &shows, 34.0) }
                self.credit(ui, Source::Programmes);
            }
            View::Later => {
                let shows = self.watch.shelf.later.clone();
                if shows.is_empty() {
                    widgets::subheading(ui, &look, "Nothing is here yet");
                    widgets::words(ui, &look, "Open a programme or a film and press Keep for later. It will wait for you here.");
                } else {
                    self.posters(ui, &shows, 8.0);
                }
            }
            View::Services => self.my_services(ui),
        }
    }

    /// Pictures side by side, a page at a time.
    fn posters(&mut self, ui: &mut Ui, shows: &[Show], below: f32) {
        self.some_posters(ui, shows, below, true);
    }

    /// Without `turn`, only as many as fit on the screen.
    fn some_posters(&mut self, ui: &mut Ui, shows: &[Show], below: f32, turn: bool) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        let scenes = shows.iter().all(|show| show.source == Source::Video);
        let (least, most, shape) = if scenes { (235.0, 4, SCENE) } else { (150.0, 6, POSTER) };
        let gap = ui.spacing().item_spacing;
        let columns = layout::columns(ui.available_width(), least * look.scale.min(1.35), gap.x, most, most);
        let width = ((ui.available_width() + gap.x) / columns as f32 - gap.x).floor();
        let words = 2.0 * line_of(ui, look.bold(18.0)) + line_of(ui, look.text(16.0)) + 14.0;
        let turning = if turn && shows.len() > columns { 56.0 * look.scale } else { 0.0 };
        let room = layout::room_left(ui, below * look.scale + turning);
        let whole = width * shape + words;
        let rows = ((room + gap.y) / (whole * 0.8 + gap.y)).floor().max(1.0);
        let height = (room / rows - gap.y).clamp(words + 100.0, whole);
        let each = columns * rows as usize;
        let pages = shows.len().div_ceil(each);
        self.list_page = self.list_page.min(pages.max(1) - 1);
        let mut chosen = None;
        for row in shows.iter().skip(self.list_page * each).take(each).collect::<Vec<_>>().chunks(columns) {
            ui.horizontal_top(|ui| {
                for show in row {
                    let picture = show.picture.as_ref().and_then(|address| self.watch.pictures.get(address, &ctx));
                    let about = where_said(show, &self.watch.shelf.services);
                    if card(ui, &look, picture.as_ref(), &show.name, &about, vec2(width, height), words).clicked() {
                        chosen = Some((*show).clone());
                    }
                }
            });
        }
        if turn {
            layout::page_turner(ui, &look, &mut self.list_page, pages);
        }
        if let Some(show) = chosen {
            self.look_at_show(show, None, &ctx);
        }
    }

    /// Whoever gave the names and pictures asks to be named.
    fn credit(&self, ui: &mut Ui, source: Source) {
        let look = self.look;
        let words = match source {
            Source::Programmes => "Programme details and pictures are from TVmaze.com, shared under CC BY-SA.",
            Source::Films => "This product uses the TMDB API but is not endorsed or certified by TMDB. Where films are shown is from JustWatch.",
            Source::Video => "These are from YouTube.",
        };
        ui.label(RichText::new(words).font(look.text(16.0)).color(look.on_dark_soft));
    }

    fn nothing_today(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        match self.watch.today_trouble {
            Some(why) => {
                widgets::subheading(ui, &look, why);
                if widgets::button(ui, &look, None, "Try again", Style::Main).clicked() {
                    self.watch_again(&ctx);
                }
            }
            None => widgets::words(ui, &look, if self.watch.is_asking_today() { "I am finding out what is on today…" } else { "I have nothing to suggest at the moment. Type what you would like to see." }),
        }
    }

    /// What was begun, then ideas that suit.
    fn watch_for_me(&mut self, ui: &mut Ui) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        let begun: Vec<_> = self.watch.shelf.carry_on().take(3).cloned().collect();
        let (mut go, mut see) = (None, None);
        if !begun.is_empty() {
            widgets::subheading(ui, &look, "Carry on watching");
            layout::beside(ui, &look, 300.0, begun.len(), |ui, index| {
                let one = &begun[index];
                let picture = one.show.picture.as_ref().and_then(|address| self.watch.pictures.get(address, &ctx));
                let said = if one.is_over() { one.next.as_ref().map_or_else(String::new, |next| format!("Next is {}, episode {}, on {}", season_name(next.season).to_lowercase(), next.number, one.service.name())) } else { one.said() };
                widgets::panel(ui, &look, |ui| {
                    ui.horizontal_top(|ui| {
                        let (frame, _) = ui.allocate_exact_size(vec2(76.0, 107.0), Sense::hover());
                        draw_picture(ui, &look, frame, picture.as_ref(), 8);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            widgets::ink(ui, &look, &one.show.name, 20.0, true);
                            widgets::ink(ui, &look, &said, 17.0, false);
                            ui.horizontal_wrapped(|ui| {
                                let main = widgets::small(ui, &look, "Carry on", look.accent, look.on_accent);
                                main.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Carry on with {}", one.show.name)));
                                if main.clicked() {
                                    go = Some(one.clone());
                                }
                                let more = widgets::small(ui, &look, "Episodes", look.navigation, look.on_dark);
                                more.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("See more about {}", one.show.name)));
                                if more.clicked() {
                                    see = Some(one.show.clone());
                                }
                            });
                        });
                    });
                });
            });
        }
        let ideas = self.watch.ideas();
        if ideas.is_empty() {
            self.nothing_today(ui);
        } else {
            widgets::subheading(ui, &look, "You might like");
            self.some_posters(ui, &ideas, 34.0, false);
            self.credit(ui, Source::Programmes);
        }
        if let Some(watched) = go {
            self.go_on_watching(watched, &ctx);
        } else if let Some(show) = see {
            self.look_at_show(show, None, &ctx);
        }
    }

    fn watch_results(&mut self, ui: &mut Ui) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        let sought = self.watch.sought.clone();
        const TABS: [&str; 3] = ["Programmes", "Films", "YouTube"];
        let has = [true, self.watch.shelf.film_key, self.watch.shelf.video_key && self.watch.shelf.has(Service::YouTube)];
        let names: Vec<(usize, String)> = (0..3)
            .filter(|index| has[*index])
            .map(|index| {
                let search = &self.watch.search[index];
                (index, if search.is_asking() { TABS[index].to_owned() } else { format!("{} ({})", TABS[index], search.found.len()) })
            })
            .collect();
        let choices: Vec<(&str, bool)> = names.iter().map(|(index, name)| (name.as_str(), *index == self.watch.tab)).collect();
        let mut choose = |ui: &mut Ui| {
            if choices.len() > 1 && let Some(index) = widgets::segments(ui, &look, Role::RadioButton, &choices) {
                (self.watch.tab, self.list_page) = (names[index].0, 0);
            }
        };
        let back = |ui: &mut Ui| widgets::small_with(ui, &look, Some(Icon::Back), "All of Watch", look.navigation, look.on_dark).clicked();
        // The choices go under the way back when there is no room beside it.
        let beside = widgets::small_width(ui, &look, true, "All of Watch") + widgets::segments_width(ui, &look, &choices) + 60.0 < ui.available_width();
        let back = if beside {
            ui.horizontal(|ui| {
                let back = back(ui);
                choose(ui);
                back
            })
            .inner
        } else {
            let back = back(ui);
            choose(ui);
            back
        };
        if back {
            self.watch.close();
            self.list_page = 0;
            return;
        }
        let tab = self.watch.tab.min(2);
        let search = &self.watch.search[tab];
        let (found, trouble, asking) = (search.found.clone(), search.trouble, search.is_asking());
        if asking {
            widgets::words(ui, &look, &format!("I am looking for “{sought}”…"));
        } else if found.is_empty() {
            widgets::subheading(ui, &look, &trouble.map_or_else(|| format!("I found nothing called “{sought}”"), str::to_owned));
        } else {
            self.posters(ui, &found, 128.0);
        }
        // Each service can always be asked itself.
        widgets::words(ui, &look, "Not there? I can open one of your services, with its search.");
        let mut look_in = None;
        ui.horizontal_wrapped(|ui| {
            for service in self.watch.shelf.services.clone() {
                let shown = widgets::small(ui, &look, service.name(), look.surface, look.ink);
                shown.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Look in {} for {sought}", service.name())));
                if shown.clicked() {
                    look_in = Some(service);
                }
            }
            if !self.watch.shelf.film_key && widgets::small(ui, &look, "Find films too", look.navigation, look.on_dark).clicked() {
                self.open_sheet(Sheet::WatchKey(Key::Films));
            }
            if self.watch.shelf.has(Service::YouTube) && !self.watch.shelf.video_key && widgets::small(ui, &look, "Show YouTube here", look.navigation, look.on_dark).clicked() {
                self.open_sheet(Sheet::WatchKey(Key::Videos));
            }
        });
        self.credit(ui, [Source::Programmes, Source::Films, Source::Video][tab]);
        if let Some(service) = look_in {
            self.open_whole_service(service, &sought, &ctx);
        }
    }

    // ---- One programme or film ----------------------------------------------

    fn show_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(open) = &self.watch.open else { return };
        let show = open.show.clone();
        let back = widgets::header(ui, &look, &show.name, &show.line(), |ui| widgets::small_with(ui, &look, Some(Icon::Back), "Back", look.navigation, look.on_dark).clicked());
        if back {
            self.watch.open = None;
            self.list_page = 0;
            return;
        }
        self.show_pictures(ui, &show);
        if show.source == Source::Programmes {
            let wide = ui.available_width() > 760.0 * look.scale;
            layout::beside(ui, &look, if wide { 330.0 } else { 9000.0 }, 2, |ui, side| if side == 0 { self.about_show(ui, &show) } else { self.episode_list(ui) });
        } else {
            self.about_show(ui, &show);
        }
        self.credit(ui, show.source);
    }

    /// Its poster and scenes from it, all as tall as each other.
    fn show_pictures(&mut self, ui: &mut Ui, show: &Show) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        let addresses = self.pictures_of_show(show);
        if addresses.is_empty() {
            return;
        }
        // A film has no list of episodes, so there is more room.
        let part = if show.source == Source::Programmes { 0.24 } else { 0.36 };
        let height = (ui.ctx().content_rect().height() * part).clamp(130.0, 340.0);
        let mut pressed = None;
        ui.horizontal_top(|ui| {
            for (index, address) in addresses.iter().enumerate() {
                let Some(picture) = self.watch.pictures.get(address, &ctx) else {
                    if index == 0 {
                        let (frame, _) = ui.allocate_exact_size(vec2(height / POSTER, height), Sense::hover());
                        draw_picture(ui, &look, frame, None, 9);
                    }
                    continue;
                };
                let size = picture.resolution_vec2();
                let width = (height * size.x / size.y).min(ui.available_width());
                if width < height * size.x / size.y * 0.7 {
                    break;
                }
                let (frame, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Picture {} of {}. See it larger", index + 1, show.name)));
                draw_picture(ui, &look, frame, Some(&picture), 9);
                if response.hovered() {
                    ui.painter().rect_stroke(frame, 9.0, look.press_edge(), StrokeKind::Inside);
                }
                widgets::focus_ring(ui, &look, &response, 9.0);
                if response.clicked() {
                    pressed = Some(index);
                }
            }
        });
        if let Some(index) = pressed {
            self.watch.picture = index;
            self.open_sheet(Sheet::WatchPicture);
        }
    }

    fn pictures_of_show(&self, show: &Show) -> Vec<String> {
        let mut all: Vec<String> = show.large.iter().chain(show.picture.iter()).take(1).cloned().collect();
        for more in self.watch.open.iter().flat_map(|open| &open.pictures) {
            if !all.contains(more) {
                all.push(more.clone());
            }
        }
        all
    }

    pub fn watch_picture_sheet(&mut self, ui: &mut Ui) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        let Some(show) = self.watch.open.as_ref().map(|open| open.show.clone()) else { return };
        let all = self.pictures_of_show(&show);
        self.watch.picture = self.watch.picture.min(all.len().max(1) - 1);
        let Some(address) = all.get(self.watch.picture) else { return };
        let most = vec2(ui.available_width(), (ui.ctx().content_rect().height() - 260.0 * look.scale).max(160.0));
        match self.watch.pictures.get(address, &ctx) {
            Some(picture) => {
                let size = picture.resolution_vec2();
                let size = size * (most.x / size.x).min(most.y / size.y);
                ui.vertical_centered(|ui| {
                    let shown = ui.add(egui::Image::new(&picture).fit_to_exact_size(size).corner_radius(9));
                    shown.widget_info(|| WidgetInfo::labeled(Role::Image, true, format!("Picture {} of {}", self.watch.picture + 1, show.name)));
                });
            }
            None => widgets::words(ui, &look, "This picture is on its way…"),
        }
        layout::page_turner(ui, &look, &mut self.watch.picture, all.len());
    }

    fn about_show(&mut self, ui: &mut Ui, show: &Show) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        let way = self.watch_way();
        let next = if show.source == Source::Programmes { self.next_to_watch() } else { None };
        let begun = self.watch.shelf.begun.iter().any(|one| one.show.is(show));
        let kept = self.watch.shelf.keeps(show);
        let mut pressed = "";
        let place = |episode: &Episode| format!("{}, episode {}", season_name(episode.season).to_lowercase(), episode.number);
        ui.vertical(|ui| {
            widgets::panel(ui, &look, |ui| {
                ui.set_width(ui.available_width());
                match &way {
                    Some(way) if way.sure == Sure::Look => widgets::ink(ui, &look, &format!("I will look for it on {}.", way.service.name()), 20.0, true),
                    // A programme's own page is certain. A channel only says where it should be.
                    Some(way) => widgets::ink(ui, &look, &format!("This {} on {}.", if way.sure == Sure::Page { "is" } else { "should be" }, way.service.name()), 20.0, true),
                    None => match elsewhere(show, &self.watch.shelf.services) {
                        Some(service) => widgets::ink(ui, &look, &format!("This should be on {}, which is not one of your services.", service.name()), 20.0, true),
                        None => widgets::ink(ui, &look, "I don't know which of your services has this. Choose one, and I will look there.", 20.0, true),
                    },
                }
                ui.horizontal_wrapped(|ui| {
                    let words = match (&way, &next) {
                        (None, _) => "Choose where to look".to_owned(),
                        (_, Some(next)) if begun => format!("Carry on, {}", place(next)),
                        (_, Some(next)) => format!("Watch {}", place(next)),
                        (Some(way), None) if way.sure == Sure::Look => format!("Look on {}", way.service.name()),
                        _ => "Watch it".to_owned(),
                    };
                    if widgets::button(ui, &look, Some(Icon::Film), &words, Style::Main).clicked() {
                        pressed = "watch";
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if way.is_some() && show.source != Source::Video && widgets::small(ui, &look, "Somewhere else", look.navigation, look.on_dark).clicked() {
                        pressed = "where";
                    }
                    if widgets::small_with(ui, &look, Some(if kept { Icon::Tick } else { Icon::Add }), if kept { "Kept for later" } else { "Keep for later" }, look.navigation, look.on_dark).clicked() {
                        pressed = "keep";
                    }
                    if begun && widgets::small(ui, &look, "Forget my place", look.navigation, look.on_dark).clicked() {
                        pressed = "forget";
                    }
                    if !show.about.is_empty() && widgets::small_with(ui, &look, Some(Icon::Speaker), "Read it to me", look.navigation, look.on_dark).clicked() {
                        pressed = "read";
                    }
                });
                if !show.about.is_empty() {
                    widgets::ink(ui, &look, &show.about, 19.0, false);
                }
            });
        });
        match pressed {
            "watch" => self.watch_it(next, &ctx),
            "where" => self.open_sheet(Sheet::WatchWhere),
            "read" => self.read_aloud(&format!("{}. {}", show.name, show.about)),
            "keep" => {
                self.watch.shelf.keep(show);
                if self.keep_watch() {
                    self.say(if kept { "It is off your list." } else { "I have kept it for you, under To watch later." });
                }
            }
            "forget" => {
                self.watch.shelf.forget(show);
                if self.keep_watch() {
                    self.say("I have forgotten where you were. It will begin from the start.");
                }
            }
            _ => {}
        }
    }

    fn episode_list(&mut self, ui: &mut Ui) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        let Some(open) = &self.watch.open else { return };
        if open.episodes.is_empty() {
            let words = match (open.is_asking(), open.trouble) {
                (true, _) => "I am fetching the episodes…",
                (_, Some(why)) => why,
                _ => "There is no list of episodes for this one. Press the large button, and choose one there.",
            };
            return widgets::panel(ui, &look, |ui| widgets::ink(ui, &look, words, 20.0, false));
        }
        let seasons = open.seasons();
        let season = open.season;
        let at = seasons.iter().position(|one| *one == season).unwrap_or(0);
        let here: Vec<Episode> = open.episodes.iter().filter(|one| one.season == season).cloned().collect();
        let now = self.watch.shelf.begun.iter().find(|one| one.show.is(&open.show)).and_then(|one| one.episode.as_ref()).map(|one| (one.season, one.number));
        let mut turn = None;
        ui.horizontal_wrapped(|ui| {
            widgets::subheading(ui, &look, &season_name(season));
            if seasons.len() < 2 {
                return;
            }
            let step = |ui: &mut Ui, on: bool, words: &str, name: &str| {
                let shown = ui.add_enabled_ui(on, |ui| widgets::small(ui, &look, words, look.navigation, look.on_dark)).inner;
                shown.widget_info(|| WidgetInfo::labeled(Role::Button, on, name));
                shown.clicked()
            };
            if step(ui, at > 0, "‹ Before", "Series before") {
                turn = Some(seasons[at - 1]);
            }
            if step(ui, at + 1 < seasons.len(), "Next ›", "Next series") {
                turn = Some(seasons[at + 1]);
            }
            if seasons.len() > 2 && step(ui, true, "All", "All series") {
                self.open_sheet(Sheet::WatchSeries);
            }
        });
        let each = layout::rows_that_fit(ui, widgets::file_height(ui, &look) + 2.0, 3, 116.0 * look.scale);
        let pages = here.len().div_ceil(each);
        self.list_page = self.list_page.min(pages.max(1) - 1);
        let mut chosen = None;
        widgets::panel(ui, &look, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for episode in here.iter().skip(self.list_page * each).take(each) {
                let out = episode.is_out(today());
                let day = episode.shown.map(feed::day_said).unwrap_or_default();
                let mut about = if out { [day.as_str(), episode.about.as_str()].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(". ") } else { format!("Not out until {day}") };
                if now == Some((episode.season, episode.number)) {
                    about = format!("You are here. {about}");
                }
                let name = if episode.name.is_empty() || episode.name == format!("Episode {}", episode.number) { format!("Episode {}", episode.number) } else { format!("{}. {}", episode.number, episode.name) };
                if widgets::file(ui, &look, Icon::Film, &name, &about, if out { "Watch" } else { "Soon" }).clicked() {
                    chosen = Some(episode.clone());
                }
            }
        });
        layout::page_turner(ui, &look, &mut self.list_page, pages);
        if let Some(season) = turn {
            self.choose_season(season);
        } else if let Some(episode) = chosen {
            self.watch_episode(episode, &ctx);
        }
    }

    fn choose_season(&mut self, season: u32) {
        if let Some(open) = &mut self.watch.open {
            open.season = season;
        }
        self.list_page = 0;
        self.say(format!("This is {}.", season_name(season).to_lowercase()));
    }

    pub fn watch_series_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(open) = &self.watch.open else { return };
        let seasons = open.seasons();
        let names: Vec<String> = seasons.iter().map(|season| season_name(*season)).collect();
        let tiles: Vec<Tile> = seasons.iter().zip(&names).map(|(season, name)| Tile { icon: None, title: name, about: "", kind: Kind::Choice(*season == open.season) }).collect();
        if let Some(index) = layout::tiles(ui, &look, 170.0, 5, &tiles) {
            self.sheets.pop();
            self.choose_season(seasons[index]);
        }
    }

    /// Every service that may have it, the surest first.
    pub fn watch_where_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(open) = &self.watch.open else { return };
        let show = open.show.clone();
        let chosen = self.watch_way().map(|way| way.service);
        let all = ways(&show, &self.watch.shelf.services);
        if let Some(service) = elsewhere(&show, &self.watch.shelf.services) {
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, &format!("It should be on {}, which you have not chosen. {}.", service.name(), service.about()), 20.0, false);
                if widgets::button(ui, &look, None, &format!("I have {}", service.name()), Style::Plain).clicked() {
                    self.choose_service(service);
                }
            });
        }
        widgets::words(ui, &look, "I can look in any of these.");
        let tiles: Vec<Tile> = all.iter().map(|way| Tile { icon: None, title: way.service.name(), about: if way.sure == Sure::Look { "It may be here. I will look" } else { "This is where it should be" }, kind: Kind::Choice(chosen == Some(way.service)) }).collect();
        if let Some(index) = layout::tiles(ui, &look, 230.0, 3, &tiles) {
            let service = all[index].service;
            if let Some(open) = &mut self.watch.open {
                open.service = Some(service);
            }
            self.sheets.pop();
            self.say(format!("I will use {}.", service.name()));
        }
    }

    /// What to press once the service is open, before it covers the screen.
    pub fn watch_open_sheet(&mut self, ui: &mut Ui) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        let Some(plan) = &self.watch.plan else { return };
        let (hint, service, name, place, picture) = (plan.hint.clone(), plan.watched.service, plan.watched.show.name.clone(), plan.watched.place(), plan.watched.show.picture.clone());
        let first = !self.watch.shelf.known.contains(&service);
        let picture = picture.and_then(|address| self.watch.pictures.get(&address, &ctx));
        let mut lines = Vec::new();
        lines.extend((!hint.is_empty()).then(|| hint.clone()));
        if first {
            lines.push(format!("The first time, {} asks you to sign in or make an account. After that it remembers you.", service.name()));
        }
        widgets::panel(ui, &look, |ui| {
            ui.horizontal_top(|ui| {
                let (frame, _) = ui.allocate_exact_size(vec2(120.0, 170.0), Sense::hover());
                draw_picture(ui, &look, frame, picture.as_ref(), 9);
                ui.vertical(|ui| {
                    widgets::ink(ui, &look, &if place.is_empty() { name } else { format!("{name}. {place}") }, 24.0, true);
                    for line in &lines {
                        widgets::ink(ui, &look, line, 22.0, false);
                    }
                });
            });
        });
        let mut pressed = "";
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, Some(Icon::Film), &format!("Open {}", service.name()), Style::Main).clicked() {
                pressed = "open";
            }
            if widgets::button(ui, &look, Some(Icon::Speaker), "Read it to me", Style::Outline).clicked() {
                pressed = "read";
            }
        });
        widgets::words(ui, &look, "To come back here at any time, press the Home button at the bottom of the screen.");
        match pressed {
            "open" => {
                if let Some(plan) = self.watch.plan.take() {
                    self.open_plan(plan, &ctx);
                }
            }
            "read" => self.read_aloud(&lines.join(" ")),
            _ => {}
        }
    }

    // ---- Choosing services ----------------------------------------------------

    fn choose_service(&mut self, service: Service) {
        self.watch.shelf.choose(service);
        self.keep_watch();
    }

    /// Shown until Watch is turned on.
    fn watch_welcome(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::header(ui, &look, "Watch", "Television, films and videos, all found from one box.", |_| ());
        self.watch_settings(ui);
    }

    /// Which services the user has. The same in Settings.
    pub fn watch_settings(&mut self, ui: &mut Ui) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        let on = self.watch.shelf.on;
        widgets::words(ui, &look, "Choose the ones you have. I look for programmes in them, and each opens signed in as you. Companion never sees your passwords.");
        let tiles = Service::ALL.map(|service| Tile { icon: None, title: service.name(), about: service.about(), kind: Kind::Switch(self.watch.shelf.has(service)) });
        if let Some(index) = layout::tiles(ui, &look, 270.0, 3, &tiles) {
            self.choose_service(Service::ALL[index]);
        }
        let ready = !self.watch.shelf.services.is_empty();
        ui.horizontal_wrapped(|ui| {
            if on {
                if widgets::button(ui, &look, None, "Take Watch off the list", Style::Outline).clicked() {
                    self.turn_on_watch(false, &ctx);
                }
            } else if widgets::button(ui, &look, None, "Turn on Watch", Style::Main).clicked() {
                if ready { self.turn_on_watch(true, &ctx) } else { self.say("Please choose at least one first. BBC iPlayer and YouTube are free.") }
            }
            for (key, name) in [(Key::Films, "Finding films"), (Key::Videos, "YouTube search")] {
                if on && widgets::button(ui, &look, None, name, Style::Outline).clicked() {
                    self.open_sheet(Sheet::WatchKey(key));
                }
            }
        });
        widgets::words(ui, &look, "What you look for is sent to TVmaze, a list of programmes, without your name. Watching live television or iPlayer needs a TV licence.");
    }

    /// Each service by itself, and changing which ones there are.
    fn my_services(&mut self, ui: &mut Ui) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        let mine = self.watch.shelf.services.clone();
        widgets::words(ui, &look, "Press one to open it at its first page.");
        let tiles: Vec<Tile> = mine.iter().map(|service| Tile { icon: Some(Icon::Film), title: service.name(), about: service.about(), kind: Kind::Open }).collect();
        if let Some(index) = layout::tiles(ui, &look, 270.0, 3, &tiles) {
            self.open_whole_service(mine[index], "", &ctx);
        }
        if widgets::button(ui, &look, None, "Change my services", Style::Outline).clicked() {
            self.open_sheet(Sheet::WatchServices);
        }
    }

    pub fn watch_key_sheet(&mut self, ui: &mut Ui, key: Key) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        let has = self.watch.has_key(key);
        let (why, steps, page, name): (_, [&str; 4], _, _) = match key {
            Key::Films => (
                "Programmes work without this. With a free key from The Movie Database I can find films too, with their pictures and which of your services has them.",
                [
                    "Press the button below, and make a free account with The Movie Database.",
                    "Open Settings there, then API, and ask for a key for personal use.",
                    "Copy the long one, called API Read Access Token.",
                    "Come back here and press Paste my key.",
                ],
                feed::FILM_KEY_PAGE,
                "The Movie Database",
            ),
            Key::Videos => (
                "YouTube opens without this. With a free key from Google I can show what YouTube has here, in large pictures. It allows about 100 searches a day.",
                [
                    "Press the button below, and sign in with a Google account.",
                    "Press Enable, for “YouTube Data API v3”.",
                    "Under Credentials, press Create credentials, then API key, and copy it.",
                    "Come back here and press Paste my key.",
                ],
                feed::VIDEO_KEY_PAGE,
                "Google",
            ),
        };
        widgets::words(ui, &look, if has { "Your key is kept in this computer's password store. The assistant never sees it." } else { why });
        if self.watch.is_trying_key() {
            return widgets::words(ui, &look, "I am trying the key…");
        }
        widgets::panel(ui, &look, |ui| {
            for (index, step) in steps.into_iter().enumerate() {
                widgets::ink(ui, &look, &format!("{}.  {step}", index + 1), 21.0, false);
            }
            widgets::ink(ui, &look, "This is a job for whoever helps you with the computer.", 18.0, false);
        });
        if widgets::button(ui, &look, Some(Icon::Globe), "Get the free key", Style::Plain).clicked() {
            self.get_key(page, name, &ctx);
        }
        match paste_key(ui, &look, &mut self.watch.key, &mut self.watch.pasting) {
            Some(Ok(given)) => self.use_watch_key(key, given, &ctx),
            Some(Err(why)) => self.say(why),
            None => {}
        }
        if has && widgets::button(ui, &look, None, "Remove my key", Style::Outline).clicked() {
            self.forget_watch_key(key);
        }
    }
}

// ---- On top of what is playing -------------------------------------------

/// The buttons that stay on top of a programme. Returns whether Home was pressed.
pub fn remote(ui: &mut Ui, look: &Look, home: (Icon, &str), hint: &str, remote: &Remote) -> bool {
    let wide = remote.wide.load(Ordering::Relaxed);
    let now = remote.now();
    if !hint.is_empty() && now.is_none() {
        ui.label(RichText::new(hint).font(look.bold(19.0)).color(look.on_dark));
    }
    let mut pressed = false;
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let one = |ui: &mut Ui, icon: Option<Icon>, label: &str, main: bool| {
            let (fill, ink) = if main { (look.accent, look.on_accent) } else { (look.surface, look.ink) };
            let words = ui.painter().layout_no_wrap(label.to_owned(), look.bold(21.0), ink);
            let sign = if icon.is_some() { 36.0 } else { 0.0 };
            let (rect, response) = ui.allocate_exact_size(vec2(words.size().x + sign + 32.0, ui.available_height()), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
            ui.painter().rect(rect, 10.0, widgets::shade(fill, &response), look.press_edge(), StrokeKind::Inside);
            if let Some(icon) = icon {
                icon.paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 30.0, rect.center().y), Vec2::splat(26.0)), ink);
            }
            ui.painter().galley(pos2(rect.left() + 16.0 + sign, rect.center().y - words.size().y / 2.0), words, ink);
            widgets::focus_ring(ui, look, &response, 10.0);
            response.clicked()
        };
        pressed = one(ui, Some(home.0), home.1, true);
        if let Some(now) = now {
            if one(ui, None, if now.playing { "Pause" } else { "Play" }, false) {
                remote.press(if now.playing { Press::Pause } else { Press::Play });
            }
        }
        // The rest come after it, so that a second press by a shaky hand does nothing else.
        if one(ui, None, if wide { "Fewer" } else { "More" }, false) {
            remote.wide.store(!wide, Ordering::Relaxed);
            // The window is made to fit by the one behind it.
            ui.ctx().request_repaint_of(ViewportId::ROOT);
        }
        if wide && now.is_some_and(|now| now.can_skip) {
            for (label, seconds) in [("Back a bit", -15.0), ("On a bit", 30.0)] {
                if one(ui, None, label, false) {
                    remote.press(Press::Skip(seconds));
                }
            }
        }
        if wide {
            for (label, louder) in [("Quieter", false), ("Louder", true)] {
                if one(ui, None, label, false) {
                    remote.sound.lock().unwrap_or_else(|broken| broken.into_inner()).push(louder);
                    ui.ctx().request_repaint_of(ViewportId::ROOT);
                }
            }
        }
    });
    pressed
}

/// How much room they need.
pub fn remote_size(look: &Look, screen: Vec2, hint: &str, remote: &Remote) -> Vec2 {
    let grow = look.scale;
    let now = remote.now();
    let mut width: f32 = 145.0 + 95.0;
    if let Some(now) = now {
        width += 110.0;
        if remote.wide.load(Ordering::Relaxed) && now.can_skip {
            width += 290.0;
        }
    }
    if remote.wide.load(Ordering::Relaxed) {
        width += 240.0;
    }
    let told = !hint.is_empty() && now.is_none();
    let line = if told { 620.0 } else { 0.0f32 };
    vec2((width.max(line) * grow + 24.0).min(screen.x - 32.0), 68.0 * grow.min(1.4) + if told { 62.0 * grow } else { 0.0 })
}
