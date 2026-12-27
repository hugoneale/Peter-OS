//! Our own viewer for PDFs, documents, plain writing and single pictures. The
//! page can be shown as it was made, or its words set out again to be easier to
//! read, and read aloud with the place marked.

use crate::{
    app::App,
    pages::photos,
    paper::{away, image, ready},
    theme::Look,
    widgets::{self, Icon, Style},
};
use companion_core::{activity::Task, settings::Tint};
use companion_paper::{Paragraph, Pdf, Source, Trouble, dark, stronger};
use eframe::egui::{
    self, Align, Color32, ColorImage, Context, Frame, Margin, Rect, RichText, Role, ScrollArea, Sense, Stroke, TextureHandle, TextureOptions,
    Ui, WidgetInfo, vec2,
};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, mpsc::Receiver},
    time::{Duration, Instant},
};

/// What a page was drawn as. If any of it changes, it is drawn again.
type Drawn = (usize, u32, Tint);

enum Kind {
    Pdf(Arc<Pdf>),
    /// Only words, with nothing to draw.
    Words,
    Picture,
}

pub struct Reader {
    /// The user's own file.
    path: PathBuf,
    title: String,
    /// A letter or spreadsheet that was turned into pages to be shown.
    office: bool,
    kind: Option<Kind>,
    opening: Option<Receiver<Result<(Kind, Vec<Paragraph>), Trouble>>>,
    trouble: Option<Trouble>,
    password: String,
    /// A password has been tried.
    tried: bool,
    page: usize,
    pages: usize,
    zoom: f32,
    picture: Option<(Drawn, TextureHandle)>,
    drawing: Option<(Drawn, Receiver<Option<ColorImage>>)>,
    /// The words of one page.
    words: Option<(usize, Vec<Paragraph>)>,
    fetching: Option<(usize, Receiver<Vec<Paragraph>>)>,
    /// The paragraph being read aloud, and since when.
    aloud: Option<(usize, Instant)>,
    follow: bool,
    choosing_looks: bool,
    /// Words to be marked, and the page they are on.
    mark: Option<(usize, String)>,
    /// Where they are, as parts of the page.
    marks: Vec<[f32; 4]>,
    marking: Option<Receiver<Vec<[f32; 4]>>>,
    /// The mark has still to be brought into view.
    jump: bool,
}

fn ending(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

fn load(path: &Path, password: Option<&str>, scratch: &Path) -> Result<(Kind, Vec<Paragraph>), Trouble> {
    match ending(path).as_str() {
        "txt" | "csv" => {
            let file = std::fs::File::open(path).map_err(|_| Trouble::Broken)?;
            let mut bytes = Vec::new();
            // Far longer than any letter.
            std::io::Read::take(file, 2_000_000).read_to_end(&mut bytes).map_err(|_| Trouble::Broken)?;
            Ok((Kind::Words, Paragraph::from_text(None, &String::from_utf8_lossy(&bytes))))
        }
        "pdf" => {
            let pdf = match password {
                Some(password) => Pdf::unlock(path, password, scratch),
                None => Pdf::open(path),
            }?;
            Ok((Kind::Pdf(Arc::new(pdf)), Vec::new()))
        }
        "doc" | "docx" | "odt" | "rtf" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "odp" => {
            let made = crate::office::pages(path, scratch).ok_or(Trouble::Broken)?;
            Ok((Kind::Pdf(Arc::new(Pdf::open(&made)?)), Vec::new()))
        }
        _ => Ok((Kind::Picture, Vec::new())),
    }
}

impl Reader {
    fn new(path: &Path) -> Self {
        Self {
            path: path.into(),
            title: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            office: !matches!(ending(path).as_str(), "txt" | "csv" | "pdf") && !is_picture(path),
            kind: None,
            opening: None,
            trouble: None,
            password: String::new(),
            tried: false,
            page: 0,
            pages: 1,
            zoom: 1.0,
            picture: None,
            drawing: None,
            words: None,
            fetching: None,
            aloud: None,
            follow: false,
            choosing_looks: false,
            mark: None,
            marks: Vec::new(),
            marking: None,
            jump: false,
        }
    }

    /// A document beside a conversation, open at a page with some words marked.
    pub fn beside(path: &Path, page: usize, mark: &str, scratch: &Path, ctx: &Context) -> Self {
        let mut reader = Self::new(path);
        reader.mark = (!mark.is_empty()).then(|| (page, mark.to_owned()));
        let (path, scratch) = (path.to_owned(), scratch.to_owned());
        reader.opening = Some(away(move || load(&path, None, &scratch), ctx));
        reader
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    fn trouble_words(&self) -> &'static str {
        match self.trouble {
            Some(Trouble::Locked) if self.tried => "That password did not work. Please try it again.",
            trouble => trouble.map_or("", Trouble::words),
        }
    }

    /// What was asked for has come. Something wrong is given back.
    fn opened(&mut self, ctx: &Context) -> Option<Trouble> {
        self.receive(ctx);
        match ready(&mut self.opening)? {
            Ok((kind, words)) => {
                self.pages = if let Kind::Pdf(pdf) = &kind { pdf.pages } else { 1 };
                if matches!(kind, Kind::Words) {
                    self.words = Some((0, words));
                }
                if let Some((page, mark)) = self.mark.clone() {
                    self.jump = true;
                    self.page = page.min(self.pages - 1);
                    if let Kind::Pdf(pdf) = &kind {
                        let pdf = pdf.clone();
                        // A letter's pages are only known now, so all of them are tried.
                        let whole = self.office;
                        let page = self.page;
                        self.marking = Some(away(
                            move || {
                                let pages = if whole { 0..pdf.pages.min(20) } else { page..page + 1 };
                                pages.map(|page| (page, pdf.places(page, &mark))).find(|(_, places)| !places.is_empty()).map(|(page, places)| std::iter::once([page as f32, 0.0, 0.0, 0.0]).chain(places).collect()).unwrap_or_default()
                            },
                            ctx,
                        ));
                    }
                }
                self.kind = Some(kind);
                None
            }
            Err(trouble) => {
                self.trouble = Some(trouble);
                Some(trouble)
            }
        }
    }

    /// The document by itself, with only what is needed to turn its pages.
    pub fn show_beside(&mut self, ui: &mut Ui, look: &Look, settings: companion_core::settings::Reading) {
        self.opened(&ui.ctx().clone());
        match (&self.kind, self.trouble) {
            (None, Some(trouble)) => widgets::words(ui, look, trouble.words()),
            (None, None) => widgets::words(ui, look, "Opening it…"),
            (Some(Kind::Words), _) => self.reading_view(ui, look, companion_core::settings::Reading { size: settings.size.min(22.0), ..settings }),
            _ => {
                let mut page = self.page;
                crate::layout::page_turner(ui, look, &mut page, self.pages);
                if page != self.page {
                    self.turn(page);
                }
                self.page_view(ui, look, settings.tint);
            }
        }
    }

    fn turn(&mut self, page: usize) {
        self.page = page.min(self.pages - 1);
        self.aloud = None;
    }

    /// The words of the page being shown, for the AI.
    pub fn text(&self) -> Option<String> {
        let (page, words) = self.words.as_ref()?;
        let text = words.iter().map(|paragraph| paragraph.text.as_str()).collect::<Vec<_>>().join("\n");
        (*page == self.page && !text.trim().is_empty()).then(|| format!("“{}”, page {} of {}:\n{text}", self.title, self.page + 1, self.pages))
    }

    /// Starts whatever is needed to show this page.
    fn prepare(&mut self, width: u32, tint: Tint, ctx: &Context) {
        let page = self.page;
        if self.words.as_ref().is_none_or(|(of, _)| *of != page) && self.fetching.is_none() {
            if let Some(Kind::Pdf(pdf)) = &self.kind {
                let pdf = pdf.clone();
                self.fetching = Some((page, away(move || pdf.words(page), ctx)));
            }
        }
        // In steps, so that it isn't drawn again for every tiny change.
        let wanted = (page, width.next_multiple_of(200).min(3600), tint);
        let there = self.picture.as_ref().is_some_and(|(drawn, _)| *drawn == wanted);
        if there || self.drawing.is_some() {
            return;
        }
        let waiting = match &self.kind {
            Some(Kind::Pdf(pdf)) => {
                let pdf = pdf.clone();
                away(
                    move || {
                        let mut page = pdf.draw(page, wanted.1)?;
                        match tint {
                            Tint::Printed => {}
                            Tint::Stronger => stronger(&mut page),
                            Tint::Dark => dark(&mut page),
                        }
                        Some(image(&page))
                    },
                    ctx,
                )
            }
            Some(Kind::Picture) => {
                let path = self.path.clone();
                away(move || photos::read(&path, 2400), ctx)
            }
            _ => return,
        };
        self.drawing = Some((wanted, waiting));
    }

    fn receive(&mut self, ctx: &Context) {
        if let Some((page, words)) = self.fetching.as_ref().and_then(|(page, wait)| Some((*page, wait.try_recv().ok()?))) {
            self.fetching = None;
            self.words = Some((page, words));
        }
        if let Some(places) = ready(&mut self.marking)
            && let Some((first, places)) = places.split_first()
        {
            // The first only says which page they are on.
            self.page = (first[0] as usize).min(self.pages - 1);
            self.mark = self.mark.take().map(|(_, words)| (self.page, words));
            self.marks = places.to_vec();
        }
        if let Some((drawn, picture)) = self.drawing.as_ref().and_then(|(drawn, wait)| Some((*drawn, wait.try_recv().ok()?))) {
            self.drawing = None;
            match picture {
                Some(picture) => {
                    let texture = ctx.load_texture("page", picture, TextureOptions::LINEAR);
                    self.picture = Some((drawn, texture));
                }
                None => self.trouble = Some(Trouble::Broken),
            }
        }
    }

    fn page_words(&self) -> Option<&[Paragraph]> {
        self.words.as_ref().filter(|(page, _)| *page == self.page).map(|(_, words)| words.as_slice())
    }
}

fn is_picture(path: &Path) -> bool {
    matches!(ending(path).as_str(), "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp")
}

/// Whether this kind of file can be shown here.
pub fn can_show(path: &Path) -> bool {
    match ending(path).as_str() {
        "pdf" | "txt" | "csv" => true,
        "doc" | "docx" | "odt" | "rtf" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "odp" => crate::parts::part(crate::parts::Part::Office).is_some(),
        _ => is_picture(path),
    }
}

impl App {
    pub fn read_file(&mut self, path: &Path, ctx: &Context) {
        self.stop_speaking();
        let mut reader = Reader::new(path);
        let (name, scratch) = (reader.title.clone(), self.scratch.clone());
        let path = path.to_owned();
        // A file from an email is private, and will not be there next time.
        if !path.starts_with(&self.scratch) {
            self.note(Task::File(path.clone()), format!("looking at “{name}”"));
        }
        reader.opening = Some(away(move || load(&path, None, &scratch), ctx));
        self.reader = Some(reader);
        self.say(format!("Here is “{name}”."));
    }

    fn unlock(&mut self, ctx: &Context) {
        let scratch = self.scratch.clone();
        let Some(reader) = &mut self.reader else { return };
        let (path, password) = (reader.path.clone(), std::mem::take(&mut reader.password));
        (reader.trouble, reader.tried) = (None, true);
        reader.opening = Some(away(move || load(&path, Some(&password), &scratch), ctx));
    }

    pub fn close_reader(&mut self) {
        if self.reader.take().is_some() {
            self.stop_speaking();
        }
    }

    pub fn reader_work(&mut self, ctx: &Context) {
        let speaking = self.is_speaking();
        let Some(reader) = &mut self.reader else { return };
        let unlocking = reader.tried && reader.opening.is_some();
        if reader.opened(ctx).is_some() {
            let words = reader.trouble_words();
            return self.say(words);
        }
        if unlocking && reader.kind.is_some() {
            let name = reader.title.clone();
            return self.say(format!("Here is “{name}”."));
        }
        // On to the next paragraph, and the next page after the last one.
        let Some((at, since)) = reader.aloud else { return };
        ctx.request_repaint_after(Duration::from_millis(150));
        if speaking || since.elapsed() < Duration::from_millis(700) {
            return;
        }
        let Some(words) = reader.page_words() else { return };
        match words.iter().skip(at + 1).position(|paragraph| !paragraph.text.trim().is_empty()) {
            Some(more) => self.read_from(at + 1 + more),
            None if reader.page + 1 < reader.pages => {
                let next = reader.page + 1;
                reader.turn(next);
                // The words of that page are still on their way, so this waits for them.
                reader.aloud = Some((usize::MAX - 1, Instant::now()));
                self.wait_to_read = true;
            }
            None => {
                reader.aloud = None;
                self.show("That is the end.");
            }
        }
    }

    fn read_from(&mut self, at: usize) {
        let Some(reader) = &mut self.reader else { return };
        let Some(text) = reader.page_words().and_then(|words| words.get(at)).map(|paragraph| paragraph.text.clone()) else { return };
        reader.aloud = Some((at, Instant::now()));
        reader.follow = true;
        self.read_aloud(&text);
    }

    pub fn reader_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        if std::mem::take(&mut self.wait_to_read) {
            let there = self.reader.as_ref().is_some_and(|reader| reader.page_words().is_some());
            if there { self.read_from(0) } else { self.wait_to_read = true }
        }
        let Some(mut reader) = self.reader.take() else { return };
        let mut settings = self.settings.reading;
        let press = reader.tools(ui, &look, self.is_speaking() && reader.aloud.is_some(), &mut settings.words);
        if reader.choosing_looks {
            reader.looks(ui, &look, &mut settings);
        }
        let changed = settings != self.settings.reading;
        self.settings.reading = settings;
        if changed {
            self.settings_changed(&ctx);
        }
        let mut unlock = false;
        if reader.kind.is_none() {
            match reader.trouble {
                None => widgets::words(ui, &look, "Opening it…"),
                Some(trouble) => {
                    widgets::subheading(ui, &look, reader.trouble_words());
                    if trouble == Trouble::Locked {
                        widgets::secret(ui, &look, "Its password", &mut reader.password, 420.0);
                        unlock = !reader.password.is_empty() && widgets::button(ui, &look, None, "Open it", Style::Main).clicked();
                    }
                }
            }
        } else if matches!(reader.kind, Some(Kind::Words)) || settings.words && !matches!(reader.kind, Some(Kind::Picture)) {
            reader.reading_view(ui, &look, settings);
        } else {
            reader.page_view(ui, &look, settings.tint);
        }
        let press = press.or_else(|| {
            // The keys that turn pages in most programs, when nothing is being typed in.
            let typing = ctx.egui_wants_keyboard_input();
            let key = |key| !typing && self.dialog.is_none() && self.printing.is_none() && ctx.input(|i| i.key_pressed(key));
            if key(egui::Key::PageDown) && reader.page + 1 < reader.pages {
                Some(Press::Turn(reader.page + 1))
            } else if key(egui::Key::PageUp) && reader.page > 0 {
                Some(Press::Turn(reader.page - 1))
            } else {
                None
            }
        });
        let (path, title) = (reader.path.clone(), reader.title.clone());
        let source = match &reader.kind {
            Some(Kind::Pdf(pdf)) => Some(Source::Pdf(pdf.path().into())),
            Some(Kind::Words) => reader.page_words().map(|words| Source::Words(words.to_vec())),
            Some(Kind::Picture) => Some(Source::Picture(path.clone())),
            None => None,
        };
        self.reader = Some(reader);
        if unlock {
            self.unlock(&ctx);
        }
        match press {
            None => {}
            Some(Press::Back) => {
                self.close_reader();
                self.show("");
            }
            Some(Press::Turn(page)) => {
                self.stop_speaking();
                if let Some(reader) = &mut self.reader {
                    reader.turn(page);
                    let text = format!("Page {} of {}.", reader.page + 1, reader.pages);
                    self.show(text);
                }
            }
            Some(Press::Stop) => {
                self.stop_speaking();
                if let Some(reader) = &mut self.reader {
                    reader.aloud = None;
                }
            }
            Some(Press::Read) => self.start_reading(&ctx),
            Some(Press::Print) => {
                if let Some(source) = source {
                    self.print(Icon::Document, "the document viewer", &title, source, &ctx);
                }
            }
            Some(Press::Change) => {
                if !self.work_on(&path, &ctx) {
                    self.open_elsewhere(&path);
                }
            }
        }
    }

    pub fn start_reading(&mut self, ctx: &Context) {
        let Some(words) = self.reader.as_ref().and_then(|reader| reader.page_words()) else {
            return self.say("One moment. I am still looking at this page.");
        };
        match words.iter().position(|paragraph| !paragraph.text.trim().is_empty()) {
            Some(first) => {
                // The words have to be on show for the place to be marked.
                if !self.settings.reading.words {
                    self.settings.reading.words = true;
                    self.settings_changed(ctx);
                }
                self.read_from(first);
            }
            None => self.say("This page is a picture, so I can't read the words on it."),
        }
    }
}

enum Press {
    Back,
    Turn(usize),
    Read,
    Stop,
    Print,
    /// Opens it where it can be altered.
    Change,
}

impl Reader {
    fn tools(&mut self, ui: &mut Ui, look: &Look, reading: bool, words: &mut bool) -> Option<Press> {
        let mut press = None;
        let picture = matches!(self.kind, Some(Kind::Picture));
        let pages = matches!(self.kind, Some(Kind::Pdf(_)));
        ui.horizontal(|ui| {
            if widgets::button(ui, look, None, "Back", Style::Main).clicked() {
                press = Some(Press::Back);
            }
            let title = egui::Label::new(RichText::new(&self.title).font(look.title(24.0)).color(look.on_dark)).truncate();
            let shown = ui.add(title);
            ui.ctx().accesskit_node_builder(shown.id, |node| node.set_role(egui::accesskit::Role::Heading));
        });
        ui.horizontal_wrapped(|ui| {
            let mut tool = |label: &str, name: &str, on: bool| {
                let (fill, ink) = look.accent_if(on);
                let shown = widgets::small(ui, look, label, fill, ink);
                ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(name));
                shown.clicked()
            };
            if pages {
                if tool("As printed", "As printed", !*words) {
                    *words = false;
                }
                if tool("Words only", "Words only", *words) {
                    *words = true;
                }
            }
            if self.kind.is_some() && (picture || pages && !*words) {
                if tool("−", "Smaller", false) {
                    self.zoom = (self.zoom / 1.25).max(1.0);
                }
                if tool("+", "Bigger", false) {
                    self.zoom = (self.zoom * 1.25).min(5.0);
                }
            }
            if !picture && self.kind.is_some() {
                if tool("How it looks", "How it looks", self.choosing_looks) {
                    self.choosing_looks = !self.choosing_looks;
                }
                if reading {
                    if tool("Stop reading", "Stop reading", true) {
                        press = Some(Press::Stop);
                    }
                } else if tool("Read it to me", "Read it to me", false) {
                    press = Some(Press::Read);
                }
            }
            if self.kind.is_some() && tool("Print", "Print", false) {
                press = Some(Press::Print);
            }
            if self.office && tool("Change it", "Change it", false) {
                press = Some(Press::Change);
            }
            if self.pages > 1 {
                if self.page > 0 && tool("Page before", "Page before", false) {
                    press = Some(Press::Turn(self.page - 1));
                }
                if self.page + 1 < self.pages && tool("Next page", "Next page", false) {
                    press = Some(Press::Turn(self.page + 1));
                }
                let place = RichText::new(format!("Page {} of {}", self.page + 1, self.pages)).font(look.bold(18.0)).color(look.on_dark);
                ui.add(egui::Label::new(place).extend());
            }
        });
        press
    }

    fn looks(&mut self, ui: &mut Ui, look: &Look, settings: &mut companion_core::settings::Reading) {
        ScrollArea::vertical().id_salt("looks").max_height(ui.available_height() * 0.5).show(ui, |ui| {
            ui.set_width(ui.available_width() - 24.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            for (name, about, tint) in [
                ("As it was made", "", Tint::Printed),
                ("Stronger", "Pale words become darker", Tint::Stronger),
                ("Light words on a dark page", "Easier for eyes that find white too bright", Tint::Dark),
            ] {
                if widgets::choice(ui, look, name, about, settings.tint == tint, true).clicked() {
                    settings.tint = tint;
                }
            }
            if settings.words || matches!(self.kind, Some(Kind::Words)) {
                if widgets::choice(ui, look, "More space between letters and lines", "Many people with dyslexia find this easier", settings.spaced, false).clicked() {
                    settings.spaced = !settings.spaced;
                }
                ui.horizontal(|ui| {
                    if widgets::button(ui, look, None, "Smaller words", Style::Plain).clicked() {
                        settings.size = (settings.size - 4.0).max(18.0);
                    }
                    if widgets::button(ui, look, None, "Larger words", Style::Plain).clicked() {
                        settings.size = (settings.size + 4.0).min(70.0);
                    }
                });
                widgets::words(ui, look, "The dyslexia friendly letters are in Settings, under Size and reading.");
            }
            if widgets::button(ui, look, None, "Done", Style::Main).clicked() {
                self.choosing_looks = false;
            }
        });
    }

    fn page_view(&mut self, ui: &mut Ui, look: &Look, tint: Tint) {
        let ctx = ui.ctx().clone();
        let room = ui.available_size();
        let dots = room.x * self.zoom * ctx.pixels_per_point();
        self.prepare(dots as u32, tint, &ctx);
        let Some((drawn, picture)) = self.picture.as_ref().filter(|((page, ..), _)| *page == self.page) else {
            return widgets::words(ui, look, "Getting the page ready…");
        };
        if drawn.2 != tint || self.drawing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        let shape = picture.resolution_vec2();
        let whole_picture = matches!(self.kind, Some(Kind::Picture));
        // A page fills the width. A picture is shown whole.
        let fit = if whole_picture { (room.x / shape.x).min(room.y / shape.y) } else { (room.x - 24.0) / shape.x };
        let size = shape * fit * self.zoom;
        let words = self.page_words().map(|words| words.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" ")).unwrap_or_default();
        let name = match words.is_empty() {
            true => format!("Page {} of {}, a picture with no words that can be read", self.page + 1, self.pages),
            false => format!("Page {} of {}. {words}", self.page + 1, self.pages),
        };
        let marks: &[[f32; 4]] = if self.mark.as_ref().is_some_and(|(page, _)| *page == self.page) { &self.marks } else { &[] };
        let mut jump = self.jump && !marks.is_empty();
        let jumped = jump;
        ScrollArea::both().id_salt(("page", self.page)).auto_shrink(false).show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(size.max(vec2(room.x - 24.0, 0.0)), Sense::hover());
            let paper = Rect::from_center_size(rect.center(), size);
            egui::Image::new(picture).paint_at(ui, paper);
            for place in marks {
                let rect = Rect::from_min_size(paper.min + vec2(place[0], place[1]) * size, vec2(place[2], place[3]) * size).expand(3.0);
                // A thick line as well as a colour, for anybody who can't see the colour.
                ui.painter().rect(rect, 6.0, Color32::from_rgba_unmultiplied(255, 214, 60, 90), Stroke::new(3.0, Color32::from_rgb(176, 32, 32)), egui::StrokeKind::Outside);
                if std::mem::take(&mut jump) {
                    ui.scroll_to_rect(rect, Some(Align::Center));
                }
            }
            response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &name));
        });
        if jumped {
            self.jump = false;
        }
    }

    fn reading_view(&mut self, ui: &mut Ui, look: &Look, settings: companion_core::settings::Reading) {
        let ctx = ui.ctx().clone();
        self.prepare(1000, settings.tint, &ctx);
        let (paper, ink, mark) = match settings.tint {
            Tint::Printed => (look.surface, look.ink, Color32::from_rgb(255, 226, 130)),
            Tint::Stronger => (Color32::WHITE, Color32::BLACK, Color32::from_rgb(255, 214, 90)),
            Tint::Dark => (Color32::from_rgb(18, 18, 18), Color32::from_rgb(245, 240, 225), Color32::from_rgb(30, 74, 110)),
        };
        let follow = std::mem::take(&mut self.follow);
        // Something being read out, or else the words that answer a question.
        let marked = || {
            let first = self.mark.as_ref()?.1.lines().next()?.trim();
            self.page_words()?.iter().position(|paragraph| paragraph.text.contains(first))
        };
        let aloud = self.aloud.map(|(at, _)| at).or_else(marked);
        let follow = follow || std::mem::take(&mut self.jump);
        Frame::new().fill(paper).corner_radius(10).inner_margin(Margin { left: 26, right: 6, top: 10, bottom: 10 }).show(ui, |ui| {
            ScrollArea::vertical().id_salt(("words", self.page)).auto_shrink(false).show(ui, |ui| {
                let Some(words) = self.page_words() else {
                    ui.label(RichText::new("Finding the words…").font(look.text(20.0)).color(ink));
                    return;
                };
                if words.iter().all(|paragraph| paragraph.text.trim().is_empty()) {
                    let text = "This page is a picture, so I can't find any words on it. Press As printed to see it.";
                    ui.label(RichText::new(text).font(look.text(22.0)).color(ink));
                    return;
                }
                // Short lines, because long ones are easy to lose the place in.
                let width = (settings.size * 30.0).min(ui.available_width() - 30.0);
                ui.spacing_mut().item_spacing.y = settings.size * if settings.spaced { 0.9 } else { 0.55 };
                for (at, paragraph) in words.iter().enumerate() {
                    if paragraph.text.trim().is_empty() {
                        continue;
                    }
                    let size = settings.size / look.scale;
                    let font = if paragraph.heading { look.bold(size * 1.25) } else { look.text(size) };
                    let line = font.size * if settings.spaced { 1.9 } else { 1.45 };
                    let format = egui::TextFormat {
                        extra_letter_spacing: if settings.spaced { settings.size * 0.09 } else { 0.0 },
                        line_height: Some(line),
                        ..egui::TextFormat::simple(font, ink)
                    };
                    let mut job = egui::text::LayoutJob::single_section(paragraph.text.clone(), format);
                    job.wrap.max_width = width;
                    let galley = ui.painter().layout_job(job);
                    let (rect, response) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
                    if aloud == Some(at) {
                        ui.painter().rect(rect.expand(6.0), 8.0, mark, Stroke::new(2.0, ink), egui::StrokeKind::Outside);
                        if follow {
                            response.scroll_to_me(Some(Align::Center));
                        }
                    }
                    ui.painter().galley(rect.min, galley, ink);
                    let role = if paragraph.heading { egui::accesskit::Role::Heading } else { egui::accesskit::Role::Paragraph };
                    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &paragraph.text));
                    ui.ctx().accesskit_node_builder(response.id, |node| node.set_role(role));
                }
                ui.add_space(ui.available_height().min(40.0));
            });
        });
    }
}
