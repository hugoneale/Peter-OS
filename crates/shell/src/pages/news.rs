//! Headlines from the outlets the user chose. A story opens on its own website.

use crate::{
    app::App,
    layout::{self, Kind, Tile},
    sheets::Sheet,
    widgets::{self, Icon, Style},
};
use chrono::Utc;
use companion_feeds::news::{Outlet, Story, Topic};
use eframe::egui::{Role, Ui, WidgetInfo};

/// "2 hours ago".
fn ago(story: &Story) -> String {
    let Some(at) = story.at else { return String::new() };
    let minutes = (Utc::now() - at).num_minutes().max(0);
    match minutes {
        0..=1 => "just now".into(),
        2..=59 => format!("{minutes} minutes ago"),
        60..=119 => "1 hour ago".into(),
        120..=1439 => format!("{} hours ago", minutes / 60),
        1440..=2879 => "yesterday".into(),
        _ => at.format("%-d %B").to_string(),
    }
}

fn from(story: &Story) -> String {
    let ago = ago(story);
    if ago.is_empty() { story.outlet.name().to_owned() } else { format!("{}, {ago}", story.outlet.name()) }
}

/// Enough to know what it is about. The rest is in the pop-up.
fn short(summary: &str) -> String {
    if summary.chars().count() <= 110 {
        return summary.to_owned();
    }
    let cut: String = summary.chars().take(105).collect();
    format!("{}…", cut.rsplit_once(' ').map_or(cut.as_str(), |(start, _)| start).trim_end_matches([',', '.', ' ']))
}

impl App {
    pub fn news_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let (mut aloud, mut again) = (false, false);
        ui.horizontal_wrapped(|ui| {
            widgets::heading(ui, &look, "News");
            ui.add_space(12.0);
            aloud = !self.news.kept.stories.is_empty() && widgets::small(ui, &look, "Read these to me", look.accent, look.ink).clicked();
            if widgets::small(ui, &look, "Choose who the news is from", look.surface, look.ink).clicked() {
                self.open_sheet(Sheet::Outlets);
            }
            again = widgets::small(ui, &look, "Look for new headlines", look.surface, look.ink).clicked();
        });
        let mut topic = self.news.kept.choice.topic;
        ui.horizontal_wrapped(|ui| {
            for one in Topic::ALL {
                let on = topic == one;
                let words = if on { format!("• {}", one.name()) } else { one.name().to_owned() };
                let shown = widgets::small(ui, &look, &words, if on { look.surface } else { look.navigation }, if on { look.ink } else { look.on_dark });
                shown.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, one.name()));
                if shown.clicked() {
                    topic = one;
                }
            }
        });
        if topic != self.news.kept.choice.topic {
            self.news.kept.choice.topic = topic;
            self.other_news(&ctx);
        }
        if let Some(trouble) = self.news.trouble {
            widgets::words(ui, &look, trouble);
        }
        let stories = self.news.kept.stories.clone();
        if stories.is_empty() {
            let text = if self.news.is_fetching() {
                "Fetching the latest headlines…"
            } else if self.news.kept.choice.outlets.is_empty() {
                "Choose who your news comes from first."
            } else {
                "There are no headlines here yet."
            };
            widgets::panel(ui, &look, |ui| widgets::ink(ui, &look, text, 22.0, true));
        }
        let columns = layout::columns(ui.available_width(), 300.0 * look.scale, ui.spacing().item_spacing.x, 3, 3);
        let rows = layout::rows_that_fit(ui, 165.0 * look.scale, 1, 80.0 * look.scale);
        let each = (columns * rows).max(2);
        let pages = stories.len().div_ceil(each);
        self.list_page = self.list_page.min(pages.max(1) - 1);
        let these: Vec<Story> = stories.iter().skip(self.list_page * each).take(each).cloned().collect();
        let words: Vec<(String, String)> = these.iter().map(|story| (short(&story.summary), from(story))).collect();
        let tiles: Vec<Tile> = these.iter().zip(&words).map(|(story, (about, from))| Tile { icon: None, title: &story.headline, about, kind: Kind::Action(from) }).collect();
        if let Some(index) = layout::tiles(ui, &look, 300.0, 3, &tiles) {
            self.news.open = Some(these[index].clone());
            self.open_sheet(Sheet::Story);
        }
        layout::page_turner(ui, &look, &mut self.list_page, pages);
        if aloud {
            let text: Vec<String> = these.iter().map(|story| format!("{}: {}.", story.outlet.name(), story.headline.trim_end_matches('.'))).collect();
            self.read_aloud(&text.join(" "));
        }
        if again {
            self.fetch_news(&ctx);
            self.say("I am looking for new headlines.");
        }
        let mut about = self.news.kept.fetched.map_or_else(String::new, |at| format!("Fetched at {}. ", App::fetched(at)));
        if !self.news.missing.is_empty() {
            let names: Vec<&str> = self.news.missing.iter().map(|outlet| outlet.name()).collect();
            about += &format!("Nothing came from {} this time.", names.join(" or "));
        }
        if !about.is_empty() {
            widgets::words(ui, &look, &about);
        }
    }

    pub fn story_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(story) = self.news.open.clone() else { return };
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, &story.headline, 28.0, true);
            widgets::ink(ui, &look, &from(&story), 18.0, true);
            if !story.summary.is_empty() {
                widgets::ink(ui, &look, &story.summary, 23.0, false);
            }
        });
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, Some(Icon::Globe), "Read the full story", Style::Main).clicked() {
                self.close_sheets(&ctx);
                self.visit(&story.address, &ctx);
                self.say(format!("This is the full story on the website of {}.", story.outlet.name()));
            }
            if widgets::button(ui, &look, Some(Icon::Speaker), "Read it to me", Style::Outline).clicked() {
                self.read_aloud(&format!("{}. {}", story.headline, story.summary));
            }
        });
        widgets::words(ui, &look, &format!("It opens in SafeSerf, on {}.", story.outlet.site()));
    }

    pub fn outlets_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::words(ui, &look, "Choose one or more. Their headlines take turns, so you hear from each of them.");
        let chosen = self.news.kept.choice.outlets.clone();
        let tiles = Outlet::ALL.map(|outlet| Tile { icon: Some(Icon::News), title: outlet.name(), about: outlet.site(), kind: Kind::Switch(chosen.contains(&outlet)) });
        if let Some(index) = layout::tiles(ui, &look, 260.0, 2, &tiles) {
            let outlet = Outlet::ALL[index];
            // Always in the same order.
            self.news.kept.choice.outlets = Outlet::ALL.into_iter().filter(|one| chosen.contains(one) != (*one == outlet)).collect();
            self.other_news(&ctx);
        }
        widgets::words(ui, &look, "Only headlines and short summaries are shown here. The story itself is always on their own website.");
    }
}
