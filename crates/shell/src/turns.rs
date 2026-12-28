//! For somebody who can press only one button. The choices on the screen light up
//! in turn, a few together at first, and one press takes the one that is lit.

use crate::needs::Line;
use eframe::egui::{Rect, accesskit::NodeId};

/// A few choices that light up together.
#[derive(Clone, PartialEq, Debug)]
struct Few(Vec<(NodeId, Rect, String)>);

#[derive(Default)]
pub struct Turns {
    all: Vec<Few>,
    at: usize,
    /// Which one of the few, once they have been chosen.
    inside: Option<usize>,
    since: f64,
    /// How many times it has gone round with nothing pressed.
    rounds: u32,
    /// The mouse or the keyboard is being used in the ordinary way.
    pub other: Option<f64>,
}

/// After this many times round it waits for a press, so that nothing goes on moving.
const ROUNDS: u32 = 3;
/// How many single choices light up together.
const TOGETHER: usize = 4;
/// Somebody helping with the mouse or the keyboard is left alone for this long.
const HELPING: f64 = 2.5;

fn in_a_row(lines: &[&Line]) -> Vec<Few> {
    let mut rows: Vec<Few> = Vec::new();
    for line in lines {
        let one = (line.id, line.place, line.words.clone());
        match rows.last_mut() {
            Some(row) if row.0.iter().all(|(_, place, _)| (place.center().y - line.place.center().y).abs() < place.height().min(line.place.height()) * 0.5) => row.0.push(one),
            _ => rows.push(Few(vec![one])),
        }
    }
    // Things under each other light up a few at a time.
    let mut few: Vec<Few> = Vec::new();
    let mut single = false;
    for row in rows {
        let alone = row.0.len() == 1;
        match few.last_mut() {
            Some(last) if alone && single && last.0.len() < TOGETHER => last.0.extend(row.0),
            _ => few.push(row),
        }
        single = alone;
    }
    few
}

impl Turns {
    /// Takes in what is on the screen now. What is lit stays lit if it is still there.
    pub fn see(&mut self, lines: &[Line], only_page: bool, now: f64) {
        let can = |page: bool| lines.iter().filter(|line| line.press && line.place.is_positive() && line.in_page == page).collect::<Vec<_>>();
        let mut all = in_a_row(&can(true));
        if !only_page {
            all.extend(in_a_row(&can(false)));
        }
        let lit = self.all.get(self.at).and_then(|few| few.0.first()).map(|first| first.0);
        let still = lit.and_then(|lit| all.iter().position(|few| few.0.first().is_some_and(|first| first.0 == lit)));
        let known = self.all.get(self.at).map(|few| few.0.len());
        self.all = all;
        match still {
            Some(at) => {
                self.at = at;
                if self.inside.is_some() && known != Some(self.all[at].0.len()) {
                    (self.inside, self.since) = (None, now);
                }
            }
            None => (self.at, self.inside, self.since, self.rounds) = (0, None, now, 0),
        }
    }

    /// Moves on when it is time. Returns what to bring into view.
    pub fn go_on(&mut self, seconds: f32, now: f64) -> Option<NodeId> {
        if self.all.is_empty() || self.rounds >= ROUNDS || now - self.since < f64::from(seconds) {
            return None;
        }
        self.since = now;
        match self.inside {
            Some(at) if at + 1 < self.all[self.at].0.len() => self.inside = Some(at + 1),
            // Round once more before going back to all of them.
            Some(_) if self.rounds == 0 => (self.inside, self.rounds) = (Some(0), 1),
            Some(_) => (self.inside, self.rounds) = (None, 0),
            None => {
                self.at = (self.at + 1) % self.all.len();
                self.rounds += u32::from(self.at == 0);
            }
        }
        self.lit().first().map(|first| first.0)
    }

    /// The one button. Returns what it presses, if that has been reached.
    pub fn press(&mut self, now: f64) -> Option<NodeId> {
        self.since = now;
        if self.rounds >= ROUNDS {
            (self.at, self.inside, self.rounds) = (0, None, 0);
            return None;
        }
        let few = self.all.get(self.at)?;
        let at = match self.inside {
            None if few.0.len() > 1 => {
                (self.inside, self.rounds) = (Some(0), 0);
                return None;
            }
            inside => inside.unwrap_or(0),
        };
        let chosen = few.0.get(at).map(|one| one.0);
        (self.inside, self.rounds) = (None, 0);
        chosen
    }

    fn lit(&self) -> &[(NodeId, Rect, String)] {
        let few = self.all.get(self.at).map_or(&[][..], |few| &few.0);
        self.inside.map_or(few, |at| few.get(at..=at).unwrap_or_default())
    }

    pub fn is_waiting(&self) -> bool {
        self.rounds >= ROUNDS
    }

    /// Where the light is. Nothing while it waits.
    pub fn place(&self) -> Option<Rect> {
        let lit = self.lit();
        (!self.is_waiting() && !lit.is_empty()).then(|| lit.iter().fold(Rect::NOTHING, |all, one| all.union(one.1)))
    }

    /// What is lit, for somebody who hears it.
    pub fn words(&self) -> Option<String> {
        let lit = self.lit();
        match (self.is_waiting(), lit) {
            (true, _) | (_, []) => None,
            (_, [one]) => Some(one.2.clone()),
            (_, [first, ..]) => Some(format!("{} and {} more", first.2.split(". ").next().unwrap_or_default(), lit.len() - 1)),
        }
    }

    pub fn somebody_else(&self, now: f64) -> bool {
        self.other.is_some_and(|at| now - at < HELPING)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, vec2};

    fn line(id: u64, x: f32, y: f32, in_page: bool) -> Line {
        Line { id: NodeId(id), words: format!("Choice {id}. A button."), place: Rect::from_min_size(Pos2::new(x, y), vec2(90.0, 40.0)), in_page, again: false, title: false, press: true }
    }

    #[test]
    fn one_button_reaches_everything() {
        // A list at the side, then two rows on the page.
        let lines = [line(1, 0.0, 0.0, false), line(2, 0.0, 50.0, false), line(3, 200.0, 0.0, true), line(4, 300.0, 0.0, true), line(5, 200.0, 60.0, true), line(6, 300.0, 60.0, true)];
        let mut turns = Turns::default();
        turns.see(&lines, false, 0.0);
        assert_eq!(turns.words().unwrap(), "Choice 3 and 1 more", "the page comes first");
        assert_eq!(turns.go_on(2.0, 1.0), None);
        assert_eq!(turns.go_on(2.0, 2.0), Some(NodeId(5)));
        assert_eq!(turns.press(2.5), None);
        turns.go_on(2.0, 4.5);
        turns.see(&lines, false, 4.6);
        assert_eq!(turns.press(5.0), Some(NodeId(6)));
        // It goes back to all of them when nothing inside is wanted.
        turns.see(&lines, false, 5.0);
        turns.press(5.0);
        for at in 1..=4 {
            assert!(turns.inside.is_some());
            turns.go_on(1.0, 5.0 + f64::from(at));
        }
        assert!(turns.inside.is_none());
        // Then it waits, and one press wakes it without choosing anything.
        for at in 0..20 {
            turns.go_on(1.0, 20.0 + f64::from(at));
        }
        assert!(turns.is_waiting() && turns.place().is_none());
        assert_eq!(turns.press(50.0), None);
        assert!(turns.place().is_some());
        // With a question open, only its answers light up.
        turns.see(&lines, true, 51.0);
        assert_eq!(turns.all.len(), 2);
        turns.see(&[], true, 52.0);
        assert_eq!((turns.press(52.0), turns.go_on(1.0, 60.0)), (None, None));
    }
}
