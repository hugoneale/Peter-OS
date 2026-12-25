//! Shopping: well-known shops by name, and filling in their forms with the
//! user's own details. Nothing goes into a page until the user has seen it here
//! and said yes, and nothing is ever sent off or paid for.

use crate::{
    app::App,
    layout,
    sheets::Sheet,
    web::View,
    widgets::{self, Icon, Style},
};
use companion_core::{
    browse::{Command, Login, Tab, host},
    details::{self, Details, Form, Part},
    shopping::Shop,
};
use eframe::egui::{Context, Key, Ui};
use std::time::{Duration, Instant};

/// A form that is about to be filled in, once the user has looked at what goes in it.
pub struct Filling {
    pub tab: Tab,
    pub host: String,
    pub form: Form,
    left_out: Vec<Part>,
    password: bool,
}

/// How long a page has to say that a new password went in.
const ANSWER: Duration = Duration::from_secs(5);

/// The user's own details and what is being done with them.
#[derive(Default)]
pub struct Own {
    /// Open only while they are being used, like the passwords.
    pub details: Option<Details>,
    changed: bool,
    pub filling: Option<Filling>,
    /// A password that was made here, until the page says it is in place.
    made: Option<(Login, Instant)>,
    /// Marks of passwords that were made and kept, so that they are not asked about again.
    kept: Vec<u64>,
}

impl Own {
    /// Whether the records have to stay open for this.
    pub fn is_busy(&self) -> bool {
        self.filling.is_some() || self.made.as_ref().is_some_and(|(_, at)| at.elapsed() < ANSWER)
    }

    pub fn has_kept(&self, login: &Login) -> bool {
        self.kept.contains(&mark(login))
    }
}

fn mark(login: &Login) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    (&login.host, &login.password).hash(&mut hash);
    hash.finish()
}

impl App {
    /// The Shopping side of the page that a new tab starts on.
    pub fn shopping(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let width = ui.available_width() - 4.0;
        let typed = widgets::wording(ui, &look, "What would you like to buy? Type it, then press a shop", &mut self.web.to_buy, width, true);
        if typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.web.to_buy.trim().is_empty() {
            self.say("Now press the shop you would like to look in.");
        }
        let wanted = self.web.to_buy.trim().to_owned();
        let mut chosen = None;
        layout::blocks(ui, &look, Shop::ALL.len(), 280.0, 3, |ui, index, width| {
            let shop = Shop::ALL[index];
            let (about, name) = if wanted.is_empty() { (shop.sells().to_owned(), format!("Open {}", shop.name())) } else { (format!("Look for {wanted}"), format!("Look for {wanted} at {}", shop.name())) };
            if super::internet::site_tile(ui, &look, shop.name(), &about, &name, width, false).0 {
                chosen = Some(shop);
            }
        });
        if let Some(shop) = chosen {
            return self.open_shop(shop, &wanted, &ctx);
        }
        ui.add_space(6.0);
        if self.web.is_possible() {
            widgets::words(ui, &look, "When a shop asks for your name and address, I can fill them in for you.");
            ui.horizontal_wrapped(|ui| {
                if widgets::button(ui, &look, Some(Icon::People), "My details", Style::Plain).clicked() {
                    self.web.view = View::Details;
                }
                if widgets::button(ui, &look, Some(Icon::Lock), "My passwords", Style::Outline).clicked() {
                    self.web.view = View::Passwords;
                }
            });
        } else {
            widgets::words(ui, &look, &format!("For now, shops open in {}, which can offer to fill in forms by itself.", companion_platform::BROWSER));
        }
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "Before you pay", 22.0, true);
            for rule in [
                "These buttons open the shop's own website. A link in an email or text may not.",
                "I never keep or fill in card numbers. Type yours only when you are ready to buy.",
                "On eBay and Amazon, other people sell things too. Never pay one by bank transfer.",
            ] {
                widgets::ink(ui, &look, &format!("•  {rule}"), 20.0, false);
            }
        });
    }

    pub fn open_shop(&mut self, shop: Shop, wanted: &str, ctx: &Context) {
        let address = shop.address(wanted);
        self.web.to_buy.clear();
        if self.page == companion_core::intent::Page::Internet && self.web.is_possible() && self.web.open(&address, self.web.page().is_none_or(|page| !page.address.is_empty()), false, ctx) {
            self.web.ready_to_use = true;
            self.show("");
        } else {
            self.visit(&address, ctx);
        }
    }

    // ---- My details -------------------------------------------------------

    /// Returns false when the PIN is needed first.
    fn open_details(&mut self) -> bool {
        if self.web.own.details.is_none() {
            self.web.own.details = self.vault.load::<Details>("details").map(|(details, _)| details);
            self.web.own.changed = false;
            // A start, for somebody who has told Companion their name.
            if let Some(details) = self.web.own.details.as_mut().filter(|details| details.is_empty()) {
                let mut names = self.settings.name.split_whitespace();
                details.first = names.next().unwrap_or_default().to_owned();
                details.last = names.collect::<Vec<_>>().join(" ");
            }
        }
        self.web.own.details.is_some()
    }

    fn save_details(&mut self) -> bool {
        let own = &mut self.web.own;
        let Some(details) = own.details.as_ref().filter(|_| own.changed) else { return true };
        if self.vault.save("details", details).is_err() {
            self.say("I could not save that. The disk may be full.");
            return false;
        }
        own.changed = false;
        true
    }

    /// Before the records lock, and when the page is left. What was typed is kept.
    pub fn close_details(&mut self) {
        self.save_details();
        self.web.own.details = None;
        self.web.own.filling = None;
        self.sheets.retain(|sheet| *sheet != Sheet::FillForm);
    }

    pub fn details_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        if !self.open_details() {
            if widgets::button(ui, &look, None, "Go back", Style::Outline).clicked() {
                self.web.view = View::Pages;
                return self.close_details();
            }
            return self.locked_page(ui, "My details");
        }
        let filling = self.web.own.filling.is_some();
        let back = if filling { "Back to the page" } else { "Back" };
        if widgets::heading_with_back(ui, &look, "My details", widgets::TITLE, back) {
            self.web.view = View::Pages;
            return self.close_details();
        }
        let text = if self.vault.has_pin() {
            "Type these once, and I can fill in forms for you. They are locked with your PIN, and the AI never sees them."
        } else {
            "Type these once, and I can fill in forms for you. The AI never sees them. For more safety, choose a PIN in Settings."
        };
        widgets::words(ui, &look, text);
        let Some(details) = self.web.own.details.as_mut() else { return };
        let bad_date = !details.born.trim().is_empty() && details::birth(&details.born).is_none();
        let mut fields = [
            ("Title, such as Mrs", &mut details.title),
            ("First name", &mut details.first),
            ("Last name", &mut details.last),
            ("Email address", &mut details.email),
            ("Mobile number", &mut details.mobile),
            ("Home phone number", &mut details.landline),
            ("House and road, such as 12 Rose Lane", &mut details.line1),
            ("Second line, if there is one", &mut details.line2),
            ("Town or city", &mut details.town),
            ("County, if you use one", &mut details.county),
            ("Postcode", &mut details.postcode),
            ("Date of birth, such as 4 March 1942", &mut details.born),
        ];
        let (mut changed, mut typing) = (false, false);
        layout::blocks(ui, &look, fields.len(), 330.0, 3, |ui, index, width| {
            ui.vertical(|ui| {
                ui.set_width(width);
                let (label, text) = &mut fields[index];
                let typed = widgets::field(ui, &look, label, text, width - 4.0, true);
                changed |= typed.changed();
                typing |= typed.has_focus();
            });
        });
        self.web.own.changed |= changed;
        if bad_date && !typing {
            widgets::subheading(ui, &look, "I can't read that date of birth. Please type it like 4 March 1942.");
        }
        let (mut done, mut clear) = (false, false);
        ui.horizontal_wrapped(|ui| {
            done = widgets::button(ui, &look, None, if filling { "Save, and fill in the form" } else { "Save" }, Style::Main).clicked();
            clear = widgets::button(ui, &look, None, "Clear all of these", Style::Outline).clicked();
        });
        if clear {
            self.web.own.details = Some(Details::default());
            self.web.own.changed = true;
            if self.save_details() {
                self.say("I have forgotten your details.");
            }
        } else if done {
            // What came from their name in Settings is kept as well.
            self.web.own.changed = true;
            if self.save_details() {
                self.web.view = View::Pages;
                if filling {
                    self.open_sheet(Sheet::FillForm);
                } else {
                    self.close_details();
                    self.say("Your details are saved.");
                }
            }
        } else if !typing {
            // Moving to the next box is enough, so nothing is lost by walking away.
            self.save_details();
        }
    }

    // ---- Filling in a form ------------------------------------------------

    /// The user has asked for the form on this page to be filled in.
    pub fn begin_filling(&mut self) {
        let Some((tab, host, form)) = self.web.page().and_then(|page| Some((page.tab, host(&page.address)?.to_owned(), page.form.clone()?))) else { return };
        let password = form.password;
        self.web.own.filling = Some(Filling { tab, host, form, left_out: Vec::new(), password });
        self.go_on_filling();
    }

    /// Asks for the PIN, then for the details if there are none, and then shows what will be filled in.
    pub fn go_on_filling(&mut self) {
        if !self.open_details() {
            self.web.view = View::Unlock;
            return;
        }
        let known = self.vault.load::<Details>("details").is_some_and(|(details, _)| !details.is_empty());
        if known {
            self.web.view = View::Pages;
            self.open_sheet(Sheet::FillForm);
        } else {
            self.web.view = View::Details;
            self.say("Please type your details here once. Then I can fill in this form, and others.");
        }
    }

    pub fn fill_form_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let own = &mut self.web.own;
        let (Some(details), Some(filling)) = (&own.details, &mut own.filling) else { return };
        widgets::words(ui, &look, &format!("This would go to {}{}. Press anything you want to leave out.", filling.host, if filling.password { ", with a new password" } else { "" }));
        // Above the list, so that they are in sight in a small window too.
        let nothing = !filling.password && details.answers(&filling.form, &filling.left_out).is_empty();
        let (mut fill, mut change) = (false, false);
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!nothing, |ui| fill = widgets::button(ui, &look, None, "Fill it in", Style::Main).clicked());
            change = widgets::button(ui, &look, None, "Change my details", Style::Outline).clicked();
        });
        let mut missing = Vec::new();
        for part in Part::ALL {
            let text = details.shown(&filling.form, part);
            if text.is_empty() {
                if filling.form.asks.iter().any(|ask| ask.part() == part) {
                    missing.push(part.name().to_lowercase());
                }
                continue;
            }
            let on = !filling.left_out.contains(&part);
            if widgets::choice(ui, &look, &text, part.name(), on, false).clicked() {
                if on { filling.left_out.push(part) } else { filling.left_out.retain(|out| *out != part) }
            }
        }
        if !missing.is_empty() {
            widgets::words(ui, &look, &format!("It also asks for your {}, which I don't have.", missing.join(" and ")));
        }
        if filling.form.password && widgets::choice(ui, &look, "Make a strong password for me", "I will keep it in My passwords, so there is nothing to remember", filling.password, false).clicked() {
            filling.password = !filling.password;
        }
        if change {
            self.sheets.retain(|sheet| *sheet != Sheet::FillForm);
            self.web.view = View::Details;
        } else if fill {
            self.fill_form();
        }
    }

    fn fill_form(&mut self) {
        let (Some(details), Some(filling)) = (self.web.own.details.take(), self.web.own.filling.take()) else { return };
        self.close_details();
        // The page may have moved on while this was being looked at.
        if self.web.page().is_none_or(|page| page.tab != filling.tab || host(&page.address) != Some(&filling.host)) {
            return self.say("The page has changed, so I have not filled anything in.");
        }
        let answers = details.answers(&filling.form, &filling.left_out);
        let password = if filling.password {
            let Ok(password) = details::new_password(filling.form.longest) else {
                return self.say("I could not make a password for this website. Please turn that off, and type one of your own.");
            };
            Some(password)
        } else {
            None
        };
        self.web.own.made = password.clone().map(|password| (Login { host: filling.host.clone(), user: details.email.trim().to_owned(), password }, Instant::now()));
        self.web.tell(&Command::FillForm { tab: filling.tab, host: filling.host, answers, password });
    }

    /// The page has been filled in. A new password is kept now, before the user
    /// sends the form, so that it can't be lost.
    pub fn form_filled(&mut self, tab: Tab, boxes: u32, password: bool) {
        if let Some(page) = self.web.pages.iter_mut().find(|page| page.tab == tab) {
            page.form_done = true;
            page.form_filled = password;
            // Pictures and words of this page may now hold their address.
            page.private = true;
        }
        let made = self.web.own.made.take().map(|(login, _)| login);
        let wanted = made.is_some();
        let mut kept = false;
        if let Some(login) = made.filter(|_| password) {
            let was_open = self.web.logins.is_some();
            if self.open_logins() {
                if let Some(logins) = &mut self.web.logins {
                    logins.keep(login.clone());
                }
                kept = self.save_logins();
            }
            if kept {
                self.web.own.kept.push(mark(&login));
            } else {
                // It is asked about again, where the PIN can be typed.
                self.web.offer = Some(login);
            }
            if !was_open {
                self.web.logins = None;
            }
        }
        let filled = match boxes {
            0 => "",
            1 => "I have filled in one box. ",
            _ => "I have filled in your details. ",
        };
        self.say(match (boxes, kept, wanted) {
            (0, false, _) => "I could not fill in this form. You can type in it yourself.".to_owned(),
            (_, true, _) => format!("{filled}Your new password is in My passwords. Please check the page, then press its own button."),
            (_, false, true) => format!("{filled}The new password is not kept yet. Please check the page before you go on."),
            _ => format!("{filled}Please check the page, then press its own button."),
        });
    }
}
