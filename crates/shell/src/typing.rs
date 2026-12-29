//! Everything that is typed goes through here: the large typing box, the words
//! that are offered, and spelling. Screens only say what a box is for.

use crate::{
    theme::Look,
    widgets::{self, Icon, Style},
};
use companion_core::{
    settings::Typing,
    words::{self, Dictionary},
};
use eframe::egui::{
    self, Align, Align2, Area, Color32, Context, Event, Frame, Id, Key, Layout, Margin, Modifiers, Order, Rect, Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo,
    accesskit::{Live, Role},
    text::{CCursor, CCursorRange, LayoutJob, TextFormat},
    text_edit::TextEditState,
    vec2,
};
use std::{ops::Range, sync::Arc};

/// Something whole that can be put in a box, such as an earlier search.
#[derive(Clone, PartialEq, Debug)]
pub struct Hint {
    pub icon: Icon,
    /// What goes into the box.
    pub text: String,
    pub title: String,
    pub about: String,
    /// It was remembered from before, so it can be forgotten again.
    pub remembered: bool,
}

impl Hint {
    pub fn new(icon: Icon, text: impl Into<String>, about: impl Into<String>) -> Self {
        let text = text.into();
        Self { icon, title: text.clone(), text, about: about.into(), remembered: false }
    }
}

type Finder<'a> = Option<&'a dyn Fn(&str) -> Vec<Hint>>;

/// A box for one line.
pub struct Line<'a> {
    pub label: &'a str,
    pub width: f32,
    /// Whether it stands on the dark background.
    pub dark: bool,
    pub size: f32,
    /// The label is written inside while it is empty, and not above it.
    pub inside: bool,
    pub secret: bool,
    /// Whether words are offered. Never for numbers, names and keys.
    pub words: bool,
    pub finder: Finder<'a>,
    /// Choosing a hint also presses the button.
    pub at_once: bool,
    /// What the button is called.
    pub done: &'a str,
}

impl<'a> Line<'a> {
    pub fn new(label: &'a str, width: f32) -> Self {
        Self { label, width, dark: true, size: 22.0, inside: false, secret: false, words: false, finder: None, at_once: false, done: "Done" }
    }
}

/// Shared by every box.
#[derive(Default)]
pub struct Typist {
    pub own: Arc<Dictionary>,
    /// A word was added, so the dictionary has to be saved.
    pub added: Option<String>,
    /// These were forgotten: the label of the box, and the words.
    pub forgotten: Vec<(String, String)>,
    /// What is being looked for at this moment, and in which box.
    pub looking: Option<(String, String)>,
    pub choices: Typing,
    open: Option<Id>,
    /// Which hint the arrow keys are on.
    chosen: Option<usize>,
    /// The words are left out until something else is typed.
    quiet: bool,
    show_secret: bool,
    press: bool,
    /// Tab was pressed with nothing to put in, so the next box is wanted.
    /// The number is how many pictures to wait: boxes under a pop-up can't be used
    /// until the one after it has gone.
    leaving: Option<(Id, u8)>,
    /// Letters were typed, so the words belong beside them.
    typing: Option<Id>,
    /// Where the words are, so that pressing one does not leave the writing.
    strip: Option<Rect>,
    /// The next letter on the keyboard on the screen is a capital.
    capital: bool,
    /// Where that keyboard is, when it is under a page of writing.
    board: Option<Rect>,
    /// The writing that was looked at, and what may be wrong in it.
    checked: Option<(u64, Arc<Vec<Range<usize>>>)>,
    offered: Option<(u64, Arc<Vec<String>>)>,
}

impl egui::Plugin for Typist {
    fn debug_name(&self) -> &'static str {
        "typing"
    }

    fn input_hook(&mut self, _: &Context, input: &mut egui::RawInput) {
        // The button does just what the Enter key does.
        if std::mem::take(&mut self.press) {
            for pressed in [true, false] {
                input.events.push(Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
            }
        }
    }
}

fn typist<R>(ctx: &Context, with: impl FnOnce(&mut Typist) -> R) -> R {
    // Drawings made outside the program, such as in tests, have no plugin yet.
    if ctx.with_plugin(|_: &mut Typist| ()).is_none() {
        ctx.add_plugin(Typist::default());
    }
    ctx.with_plugin(with).unwrap_or_else(|| unreachable!("it was added just above"))
}

pub fn sum(parts: impl std::hash::Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut sum = DefaultHasher::new();
    parts.hash(&mut sum);
    sum.finish()
}

fn byte(text: &str, letter: usize) -> usize {
    text.char_indices().nth(letter).map_or(text.len(), |(at, _)| at)
}

fn cursor(ctx: &Context, id: Id, text: &str) -> usize {
    let range = TextEditState::load(ctx, id).and_then(|state| state.cursor.char_range());
    range.map_or(text.len(), |range| byte(text, range.primary.index.0))
}

fn select(ctx: &Context, id: Id, text: &str, range: Range<usize>) {
    let letter = |at: usize| CCursor::new(text[..at].chars().count());
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(letter(range.start), letter(range.end))));
    state.store(ctx, id);
}

/// Puts a whole word where one was begun, and returns where the cursor belongs.
fn put_in(text: &mut String, range: Range<usize>, word: &str, space: bool) -> usize {
    let after = &text[range.end..];
    let space = if space && !after.starts_with([' ', ',', '.', '?', '!']) { " " } else { "" };
    let step = usize::from(space.is_empty() && after.starts_with(' '));
    text.replace_range(range.clone(), &format!("{word}{space}"));
    range.start + word.len() + space.len() + step
}

/// The words that fit at this place, which are only worked out when it changes.
pub fn offered(ctx: &Context, before: &str) -> Arc<Vec<String>> {
    let (own, known) = typist(ctx, |typist| (typist.own.clone(), typist.offered.clone()));
    let mark = sum((before, own.0.len()));
    if let Some((_, words)) = known.filter(|known| known.0 == mark) {
        return words;
    }
    // Only the end matters, however long a letter is.
    let mut start = before.len().saturating_sub(200);
    while !before.is_char_boundary(start) {
        start += 1;
    }
    let words = Arc::new(words::suggest(&before[start..], &own));
    typist(ctx, |typist| typist.offered = Some((mark, words.clone())));
    words
}

/// Pressing a word or a button beside a box must not stop the typing in it.
fn keep_focus<R>(ctx: &Context, id: Id, keep: bool, draw: impl FnOnce() -> R) -> R {
    let had = ctx.memory(|memory| memory.has_focus(id));
    let answer = draw();
    let mouse = ctx.input(|input| input.pointer.any_pressed() || input.pointer.any_released());
    if keep && had && mouse && !ctx.memory(|memory| memory.has_focus(id)) {
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
    answer
}

/// A box for one line. While it is being used it is shown large, above everything.
pub fn line(ui: &mut Ui, look: &Look, line: &Line, text: &mut String) -> Response {
    let ctx = ui.ctx().clone();
    let id = Id::unique(("typing", line.label));
    ui.vertical(|ui| {
        let mut name = None;
        if !line.inside {
            // A long label goes onto a second line, and pushes nothing aside.
            ui.set_max_width(line.width.max(60.0));
            ui.spacing_mut().item_spacing.y = 6.0;
            let ink = if line.dark { look.on_dark } else { look.ink };
            name = Some(ui.label(RichText::new(line.label).font(look.bold(18.0)).color(ink)).id);
        }
        let margin = if line.inside { Margin::symmetric(12, 11) } else { Margin::symmetric(16, 14) };
        if typist(&ctx, |typist| typist.open) == Some(id) {
            // Its place is kept while the large one is open.
            let words = if line.secret { "•".repeat(text.chars().count()) } else { text.clone() };
            let words = ui.painter().layout_no_wrap(words, look.text(line.size), look.ink);
            let height = words.size().y + margin.sum().y;
            let (rect, _) = ui.allocate_exact_size(vec2(line.width, height), Sense::hover());
            ui.painter().rect(rect, 6.0, look.surface, Stroke::new(4.0, look.warning), StrokeKind::Outside);
            ui.painter().with_clip_rect(rect.shrink(4.0).intersect(ui.clip_rect())).galley(rect.min + margin.left_top(), words, look.ink);
            return large(&ctx, look, line, id, text);
        }
        let leave = typist(&ctx, |typist| match typist.leaving {
            Some((which, 0)) if which == id => typist.leaving.take().is_some(),
            Some((which, wait)) if which == id => {
                typist.leaving = Some((id, wait - 1));
                ctx.request_repaint();
                false
            }
            _ => false,
        });
        if leave {
            // Before this box is drawn, so that it is passed over.
            ctx.memory_mut(|memory| {
                memory.request_focus(id);
                memory.move_focus(egui::FocusDirection::Next);
            });
        }
        let mut edit = TextEdit::singleline(text).id(id).password(line.secret).font(look.text(line.size)).text_color(look.ink).margin(margin).desired_width(line.width);
        if line.inside {
            edit = edit.hint_text(RichText::new(line.label).color(look.ink));
        }
        let mut response = ui.add(edit);
        match name {
            Some(name) => response = response.labelled_by(name),
            None => drop(ctx.accesskit_node_builder(id, |node| node.set_label(line.label))),
        }
        // The old address is replaced by whatever is typed next.
        if line.inside && response.gained_focus() {
            select(&ctx, id, text, 0..text.len());
        }
        widgets::box_edge(ui, look, &response);
        if response.clicked() || response.changed() && response.has_focus() {
            typist(&ctx, |typist| {
                if typist.choices.large {
                    typist.open = Some(id);
                    (typist.chosen, typist.quiet, typist.show_secret) = (None, false, false);
                }
            });
            ctx.request_repaint();
        }
        response
    })
    .inner
}

/// Whether the large box is open.
pub fn is_open(ctx: &Context) -> bool {
    typist(ctx, |typist| typist.open.is_some())
}

/// What has been typed since the last picture.
pub fn letters(ctx: &Context) -> String {
    ctx.input(|input| input.events.iter().filter_map(|event| if let egui::Event::Text(letters) = event { Some(letters.as_str()) } else { None }).collect())
}

/// Puts what has just been typed at the end of a box that is about to have the keyboard.
pub fn begin_with(ctx: &Context, id: Id, text: &mut String) {
    text.push_str(&letters(ctx));
    select(ctx, id, text, text.len()..text.len());
}

fn pressed(ctx: &Context, key: Key) -> bool {
    ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key))
}

fn large(ctx: &Context, look: &Look, line: &Line, id: Id, text: &mut String) -> Response {
    let screen = ctx.content_rect().size();
    let pad = if screen.x < 760.0 { 14.0 } else { 24.0 };
    let width = (980.0 * look.scale.sqrt()).min(screen.x - 24.0) - 2.0 * pad;
    let tallest = screen.y - 32.0 - 2.0 * pad;
    let (choices, chosen, quiet, show) = typist(ctx, |typist| (typist.choices, typist.chosen, typist.quiet, typist.show_secret));

    // What is offered is known before the keys are looked at, because Tab and the
    // arrows only mean something here while there is something to choose.
    let at = cursor(ctx, id, text);
    let hints = match line.finder {
        Some(find) if choices.searches && !quiet => find(text),
        _ => Vec::new(),
    };
    let words = if line.words && choices.words && !quiet { offered(ctx, &text[..at]) } else { Arc::default() };
    let mut chosen = chosen.filter(|chosen| *chosen < hints.len());
    if line.finder.is_some() {
        typist(ctx, |typist| typist.looking = Some((line.label.to_owned(), text.clone())));
    }

    let focused = ctx.memory(|memory| memory.has_focus(id));
    let (mut enter, mut close, mut word, mut hint) = (false, false, None, None);
    if focused {
        if !hints.is_empty() {
            let steps = hints.len() + 1;
            let now = chosen.map_or(0, |chosen| chosen + 1);
            if pressed(ctx, Key::ArrowDown) {
                chosen = ((now + 1) % steps).checked_sub(1);
            } else if pressed(ctx, Key::ArrowUp) {
                chosen = ((now + steps - 1) % steps).checked_sub(1);
            }
        }
        if (chosen.is_some() || !words.is_empty() || !hints.is_empty() && !text.is_empty()) && pressed(ctx, Key::Tab) {
            match chosen {
                Some(chosen) => hint = Some((chosen, false)),
                None if !words.is_empty() => word = Some(0),
                None => hint = Some((0, false)),
            }
        }
        if ctx.input(|input| input.key_pressed(Key::Enter)) {
            enter = true;
            if let Some(chosen) = chosen {
                hint = Some((chosen, true));
            }
        }
    }
    if focused && pressed(ctx, Key::Tab) {
        close = true;
        typist(ctx, |typist| typist.leaving = Some((id, 1)));
    }
    close |= pressed(ctx, Key::Escape);

    let mut changed = false;
    let mut struck = None;
    let frame = Frame::new().fill(look.background).stroke(Stroke::new(4.0, look.warning)).corner_radius(18).inner_margin(Margin::same(pad as i8));
    let area = egui::Modal::default_area(Id::unique("large typing box")).anchor(Align2::CENTER_TOP, vec2(0.0, 16.0));
    // For a moment after it opens the box may not have the keyboard yet.
    let mut lost = ctx.memory(|memory| memory.focused().is_none());
    let before = text.clone();
    let modal = egui::Modal::new(Id::unique("large typing box")).area(area).frame(frame).backdrop_color(Color32::from_black_alpha(150)).show(ctx, |ui| {
        crate::app::App::is_the_page(ui);
        lost |= !ui.is_enabled();
        ui.set_width(width);
        ui.set_max_height(tallest);
        ui.spacing_mut().item_spacing = vec2(10.0, 12.0);
        close |= widgets::heading_with_back(ui, look, line.label, 26.0, "Close");
        let size = if screen.x < 760.0 { 28.0 } else { 34.0 };
        let margin = Margin::symmetric(18, 16);
        let row = look.scale * size * 1.35;
        let response = ScrollArea::vertical().id_salt("large typing").max_height(row * 5.0 + 32.0).show(ui, |ui| {
            let hidden = line.secret && !show;
            let edit = if hidden { TextEdit::singleline(text).password(true) } else { TextEdit::multiline(text) };
            let edit = edit.id(id).return_key(None).lock_focus(true).desired_rows(1).font(look.text(size)).text_color(look.ink).margin(margin).desired_width(width);
            keep_focus(ctx, id, true, || ui.add(edit))
        });
        let response = response.inner;
        ctx.accesskit_node_builder(id, |node| node.set_label(line.label));
        ui.painter().rect_stroke(response.rect, 8.0, Stroke::new(4.0, look.warning), StrokeKind::Outside);
        if response.changed() {
            text.retain(|c| c != '\n' && c != '\r');
            typist(ctx, |typist| (typist.quiet, typist.chosen) = (false, None));
            chosen = None;
        }

        if line.words && choices.words {
            if let Some(pressed) = word_row(ui, look, &words) {
                word = Some(pressed);
            }
        }
        for (index, found) in hints.iter().enumerate() {
            let here = chosen == Some(index);
            let (open, forget) = hint_row(ui, look, found, here);
            if open {
                hint = Some((index, line.at_once));
            } else if forget {
                typist(ctx, |typist| typist.forgotten.push((line.label.to_owned(), found.text.clone())));
            }
        }
        if choices.keys {
            struck = keyboard(ui, look, false);
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let full = !text.is_empty();
            if full && widgets::button(ui, look, None, "Clear", Style::Outline).clicked() {
                text.clear();
                changed = true;
            }
            if widgets::button(ui, look, None, "Paste", Style::Outline).clicked() {
                ctx.memory_mut(|memory| memory.request_focus(id));
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            if line.secret && widgets::button(ui, look, None, if show { "Hide it" } else { "Show it" }, Style::Outline).clicked() {
                typist(ctx, |typist| typist.show_secret = !show);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, look, None, &format!("{}  (Enter)", line.done), Style::Main).clicked() {
                    typist(ctx, |typist| typist.press = true);
                }
            });
        });
        response
    });
    ctx.accesskit_node_builder(modal.response.id, |node| {
        node.set_role(Role::Dialog);
        node.set_label(line.label);
    });
    let mut response = modal.inner;
    if modal.backdrop_response.clicked() {
        close = true;
    }

    // What was typed in that moment is put in here.
    if lost && *text == before {
        let letters = letters(ctx);
        let at = at.min(text.len());
        if !letters.is_empty() && text.is_char_boundary(at) {
            text.insert_str(at, &letters);
            let end = at + letters.len();
            select(ctx, id, text, end..end);
            changed = true;
        }
    }
    if let Some(struck) = &struck {
        let end = strike(text, at, struck);
        select(ctx, id, text, end..end);
        typist(ctx, |typist| (typist.quiet, typist.chosen) = (false, None));
        chosen = None;
        changed = true;
    }
    if let Some(index) = word {
        let end = at.min(text.len());
        let start = words::beginning(&text[..end]);
        if let Some(word) = words.get(index) {
            let end = put_in(text, start..end, word, true);
            select(ctx, id, text, end..end);
            changed = true;
        }
    }
    if let Some((index, go)) = hint {
        text.clone_from(&hints[index].text);
        select(ctx, id, text, text.len()..text.len());
        changed = true;
        typist(ctx, |typist| {
            (typist.chosen, typist.quiet) = (None, true);
            // The next picture sees the Enter key, unless it is down already.
            typist.press |= go && !enter;
        });
        chosen = None;
    }
    if changed {
        response.mark_changed();
    }
    typist(ctx, |typist| typist.chosen = chosen);
    if close || enter {
        typist(ctx, |typist| (typist.open, typist.looking) = (None, None));
        ctx.memory_mut(|memory| memory.surrender_focus(id));
    } else if !response.has_focus() && (changed || !ctx.input(|input| input.key_down(Key::Tab)) && ctx.memory(|memory| memory.focused().is_none())) {
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(400));
    response
}

/// What was pressed on the keyboard on the screen.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Struck {
    Text(String),
    Back,
    Line,
}

/// Four rows of large keys and a space bar, in the places everybody knows.
fn keyboard(ui: &mut Ui, look: &Look, lines: bool) -> Option<Struck> {
    let ctx = ui.ctx().clone();
    let capital = typist(&ctx, |typist| typist.capital);
    let gap = 6.0;
    let width = ui.available_width();
    let one = ((width - gap * 9.0) / 10.0).floor();
    let height = (one * 0.62).clamp(38.0, 54.0);
    let mut struck = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for (row, keys) in ["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm,.?"].iter().enumerate() {
            ui.horizontal(|ui| {
                for key in keys.chars() {
                    let key = if capital && row > 0 { key.to_uppercase().collect::<String>() } else { key.to_string() };
                    if widgets::key(ui, look, &key, vec2(one, height), false).clicked() {
                        struck = Some(Struck::Text(key));
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            let wide = |count: f32| one * count + gap * (count - 1.0);
            if widgets::key(ui, look, "Capital", vec2(wide(2.0), height), capital).clicked() {
                typist(&ctx, |typist| typist.capital = !capital);
            }
            for (sign, count) in [("@", 1.0), ("-", 1.0)] {
                if widgets::key(ui, look, sign, vec2(wide(count), height), false).clicked() {
                    struck = Some(Struck::Text(sign.into()));
                }
            }
            if widgets::key(ui, look, "Space", vec2(wide(if lines { 2.0 } else { 4.0 }), height), false).clicked() {
                struck = Some(Struck::Text(" ".into()));
            }
            if lines && widgets::key(ui, look, "New line", vec2(wide(2.0), height), false).clicked() {
                struck = Some(Struck::Line);
            }
            if widgets::key(ui, look, "Rub out", vec2(wide(2.0), height), false).clicked() {
                struck = Some(Struck::Back);
            }
        });
    });
    if matches!(struck, Some(Struck::Text(_))) {
        typist(&ctx, |typist| typist.capital = false);
    }
    struck
}

/// Does what the key says at this place, and returns where the cursor belongs.
fn strike(text: &mut String, at: usize, struck: &Struck) -> usize {
    let at = byte(text, text[..at.min(text.len())].chars().count());
    match struck {
        Struck::Text(letters) => {
            text.insert_str(at, letters);
            at + letters.len()
        }
        Struck::Line => {
            text.insert(at, '\n');
            at + 1
        }
        Struck::Back => match text[..at].char_indices().next_back() {
            Some((before, _)) => {
                text.replace_range(before..at, "");
                before
            }
            None => at,
        },
    }
}

/// Words to press. The first is the one that Tab puts in.
fn word_row(ui: &mut Ui, look: &Look, words: &[String]) -> Option<usize> {
    let mut pressed = None;
    ui.horizontal_wrapped(|ui| {
        // The boxes below stay where they are while words come and go.
        ui.set_min_height((18.0 * look.scale * 1.3 + 18.0).max(44.0));
        for (index, word) in words.iter().enumerate() {
            if chip(ui, look, word, index == 0).clicked() {
                pressed = Some(index);
            }
        }
    });
    pressed
}

pub fn chip(ui: &mut Ui, look: &Look, word: &str, tab: bool) -> Response {
    let shown = if tab { format!("{word}  (Tab)") } else { word.to_owned() };
    let shown = widgets::small(ui, look, &shown, look.accent_if(tab).0, look.accent_if(tab).1);
    shown.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("Put in {word}")));
    shown
}

fn hint_row(ui: &mut Ui, look: &Look, hint: &Hint, here: bool) -> (bool, bool) {
    let height = (22.0 * look.scale * 1.3 + 20.0).max(48.0);
    let mut forget = false;
    let mut open = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let end = if hint.remembered { height + 6.0 } else { 0.0 };
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width() - end, height), Sense::click());
        let name = if hint.about.is_empty() { hint.title.clone() } else { format!("{}. {}", hint.title, hint.about) };
        response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, here, &name));
        let fill = if here || response.hovered() { look.accent_faint } else { look.surface };
        let edge = if here { Stroke::new(4.0, look.warning) } else { Stroke::new(1.5, look.accent_soft) };
        ui.painter().rect(rect, 9.0, fill, edge, StrokeKind::Inside);
        let icon = Rect::from_center_size(rect.left_center() + vec2(30.0, 0.0), Vec2::splat(26.0));
        hint.icon.paint(ui.painter(), icon, look.ink);
        let cut = |text: &str, font, room: f32| {
            let mut job = LayoutJob::simple_singleline(text.to_owned(), font, look.ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(20.0));
            ui.painter().layout_job(job)
        };
        let about = cut(&hint.about, look.text(17.0), rect.width() * 0.4);
        let title = cut(&hint.title, look.bold(21.0), rect.width() - 80.0 - about.size().x);
        ui.painter().galley(rect.right_center() - vec2(16.0 + about.size().x, about.size().y / 2.0), about, look.ink);
        ui.painter().galley(rect.left_center() + vec2(56.0, -title.size().y / 2.0), title, look.ink);
        open = response.clicked();
        if hint.remembered {
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(height), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("Forget {}", hint.title)));
            ui.painter().rect(rect, 9.0, look.navigation, Stroke::new(1.5, look.accent_soft), StrokeKind::Inside);
            widgets::cross(ui, rect, if response.hovered() || response.has_focus() { look.warning } else { look.on_dark });
            forget = response.clicked();
        }
    });
    (open, forget)
}

/// A page for writing, with words offered beside the cursor and spelling marked.
pub struct Page<'a> {
    pub label: &'a str,
    /// Written above it already.
    pub named_by: Option<Id>,
    pub size: f32,
    pub margin: i8,
    pub rows: usize,
    pub width: f32,
}

fn page_id(label: &str) -> Id {
    Id::unique(("writing", label))
}

fn mistakes(ctx: &Context, text: &str, own: &Dictionary) -> Arc<Vec<Range<usize>>> {
    let mark = sum((text, own.0.len()));
    if let Some((_, found)) = typist(ctx, |typist| typist.checked.clone()).filter(|known| known.0 == mark) {
        return found;
    }
    let found = Arc::new(words::unknown(text, own));
    typist(ctx, |typist| typist.checked = Some((mark, found.clone())));
    found
}

pub fn page(ui: &mut Ui, look: &Look, page: &Page, text: &mut String) -> Response {
    let ctx = ui.ctx().clone();
    let id = page_id(page.label);
    let (choices, own, strip) = typist(&ctx, |typist| (typist.choices, typist.own.clone(), typist.strip));
    let at = cursor(&ctx, id, text);
    let focused = ctx.memory(|memory| memory.has_focus(id));
    let active = focused && typist(&ctx, |typist| typist.typing) == Some(id);
    let begun = words::beginning(&text[..at]);
    let words = if active && choices.words { offered(&ctx, &text[..at]) } else { Arc::default() };
    let mut word = None;
    if !words.is_empty() && pressed(&ctx, Key::Tab) {
        word = Some(0);
    }
    if active && !words.is_empty() && pressed(&ctx, Key::Escape) {
        typist(&ctx, |typist| typist.typing = None);
    }

    let mut wrong = if choices.spelling { mistakes(&ctx, text, &own) } else { Arc::default() };
    // The word that is still being typed is not wrong yet.
    if active && wrong.iter().any(|range| range.end == at) {
        wrong = Arc::new(wrong.iter().filter(|range| range.end != at).cloned().collect());
    }
    let (font, ink, red) = (look.text(page.size), look.ink, look.danger_words);
    let marked = wrong.clone();
    let mut layouter = move |ui: &Ui, text: &dyn egui::TextBuffer, width: f32| {
        let text = text.as_str();
        let mut job = LayoutJob::default();
        let format = |bad: bool| TextFormat { underline: if bad { Stroke::new(3.0, red) } else { Stroke::NONE }, ..TextFormat::simple(font.clone(), ink) };
        let mut from = 0;
        for range in marked.iter() {
            // The writing may have changed a moment ago.
            if range.start < from || !text.is_char_boundary(range.start) || !text.is_char_boundary(range.end) || range.end > text.len() {
                break;
            }
            job.append(&text[from..range.start], 0.0, format(false));
            job.append(&text[range.clone()], 0.0, format(true));
            from = range.end;
        }
        job.append(&text[from..], 0.0, format(false));
        job.wrap.max_width = width;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let board = typist(&ctx, |typist| typist.board).filter(|_| choices.keys);
    let over = strip.into_iter().chain(board).any(|strip| ctx.pointer_latest_pos().is_some_and(|at| strip.expand(8.0).contains(at)));
    let edit = TextEdit::multiline(text)
        .id(id)
        .font(look.text(page.size))
        .text_color(look.ink)
        .margin(Margin::same(page.margin))
        .desired_rows(page.rows)
        .desired_width(page.width)
        .lock_focus(!words.is_empty())
        .layouter(&mut layouter);
    let output = keep_focus(&ctx, id, over, || edit.show(ui));
    let mut response = output.response.response;
    widgets::box_edge(ui, look, &response);
    match page.named_by {
        Some(name) => response = response.labelled_by(name),
        None => drop(ctx.accesskit_node_builder(id, |node| node.set_label(page.label))),
    }
    let moved = ctx.input(|input| [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End].iter().any(|key| input.key_pressed(*key)));
    typist(&ctx, |typist| {
        if response.changed() {
            typist.typing = Some(id);
        } else if response.clicked() || moved && response.has_focus() {
            typist.typing = None;
        }
    });

    // Beside the cursor: words while typing, or help with the word it is on.
    let changed = response.changed();
    let mistake = wrong.iter().find(|range| !active && !changed && range.start <= at && at <= range.end && range.end <= text.len()).cloned();
    let mut range = begun..at;
    let mut offer: Vec<String> = Vec::new();
    if response.has_focus() && !changed {
        if let Some(mistake) = &mistake {
            offer = corrections(&ctx, &text[mistake.clone()], &own);
            range = mistake.clone();
        } else if word.is_none() {
            offer = words.to_vec();
        }
    }
    let mut place = None;
    if let Some(cursor) = (!offer.is_empty() || mistake.is_some()).then(|| CCursor::new(text[..at.min(text.len())].chars().count())) {
        let line = output.galley.pos_from_cursor(cursor).translate(output.galley_pos.to_vec2());
        let clip = ui.clip_rect();
        if response.has_focus() && !changed && clip.contains(line.center()) {
            let spare = 64.0 * look.scale;
            let below = line.bottom() + 10.0 + spare < ctx.content_rect().bottom();
            let (at, pivot) = if below { (line.bottom() + 8.0, Align2::LEFT_TOP) } else { (line.top() - 8.0, Align2::LEFT_BOTTOM) };
            let left = response.rect.left() + 12.0;
            let frame = Frame::new().fill(look.background).stroke(Stroke::new(2.0, look.accent_words)).corner_radius(12).inner_margin(Margin::same(8));
            let shown = Area::new(Id::unique("words beside the writing")).order(Order::Foreground).fixed_pos(egui::pos2(left, at)).pivot(pivot).show(&ctx, |ui| {
                frame.show(ui, |ui| {
                    ui.set_max_width(response.rect.width() - 40.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        ui.set_row_height((18.0 * look.scale * 1.3 + 18.0).max(44.0));
                        if let Some(mistake) = &mistake {
                            let words = if offer.is_empty() { "I don’t know this word" } else { "Did you mean" };
                            let name = ui.label(RichText::new(words).font(look.bold(18.0)).color(look.on_dark));
                            ctx.accesskit_node_builder(name.id, |node| node.set_live(Live::Polite));
                            for (index, word) in offer.iter().enumerate() {
                                if chip(ui, look, word, false).clicked() {
                                    place = Some(index);
                                }
                            }
                            if widgets::small(ui, look, "Add to dictionary", look.navigation, look.on_dark).clicked() {
                                let word = text[mistake.clone()].to_owned();
                                typist(&ctx, |typist| typist.added = Some(word));
                                ctx.memory_mut(|memory| memory.request_focus(id));
                            }
                        } else {
                            for (index, word) in offer.iter().enumerate() {
                                if chip(ui, look, word, index == 0).clicked() {
                                    place = Some(index);
                                }
                            }
                        }
                    });
                });
            });
            typist(&ctx, |typist| typist.strip = Some(shown.response.rect));
        }
    } else if response.has_focus() {
        typist(&ctx, |typist| typist.strip = None);
    }
    if choices.keys && focused {
        let width = (820.0 * look.scale.sqrt()).min(ctx.content_rect().width() - 40.0);
        let frame = Frame::new().fill(look.background).stroke(Stroke::new(3.0, look.accent_words)).corner_radius(14).inner_margin(Margin::same(10));
        let shown = Area::new(Id::unique("keyboard on the screen")).order(Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -8.0)).show(&ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(width);
                keyboard(ui, look, true)
            }).inner
        });
        typist(&ctx, |typist| typist.board = Some(shown.response.rect));
        if let Some(struck) = shown.inner {
            let end = strike(text, at, &struck);
            select(&ctx, id, text, end..end);
            ctx.memory_mut(|memory| memory.request_focus(id));
            typist(&ctx, |typist| typist.typing = Some(id));
            response.mark_changed();
            ctx.request_repaint();
            return response;
        }
    }
    if word.is_some() {
        offer = words.to_vec();
        range = begun..at;
    }
    if let Some(word) = word.or(place).and_then(|index| offer.get(index)) {
        if range.end <= text.len() {
            let end = put_in(text, range, word, mistake.is_none());
            select(&ctx, id, text, end..end);
            ctx.memory_mut(|memory| memory.request_focus(id));
            response.mark_changed();
            ctx.request_repaint();
        }
    }
    response
}

/// Kept while the cursor stays on the word, because looking takes a moment.
fn corrections(ctx: &Context, word: &str, own: &Dictionary) -> Vec<String> {
    let id = Id::unique(("corrections", word, own.0.len()));
    if let Some(known) = ctx.data(|data| data.get_temp::<Vec<String>>(id)) {
        return known;
    }
    let found = words::correct(word, own);
    ctx.data_mut(|data| data.insert_temp(id, found.clone()));
    found
}

/// The words in some writing that nobody knows, once each.
pub fn unknown_words(ctx: &Context, text: &str) -> Vec<String> {
    let own = typist(ctx, |typist| typist.own.clone());
    let mut found: Vec<String> = Vec::new();
    for range in mistakes(ctx, text, &own).iter() {
        if !found.iter().any(|word| word == &text[range.clone()]) {
            found.push(text[range.clone()].to_owned());
        }
    }
    found
}

/// Offers the right spelling of a word, for writing that is not in one of our boxes.
pub fn corrected(ctx: &Context, word: &str) -> Vec<String> {
    let own = typist(ctx, |typist| typist.own.clone());
    corrections(ctx, word, &own)
}

pub fn add_word(ctx: &Context, word: &str) {
    typist(ctx, |typist| typist.added = Some(word.to_owned()));
}

/// Moves to the next word that may be wrong. Returns whether there is one.
pub fn next_mistake(ctx: &Context, label: &str, text: &str) -> bool {
    let id = page_id(label);
    let own = typist(ctx, |typist| {
        typist.typing = None;
        typist.own.clone()
    });
    let wrong = words::unknown(text, &own);
    let at = if ctx.memory(|memory| memory.has_focus(id)) || TextEditState::load(ctx, id).is_some() { cursor(ctx, id, text) } else { 0 };
    let Some(next) = wrong.iter().find(|range| range.start > at).or(wrong.first()) else { return false };
    select(ctx, id, text, next.start..next.end);
    ctx.memory_mut(|memory| memory.request_focus(id));
    true
}

/// Opens the large box for a box that is not one of ours, such as on a website.
pub fn open(ctx: &Context, label: &str) {
    let id = Id::unique(("typing", label));
    typist(ctx, |typist| (typist.open, typist.chosen, typist.quiet, typist.show_secret) = (Some(id), None, false, false));
    ctx.memory_mut(|memory| memory.request_focus(id));
}

/// The large box by itself. Returns nothing once it has been closed.
pub fn alone(ctx: &Context, look: &Look, line: &Line, text: &mut String) -> Option<Response> {
    let id = Id::unique(("typing", line.label));
    (typist(ctx, |typist| typist.open) == Some(id)).then(|| large(ctx, look, line, id, text))
}
