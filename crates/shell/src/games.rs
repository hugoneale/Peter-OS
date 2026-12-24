//! Puzzles from the main screen's side: making them, keeping what has been
//! filled in, and putting them on paper.

use crate::{app::App, sheets::Sheet, widgets::Icon};
use companion_core::{
    files,
    games::{self, Chance, Crossword, Kept, Kind, Pairs, Search, Sudoku, box_of},
    intent::Page,
    storage::Store,
};
use companion_paper::{Mark, Source};
use eframe::egui::Context;

pub struct Games {
    pub kept: Kept,
    pub open: Option<Kind>,
    /// The square that is chosen.
    pub at: Option<usize>,
    pub across: bool,
    /// The first letter of a word that is being marked.
    pub first: Option<usize>,
    /// A letter that was pointed out.
    pub hint: Option<usize>,
    /// Numbers are written small, as a note.
    pub notes: bool,
    pub wrong: Option<&'static str>,
}

impl Games {
    pub fn new(store: &Store) -> Self {
        Self { kept: store.load("games").0, open: None, at: None, across: true, first: None, hint: None, notes: false, wrong: None }
    }
}

pub fn icon_of(kind: Kind) -> Icon {
    match kind {
        Kind::Sudoku => Icon::Grid,
        Kind::Crossword => Icon::Document,
        Kind::Search => Icon::Eye,
        Kind::Jumble => Icon::Keyboard,
        Kind::Pairs => Icon::Photo,
    }
}

impl App {
    pub fn games_said(&self) -> &'static str {
        if Kind::ALL.iter().any(|kind| self.games.kept.is_waiting(*kind)) { "One is waiting" } else { "Puzzles to do" }
    }

    pub fn keep_games(&mut self) {
        if self.store.save("games", &self.games.kept).is_err() {
            self.say("I could not save that. The disk may be full.");
        }
    }

    /// Goes on with the one that was begun, or asks how a new one should be.
    pub fn open_game(&mut self, kind: Kind, ctx: &Context) {
        if self.page != Page::Games {
            self.go(Page::Games, ctx);
        }
        if self.games.kept.is_waiting(kind) {
            self.show_game(kind);
            self.say(format!("Here is your {}, as you left it.", kind.name().to_lowercase()));
        } else {
            self.games.wrong = None;
            self.open_sheet(Sheet::NewGame(kind));
        }
    }

    fn show_game(&mut self, kind: Kind) {
        self.games.open = Some(kind);
        (self.games.at, self.games.first, self.games.hint, self.games.across) = (None, None, None, true);
        self.list_page = 0;
        if kind == Kind::Crossword && let Some(game) = &self.games.kept.crossword {
            // Begins at the first clue that has no answer yet.
            let clue = game.clues.iter().find(|clue| !game.is_right(clue)).or(game.clues.first());
            if let Some(clue) = clue {
                (self.games.at, self.games.across) = (Some(clue.y * game.width + clue.x), clue.across);
            }
        }
    }

    pub fn close_game(&mut self) {
        self.games.open = None;
    }

    /// Makes one as it was chosen. Says why not, when it can't.
    pub fn make_game(&mut self, kind: Kind) -> bool {
        let chance = &mut Chance::now();
        let kept = &mut self.games.kept;
        let level = kept.level;
        let words = if kept.use_own && kind.has_themes() { games::own_words(&kept.own) } else { games::words_of(kept.theme.as_deref()) };
        if kind.has_themes() && words.len() < 4 {
            self.games.wrong = Some("Please write at least four words, each on its own line. Each needs three letters or more.");
            return false;
        }
        match kind {
            Kind::Sudoku => {
                let size = if [4, 6].contains(&kept.size) { kept.size } else { 9 };
                kept.sudoku = Some(Sudoku::make(size, level, chance));
            }
            Kind::Crossword => match Crossword::make(&words, level, chance) {
                Some(made) => kept.crossword = Some(made),
                None => {
                    self.games.wrong = Some("Those words have no letters in common, so they can't cross. Please add some more.");
                    return false;
                }
            },
            Kind::Search => kept.search = Some(Search::make(&words, level, chance)),
            Kind::Jumble => kept.jumble = games::jumble(&words, level, chance),
            Kind::Pairs => {
                let made = Pairs::make(level, chance);
                let wanted = made.cards.len() / 2;
                kept.photos.clear();
                if kept.use_photos {
                    let mut photos: Vec<_> = self.files.iter().filter(|item| item.kind == files::Kind::Photo && !item.online_only).map(|item| item.path.clone()).collect();
                    chance.mix(&mut photos);
                    photos.truncate(wanted);
                    if photos.len() < wanted {
                        self.games.wrong = Some("There are not enough photographs in your Pictures folder for this one. Please choose Easy, or the drawings.");
                        return false;
                    }
                    kept.photos = photos;
                }
                kept.pairs = Some(made);
            }
        }
        self.games.wrong = None;
        self.keep_games();
        self.show_game(kind);
        true
    }

    /// Something was filled in: keeps it, and says when all of it is right.
    pub fn game_moved(&mut self, kind: Kind) {
        self.games.hint = None;
        self.keep_games();
        if !self.games.kept.is_waiting(kind) {
            self.say(match kind {
                Kind::Search => "Well done. You have found every word.",
                Kind::Pairs => "Well done. You have found every pair.",
                _ => "Well done. All of it is right.",
            });
        }
    }

    pub fn print_game(&mut self, kind: Kind, ctx: &Context) {
        let pages = pages(&self.games.kept, kind);
        if !pages.is_empty() {
            self.close_sheets(ctx);
            self.print(icon_of(kind), "Games", kind.name(), Source::Drawing(pages), ctx);
        }
    }
}

const PAGE: (f32, f32) = companion_paper::A4;

fn title(text: &str) -> Mark {
    Mark::Words { middle: (PAGE.0 / 2.0, 52.0), size: 28.0, bold: true, text: text.into() }
}

fn under(y: f32, text: &str) -> Mark {
    Mark::Column { at: (56.0, y), room: (PAGE.0 - 112.0, PAGE.1 - y - 40.0), size: 16.0, text: vec![(text.into(), false)] }
}

/// The puzzle in large print, and the answers on a page of their own.
pub fn pages(kept: &Kept, kind: Kind) -> Vec<Vec<Mark>> {
    match kind {
        Kind::Sudoku => kept.sudoku.as_ref().map_or_else(Vec::new, |game| {
            let given: Vec<u8> = game.answer.iter().zip(&game.given).map(|(number, given)| if *given { *number } else { 0 }).collect();
            let mut first = sudoku_on_paper(game.size, &given, 495.0);
            first.push(title("Sudoku"));
            first.push(under(610.0, &format!("Put the numbers 1 to {} in the empty squares. Each number goes once in every row, once in every column, and once in every box with a thick edge.", game.size)));
            let mut answers = sudoku_on_paper(game.size, &game.answer, 330.0);
            answers.push(title("Sudoku: the answers"));
            vec![first, answers]
        }),
        Kind::Crossword => kept.crossword.as_ref().map_or_else(Vec::new, |game| {
            let mut first = crossword_on_paper(game, false);
            first.push(title("Crossword"));
            let mut text = Vec::new();
            for across in [true, false] {
                text.push((if across { "Across" } else { "Down" }.to_owned(), true));
                text.extend(game.clues.iter().filter(|clue| clue.across == across).map(|clue| (format!("{}.  {} ({})", clue.number, clue.clue, clue.length()), false)));
            }
            let clues = vec![title("Crossword: the clues"), Mark::Column { at: (56.0, 74.0), room: (PAGE.0 - 112.0, PAGE.1 - 124.0), size: 20.0, text }];
            let mut answers = crossword_on_paper(game, true);
            answers.push(title("Crossword: the answers"));
            vec![first, clues, answers]
        }),
        Kind::Search => kept.search.as_ref().map_or_else(Vec::new, |game| {
            let mut first = search_on_paper(game, false);
            first.push(title("Word search"));
            let names: Vec<&str> = game.words.iter().map(|one| one.word.as_str()).collect();
            first.push(Mark::Column { at: (56.0, 598.0), room: (PAGE.0 - 112.0, 205.0), size: 22.0, text: vec![(names.join(",  "), true)] });
            let mut answers = search_on_paper(game, true);
            answers.push(title("Word search: the answers"));
            vec![first, answers]
        }),
        Kind::Jumble => {
            if kept.jumble.is_empty() {
                return Vec::new();
            }
            let mut first = vec![title("Jumbled words")];
            for (index, one) in kept.jumble.iter().enumerate() {
                let y = 84.0 + index as f32 * 88.0;
                let spaced: Vec<String> = one.mixed.chars().map(String::from).collect();
                let clue = if one.clue.is_empty() { "One of your own words" } else { &one.clue };
                first.push(Mark::Column { at: (56.0, y), room: (260.0, 78.0), size: 24.0, text: vec![(format!("{}.  {}", index + 1, spaced.join(" ")), true)] });
                first.push(Mark::Column { at: (56.0, y + 42.0), room: (300.0, 40.0), size: 15.0, text: vec![(clue.into(), false)] });
                first.push(Mark::Line { from: (350.0, y + 34.0), to: (PAGE.0 - 56.0, y + 34.0), thick: 1.2 });
            }
            let answers = kept.jumble.iter().enumerate().map(|(index, one)| (format!("{}.  {}", index + 1, one.word), false)).collect();
            vec![first, vec![title("Jumbled words: the answers"), Mark::Column { at: (56.0, 80.0), room: (PAGE.0 - 112.0, 700.0), size: 20.0, text: answers }]]
        }
        Kind::Pairs => Vec::new(),
    }
}

fn sudoku_on_paper(size: usize, numbers: &[u8], side: f32) -> Vec<Mark> {
    let (left, top, cell) = ((PAGE.0 - side) / 2.0, 92.0, side / size as f32);
    let (wide, tall) = box_of(size);
    let mut marks = Vec::new();
    for step in 0..=size {
        let along = step as f32 * cell;
        let thick = |every: usize| if step % every == 0 { 3.0 } else { 0.8 };
        marks.push(Mark::Line { from: (left + along, top), to: (left + along, top + side), thick: thick(wide) });
        marks.push(Mark::Line { from: (left, top + along), to: (left + side, top + along), thick: thick(tall) });
    }
    for (at, number) in numbers.iter().enumerate().filter(|(_, number)| **number != 0) {
        let middle = (left + (at % size) as f32 * cell + cell / 2.0, top + (at / size) as f32 * cell + cell / 2.0);
        marks.push(Mark::Words { middle, size: cell * 0.62, bold: false, text: number.to_string() });
    }
    marks
}

fn crossword_on_paper(game: &Crossword, answers: bool) -> Vec<Mark> {
    let cell = (495.0 / game.width as f32).min(680.0 / game.height as f32).min(if answers { 32.0 } else { 54.0 });
    let (left, top) = ((PAGE.0 - cell * game.width as f32) / 2.0, 92.0);
    let mut marks = Vec::new();
    for (at, letter) in game.cells.iter().enumerate().filter_map(|(at, letter)| letter.map(|letter| (at, letter))) {
        let (x, y) = (left + (at % game.width) as f32 * cell, top + (at / game.width) as f32 * cell);
        let corners = [(x, y), (x + cell, y), (x + cell, y + cell), (x, y + cell), (x, y)];
        marks.extend(corners.windows(2).map(|pair| Mark::Line { from: pair[0], to: pair[1], thick: 1.3 }));
        if let Some(number) = game.number_at(at) {
            marks.push(Mark::Words { middle: (x + cell * 0.2, y + cell * 0.2), size: cell * 0.28, bold: true, text: number.to_string() });
        }
        if answers {
            marks.push(Mark::Words { middle: (x + cell * 0.55, y + cell * 0.58), size: cell * 0.6, bold: false, text: letter.to_string() });
        }
    }
    marks
}

fn search_on_paper(game: &Search, answers: bool) -> Vec<Mark> {
    let side = if answers { 380.0 } else { 495.0 };
    let (left, top, cell) = ((PAGE.0 - side) / 2.0, 92.0, side / game.size as f32);
    let place = |at: usize| (left + (at % game.size) as f32 * cell, top + (at / game.size) as f32 * cell);
    let inside = |at: usize| game.words.iter().any(|one| one.squares.contains(&at));
    let mut marks: Vec<Mark> = Vec::new();
    for (at, letter) in game.letters.iter().enumerate() {
        let (x, y) = place(at);
        if answers && inside(at) {
            marks.push(Mark::Box { at: (x, y), size: (cell, cell), grey: 205 });
        }
        marks.push(Mark::Words { middle: (x + cell / 2.0, y + cell / 2.0), size: cell * 0.62, bold: answers && inside(at), text: letter.to_string() });
    }
    for (from, to) in [((0.0, 0.0), (side, 0.0)), ((side, 0.0), (side, side)), ((side, side), (0.0, side)), ((0.0, side), (0.0, 0.0))] {
        marks.push(Mark::Line { from: (left + from.0, top + from.1), to: (left + to.0, top + to.1), thick: 2.0 });
    }
    marks
}
