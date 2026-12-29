//! One layer under every screen for people who need more from a computer:
//! steadier pressing, a larger pointer, a reading band, and reading aloud.
//!
//! Screens do nothing for it. What they already tell screen readers is also what
//! is read out here, so a new screen gets all of this by itself.

use companion_core::settings::{Needs, Pointer};
use eframe::egui::{
    self, Context, Event, Key, PointerButton, Pos2, RawInput, Rect,
    accesskit::{Action, ActionRequest, Node, NodeId, Role, TreeId, TreeUpdate},
    emath::OrderedFloat,
};
use crate::turns::Turns;
use std::collections::{HashMap, HashSet};

/// Something on the screen that can be read out.
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub id: NodeId,
    pub words: String,
    pub place: Rect,
    /// It is part of the page or pop-up that is open, and not of what is around it.
    pub in_page: bool,
    /// Its words have been heard already, in the writing around it.
    pub again: bool,
    /// The main heading of a website.
    pub title: bool,
    /// It can be pressed, or typed in.
    pub press: bool,
}

#[derive(Default)]
pub struct Helper {
    pub needs: Needs,
    /// Whether the lines are wanted at the moment.
    pub wanted: bool,
    /// The page or pop-up that is on top.
    pub page: Option<NodeId>,
    pub lines: Vec<Line>,
    /// What the keyboard is on.
    pub focus: Option<NodeId>,
    /// A question or a pop-up is open, and what is behind it can't be used.
    pub only_page: bool,
    pub turns: Turns,
    show: Option<NodeId>,
    click: Option<NodeId>,
    pressed: Option<f64>,
    skipping: bool,
    down: HashSet<Key>,
    typed: HashMap<Key, f64>,
    rest: Option<Rest>,
}

/// Where the pointer is being held still.
struct Rest {
    at: Pos2,
    since: f64,
    done: bool,
}

/// How far a hand may shake without starting again.
const STILL: f32 = 14.0;

impl Helper {
    /// Moves the page so that this line can be seen.
    pub fn bring_into_view(&mut self, id: NodeId) {
        self.show = Some(id);
    }

    /// From 0 to 1, how close resting is to a press, and where.
    pub fn resting(&self, now: f64) -> Option<(Pos2, f32)> {
        let rest = self.rest.as_ref().filter(|rest| !rest.done && self.needs.rest_to_press > 0.0)?;
        let part = (now - rest.since) as f32 / self.needs.rest_to_press;
        (part > 0.25).then_some((rest.at, part.min(1.0)))
    }

    /// A second press that comes too soon is a shake of the hand.
    fn steady(&mut self, events: &mut Vec<Event>, now: f64) {
        let gap = self.needs.steady.seconds();
        if gap == 0.0 {
            return;
        }
        let mut quiet = false;
        events.retain(|event| match event {
            Event::PointerButton { button: PointerButton::Primary, pressed: true, .. } => {
                self.skipping = self.pressed.is_some_and(|at| now - at < gap);
                self.pressed = Some(now);
                !self.skipping
            }
            Event::PointerButton { button: PointerButton::Primary, pressed: false, .. } => !std::mem::take(&mut self.skipping),
            Event::Key { key, pressed: true, .. } => {
                let held = !self.down.insert(*key);
                let again = self.typed.insert(*key, now).is_some_and(|at| now - at < gap);
                // Holding down an arrow or Backspace is how those are meant to be used.
                let moves = matches!(key, Key::ArrowDown | Key::ArrowUp | Key::ArrowLeft | Key::ArrowRight | Key::Backspace | Key::Delete | Key::PageDown | Key::PageUp);
                quiet = !moves && (held || again);
                !quiet
            }
            Event::Key { key, pressed: false, .. } => {
                self.down.remove(key);
                true
            }
            // The letter that belongs to the key just before it.
            Event::Text(_) => !std::mem::take(&mut quiet),
            _ => true,
        });
    }

    /// The one button of somebody who has only one. Most of these send a space,
    /// Enter or a click. While somebody else is moving the mouse or typing, those
    /// do what they always do.
    fn one_button(&mut self, events: &mut Vec<Event>, now: f64) {
        let seconds = self.needs.take_turns;
        if seconds <= 0.0 {
            return;
        }
        for event in events.iter() {
            match event {
                Event::PointerMoved(_) | Event::MouseWheel { .. } => self.turns.other = Some(now),
                Event::Key { key, pressed: true, .. } if !matches!(key, Key::Space | Key::Enter) => self.turns.other = Some(now),
                _ => {}
            }
        }
        if self.turns.somebody_else(now) {
            return;
        }
        let mut pressed = false;
        events.retain(|event| match event {
            Event::Key { key: Key::Space | Key::Enter, pressed: down, repeat, .. } => {
                pressed |= *down && !*repeat;
                false
            }
            Event::PointerButton { button: PointerButton::Primary, pressed: down, .. } => {
                pressed |= *down;
                false
            }
            Event::Text(text) => text != " ",
            _ => true,
        });
        if pressed {
            self.click = self.turns.press(now);
        } else if let Some(show) = self.turns.go_on(seconds, now) {
            self.show = Some(show);
        }
    }

    /// Presses for somebody who can move the pointer but not press.
    fn rest(&mut self, input: &mut RawInput, now: f64) {
        if self.needs.rest_to_press <= 0.0 {
            self.rest = None;
            return;
        }
        for event in &input.events {
            match event {
                Event::PointerMoved(at) if self.rest.as_ref().is_none_or(|rest| rest.at.distance(*at) > STILL) => {
                    self.rest = Some(Rest { at: *at, since: now, done: false });
                }
                Event::PointerButton { .. } | Event::MouseWheel { .. } => {
                    if let Some(rest) = &mut self.rest {
                        rest.done = true;
                    }
                }
                Event::PointerGone => self.rest = None,
                _ => {}
            }
        }
        if let Some(rest) = self.rest.as_mut().filter(|rest| !rest.done && now - rest.since >= f64::from(self.needs.rest_to_press)) {
            rest.done = true;
            for pressed in [true, false] {
                input.events.push(Event::PointerButton { pos: rest.at, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
            }
        }
    }
}

impl egui::Plugin for Helper {
    fn debug_name(&self) -> &'static str {
        "needs"
    }

    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        if input.viewport_id != egui::ViewportId::ROOT {
            return;
        }
        let now = input.time.unwrap_or_else(|| ctx.input(|i| i.time));
        self.steady(&mut input.events, now);
        self.rest(input, now);
        self.one_button(&mut input.events, now);
        if let Some(target_node) = self.click.take() {
            input.events.push(Event::AccessKitActionRequest(ActionRequest { action: Action::Click, target_tree: TreeId::ROOT, target_node, data: None }));
        }
        if let Some(target_node) = self.show.take() {
            input.events.push(Event::AccessKitActionRequest(ActionRequest { action: Action::ScrollIntoView, target_tree: TreeId::ROOT, target_node, data: None }));
        }
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut egui::FullOutput) {
        if let Some(update) = output.platform_output.accesskit_update.as_ref().filter(|update| self.wanted && update.tree.is_some()) {
            self.focus = Some(update.focus);
            self.lines = lines(update, self.page);
            if self.needs.take_turns > 0.0 {
                self.turns.see(&self.lines, self.only_page, ctx.input(|i| i.time));
            }
        }
    }
}

fn lines(update: &TreeUpdate, page: Option<NodeId>) -> Vec<Line> {
    let nodes: HashMap<NodeId, &Node> = update.nodes.iter().map(|(id, node)| (*id, node)).collect();
    let mut found: Vec<Line> = Vec::new();
    // Deepest first in, last out, so that they come in the order they are drawn.
    let mut next: Vec<(NodeId, bool)> = update.tree.iter().map(|tree| (tree.root, false)).collect();
    let mut seen = HashSet::new();
    while let Some((id, inside)) = next.pop() {
        let Some(node) = nodes.get(&id).filter(|_| seen.insert(id)) else { continue };
        let inside = inside || Some(id) == page;
        next.extend(node.children().iter().rev().map(|child| (*child, inside)));
        let Some(words) = words(node) else { continue };
        let Some(at) = node.bounds() else { continue };
        let place = Rect::from_min_max(egui::pos2(at.x0 as f32, at.y0 as f32), egui::pos2(at.x1 as f32, at.y1 as f32));
        // The writing on a block is often there twice, once as the block's name.
        if found.iter().rev().take(4).any(|line| line.words.contains(&words) && line.place.expand(4.0).contains_rect(place)) {
            continue;
        }
        found.push(Line { id, words, place, in_page: inside, again: node.description() == Some(crate::web::INSIDE), title: node.role() == Role::Heading && node.level() == Some(0), press: can_press(node) });
    }
    found
}

fn can_press(node: &Node) -> bool {
    let kind = matches!(node.role(), Role::Button | Role::Link | Role::CheckBox | Role::RadioButton | Role::Switch | Role::Tab | Role::TextInput | Role::MultilineTextInput | Role::SearchInput | Role::PasswordInput);
    kind && !node.is_disabled() && node.supports_action(Action::Click)
}

/// How a thing is read out. Nothing for things with no words of their own.
fn words(node: &Node) -> Option<String> {
    if node.is_hidden() {
        return None;
    }
    let name = node.label().unwrap_or_default().trim();
    let value = node.value().unwrap_or_default().trim();
    let named = |kind: &str| (!name.is_empty()).then(|| format!("{name}{}{kind}", if name.ends_with(['.', '?', '!', ',']) { " " } else { ". " }));
    let words = match node.role() {
        Role::PasswordInput => named("A box for something private."),
        Role::TextInput | Role::MultilineTextInput | Role::SearchInput => match (name, value) {
            ("", "") => None,
            ("", value) => Some(value.to_owned()),
            (_, "") => named("An empty box."),
            _ => named(&format!("It says: {value}")),
        },
        Role::Button | Role::Link | Role::CheckBox | Role::RadioButton | Role::Switch | Role::Tab => {
            let kind = match node.role() {
                Role::Link => "A link.",
                Role::CheckBox | Role::Switch | Role::RadioButton => "A choice.",
                _ => "A button.",
            };
            let state = match node.toggled() {
                Some(egui::accesskit::Toggled::True) => " Chosen.",
                _ => "",
            };
            named(&format!("{kind}{state}"))
        }
        // A box around other things says what they are when it gets to them.
        Role::Window | Role::GenericContainer | Role::Pane | Role::Dialog | Role::ScrollView | Role::ScrollBar | Role::Splitter | Role::Group => None,
        _ if !name.is_empty() => Some(name.to_owned()),
        _ if !value.is_empty() => Some(value.to_owned()),
        _ => None,
    }?;
    // The smaller writing on a block.
    let about = node.description().filter(|about| *about != crate::web::INSIDE).map(|about| format!(" {about}.")).unwrap_or_default();
    words.chars().any(char::is_alphanumeric).then(|| words + &about)
}

/// Drawn over everything, after everything else.
pub fn draw(ctx: &Context, needs: &Needs, look: &crate::theme::Look) {
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Debug, egui::Id::unique("needs")));
    let screen = ctx.content_rect();
    let pointer = ctx.pointer_latest_pos().filter(|at| screen.contains(*at));
    if let Some(at) = pointer.filter(|_| needs.band) {
        let half = 46.0 * look.scale;
        let shade = egui::Color32::from_black_alpha(150);
        painter.rect_filled(Rect::from_min_max(screen.min, egui::pos2(screen.right(), at.y - half)), 0.0, shade);
        painter.rect_filled(Rect::from_min_max(egui::pos2(screen.left(), at.y + half), screen.max), 0.0, shade);
        for y in [at.y - half, at.y + half] {
            painter.hline(screen.x_range(), y, egui::Stroke::new(3.0, look.warning));
        }
    }
    if needs.take_turns > 0.0 {
        let lit = ctx.with_plugin(|helper: &mut Helper| helper.turns.place()).flatten();
        if let Some(place) = lit.map(|place| place.expand(6.0).intersect(screen.shrink(4.0))).filter(|place| place.is_positive()) {
            // A dark edge as well as a light one, so that it shows on anything.
            painter.rect_stroke(place, 10.0, egui::Stroke::new(10.0, egui::Color32::BLACK), egui::StrokeKind::Middle);
            painter.rect_stroke(place, 10.0, egui::Stroke::new(6.0, egui::Color32::from_rgb(255, 214, 0)), egui::StrokeKind::Middle);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    let now = ctx.input(|i| i.time);
    if let Some((at, part)) = ctx.with_plugin(|helper: &mut Helper| helper.resting(now)).flatten() {
        let turn = |part: f32| at + 26.0 * egui::Vec2::angled(part * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2);
        painter.circle_stroke(at, 26.0, egui::Stroke::new(9.0, egui::Color32::BLACK));
        let steps = (part * 40.0) as usize + 1;
        let arc = (0..=steps).map(|step| turn(part * step as f32 / steps as f32)).collect();
        painter.add(egui::Shape::line(arc, egui::Stroke::new(5.0, look.warning)));
        ctx.request_repaint();
    }
    let size = match needs.pointer {
        Pointer::Normal => return,
        Pointer::Large => 2.2,
        Pointer::VeryLarge => 3.6,
    };
    if let Some(at) = pointer {
        // The shape everybody knows, with a dark edge and a light middle so that it
        // shows on anything. Drawn in two pieces, which must each bulge outwards.
        ctx.set_cursor_icon(egui::CursorIcon::None);
        let p = |x: f32, y: f32| at + size * egui::vec2(x, y);
        let head = [p(0.0, 0.0), p(12.0, 11.5), p(5.2, 12.0), p(0.0, 17.0)];
        let tail = [p(3.4, 13.0), p(5.8, 11.8), p(9.0, 18.4), p(6.4, 19.6)];
        let edge = egui::Stroke::new(3.0 * size.sqrt(), egui::Color32::BLACK);
        for piece in [&head, &tail] {
            painter.add(egui::Shape::closed_line(piece.to_vec(), edge));
        }
        painter.add(egui::Shape::convex_polygon(tail.to_vec(), egui::Color32::WHITE, egui::Stroke::NONE));
        painter.add(egui::Shape::mesh(triangles(&head)));
    }
}

/// The head of the arrow, which is not quite convex.
fn triangles(at: &[Pos2; 4]) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    for corner in at {
        mesh.colored_vertex(*corner, egui::Color32::WHITE);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh
}

/// The line under the pointer. The smallest, when one is inside another.
pub fn under(lines: &[Line], at: Pos2) -> Option<&Line> {
    lines.iter().filter(|line| line.place.contains(at)).min_by_key(|line| OrderedFloat(line.place.area()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use companion_core::settings::Steady;
    use egui::Modifiers;

    fn press(pressed: bool) -> Event {
        Event::PointerButton { pos: egui::pos2(50.0, 50.0), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    fn key(pressed: bool) -> Event {
        Event::Key { key: Key::A, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }
    }

    #[test]
    fn a_shaking_hand_presses_once() {
        let mut helper = Helper { needs: Needs { steady: Steady::Some, ..Needs::default() }, ..Helper::default() };
        let mut presses = 0;
        for (at, down) in [(0.0, true), (0.1, false), (0.2, true), (0.25, false), (2.0, true), (2.1, false)] {
            let mut events = vec![press(down)];
            helper.steady(&mut events, at);
            presses += events.len();
        }
        assert_eq!(presses, 4, "two presses, each with its release");
        // A letter held down is typed once.
        let mut letters = 0;
        for at in [0.0, 0.5, 0.6, 0.7] {
            let mut events = vec![key(true), Event::Text("a".into())];
            helper.steady(&mut events, at);
            letters += events.iter().filter(|event| matches!(event, Event::Text(_))).count();
        }
        assert_eq!(letters, 1);
    }

    #[test]
    fn resting_presses_once_and_only_after_moving() {
        let mut helper = Helper { needs: Needs { rest_to_press: 1.0, ..Needs::default() }, ..Helper::default() };
        let mut step = |now: f64, moved: Option<Pos2>| {
            let mut input = RawInput { events: moved.map(Event::PointerMoved).into_iter().collect(), ..RawInput::default() };
            helper.rest(&mut input, now);
            input.events.iter().filter(|event| matches!(event, Event::PointerButton { .. })).count()
        };
        assert_eq!(step(0.0, None), 0);
        assert_eq!(step(5.0, Some(egui::pos2(50.0, 50.0))), 0);
        assert_eq!(step(5.6, Some(egui::pos2(56.0, 53.0))), 0, "a small shake");
        assert_eq!(step(6.1, None), 2);
        assert_eq!(step(9.0, None), 0, "not again until it moves away");
        assert_eq!(step(9.1, Some(egui::pos2(200.0, 50.0))), 0);
        assert_eq!(step(10.2, None), 2);
    }
}
