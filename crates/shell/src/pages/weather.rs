//! The forecast, and the user's own weather journal.

use super::{ai::paste_key, dates::month_of_days};
use crate::{
    app::App,
    layout::{self, Kind as Act, Tile},
    sheets::Sheet,
    theme::Look,
    weather::{self as state, Entry, View},
    widgets::{self, Icon, Style},
};
use chrono::{DateTime, Datelike, Duration, Local, Months, NaiveDate, Timelike, Utc};
use companion_core::{
    intent::today,
    weather::{Day, Forecast, Hour, Kind, Sky, Table, daylight, hours, sky, sun, wind_from},
};
use companion_paper::{Paragraph, Source};
use eframe::egui::{Color32, Context, Painter, Rect, RichText, Role, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2};

const POWERED: &str = "Powered by Met Office data";

/// A small picture of the sky. The words are always beside it.
pub fn paint_sky(painter: &Painter, area: Rect, sky: Sky, look: &Look) {
    let size = area.width();
    let at = |x: f32, y: f32| area.min + vec2(x, y) * size;
    let pen = Stroke::new((size * 0.035).max(1.5), look.ink);
    let (yellow, pale, blue) = (Color32::from_rgb(250, 190, 50), Color32::from_rgb(246, 232, 190), Color32::from_rgb(36, 104, 190));
    let sun = |x: f32, y: f32, r: f32| {
        for ray in 0..8 {
            let angle = ray as f32 * std::f32::consts::TAU / 8.0;
            let way = vec2(angle.cos(), angle.sin()) * size;
            painter.line_segment([at(x, y) + way * r * 1.35, at(x, y) + way * r * 1.75], Stroke::new(pen.width * 1.6, look.ink));
        }
        painter.circle(at(x, y), r * size, yellow, pen);
    };
    let moon = |x: f32, y: f32, r: f32| {
        let edge = |from: f32, to: f32, r: f32, x: f32, y: f32| (0..=20).map(move |step| {
            let angle = (from + (to - from) * step as f32 / 20.0).to_radians();
            (x + r * angle.cos(), y + r * angle.sin())
        });
        // A full circle with another taken out of it.
        painter.circle_filled(at(x, y), r * size, pale);
        painter.circle_filled(at(x + r * 0.55, y - r * 0.15), r * 0.8 * size, look.surface);
        let arc: Vec<_> = edge(-28.0, -298.0, r, x, y).map(|(x, y)| at(x, y)).collect();
        painter.add(Shape::line(arc, pen));
        let arc: Vec<_> = edge(66.0, 277.0, r * 0.8, x + r * 0.55, y - r * 0.15).map(|(x, y)| at(x, y)).collect();
        painter.add(Shape::line(arc, pen));
    };
    let cloud = |x: f32, y: f32, wide: f32, fill: Color32| {
        let puffs = [(0.18, 0.36, 0.17), (0.42, 0.22, 0.23), (0.68, 0.3, 0.19), (0.84, 0.41, 0.13)];
        let base = |grow: f32| Rect::from_min_max(at(x + 0.18 * wide, y + 0.3 * wide), at(x + 0.84 * wide, y + 0.54 * wide)).expand(grow);
        // The outline first, then the same a little smaller.
        for (grow, colour) in [(pen.width, look.ink), (0.0, fill)] {
            for (px, py, r) in puffs {
                painter.circle_filled(at(x + px * wide, y + py * wide), r * wide * size + grow, colour);
            }
            painter.rect_filled(base(grow), 0.0, colour);
        }
    };
    let falls = |count: usize, mark: &dyn Fn(f32, f32)| {
        for index in 0..count {
            mark(0.26 + 0.52 * (index as f32 + 0.5) / count as f32, 0.76 + if index % 2 == 0 { 0.0 } else { 0.06 });
        }
    };
    let (white, grey) = (Color32::from_rgb(236, 241, 246), Color32::from_rgb(176, 188, 202));
    let drop = |x: f32, y: f32| {
        painter.line_segment([at(x + 0.03, y), at(x - 0.02, y + 0.14)], Stroke::new(pen.width * 2.0, blue));
    };
    let stone = |x: f32, y: f32| {
        painter.circle(at(x, y + 0.07), 0.045 * size, Color32::WHITE, Stroke::new(pen.width, blue));
    };
    let flake = |x: f32, y: f32| {
        for turn in 0..3 {
            let angle = turn as f32 * std::f32::consts::PI / 3.0;
            let way = vec2(angle.cos(), angle.sin()) * 0.06 * size;
            painter.line_segment([at(x, y + 0.07) - way, at(x, y + 0.07) + way], Stroke::new(pen.width * 1.2, blue));
        }
    };
    match sky {
        Sky::Sun => sun(0.5, 0.5, 0.25),
        Sky::Moon => moon(0.5, 0.5, 0.34),
        Sky::SunAndCloud => {
            sun(0.66, 0.36, 0.18);
            cloud(0.04, 0.36, 0.78, white);
        }
        Sky::MoonAndCloud => {
            moon(0.68, 0.32, 0.22);
            cloud(0.04, 0.36, 0.78, white);
        }
        Sky::Cloud => cloud(0.05, 0.24, 0.9, white),
        Sky::Fog => {
            for (row, inset) in [0.08, 0.0, 0.12, 0.04].into_iter().enumerate() {
                let y = 0.26 + row as f32 * 0.16;
                painter.line_segment([at(0.08 + inset, y), at(0.92 - inset, y)], Stroke::new(pen.width * 2.2, look.ink_soft));
            }
        }
        _ => {
            cloud(0.05, 0.1, 0.9, if sky == Sky::LightRain || sky == Sky::Unknown { white } else { grey });
            match sky {
                Sky::LightRain => falls(3, &drop),
                Sky::HeavyRain => falls(5, &drop),
                Sky::Sleet => falls(4, &|x, y| if y > 0.78 { flake(x, y) } else { drop(x, y) }),
                Sky::Hail => falls(4, &stone),
                Sky::Snow => falls(4, &flake),
                Sky::Thunder => {
                    let bolt = [(0.52, 0.56), (0.38, 0.78), (0.5, 0.78), (0.42, 0.98), (0.64, 0.7), (0.52, 0.7), (0.6, 0.56)].map(|(x, y)| at(x, y));
                    painter.add(Shape::line([&bolt[..], &bolt[..1]].concat(), Stroke::new(pen.width * 2.6, look.ink)));
                    for part in [[0, 1, 2], [2, 5, 6], [0, 2, 6], [2, 3, 4], [2, 4, 5]] {
                        painter.add(Shape::convex_polygon(part.map(|index| bolt[index]).to_vec(), yellow, Stroke::NONE));
                    }
                }
                _ => {}
            }
        }
    }
}

fn degrees(value: Option<f64>) -> String {
    value.map_or_else(|| "–".into(), |value| format!("{value:.0}°").replace("-0°", "0°"))
}

fn clock(time: chrono::NaiveTime) -> String {
    time.format("%-I:%M %p").to_string()
}

fn day_name(date: NaiveDate) -> String {
    match (date - today()).num_days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        _ => date.format("%A").to_string(),
    }
}

fn wind(day: &Day) -> Option<String> {
    Some(format!("{:.0} mph{}", day.wind?, day.from.map_or_else(String::new, |from| format!(" from the {}", wind_from(from)))))
}

impl App {
    pub fn weather_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            widgets::heading(ui, &look, "Weather");
            ui.add_space(12.0);
            for (view, name) in [(View::Forecast, "Forecast"), (View::Journal, "My weather journal")] {
                let on = self.weather.view == view;
                let words = if on { format!("• {name}") } else { name.to_owned() };
                let shown = widgets::small(ui, &look, &words, if on { look.surface } else { look.navigation }, if on { look.ink } else { look.on_dark });
                shown.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
                if shown.clicked() {
                    self.weather.view = view;
                    self.list_page = 0;
                }
            }
            // On the same line, so that the whole forecast fits without scrolling.
            if let Some(forecast) = self.weather.kept.forecast.clone().filter(|_| self.weather.view == View::Forecast) {
                ui.add_space(12.0);
                if widgets::small(ui, &look, "Read it to me", look.accent, look.ink).clicked() {
                    self.read_forecast(&forecast);
                }
                if widgets::small(ui, &look, "Print", look.surface, look.ink).clicked() {
                    self.print_forecast(&forecast, &ctx);
                }
                if widgets::small(ui, &look, "Another place", look.navigation, look.on_dark).clicked() {
                    self.open_sheet(Sheet::Place);
                }
            }
        });
        match self.weather.view {
            View::Forecast => self.forecast(ui),
            View::Journal => self.journal(ui, &ctx),
        }
    }

    fn read_forecast(&self, forecast: &Forecast) {
        let said: Vec<String> = forecast.days.iter().filter(|day| day.date >= today()).take(3).filter_map(|day| forecast.said(day.date)).collect();
        self.read_aloud(&format!("The weather for {}. {}", forecast.place.name, said.join(" ")));
    }

    fn forecast(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(forecast) = self.weather.kept.forecast.clone() else { return self.no_forecast(ui) };
        let now = Utc::now();
        let date = today();
        let place = forecast.place.clone();
        if let Some(trouble) = self.weather.trouble {
            widgets::words(ui, &look, trouble);
        }
        if let Some(day) = forecast.day(date) {
            let hour = forecast.now(now).cloned();
            low_panel(ui, &look, |ui| {
                layout::beside(ui, &look, 330.0, 2, |ui, index| if index == 0 { sky_now(ui, &look, &place.name, day, hour.as_ref()) } else { facts(ui, &look, day, &place) });
            });
        } else {
            widgets::panel(ui, &look, |ui| widgets::ink(ui, &look, "There is no forecast for today yet. I will keep trying.", 22.0, true));
        }
        next_hours(ui, &look, &forecast, now);
        let days: Vec<Day> = forecast.days.iter().filter(|day| day.date > date).take(6).cloned().collect();
        let mut open = None;
        layout::blocks(ui, &look, days.len(), 128.0, 6, |ui, index, width| {
            if day_card(ui, &look, &days[index], width) {
                open = Some(days[index].date);
            }
        });
        if let Some(date) = open {
            self.open_sheet(Sheet::WeatherDay(date));
        }
        let fetching = if self.weather.fetching.is_some() { " Looking for a newer one…" } else { "" };
        widgets::words(ui, &look, &format!("{POWERED}. Fetched at {}.{fetching}", App::fetched(forecast.fetched)));
    }

    /// Two things are needed, and the sun can be shown without either.
    fn no_forecast(&mut self, ui: &mut Ui) {
        let look = self.look;
        let kept = &self.weather.kept;
        let (place, has_key) = (kept.place.clone(), kept.has_key);
        if place.is_some() && has_key {
            let text = self.weather.trouble.unwrap_or("Fetching your forecast from the Met Office…");
            widgets::panel(ui, &look, |ui| widgets::ink(ui, &look, text, 22.0, true));
        } else {
            widgets::words(ui, &look, "The forecast comes from the Met Office. There are two things to do, only once.");
        }
        let where_now = place.as_ref().map_or("Not chosen yet", |place| place.name.as_str());
        let tiles = [
            Tile { icon: Some(Icon::Home), title: "1. Where you are", about: "Your town or postcode", kind: Act::Now(where_now) },
            Tile { icon: Some(Icon::Lock), title: "2. Your free Met Office key", about: "It costs nothing, and is only for you", kind: Act::Now(if has_key { "Added" } else { "Not added yet" }) },
        ];
        match layout::tiles(ui, &look, 300.0, 2, &tiles) {
            Some(0) => self.open_sheet(Sheet::Place),
            Some(_) => self.open_sheet(Sheet::WeatherKey),
            None => {}
        }
        if let Some(place) = place {
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, &format!("The sun today in {}", place.name), 24.0, true);
                if let Some((rise, set)) = sun(&place, today()) {
                    widgets::ink(ui, &look, &format!("It rises at {} and sets at {}. That is {} of daylight.", clock(rise), clock(set), hours(daylight(&place, today()))), 21.0, false);
                }
            });
        }
        widgets::words(ui, &look, "Your own weather journal works without either of them.");
    }

    pub fn weather_day_sheet(&mut self, ui: &mut Ui, date: NaiveDate) {
        let look = self.look;
        let Some(forecast) = self.weather.kept.forecast.clone() else { return };
        let Some(day) = forecast.day(date) else { return };
        widgets::panel(ui, &look, |ui| {
            layout::beside(ui, &look, 300.0, 2, |ui, index| if index == 0 { sky_now(ui, &look, &forecast.place.name, day, None) } else { facts(ui, &look, day, &forecast.place) });
        });
        if widgets::button(ui, &look, Some(Icon::Speaker), "Read it to me", Style::Main).clicked() {
            self.read_aloud(&forecast.said(date).unwrap_or_default());
        }
        widgets::words(ui, &look, POWERED);
    }

    fn print_forecast(&mut self, forecast: &Forecast, ctx: &Context) {
        let heads = ["Day", "Weather", "Highest", "Lowest", "Chance of rain", "Rain", "Wind", "Sunrise", "Sunset"];
        let mut words = vec![
            Paragraph { text: format!("The weather for {}", forecast.place.name), heading: true, cells: Vec::new() },
            Paragraph::row(heads.map(String::from).to_vec(), true),
        ];
        let none = || "–".to_owned();
        for day in forecast.days.iter().filter(|day| day.date >= today()) {
            let (rise, set) = sun(&forecast.place, day.date).map_or_else(|| (none(), none()), |(rise, set)| (clock(rise), clock(set)));
            words.push(Paragraph::row(
                vec![
                    day.date.format("%A %-d %b").to_string(),
                    sky(day.code).1.to_owned(),
                    day.high.map_or_else(none, |high| format!("{high:.0} °C")),
                    day.low.map_or_else(none, |low| format!("{low:.0} °C")),
                    day.chance.map_or_else(none, |chance| format!("{chance:.0}%")),
                    day.rain.map_or_else(none, |rain| Kind::Rain.shown(rain)),
                    day.wind.map_or_else(none, |wind| format!("{wind:.0} mph")),
                    rise,
                    set,
                ],
                false,
            ));
        }
        words.extend(Paragraph::from_text(None, &format!("\n{POWERED}. Fetched at {}.", App::fetched(forecast.fetched))));
        self.print(Icon::Weather, "Weather", "The weather forecast", Source::Words(words), ctx);
    }

    // ---- Where, and the key -----------------------------------------------

    pub fn place_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::words(ui, &look, "Type your town or your postcode. Larger towns are known already. For others, only what you type here is sent, to a free service that finds places.");
        let field = widgets::field(ui, &look, "Town or postcode", &mut self.weather.typed, ui.available_width() - 4.0, true);
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(eframe::egui::Key::Enter));
        if widgets::button(ui, &look, None, "Find it", Style::Main).clicked() || enter {
            self.find_place(&ctx);
        }
        if self.weather.looking.is_some() {
            widgets::words(ui, &look, "Looking…");
        } else if let Some(text) = self.weather.not_found {
            widgets::words(ui, &look, text);
        }
        let found = self.weather.found.clone();
        let tiles: Vec<Tile> = found.iter().map(|place| Tile { icon: Some(Icon::Home), title: &place.name, about: "", kind: Act::Action("Choose") }).collect();
        if let Some(index) = layout::tiles(ui, &look, 230.0, 3, &tiles) {
            self.choose_place(found[index].clone(), &ctx);
            self.sheets.retain(|sheet| *sheet != Sheet::Place);
        }
        if self.weather.kept.has_key && widgets::small(ui, &look, "My Met Office key", look.navigation, look.on_dark).clicked() {
            self.open_sheet(Sheet::WeatherKey);
        }
        widgets::words(ui, &look, "Places from postcodes.io. Contains Ordnance Survey data © Crown copyright and database right 2025. Contains Royal Mail data © Royal Mail copyright and database right 2025. Contains National Statistics data © Crown copyright and database right 2025.");
    }

    pub fn weather_key_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        if self.weather.kept.has_key {
            widgets::words(ui, &look, "Your key is kept in this computer's password store. The assistant never sees it.");
        }
        widgets::panel(ui, &look, |ui| {
            for (index, step) in [
                "Press the button below, and make a free account with the Met Office. It asks for no card.",
                "Choose “Site Specific”, then the free plan. It gives 360 forecasts a day, which is far more than you need.",
                "Copy the key they show you. They show it only once.",
                "Come back here and press Paste my key.",
            ].into_iter().enumerate() {
                widgets::ink(ui, &look, &format!("{}.  {step}", index + 1), 21.0, false);
            }
        });
        if widgets::button(ui, &look, Some(Icon::Globe), "Get my free key", Style::Plain).clicked() {
            self.get_key(companion_feeds::weather::KEY_PAGE, "the Met Office", &ctx);
        }
        match paste_key(ui, &look, &mut self.weather.key, &mut self.weather.pasting) {
            Some(Ok(key)) => {
                if self.use_weather_key(&key, &ctx) {
                    self.weather.key.clear();
                    self.sheets.retain(|sheet| *sheet != Sheet::WeatherKey);
                }
            }
            Some(Err(why)) => self.say(why),
            None => {}
        }
        if self.weather.kept.has_key && widgets::button(ui, &look, None, "Remove my key", Style::Outline).clicked() {
            self.forget_weather_key();
        }
    }

    // ---- The journal ------------------------------------------------------

    fn journal(&mut self, ui: &mut Ui, ctx: &Context) {
        let look = self.look;
        let (from, to) = (self.weather.from, self.weather.to);
        let whole = state::month(from) == (from, to);
        let title = if whole { from.format("%B %Y").to_string() } else { format!("{} to {}", from.format("%-d %B %Y"), to.format("%-d %B %Y")) };
        ui.horizontal_wrapped(|ui| {
            ui.set_row_height(44.0);
            if whole && widgets::small(ui, &look, "‹ Month before", look.navigation, look.on_dark).clicked() {
                self.show_month(from.checked_sub_months(Months::new(1)));
            }
            ui.label(RichText::new(title).font(look.bold(24.0)).color(look.on_dark));
            if whole && to < today() && widgets::small(ui, &look, "Next month ›", look.navigation, look.on_dark).clicked() {
                self.show_month(from.checked_add_months(Months::new(1)));
            }
            ui.add_space(12.0);
            if widgets::small(ui, &look, "Write down today", look.accent, look.ink).clicked() {
                self.open_entry(today());
            }
            if widgets::small(ui, &look, "Choose dates", look.surface, look.ink).clicked() {
                self.open_sheet(Sheet::JournalDates);
            }
            if widgets::small(ui, &look, "Print", look.surface, look.ink).clicked() {
                self.print_journal(ctx);
            }
        });
        let table = self.weather.journal.between(from, to, &self.weather.place());
        if table.rows.is_empty() {
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, "Nothing is written down for these days.", 24.0, true);
                widgets::ink(ui, &look, "Press Write down today, and fill in whichever boxes you like. A thermometer and a rain gauge in the garden are all you need.", 21.0, false);
            });
        } else if let Some(date) = self.journal_table(ui, &table) {
            self.open_entry(date);
        }
        let place = self.weather.place().name;
        widgets::words(ui, &look, &format!("Real daylight is from sunrise to sunset in {place}."));
    }

    fn show_month(&mut self, date: Option<NaiveDate>) {
        if let Some(date) = date {
            (self.weather.from, self.weather.to) = state::month(date);
            self.list_page = 0;
        }
    }

    fn open_entry(&mut self, date: NaiveDate) {
        self.weather.entry = Entry::new(date, &self.weather.journal);
        self.open_sheet(Sheet::JournalDay);
    }

    /// The table, or blocks when the columns would be too narrow to read.
    fn journal_table(&mut self, ui: &mut Ui, table: &Table) -> Option<NaiveDate> {
        let look = self.look;
        let mut cells = table.cells();
        // The newest is at the top here. On paper they are in order.
        cells[..table.rows.len()].reverse();
        let (days, sums) = cells.split_at(table.rows.len());
        let size = 18.0;
        let measure = |ui: &Ui, text: &str| ui.painter().layout_no_wrap(text.to_owned(), look.bold(size), look.ink).size();
        // Two-word names go on two lines.
        let heads = Table::HEADS.map(|head| head.replace(' ', "\n"));
        let mut wide = [0.0f32; 8];
        for row in cells.iter().chain([&heads]) {
            for (column, cell) in row.iter().enumerate() {
                wide[column] = wide[column].max(measure(ui, cell).x + 18.0);
            }
        }
        let row = measure(ui, "Ag").y + 13.0;
        let shown = |row: usize| table.rows[table.rows.len() - 1 - row].0;
        let name = |cells: &[String; 8]| {
            let parts = Table::HEADS.iter().zip(cells).skip(1).filter(|(_, cell)| !cell.is_empty() && *cell != "–").map(|(head, cell)| format!("{head} {cell}"));
            format!("{}. {}", cells[0], parts.collect::<Vec<_>>().join(", "))
        };
        let mut pressed = None;
        let least: f32 = wide[..7].iter().sum::<f32>() + if table.rows.iter().any(|row| !row.1.note.is_empty()) { 90.0 } else { 0.0 };
        let below = (sums.len() as f32 * row + 130.0 * look.scale).min(330.0 * look.scale);
        if least > ui.available_width() - 44.0 {
            let each = (layout::rows_that_fit(ui, 170.0 * look.scale, 1, 150.0) * 2).max(4);
            let pages = days.len().div_ceil(each);
            self.list_page = self.list_page.min(pages - 1);
            let start = self.list_page * each;
            let words: Vec<String> = days.iter().skip(start).take(each).map(|day| name(day).split_once(". ").map_or_else(String::new, |(_, rest)| rest.to_owned())).collect();
            let tiles: Vec<Tile> = days.iter().skip(start).zip(&words).map(|(day, about)| Tile { icon: None, title: &day[0], about, kind: Act::Action("Change") }).collect();
            pressed = layout::tiles(ui, &look, 250.0, 3, &tiles).map(|index| shown(start + index));
            layout::page_turner(ui, &look, &mut self.list_page, pages);
            widgets::panel(ui, &look, |ui| {
                for sum in sums {
                    widgets::ink(ui, &look, &name(sum), 19.0, false);
                }
            });
            return pressed;
        }
        let each = layout::rows_that_fit(ui, row, 5, below);
        let pages = days.len().div_ceil(each);
        self.list_page = self.list_page.min(pages - 1);
        let start = self.list_page * each;
        widgets::panel(ui, &look, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let room = ui.available_width();
            // What is left over is shared out, and the note has the most.
            let spare = (room - least).max(0.0);
            let mut places = [0.0f32; 8];
            let mut x = 0.0;
            for column in 0..8 {
                places[column] = x;
                x += wide[column] + if column < 7 { spare * 0.07 } else { 0.0 };
            }
            let draw = |ui: &Ui, rect: Rect, cells: &[String; 8], bold: bool| {
                for (column, cell) in cells.iter().enumerate() {
                    let font = if bold || column == 0 { look.bold(size) } else { look.text(size) };
                    let words = if column == 7 {
                        // One line of the note. All of it is in the pop-up and on paper.
                        let mut job = eframe::egui::text::LayoutJob::simple_singleline(cell.clone(), font, look.ink);
                        job.wrap = eframe::egui::text::TextWrapping::truncate_at_width((room - places[7]).max(20.0));
                        ui.painter().layout_job(job)
                    } else {
                        ui.painter().layout_no_wrap(cell.clone(), font, look.ink)
                    };
                    ui.painter().galley(pos2(rect.left() + places[column] + 6.0, rect.center().y - words.size().y / 2.0), words, look.ink);
                }
            };
            let top = measure(ui, "A\nA").y + 12.0;
            let (rect, _) = ui.allocate_exact_size(vec2(room, top), Sense::hover());
            draw(ui, rect, &heads, true);
            ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(2.5, look.ink));
            for (index, day) in days.iter().enumerate().skip(start).take(each) {
                let (rect, response) = ui.allocate_exact_size(vec2(room, row), Sense::click());
                let name = name(day);
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Change {name}")));
                let fill = if index % 2 == 1 { look.ink.gamma_multiply(0.06) } else { Color32::TRANSPARENT };
                ui.painter().rect_filled(rect, 4.0, if response.hovered() { look.ink.gamma_multiply(0.14) } else { fill });
                draw(ui, rect, day, false);
                widgets::focus_ring(ui, &look, &response, 4.0);
                if response.clicked() {
                    pressed = Some(shown(index));
                }
            }
            for (index, sum) in sums.iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(vec2(room, row), Sense::hover());
                if index == 0 {
                    ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(2.5, look.ink));
                }
                response.widget_info(|| WidgetInfo::labeled(Role::Label, true, name(sum)));
                draw(ui, rect, sum, true);
            }
        });
        layout::page_turner(ui, &look, &mut self.list_page, pages);
        pressed
    }

    fn print_journal(&mut self, ctx: &Context) {
        let (from, to) = (self.weather.from, self.weather.to);
        let place = self.weather.place();
        let table = self.weather.journal.between(from, to, &place);
        if table.rows.is_empty() {
            return self.say("There is nothing written down for these days. Choose other dates first.");
        }
        let mut words = Paragraph::from_text(Some("My weather journal"), &format!("{} to {}, {}\n", from.format("%-d %B %Y"), to.format("%-d %B %Y"), place.name));
        words.push(Paragraph::row(Table::HEADS.map(String::from).to_vec(), true));
        words.extend(table.cells().into_iter().map(|row| Paragraph::row(row.to_vec(), false)));
        self.print(Icon::Weather, "Weather", "My weather journal", Source::Words(words), ctx);
    }

    pub fn journal_day_title(&self) -> String {
        self.weather.entry.date.format("%A %-d %B %Y").to_string()
    }

    pub fn journal_day_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let date = self.weather.entry.date;
        let mut other = None;
        ui.horizontal_wrapped(|ui| {
            if widgets::small(ui, &look, "‹ Day before", look.navigation, look.on_dark).clicked() {
                other = date.pred_opt();
            }
            if date < today() && widgets::small(ui, &look, "Next day ›", look.navigation, look.on_dark).clicked() {
                other = date.succ_opt();
            }
            if widgets::small(ui, &look, if self.weather.entry.choosing { "Hide the calendar" } else { "Another date" }, look.navigation, look.on_dark).clicked() {
                self.weather.entry.choosing ^= true;
            }
        });
        if self.weather.entry.choosing {
            let mut shown = ui.data(|data| data.get_temp::<NaiveDate>(ui.scope_id().with("shown"))).unwrap_or(date);
            let journal = &self.weather.journal;
            if let Some(day) = month_of_days(ui, &look, &mut shown, date, Some(today()), &|day| journal.0.contains_key(&day).then_some("written down")) {
                other = Some(day);
            }
            ui.data_mut(|data| data.insert_temp(ui.scope_id().with("shown"), shown));
        }
        if let Some(other) = other {
            // What was typed is kept with the day it was typed for.
            let changed = self.weather.entry.read().is_ok_and(|reading| !reading.is_empty() && self.weather.journal.0.get(&date) != Some(&reading));
            if changed || self.weather.entry.read().is_err() {
                let sheets = self.sheets.clone();
                self.keep_reading();
                self.sheets = sheets;
            }
            if self.weather.entry.wrong.is_none() {
                self.weather.entry = Entry::new(other, &self.weather.journal);
            }
            return;
        }
        let place = self.weather.place();
        let entry = &mut self.weather.entry;
        layout::blocks(ui, &look, 6, 250.0, 3, |ui, index, width| {
            ui.vertical(|ui| {
                ui.set_width(width);
                if index == 5 {
                    // Beside what the user recorded, so the two can be compared.
                    ui.label(RichText::new("Real daylight that day").font(look.bold(20.0)).color(look.on_dark));
                    ui.label(RichText::new(hours(daylight(&place, date))).font(look.bold(24.0)).color(look.accent_words));
                    if let Some((rise, set)) = sun(&place, date) {
                        ui.label(RichText::new(format!("{} to {}", clock(rise), clock(set))).font(look.text(18.0)).color(look.on_dark_soft));
                    }
                } else if widgets::field(ui, &look, Kind::ALL[index].label(), &mut entry.boxes[index], width - 4.0, true).changed() {
                    entry.wrong = None;
                }
            });
        });
        if widgets::wording(ui, &look, "Anything else you noticed", &mut entry.note, ui.available_width() - 4.0, true).changed() {
            entry.wrong = None;
        }
        if let Some(wrong) = entry.wrong {
            eframe::egui::Frame::new().fill(look.warning).corner_radius(10).inner_margin(14).show(ui, |ui| {
                ui.label(RichText::new(wrong).font(look.bold(20.0)).color(Color32::from_rgb(20, 29, 43)));
            });
        }
        let known = self.weather.kept.forecast.as_ref().and_then(|forecast| forecast.day(date)).cloned();
        let written = self.weather.journal.0.contains_key(&date);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Save", Style::Main).clicked() {
                self.keep_reading();
            }
            if let Some(day) = known.filter(|day| day.high.is_some())
                && widgets::button(ui, &look, None, "Fill in from the Met Office", Style::Plain).clicked()
            {
                self.fill_in(&day);
            }
            if written && widgets::button(ui, &look, None, "Empty the boxes", Style::Outline).clicked() {
                (self.weather.entry.boxes, self.weather.entry.note) = Default::default();
                self.say("Press Save to take this day out of your journal, or press Close to keep it.");
            }
        });
    }

    /// Only into boxes that are empty. Rain is left for the user's own gauge,
    /// because a forecast only says what is still to come.
    fn fill_in(&mut self, day: &Day) {
        for (kind, value) in [(Kind::Warmth, day.high), (Kind::Humidity, day.humidity), (Kind::Wind, day.wind)] {
            let place = &mut self.weather.entry.boxes[Kind::ALL.iter().position(|one| *one == kind).unwrap_or(0)];
            if let Some(value) = value.filter(|_| place.trim().is_empty()) {
                *place = format!("{value:.0}");
            }
        }
        self.weather.entry.wrong = None;
        self.say("I have filled in the empty boxes with what the Met Office expected. Rain and daylight are for you to add.");
    }

    pub fn journal_dates_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let now = today();
        let year = (NaiveDate::from_ymd_opt(now.year(), 1, 1).unwrap_or(now), NaiveDate::from_ymd_opt(now.year(), 12, 31).unwrap_or(now));
        let all = (self.weather.journal.0.keys().next().copied().unwrap_or(now), self.weather.journal.0.keys().next_back().copied().unwrap_or(now));
        let last_month = state::month(now.checked_sub_months(Months::new(1)).unwrap_or(now));
        let quick = [("This month", state::month(now)), ("Last month", last_month), ("The last 7 days", (now - Duration::days(6), now)), ("This year", year), ("Everything", all)];
        ui.horizontal_wrapped(|ui| {
            for (name, (from, to)) in quick {
                if widgets::small(ui, &look, name, look.navigation, look.on_dark).clicked() {
                    (self.weather.from, self.weather.to) = (from, to);
                    self.list_page = 0;
                    self.sheets.retain(|sheet| *sheet != Sheet::JournalDates);
                }
            }
        });
        let (mut from, mut to) = (self.weather.from, self.weather.to);
        let journal = &self.weather.journal;
        layout::beside(ui, &look, 330.0, 2, |ui, index| {
            let (name, date) = if index == 0 { ("From", &mut from) } else { ("To", &mut to) };
            ui.push_id(name, |ui| {
                widgets::subheading(ui, &look, &format!("{name} {}", date.format("%-d %B %Y")));
                let place = ui.scope_id().with("shown");
                let mut shown = ui.data(|data| data.get_temp::<NaiveDate>(place)).unwrap_or(*date);
                if let Some(day) = month_of_days(ui, &look, &mut shown, *date, None, &|day| journal.0.contains_key(&day).then_some("written down")) {
                    *date = day;
                }
                ui.data_mut(|data| data.insert_temp(place, shown));
            });
        });
        if (from, to) != (self.weather.from, self.weather.to) {
            // Never the wrong way round.
            let moved_start = from != self.weather.from;
            (self.weather.from, self.weather.to) = if from <= to { (from, to) } else if moved_start { (from, from) } else { (to, to) };
            self.list_page = 0;
        }
        if widgets::button(ui, &look, None, "Show these days", Style::Main).clicked() {
            self.sheets.retain(|sheet| *sheet != Sheet::JournalDates);
        }
    }
}

/// A panel with less room around the edge, so that more fits on one screen.
fn low_panel(ui: &mut Ui, look: &Look, add: impl FnOnce(&mut Ui)) {
    eframe::egui::Frame::new().fill(look.surface).stroke(Stroke::new(look.outline, look.ink)).corner_radius(14).inner_margin(eframe::egui::Margin::symmetric(20, 11)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

/// The large picture, with the temperature beside it.
fn sky_now(ui: &mut Ui, look: &Look, place: &str, day: &Day, hour: Option<&Hour>) {
    let code = hour.map_or(day.code, |hour| hour.code);
    widgets::ink(ui, look, &if hour.is_some() { format!("Now in {place}") } else { format!("{} in {place}", day_name(day.date)) }, 22.0, true);
    ui.horizontal(|ui| {
        let size = 104.0 * look.scale.min(1.3);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        paint_sky(ui.painter(), rect, sky(code).0, look);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let warmth = hour.and_then(|hour| hour.warmth).or(day.high);
            ui.label(RichText::new(format!("{}C", degrees(warmth))).font(look.bold(50.0 / look.scale.sqrt())).color(look.ink));
            widgets::ink(ui, look, sky(code).1, 23.0, true);
        });
    });
    let mut about = format!("Up to {}, down to {} at night.", degrees(day.high), degrees(day.low));
    if let Some(feels) = hour.and_then(|hour| hour.feels) {
        about = format!("It feels like {}. {about}", degrees(Some(feels)));
    }
    widgets::ink(ui, look, &about, 19.0, false);
}

fn facts(ui: &mut Ui, look: &Look, day: &Day, place: &companion_core::weather::Place) {
    let is_today = day.date == today();
    let mut facts: Vec<(&str, String)> = Vec::new();
    let mut add = |name, value: Option<String>| facts.extend(value.map(|value| (name, value)));
    add("Chance of rain", day.chance.map(|chance| format!("{chance:.0}%")));
    add(if is_today { "Rain still to come" } else { "Rainfall" }, day.rain.map(|rain| Kind::Rain.shown(rain)));
    add("Wind", wind(day));
    add("Humidity", day.humidity.map(|humidity| format!("{humidity:.0}%")));
    if let Some((rise, set)) = sun(place, day.date) {
        add("Sunrise and sunset", Some(format!("{} and {}", clock(rise), clock(set))));
    }
    add("Daylight", Some(hours(daylight(place, day.date))));
    ui.spacing_mut().item_spacing.y = 3.0;
    for (name, value) in facts {
        ui.horizontal_wrapped(|ui| {
            widgets::ink(ui, look, &format!("{name}:"), 20.0, false);
            widgets::ink(ui, look, &value, 20.0, true);
        });
    }
}

/// The rest of today and tonight, every few hours.
fn next_hours(ui: &mut Ui, look: &Look, forecast: &Forecast, now: DateTime<Utc>) {
    let coming: Vec<&Hour> = forecast.hours.iter().filter(|hour| hour.time > now && hour.time.with_timezone(&Local).hour().is_multiple_of(3)).take(8).collect();
    if coming.is_empty() {
        return;
    }
    low_panel(ui, look, |ui| {
        let each = 92.0 * look.scale;
        let count = ((ui.available_width() / each) as usize).clamp(1, coming.len());
        let width = ui.available_width() / count as f32;
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal(|ui| {
            for hour in &coming[..count] {
                let time = hour.time.with_timezone(&Local);
                let when = time.format("%-I %p").to_string();
                let rain = hour.chance.map_or_else(String::new, |chance| format!("{chance:.0}% rain"));
                let picture = 40.0 * look.scale.min(1.3);
                let line = 24.0 * look.scale;
                let (rect, response) = ui.allocate_exact_size(vec2(width, picture + line * 3.0 + 6.0), Sense::hover());
                let said = format!("{when}: {}, {}, {}", sky(hour.code).1, degrees(hour.warmth), rain);
                response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &said));
                let middle = rect.center().x;
                let put = |text: &str, y: f32, bold: bool| {
                    let words = ui.painter().layout_no_wrap(text.to_owned(), if bold { look.bold(19.0) } else { look.text(17.0) }, look.ink);
                    ui.painter().galley(pos2(middle - words.size().x / 2.0, rect.top() + y), words, look.ink);
                };
                put(&when, 0.0, false);
                paint_sky(ui.painter(), Rect::from_min_size(pos2(middle - picture / 2.0, rect.top() + line), Vec2::splat(picture)), sky(hour.code).0, look);
                put(&degrees(hour.warmth), line + picture + 2.0, true);
                put(&rain, line * 2.0 + picture + 4.0, false);
            }
        });
    });
}

/// One of the days to come. Returns whether it was pressed.
fn day_card(ui: &mut Ui, look: &Look, day: &Day, width: f32) -> bool {
    let line = 23.0 * look.scale;
    let picture = 46.0 * look.scale.min(1.3);
    let (rect, response) = ui.allocate_exact_size(vec2(width, picture + line * 4.0 + 20.0), Sense::click());
    let words = sky(day.code).1;
    let rain = day.rain.map(|rain| Kind::Rain.shown(rain)).map_or_else(String::new, |rain| format!("{rain} rain"));
    let name = format!("{}. {words}, highest {}, lowest {}, {rain}", day.date.format("%A %-d %B"), degrees(day.high), degrees(day.low));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    ui.painter().rect(rect, 13.0, widgets::shade(look.surface, &response), Stroke::new(look.outline, look.ink), eframe::egui::StrokeKind::Inside);
    let middle = rect.center().x;
    let put = |text: &str, y: f32, size: f32, bold: bool| {
        // Made smaller only when a word would not fit.
        let lay = |size: f32| ui.painter().layout_no_wrap(text.to_owned(), if bold { look.bold(size) } else { look.text(size) }, look.ink);
        let words = lay(size);
        let words = if words.size().x > width - 12.0 { lay(size * (width - 12.0) / words.size().x) } else { words };
        ui.painter().galley(pos2(middle - words.size().x / 2.0, rect.top() + y), words, look.ink);
    };
    put(&day.date.format("%A").to_string(), 9.0, 19.0, true);
    paint_sky(ui.painter(), Rect::from_min_size(pos2(middle - picture / 2.0, rect.top() + 11.0 + line), Vec2::splat(picture)), sky(day.code).0, look);
    let y = 13.0 + line + picture;
    put(words, y, 17.0, false);
    put(&format!("{} / {}", degrees(day.high), degrees(day.low)), y + line, 21.0, true);
    put(&rain, y + line * 2.0 + 2.0, 17.0, false);
    widgets::focus_ring(ui, look, &response, 13.0);
    response.clicked()
}
