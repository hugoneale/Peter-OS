//! A month to press a day on. Used wherever a date is chosen.

use crate::{
    theme::Look,
    weather::month,
    widgets::{self},
};
use chrono::{Datelike, Duration, Months, NaiveDate};
use eframe::egui::{Color32, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

/// One month. Returns the day that was pressed. `marked` days have a dot, and
/// their names say why. Days after `last` can't be pressed.
pub fn month_of_days(ui: &mut Ui, look: &Look, shown: &mut NaiveDate, chosen: NaiveDate, last: Option<NaiveDate>, marked: &dyn Fn(NaiveDate) -> Option<&'static str>) -> Option<NaiveDate> {
    let (first, end) = month(*shown);
    let width = ui.available_width();
    ui.horizontal(|ui| {
        if widgets::small(ui, look, "‹ Month before", look.navigation, look.on_dark).clicked() {
            *shown = first.checked_sub_months(Months::new(1)).unwrap_or(first);
        }
        let more = last.is_none_or(|last| end < last);
        if ui.add_enabled_ui(more, |ui| widgets::small(ui, look, "Next month ›", look.navigation, look.on_dark)).inner.clicked() {
            *shown = first.checked_add_months(Months::new(1)).unwrap_or(first);
        }
    });
    ui.label(RichText::new(first.format("%B %Y").to_string()).font(look.title(23.0)).color(look.on_dark));
    let gap = 5.0;
    let cell = vec2(((width - 6.0 * gap) / 7.0).floor(), (40.0 * look.scale.sqrt()).max(40.0));
    let mut pressed = None;
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    ui.horizontal(|ui| {
        for name in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
            let (rect, _) = ui.allocate_exact_size(vec2(cell.x, 22.0 * look.scale), Sense::hover());
            let size = (17.0f32).min(cell.x / 2.6 / look.scale);
            let words = ui.painter().layout_no_wrap(name.into(), look.bold(size), look.on_dark_soft);
            ui.painter().galley(rect.center() - words.size() / 2.0, words, look.on_dark_soft);
        }
    });
    let mut date = first - Duration::days(i64::from(first.weekday().num_days_from_monday()));
    while date <= end {
        ui.horizontal(|ui| {
            for _ in 0..7 {
                let possible = date.month() == first.month() && last.is_none_or(|last| date <= last);
                let (rect, response) = ui.allocate_exact_size(cell, if possible { Sense::click() } else { Sense::hover() });
                if date.month() == first.month() {
                    let on = date == chosen;
                    let mark = marked(date);
                    let name = format!("{}{}", date.format("%A %-d %B %Y"), mark.map_or_else(String::new, |mark| format!(", {mark}")));
                    if possible {
                        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &name));
                    }
                    let fill = if on { look.accent } else if possible { look.surface } else { Color32::TRANSPARENT };
                    let ink = if on { look.on_accent } else if possible { look.ink } else { look.on_dark_soft };
                    ui.painter().rect(rect, 8.0, widgets::shade(fill, &response), Stroke::new(if on { 3.0 } else { 1.0 }, if on { look.on_dark } else { look.accent_soft }), StrokeKind::Inside);
                    let words = ui.painter().layout_no_wrap(date.day().to_string(), look.bold(20.0f32.min(cell.x / 1.6 / look.scale)), ink);
                    ui.painter().galley(rect.center() - words.size() / 2.0 - vec2(0.0, if mark.is_some() { 4.0 } else { 0.0 }), words, ink);
                    if mark.is_some() {
                        ui.painter().circle_filled(pos2(rect.center().x, rect.bottom() - 7.0), 3.5, ink);
                    }
                    widgets::focus_ring(ui, look, &response, 8.0);
                    if response.clicked() {
                        pressed = Some(date);
                    }
                }
                date += Duration::days(1);
            }
        });
    }
    pressed
}
