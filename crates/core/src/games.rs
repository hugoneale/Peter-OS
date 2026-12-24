//! Puzzles, made in a moment on this computer: sudoku, crosswords, word searches,
//! jumbled words and matching pairs. Each one keeps what has been filled in, and
//! can be left and picked up again.

use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::OnceLock};

/// Numbers nobody can guess, or the same ones again for a test.
pub struct Chance(u64);

impl Chance {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn now() -> Self {
        Self(chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default() as u64)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, count: usize) -> usize {
        (self.next() % count.max(1) as u64) as usize
    }

    pub fn mix<T>(&mut self, list: &mut [T]) {
        for at in (1..list.len()).rev() {
            list.swap(at, self.below(at + 1));
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Level {
    #[default]
    Easy,
    Medium,
    Hard,
}

impl Level {
    pub const ALL: [Self; 3] = [Self::Easy, Self::Medium, Self::Hard];

    pub fn name(self) -> &'static str {
        match self {
            Self::Easy => "Easy",
            Self::Medium => "Medium",
            Self::Hard => "Hard",
        }
    }

    fn pick<T>(self, all: [T; 3]) -> T {
        let [easy, medium, hard] = all;
        match self {
            Self::Easy => easy,
            Self::Medium => medium,
            Self::Hard => hard,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Sudoku,
    Crossword,
    Search,
    Jumble,
    Pairs,
}

impl Kind {
    pub const ALL: [Self; 5] = [Self::Sudoku, Self::Crossword, Self::Search, Self::Jumble, Self::Pairs];

    pub fn name(self) -> &'static str {
        match self {
            Self::Sudoku => "Sudoku",
            Self::Crossword => "Crossword",
            Self::Search => "Word search",
            Self::Jumble => "Jumbled words",
            Self::Pairs => "Matching pairs",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Sudoku => "Put each number once in every row, column and box",
            Self::Crossword => "Answer the clues, across and down",
            Self::Search => "Find the words hidden among the letters",
            Self::Jumble => "Put the letters back in order",
            Self::Pairs => "Turn over two pictures that are the same",
        }
    }

    /// Pairs has to be turned over, so it is of no use on paper.
    pub fn prints(self) -> bool {
        self != Self::Pairs
    }

    pub fn has_themes(self) -> bool {
        matches!(self, Self::Crossword | Self::Search | Self::Jumble)
    }
}

/// What is in the middle of being played, and what was chosen last.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Kept {
    pub sudoku: Option<Sudoku>,
    pub crossword: Option<Crossword>,
    pub search: Option<Search>,
    pub jumble: Vec<Jumbled>,
    pub pairs: Option<Pairs>,
    /// The user's own photographs for the pairs, or none for drawings.
    pub photos: Vec<std::path::PathBuf>,
    pub level: Level,
    /// The size of a sudoku, or 0 for the usual.
    pub size: usize,
    pub theme: Option<String>,
    /// The user's own words, one on each line, and whether they are wanted.
    pub own: String,
    pub use_own: bool,
    pub use_photos: bool,
    pub show_wrong: bool,
}

impl Kept {
    /// Whether there is one that has been begun and not finished.
    pub fn is_waiting(&self, kind: Kind) -> bool {
        match kind {
            Kind::Sudoku => self.sudoku.as_ref().is_some_and(|game| !game.is_done()),
            Kind::Crossword => self.crossword.as_ref().is_some_and(|game| !game.is_done()),
            Kind::Search => self.search.as_ref().is_some_and(|game| !game.is_done()),
            Kind::Jumble => self.jumble.iter().any(|one| !one.is_right()),
            Kind::Pairs => self.pairs.as_ref().is_some_and(|game| !game.is_done()),
        }
    }

    pub fn has(&self, kind: Kind) -> bool {
        match kind {
            Kind::Sudoku => self.sudoku.is_some(),
            Kind::Crossword => self.crossword.is_some(),
            Kind::Search => self.search.is_some(),
            Kind::Jumble => !self.jumble.is_empty(),
            Kind::Pairs => self.pairs.is_some(),
        }
    }
}

/// A word, and a clue for it.
pub type Word = (String, String);

/// Everything Companion knows clues for, by what it is about.
pub fn themes() -> &'static [(&'static str, Vec<Word>)] {
    static THEMES: OnceLock<Vec<(&'static str, Vec<Word>)>> = OnceLock::new();
    THEMES.get_or_init(|| {
        let mut all: Vec<(&'static str, Vec<Word>)> = Vec::new();
        for line in include_str!("../data/clues.txt").lines() {
            if let Some(theme) = line.strip_prefix("# ") {
                all.push((theme, Vec::new()));
            } else if let (Some((word, clue)), Some(last)) = (line.split_once('|'), all.last_mut()) {
                last.1.push((word.into(), clue.into()));
            }
        }
        all
    })
}

/// The words of one theme, or of all of them.
pub fn words_of(theme: Option<&str>) -> Vec<Word> {
    themes().iter().filter(|(name, _)| theme.is_none_or(|theme| theme == *name)).flat_map(|(_, words)| words.clone()).collect()
}

/// Reads somebody's own words, one on each line. What comes after the first word
/// is its clue. Returns those that can be used.
pub fn own_words(text: &str) -> Vec<Word> {
    let mut seen = HashSet::new();
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let (word, clue) = line.split_once([',', ':', '=']).or_else(|| line.split_once(" - ")).or_else(|| line.split_once(char::is_whitespace)).unwrap_or((line, ""));
            let word: String = word.chars().filter(|letter| letter.is_alphabetic()).flat_map(char::to_uppercase).collect();
            let clue = clue.trim_matches([' ', '-', ':', ',']).to_owned();
            ((3..=12).contains(&word.chars().count()) && seen.insert(word.clone())).then_some((word, clue))
        })
        .take(40)
        .collect()
}

// ---- Sudoku -----------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Sudoku {
    /// 4, 6 or 9.
    pub size: usize,
    pub answer: Vec<u8>,
    pub given: Vec<bool>,
    /// 0 is empty.
    pub put: Vec<u8>,
    /// Small numbers that somebody is thinking of, one bit each.
    pub notes: Vec<u16>,
}

/// How wide and tall each box is.
pub fn box_of(size: usize) -> (usize, usize) {
    match size {
        4 => (2, 2),
        6 => (3, 2),
        _ => (3, 3),
    }
}

/// The places that share a row, a column or a box with this one.
fn together(size: usize, at: usize) -> impl Iterator<Item = usize> {
    let (wide, tall) = box_of(size);
    let (row, column) = (at / size, at % size);
    (0..size * size).filter(move |other| *other != at && (other / size == row || other % size == column || (other / size / tall == row / tall && other % size / wide == column / wide)))
}

/// Which numbers could go there, one bit each.
fn could(size: usize, grid: &[u8], at: usize) -> u16 {
    together(size, at).fold((1 << (size + 1)) - 2, |left, other| left & !(1 << grid[other]))
}

/// Fills it in, stopping after this many ways to do it.
fn solve(size: usize, grid: &mut [u8], most: usize, chance: &mut Option<&mut Chance>) -> usize {
    // The place with the fewest choices first, which keeps this quick.
    let next = (0..grid.len()).filter(|at| grid[*at] == 0).map(|at| (could(size, grid, at).count_ones(), at)).min();
    let Some((_, at)) = next else { return 1 };
    let mut numbers: Vec<u8> = (1..=size as u8).filter(|number| could(size, grid, at) & (1 << number) != 0).collect();
    if let Some(chance) = chance {
        chance.mix(&mut numbers);
    }
    let mut ways = 0;
    for number in numbers {
        grid[at] = number;
        ways += solve(size, grid, most - ways, chance);
        if ways >= most {
            return ways;
        }
    }
    grid[at] = 0;
    ways
}

/// Whether it can be done one certain step at a time, without trying things out.
fn is_gentle(size: usize, grid: &[u8]) -> bool {
    let mut grid = grid.to_vec();
    loop {
        let empty: Vec<usize> = (0..grid.len()).filter(|at| grid[*at] == 0).collect();
        if empty.is_empty() {
            return true;
        }
        let step = empty.iter().find_map(|at| {
            let here = could(size, &grid, *at);
            if here.count_ones() == 1 {
                return Some((*at, here.trailing_zeros() as u8));
            }
            // The only place for a number in its row, column or box.
            let (wide, tall) = box_of(size);
            let (row, column) = (at / size, at % size);
            let groups: [&dyn Fn(usize) -> bool; 3] = [&|other| other / size == row, &|other| other % size == column, &|other| other / size / tall == row / tall && other % size / wide == column / wide];
            groups.iter().find_map(|group| {
                let others = empty.iter().filter(|other| *other != at && group(**other)).fold(0, |all, other| all | could(size, &grid, *other));
                let only = here & !others;
                (only.count_ones() == 1).then(|| (*at, only.trailing_zeros() as u8))
            })
        });
        let Some((at, number)) = step else { return false };
        grid[at] = number;
    }
}

impl Sudoku {
    pub fn make(size: usize, level: Level, chance: &mut Chance) -> Self {
        let cells = size * size;
        let mut answer = vec![0; cells];
        solve(size, &mut answer, 1, &mut Some(chance));
        let keep = match size {
            4 => level.pick([8, 6, 5]),
            6 => level.pick([20, 15, 11]),
            _ => level.pick([42, 34, 27]),
        };
        let mut grid = answer.clone();
        let mut order: Vec<usize> = (0..cells).collect();
        chance.mix(&mut order);
        let mut left = cells;
        for at in order {
            // Two at a time, opposite each other, as in a newspaper.
            let pair = cells - 1 - at;
            if grid[at] == 0 || left <= keep {
                continue;
            }
            let before = (grid[at], grid[pair]);
            (grid[at], grid[pair]) = (0, 0);
            let fair = if level == Level::Hard { solve(size, &mut grid.clone(), 2, &mut None) == 1 } else { is_gentle(size, &grid) };
            if fair {
                left -= if at == pair { 1 } else { 2 };
            } else {
                (grid[at], grid[pair]) = before;
            }
        }
        Self { size, given: grid.iter().map(|number| *number != 0).collect(), put: grid, answer, notes: vec![0; cells] }
    }

    /// Puts a number there, or takes it away when it is 0.
    pub fn put(&mut self, at: usize, number: u8) {
        if !self.given[at] {
            self.put[at] = number;
            if number != 0 {
                self.notes[at] = 0;
                for other in together(self.size, at).collect::<Vec<_>>() {
                    self.notes[other] &= !(1 << number);
                }
            }
        }
    }

    /// Places where the same number is twice in a row, a column or a box.
    pub fn clashes(&self) -> Vec<usize> {
        (0..self.put.len()).filter(|at| self.put[*at] != 0 && together(self.size, *at).any(|other| self.put[other] == self.put[*at])).collect()
    }

    pub fn is_done(&self) -> bool {
        self.put == self.answer
    }

    /// How many of this number are still to be put in.
    pub fn left_of(&self, number: u8) -> usize {
        self.size.saturating_sub(self.put.iter().filter(|put| **put == number).count())
    }
}

// ---- Crossword --------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Clue {
    pub number: usize,
    pub across: bool,
    pub x: usize,
    pub y: usize,
    pub word: String,
    pub clue: String,
}

impl Clue {
    pub fn length(&self) -> usize {
        self.word.chars().count()
    }

    /// The square of each of its letters.
    pub fn squares(&self, width: usize) -> impl Iterator<Item = usize> {
        let (start, step) = (self.y * width + self.x, if self.across { 1 } else { width });
        (0..self.length()).map(move |index| start + index * step)
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Crossword {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Option<char>>,
    pub put: Vec<Option<char>>,
    /// Across first, each in order of its number.
    pub clues: Vec<Clue>,
}

struct Laid {
    word: Vec<char>,
    which: usize,
    x: usize,
    y: usize,
    across: bool,
}

/// One try at laying words so that they cross.
fn lay(words: &[Word], size: usize, most: usize, chance: &mut Chance) -> Vec<Laid> {
    let mut grid = vec![None::<char>; size * size];
    let mut laid: Vec<Laid> = Vec::new();
    let mut order: Vec<usize> = (0..words.len()).collect();
    chance.mix(&mut order);
    // Longer ones first, more or less, because they are harder to find room for.
    order.sort_by_key(|which| std::cmp::Reverse(words[*which].0.chars().count() / 3));
    for round in 0..2 {
        for which in &order {
            if laid.len() >= most || laid.iter().any(|one| one.which == *which) {
                continue;
            }
            let word: Vec<char> = words[*which].0.chars().collect();
            if word.len() > size {
                continue;
            }
            if laid.is_empty() {
                let (x, y) = ((size - word.len()) / 2, size / 2);
                word.iter().enumerate().for_each(|(index, letter)| grid[y * size + x + index] = Some(*letter));
                laid.push(Laid { word, which: *which, x, y, across: true });
                continue;
            }
            let mut best: Option<(i32, usize, usize, bool)> = None;
            for (at, letter) in grid.iter().enumerate().filter_map(|(at, letter)| letter.map(|letter| (at, letter))) {
                for index in (0..word.len()).filter(|index| word[*index] == letter) {
                    for across in [true, false] {
                        let (x, y) = (at % size, at / size);
                        let Some((x, y)) = (if across { x.checked_sub(index).map(|x| (x, y)) } else { y.checked_sub(index).map(|y| (x, y)) }) else { continue };
                        if let Some(score) = fits(&grid, size, &word, x, y, across) {
                            let score = score * 10 + chance.below(6) as i32;
                            if best.is_none_or(|(before, ..)| score > before) {
                                best = Some((score, x, y, across));
                            }
                        }
                    }
                }
            }
            if let Some((_, x, y, across)) = best {
                let step = if across { 1 } else { size };
                word.iter().enumerate().for_each(|(index, letter)| grid[y * size + x + index * step] = Some(*letter));
                laid.push(Laid { word, which: *which, x, y, across });
            }
        }
        if round == 0 && laid.len() >= most {
            break;
        }
    }
    laid
}

/// How many letters it shares there, if it can go there without touching others by its side.
fn fits(grid: &[Option<char>], size: usize, word: &[char], x: usize, y: usize, across: bool) -> Option<i32> {
    let (dx, dy) = if across { (1, 0) } else { (0, 1) };
    if x + dx * word.len() > size || y + dy * word.len() > size {
        return None;
    }
    let at = |x: isize, y: isize| {
        let inside = x >= 0 && y >= 0 && x < size as isize && y < size as isize;
        inside.then(|| grid[y as usize * size + x as usize]).flatten()
    };
    let (x, y, dx, dy) = (x as isize, y as isize, dx as isize, dy as isize);
    let length = word.len() as isize;
    if at(x - dx, y - dy).is_some() || at(x + dx * length, y + dy * length).is_some() {
        return None;
    }
    let mut shared = 0;
    for (index, letter) in word.iter().enumerate() {
        let (x, y) = (x + dx * index as isize, y + dy * index as isize);
        match at(x, y) {
            Some(there) if there == *letter => shared += 1,
            Some(_) => return None,
            None if at(x + dy, y + dx).is_some() || at(x - dy, y - dx).is_some() => return None,
            None => {}
        }
    }
    (shared > 0 && shared < length as i32).then_some(shared)
}

impl Crossword {
    /// Returns nothing when the words can't be made to cross.
    pub fn make(words: &[Word], level: Level, chance: &mut Chance) -> Option<Self> {
        let size = level.pick([9, 11, 13]).max(words.iter().take(40).map(|(word, _)| word.chars().count()).min().unwrap_or(3));
        let (most, longest) = (level.pick([8, 13, 19]), level.pick([7, 9, 12]));
        let some: Vec<Word> = words.iter().filter(|(word, _)| word.chars().count() <= longest).cloned().collect();
        let words = if some.len() >= 4 { &some } else { words };
        let size = size.max(words.iter().map(|(word, _)| word.chars().count()).max().unwrap_or(0).min(13));
        let mut best: Option<(i32, Vec<Laid>)> = None;
        for _ in 0..40 {
            let laid = lay(words, size, most.min(words.len()), chance);
            let (left, right, top, bottom) = edges(&laid);
            // As many words as can be, in as small and square a space.
            let score = laid.len() as i32 * 20 - ((right - left) as i32 + (bottom - top) as i32);
            if best.as_ref().is_none_or(|(before, _)| score > *before) {
                best = Some((score, laid));
            }
        }
        let (_, laid) = best.filter(|(_, laid)| laid.len() > 1)?;
        let (left, right, top, bottom) = edges(&laid);
        let (width, height) = (right - left, bottom - top);
        let mut cells = vec![None; width * height];
        let mut starts: Vec<usize> = Vec::new();
        for one in &laid {
            let start = (one.y - top) * width + one.x - left;
            starts.push(start);
            for (index, letter) in one.word.iter().enumerate() {
                cells[start + index * if one.across { 1 } else { width }] = Some(*letter);
            }
        }
        starts.sort_unstable();
        starts.dedup();
        let mut clues: Vec<Clue> = laid
            .iter()
            .map(|one| {
                let (x, y) = (one.x - left, one.y - top);
                let number = starts.binary_search(&(y * width + x)).unwrap_or(0) + 1;
                let clue = &words[one.which].1;
                let clue = if clue.is_empty() { "One of your own words".to_owned() } else { clue.clone() };
                Clue { number, across: one.across, x, y, word: one.word.iter().collect(), clue }
            })
            .collect();
        clues.sort_by_key(|clue| (!clue.across, clue.number));
        Some(Self { width, height, put: vec![None; cells.len()], cells, clues })
    }

    pub fn number_at(&self, at: usize) -> Option<usize> {
        self.clues.iter().find(|clue| clue.y * self.width + clue.x == at).map(|clue| clue.number)
    }

    pub fn is_done(&self) -> bool {
        self.put == self.cells
    }

    pub fn is_right(&self, clue: &Clue) -> bool {
        clue.squares(self.width).all(|at| self.put[at] == self.cells[at])
    }

    /// The clues that this square belongs to.
    pub fn clues_at(&self, at: usize) -> Vec<usize> {
        (0..self.clues.len()).filter(|index| self.clues[*index].squares(self.width).any(|one| one == at)).collect()
    }
}

fn edges(laid: &[Laid]) -> (usize, usize, usize, usize) {
    laid.iter().fold((usize::MAX, 0, usize::MAX, 0), |(left, right, top, bottom), one| {
        let (wide, tall) = if one.across { (one.word.len(), 1) } else { (1, one.word.len()) };
        (left.min(one.x), right.max(one.x + wide), top.min(one.y), bottom.max(one.y + tall))
    })
}

// ---- Word search ------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Hidden {
    pub word: String,
    /// The square of each letter, in order.
    pub squares: Vec<usize>,
    pub found: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Search {
    pub size: usize,
    pub letters: Vec<char>,
    pub words: Vec<Hidden>,
}

const WAYS: [(isize, isize); 8] = [(1, 0), (0, 1), (1, 1), (1, -1), (-1, 0), (0, -1), (-1, -1), (-1, 1)];

/// The squares from one place in one direction, if they are all there.
fn line(size: usize, from: usize, way: (isize, isize), length: usize) -> Option<Vec<usize>> {
    let (x, y) = ((from % size) as isize, (from / size) as isize);
    let side = size as isize;
    (0..length as isize)
        .map(|step| {
            let (x, y) = (x + way.0 * step, y + way.1 * step);
            ((0..side).contains(&x) && (0..side).contains(&y)).then(|| (y * side + x) as usize)
        })
        .collect()
}

impl Search {
    pub fn make(words: &[Word], level: Level, chance: &mut Chance) -> Self {
        let longest = words.iter().map(|(word, _)| word.chars().count()).max().unwrap_or(3);
        let size = level.pick([9, 12, 14]);
        // Somebody's own long word still gets in.
        let size = if words.iter().all(|(word, _)| word.chars().count() > size) { longest } else { size };
        let (most, ways) = (level.pick([7, 11, 15]), level.pick([2, 4, 8]));
        let mut order: Vec<&str> = words.iter().map(|(word, _)| word.as_str()).filter(|word| word.chars().count() <= size).collect();
        chance.mix(&mut order);
        let mut grid = vec![None::<char>; size * size];
        let mut hidden: Vec<Hidden> = Vec::new();
        for word in order {
            // "Rose" inside "Primrose" would be found twice.
            if hidden.len() >= most || hidden.iter().any(|one| one.word.contains(word) || word.contains(&one.word)) {
                continue;
            }
            let letters: Vec<char> = word.chars().collect();
            let place = (0..200).find_map(|_| {
                let squares = line(size, chance.below(size * size), WAYS[chance.below(ways)], letters.len())?;
                squares.iter().zip(&letters).all(|(at, letter)| grid[*at].is_none_or(|there| there == *letter)).then_some(squares)
            });
            if let Some(squares) = place {
                squares.iter().zip(&letters).for_each(|(at, letter)| grid[*at] = Some(*letter));
                hidden.push(Hidden { word: word.to_owned(), squares, found: false });
            }
        }
        hidden.sort_by(|a, b| a.word.cmp(&b.word));
        // Letters of the words themselves, so that nothing stands out.
        let used: Vec<char> = hidden.iter().flat_map(|one| one.word.chars()).chain("AEIORSTNL".chars()).collect();
        let mut letters: Vec<char> = Vec::new();
        for _ in 0..60 {
            letters = grid.iter().map(|letter| letter.unwrap_or_else(|| used[chance.below(used.len())])).collect();
            if is_clean(size, &letters, &hidden) {
                break;
            }
        }
        if !is_clean(size, &letters, &hidden) {
            // Nothing can be spelled without vowels.
            letters = grid.iter().map(|letter| letter.unwrap_or_else(|| ['B', 'D', 'G', 'K', 'L', 'M', 'R', 'V'][chance.below(8)])).collect();
        }
        Self { size, letters, words: hidden }
    }

    /// The straight line from one square to another, if there is one.
    pub fn between(&self, from: usize, to: usize) -> Option<Vec<usize>> {
        let (dx, dy) = ((to % self.size) as isize - (from % self.size) as isize, (to / self.size) as isize - (from / self.size) as isize);
        if dx != 0 && dy != 0 && dx.abs() != dy.abs() {
            return None;
        }
        line(self.size, from, (dx.signum(), dy.signum()), dx.abs().max(dy.abs()) as usize + 1)
    }

    /// Marks the word that goes between these two squares, either way round.
    pub fn choose(&mut self, from: usize, to: usize) -> Option<String> {
        let squares = self.between(from, to)?;
        let backwards: Vec<usize> = squares.iter().rev().copied().collect();
        let one = self.words.iter_mut().find(|one| !one.found && (one.squares == squares || one.squares == backwards))?;
        one.found = true;
        Some(one.word.clone())
    }

    pub fn is_done(&self) -> bool {
        self.words.iter().all(|one| one.found)
    }
}

/// Nothing rude has appeared by chance, and each word is there only once.
fn is_clean(size: usize, letters: &[char], hidden: &[Hidden]) -> bool {
    (0..letters.len()).all(|from| {
        WAYS.iter().all(|way| {
            let Some(longest) = (3..=8).rev().find_map(|length| line(size, from, *way, length)) else { return true };
            let text: String = longest.iter().map(|at| letters[*at].to_ascii_lowercase()).collect();
            (3..=text.len()).all(|end| text.is_char_boundary(end) && !crate::words::is_rude(&text[..end])) || !text.is_ascii()
        })
    }) && hidden.iter().all(|one| {
        let word: Vec<char> = one.word.chars().collect();
        let length = word.len();
        let count = (0..letters.len()).flat_map(|from| WAYS.iter().filter_map(move |way| line(size, from, *way, length))).filter(|squares| squares.iter().zip(&word).all(|(at, letter)| letters[*at] == *letter)).count();
        // The same both ways round, such as "level".
        count <= if word.iter().eq(word.iter().rev()) { 2 } else { 1 }
    })
}

// ---- Jumbled words ----------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Jumbled {
    pub word: String,
    pub mixed: String,
    pub clue: String,
    pub typed: String,
    /// How many of its first letters have been given away.
    pub help: usize,
}

impl Jumbled {
    pub fn is_right(&self) -> bool {
        let typed: String = self.typed.chars().filter(|letter| !letter.is_whitespace()).flat_map(char::to_uppercase).collect();
        typed == self.word
    }
}

pub fn jumble(words: &[Word], level: Level, chance: &mut Chance) -> Vec<Jumbled> {
    let (least, longest) = level.pick([(3, 5), (5, 7), (7, 12)]);
    let mut some: Vec<&Word> = words.iter().filter(|(word, _)| (least..=longest).contains(&word.chars().count())).collect();
    if some.len() < 4 {
        some = words.iter().collect();
    }
    chance.mix(&mut some);
    some.into_iter()
        .take(level.pick([6, 8, 8]))
        .map(|(word, clue)| {
            let mut letters: Vec<char> = word.chars().collect();
            for _ in 0..30 {
                chance.mix(&mut letters);
                let mixed: String = letters.iter().collect();
                if mixed != *word && !crate::words::is_rude(&mixed) {
                    break;
                }
            }
            Jumbled { word: word.clone(), mixed: letters.into_iter().collect(), clue: clue.clone(), typed: String::new(), help: 0 }
        })
        .collect()
}

// ---- Matching pairs ---------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Pairs {
    /// Which picture is on each card.
    pub cards: Vec<usize>,
    pub found: Vec<bool>,
    /// The one or two that are face up.
    pub up: Vec<usize>,
    pub turns: usize,
}

impl Pairs {
    pub fn make(level: Level, chance: &mut Chance) -> Self {
        let pairs = level.pick([6, 8, 12]);
        let mut cards: Vec<usize> = (0..pairs * 2).map(|card| card / 2).collect();
        chance.mix(&mut cards);
        Self { found: vec![false; cards.len()], cards, up: Vec::new(), turns: 0 }
    }

    /// Turns one over. Two that do not match stay up until the next is turned,
    /// so there is as much time to look as anybody wants. Returns whether a pair was made.
    pub fn turn(&mut self, card: usize) -> Option<bool> {
        if self.found[card] {
            return None;
        }
        if self.up.len() == 2 {
            self.up.clear();
        }
        if self.up.contains(&card) {
            return None;
        }
        self.up.push(card);
        let [one, two] = self.up[..] else { return None };
        self.turns += 1;
        let same = self.cards[one] == self.cards[two];
        if same {
            (self.found[one], self.found[two]) = (true, true);
            self.up.clear();
        }
        Some(same)
    }

    pub fn is_done(&self) -> bool {
        self.found.iter().all(|found| *found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sudoku_has_one_answer() {
        let mut chance = Chance::new(7);
        for size in [4, 6, 9] {
            for level in Level::ALL {
                for _ in 0..6 {
                    let made = Sudoku::make(size, level, &mut chance);
                    assert_eq!(solve(size, &mut made.put.clone(), 2, &mut None), 1, "{size} {level:?}");
                    assert!((0..size * size).all(|at| !together(size, at).any(|other| made.answer[other] == made.answer[at])));
                    assert!(level == Level::Hard || is_gentle(size, &made.put));
                    let given = made.given.iter().filter(|given| **given).count();
                    assert!(size != 9 || (level.pick([41, 33, 26])..=level.pick([44, 48, 40])).contains(&given), "{level:?} {given}");
                }
            }
        }
    }

    #[test]
    fn numbers_go_in_and_mistakes_can_be_seen() {
        let mut made = Sudoku::make(9, Level::Easy, &mut Chance::new(1));
        let empty = made.given.iter().position(|given| !given).unwrap();
        let given = made.given.iter().position(|given| *given).unwrap();
        let there = made.put[given];
        made.put(given, 0);
        assert_eq!(made.put[given], there, "what was printed stays");
        let twice = together(9, empty).find(|at| made.put[*at] != 0).unwrap();
        made.put(empty, made.put[twice]);
        assert!(made.clashes().contains(&empty) && made.clashes().contains(&twice));
        for at in 0..81 {
            made.put(at, made.answer[at]);
        }
        assert!(made.is_done() && made.clashes().is_empty() && made.left_of(5) == 0);
    }

    #[test]
    fn crosswords_cross_and_every_line_of_letters_is_an_answer() {
        let mut chance = Chance::new(3);
        for level in Level::ALL {
            for (theme, words) in themes() {
                let made = Crossword::make(words, level, &mut chance).unwrap();
                assert!(made.clues.len() >= level.pick([6, 9, 13]), "{theme} {level:?} {}", made.clues.len());
                assert!(made.width <= 13 && made.height <= 13);
                for across in [true, false] {
                    // Every run of two letters or more, found without the clues.
                    let (long, wide) = if across { (made.height, made.width) } else { (made.width, made.height) };
                    let mut runs = Vec::new();
                    for row in 0..long {
                        let text: String = (0..wide).map(|column| if across { row * made.width + column } else { column * made.width + row }).map(|at| made.cells[at].unwrap_or(' ')).collect();
                        runs.extend(text.split(' ').filter(|run| run.len() > 1).map(str::to_owned));
                    }
                    let mut answers: Vec<String> = made.clues.iter().filter(|clue| clue.across == across).map(|clue| clue.word.clone()).collect();
                    runs.sort();
                    answers.sort();
                    assert_eq!(runs, answers, "{theme}");
                }
            }
        }
    }

    #[test]
    fn hidden_words_are_there_once_and_can_be_found() {
        let mut chance = Chance::new(5);
        for level in Level::ALL {
            let mut made = Search::make(&words_of(Some("Animals and birds")), level, &mut chance);
            assert!(made.words.len() >= level.pick([6, 9, 13]), "{level:?} {}", made.words.len());
            assert!(is_clean(made.size, &made.letters, &made.words) || !made.letters.contains(&'E'));
            assert_eq!(made.choose(0, made.size + 2), None);
            for one in made.words.clone() {
                let text: String = one.squares.iter().map(|at| made.letters[*at]).collect();
                assert_eq!(text, one.word);
                // From the last letter to the first is as good.
                assert_eq!(made.choose(*one.squares.last().unwrap(), one.squares[0]), Some(one.word));
            }
            assert!(made.is_done());
        }
    }

    #[test]
    fn jumbled_words_are_never_already_right() {
        let mut chance = Chance::new(9);
        for level in Level::ALL {
            let all = jumble(&words_of(None), level, &mut chance);
            assert!(all.len() >= 6);
            for one in all {
                let sorted = |text: &str| {
                    let mut letters: Vec<char> = text.chars().collect();
                    letters.sort_unstable();
                    letters
                };
                assert!(one.mixed != one.word && sorted(&one.mixed) == sorted(&one.word));
                assert!(Jumbled { typed: format!(" {} ", one.word.to_lowercase()), ..one }.is_right());
            }
        }
    }

    #[test]
    fn pairs_stay_up_until_the_next_is_turned() {
        let mut game = Pairs::make(Level::Easy, &mut Chance::new(2));
        let first = 0;
        let same = (1..12).find(|card| game.cards[*card] == game.cards[0]).unwrap();
        let other = (1..12).find(|card| *card != same).unwrap();
        assert_eq!((game.turn(first), game.turn(other)), (None, Some(false)));
        assert_eq!(game.up, [first, other]);
        assert_eq!((game.turn(first), game.turn(same)), (None, Some(true)));
        assert!(game.found[first] && game.turns == 2);
    }

    #[test]
    fn own_words_can_be_used() {
        let words = own_words("Margaret, that's me\nTom: my grandson\nof\nBiscuit the dog next door\nTom again\nRose-Marie = my sister");
        assert_eq!(words.iter().map(|(word, _)| word.as_str()).collect::<Vec<_>>(), ["MARGARET", "TOM", "BISCUIT", "ROSEMARIE"]);
        assert_eq!((words[1].1.as_str(), words[2].1.as_str()), ("my grandson", "the dog next door"));
        assert!(Crossword::make(&words, Level::Easy, &mut Chance::new(1)).is_some());
        assert_eq!(Search::make(&words, Level::Easy, &mut Chance::new(1)).words.len(), 4);
        assert!(Crossword::make(&own_words("Bob\nZizi"), Level::Easy, &mut Chance::new(1)).is_none());
    }
}
