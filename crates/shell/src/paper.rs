//! The print window. Everything that is printed comes through here, so it always
//! looks the same, and what is shown is what comes out.

use crate::{
    app::App,
    theme::{self, Look},
    widgets::{self, Icon, Style},
};
use companion_paper::{Changes, Fonts, Ink, Paragraph, RgbImage, Sheets, Show, Size, Source, Trouble};
use companion_platform::{self as platform, Paper, PrintJob, Printer};
use eframe::egui::{
    self, Align, Color32, ColorImage, Context, Frame, Layout, Rect, Role, ScrollArea, Sense, Stroke, TextureHandle, TextureOptions, Ui,
    WidgetInfo, vec2,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    time::{Duration, Instant},
};

/// Wide enough for the preview to be read on a large screen.
const PREVIEW: u32 = 1000;
/// A sheet of A4, in millimetres.
const UPRIGHT: egui::Vec2 = vec2(210.0, 297.0);

pub struct Printing {
    icon: Icon,
    from: String,
    title: String,
    source: Source,
    changes: Changes,
    sheets: Option<Arc<Sheets>>,
    making: Option<Receiver<Result<Sheets, Trouble>>>,
    trouble: Option<Trouble>,
    sheet: usize,
    only_this: bool,
    picture: Option<TextureHandle>,
    drawing: Option<Receiver<Option<ColorImage>>>,
    copies: u32,
    both_sides: bool,
    colour: bool,
    /// Looking at the list of printers.
    choosing: bool,
    /// What it says on the front of a printer that can't be found.
    make: String,
    sending: Option<Receiver<platform::Result<String>>>,
}

/// The printers, looked up away from the drawing thread.
#[derive(Default)]
pub struct Printers {
    list: Vec<Printer>,
    looking: Option<Receiver<Vec<Printer>>>,
    looked: Option<Instant>,
    chosen: Option<String>,
    job: Option<Job>,
    /// Lets a test print without a printer.
    #[cfg(test)]
    pub pretend: Option<Vec<Printer>>,
}

struct Job {
    id: String,
    printer: String,
    title: String,
    asked: Instant,
    asking: Option<Receiver<bool>>,
}

impl Printers {
    fn look(&mut self, ctx: &Context) {
        #[cfg(test)]
        if let Some(pretend) = &self.pretend {
            self.list.clone_from(pretend);
            self.looked = Some(Instant::now());
            return;
        }
        if self.looking.is_none() {
            let ctx = ctx.clone();
            self.looking = Some(away(move || platform::printers(), &ctx));
        }
    }

    fn chosen(&self) -> Option<&Printer> {
        let named = |id: &String| self.list.iter().find(|printer| printer.id == *id);
        self.chosen.as_ref().and_then(named).or_else(|| self.list.first())
    }
}

/// Does something on another thread, and redraws when it is ready.
pub fn away<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, ctx: &Context) -> Receiver<T> {
    let (send, receive) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = send.send(work());
        ctx.request_repaint();
    });
    receive
}

/// Takes the answer once it is there.
pub fn ready<T>(waiting: &mut Option<Receiver<T>>) -> Option<T> {
    let answer = waiting.as_ref()?.try_recv().ok()?;
    *waiting = None;
    Some(answer)
}

pub fn image(page: &RgbImage) -> ColorImage {
    ColorImage::from_rgb([page.width() as usize, page.height() as usize], page)
}

impl App {
    /// Opens the print window. `from` is the part of the program, and `title`
    /// is what the printer calls it.
    pub fn print(&mut self, icon: Icon, from: impl Into<String>, title: &str, source: Source, ctx: &Context) {
        self.stop_speaking();
        self.printing = Some(Printing {
            icon,
            from: from.into(),
            title: title.to_owned(),
            source,
            changes: Changes::default(),
            sheets: None,
            making: None,
            trouble: None,
            sheet: 0,
            only_this: false,
            picture: None,
            drawing: None,
            copies: 1,
            both_sides: false,
            colour: true,
            choosing: false,
            make: String::new(),
            sending: None,
        });
        self.printers.look(ctx);
        self.lay_out(ctx);
        self.say("This is how it will look on paper. Press Print when you are happy with it.");
    }

    pub fn print_words(&mut self, icon: Icon, from: &str, title: &str, heading: bool, text: &str, ctx: &Context) {
        let words = Paragraph::from_text(heading.then_some(title), text);
        self.print(icon, from, title, Source::Words(words), ctx);
    }

    pub fn fonts(&self) -> Fonts {
        let (regular, bold, _) = theme::letters(self.settings.lettering);
        let (spare, _, _) = theme::letters(companion_core::settings::Lettering::Familiar);
        Fonts { regular, bold, spare }
    }

    fn lay_out(&mut self, ctx: &Context) {
        let (fonts, scratch) = (self.fonts(), self.scratch.clone());
        let Some(printing) = &mut self.printing else { return };
        let (title, source, changes) = (printing.title.clone(), printing.source.clone(), printing.changes);
        printing.making = Some(away(move || Sheets::new(&title, &source, changes, fonts, &scratch), ctx));
    }

    /// Whatever has finished on other threads.
    pub fn print_work(&mut self, ctx: &Context) {
        if let Some(list) = ready(&mut self.printers.looking) {
            self.printers.list = list;
            self.printers.looked = Some(Instant::now());
        }
        self.job_work(ctx);
        let wanted = self.printers.looked.is_none_or(|at| at.elapsed() > Duration::from_secs(5));
        if wanted && (self.printing.is_some() || self.printers.job.is_some()) {
            self.printers.look(ctx);
        }
        let Some(printing) = &mut self.printing else { return };
        if let Some(made) = ready(&mut printing.making) {
            printing.drawing = None;
            match made {
                Ok(sheets) => {
                    printing.sheet = printing.sheet.min(sheets.count() - 1);
                    printing.sheets = Some(Arc::new(sheets));
                    printing.trouble = None;
                    printing.draw(ctx);
                }
                Err(trouble) => {
                    printing.trouble = Some(trouble);
                    self.say(trouble.words());
                    return;
                }
            }
        }
        if let Some(Some(picture)) = ready(&mut printing.drawing) {
            match &mut printing.picture {
                Some(texture) => texture.set(picture, TextureOptions::LINEAR),
                None => printing.picture = Some(ctx.load_texture("sheet", picture, TextureOptions::LINEAR)),
            }
        }
        if let Some(sent) = ready(&mut printing.sending) {
            match sent {
                Ok(id) => {
                    let title = printing.title.clone();
                    let (printer, name) = self.printers.chosen().map(|p| (p.id.clone(), p.name.clone())).unwrap_or_default();
                    self.printers.job = Some(Job { id, printer, title, asked: Instant::now(), asking: None });
                    self.printing = None;
                    self.say(format!("I have sent it to “{name}”."));
                }
                Err(why) => self.say(why),
            }
        }
    }

    fn job_work(&mut self, ctx: &Context) {
        let Some(job) = &mut self.printers.job else { return };
        if ready(&mut job.asking) == Some(false) {
            let title = std::mem::take(&mut job.title);
            self.printers.job = None;
            return self.show(format!("“{title}” has gone to the printer."));
        }
        if job.asking.is_none() && job.asked.elapsed() > Duration::from_secs(2) {
            let id = job.id.clone();
            job.asked = Instant::now();
            job.asking = Some(away(move || platform::is_printing(&id), ctx));
        }
    }

    /// Shown on every screen for as long as something is printing.
    pub fn print_banner(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(job) = &self.printers.job else { return };
        let printer = self.printers.list.iter().find(|printer| printer.id == job.printer);
        let trouble = printer.filter(|printer| !printer.ready).map(|printer| format!(" The printer needs you: {}.", printer.note.to_lowercase()));
        let text = format!("Printing “{}”.{}", job.title, trouble.unwrap_or_default());
        let (id, mut stop) = (job.id.clone(), false);
        widgets::banner(ui, &look, look.alert, look.on_alert, &text, &["Stop printing"], |_| stop = true);
        if stop {
            self.printers.job = None;
            match platform::stop_printing(&id) {
                Ok(()) => self.say("I have stopped it. A page that has already started may still come out."),
                Err(why) => self.say(why),
            }
        }
    }

    /// What would come out of the printer now, once it is ready.
    #[cfg(all(test, not(windows)))]
    pub fn sheets_to_print(&self) -> Option<Arc<Sheets>> {
        self.printing.as_ref().filter(|printing| printing.making.is_none()).and_then(|printing| printing.sheets.clone())
    }

    pub fn is_printing(&self) -> bool {
        self.printers.job.is_some()
    }

    pub fn print_window(&mut self, ctx: &Context) {
        let Some(mut printing) = self.printing.take() else { return };
        let look = self.look;
        let area = ctx.content_rect().shrink2(vec2(40.0, 24.0));
        let id = egui::Id::unique("print window");
        let before = printing.changes;
        let mut press = None;
        let window = egui::Modal::new(id)
            .area(egui::Modal::default_area(id.with("area")).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)))
            .frame(Frame::new().fill(look.navigation).stroke(Stroke::new(3.0, look.accent)).corner_radius(14).inner_margin(18))
            .backdrop_color(Color32::from_black_alpha(200))
            .show(ctx, |ui| {
                ui.set_width(area.width() - 36.0);
                ui.set_height(area.height() - 36.0);
                printing.top(ui, &look, &mut press);
                let room = ui.available_height();
                let shape = printing.paper();
                let part = if printing.is_sideways() { 0.56 } else { 0.46 };
                let left = (ui.available_width() * part).min(room * shape.x / shape.y + 40.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(vec2(left, room), Layout::top_down(Align::Center), |ui| printing.preview(ui, &look, &mut press));
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), room), Layout::top_down(Align::Min), |ui| {
                        ScrollArea::vertical().id_salt(printing.choosing).auto_shrink(false).show(ui, |ui| {
                            ui.set_width(ui.available_width() - 24.0);
                            if printing.choosing {
                                printing.printers(ui, &look, &mut self.printers, &mut press);
                            } else {
                                printing.choices(ui, &look, &self.printers, &mut press);
                            }
                        });
                    });
                });
            });
        if press.is_none() && window.should_close() {
            press = Some(Press::Cancel);
        }
        let changed = printing.changes != before;
        match press {
            Some(Press::Turn(sheet)) => {
                printing.sheet = sheet;
                printing.draw(ctx);
            }
            Some(Press::Cancel) => return self.say("I have not printed it."),
            Some(Press::Look) => {
                self.printers.look(ctx);
                self.say("I am looking for printers.");
            }
            Some(Press::Guide) => self.printer_guide(printing.make.trim(), ctx),
            Some(Press::Usual(id)) => match platform::set_usual_printer(&id) {
                Ok(()) => {
                    self.printers.look(ctx);
                    self.say("I will use that printer from now on.");
                }
                Err(why) => self.say(why),
            },
            Some(Press::Print) => {
                if let (Some(printer), Some(sheets)) = (self.printers.chosen(), printing.sheets.clone()) {
                    let job = PrintJob {
                        printer: printer.id.clone(),
                        title: printing.title.clone(),
                        copies: printing.copies,
                        both_sides: printing.both_sides && printer.both_sides,
                        colour: printing.colour && printer.colour,
                    };
                    let picked = if printing.only_this { vec![printing.sheet] } else { (0..sheets.count()).collect() };
                    let scratch = self.scratch.clone();
                    printing.sending = Some(away(move || send(&job, &sheets, &picked, scratch), ctx));
                }
            }
            None => {}
        }
        self.printing = Some(printing);
        if changed {
            self.lay_out(ctx);
        }
    }

    /// Opens help from whoever made the printer, inside Companion.
    fn printer_guide(&mut self, make: &str, ctx: &Context) {
        let Some(address) = help_page(make) else {
            return self.say("Please type the name on the front of the printer first, such as HP or Canon.");
        };
        let help = "Look for “set up” or “connect to Wi-Fi”. Close this when the printer is ready, then press Look again.";
        if !self.web.open_popup(&address, &format!("Help with your {make} printer"), help, false, ctx) {
            self.visit(&address, ctx);
            self.printing = None;
        }
    }
}

/// Runs away from the drawing thread.
fn send(job: &PrintJob, sheets: &Sheets, picked: &[usize], scratch: PathBuf) -> platform::Result<String> {
    let trouble = |trouble: Trouble| trouble.words().to_owned();
    let file = tempfile::Builder::new().suffix(".pdf").tempfile_in(scratch).map_err(|_| trouble(Trouble::Disk))?;
    sheets.save(file.path(), picked).map_err(trouble)?;
    let draw = |page: usize, width: u32| {
        let page = sheets.draw(*picked.get(page)?, width)?;
        Some((page.width(), page.height(), page.into_raw()))
    };
    // CUPS has its own copy by the time this returns.
    platform::print(job, &Paper { file: file.path(), pages: picked.len(), draw: &draw })
}

fn help_page(make: &str) -> Option<String> {
    const MAKERS: &[(&str, &str)] = &[
        ("hp", "https://support.hp.com/gb-en/printer"),
        ("hewlett", "https://support.hp.com/gb-en/printer"),
        ("samsung", "https://support.hp.com/gb-en/printer"),
        ("canon", "https://www.canon.co.uk/support/"),
        ("epson", "https://www.epson.co.uk/en_GB/support"),
        ("brother", "https://support.brother.com/"),
        ("lexmark", "https://support.lexmark.com/"),
        ("xerox", "https://www.support.xerox.com/en-gb"),
        ("kyocera", "https://www.kyoceradocumentsolutions.co.uk/en/support.html"),
        ("ricoh", "https://www.ricoh.co.uk/support/"),
    ];
    let first = make.split_whitespace().next()?.to_lowercase();
    // With a model as well, a search finds the right page sooner.
    let only_make = make.split_whitespace().count() == 1;
    let known = MAKERS.iter().find(|(name, _)| *name == first && only_make).map(|(_, page)| (*page).to_owned());
    known.or_else(|| companion_core::web::address(&format!("{make} printer set up Wi-Fi help")))
}

enum Press {
    Turn(usize),
    Cancel,
    Look,
    Guide,
    Usual(String),
    Print,
}

impl Printing {
    fn draw(&mut self, ctx: &Context) {
        let Some(sheets) = self.sheets.clone() else { return };
        let sheet = self.sheet;
        self.drawing = Some(away(move || sheets.draw(sheet, PREVIEW).as_ref().map(image), ctx));
    }

    fn is_sideways(&self) -> bool {
        self.sheets.as_ref().map_or(matches!(self.source, Source::Plan(_)) && !self.changes.upright, |sheets| sheets.is_sideways())
    }

    fn paper(&self) -> egui::Vec2 {
        if self.is_sideways() { UPRIGHT.yx() } else { UPRIGHT }
    }

    fn count(&self) -> usize {
        self.sheets.as_ref().map_or(1, |sheets| sheets.count())
    }

    fn top(&self, ui: &mut Ui, look: &Look, press: &mut Option<Press>) {
        ui.horizontal(|ui| {
            let size = 40.0;
            let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
            self.icon.paint(ui.painter(), rect, look.accent_words);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - 330.0 * look.scale.min(1.4));
                ui.spacing_mut().item_spacing.y = 2.0;
                widgets::heading(ui, look, "Print");
                widgets::words(ui, look, &format!("“{}”, from {}", self.title, self.from));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, look, None, "Don't print", Style::Outline).clicked() {
                    *press = Some(Press::Cancel);
                }
            });
        });
        ui.add_space(6.0);
    }

    fn preview(&self, ui: &mut Ui, look: &Look, press: &mut Option<Press>) {
        let count = self.count();
        let turning = if count > 1 { 70.0 * look.scale + 40.0 } else { 34.0 };
        let room = vec2(ui.available_width() - 20.0, ui.available_height() - turning);
        let shape = self.picture.as_ref().map_or(self.paper(), TextureHandle::resolution_vec2);
        // The sheet is always the shape of the paper, whatever is on it.
        let paper = self.paper();
        let paper = paper * (room.x / paper.x).min(room.y / paper.y);
        let (rect, response) = ui.allocate_exact_size(paper, Sense::hover());
        ui.painter().rect_filled(rect, 2.0, Color32::WHITE);
        ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(1.5, look.ink_soft), egui::StrokeKind::Outside);
        let whole = self.changes.size == Size::AsItIs || matches!(self.changes.size, Size::LargePrint(_));
        let inside = if whole { rect } else { rect.shrink(paper.x * 0.04) };
        if let Some(picture) = &self.picture {
            let size = shape * (inside.width() / shape.x).min(inside.height() / shape.y);
            egui::Image::new(picture).paint_at(ui, Rect::from_center_size(rect.center(), size));
        }
        if self.making.is_some() || self.picture.is_none() {
            let state = if self.making.is_none() && self.trouble.is_some() { "Not ready to print" } else { "Getting it ready…" };
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, state, look.bold(20.0), look.ink_soft);
        }
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, format!("Sheet {} of {count}, as it will be printed", self.sheet + 1)));
        widgets::words(ui, look, &format!("Sheet {} of {count}", self.sheet + 1));
        if count > 1 {
            ui.horizontal(|ui| {
                if self.sheet > 0 && widgets::button(ui, look, None, "Sheet before", Style::Plain).clicked() {
                    *press = Some(Press::Turn(self.sheet - 1));
                }
                if self.sheet + 1 < count && widgets::button(ui, look, None, "Next sheet", Style::Plain).clicked() {
                    *press = Some(Press::Turn(self.sheet + 1));
                }
            });
        }
    }

    fn choices(&mut self, ui: &mut Ui, look: &Look, printers: &Printers, press: &mut Option<Press>) {
        let printer = printers.chosen();
        match printer {
            Some(printer) => {
                widgets::panel(ui, look, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    widgets::ink(ui, look, &printer.name, 22.0, true);
                    widgets::ink(ui, look, &format!("{}.", printer.note), 18.0, false);
                });
            }
            None if printers.looked.is_none() => widgets::words(ui, look, "Looking for your printer…"),
            None => widgets::words(ui, look, "I can't find a printer. Is it switched on?"),
        }
        ui.horizontal_wrapped(|ui| {
            let able = printer.is_some() && self.sheets.is_some() && self.making.is_none() && self.trouble.is_none();
            if self.sending.is_some() {
                widgets::words(ui, look, "Sending it to the printer…");
            } else if able {
                let sheets = if self.only_this { 1 } else { self.count() } * self.copies as usize;
                let label = if sheets == 1 { "Print".to_owned() } else { format!("Print {sheets} pages") };
                if widgets::named_button(ui, look, &label, "Print it now", Style::Main).clicked() {
                    *press = Some(Press::Print);
                }
            }
            let label = if printer.is_some() { "Another printer" } else { "Find a printer" };
            if widgets::button(ui, look, None, label, Style::Outline).clicked() {
                self.choosing = true;
            }
        });
        if let Some(trouble) = self.trouble {
            widgets::words(ui, look, trouble.words());
        }
        if let Source::Plan(plan) = &self.source {
            // Both at once, because what helps most is further down.
            let easier = (Size::LargePrint(18.0), Ink::Stronger);
            let on = (self.changes.size, self.changes.ink) == easier;
            ui.add_space(6.0);
            if widgets::choice(ui, look, "Easier to read", "Larger words and stronger colours. More choices are below", on, false).clicked() {
                (self.changes.size, self.changes.ink) = if on { Default::default() } else { easier };
                self.sheet = 0;
            }
            widgets::subheading(ui, look, "Which way round");
            for (name, about, upright) in [("Landscape", "The paper on its side. The map is wider", false), ("Portrait", "The paper upright, like a letter", true)] {
                if widgets::choice(ui, look, name, about, self.changes.upright == upright, true).clicked() {
                    self.changes.upright = upright;
                    self.sheet = 0;
                }
            }
            if plan.both {
                widgets::subheading(ui, look, "What to print");
                for (name, show) in [("The map and the words", Show::Both), ("Only the map", Show::Picture), ("Only the words", Show::Words)] {
                    if widgets::choice(ui, look, name, "", self.changes.show == show, true).clicked() {
                        self.changes.show = show;
                        self.sheet = 0;
                    }
                }
            }
        }
        let picture = matches!(self.source, Source::Picture(_) | Source::Drawing(_));
        if !picture {
            widgets::subheading(ui, look, "How big");
            let map = matches!(self.source, Source::Plan(_));
            let words = matches!(self.source, Source::Words(_)) || map;
            let mut sizes = vec![("As it is", "", Size::AsItIs)];
            if !words {
                sizes.push(("Fill the page", "A little larger, using up the empty edges", Size::FillPage));
                sizes.push(("Over two sheets", "Much larger. Each page takes two sheets", Size::TwoSheets));
            }
            sizes.push(("Large print", if words { "" } else { "Only the words, without pictures or columns" }, Size::LargePrint(18.0)));
            sizes.push(("Very large print", if words { "" } else { "Only the words, larger still" }, Size::LargePrint(26.0)));
            for (name, about, size) in sizes {
                if widgets::choice(ui, look, name, about, self.changes.size == size, true).clicked() {
                    self.changes.size = size;
                    self.sheet = 0;
                }
            }
        }
        widgets::subheading(ui, look, "Easier to see");
        for (name, about, ink) in [
            ("As it is", "", Ink::AsItIs),
            ("Stronger", "Pale words and lines come out darker", Ink::Stronger),
            ("Black on white", "No colours or greys at all", Ink::BlackOnly),
        ] {
            // The same words are used for the size, so screen readers get more.
            let shown = widgets::choice(ui, look, name, about, self.changes.ink == ink, true);
            ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(format!("Colours: {name}")));
            if shown.clicked() {
                self.changes.ink = ink;
            }
        }
        let apart = self.changes.colours_apart;
        if self.changes.ink != Ink::BlackOnly && widgets::choice(ui, look, "Colours easier to tell apart", "For people who mix up red and green", apart, false).clicked() {
            self.changes.colours_apart = !apart;
        }
        widgets::subheading(ui, look, "How many");
        ui.horizontal(|ui| {
            if widgets::named_button(ui, look, "−", "One copy fewer", Style::Plain).clicked() {
                self.copies = (self.copies - 1).max(1);
            }
            widgets::words(ui, look, &if self.copies == 1 { "1 copy".to_owned() } else { format!("{} copies", self.copies) });
            if widgets::named_button(ui, look, "+", "One copy more", Style::Plain).clicked() {
                self.copies = (self.copies + 1).min(50);
            }
        });
        if self.count() > 1 && widgets::choice(ui, look, "Only the sheet I am looking at", "", self.only_this, false).clicked() {
            self.only_this = !self.only_this;
        }
        if printer.is_some_and(|printer| printer.both_sides) && self.count() > 1 && widgets::choice(ui, look, "On both sides of the paper", "Uses half as much paper", self.both_sides, false).clicked() {
            self.both_sides = !self.both_sides;
        }
        if printer.is_some_and(|printer| printer.colour) && widgets::choice(ui, look, "Use coloured ink", "Turn off to save it", self.colour, false).clicked() {
            self.colour = !self.colour;
        }
    }

    fn printers(&mut self, ui: &mut Ui, look: &Look, printers: &mut Printers, press: &mut Option<Press>) {
        if widgets::button(ui, look, None, "Back to printing", Style::Main).clicked() {
            self.choosing = false;
        }
        widgets::subheading(ui, look, "Your printers");
        let chosen = printers.chosen().cloned();
        for printer in &printers.list {
            let usual = if printer.usual { "The usual one. " } else { "" };
            let here = chosen.as_ref().is_some_and(|chosen| chosen.id == printer.id);
            if widgets::choice(ui, look, &printer.name, &format!("{usual}{}", printer.note), here, true).clicked() {
                printers.chosen = Some(printer.id.clone());
            }
        }
        if printers.list.is_empty() {
            widgets::words(ui, look, if printers.looking.is_some() { "Looking…" } else { "I have not found any yet." });
        }
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, look, None, "Look again", Style::Plain).clicked() {
                *press = Some(Press::Look);
            }
            if let Some(chosen) = chosen.filter(|printer| !printer.usual) {
                if widgets::button(ui, look, None, "Always use this one", Style::Outline).clicked() {
                    *press = Some(Press::Usual(chosen.id));
                }
            }
        });
        widgets::subheading(ui, look, "If yours is not here");
        widgets::panel(ui, look, |ui| {
            for step in [
                "1. Switch the printer on, and wait a minute.",
                "2. Plug its USB lead into this computer. Or use the printer's own screen to join it to your Wi-Fi.",
                "3. Press Look again. Most printers appear by themselves.",
                "4. Still not here? Type what it says on the front, and I will find the maker's help.",
            ] {
                widgets::ink(ui, look, step, 20.0, false);
            }
        });
        widgets::field(ui, look, "The name on the front, such as HP DeskJet 2700", &mut self.make, 460.0, true);
        if widgets::button(ui, look, Some(Icon::Globe), "Show me the maker's help", Style::Plain).clicked() {
            *press = Some(Press::Guide);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn makers_help_is_found() {
        assert_eq!(super::help_page("Canon").as_deref(), Some("https://www.canon.co.uk/support/"));
        assert!(super::help_page("HP DeskJet 2700").unwrap().contains("DeskJet"));
        assert_eq!(super::help_page("  "), None);
    }
}
