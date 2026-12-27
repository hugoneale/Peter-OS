//! The screen for a letter, a spreadsheet or slides. The engine draws
//! the document itself, and everything around it is here.

use crate::{
    app::App,
    layout,
    office::{After, icon_of},
    paper::{away, image, ready},
    sheets::Sheet,
    theme::Look,
    typing,
    web::key_name,
    widgets::{self, Icon, Style},
};
use companion_core::{
    browse::{Key, Mouse},
    files::{Item, Kind},
    office::{Act, Command, Layout, List, Place, Show as As, Side, Sort, Sum, Writing},
    words,
};
use companion_paper::Pdf;
use eframe::egui::{self, Align2, Color32, Context, CursorIcon, FontId, Id, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use image::RgbImage;
use std::{path::PathBuf, sync::mpsc::Receiver, time::Instant};

/// The pop-ups for the document that is open.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Tools {
    Letters,
    Lines,
    Add,
    Table,
    Picture,
    Size,
    Rows,
    Numbers,
    Answers,
    SheetName,
    Slide,
    Find,
    Spelling,
    More,
}

impl Tools {
    pub fn title(self) -> &'static str {
        match self {
            Self::Letters => "How the words look",
            Self::Lines => "Where the words go",
            Self::Add => "What would you like to add?",
            Self::Table => "How large a table?",
            Self::Picture => "Which picture?",
            Self::Size => "This picture or box",
            Self::Rows => "Rows and columns",
            Self::Numbers => "Numbers and sorting",
            Self::Answers => "Work something out",
            Self::SheetName => "What is this sheet called?",
            Self::Slide => "This slide",
            Self::Find => "Find some words",
            Self::Spelling => "Check spelling",
            Self::More => "More",
        }
    }
}

/// Slides on the whole screen.
pub struct Show {
    pdf: PathBuf,
    pages: usize,
    page: usize,
    drawing: Option<Receiver<(usize, Option<RgbImage>)>>,
    drawn: Option<(usize, egui::TextureHandle)>,
}

const COLOURS: [(&str, [u8; 3]); 8] = [
    ("Black", [0, 0, 0]),
    ("Dark blue", [16, 52, 120]),
    ("Green", [20, 100, 50]),
    ("Red", [176, 24, 24]),
    ("Purple", [100, 40, 130]),
    ("Brown", [120, 70, 20]),
    ("Orange", [190, 90, 0]),
    ("Grey", [90, 90, 90]),
];

const FILLS: [(&str, [u8; 3]); 5] = [("Yellow", [255, 242, 150]), ("Blue", [200, 226, 250]), ("Green", [208, 240, 208]), ("Pink", [252, 214, 224]), ("White", [255, 255, 255])];

/// A tool that may be on, which it says in more ways than its colour.
fn tool(ui: &mut Ui, look: &Look, name: &str, on: bool) -> bool {
    let (fill, ink) = look.accent_if(on);
    let shown = widgets::small_with(ui, look, on.then_some(Icon::Tick), name, fill, ink);
    shown.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    shown.clicked()
}

/// A name for a column: A to Z, then AA.
fn column_name(mut column: i64) -> String {
    let mut name = String::new();
    loop {
        name.insert(0, char::from(b'A' + (column % 26) as u8));
        column = column / 26 - 1;
        if column < 0 {
            return name;
        }
    }
}

/// What the marked boxes are called, with whole columns and rows by their own names.
fn boxes_name(name: &str) -> String {
    let Some((from, to)) = name.split_once(':') else { return format!("Box {name}") };
    let parts = |spot: &str| -> (String, String) { spot.chars().partition(char::is_ascii_alphabetic) };
    let (from, to) = (parts(from), parts(to));
    let whole = |kind: &str, from: &str, to: &str| if from == to { format!("{kind} {from}") } else { format!("{kind}s {from} to {to}") };
    match () {
        () if from.1 == "1" && to.1 == "1048576" => whole("Column", &from.0, &to.0),
        () if from.0 == "A" && to.0 == "XFD" => whole("Row", &from.1, &to.1),
        () => format!("Boxes {name}"),
    }
}

/// The columns or rows between two places: which, where it starts, and its size.
fn between(runs: &[(i64, i64)], from: f64, to: f64) -> Vec<(i64, f64, f64)> {
    let mut found = Vec::new();
    let (mut index, mut at) = (0, 0.0);
    for &(size, last) in runs {
        let size = size as f64;
        if size > 0.0 {
            let whole = (last - index + 1) as f64 * size;
            if at + whole > from {
                // Straight to the first that shows.
                let skip = ((from - at) / size).floor().max(0.0);
                let (mut index, mut at) = (index + skip as i64, at + skip * size);
                while index <= last && at < to && found.len() < 400 {
                    found.push((index, at, size));
                    index += 1;
                    at += size;
                }
            }
            at += whole;
        }
        index = last + 1;
        if at >= to {
            break;
        }
    }
    found
}

const BAR: f32 = 26.0;

/// A thick scroll bar that is always there when it is needed. Returns the new
/// place, in the document's own measure.
fn scroll_bar(ui: &mut Ui, look: &Look, rect: Rect, across: bool, at: f64, shown: f64, whole: f64) -> Option<f64> {
    let name = if across { "Move across the document" } else { "Move up and down the document" };
    let response = ui.interact(rect, Id::unique(("document bar", across)), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::slider(true, at / (whole - shown).max(1.0) * 100.0, name));
    let painter = ui.painter();
    painter.rect(rect, 8.0, look.navigation, Stroke::new(1.5, look.accent_soft), StrokeKind::Inside);
    let length = if across { rect.width() } else { rect.height() };
    let size = ((shown / whole) as f32 * length).max(56.0).min(length);
    let start = (at / (whole - shown).max(1.0)) as f32 * (length - size);
    let handle = if across { Rect::from_min_size(rect.min + vec2(start, 0.0), vec2(size, rect.height())) } else { Rect::from_min_size(rect.min + vec2(0.0, start), vec2(rect.width(), size)) };
    painter.rect(handle.shrink(3.0), 7.0, widgets::shade(look.accent_faint, &response), Stroke::new(1.5, look.ink), StrokeKind::Inside);
    widgets::focus_ring(ui, look, &response, 8.0);
    let pointer = response.interact_pointer_pos().filter(|_| response.is_pointer_button_down_on() || response.clicked())?;
    let along = if across { pointer.x - rect.left() } else { pointer.y - rect.top() };
    // The place that was pressed stays under the hand.
    let held = Id::unique(("document bar held", across));
    let grip = ui.data_mut(|data| {
        if response.drag_started() || response.clicked() || ui.input(|i| i.pointer.any_pressed()) {
            let inside = along - start;
            data.insert_temp(held, if (0.0..=size).contains(&inside) { inside } else { size / 2.0 });
        }
        data.get_temp::<f32>(held).unwrap_or(size / 2.0)
    });
    Some(f64::from(((along - grip) / (length - size).max(1.0)).clamp(0.0, 1.0)) * (whole - shown).max(0.0))
}

impl App {
    pub fn work_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        self.work_heading(ui);
        if !self.desk.work.as_ref().is_some_and(|work| work.opened) {
            if self.desk.work.is_some() {
                widgets::words(ui, &look, "One moment…");
            }
            return;
        }
        self.work_tools(ui);
        self.box_line(ui);
        // The last line has the words to finish with, or the sheets, or the slides.
        let last = 56.0 * look.scale.sqrt();
        let area = ui.available_rect_before_wrap();
        let area = Rect::from_min_max(area.min, pos2(area.right() - 20.0, area.bottom() - last));
        self.work_view(ui, area, &ctx);
        ui.advance_cursor_after_rect(area);
        self.last_line(ui);
    }

    fn work_heading(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let speaking = self.is_speaking();
        let Some(work) = &self.desk.work else { return };
        let state = if work.trouble {
            "Not saved yet. Please leave this open."
        } else if work.changed.is_some() || work.saving {
            "Saving…"
        } else if work.path.exists() {
            "Saved"
        } else {
            "Saves by itself"
        };
        let (title, undo, redo) = (work.title.clone(), work.now.undo, work.now.redo);
        let mut finish = false;
        ui.horizontal_wrapped(|ui| {
            ui.set_row_height(46.0);
            let short: String = title.chars().take(20).collect();
            let short = if short == title { short } else { format!("{short}…") };
            let name = ui.label(egui::RichText::new(short).font(look.title(26.0)).color(look.on_dark));
            ctx.accesskit_node_builder(name.id, |node| {
                node.set_role(egui::accesskit::Role::Heading);
                node.set_label(title.as_str());
            });
            finish = widgets::small(ui, &look, "Finish", look.accent, look.on_accent).clicked();
            if undo && widgets::small(ui, &look, "Undo", look.navigation, look.on_dark).clicked() {
                self.desk.change(Act::Undo);
            }
            if redo && widgets::small(ui, &look, "Do again", look.navigation, look.on_dark).clicked() {
                self.desk.change(Act::Redo);
            }
            if speaking {
                if widgets::small(ui, &look, "Stop reading", look.navigation, look.on_dark).clicked() {
                    self.stop_speaking();
                }
            } else if widgets::small(ui, &look, "Read it to me", look.navigation, look.on_dark).clicked() {
                self.after_saving(After::Read);
            }
            if widgets::small(ui, &look, "Print", look.navigation, look.on_dark).clicked() {
                self.after_saving(After::Print);
                self.say("I am getting the pages ready.");
            }
            if widgets::small(ui, &look, "More…", look.navigation, look.on_dark).clicked() {
                self.open_sheet(Sheet::Work(Tools::More));
            }
            ui.label(egui::RichText::new(state).font(look.text(17.0)).color(look.on_dark_soft));
        });
        if finish && !self.stays_for_work(&ctx) {
            self.close_work();
            self.look_for_files(&ctx);
            self.say(format!("“{title}” is saved. You can find it in Documents."));
        }
    }

    fn work_tools(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(work) = &self.desk.work else { return };
        let sort = work.sort;
        let on = [("Bold", work.now.bold, Act::Bold), ("Italic", work.now.italic, Act::Italic), ("Underline", work.now.underline, Act::Underline)];
        let (in_table, chosen) = (work.now.table.is_some(), work.object.is_some());
        let mut open = None;
        ui.horizontal_wrapped(|ui| {
            for (name, on, act) in on {
                if (sort == Sort::Words || name == "Bold") && tool(ui, &look, name, on) {
                    self.desk.change(act);
                }
            }
            if tool(ui, &look, "Letters…", false) {
                open = Some(Tools::Letters);
            }
            match sort {
                Sort::Words => {
                    for (name, tools) in [("Lines…", Tools::Lines), ("Add…", Tools::Add)] {
                        if tool(ui, &look, name, false) {
                            open = Some(tools);
                        }
                    }
                }
                Sort::Sheet => {
                    if tool(ui, &look, "Add up", false) {
                        self.desk.change(Act::Sum(Sum::Total));
                    }
                    for (name, tools) in [("Work out…", Tools::Answers), ("Rows…", Tools::Rows), ("Numbers…", Tools::Numbers)] {
                        if tool(ui, &look, name, false) {
                            open = Some(tools);
                        }
                    }
                }
                Sort::Slides => {
                    if tool(ui, &look, "New slide", false) {
                        self.desk.change(Act::NewSlide);
                    }
                    for (name, tools) in [("Lines…", Tools::Lines), ("Add…", Tools::Add)] {
                        if tool(ui, &look, name, false) {
                            open = Some(tools);
                        }
                    }
                    if tool(ui, &look, "This slide…", false) {
                        open = Some(Tools::Slide);
                    }
                    if widgets::small(ui, &look, "Show them large", look.accent, look.on_accent).clicked() {
                        self.after_saving(After::Show);
                        self.say("I am getting your slides ready.");
                    }
                }
            }
            if in_table && tool(ui, &look, "Table…", false) {
                open = Some(Tools::Rows);
            }
            if chosen && tool(ui, &look, "Its size…", false) {
                open = Some(Tools::Size);
            }
            if sort != Sort::Slides && tool(ui, &look, "Spelling…", false) {
                self.start_spelling();
                open = Some(Tools::Spelling);
            }
            if sort != Sort::Slides && tool(ui, &look, "Larger", false) {
                self.zoom_work(1.2);
            }
            if sort != Sort::Slides && tool(ui, &look, "Smaller", false) {
                self.zoom_work(1.0 / 1.2);
            }
        });
        if let Some(tools) = open {
            self.open_sheet(Sheet::Work(tools));
        }
    }

    fn start_spelling(&mut self) {
        self.save_work();
        if let Some(work) = &mut self.desk.work {
            work.mistake = 0;
        }
    }

    fn zoom_work(&mut self, by: f32) {
        if let Some(work) = &mut self.desk.work {
            work.zoom = (work.zoom * by).clamp(0.4, 4.0);
            work.follow = true;
        }
    }

    /// Above a spreadsheet: which box is being used, and all that it holds.
    fn box_line(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(work) = self.desk.work.as_mut().filter(|work| work.sort == Sort::Sheet) else { return };
        let mut text = work.holds.clone().unwrap_or_else(|| work.cell.2.clone());
        let mut done = false;
        let name = boxes_name(&work.cell.1);
        ui.horizontal(|ui| {
            ui.set_row_height(44.0);
            let label = ui.label(egui::RichText::new(&name).font(look.bold(20.0)).color(look.on_dark));
            let id = Id::unique("what the box holds");
            let edit = egui::TextEdit::singleline(&mut text).id(id).font(look.text(20.0)).text_color(look.ink).background_color(look.surface).margin(egui::Margin::symmetric(12, 9)).desired_width(ui.available_width() - 60.0);
            let shown = ui.add(edit).labelled_by(label.id);
            widgets::box_edge(ui, &look, &shown);
            if shown.changed() {
                work.holds = Some(text.clone());
            }
            done = shown.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && work.holds.is_some();
        });
        if done {
            work.holds = None;
            self.desk.change(Act::PutIn(text));
        }
    }

    fn work_view(&mut self, ui: &mut Ui, area: Rect, ctx: &Context) {
        let look = self.look;
        let ppp = f64::from(ctx.pixels_per_point());
        let Some(work) = &mut self.desk.work else { return };
        let sheet = work.sort == Sort::Sheet;
        // Names along the top and the side of a spreadsheet, as everybody knows them.
        let (side, top) = if sheet { (52.0 * look.scale.sqrt(), 32.0 * look.scale.sqrt()) } else { (0.0, 0.0) };
        let inside = Rect::from_min_max(area.min + vec2(side, top), area.max - vec2(BAR + 6.0, 0.0));
        let [width, height] = work.size;
        let fit = match work.sort {
            Sort::Words => (width / f64::from(inside.width())).max(9.5),
            Sort::Sheet => 12.5 / f64::from(look.scale),
            Sort::Slides => (width / f64::from(inside.width())).max(height / f64::from(inside.height())),
        };
        // How many twips go into a point of the screen, and into a real pixel.
        let twips = (fit / f64::from(work.zoom)).clamp(1.5, 80.0);
        let scale = twips / ppp;
        let across = !sheet && width / twips > f64::from(inside.width()) + 1.0 || sheet;
        let inside = if across { inside.with_max_y(inside.bottom() - BAR - 6.0) } else { inside };
        let shown = [f64::from(inside.width()) * twips, f64::from(inside.height()) * twips];
        // A spreadsheet always has more room at its end.
        let whole = if sheet { [width.max(work.left + shown[0] * 1.5), height.max(work.top + shown[1] * 1.5)] } else { [width, height] };
        let furthest = [(whole[0] - shown[0]).max(0.0), (whole[1] - shown[1]).max(0.0)];

        if std::mem::take(&mut work.follow) || work.typing && work.sort != Sort::Slides {
            let place = if sheet { work.cell.0 } else { work.cursor.or(work.selected.first().copied()) };
            if let Some([x, y, w, h]) = place.map(|place| place.map(|part| part as f64)) {
                let near = 240.0;
                for (at, from, size, shown) in [(&mut work.left, x, w, shown[0]), (&mut work.top, y, h, shown[1])] {
                    if from < *at + near {
                        *at = from - near;
                    } else if from + size > *at + shown - near {
                        *at = from + size - shown + near;
                    }
                }
            }
        }

        let page = ui.interact(inside, Id::unique("the document"), Sense::click_and_drag());
        if page.hovered() {
            let moved = ctx.input(|i| i.smooth_scroll_delta());
            work.left -= f64::from(moved.x) * twips;
            work.top -= f64::from(moved.y) * twips;
        }
        // Marking goes on past the edge.
        if page.dragged()
            && let Some(at) = ctx.pointer_latest_pos()
        {
            let past = (at.y - inside.bottom()).max(0.0) - (inside.top() - at.y).max(0.0);
            if past != 0.0 && (work.object.is_none() || sheet) {
                work.top += f64::from(past.clamp(-60.0, 60.0)) * twips * 0.3;
                ctx.request_repaint();
            }
        }
        let bar = Rect::from_min_max(pos2(area.right() - BAR, inside.top()), pos2(area.right(), inside.bottom()));
        if furthest[1] > 1.0
            && let Some(to) = scroll_bar(ui, &look, bar, false, work.top.clamp(0.0, furthest[1]), shown[1], whole[1])
        {
            work.top = to;
        }
        if across && furthest[0] > 1.0 {
            let bar = Rect::from_min_max(pos2(inside.left(), area.bottom() - BAR), pos2(inside.right(), area.bottom()));
            if let Some(to) = scroll_bar(ui, &look, bar, true, work.left.clamp(0.0, furthest[0]), shown[0], whole[0]) {
                work.left = to;
            }
        }
        work.left = work.left.clamp(0.0, furthest[0]);
        work.top = work.top.clamp(0.0, furthest[1]);
        if sheet {
            // Always from the edge of a box, as people know it.
            let edge = |runs: &[(i64, i64)], at: f64| between(runs, at, at + 1.0).first().map_or(at, |(_, start, size)| if at - start > size / 2.0 { start + size } else { *start });
            if !page.dragged() {
                (work.left, work.top) = (edge(&work.columns, work.left), edge(&work.rows, work.top));
            }
        }

        // Only the part that has a document on it, in the middle when it is small.
        let used = vec2((((width - work.left) / twips) as f32).min(inside.width()), (((height - work.top) / twips) as f32).min(inside.height()));
        let used = if sheet { inside.size() } else { used.max(vec2(1.0, 1.0)) };
        let page_area = Rect::from_min_size(pos2(inside.left() + (inside.width() - used.x) / 2.0, inside.top()), used);
        let origin = page_area.min;
        let pixels = |points: f32| ((f64::from(points) * ppp).round() as u32).max(1);
        let show = Command::Show { width: pixels(used.x), height: pixels(used.y), left: work.left as i64, top: work.top as i64, scale };
        let (left, top_) = (work.left, work.top);
        let place = move |x: f64, y: f64| origin + vec2(((x - left) / twips) as f32, ((y - top_) / twips) as f32);
        let on_screen = move |[x, y, w, h]: Place| Rect::from_min_max(place(x as f64, y as f64), place((x + w) as f64, (y + h) as f64));

        let painter = ui.painter_at(page_area);
        painter.rect_filled(page_area, 0.0, Color32::WHITE);
        if let Some((picture, drawn)) = &self.desk.picture {
            // While a newer one is on its way, the last one is moved to its place.
            let size = picture.resolution_vec2();
            let corner = place(drawn.left, drawn.top);
            let grown = (drawn.scale / twips) as f32;
            let area = Rect::from_min_size(corner, size * grown);
            painter.image(picture.id(), area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let marked = look.warning.gamma_multiply(0.35);
        for place in &work.selected {
            painter.rect_filled(on_screen(*place), 0.0, marked);
        }
        if let Some(place) = work.object {
            let rect = on_screen(place);
            painter.rect_stroke(rect, 0.0, Stroke::new(3.0, look.good), StrokeKind::Outside);
            for corner in [rect.left_top(), rect.right_top(), rect.left_bottom(), rect.right_bottom()] {
                painter.rect(Rect::from_center_size(corner, vec2(16.0, 16.0)), 3.0, Color32::WHITE, Stroke::new(3.0, look.good), StrokeKind::Middle);
            }
        }
        if let Some(place) = work.cell.0.filter(|_| sheet) {
            painter.rect_stroke(on_screen(place).expand(1.0), 2.0, Stroke::new(4.0, Color32::from_rgb(20, 100, 60)), StrokeKind::Middle);
        }
        if let Some(place) = work.cursor.filter(|_| page.has_focus()) {
            // Thicker than usual, so that it can be found.
            let rect = on_screen(place);
            painter.rect_filled(Rect::from_min_max(rect.min - vec2(1.0, 1.0), pos2(rect.left() + 2.5, rect.bottom() + 1.0)), 1.0, Color32::from_rgb(170, 20, 20));
        }
        if page.has_focus() {
            ui.painter().rect_stroke(page_area, 0.0, Stroke::new(3.0, look.warning), StrokeKind::Outside);
        }

        // Read out as it changes: the box, or the line with the cursor.
        let words = match work.sort {
            _ if !work.said.is_empty() => work.said.clone(),
            Sort::Sheet => format!("Box {}. {}", work.cell.1, if work.cell.2.is_empty() { "Empty" } else { &work.cell.2 }),
            _ if work.line.0.is_empty() => "An empty line".to_owned(),
            _ => work.line.0.clone(),
        };
        page.widget_info(|| WidgetInfo::labeled(Role::Document, true, "Your document"));
        ctx.accesskit_node_builder(page.id, |node| {
            node.set_value(words.as_str());
            node.set_description("Press Ctrl and Tab to go to the buttons");
            node.set_live(egui::accesskit::Live::Polite);
        });

        let headings = sheet.then(|| (between(&work.columns, left, left + shown[0]), between(&work.rows, top_, top_ + shown[1]), work.cell.1.clone()));
        if work.ready > 0 && self.dialog.is_none() && self.sheets.is_empty() && self.printing.is_none() {
            work.ready -= 1;
            page.request_focus();
            ctx.request_repaint();
        }
        if self.desk.shown.as_ref() != Some(&show) {
            self.desk.tell(&show);
            self.desk.shown = Some(show);
        }
        if let Some((columns, rows, here)) = headings {
            self.headings(ui, &look, area, inside, &columns, &rows, &here, place);
        }
        let to_document = move |at: egui::Pos2| ((left + f64::from(at.x - origin.x) * twips) as i64, (top_ + f64::from(at.y - origin.y) * twips) as i64);
        self.work_mouse(&page, page_area, ctx, to_document);
        self.work_keys(&page, ctx);
    }

    #[allow(clippy::too_many_arguments)]
    fn headings(&mut self, ui: &mut Ui, look: &Look, area: Rect, inside: Rect, columns: &[(i64, f64, f64)], rows: &[(i64, f64, f64)], here: &str, place: impl Fn(f64, f64) -> egui::Pos2) {
        let font = FontId::new(17.0 * look.scale.sqrt(), look.bold(17.0).family);
        let across = Rect::from_min_max(pos2(inside.left(), area.top()), pos2(inside.right(), inside.top()));
        let down = Rect::from_min_max(pos2(area.left(), inside.top()), pos2(inside.left(), inside.bottom()));
        let letters: String = here.chars().take_while(char::is_ascii_alphabetic).collect();
        let digits: String = here.chars().skip(letters.len()).take_while(char::is_ascii_digit).collect();
        let mut pick = None;
        for (strip, list, is_column) in [(across, columns, true), (down, rows, false)] {
            for &(index, start, size) in list {
                let (from, to) = if is_column { (place(start, 0.0).x, place(start + size, 0.0).x) } else { (place(0.0, start).y, place(0.0, start + size).y) };
                let rect = if is_column { Rect::from_min_max(pos2(from, strip.top()), pos2(to, strip.bottom())) } else { Rect::from_min_max(pos2(strip.left(), from), pos2(strip.right(), to)) };
                let rect = rect.intersect(strip);
                if rect.width() < 4.0 || rect.height() < 4.0 {
                    continue;
                }
                let name = if is_column { column_name(index) } else { (index + 1).to_string() };
                let on = name == if is_column { &letters } else { &digits }.as_str();
                let response = ui.interact(rect, Id::unique(("heading", is_column, index)), Sense::CLICK);
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{} {name}", if is_column { "Column" } else { "Row" })));
                ui.painter().rect(rect, 0.0, widgets::shade(if on { look.accent } else { look.surface }, &response), Stroke::new(1.0, look.ink_soft), StrokeKind::Inside);
                ui.painter().with_clip_rect(rect).text(rect.center(), Align2::CENTER_CENTER, &name, font.clone(), if on { look.on_accent } else { look.ink });
                if response.clicked() {
                    pick = Some((is_column, index));
                }
            }
        }
        if let Some((is_column, index)) = pick {
            let index = index as u32;
            self.desk.run(if is_column { Act::PickColumn(index) } else { Act::PickRow(index) });
        }
    }

    fn work_mouse(&mut self, page: &egui::Response, area: Rect, ctx: &Context, place: impl Fn(egui::Pos2) -> (i64, i64)) {
        if !(page.contains_pointer() || page.is_pointer_button_down_on()) {
            return;
        }
        let Some(work) = &mut self.desk.work else { return };
        let over_object = ctx.pointer_latest_pos().is_some_and(|at| {
            let (x, y) = place(at);
            work.object.is_some_and(|[left, top, w, h]| (left..left + w).contains(&x) && (top..top + h).contains(&y))
        });
        ctx.set_cursor_icon(if work.sort == Sort::Sheet { CursorIcon::Cell } else if over_object { CursorIcon::Move } else { CursorIcon::Text });
        let mut commands = Vec::new();
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers, .. } if !pressed || area.contains(pos) => {
                    let (x, y) = place(pos);
                    let id = Id::unique("document presses");
                    if pressed {
                        page.request_focus();
                        work.typing = false;
                        // Pressed twice for a word, and three times for a line.
                        let last: Option<(Instant, egui::Pos2, i32)> = ctx.data(|data| data.get_temp(id));
                        let count = last.filter(|(at, was, _)| at.elapsed().as_millis() < 700 && was.distance(pos) < 12.0).map_or(1, |(_, _, count)| count % 3 + 1);
                        ctx.data_mut(|data| data.insert_temp(id, (Instant::now(), pos, count)));
                    } else if work.object.is_some() {
                        // A picture may have been moved.
                        work.changed = Some(Instant::now());
                    }
                    let count = ctx.data(|data| data.get_temp::<(Instant, egui::Pos2, i32)>(id)).map_or(1, |(_, _, count)| count);
                    commands.push(Command::Mouse { x, y, what: if pressed { Mouse::Press } else { Mouse::Release }, count, shift: modifiers.shift });
                }
                egui::Event::PointerMoved(at) => {
                    let (x, y) = place(at);
                    let held = i32::from(ctx.input(|i| i.pointer.primary_down()));
                    if held == 1 && page.is_pointer_button_down_on() {
                        commands.push(Command::Mouse { x, y, what: Mouse::Move, count: held, shift: false });
                    }
                }
                _ => {}
            }
        }
        for command in commands {
            self.desk.tell(&command);
        }
    }

    fn work_keys(&mut self, page: &egui::Response, ctx: &Context) {
        if !page.has_focus() || self.dialog.is_some() || !self.sheets.is_empty() {
            return;
        }
        ctx.memory_mut(|memory| {
            memory.set_focus_lock_filter(page.id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true });
        });
        let offered = self.finishing(ctx).into_iter().next();
        let mut used_tab = false;
        for event in ctx.input(|i| i.events.clone()) {
            let mut changes = true;
            match event {
                egui::Event::Text(text) | egui::Event::Ime(egui::ImeEvent::Commit(text)) => self.desk.tell(&Command::Type(text)),
                egui::Event::Copy => {
                    self.desk.tell(&Command::Copy);
                    changes = false;
                }
                egui::Event::Cut => {
                    self.desk.tell(&Command::Copy);
                    self.send_key("Delete", false);
                }
                egui::Event::Paste(text) => self.desk.tell(&Command::Paste(text)),
                egui::Event::Key { key: egui::Key::Tab, pressed: true, modifiers, .. } if modifiers.ctrl => {
                    page.surrender_focus();
                    ctx.memory_mut(|memory| memory.move_focus(if modifiers.shift { egui::FocusDirection::Previous } else { egui::FocusDirection::Next }));
                    return;
                }
                egui::Event::Key { key: egui::Key::Tab, pressed, modifiers, .. } if !modifiers.shift && (offered.is_some() || used_tab) => {
                    if pressed && let Some(word) = &offered {
                        self.finish_word(word);
                        used_tab = true;
                    }
                    continue;
                }
                egui::Event::Key { key, pressed, modifiers, .. } if modifiers.ctrl && key.name().len() == 1 => {
                    use egui::Key as K;
                    let act = match key {
                        K::B => Act::Bold,
                        K::I => Act::Italic,
                        K::U => Act::Underline,
                        K::Z if modifiers.shift => Act::Redo,
                        K::Z => Act::Undo,
                        K::Y => Act::Redo,
                        K::A => Act::MarkAll,
                        K::F if pressed => {
                            self.open_sheet(Sheet::Work(Tools::Find));
                            return;
                        }
                        K::P if pressed => {
                            self.after_saving(After::Print);
                            return;
                        }
                        _ => continue,
                    };
                    if !pressed {
                        continue;
                    }
                    if key == K::A { self.desk.run(act) } else { self.desk.change(act) }
                    changes = false;
                }
                egui::Event::Key { key: egui::Key::F9, pressed: true, .. } => {
                    self.where_am_i();
                    continue;
                }
                // Changes what is in a box, as in other spreadsheets.
                egui::Event::Key { key: egui::Key::F2, pressed: true, .. } if self.desk.work.as_ref().is_some_and(|work| work.sort == Sort::Sheet) => {
                    ctx.memory_mut(|memory| memory.request_focus(Id::unique("what the box holds")));
                    return;
                }
                egui::Event::Key { key: key @ (egui::Key::PageUp | egui::Key::PageDown), pressed: true, modifiers, .. } if modifiers.ctrl => {
                    if let Some(work) = self.desk.work.as_ref().filter(|work| work.sort != Sort::Words) {
                        let to = (work.part + if key == egui::Key::PageUp { -1 } else { 1 }).clamp(0, work.parts.len() as i32 - 1);
                        self.desk.tell(&Command::Part(to));
                    }
                    continue;
                }
                egui::Event::Key { key, pressed, modifiers, .. } => {
                    let Some(name) = key_name(key, false) else { continue };
                    if modifiers.alt {
                        continue;
                    }
                    self.desk.tell(&Command::Key(Key { name: name.clone(), down: pressed, ctrl: modifiers.ctrl, shift: modifiers.shift, alt: false }));
                    if !pressed {
                        continue;
                    }
                    changes = matches!(name.as_str(), "Return" | "BackSpace" | "Delete" | "Tab");
                    if !changes && let Some(work) = &mut self.desk.work {
                        (work.typing, work.follow) = (false, true);
                    }
                }
                _ => continue,
            }
            if let Some(work) = &mut self.desk.work {
                if changes {
                    work.touched();
                    (work.typing, work.waiting) = (true, true);
                }
            }
        }
    }

    /// Says where the cursor is, or what is marked.
    fn where_am_i(&mut self) {
        if let Some(work) = &mut self.desk.work {
            work.asked = true;
            self.desk.tell(&Command::Where);
        }
    }

    fn send_key(&mut self, name: &str, shift: bool) {
        for down in [true, false] {
            self.desk.tell(&Command::Key(Key { name: name.into(), down, ctrl: false, shift, alt: false }));
        }
    }

    /// The words that could finish the one being typed.
    fn finishing(&self, ctx: &Context) -> Vec<String> {
        let Some(work) = self.desk.work.as_ref().filter(|work| work.typing && work.sort != Sort::Sheet && self.settings.typing.words) else { return Vec::new() };
        let before: String = work.line.0.chars().take(work.line.1).collect();
        let begun = &before[words::beginning(&before)..];
        // Only the end can be added here, so the start has to be the same.
        typing::offered(ctx, &before).iter().filter(|word| !begun.is_empty() && word.len() > begun.len() && word.starts_with(begun)).cloned().collect()
    }

    fn finish_word(&mut self, word: &str) {
        let Some(work) = self.desk.work.as_mut().filter(|work| !work.waiting) else { return };
        let before: String = work.line.0.chars().take(work.line.1).collect();
        let begun = before.len() - words::beginning(&before);
        let Some(rest) = word.get(begun..) else { return };
        work.touched();
        work.ready = 3;
        self.desk.tell(&Command::Type(format!("{rest} ")));
    }

    fn last_line(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(work) = &self.desk.work else { return };
        let (part, count) = (work.part, work.parts.len());
        match work.sort {
            Sort::Slides if count > 1 => {
                let mut page = part.max(0) as usize;
                ui.horizontal_wrapped(|ui| {
                    ui.set_row_height(44.0);
                    if page > 0 && widgets::small(ui, &look, "‹ Slide before", look.navigation, look.on_dark).clicked() {
                        page -= 1;
                    }
                    ui.label(egui::RichText::new(format!("Slide {} of {count}", part + 1)).font(look.bold(19.0)).color(look.on_dark));
                    if (part as usize) + 1 < count && widgets::small(ui, &look, "Next slide ›", look.navigation, look.on_dark).clicked() {
                        page += 1;
                    }
                });
                if page as i32 != part {
                    self.desk.tell(&Command::Part(page as i32));
                }
                return;
            }
            Sort::Sheet => {
                let parts = work.parts.clone();
                let mut go = None;
                // Those on both sides of the one in use, when there are many.
                let first = (part.max(0) as usize).saturating_sub(2).min(parts.len().saturating_sub(5));
                ui.horizontal(|ui| {
                    if first > 0 && tool(ui, &look, "‹ Before", false) {
                        go = Some(part - 1);
                    }
                    if first + 5 < parts.len() && tool(ui, &look, "Next ›", false) {
                        go = Some(part + 1);
                    }
                    for (index, name) in parts.iter().enumerate().skip(first).take(5) {
                        if tool(ui, &look, name, index as i32 == part) && index as i32 != part {
                            go = Some(index as i32);
                        }
                    }
                });
                if let Some(go) = go {
                    self.desk.tell(&Command::Part(go));
                }
                return;
            }
            _ => {}
        }
        let offered = self.finishing(&ctx);
        if offered.is_empty() {
            let words = match work.sort {
                Sort::Slides => "Press twice on some words to change them, or press Tab and then Enter.".to_owned(),
                _ if work.page.1 > 1 => format!("Page {} of {}. Everything saves by itself.", work.page.0, work.page.1),
                _ => "Press on the page and type. Everything saves by itself.".to_owned(),
            };
            return widgets::words(ui, &look, &words);
        }
        ui.horizontal(|ui| {
            for (index, word) in offered.iter().enumerate().take(5) {
                if typing::chip(ui, &look, word, index == 0).clicked() {
                    self.finish_word(word);
                }
            }
        });
    }

    // ---- Pop-ups ----------------------------------------------------------

    pub fn new_work_sheet(&mut self, ui: &mut Ui, sort: Sort) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let width = ui.available_width() - 4.0;
        let named = widgets::wording(ui, &look, "Its name, such as “Garden club”. You can leave this empty", &mut self.desk.name, width, true);
        if std::mem::take(&mut self.desk.asking) {
            named.request_focus();
        }
        let enter = named.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if widgets::button(ui, &look, Some(icon_of(sort)), "Start", Style::Main).clicked() || enter {
            self.new_work(sort, &ctx);
        }
    }

    /// Several choices as buttons in rows. Returns the one that was pressed.
    fn picked(ui: &mut Ui, look: &Look, title: &str, choices: &[&str]) -> Option<usize> {
        let mut picked = None;
        widgets::subheading(ui, look, title);
        ui.horizontal_wrapped(|ui| {
            for (index, name) in choices.iter().enumerate() {
                if widgets::small(ui, look, name, look.surface, look.ink).clicked() {
                    picked = Some(index);
                }
            }
        });
        picked
    }

    /// Colours as squares with their names.
    fn colours(ui: &mut Ui, look: &Look, title: &str, choices: &[(&str, [u8; 3])]) -> Option<[u8; 3]> {
        let mut picked = None;
        widgets::subheading(ui, look, title);
        ui.horizontal_wrapped(|ui| {
            for (name, [red, green, blue]) in choices {
                let colour = Color32::from_rgb(*red, *green, *blue);
                let ink = if u32::from(*red) + u32::from(*green) + u32::from(*blue) > 420 { Color32::BLACK } else { Color32::WHITE };
                if widgets::small(ui, look, name, colour, ink).clicked() {
                    picked = Some([*red, *green, *blue]);
                }
            }
        });
        picked
    }

    pub fn work_sheet(&mut self, ui: &mut Ui, tools: Tools) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(sort) = self.desk.work.as_ref().map(|work| work.sort) else { return self.close_sheets(&ctx) };
        let mut done = false;
        match tools {
            Tools::Letters => {
                if sort != Sort::Sheet && let Some(pick) = Self::picked(ui, &look, "What is it?", &["Title", "Heading", "Ordinary writing"]) {
                    self.desk.change(Act::Writing([Writing::Title, Writing::Heading, Writing::Ordinary][pick]));
                    done = true;
                }
                const SIZES: [(&str, f64); 7] = [("12", 12.0), ("14", 14.0), ("18", 18.0), ("22", 22.0), ("28", 28.0), ("36", 36.0), ("48", 48.0)];
                if let Some(pick) = Self::picked(ui, &look, "How large?", &SIZES.map(|(name, _)| name)) {
                    self.desk.change(Act::Size(SIZES[pick].1));
                    done = true;
                }
                if let Some(pick) = Self::picked(ui, &look, "Which letters?", &["Clear", "Like a book", "Like a typewriter"]) {
                    let name = ["Liberation Sans", "Liberation Serif", "Liberation Mono"][pick];
                    self.desk.change(Act::Font(name.into()));
                    done = true;
                }
                if let Some(colour) = Self::colours(ui, &look, "What colour?", &COLOURS) {
                    self.desk.change(Act::Colour(colour));
                    done = true;
                }
                widgets::words(ui, &look, if sort == Sort::Sheet { "This changes the boxes you have marked." } else { "This changes the words you have marked, or the ones you type next." });
            }
            Tools::Lines => {
                if let Some(pick) = Self::picked(ui, &look, "Where on the page?", &["At the left", "In the middle", "At the right"]) {
                    self.desk.change(Act::Side([Side::Left, Side::Middle, Side::Right][pick]));
                    done = true;
                }
                if let Some(pick) = Self::picked(ui, &look, "A list", &["With dots", "With numbers", "No list"]) {
                    self.desk.change(Act::List([List::Dots, List::Numbers, List::None][pick]));
                    done = true;
                }
                if let Some(pick) = Self::picked(ui, &look, "Room between the lines", &["Close", "Some room", "Double"]) {
                    self.desk.change(Act::Apart([1.0, 1.5, 2.0][pick]));
                    done = true;
                }
            }
            Tools::Add => match Self::picked(ui, &look, "Where the cursor is", if sort == Sort::Slides { &["A picture", "A table", "Today’s date", "A new box of words"] } else { &["A picture", "A table", "Today’s date", "A new page", "A line across"] }) {
                Some(0) => self.open_sheet(Sheet::Work(Tools::Picture)),
                Some(1) => self.open_sheet(Sheet::Work(Tools::Table)),
                Some(2) => {
                    self.desk.tell(&Command::Type(companion_core::intent::today().format("%-d %B %Y").to_string()));
                    done = true;
                }
                Some(3) => {
                    self.desk.change(if sort == Sort::Slides { Act::NewBox } else { Act::NewPage });
                    done = true;
                }
                Some(4) => {
                    self.desk.change(Act::LineAcross);
                    done = true;
                }
                _ => {}
            },
            Tools::Table => {
                const SIZES: [(&str, usize, usize); 6] = [("2 across, 3 down", 2, 3), ("2 across, 6 down", 2, 6), ("3 across, 4 down", 3, 4), ("3 across, 8 down", 3, 8), ("4 across, 6 down", 4, 6), ("7 across, 5 down, like a month", 7, 5)];
                if let Some(pick) = Self::picked(ui, &look, "You can press Tab at the end for one more row", &SIZES.map(|(name, ..)| name)) {
                    self.desk.change(Act::Table { across: SIZES[pick].1, down: SIZES[pick].2 });
                    done = true;
                }
            }
            Tools::Picture => self.choose_picture(ui, &ctx),
            Tools::Size => {
                if let Some(pick) = Self::picked(ui, &look, "How large?", &["Larger", "Smaller", "Take it out"]) {
                    match pick {
                        2 => {
                            self.send_key("Delete", false);
                            if let Some(work) = &mut self.desk.work {
                                work.touched();
                            }
                        }
                        _ => self.desk.change(Act::PictureSize([1.25, 0.8][pick])),
                    }
                    // It stays open, so that this can be pressed again.
                    done = pick == 2;
                }
                if sort == Sort::Slides {
                    widgets::words(ui, &look, "To move it, use the arrow keys, or drag it.");
                }
                done |= widgets::button(ui, &look, None, "Done", Style::Main).clicked();
            }
            Tools::Rows => {
                const ALL: [(&str, Act); 6] = [
                    ("New row above", Act::RowAbove),
                    ("New row below", Act::RowBelow),
                    ("New column before", Act::ColumnBefore),
                    ("New column after", Act::ColumnAfter),
                    ("Take this row out", Act::TakeRow),
                    ("Take this column out", Act::TakeColumn),
                ];
                if let Some(pick) = Self::picked(ui, &look, if sort == Sort::Sheet { "Where the marked box is" } else { "Where the cursor is" }, &ALL.map(|(name, _)| name)) {
                    self.desk.change(ALL[pick].1.clone());
                    done = true;
                }
                if sort == Sort::Sheet {
                    if let Some(pick) = Self::picked(ui, &look, "This column", &["Make it fit its words", "Wider", "Narrower"]) {
                        self.desk.change([Act::FitColumn, Act::Wider(true), Act::Wider(false)][pick].clone());
                        done = pick == 0;
                    }
                    let mut choices = vec!["Add a new sheet", "Change its name"];
                    let count = self.desk.work.as_ref().map_or(1, |work| work.parts.len());
                    if count > 1 {
                        choices.push("Take this sheet out");
                    }
                    match Self::picked(ui, &look, "The whole sheet", &choices) {
                        Some(0) => {
                            self.desk.change(Act::NewSheet(format!("Sheet {}", count + 1)));
                            done = true;
                        }
                        Some(1) => {
                            self.desk.name.clear();
                            self.desk.asking = true;
                            self.open_sheet(Sheet::Work(Tools::SheetName));
                        }
                        Some(_) => {
                            self.desk.change(Act::TakeSheet);
                            done = true;
                        }
                        None => {}
                    }
                } else if Self::picked(ui, &look, "The whole table", &["Take the table out"]).is_some() {
                    self.desk.change(Act::TakeTable);
                    done = true;
                }
            }
            Tools::SheetName => {
                let width = ui.available_width() - 4.0;
                let named = widgets::wording(ui, &look, "Its new name, such as “January”", &mut self.desk.name, width, true);
                if std::mem::take(&mut self.desk.asking) {
                    named.request_focus();
                }
                let enter = named.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let name = self.desk.name.trim().to_owned();
                if (widgets::button(ui, &look, None, "Use this name", Style::Main).clicked() || enter) && !name.is_empty() {
                    self.desk.change(Act::NameSheet(name));
                    done = true;
                }
            }
            Tools::Answers => {
                const ALL: [(&str, Sum); 5] = [("Add them up", Sum::Total), ("The average", Sum::Average), ("The largest", Sum::Largest), ("The smallest", Sum::Smallest), ("How many there are", Sum::Count)];
                if let Some(pick) = Self::picked(ui, &look, "From the numbers above, or the ones you have marked", &ALL.map(|(name, _)| name)) {
                    self.desk.change(Act::Sum(ALL[pick].1));
                    done = true;
                }
                if Self::picked(ui, &look, "The same in every marked box", &["Copy the first one down"]).is_some() {
                    self.desk.change(Act::CopyDown);
                    done = true;
                }
            }
            Tools::Numbers => {
                const ALL: [(&str, As); 5] = [("Pounds £", As::Pounds), ("Per cent %", As::Percent), ("A date", As::Date), ("Two decimal places", As::TwoPlaces), ("Ordinary", As::Ordinary)];
                if let Some(pick) = Self::picked(ui, &look, "Show the numbers as", &ALL.map(|(name, _)| name)) {
                    self.desk.change(Act::Show(ALL[pick].1));
                    done = true;
                }
                if let Some(pick) = Self::picked(ui, &look, "Put them in order", &["A to Z, or smallest first", "Z to A, or largest first"]) {
                    self.desk.change(Act::Sort { up: pick == 0 });
                    done = true;
                }
                if let Some(colour) = Self::colours(ui, &look, "Colour behind the boxes", &FILLS) {
                    self.desk.change(Act::Behind(colour));
                    done = true;
                }
            }
            Tools::Slide => {
                if let Some(colour) = Self::colours(ui, &look, "Colour behind it", &FILLS) {
                    self.desk.change(Act::Behind(colour));
                    done = true;
                }
                let (part, count) = self.desk.work.as_ref().map_or((0, 1), |work| (work.part, work.parts.len() as i32));
                match Self::picked(ui, &look, "What is on it?", &["A large title", "A title and words", "A title and two lists", "Only a title", "Nothing"]) {
                    Some(pick) => {
                        self.desk.change(Act::Layout([Layout::Opening, Layout::Words, Layout::TwoLists, Layout::Title, Layout::Nothing][pick]));
                        done = true;
                    }
                    None => {
                        let mut choices = vec!["Make a copy of it"];
                        if count > 1 {
                            choices.push("Take it out");
                        }
                        if part > 0 {
                            choices.push("Move it earlier");
                        }
                        if part + 1 < count {
                            choices.push("Move it later");
                        }
                        if let Some(pick) = Self::picked(ui, &look, "The whole slide", &choices) {
                            match choices[pick] {
                                "Make a copy of it" => self.desk.change(Act::CopySlide),
                                "Take it out" => self.desk.change(Act::TakeSlide),
                                earlier => self.desk.change(Act::MoveSlide(if earlier == "Move it earlier" { -1 } else { 1 })),
                            }
                            done = true;
                        }
                    }
                }
            }
            Tools::Find => {
                let Some(work) = &mut self.desk.work else { return };
                let width = ui.available_width() - 4.0;
                let mut finding = work.finding.clone();
                let typed = widgets::wording(ui, &look, "Which words?", &mut finding, width, true);
                let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                work.finding.clone_from(&finding);
                if (widgets::button(ui, &look, None, "Find the next one", Style::Main).clicked() || enter) && !finding.trim().is_empty() {
                    work.follow = true;
                    self.desk.tell(&Command::Find(finding.trim().to_owned()));
                    done = true;
                }
            }
            Tools::Spelling => done = self.work_spelling(ui, &ctx),
            Tools::More => {
                let can_go_back = self.desk.work.as_ref().is_some_and(|work| work.before.is_some());
                let mut choices = vec!["Find some words", "Mark everything", "Show it in its usual size", "Where am I?"];
                const SPELLING: &str = "Check spelling";
                const BACK: &str = "Put it back as it was when I opened it";
                if sort == Sort::Slides {
                    choices.push(SPELLING);
                }
                if can_go_back {
                    choices.push(BACK);
                }
                match Self::picked(ui, &look, "What would you like to do?", &choices) {
                    Some(pick) if choices[pick] == SPELLING => {
                        self.start_spelling();
                        self.open_sheet(Sheet::Work(Tools::Spelling));
                    }
                    Some(0) => self.open_sheet(Sheet::Work(Tools::Find)),
                    Some(1) => {
                        self.desk.run(Act::MarkAll);
                        done = true;
                    }
                    Some(2) => {
                        if let Some(work) = &mut self.desk.work {
                            work.zoom = 1.0;
                        }
                        done = true;
                    }
                    Some(3) => {
                        self.where_am_i();
                        done = true;
                    }
                    Some(_) => {
                        self.close_sheets(&ctx);
                        self.put_work_back(&ctx);
                    }
                    None => {}
                }
                if let Some(work) = &self.desk.work {
                    let folder = work.path.parent().and_then(|folder| folder.file_name()).unwrap_or_default().to_string_lossy().into_owned();
                    widgets::words(ui, &look, &format!("It is called “{}” and is in “{folder}”.", work.path.file_name().unwrap_or_default().to_string_lossy()));
                }
            }
        }
        if done {
            self.close_sheets(&ctx);
            if let Some(work) = &mut self.desk.work {
                work.ready = 3;
            }
        }
    }

    /// One word at a time, with what it might have been. Returns when finished.
    fn work_spelling(&mut self, ui: &mut Ui, ctx: &Context) -> bool {
        let look = self.look;
        let Some(work) = &mut self.desk.work else { return true };
        if work.saving || work.changed.is_some() {
            widgets::words(ui, &look, "One moment…");
            return false;
        }
        let unknown = typing::unknown_words(ctx, &work.words);
        let Some(word) = unknown.get(work.mistake) else {
            widgets::subheading(ui, &look, if unknown.is_empty() { "I know every word in here." } else { "That was the last one." });
            return widgets::button(ui, &look, None, "Done", Style::Main).clicked();
        };
        widgets::subheading(ui, &look, &format!("I don’t know “{word}”"));
        let around = work.words.lines().find(|line| line.contains(word.as_str())).unwrap_or_default();
        widgets::words(ui, &look, &around.chars().take(160).collect::<String>());
        let mut use_ = None;
        let offered = typing::corrected(ctx, word);
        if !offered.is_empty() {
            let offered: Vec<&str> = offered.iter().map(String::as_str).collect();
            use_ = Self::picked(ui, &look, "Did you mean", &offered).map(|pick| offered[pick].to_owned());
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Leave it as it is", Style::Outline).clicked() {
                work.mistake += 1;
            }
            if widgets::button(ui, &look, None, "Add it to my dictionary", Style::Outline).clicked() {
                typing::add_word(ctx, word);
            }
        });
        if let Some(right) = use_ {
            let wrong = word.clone();
            self.desk.tell(&Command::PutRight(wrong, right));
            if let Some(work) = &mut self.desk.work {
                work.touched();
            }
            self.save_work();
        }
        false
    }

    fn choose_picture(&mut self, ui: &mut Ui, ctx: &Context) {
        let look = self.look;
        self.photos.receive(ctx);
        let photos: Vec<Item> = self.files.iter().filter(|item| item.kind == Kind::Photo).cloned().collect();
        if photos.is_empty() {
            return widgets::words(ui, &look, "There are no pictures in your Pictures folder yet.");
        }
        let gap = ui.spacing().item_spacing.x;
        let columns = layout::columns(ui.available_width(), 170.0, gap, photos.len(), 4);
        let shown = columns * 2;
        let page = Id::unique("pictures for a document");
        let mut at = ui.data(|data| data.get_temp::<usize>(page)).unwrap_or(0).min((photos.len() - 1) / shown);
        let size = vec2((ui.available_width() - gap * (columns as f32 - 1.0)) / columns as f32 - 2.0, 130.0);
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            for item in &photos[at * shown..((at + 1) * shown).min(photos.len())] {
                if self.thumbnail(ui, item, &item.name, size, None).clicked() {
                    picked = Some(item.path.clone());
                }
            }
        });
        layout::page_turner(ui, &look, &mut at, photos.len().div_ceil(shown));
        ui.data_mut(|data| data.insert_temp(page, at));
        if let Some(path) = picked {
            self.picture_in_work(&path, ctx);
        }
    }

    // ---- Slides on the whole screen ---------------------------------------

    pub fn start_show(&mut self, pdf: PathBuf, ctx: &Context) {
        let Ok(opened) = Pdf::open(&pdf) else { return self.say("I could not get your slides ready.") };
        let page = self.desk.work.as_ref().map_or(0, |work| work.part.max(0) as usize).min(opened.pages.max(1) - 1);
        self.desk.show = Some(Show { pdf, pages: opened.pages, page, drawing: None, drawn: None });
        self.show("");
        ctx.request_repaint();
    }

    pub fn show_slides(&mut self, ctx: &Context) {
        let look = self.look;
        let Some(show) = &mut self.desk.show else { return };
        let screen = ctx.content_rect();
        if let Some((page, picture)) = ready(&mut show.drawing) {
            match picture {
                Some(picture) => show.drawn = Some((page, ctx.load_texture("slide", image(&picture), egui::TextureOptions::LINEAR))),
                None => {
                    self.desk.show = None;
                    return self.say("I could not show that slide.");
                }
            }
        }
        if show.drawing.is_none() && show.drawn.as_ref().is_none_or(|(page, _)| *page != show.page) {
            let (path, page, width) = (show.pdf.clone(), show.page, (screen.width() * ctx.pixels_per_point()) as u32);
            show.drawing = Some(away(move || (page, Pdf::open(&path).ok().and_then(|pdf| pdf.draw(page, width))), ctx));
        }
        let mut stop = false;
        let mut to = show.page;
        egui::Modal::new(Id::unique("slides")).frame(egui::Frame::new().fill(Color32::BLACK)).backdrop_color(Color32::BLACK).show(ctx, |ui| {
            Self::is_the_page(ui);
            ui.set_min_size(screen.size());
            ui.set_max_size(screen.size());
            let below = 64.0 * look.scale.sqrt();
            let area = Rect::from_min_size(ui.min_rect().min, screen.size() - vec2(0.0, below));
            let place = ui.interact(area, Id::unique("the slide"), Sense::CLICK);
            place.widget_info(|| WidgetInfo::labeled(Role::Image, true, format!("Slide {} of {}", show.page + 1, show.pages)));
            if let Some((_, picture)) = &show.drawn {
                let size = picture.resolution_vec2();
                let size = size * (area.width() / size.x).min(area.height() / size.y);
                ui.painter().image(picture.id(), Rect::from_center_size(area.center(), size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            ui.advance_cursor_after_rect(area);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                if to > 0 && widgets::small(ui, &look, "‹ Before", look.navigation, look.on_dark).clicked() {
                    to -= 1;
                }
                ui.label(egui::RichText::new(format!("Slide {} of {}", show.page + 1, show.pages)).font(look.bold(19.0)).color(Color32::WHITE));
                if to + 1 < show.pages && widgets::small(ui, &look, "Next ›", look.accent, look.on_accent).clicked() {
                    to += 1;
                }
                stop = widgets::small(ui, &look, "Stop showing", look.surface, look.ink).clicked();
            });
            let key = |key| ui.input(|i| i.key_pressed(key));
            let next = place.clicked() || key(egui::Key::ArrowRight) || key(egui::Key::PageDown);
            if next && to == show.page && to + 1 < show.pages {
                to += 1;
            }
            if (key(egui::Key::ArrowLeft) || key(egui::Key::PageUp)) && to == show.page && to > 0 {
                to -= 1;
            }
            stop |= key(egui::Key::Escape);
        });
        show.page = to;
        if stop {
            self.desk.show = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_named_as_everybody_knows_them() {
        assert_eq!([0, 25, 26, 51, 52, 701, 702].map(column_name), ["A", "Z", "AA", "AZ", "BA", "ZZ", "AAA"]);
    }

    #[test]
    fn marked_boxes_are_called_what_people_call_them() {
        assert_eq!(["B7", "A1:C3", "B1:B1048576", "A2:XFD4"].map(boxes_name), ["Box B7", "Boxes A1:C3", "Column B", "Rows 2 to 4"]);
    }

    #[test]
    fn the_columns_in_sight_are_found_without_looking_at_all_of_them() {
        let runs = [(531, 0), (1280, 16383)];
        assert_eq!(between(&runs, 0.0, 1000.0), [(0, 0.0, 531.0), (1, 531.0, 1280.0)]);
        assert_eq!(between(&runs, 531.0 + 1280.0 * 5000.0, 531.0 + 1280.0 * 5000.0 + 10.0), [(5001, 531.0 + 1280.0 * 5000.0, 1280.0)]);
        assert!(between(&[(0, 4), (100, 9)], 0.0, 50.0) == [(5, 0.0, 100.0)]);
    }
}
