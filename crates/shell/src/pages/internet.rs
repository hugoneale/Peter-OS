use crate::{
    suggest::{self, WEB_ADDRESS, WEB_SEARCH},
    app::App,
    layout,
    pages::settings::Group,
    sheets::Sheet,
    typing,
    web::View,
    widgets::{self, Icon, Style},
};
use companion_core::words::Where;
use companion_core::{browse::{Command, PartKind, CookieQuestion, Cookies, RobotCheck, Tab, host}, intent::Page, web};
use eframe::egui::{Align, Color32, Key, Layout, Modifiers, Rect, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

/// Something the user did in the row of tabs or buttons.
enum Press {
    Tab(u32),
    CloseTab(u32),
    NewTab,
    Shop,
    Say(Command),
    Go,
    Favourite,
    Print,
    Large,
    Size(bool),
    Ask,
    Words,
}

impl App {
    /// SafeSerf. The page itself is drawn by a separate program, over the space
    /// this leaves for it.
    pub fn internet_page(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        match self.web.view {
            View::Passwords => return in_scroll(ui, |ui| self.passwords_page(ui)),
            View::Details => return in_scroll(ui, |ui| self.details_page(ui)),
            View::Unlock => return in_scroll(ui, |ui| {
                let look = self.look;
                if widgets::button(ui, &look, None, "Back to the page", Style::Outline).clicked() {
                    self.web.view = View::Pages;
                    self.web.own.filling = None;
                    return;
                }
                let form = self.web.own.filling.is_some();
                self.locked_page(ui, if form { "Your details" } else { "Your passwords" });
                if form && !self.vault.is_locked() {
                    self.go_on_filling();
                } else if !form && self.open_logins() {
                    if self.web.offer.is_some() { self.keep_offer() } else { self.fill_password() }
                }
            }),
            View::Pages => {}
        }
        if self.web.pages.is_empty() {
            return in_scroll(ui, |ui| self.start_page(ui));
        }
        self.browser_bars(ui, &ctx);
        let Some(page) = self.web.page().cloned() else { return };
        if page.address.is_empty() && page.stopped.is_none() && !page.loading {
            self.banners(ui, &ctx);
            return in_scroll(ui, |ui| self.start_page(ui));
        }
        if let Some(stopped) = &page.stopped {
            return in_scroll(ui, |ui| self.stopped_page(ui, stopped.clone(), &ctx));
        }
        self.ask_row(ui, &ctx);
        self.banners(ui, &ctx);
        if self.web.words {
            return self.words_only(ui, page.tab);
        }
        let space = ui.available_rect_before_wrap();
        self.web_view(ui, page.tab, space);
        ui.allocate_rect(space, Sense::hover());
    }

    /// The page as plain writing, in the letters, size and colours the user has
    /// chosen, with its links as buttons.
    fn words_only(&mut self, ui: &mut Ui, tab: Tab) {
        let look = self.look;
        self.web.follow(tab);
        let mut wanted = None;
        in_scroll(ui, |ui| {
            if self.web.outline.is_empty() {
                widgets::words(ui, &look, "One moment. I am getting the words of this page.");
            }
            widgets::panel(ui, &look, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0 * look.gap;
                let mut parts = self.web.outline.iter().peekable();
                while let Some(part) = parts.next() {
                    match part.kind {
                        PartKind::Heading(level) => {
                            let size = if level == 1 { 30.0 } else { 25.0 };
                            let heading = ui.label(RichText::new(&part.text).font(look.bold(size)).color(look.ink));
                            ui.ctx().accesskit_node_builder(heading.id, |node| node.set_role(eframe::egui::accesskit::Role::Heading));
                        }
                        PartKind::Words => widgets::ink(ui, &look, &part.text, 21.0, false),
                        PartKind::Picture => widgets::ink(ui, &look, &format!("Picture: {}", part.text), 19.0, false),
                        _ => {
                            // Links that come one after another share the width.
                            ui.horizontal_wrapped(|ui| {
                                let mut part = part;
                                loop {
                                    let sign = match (part.kind, part.value.as_str()) {
                                        (PartKind::Tick, "on") => "Ticked: ",
                                        (PartKind::Tick, _) => "Not ticked: ",
                                        (PartKind::Box | PartKind::Secret, _) => "Type in: ",
                                        (PartKind::List, _) => "Choose: ",
                                        _ => "",
                                    };
                                    let name: String = format!("{sign}{}", part.text).chars().take(70).collect();
                                    if widgets::small(ui, &look, &name, look.navigation, look.on_dark).clicked() {
                                        wanted = Some((part.id, part.kind));
                                    }
                                    match parts.next_if(|next| !matches!(next.kind, PartKind::Heading(_) | PartKind::Words | PartKind::Picture)) {
                                        Some(next) => part = next,
                                        None => break,
                                    }
                                }
                            });
                        }
                    }
                }
            });
        });
        if let Some((part, kind)) = wanted {
            // Typing and choosing from a list need the page itself.
            if matches!(kind, PartKind::Box | PartKind::Secret | PartKind::List) {
                self.web.words = false;
                self.web.ready_to_use = true;
            }
            self.web.tell(&Command::Use { tab, part });
        }
    }

    /// What can be done with the page, from the right.
    fn page_buttons(&mut self, ui: &mut Ui, page: &crate::web::Page, press: &mut Option<Press>) {
        let look = self.look;
        let favourite = self.web.favourites.has(&page.address);
        let star = if favourite { "Saved" } else { "Save" };
        let large = if self.web.large { "Smaller" } else { "Full page" };
        if widgets::small(ui, &look, large, look.navigation, look.on_dark).clicked() {
            *press = Some(Press::Large);
        }
        if self.brain.is_connected() {
            let on = self.web.asking.is_some();
            let ask = widgets::small(ui, &look, "Ask", if on { look.accent } else { look.navigation }, if on { look.on_accent } else { look.on_dark });
            ask.widget_info(|| WidgetInfo::selected(Role::Button, true, on, "Ask the AI about this page"));
            if ask.clicked() {
                *press = Some(Press::Ask);
            }
        }
        let (fill, ink) = if self.web.words { (look.accent, look.on_accent) } else { (look.navigation, look.on_dark) };
        let words = widgets::small(ui, &look, "Words", fill, ink);
        words.widget_info(|| WidgetInfo::selected(Role::Button, true, self.web.words, "Show only the words of this page"));
        if words.clicked() {
            *press = Some(Press::Words);
        }
        if widgets::small(ui, &look, "Print", look.navigation, look.on_dark).clicked() {
            *press = Some(Press::Print);
        }
        let saved = widgets::small(ui, &look, star, if favourite { look.accent } else { look.navigation }, if favourite { look.on_accent } else { look.on_dark });
        let name = if favourite { "Take out of favourites" } else { "Add to favourites" };
        saved.widget_info(|| WidgetInfo::selected(Role::Button, true, favourite, name));
        if saved.clicked() {
            *press = Some(Press::Favourite);
        }
        for (sign, name, larger) in [("+", "Make the page larger", true), ("−", "Make the page smaller", false)] {
            let size = widgets::small(ui, &look, sign, look.navigation, look.on_dark);
            size.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
            if size.clicked() {
                *press = Some(Press::Size(larger));
            }
        }
    }

    fn browser_bars(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context) {
        let look = self.look;
        let mut press = None;
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        // Tabs share the width, so none ever slides out of sight.
        ui.horizontal(|ui| {
            let new = widgets::small_width(ui, &look, false, "New tab") + widgets::small_width(ui, &look, false, "Shopping") + 6.0;
            let count = self.web.pages.len() as f32;
            let width = ((ui.available_width() - new - 6.0) / count - 6.0).min(260.0);
            for page in &self.web.pages {
                let here = Some(page.tab) == self.web.current;
                let title = [&page.title, host(&page.address).unwrap_or("New page")].into_iter().find(|t| !t.is_empty()).unwrap_or("New page").to_owned();
                let (open, close) = widgets::tab(ui, &look, &title, here, width);
                if close {
                    press = Some(Press::CloseTab(page.tab));
                } else if open {
                    press = Some(Press::Tab(page.tab));
                }
            }
            if widgets::small(ui, &look, "New tab", look.navigation, look.on_dark).clicked() {
                press = Some(Press::NewTab);
            }
            if widgets::small(ui, &look, "Shopping", look.navigation, look.on_dark).clicked() {
                press = Some(Press::Shop);
            }
        });
        let Some(page) = self.web.page().cloned() else { return };
        let tab = page.tab;
        // With little width, such as beside the assistant, the address keeps the
        // first line and the rest goes under it.
        let narrow = ui.available_width() < 960.0 * look.scale;
        ui.horizontal(|ui| {
            for (name, on, command) in [("Back", page.back, Command::Back { tab }), ("Forward", page.forward, Command::Forward { tab }), ("Reload", true, Command::Reload { tab })] {
                ui.add_enabled_ui(on, |ui| {
                    if widgets::small(ui, &look, name, look.surface, look.ink).clicked() {
                        press = Some(Press::Say(command));
                    }
                });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !narrow {
                    self.page_buttons(ui, &page, &mut press);
                }
                if widgets::small(ui, &look, "Go", look.accent, look.on_accent).clicked() {
                    press = Some(Press::Go);
                }
                if !self.web.editing {
                    self.web.typed.clone_from(&page.address);
                }
                let box_ = {
                    let (before, favourites, live) = (&self.words.before, &self.web.favourites, &self.words.live);
                    widgets::address_box(ui, &look, &mut self.web.typed, WEB_ADDRESS, "Go", Some(&|typed| suggest::for_web(typed, before, favourites, live)))
                };
                self.web.editing = box_.has_focus() || box_.lost_focus() && self.web.typed != page.address;
                if box_.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    press = Some(Press::Go);
                }
            });
        });
        if narrow {
            ui.horizontal_wrapped(|ui| self.page_buttons(ui, &page, &mut press));
        }
        // The keys that other browsers have.
        if self.dialog.is_none() && self.sheets.is_empty() && self.printing.is_none() && !typing::is_open(ctx) {
            let pressed = |held, key| ctx.input_mut(|i| i.consume_key(held, key));
            if pressed(Modifiers::CTRL, Key::T) {
                press = Some(Press::NewTab);
            } else if pressed(Modifiers::CTRL, Key::W) {
                press = Some(Press::CloseTab(tab));
            } else if pressed(Modifiers::CTRL, Key::R) || pressed(Modifiers::NONE, Key::F5) {
                press = Some(Press::Say(Command::Reload { tab }));
            } else if page.back && pressed(Modifiers::ALT, Key::ArrowLeft) {
                press = Some(Press::Say(Command::Back { tab }));
            } else if page.forward && pressed(Modifiers::ALT, Key::ArrowRight) {
                press = Some(Press::Say(Command::Forward { tab }));
            }
        }
        match press {
            None => {}
            Some(Press::Tab(tab)) => {
                self.web.current = Some(tab);
                self.web.editing = false;
                self.web.looking_for.clear();
                self.web.ready_to_type = if self.web.page().is_some_and(|page| page.address.is_empty()) { 3 } else { 0 };
            }
            Some(Press::CloseTab(tab)) => self.web.close_tab(tab),
            Some(Press::Shop) if page.address.is_empty() && page.stopped.is_none() => self.web.shopping = true,
            Some(new @ (Press::NewTab | Press::Shop)) => {
                self.web.shopping = matches!(new, Press::Shop);
                if self.web.open("about:blank", true, false, ctx) {
                    // The start page is shown until an address is chosen.
                    if let Some(page) = self.web.pages.last_mut() {
                        page.address.clear();
                        page.loading = false;
                    }
                    // Somebody quick has begun already.
                    self.web.looking_for = crate::typing::letters(ctx);
                    self.web.ready_to_type = 3;
                }
            }
            Some(Press::Say(command)) => self.web.tell(&command),
            Some(Press::Go) => {
                let typed = self.web.typed.clone();
                self.search_or_open(&typed, ctx);
            }
            Some(Press::Words) => {
                self.web.words = !self.web.words;
                self.say(if self.web.words { "Here are only the words. Press Words again to see the page as it was made." } else { "Here is the page as it was made." });
            }
            Some(Press::Ask) => self.web.asking = if self.web.asking.is_some() { None } else { Some(String::new()) },
            Some(Press::Print) => self.print_web(tab),
            Some(Press::Size(larger)) => {
                let size = self.settings.web_size * if larger { 1.15 } else { 1.0 / 1.15 };
                self.settings.web_size = size.clamp(0.5, 3.0);
                self.settings_changed(ctx);
            }
            Some(Press::Large) => self.web.large = !self.web.large,
            Some(Press::Favourite) => {
                if self.web.favourites.has(&page.address) {
                    self.web.favourites.remove(&page.address);
                    self.say("I have taken this page out of your favourites.");
                } else {
                    self.web.favourites.add(&page.title, &page.address);
                    self.say("This page is in your favourites now. You will see it when you open Internet, or a new tab.");
                }
                self.save_favourites();
            }
        }
    }

    /// Questions about the page, for people who would rather type than talk.
    fn ask_row(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context) {
        let Some(mut question) = self.web.asking.take() else { return };
        let look = self.look;
        let (mut ask, mut about) = (false, false);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                about = widgets::small(ui, &look, "What does it say?", look.navigation, look.on_dark).clicked();
                ask = widgets::small(ui, &look, "Ask now", look.accent, look.on_accent).clicked();
                let typed = widgets::address_box(ui, &look, &mut question, "Type a question about this page", "Ask", None);
                ask |= typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            });
        });
        if about {
            self.ask_ai("What is this page about? Tell me the main points simply.", ctx);
        } else if ask && !question.trim().is_empty() {
            self.ask_ai(&std::mem::take(&mut question), ctx);
        }
        self.web.asking = Some(question);
    }

    fn save_favourites(&mut self) {
        if self.store.save("favourites", &self.web.favourites).is_err() {
            self.say("I could not save that. The disk may be full.");
        }
    }

    /// Opens an address, or searches for anything else, in the tab being used.
    pub fn search_or_open(&mut self, text: &str, ctx: &eframe::egui::Context) {
        let Some(address) = web::address(text) else {
            self.say("Please type what you are looking for first.");
            return;
        };
        self.note_web(text);
        if address.contains("/search?q=") {
            self.searched(Where::Web, text);
        }
        if self.web.is_possible() && self.web.open(&address, self.web.page().is_none(), false, ctx) {
            self.web.ready_to_use = true;
            self.show("");
        } else {
            self.visit(&address, ctx);
        }
    }

    /// The website's cookie question, asked here in the same words every time.
    fn cookie_banner(&mut self, ui: &mut Ui, tab: Tab, question: CookieQuestion, ctx: &eframe::egui::Context) {
        let look = self.look;
        let mut answer = None;
        if question == CookieQuestion::YesOrNo && self.settings.cookies == Cookies::NotChosen {
            let text = "This website asks about cookies. They remember you, and some let advertisers follow you. What shall I say, here and on every website?";
            widgets::banner(ui, &look, look.accent, look.on_accent, text, &["Essential only (best)", "Accept all", "Ask me each time"], |choice| answer = Some(choice));
            let rule = match answer {
                None => return,
                Some(0) => Cookies::Essential,
                Some(1) => Cookies::Accept,
                Some(_) => Cookies::AskEachTime,
            };
            self.settings.cookies = rule;
            self.settings_changed(ctx);
            self.web.set_cookies(rule);
            return self.say(match rule {
                Cookies::Essential => "I will only allow the cookies that websites need. You can change this on the first page of Internet.",
                Cookies::Accept => "I will accept cookies for you. You can change this on the first page of Internet.",
                _ => "I will ask you on each website.",
            });
        }
        let (text, answers): (&str, &[&str]) = match question {
            CookieQuestion::YesOrNo => ("This website asks about cookies.", &["Essential only", "Accept all"]),
            CookieQuestion::OnlyYes => ("This website only offers to accept its cookies. The page may not work until you do.", &["Accept here", "Leave it"]),
            _ => ("I could not answer this website's cookie question. Please press its own button on the page.", &["OK"]),
        };
        widgets::banner(ui, &look, look.accent, look.on_accent, text, answers, |choice| answer = Some(choice));
        let Some(answer) = answer else { return };
        match question {
            CookieQuestion::YesOrNo => self.web.tell(&Command::AnswerCookies { tab, yes: answer == 1 }),
            CookieQuestion::OnlyYes if answer == 0 => self.web.tell(&Command::AnswerCookies { tab, yes: true }),
            _ => {}
        }
        if let Some(popup) = self.web.popup.as_mut().filter(|popup| popup.tab == tab) {
            popup.cookies = None;
        }
        if let Some(page) = self.web.pages.iter_mut().find(|page| page.tab == tab) {
            page.cookies = None;
        }
    }

    /// Help with a check for robots that keeps coming back. The user always
    /// answers the check itself, on the page.
    fn robot_banner(&mut self, ui: &mut Ui, page: &crate::web::Page, check: RobotCheck, since: std::time::Instant) {
        /// A check that is still there after this long is not going well.
        const LONG: std::time::Duration = std::time::Duration::from_secs(45);
        let Some(site) = host(&page.address).map(str::to_owned) else { return };
        let Some(times) = self.web.robots.get(&site).copied().flatten() else { return };
        if times < 2 && since.elapsed() < LONG {
            ui.ctx().request_repaint_after(LONG.saturating_sub(since.elapsed()));
            return;
        }
        let look = self.look;
        let allowed = self.settings.robot_checks.contains(&site);
        let other = companion_platform::other_browser();
        let mut answers = Vec::new();
        if check == RobotCheck::Inside && !allowed && page.address.starts_with("https://") {
            answers.push("Let it remember me here".to_owned());
        }
        let allow = !answers.is_empty();
        answers.extend(other.map(|name| format!("Open in {name}")));
        answers.push("Hide this".into());
        let text = match (allow, other) {
            (true, _) => "This website keeps checking that you are a person. Letting the check remember you uses a cookie, only on this website.",
            (false, Some(_)) => "This website keeps checking that you are a person. It may work better in your other browser.",
            (false, None) => "This website keeps checking that you are a person. It may work better in Chrome, which a helper can install.",
        };
        let mut answer = None;
        widgets::banner(ui, &look, look.accent, look.on_accent, text, &answers.iter().map(String::as_str).collect::<Vec<_>>(), |choice| answer = Some(choice));
        let Some(answer) = answer else { return };
        if allow && answer == 0 {
            self.settings.robot_checks.push(site.clone());
            self.settings_changed(ui.ctx());
            self.web.set_checks(&self.settings.robot_checks);
            self.web.robots.insert(site.clone(), Some(0));
            self.web.tell(&Command::Reload { tab: page.tab });
            self.say(format!("The check can remember you on {} now. You can change this on the first page of Internet.", site.trim_start_matches("www.")));
        } else if answer + 1 == answers.len() {
            self.web.robots.insert(site, None);
        } else {
            match companion_platform::open_in_other_browser(&page.address) {
                Ok(()) => self.say(format!("I am opening this page in {}. Press the Home button on the screen to come back here.", other.unwrap_or("your other browser"))),
                Err(why) => self.say(why),
            }
        }
    }

    /// Questions about this page, one line each, above it.
    pub fn banners(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context) {
        let look = self.look;
        let Some(page) = self.web.page().cloned() else { return };
        if let Some(why) = &page.warning {
            widgets::banner(ui, &look, look.danger, Color32::WHITE, why, &["Close this page", "Is this a scam?", "Ignore"], |choice| match choice {
                0 => self.web.close_tab(page.tab),
                1 => {
                    let words = format!("{} {}", host(&page.address).unwrap_or_default(), page.title);
                    self.check_for_scam(companion_core::scam::How::Website, Some((words, vec![why.clone()])), ctx);
                }
                _ => {
                    if let Some(page) = self.web.pages.iter_mut().find(|p| p.tab == page.tab) {
                        page.warning = None;
                    }
                }
            });
        }
        if let Some(question) = page.cookies {
            self.cookie_banner(ui, page.tab, question, ctx);
        }
        if let Some((check, since)) = page.robot {
            self.robot_banner(ui, &page, check, since);
        }
        if let Some(offer) = self.web.offer.clone() {
            let text = format!("Shall I remember your password for {}?", offer.host);
            widgets::banner(ui, &look, look.accent, look.on_accent, &text, &["Yes", "Not now", "Never here"], |choice| match choice {
                0 => self.keep_offer(),
                1 => self.web.offer = None,
                _ => {
                    self.settings.never_save.push(offer.host.clone());
                    self.web.offer = None;
                    self.settings_changed(ctx);
                }
            });
        } else if page.form.is_some() && !page.form_done && self.web.bank.is_none() {
            let new = page.form.as_ref().is_some_and(|form| form.password);
            let text = if new { "This page is for a new account. I can fill in your details." } else { "This page asks for your details." };
            widgets::banner(ui, &look, look.accent, look.on_accent, text, &["Fill in my details", "Not now"], |choice| {
                if choice == 0 {
                    self.begin_filling();
                } else if let Some(page) = self.web.pages.iter_mut().find(|p| p.tab == page.tab) {
                    page.form_done = true;
                }
            });
        } else if page.password_box && !page.form_filled && self.web.bank.is_none() {
            widgets::banner(ui, &look, look.navigation, look.on_dark, "This page asks for a password.", &["Fill in my password"], |_| self.fill_password());
        }
        if let Some(notice) = self.web.notice.clone() {
            widgets::banner(ui, &look, look.accent, look.on_accent, &notice, &["OK", "My Files"], |choice| {
                self.web.notice = None;
                if choice == 1 {
                    self.go(Page::Files, ctx);
                }
            });
        }
    }

    pub fn stopped_page(&mut self, ui: &mut Ui, stopped: crate::web::Stopped, ctx: &eframe::egui::Context) {
        let look = self.look;
        ui.add_space(10.0);
        ui.spacing_mut().item_spacing = vec2(14.0, 12.0);
        widgets::panel(ui, &look, |ui| {
            let title = if stopped.can_accept { "Stop and check" } else { "This page did not open" };
            widgets::ink(ui, &look, title, 30.0, true);
            widgets::ink(ui, &look, &stopped.why, 22.0, false);
            widgets::ink(ui, &look, &format!("The address was: {}", host(&stopped.address).unwrap_or(&stopped.address)), 20.0, true);
        });
        let back = self.web.page().is_some_and(|page| !page.address.is_empty() && page.address != stopped.address);
        let tab = self.web.current;
        ui.horizontal_wrapped(|ui| {
            let leave = if back { "Go back to the last page" } else { "Close this tab" };
            if widgets::button(ui, &look, None, leave, Style::Main).clicked() {
                match self.web.pages.iter_mut().find(|page| Some(page.tab) == tab) {
                    Some(page) if back => page.stopped = None,
                    _ => drop(tab.map(|tab| self.web.close_tab(tab))),
                }
            }
            if stopped.can_accept {
                if widgets::button(ui, &look, None, "Open it anyway", Style::Outline).clicked() {
                    self.web.open(&stopped.address, false, true, ctx);
                }
            } else if widgets::button(ui, &look, None, "Try again", Style::Plain).clicked() {
                self.web.open(&stopped.address, false, false, ctx);
            }
        });
    }

    /// Favourites and a search box. Every new tab starts here.
    fn start_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing = vec2(14.0, 12.0);
        let sides = [("Search and favourites", !self.web.shopping), ("Shopping", self.web.shopping)];
        let side = widgets::header(ui, &look, "Internet", "", |ui| widgets::segments(ui, &look, Role::RadioButton, &sides));
        if let Some(side) = side {
            self.web.shopping = side == 1;
        }
        if self.web.shopping {
            return self.shopping(ui);
        }
        let (before, favourites, live) = (&self.words.before, &self.web.favourites, &self.words.live);
        let go = widgets::search(ui, &look, WEB_SEARCH, &mut self.web.looking_for, self.web.ready_to_type > 0, &|typed| suggest::for_web(typed, before, favourites, live));
        if self.web.ready_to_type > 0 {
            self.web.ready_to_type -= 1;
            ctx.request_repaint();
        }
        if go {
            let typed = std::mem::take(&mut self.web.looking_for);
            return self.search_or_open(&typed, &ctx);
        }
        widgets::subheading(ui, &look, "Your favourites");
        let list = self.web.favourites.0.clone();
        if list.is_empty() {
            widgets::words(ui, &look, "Press Save at the top of any page to keep it here.");
        }
        let mut remove = None;
        layout::blocks(ui, &look, list.len(), 260.0, 5, |ui, index, width| {
            let favourite = &list[index];
            let (open, gone) = site_tile(ui, &look, &favourite.name, host(&favourite.address).unwrap_or_default(), &format!("{}, favourite", favourite.name), width, true);
            if gone {
                remove = Some(favourite.address.clone());
            } else if open {
                self.search_or_open(&favourite.address, &ctx);
            }
        });
        if let Some(address) = remove {
            self.web.favourites.remove(&address);
            self.save_favourites();
            self.say("I have taken that out of your favourites.");
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, Some(Icon::Lock), "My passwords", Style::Plain).clicked() {
                self.web.view = View::Passwords;
            }
            if widgets::button(ui, &look, None, "Forget where I have been", Style::Outline).clicked() {
                self.dialog = Some(crate::app::Dialog::ForgetWeb);
            }
            if widgets::button(ui, &look, None, "Cookie choices", Style::Outline).clicked() {
                self.open_sheet(Sheet::Choose(Group::Cookies));
            }
        });
        let checks = self.settings.robot_checks.clone();
        if !checks.is_empty() {
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, "Checks that you are a person", 22.0, true);
                widgets::ink(ui, &look, "These websites may use a cookie to remember that you passed.", 20.0, false);
                ui.horizontal_wrapped(|ui| {
                    for site in &checks {
                        let name = format!("Stop on {}", site.trim_start_matches("www."));
                        if widgets::button(ui, &look, None, &name, Style::Outline).clicked() {
                            self.settings.robot_checks.retain(|allowed| allowed != site);
                            self.settings_changed(&ctx);
                            self.web.set_checks(&self.settings.robot_checks);
                            self.say("The check can't use a cookie there any more.");
                        }
                    }
                });
            });
        }
        if !self.web.is_possible() {
            widgets::words(ui, &look, &format!("For now, pages open in {}.", companion_platform::BROWSER));
        }
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "Staying safe", 22.0, true);
            for rule in [
                "I check for common tricks, but I can't catch them all.",
                "Your bank will never ask for your full password or PIN by phone, text or email.",
                "If a page tells you to hurry, stop. Close it and ask someone you trust.",
            ] {
                widgets::ink(ui, &look, &format!("•  {rule}"), 20.0, false);
            }
        });
    }

    fn passwords_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        if widgets::button(ui, &look, None, "Back to Internet", Style::Outline).clicked() {
            self.web.view = View::Pages;
            self.web.logins = None;
            return;
        }
        if !self.open_logins() {
            return self.locked_page(ui, "My passwords");
        }
        widgets::heading(ui, &look, "My passwords");
        let text = if self.vault.has_pin() {
            "Only you can open these. The AI never sees them."
        } else {
            "The AI never sees these. For more safety, choose a PIN in Settings, under Privacy and PIN."
        };
        widgets::words(ui, &look, text);
        let logins = self.web.logins.clone().unwrap_or_default();
        if logins.0.is_empty() {
            widgets::words(ui, &look, "There are none yet. When you sign in to a website, I will offer to remember it.");
            return;
        }
        let shown = eframe::egui::Id::unique("password shown");
        let showing: Option<usize> = ui.data(|data| data.get_temp(shown));
        let mut remove = None;
        widgets::panel(ui, &look, |ui| {
            for (index, login) in logins.0.iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 260.0 * look.scale);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        widgets::ink(ui, &look, &login.host, 20.0, true);
                        widgets::ink(ui, &look, if login.user.is_empty() { "No name saved" } else { &login.user }, 18.0, false);
                        if showing == Some(index) {
                            // Never in the letters of a title, so that each one is easy to tell apart.
                            ui.label(RichText::new(&login.password).font(look.bold(24.0)).color(look.ink));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, &look, None, "Remove", Style::Outline).clicked() {
                            remove = Some(index);
                        }
                        let label = if showing == Some(index) { "Hide" } else { "Show" };
                        if widgets::button(ui, &look, None, label, Style::Plain).clicked() {
                            let next = (showing != Some(index)).then_some(index);
                            ui.data_mut(|data| match next {
                                Some(index) => drop(data.insert_temp(shown, index)),
                                None => drop(data.remove_temp::<usize>(shown)),
                            });
                        }
                    });
                });
            }
        });
        if let (Some(index), Some(logins)) = (remove, &mut self.web.logins) {
            let gone = logins.0.remove(index);
            ui.data_mut(|data| data.remove_temp::<usize>(shown));
            if self.save_logins() {
                self.say(format!("I have forgotten the password for {}.", gone.host));
            }
        }
    }

    /// A window for signing in somewhere without leaving this screen.
    pub fn popup(&mut self, ctx: &eframe::egui::Context) {
        let Some(popup) = &self.web.popup else { return };
        let look = self.look;
        let (tab, title, help, copied) = (popup.tab, popup.title.clone(), popup.help.clone(), popup.copied.is_some());
        let (site, question) = (popup.site.clone(), popup.cookies);
        let whole = ctx.content_rect();
        let area = whole.shrink2(vec2(70.0, 34.0));
        let (mut close, mut take) = (false, false);
        eframe::egui::Modal::new(eframe::egui::Id::unique("sign in"))
            .area(eframe::egui::Modal::default_area(eframe::egui::Id::unique("sign in area")).fixed_pos(area.min).anchor(eframe::egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)))
            .frame(eframe::egui::Frame::new().fill(look.surface).stroke(Stroke::new(4.0, look.accent)).corner_radius(14).inner_margin(14))
            .backdrop_color(Color32::from_black_alpha(200))
            .show(ctx, |ui| {
                ui.set_width(area.width() - 28.0);
                ui.set_height(area.height() - 28.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 330.0 * look.scale);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        widgets::ink(ui, &look, &title, 26.0, true);
                        widgets::ink(ui, &look, if copied { "You have copied a key. Press Use this key to finish." } else { &help }, 18.0, false);
                        widgets::ink(ui, &look, &format!("You are on {site}"), 18.0, true);
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = widgets::button(ui, &look, None, "Close", Style::Outline).clicked();
                        if copied {
                            take = widgets::button(ui, &look, None, "Use this key", Style::Main).clicked();
                        }
                    });
                });
                if let Some(question) = question {
                    self.cookie_banner(ui, tab, question, ctx);
                }
                let space = Rect::from_min_max(pos2(ui.max_rect().left(), ui.cursor().top() + 4.0), ui.max_rect().max);
                self.web_view(ui, tab, space);
            });
        if take {
            if let Some(key) = self.web.popup.as_mut().and_then(|popup| popup.copied.take()) {
                self.web.tell(&Command::ClearCopied);
                self.web.close_popup();
                self.use_key(key, ctx);
            }
        } else if close {
            self.web.close_popup();
            self.brain.login = None;
        }
    }
}

fn in_scroll(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    eframe::egui::Frame::new().inner_margin(eframe::egui::Margin { left: 22, right: 0, top: 14, bottom: 0 }).show(ui, |ui| {
        eframe::egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width() - 24.0);
            ui.spacing_mut().item_spacing = vec2(14.0, 12.0);
            add(ui);
        });
    });
}

/// Returns whether it was pressed, and whether its Remove was pressed.
pub fn site_tile(ui: &mut Ui, look: &crate::theme::Look, name: &str, site: &str, called: &str, width: f32, can_remove: bool) -> (bool, bool) {
    let height = 84.0 * look.scale.min(1.3);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, called));
    let fill = if response.hovered() { look.surface.lerp_to_gamma(Color32::BLACK, 0.08) } else { look.surface };
    ui.painter().rect(rect, 14.0, fill, look.edge(), StrokeKind::Inside);
    // The first letter in a colour of its own, which stays the same every time.
    let index = name.bytes().fold(0usize, |sum, byte| sum + usize::from(byte)) % 6;
    let colour = [[255, 214, 165], [168, 218, 240], [190, 230, 190], [203, 196, 245], [150, 225, 215], [248, 196, 222]][index];
    let badge = Rect::from_min_size(rect.min + vec2(14.0, (height - 52.0) / 2.0), vec2(52.0, 52.0));
    ui.painter().rect_filled(badge, 12.0, Color32::from_rgb(colour[0], colour[1], colour[2]));
    let letter = name.chars().next().unwrap_or('•').to_uppercase().to_string();
    ui.painter().text(badge.center(), eframe::egui::Align2::CENTER_CENTER, letter, look.bold(28.0), Color32::from_rgb(20, 29, 43));
    let words = |text: &str, font, ink| {
        let mut job = eframe::egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
        job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(width - if can_remove { 126.0 } else { 92.0 });
        ui.painter().layout_job(job)
    };
    let left = badge.right() + 12.0;
    let (title, about) = (words(name, look.bold(20.0), look.ink), words(site.trim_start_matches("www."), look.text(16.0), look.ink_soft));
    let top = rect.center().y - (title.size().y + about.size().y) / 2.0;
    let below = top + title.size().y;
    ui.painter().galley(pos2(left, top), title, look.ink);
    ui.painter().galley(pos2(left, below), about, look.ink_soft);
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 14.0, Stroke::new(4.0, look.warning), StrokeKind::Outside);
    }
    if !can_remove {
        return (response.clicked(), false);
    }
    let cross = Rect::from_center_size(pos2(rect.right() - 24.0, rect.top() + 24.0), vec2(38.0, 38.0));
    let remove = ui.interact(cross, response.id.with("remove"), Sense::click());
    remove.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Remove {name}")));
    widgets::cross(ui, cross, if remove.hovered() || remove.has_focus() { look.danger_words } else { look.ink_soft });
    (response.clicked(), remove.clicked())
}
