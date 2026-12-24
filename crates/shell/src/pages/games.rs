//! Playing: a large board on the left, and large buttons on the right that do
//! everything the keyboard does. There is no clock and no score.

use crate::{
    app::App,
    games::icon_of,
    layout::{self, Tile},
    pages::{
        money::pick,
        player::{Sign, knob},
    },
    sheets::Sheet,
    widgets::{self, Icon, Style},
};
use companion_core::{
    files::Item,
    games::{Kind, Level, box_of, themes},
};
use eframe::egui::{self, Align2, Color32, Context, Event, EventFilter, Id, Key, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};

/// Puzzles are white paper with dark writing in every theme.
const INK: Color32 = Color32::from_rgb(16, 32, 58);
const PICKED: Color32 = Color32::from_rgb(255, 221, 100);
const LIT: Color32 = Color32::from_rgb(178, 224, 216);
const PEN: Color32 = Color32::from_rgb(10, 79, 76);

/// Drawings for matching pairs, each with a name to be read out.
const DRAWINGS: [(Icon, &str); 12] = [
    (Icon::Leaf, "Leaf"),
    (Icon::Pot, "Cooking pot"),
    (Icon::Cake, "Cake"),
    (Icon::Phone, "Telephone"),
    (Icon::Camera, "Camera"),
    (Icon::Music, "Music"),
    (Icon::People, "Two people"),
    (Icon::Weather, "Sun and cloud"),
    (Icon::Mail, "Envelope"),
    (Icon::Headphones, "Headphones"),
    (Icon::Home, "House"),
    (Icon::Globe, "World"),
];

/// What the keys asked for while a board was in use.
#[derive(Default)]
struct Keys {
    step: Option<(isize, isize)>,
    typed: Vec<char>,
    rub_out: bool,
}

fn keys(ui: &Ui) -> Keys {
    ui.input(|input| {
        let mut keys = Keys::default();
        for event in &input.events {
            match event {
                Event::Key { key, pressed: true, .. } => match key {
                    Key::ArrowLeft => keys.step = Some((-1, 0)),
                    Key::ArrowRight => keys.step = Some((1, 0)),
                    Key::ArrowUp => keys.step = Some((0, -1)),
                    Key::ArrowDown => keys.step = Some((0, 1)),
                    Key::Backspace | Key::Delete => keys.rub_out = true,
                    _ => {}
                },
                Event::Text(text) => keys.typed.extend(text.chars().filter(|letter| letter.is_alphanumeric())),
                _ => {}
            }
        }
        keys
    })
}

/// A square of a board. It can be reached with Tab, and then the arrows move about.
fn square(ui: &Ui, id: Id, rect: Rect, name: &str, chosen: bool) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, name));
    if response.has_focus() {
        ui.memory_mut(|memory| memory.set_focus_lock_filter(id, EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
    }
    response
}

fn beside(size: usize, height: usize, at: usize, step: (isize, isize)) -> usize {
    let x = ((at % size) as isize + step.0).clamp(0, size as isize - 1) as usize;
    let y = ((at / size) as isize + step.1).clamp(0, height as isize - 1) as usize;
    y * size + x
}

impl App {
    pub fn games_page(&mut self, ui: &mut Ui) {
        match self.games.open.filter(|kind| self.games.kept.has(*kind)) {
            Some(kind) => self.game_page(ui, kind),
            None => self.game_list(ui),
        }
    }

    fn game_list(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::header(ui, &look, "Games", "Each one is made for you in a moment. There is no clock, and you can leave it and carry on another day.", |_| ());
        let kept = &self.games.kept;
        let tiles = Kind::ALL.map(|kind| Tile { icon: Some(icon_of(kind)), title: kind.name(), about: kind.about(), kind: layout::Kind::Action(if kept.is_waiting(kind) { "Carry on with" } else { "Play" }) });
        if let Some(index) = layout::filled(ui, &look, 290.0, 3, &tiles, 8.0, 190.0) {
            self.open_game(Kind::ALL[index], &ctx);
        }
    }

    pub fn new_game_sheet(&mut self, ui: &mut Ui, kind: Kind) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let kept = &mut self.games.kept;
        widgets::panel(ui, &look, |ui| {
            let levels = Level::ALL.map(|level| (level.name(), kept.level == level));
            if let Some(chosen) = pick(ui, &look, "How hard", &levels) {
                kept.level = Level::ALL[chosen];
            }
            match kind {
                Kind::Sudoku => {
                    ui.add_space(6.0);
                    let size = if [4, 6].contains(&kept.size) { kept.size } else { 9 };
                    if let Some(chosen) = pick(ui, &look, "How large", &[("Small, 4 by 4", size == 4), ("Middle, 6 by 6", size == 6), ("Full, 9 by 9", size == 9)]) {
                        kept.size = [4, 6, 9][chosen];
                    }
                }
                Kind::Pairs => {
                    ui.add_space(6.0);
                    if let Some(chosen) = pick(ui, &look, "What is on the cards", &[("Drawings", !kept.use_photos), ("My own photographs", kept.use_photos)]) {
                        kept.use_photos = chosen == 1;
                    }
                }
                _ => {
                    ui.add_space(6.0);
                    let names: Vec<&str> = themes().iter().map(|(name, _)| *name).collect();
                    let mut choices = vec![("A bit of everything", !kept.use_own && kept.theme.is_none())];
                    choices.extend(names.iter().map(|name| (*name, !kept.use_own && kept.theme.as_deref() == Some(*name))));
                    choices.push(("My own words", kept.use_own));
                    if let Some(chosen) = pick(ui, &look, "What the words are about", &choices) {
                        kept.use_own = chosen == choices.len() - 1;
                        kept.theme = chosen.checked_sub(1).and_then(|index| names.get(index)).map(|name| (*name).to_owned());
                    }
                }
            }
        });
        let own = kind.has_themes() && kept.use_own;
        if own {
            widgets::words(ui, &look, if kind == Kind::Search { "Write one word on each line, such as the names in your family." } else { "Write one word on each line, and then its clue. For example: Tom, my grandson." });
            let edit = egui::TextEdit::multiline(&mut kept.own).font(look.text(22.0)).text_color(look.ink).background_color(look.surface).desired_width(f32::INFINITY).desired_rows(4).margin(vec2(14.0, 10.0));
            let edit = ui.add(edit);
            edit.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Your own words"));
            widgets::box_edge(ui, &look, &edit);
        }
        if let Some(wrong) = self.games.wrong {
            widgets::words(ui, &look, wrong);
        }
        let mut made = false;
        let mut print = false;
        ui.horizontal_wrapped(|ui| {
            made = widgets::button(ui, &look, None, "Make it and play", Style::Main).clicked();
            print = kind.prints() && widgets::button(ui, &look, None, "Make it and print", Style::Outline).clicked();
        });
        if (made || print) && self.make_game(kind) {
            self.close_sheets(&ctx);
            if print {
                self.print_game(kind, &ctx);
            } else {
                self.say(match kind {
                    Kind::Sudoku => "Press an empty square, and then a number.",
                    Kind::Crossword => "The clue is on the right. Type its answer, or press the letters.",
                    Kind::Search => "When you see a word, press its first letter and then its last.",
                    Kind::Jumble => "Type each word with its letters in the right order.",
                    Kind::Pairs => "Turn over two cards. They stay up until you turn another.",
                });
            }
        }
    }

    fn game_page(&mut self, ui: &mut Ui, kind: Kind) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let mut leave = false;
        widgets::header(ui, &look, kind.name(), "", |ui| {
            leave = widgets::small_with(ui, &look, Some(Icon::Back), "All games", look.navigation, look.on_dark).clicked();
            if kind.prints() && widgets::small(ui, &look, "Print this", look.navigation, look.on_dark).clicked() {
                self.print_game(kind, &ctx);
            }
            if widgets::small_with(ui, &look, Some(Icon::Add), "Make a new one", look.accent, look.on_accent).clicked() {
                self.games.wrong = None;
                self.open_sheet(Sheet::NewGame(kind));
            }
        });
        if leave {
            return self.close_game();
        }
        match kind {
            Kind::Jumble => self.jumble_game(ui),
            Kind::Pairs => self.pairs_game(ui),
            _ => {
                let room = layout::room_left(ui, 36.0).max(300.0);
                let width = ui.available_width();
                let side = room.min(width * 0.58).max(300.0).min(width);
                let gap = 20.0;
                let next = width - side - gap > 250.0 * look.scale.min(1.4);
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                    self.board(ui, kind, rect);
                    if next {
                        ui.add_space(gap - ui.spacing().item_spacing.x);
                        ui.vertical(|ui| self.beside_board(ui, kind));
                    }
                });
                if !next {
                    self.beside_board(ui, kind);
                }
            }
        }
    }

    fn board(&mut self, ui: &mut Ui, kind: Kind, rect: Rect) {
        match kind {
            Kind::Sudoku => self.sudoku_board(ui, rect),
            Kind::Crossword => self.crossword_board(ui, rect),
            _ => self.search_board(ui, rect),
        }
    }

    fn beside_board(&mut self, ui: &mut Ui, kind: Kind) {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        match kind {
            Kind::Sudoku => self.sudoku_side(ui),
            Kind::Crossword => self.crossword_side(ui),
            _ => self.search_side(ui),
        }
    }

    /// Whether the keys belong to the board: one of its squares has them, or nothing does.
    fn has_keys(&self, ctx: &Context, squares: usize, name: &str) -> (bool, bool) {
        if !self.sheets.is_empty() || self.dialog.is_some() || self.printing.is_some() {
            return (false, false);
        }
        let focus = ctx.memory(|memory| memory.focused());
        let held = focus.is_some_and(|focus| (0..squares).any(|at| Id::unique((name, at)) == focus));
        (held || focus.is_none(), held)
    }

    // ---- Sudoku --------------------------------------------------------------

    fn sudoku_board(&mut self, ui: &mut Ui, rect: Rect) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let show_wrong = self.games.kept.show_wrong;
        let Some(game) = &self.games.kept.sudoku else { return };
        let size = game.size;
        let cell = (rect.width() - 6.0) / size as f32;
        let place = |at: usize| Rect::from_min_size(rect.min + vec2(3.0 + (at % size) as f32 * cell, 3.0 + (at / size) as f32 * cell), Vec2::splat(cell));
        let clashes = game.clashes();
        let chosen = self.games.at;
        let same = chosen.map(|at| game.put[at]).filter(|number| *number != 0);
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 4.0, INK);
        let mut press = None;
        for at in 0..size * size {
            let (area, number) = (place(at), game.put[at]);
            let wrong = clashes.contains(&at) || show_wrong && number != 0 && number != game.answer[at];
            let what = match (number, game.given[at], wrong) {
                (0, ..) => "empty".to_owned(),
                (number, true, _) => format!("{number}, printed"),
                (number, _, true) => format!("{number}, this can't be right"),
                (number, ..) => number.to_string(),
            };
            let response = square(ui, Id::unique(("sudoku", at)), area, &format!("Row {}, column {}, {what}", at / size + 1, at % size + 1), chosen == Some(at));
            if response.clicked() || response.gained_focus() {
                press = Some(at);
            }
            let row = chosen.is_some_and(|chosen| chosen / size == at / size || chosen % size == at % size);
            let fill = if chosen == Some(at) {
                PICKED
            } else if same == Some(number) && number != 0 {
                LIT
            } else if row {
                Color32::from_rgb(226, 236, 246)
            } else {
                Color32::WHITE
            };
            painter.rect_filled(area.shrink(0.8), 0.0, widgets::shade(fill, &response));
            let ink = Color32::from_rgb(12, 20, 34);
            if number != 0 {
                let own = Color32::from_rgb(10, 62, 150);
                painter.text(area.center(), Align2::CENTER_CENTER, number, if game.given[at] { look.bold(cell * 0.62 / look.scale) } else { look.text(cell * 0.66 / look.scale) }, if game.given[at] { ink } else { own });
            } else {
                let (wide, _) = box_of(size);
                let small = cell / wide as f32;
                for note in (1..=size).filter(|note| game.notes[at] & (1 << note) != 0) {
                    let spot = area.min + vec2(((note - 1) % wide) as f32 * small + small / 2.0, ((note - 1) / wide) as f32 * small.min(cell / 3.0) + small.min(cell / 3.0) / 2.0);
                    painter.text(spot, Align2::CENTER_CENTER, note, look.text((cell * 0.27).max(10.0) / look.scale), ink);
                }
            }
            if wrong {
                // A line through it as well, because a colour is not enough.
                painter.line_segment([area.left_bottom() + vec2(cell * 0.14, -cell * 0.14), area.right_top() + vec2(-cell * 0.14, cell * 0.14)], Stroke::new(3.0, look.danger));
            }
            if response.has_focus() {
                painter.rect_stroke(area.shrink(2.0), 0.0, Stroke::new(3.5, PEN), StrokeKind::Inside);
            }
        }
        let (wide, tall) = box_of(size);
        for step in 0..=size {
            let along = 3.0 + step as f32 * cell;
            if step % wide == 0 {
                painter.vline(rect.left() + along, rect.y_range(), Stroke::new(3.5, INK));
            }
            if step % tall == 0 {
                painter.hline(rect.x_range(), rect.top() + along, Stroke::new(3.5, INK));
            }
        }
        if let Some(at) = press {
            self.games.at = Some(at);
        }
        let (ours, held) = self.has_keys(&ctx, size * size, "sudoku");
        if !ours {
            return;
        }
        let keys = keys(ui);
        if let Some(step) = keys.step {
            let at = self.games.at.map_or(0, |at| beside(size, size, at, step));
            self.games.at = Some(at);
            if held {
                ctx.memory_mut(|memory| memory.request_focus(Id::unique(("sudoku", at))));
            }
        }
        if let Some(number) = keys.typed.iter().find_map(|letter| letter.to_digit(10)).filter(|number| *number as usize <= size) {
            self.put_number(number as u8);
        } else if keys.rub_out {
            self.put_number(0);
        }
    }

    fn put_number(&mut self, number: u8) {
        let Some(at) = self.games.at else { return self.say("Press an empty square first.") };
        let notes = self.games.notes;
        let Some(game) = &mut self.games.kept.sudoku else { return };
        if game.given[at] {
            return self.show("That one was printed, so it stays.");
        }
        if notes && number != 0 {
            if game.put[at] == 0 {
                game.notes[at] ^= 1 << number;
            }
        } else {
            game.put(at, if game.put[at] == number { 0 } else { number });
            if number == 0 {
                game.notes[at] = 0;
            }
        }
        self.game_moved(Kind::Sudoku);
    }

    fn sudoku_side(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(game) = &self.games.kept.sudoku else { return };
        let size = game.size;
        let done = game.is_done();
        let left: Vec<usize> = (1..=size).map(|number| game.left_of(number as u8)).collect();
        if done {
            return self.well_done(ui, Kind::Sudoku);
        }
        let columns = if size == 4 { 2 } else { 3 };
        let gap = ui.spacing().item_spacing.x;
        let wide = ((ui.available_width() - gap * (columns as f32 - 1.0)) / columns as f32).min(150.0);
        let tall = ((layout::room_left(ui, 0.0) - 4.0 * 62.0) / (size / columns) as f32 - gap).clamp(50.0, 78.0);
        let mut put = None;
        for row in 0..size / columns {
            ui.horizontal(|ui| {
                for column in 0..columns {
                    let number = row * columns + column + 1;
                    // One that is all used is paler, and still says so when it is read.
                    let shown = ui.add_enabled_ui(left[number - 1] > 0, |ui| widgets::key(ui, &look, &number.to_string(), vec2(wide, tall), false)).inner;
                    if shown.clicked() {
                        put = Some(number as u8);
                    }
                }
            });
        }
        let half = vec2(((columns as f32 * (wide + gap) - gap) - gap) / 2.0, 54.0);
        let whole = vec2(half.x * 2.0 + gap, 54.0);
        let mut help = false;
        ui.horizontal(|ui| {
            if knob(ui, &look, Sign::None, "Rub out", half, false, None).clicked() {
                put = Some(0);
            }
            help = knob(ui, &look, Sign::None, "Fill this one", half, false, None).clicked();
        });
        if knob(ui, &look, Sign::None, "Small notes", whole, false, Some(self.games.notes)).clicked() {
            self.games.notes = !self.games.notes;
            self.show(if self.games.notes { "Numbers go in small, to remember what it might be." } else { "Numbers go in as answers." });
        }
        self.mistakes_knob(ui, whole);
        if let Some(number) = put {
            self.put_number(number);
        }
        if help {
            let Some(game) = &mut self.games.kept.sudoku else { return };
            let empty = || (0..size * size).find(|at| game.put[*at] != game.answer[*at]);
            let at = self.games.at.filter(|at| !game.given[*at]).or_else(empty);
            if let Some(at) = at {
                let answer = game.answer[at];
                game.put(at, answer);
                self.games.at = Some(at);
                self.show(format!("It is {answer}."));
                self.game_moved(Kind::Sudoku);
            }
        }
    }

    fn mistakes_knob(&mut self, ui: &mut Ui, size: Vec2) {
        let look = self.look;
        let on = self.games.kept.show_wrong;
        if knob(ui, &look, Sign::None, "Show mistakes", size, false, Some(on)).clicked() {
            self.games.kept.show_wrong = !on;
            self.keep_games();
        }
    }

    fn well_done(&mut self, ui: &mut Ui, kind: Kind) {
        let look = self.look;
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "Well done", 30.0, true);
            widgets::ink(ui, &look, "All of it is right.", 21.0, false);
        });
        if widgets::button(ui, &look, None, "Make another", Style::Main).clicked() {
            self.games.wrong = None;
            self.open_sheet(Sheet::NewGame(kind));
        }
    }

    // ---- Crossword -----------------------------------------------------------

    fn crossword_board(&mut self, ui: &mut Ui, rect: Rect) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let show_wrong = self.games.kept.show_wrong;
        let Some(game) = &self.games.kept.crossword else { return };
        let cell = (rect.width() / game.width as f32).min(rect.height() / game.height as f32).min(64.0);
        let start = rect.min + (rect.size() - vec2(game.width as f32, game.height as f32) * cell) / 2.0;
        let clue = self.clue_now();
        let lit: Vec<usize> = clue.map(|index| game.clues[index].squares(game.width).collect()).unwrap_or_default();
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 6.0, look.navigation.gamma_multiply(0.85));
        let mut press = None;
        for (at, letter) in game.cells.iter().enumerate().filter_map(|(at, letter)| letter.map(|letter| (at, letter))) {
            let area = Rect::from_min_size(start + vec2((at % game.width) as f32, (at / game.width) as f32) * cell, Vec2::splat(cell));
            let put = game.put[at];
            let wrong = show_wrong && put.is_some_and(|put| put != letter);
            let number = game.number_at(at);
            let name = format!("{}Row {}, column {}, {}{}", number.map_or_else(String::new, |number| format!("Number {number}. ")), at / game.width + 1, at % game.width + 1, put.map_or("empty".into(), |put| put.to_string()), if wrong { ", this is not right" } else { "" });
            let response = square(ui, Id::unique(("crossword", at)), area, &name, self.games.at == Some(at));
            if response.clicked() || response.gained_focus() {
                press = Some((at, response.clicked()));
            }
            let fill = if self.games.at == Some(at) { PICKED } else if lit.contains(&at) { LIT } else { Color32::WHITE };
            painter.rect(area, 0.0, widgets::shade(fill, &response), Stroke::new(1.5, INK), StrokeKind::Middle);
            let ink = Color32::from_rgb(12, 20, 34);
            if let Some(number) = number {
                painter.text(area.min + vec2(3.0, 1.0), Align2::LEFT_TOP, number, look.bold((cell * 0.28).max(10.0) / look.scale), ink);
            }
            if let Some(put) = put {
                painter.text(area.center() + vec2(cell * 0.06, cell * 0.08), Align2::CENTER_CENTER, put, look.bold(cell * 0.56 / look.scale), ink);
            }
            if wrong {
                painter.line_segment([area.left_bottom() + vec2(cell * 0.14, -cell * 0.14), area.right_top() + vec2(-cell * 0.14, cell * 0.14)], Stroke::new(3.0, look.danger));
            }
            if response.has_focus() {
                painter.rect_stroke(area.shrink(2.0), 0.0, Stroke::new(3.5, PEN), StrokeKind::Inside);
            }
        }
        let (width, height, squares) = (game.width, game.height, game.cells.len());
        if let Some((at, clicked)) = press {
            // Pressing the same square again changes between across and down.
            if clicked && self.games.at == Some(at) {
                self.games.across = !self.games.across;
            }
            self.games.at = Some(at);
            self.right_way();
        }
        let (ours, held) = self.has_keys(&ctx, squares, "crossword");
        if !ours {
            return;
        }
        let keys = keys(ui);
        if let (Some(step), Some(mut at)) = (keys.step, self.games.at) {
            // Over the gaps, to the next square there is that way.
            let Some(game) = &self.games.kept.crossword else { return };
            loop {
                let next = beside(width, height, at, step);
                if next == at {
                    break;
                }
                at = next;
                if game.cells[at].is_some() {
                    self.games.at = Some(at);
                    self.games.across = step.0 != 0;
                    break;
                }
            }
            self.right_way();
        }
        for letter in keys.typed {
            self.put_letter(letter);
        }
        if keys.rub_out {
            self.rub_out_letter();
        }
        if held && let Some(at) = self.games.at {
            ctx.memory_mut(|memory| memory.request_focus(Id::unique(("crossword", at))));
        }
    }

    /// The clue for the square that is chosen, in the way that is chosen.
    fn clue_now(&self) -> Option<usize> {
        let game = self.games.kept.crossword.as_ref()?;
        let all = game.clues_at(self.games.at?);
        all.iter().find(|index| game.clues[**index].across == self.games.across).or(all.first()).copied()
    }

    /// A square with only one clue decides the way by itself.
    fn right_way(&mut self) {
        if let Some(across) = self.clue_now().and_then(|index| self.games.kept.crossword.as_ref().map(|game| game.clues[index].across)) {
            self.games.across = across;
        }
    }

    fn put_letter(&mut self, letter: char) {
        let (Some(at), Some(index)) = (self.games.at, self.clue_now()) else { return };
        let Some(letter) = letter.to_uppercase().next().filter(|letter| letter.is_alphabetic()) else { return };
        let Some(game) = &mut self.games.kept.crossword else { return };
        game.put[at] = Some(letter);
        let squares: Vec<usize> = game.clues[index].squares(game.width).collect();
        let place = squares.iter().position(|one| *one == at).unwrap_or(0);
        if let Some(next) = squares.get(place + 1) {
            self.games.at = Some(*next);
        }
        self.game_moved(Kind::Crossword);
    }

    fn rub_out_letter(&mut self) {
        let (Some(at), Some(index)) = (self.games.at, self.clue_now()) else { return };
        let Some(game) = &mut self.games.kept.crossword else { return };
        if game.put[at].take().is_none() {
            let squares: Vec<usize> = game.clues[index].squares(game.width).collect();
            if let Some(before) = squares.iter().position(|one| *one == at).and_then(|place| place.checked_sub(1)) {
                game.put[squares[before]] = None;
                self.games.at = Some(squares[before]);
            }
        }
        self.game_moved(Kind::Crossword);
    }

    fn go_to_clue(&mut self, index: usize) {
        let Some(game) = &self.games.kept.crossword else { return };
        let clue = &game.clues[index % game.clues.len()];
        self.games.across = clue.across;
        // The first square that has nothing in it, so that typing goes on from there.
        self.games.at = clue.squares(game.width).find(|at| game.put[*at].is_none()).or(Some(clue.y * game.width + clue.x));
        let words = format!("{} {}. {}, {} letters.", clue.number, if clue.across { "across" } else { "down" }, clue.clue, clue.length());
        self.say(words);
    }

    fn crossword_side(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(game) = &self.games.kept.crossword else { return };
        if game.is_done() {
            return self.well_done(ui, Kind::Crossword);
        }
        let index = self.clue_now();
        let count = game.clues.len();
        let words = index.map(|index| {
            let clue = &game.clues[index];
            let so_far: String = clue.squares(game.width).map(|at| game.put[at].unwrap_or('_')).flat_map(|letter| [letter, ' ']).collect();
            (format!("{} {}", clue.number, if clue.across { "across" } else { "down" }), format!("{} ({})", clue.clue, clue.length()), so_far)
        });
        widgets::panel(ui, &look, |ui| match &words {
            Some((name, clue, so_far)) => {
                widgets::ink(ui, &look, name, 18.0, true);
                widgets::ink(ui, &look, clue, 23.0, false);
                widgets::ink(ui, &look, so_far, 22.0, true);
            }
            None => widgets::ink(ui, &look, "Press a square to see its clue.", 21.0, false),
        });
        let gap = ui.spacing().item_spacing.x;
        let width = ui.available_width();
        let third = vec2((width - 2.0 * gap) / 3.0, 50.0);
        let mut help = None;
        ui.horizontal(|ui| {
            if knob(ui, &look, Sign::None, "Clue before", third, false, None).clicked() {
                self.go_to_clue(index.unwrap_or(0) + count - 1);
            }
            if knob(ui, &look, Sign::None, "Next clue", third, true, None).clicked() {
                self.go_to_clue(index.map_or(0, |index| index + 1));
            }
            if knob(ui, &look, Sign::None, "All clues", third, false, None).clicked() {
                self.open_sheet(Sheet::Clues);
            }
        });
        let columns = (width / 44.0).floor().clamp(7.0, 9.0) as usize;
        let key = vec2((width - gap * (columns as f32 - 1.0)) / columns as f32, 44.0);
        let letters: Vec<char> = ('A'..='Z').collect();
        for row in letters.chunks(columns) {
            ui.horizontal(|ui| {
                for letter in row {
                    if widgets::key(ui, &look, &letter.to_string(), key, false).clicked() {
                        self.put_letter(*letter);
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            if knob(ui, &look, Sign::None, "Rub out", third, false, None).clicked() {
                self.rub_out_letter();
            }
            if knob(ui, &look, Sign::None, "Give me a letter", third, false, None).clicked() {
                help = Some(false);
            }
            if knob(ui, &look, Sign::None, "Give me the word", third, false, None).clicked() {
                help = Some(true);
            }
        });
        self.mistakes_knob(ui, vec2(width, 46.0));
        if let (Some(all), Some(index), Some(at)) = (help, index, self.games.at) {
            let Some(game) = &mut self.games.kept.crossword else { return };
            let squares: Vec<usize> = game.clues[index].squares(game.width).collect();
            if all {
                squares.iter().for_each(|at| game.put[*at] = game.cells[*at]);
            } else {
                // The one that is chosen, or the first that is not right.
                let at = Some(at).filter(|at| game.put[*at] != game.cells[*at]).or_else(|| squares.iter().copied().find(|at| game.put[*at] != game.cells[*at]));
                if let Some(at) = at {
                    game.put[at] = game.cells[at];
                }
            }
            self.game_moved(Kind::Crossword);
        }
    }

    pub fn clues_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(game) = self.games.kept.crossword.clone() else { return };
        let mut chosen = None;
        layout::beside(ui, &look, 380.0, 2, |ui, half| {
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, if half == 0 { "Across" } else { "Down" }, 24.0, true);
                for (index, clue) in game.clues.iter().enumerate().filter(|(_, clue)| clue.across == (half == 0)) {
                    let full = clue.squares(game.width).all(|at| game.put[at].is_some());
                    let words = format!("{}. {} ({}){}", clue.number, clue.clue, clue.length(), if full { ", filled in" } else { "" });
                    let galley = ui.painter().layout(words.clone(), look.text(20.0), if full { look.ink_soft } else { look.ink }, ui.available_width() - 16.0);
                    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), (galley.size().y + 12.0).max(40.0)), Sense::click());
                    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &words));
                    ui.painter().rect_filled(rect, 6.0, widgets::shade(look.surface, &response));
                    ui.painter().galley(pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0), galley, look.ink);
                    widgets::focus_ring(ui, &look, &response, 6.0);
                    if response.clicked() {
                        chosen = Some(index);
                    }
                }
            });
        });
        if let Some(index) = chosen {
            self.close_sheets(&ctx);
            self.go_to_clue(index);
        }
    }

    // ---- Word search ---------------------------------------------------------

    fn search_board(&mut self, ui: &mut Ui, rect: Rect) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(game) = &self.games.kept.search else { return };
        let size = game.size;
        let cell = (rect.width() - 8.0) / size as f32;
        let middle = |at: usize| -> Pos2 { rect.min + vec2(4.0 + (at % size) as f32 * cell + cell / 2.0, 4.0 + (at / size) as f32 * cell + cell / 2.0) };
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 6.0, Color32::WHITE);
        // Around each word that has been found, under its letters.
        for one in game.words.iter().filter(|one| one.found) {
            let (Some(first), Some(last)) = (one.squares.first(), one.squares.last()) else { continue };
            let pen = |width, colour| {
                painter.line_segment([middle(*first), middle(*last)], Stroke::new(width, colour));
                painter.circle_filled(middle(*first), width / 2.0, colour);
                painter.circle_filled(middle(*last), width / 2.0, colour);
            };
            pen(cell * 0.84, PEN);
            pen(cell * 0.74, Color32::from_rgb(190, 232, 206));
        }
        let mut press = None;
        for at in 0..size * size {
            let area = Rect::from_center_size(middle(at), Vec2::splat(cell));
            let first = self.games.first == Some(at);
            let response = square(ui, Id::unique(("search", at)), area, &format!("{}, row {}, column {}", game.letters[at], at / size + 1, at % size + 1), first);
            if first || self.games.hint == Some(at) {
                painter.circle(area.center(), cell * 0.44, if first { PICKED } else { LIT }, Stroke::new(2.5, PEN));
            } else if response.hovered() || response.has_focus() {
                painter.circle_stroke(area.center(), cell * 0.44, Stroke::new(2.5, PEN));
            }
            painter.text(area.center(), Align2::CENTER_CENTER, game.letters[at], look.bold(cell * 0.58 / look.scale), Color32::from_rgb(12, 20, 34));
            if response.clicked() {
                press = Some(at);
            }
        }
        let (ours, held) = self.has_keys(&ctx, size * size, "search");
        if ours && held && let Some(step) = keys(ui).step {
            let focus = ctx.memory(|memory| memory.focused());
            if let Some(at) = (0..size * size).find(|at| focus == Some(Id::unique(("search", *at)))) {
                ctx.memory_mut(|memory| memory.request_focus(Id::unique(("search", beside(size, size, at, step)))));
            }
        }
        let Some(at) = press else { return };
        match self.games.first.take() {
            None => {
                self.games.first = Some(at);
                self.show("Now press the last letter of the word.");
            }
            Some(first) if first == at => self.show("That one is not chosen now."),
            Some(first) => match self.games.kept.search.as_mut().and_then(|game| game.choose(first, at)) {
                Some(word) => {
                    self.show(format!("Yes, {word}."));
                    self.game_moved(Kind::Search);
                }
                None => self.show("That is not one of the words. Press the first letter, and then the last."),
            },
        }
    }

    fn search_side(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(game) = &self.games.kept.search else { return };
        if game.is_done() {
            return self.well_done(ui, Kind::Search);
        }
        let words: Vec<(String, bool, usize)> = game.words.iter().map(|one| (one.word.clone(), one.found, one.squares[0])).collect();
        let left = words.iter().filter(|(_, found, _)| !found).count();
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, &format!("{left} to find"), 22.0, true);
            let columns = if ui.available_width() > 300.0 * look.scale && words.len() > 7 { 2 } else { 1 };
            let width = ui.available_width() / columns as f32 - 8.0;
            for row in words.chunks(columns) {
                ui.horizontal(|ui| {
                    for (word, found, _) in row {
                        let text = egui::RichText::new(word).font(look.bold(19.0)).color(if *found { look.ink_soft } else { look.ink });
                        let text = if *found { text.strikethrough() } else { text };
                        ui.allocate_ui(vec2(width, 26.0 * look.scale), |ui| {
                            ui.set_min_width(width);
                            let shown = ui.add(egui::Label::new(text).truncate());
                            if *found {
                                shown.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{word}, found")));
                            }
                        });
                    }
                });
            }
        });
        let width = ui.available_width();
        if knob(ui, &look, Sign::None, "Show me where one begins", vec2(width, 56.0), false, None).clicked()
            && let Some((word, _, at)) = words.iter().find(|(_, found, _)| !found)
        {
            self.games.hint = Some(*at);
            self.show(format!("{word} begins at the letter with a ring around it."));
        }
    }

    // ---- Jumbled words -------------------------------------------------------

    fn jumble_game(&mut self, ui: &mut Ui) {
        let look = self.look;
        let mut all = std::mem::take(&mut self.games.kept.jumble);
        let done = all.iter().filter(|one| one.is_right()).count();
        widgets::words(ui, &look, &if done == all.len() { "Well done. All of them are right.".to_owned() } else { format!("Type each word with its letters in the right order. {done} of {} are right.", all.len()) });
        let columns = layout::columns(ui.available_width(), 380.0 * look.scale, ui.spacing().item_spacing.x, 2, 2);
        let many = (columns * layout::rows_that_fit(ui, 196.0 * look.scale, 1, 50.0)).max(1);
        let pages = all.len().div_ceil(many);
        self.list_page = self.list_page.min(pages.saturating_sub(1));
        let first = self.list_page * many;
        let count = many.min(all.len() - first);
        let mut changed = false;
        layout::blocks(ui, &look, count, 380.0, 2, |ui, index, width| {
            let one = &mut all[first + index];
            ui.vertical(|ui| {
                ui.set_width(width);
                widgets::panel(ui, &look, |ui| {
                    let right = one.is_right();
                    let spaced: Vec<String> = one.mixed.chars().map(String::from).collect();
                    ui.horizontal(|ui| {
                        widgets::ink(ui, &look, &spaced.join(" "), 26.0, true);
                        if right {
                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                            Icon::Tick.paint(ui.painter(), rect, look.good);
                            widgets::ink(ui, &look, "Right", 20.0, true);
                        }
                    });
                    let clue = if one.clue.is_empty() { "One of your own words" } else { &one.clue };
                    let help: String = one.word.chars().take(one.help).collect();
                    let clue = if help.is_empty() { clue.to_owned() } else { format!("{clue}. It begins with {help}") };
                    widgets::ink(ui, &look, &clue, 18.0, false);
                    ui.horizontal(|ui| {
                        let side = 150.0 * look.scale;
                        let room = (ui.available_width() - side - ui.spacing().item_spacing.x).max(120.0);
                        let edit = egui::TextEdit::singleline(&mut one.typed).font(look.bold(22.0)).text_color(look.ink).background_color(look.surface).desired_width(room - 24.0).margin(vec2(12.0, 10.0));
                        let edit = ui.add(edit);
                        edit.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, format!("The word from {}. {clue}", spaced.join(" "))));
                        widgets::box_edge(ui, &look, &edit);
                        changed |= edit.changed();
                        if !right && widgets::named_button(ui, &look, "A letter", &format!("Give me a letter of {}", one.mixed), Style::Outline).clicked() {
                            one.help = (one.help + 1).min(one.word.chars().count());
                            changed = true;
                        }
                    });
                });
            });
        });
        layout::page_turner(ui, &look, &mut self.list_page, pages);
        self.games.kept.jumble = all;
        if changed {
            self.game_moved(Kind::Jumble);
        }
    }

    // ---- Matching pairs ------------------------------------------------------

    fn pairs_game(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(game) = self.games.kept.pairs.clone() else { return };
        let left = game.found.iter().filter(|found| !**found).count() / 2;
        widgets::words(ui, &look, &if left == 0 { format!("Well done. You found every pair in {} turns.", game.turns) } else { format!("Turn over two that are the same. {left} pairs to find.") });
        let gap = 10.0;
        let count = game.cards.len();
        let room = vec2(ui.available_width(), layout::room_left(ui, 16.0).max(260.0));
        // Whichever number of columns makes the largest cards.
        let (columns, side) = (3..=8)
            .filter(|columns| count % columns == 0)
            .map(|columns| (columns, ((room.x + gap) / columns as f32 - gap).min(((room.y + gap) / (count / columns) as f32 - gap) * 1.35)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((4, 120.0));
        let size = vec2(side, side / 1.35);
        let mut turned = None;
        ui.spacing_mut().item_spacing = Vec2::splat(gap);
        for row in 0..count / columns {
            ui.horizontal(|ui| {
                for card in row * columns..(row + 1) * columns {
                    let picture = game.cards[card];
                    let up = game.found[card] || game.up.contains(&card);
                    let photo = self.games.kept.photos.get(picture).cloned();
                    let what = photo.as_ref().map_or_else(|| DRAWINGS[picture % DRAWINGS.len()].1.to_owned(), |path| path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
                    let name = format!("Card {}. {}", card + 1, if game.found[card] { format!("{what}, found") } else if up { what } else { "Face down".into() });
                    let item = photo.filter(|_| up).and_then(|path| self.files.iter().find(|item| item.path == path).cloned());
                    let response = if let Some(item) = item {
                        self.thumbnail(ui, &Item { name: String::new(), ..item }, &name, size, None)
                    } else {
                        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
                        let fill = if up { look.surface } else { look.accent };
                        ui.painter().rect(rect, 12.0, widgets::shade(fill, &response), Stroke::new(2.0, look.ink_soft), StrokeKind::Inside);
                        if up {
                            DRAWINGS[picture % DRAWINGS.len()].0.paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(size.y * 0.56)), look.accent_words);
                        } else {
                            ui.painter().text(rect.center(), Align2::CENTER_CENTER, card + 1, look.bold((size.y * 0.36) / look.scale), look.on_accent);
                        }
                        widgets::focus_ring(ui, &look, &response, 12.0);
                        response
                    };
                    if game.found[card] {
                        let mark = Rect::from_min_size(response.rect.right_top() + vec2(-40.0, 8.0), Vec2::splat(32.0));
                        ui.painter().rect_filled(mark, 8.0, look.accent);
                        Icon::Tick.paint(ui.painter(), mark.shrink(6.0), look.on_accent);
                    }
                    if response.clicked() {
                        turned = Some(card);
                    }
                }
            });
        }
        if let Some(card) = turned {
            let Some(game) = &mut self.games.kept.pairs else { return };
            match game.turn(card) {
                Some(true) => self.show("They are the same."),
                Some(false) => self.show("Not the same. Look as long as you like, and then turn another."),
                None => {}
            }
            self.game_moved(Kind::Pairs);
        }
    }
}
