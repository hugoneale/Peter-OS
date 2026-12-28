//! Pop-ups. One is on the screen at a time, and Close is always in the same
//! corner. One opened from another goes back to it. What was typed is kept, so
//! closing by mistake loses nothing.

use crate::{
    app::App,
    layout::{self, Kind, Tile},
    pages::settings::Group,
    widgets::{self, Style},
};
use companion_core::log;
use eframe::egui::{self, Color32, Frame, Margin, ScrollArea, Stroke, Ui};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sheet {
    /// The list of places, when there is no room for it beside the page.
    Places,
    Choose(Group),
    Name,
    /// Shown once to whoever had other colours before the Paper theme came.
    TryPaper,
    /// The company it is about is the current one.
    ConnectAi,
    EditAi,
    AiModel,
    AiSees,
    AiKnows,
    Links,
    AddLink,
    /// One of the connected services, by its place in the list.
    Link(usize),
    AddAi,
    /// Whatever is being written down in My Money.
    Money,
    AddBank,
    FindEmail,
    EmailFolders,
    /// Each address, and adding another.
    EmailAddresses,
    /// What else can be done with the email that is open.
    EmailMore,
    Dictionary,
    /// Where the weather is for.
    Place,
    WeatherKey,
    WeatherDay(chrono::NaiveDate),
    /// What the user saw on one day.
    JournalDay,
    JournalDates,
    Outlets,
    Story,
    /// Something in the calendar, being added or changed.
    Event,
    /// Whether what was asked for has been understood.
    CheckEvent,
    /// Everything said to Companion and by it.
    SaidBefore,
    /// The id of what it is about, and the day.
    Reminder(u64, chrono::NaiveDate),
    /// Somebody being added or changed.
    Person,
    /// How the person in the form is related to somebody else.
    Relate,
    /// Whose child, parent or partner the person in the form is.
    Whose,
    /// Who something in the calendar is with.
    With,
    /// One person, and how to reach them.
    Reach(u64),
    /// Who somebody new on the family tree is to this person.
    AddKin(u64),
    /// Which family tree to look at.
    Families,
    /// Asking them for help with the computer.
    AskHelp(u64),
    /// For whoever is helping: how the computer is.
    ForHelper,
    /// The notes about faults, for whoever is mending Companion.
    Report,
    /// The folders that are looked in for the user's files.
    LookIn,
    /// Choosing another one.
    PickFolder,
    /// The password of a wireless network.
    Join,
    /// The name of a new document.
    /// About one add-on in the store.
    Addon(companion_core::guides::Guide),
    /// One plant, recipe or anything else in a guide.
    Entry,
    /// One step of a recipe at a time.
    Step,
    /// What there is to do in the garden.
    Jobs,
    /// A recipe of the user's own.
    Recipe,
    /// Where the ticked pictures should go.
    MovePhotos,
    /// The name of a folder of pictures.
    NameFolder,
    /// Who is in the photograph that is open.
    Faces,
    NameFace,
    /// Speed, words and everything else about what is playing.
    PlayerMore,
    /// More to do with the picture that is open.
    PhotoMore,
    AboutPhoto,
    /// What would go into the form on a website.
    FillForm,
    /// How a new puzzle should be.
    NewGame(companion_core::games::Kind),
    /// Every clue of the crossword.
    Clues,
    NewWork(companion_core::office::Sort),
    /// Looking for a place on the map.
    MapFind,
    /// What can be done with the spot that was pressed.
    MapSpot,
    /// What the user writes about a place.
    MapMark,
    /// One stop of the journey, by its place in it.
    MapStop(usize),
    /// Keeping a journey, with notes and the days it was made.
    MapJourney,
    /// One step of the way at a time.
    MapSteps,
    /// Where the times of buses and trains are.
    MapTimes,
    /// Every series of the programme that is open.
    WatchSeries,
    /// Which service to look in for it.
    WatchWhere,
    /// A picture of it, as large as it goes.
    WatchPicture,
    /// What to press once the service is open.
    WatchOpen,
    WatchServices,
    WatchKey(crate::watch::Key),
    /// What somebody who comes to help has to know, and who to ring.
    HelpNow,
    /// The same, being filled in.
    HelpCard,
    /// Writing down what people say, and saying what is typed.
    Beside,
    /// Words that fill the screen, to be shown to somebody.
    Large,
    /// The words that are said with one press.
    Phrases,
    /// Where things were put.
    Things,
    /// Everyday jobs, one step at a time.
    Everyday,
    EverydayStep,
    EverydayForm,
    /// Every key that does something.
    Keys,
    /// The buttons on the simpler Home.
    SimplePlaces,
    /// More that can be done to the document that is open.
    Work(crate::pages::office::Tools),
}

impl Sheet {
    /// Closed when private records lock.
    pub fn is_private(self) -> bool {
        matches!(self, Self::Money | Self::AddBank | Self::FindEmail | Self::EmailFolders | Self::EmailAddresses | Self::EmailMore | Self::FillForm)
    }
}

impl App {
    /// Opens a pop-up, on top of the one it was asked for from.
    pub fn open_sheet(&mut self, sheet: Sheet) {
        self.sheets.retain(|open| *open != sheet);
        log::choice("pop-up", &sheet);
        self.sheets.push(sheet);
        if self.settings.needs.point_to_hear {
            let title = self.sheet_title(sheet).0;
            self.tell_blind(format!("{title} Press F8 to hear all of it, or Escape to close it."), false);
        }
    }

    pub fn close_sheets(&mut self, ctx: &egui::Context) {
        if !self.sheets.is_empty() {
            self.sheets.clear();
            self.sheets_closed(ctx);
        }
    }

    fn sheets_closed(&mut self, ctx: &egui::Context) {
        self.keep_connected_ai(ctx);
    }

    pub fn sheet_title(&self, sheet: Sheet) -> (String, f32) {
        match sheet {
            Sheet::Places => ("Where would you like to go?".into(), 900.0),
            Sheet::Choose(group) => (self.group(group).title.to_owned(), 860.0),
            Sheet::Name => ("Your name".into(), 560.0),
            Sheet::TryPaper => ("A new look, if you would like it".into(), 760.0),
            Sheet::ConnectAi => (format!("Connect to {}", self.brain.name()), 820.0),
            Sheet::EditAi => (self.brain.name(), 820.0),
            Sheet::AiModel => (format!("Which {} model?", self.brain.name()), 900.0),
            Sheet::AiSees => ("What the AI may see".into(), 860.0),
            Sheet::AiKnows => ("What the AI knows".into(), 860.0),
            Sheet::Links => ("Services the AI may use".into(), 860.0),
            Sheet::AddLink => ("Connect a service".into(), 700.0),
            Sheet::Link(index) => (self.links.all.list.get(index).map_or_else(String::new, |link| link.name.clone()), 860.0),
            Sheet::AddAi => ("Add another AI".into(), 700.0),
            Sheet::Money => (self.money_form_title(), 960.0),
            Sheet::AddBank => ("A bank that is not here".into(), 700.0),
            Sheet::FindEmail => ("Look for an email".into(), 700.0),
            Sheet::Dictionary => ("My dictionary".into(), 860.0),
            Sheet::Place => ("Where are you?".into(), 860.0),
            Sheet::WeatherKey => ("Your Met Office key".into(), 860.0),
            Sheet::WeatherDay(date) => (date.format("%A %-d %B").to_string(), 860.0),
            Sheet::JournalDay => (self.journal_day_title(), 960.0),
            Sheet::JournalDates => ("Which days?".into(), 960.0),
            Sheet::Outlets => ("Who the news is from".into(), 760.0),
            Sheet::Event => (self.event_title().into(), 1000.0),
            Sheet::CheckEvent => ("Shall I remind you?".into(), 800.0),
            Sheet::SaidBefore => ("What we said before".into(), 860.0),
            Sheet::Reminder(..) => ("A reminder for you".into(), 760.0),
            Sheet::Story => ("News".into(), 860.0),
            Sheet::Person => (if self.circle.form.id == 0 { "Add somebody".into() } else { format!("Change {}", self.circle.form.first_name()) }, 900.0),
            Sheet::Whose => (self.whose_question().unwrap_or_default(), 860.0),
            Sheet::Relate => ("How are they related?".into(), 860.0),
            Sheet::With => ("Who is it with?".into(), 860.0),
            Sheet::Reach(id) => (self.circle.people.get(id).map_or_else(String::new, |person| person.name.clone()), 860.0),
            Sheet::AddKin(id) => (if id == companion_core::family::ME { "Who are you adding?".into() } else { format!("Who are they to {}?", self.circle.people.get(id).map_or("them", |person| person.first_name())) }, 860.0),
            Sheet::Families => ("Whose family?".into(), 860.0),
            Sheet::AskHelp(_) => ("What do you need help with?".into(), 900.0),
            Sheet::ForHelper => ("How this computer is".into(), 900.0),
            Sheet::Report => ("Something is not working".into(), 900.0),
            Sheet::LookIn => ("Where I look for your files".into(), 1000.0),
            Sheet::PickFolder => ("Which folder?".into(), 960.0),
            Sheet::Join => (format!("Join “{}”", self.around.joining.as_ref().map_or("", |network| network.name.as_str())), 760.0),
            Sheet::Addon(guide) => (guide.name().into(), 860.0),
            Sheet::Entry | Sheet::Step => (self.guides.entry.as_ref().map_or_else(String::new, |entry| entry.name.clone()), 1080.0),
            Sheet::Jobs => (format!("Jobs for {}", companion_core::guides::month_name(self.guides.month)), 900.0),
            Sheet::Recipe => ("My own recipe".into(), 1000.0),
            Sheet::MovePhotos => ("Where should they go?".into(), 960.0),
            Sheet::NameFolder => (self.folder_title().into(), 760.0),
            Sheet::Faces => ("Who is in this picture?".into(), 960.0),
            Sheet::NameFace => ("Who is this?".into(), 860.0),
            Sheet::NewGame(kind) => (format!("A new one: {}", kind.name()), 980.0),
            Sheet::Clues => ("All the clues".into(), 1000.0),
            Sheet::FillForm => ("Shall I fill this in?".into(), 860.0),
            Sheet::PhotoMore => ("More choices".into(), 860.0),
            Sheet::AboutPhoto => ("About this picture".into(), 860.0),
            Sheet::PlayerMore => ("How it plays".into(), 960.0),
            Sheet::MapFind => (self.map_find_title().into(), 860.0),
            Sheet::MapSpot => (self.map.chosen.as_ref().map_or_else(String::new, |place| companion_core::map::short(&place.name).to_owned()), 860.0),
            Sheet::MapMark => (if self.map.form.id == 0 { "Keep this place".into() } else { "About this place".into() }, 960.0),
            Sheet::MapStop(index) => (self.map.atlas.plan.stops.get(index).map_or_else(String::new, |stop| companion_core::map::short(&stop.name).to_owned()), 760.0),
            Sheet::MapJourney => ("Keep this journey".into(), 960.0),
            Sheet::MapSteps => (self.map.atlas.plan.title(), 860.0),
            Sheet::MapTimes => ("Times of buses and trains".into(), 860.0),
            Sheet::WatchSeries => ("Which series?".into(), 860.0),
            Sheet::WatchWhere => ("Where shall I look?".into(), 900.0),
            Sheet::WatchPicture => (self.watch.open.as_ref().map_or_else(String::new, |open| open.show.name.clone()), 1000.0),
            Sheet::WatchOpen => ("Before it opens".into(), 860.0),
            Sheet::WatchServices => ("My services".into(), 1000.0),
            Sheet::WatchKey(crate::watch::Key::Films) => ("Finding films".into(), 860.0),
            Sheet::WatchKey(crate::watch::Key::Videos) => ("Searching YouTube".into(), 860.0),
            Sheet::NewWork(_) => ("What will you call it?".into(), 700.0),
            Sheet::Work(tools) => (tools.title().into(), 860.0),
            Sheet::HelpNow => ("Help now".into(), 1100.0),
            Sheet::HelpCard => ("What a helper should know".into(), 1000.0),
            Sheet::Beside => ("Talking with somebody beside you".into(), 1200.0),
            Sheet::Large => ("Please read this".into(), 1240.0),
            Sheet::Phrases => ("Words for one press".into(), 860.0),
            Sheet::Things => ("Where I put things".into(), 960.0),
            Sheet::Everyday => ("Everyday jobs".into(), 960.0),
            Sheet::EverydayStep => (self.job_title(), 960.0),
            Sheet::EverydayForm => ("An everyday job".into(), 960.0),
            Sheet::Keys => ("The keys".into(), 900.0),
            Sheet::SimplePlaces => ("Which buttons?".into(), 1000.0),
            Sheet::EmailFolders => ("All your folders".into(), 900.0),
            Sheet::EmailAddresses => ("Your email addresses".into(), 860.0),
            Sheet::EmailMore => ("What would you like to do with it?".into(), 960.0),
        }
    }

    /// Draws the pop-up that is open, if any.
    pub fn sheet(&mut self, ctx: &egui::Context) {
        let Some(sheet) = self.sheets.last().copied() else { return };
        let look = self.look;
        let before = self.settings.clone();
        let (title, width) = self.sheet_title(sheet);
        let screen = ctx.content_rect().size();
        let pad = if screen.x < 760.0 { 16.0 } else { 26.0 };
        let width = (width * look.scale.sqrt()).min(screen.x - 40.0) - 2.0 * pad;
        let tallest = screen.y - 48.0 - 2.0 * pad;
        let back = self.sheets.len() > 1;
        let mut close = false;
        let frame = Frame::new().fill(look.background).stroke(Stroke::new(2.0, look.accent_soft)).corner_radius(18).inner_margin(Margin::same(pad as i8));
        let modal = egui::Modal::new(egui::Id::unique(("sheet", sheet))).frame(frame).backdrop_color(Color32::from_black_alpha(185)).show(ctx, |ui| {
            Self::is_the_page(ui);
            ui.set_width(width);
            // Without this it would stay as small as whatever was in it first.
            ui.set_max_height(tallest);
            let top = ui.cursor().top();
            close = widgets::heading_with_back(ui, &look, &title, 28.0, if back { "Back" } else { "Close" });
            // The line runs from edge to edge, under the name and Close.
            let line = ui.cursor().top();
            let edge = ui.max_rect().x_range().expand(pad);
            ui.painter().with_clip_rect(ctx.content_rect()).hline(edge, line, look.edge());
            ui.add_space(10.0);
            let used = ui.cursor().top() - top;
            ScrollArea::vertical().id_salt(sheet).max_height((tallest - used).max(120.0)).auto_shrink([false, true]).show(ui, |ui| {
                self.sheet_inside(ui, sheet);
            });
        });
        ctx.accesskit_node_builder(modal.response.id, |node| {
            node.set_role(egui::accesskit::Role::Dialog);
            node.set_label(title.as_str());
        });
        self.settle_settings(&before, ctx);
        // Only when it is still the one on top: a choice may have closed or changed it.
        if (close || modal.should_close()) && self.sheets.last() == Some(&sheet) {
            self.sheets.pop();
            if self.sheets.is_empty() {
                self.sheets_closed(ctx);
            }
            if sheet == Sheet::TryPaper {
                self.settings.seen_paper = true;
                self.settings_changed(ctx);
            }
            if sheet == Sheet::FillForm {
                self.close_details();
            }
            if let Sheet::Reminder(id, date) = sheet {
                self.reminder_seen(id, date, None, false);
            }
        }
    }

    fn sheet_inside(&mut self, ui: &mut Ui, sheet: Sheet) {
        let look = self.look;
        match sheet {
            Sheet::Places => self.places_sheet(ui),
            Sheet::HelpNow => self.help_now_sheet(ui),
            Sheet::HelpCard => self.help_card_sheet(ui),
            Sheet::Beside => self.beside_sheet(ui),
            Sheet::Large => self.large_sheet(ui),
            Sheet::Phrases => self.phrases_sheet(ui),
            Sheet::Things => self.things_sheet(ui),
            Sheet::Everyday => self.everyday_sheet(ui),
            Sheet::EverydayStep => self.everyday_step_sheet(ui),
            Sheet::EverydayForm => self.everyday_form_sheet(ui),
            Sheet::Keys => self.keys_sheet(ui),
            Sheet::SimplePlaces => self.simple_places_sheet(ui),
            Sheet::Choose(group) => self.group_choices(ui, group),
            Sheet::Name => {
                widgets::field(ui, &look, "What should I call you?", &mut self.settings.name, ui.available_width() - 4.0, true);
                if widgets::button(ui, &look, None, "Done", Style::Main).clicked() {
                    self.sheets.pop();
                }
            }
            Sheet::TryPaper => self.try_paper_sheet(ui),
            Sheet::ConnectAi => self.connect_ai(ui),
            Sheet::EditAi => self.edit_ai(ui),
            Sheet::LookIn => self.look_in_sheet(ui),
            Sheet::PickFolder => self.pick_folder_sheet(ui),
            Sheet::AiModel => self.choose_model(ui),
            Sheet::AiSees => self.ai_may_see(ui),
            Sheet::AiKnows => self.ai_knows(ui),
            Sheet::Links => self.links_sheet(ui),
            Sheet::AddLink => self.add_link(ui),
            Sheet::Link(index) => self.link_sheet(ui, index),
            Sheet::AddAi => self.add_ai(ui),
            Sheet::Money => self.money_form(ui),
            Sheet::AddBank => self.add_bank(ui),
            Sheet::FindEmail => self.find_email(ui),
            Sheet::Dictionary => self.dictionary_sheet(ui),
            Sheet::EmailFolders => self.folder_list(ui),
            Sheet::EmailAddresses => self.address_list(ui),
            Sheet::EmailMore => self.more_with_email(ui),
            Sheet::Place => self.place_sheet(ui),
            Sheet::WeatherKey => self.weather_key_sheet(ui),
            Sheet::WeatherDay(date) => self.weather_day_sheet(ui, date),
            Sheet::JournalDay => self.journal_day_sheet(ui),
            Sheet::JournalDates => self.journal_dates_sheet(ui),
            Sheet::NewGame(kind) => self.new_game_sheet(ui, kind),
            Sheet::Clues => self.clues_sheet(ui),
            Sheet::FillForm => self.fill_form_sheet(ui),
            Sheet::PhotoMore => self.photo_more_sheet(ui),
            Sheet::AboutPhoto => self.about_photo_sheet(ui),
            Sheet::PlayerMore => self.player_sheet(ui),
            Sheet::Outlets => self.outlets_sheet(ui),
            Sheet::Story => self.story_sheet(ui),
            Sheet::Event => self.event_sheet(ui),
            Sheet::CheckEvent => self.check_event_sheet(ui),
            Sheet::SaidBefore => self.said_before_sheet(ui),
            Sheet::Person => self.person_sheet(ui),
            Sheet::Whose => self.whose_sheet(ui),
            Sheet::Relate => self.relate_sheet(ui),
            Sheet::With => self.with_sheet(ui),
            Sheet::Reach(id) => self.reach_sheet(ui, id),
            Sheet::AddKin(id) => self.add_kin_sheet(ui, id),
            Sheet::Families => self.families_sheet(ui),
            Sheet::AskHelp(id) => self.ask_help_sheet(ui, id),
            Sheet::ForHelper => self.for_helper_sheet(ui),
            Sheet::Report => self.report_sheet(ui),
            Sheet::Join => self.join_sheet(ui),
            Sheet::Addon(guide) => self.addon_sheet(ui, guide),
            Sheet::Entry => self.entry_sheet(ui),
            Sheet::Step => self.step_sheet(ui),
            Sheet::Jobs => self.jobs_sheet(ui),
            Sheet::Recipe => self.recipe_sheet(ui),
            Sheet::MovePhotos => self.move_photos_sheet(ui),
            Sheet::NameFolder => self.name_folder_sheet(ui),
            Sheet::Faces => self.faces_sheet(ui),
            Sheet::NameFace => self.name_face_sheet(ui),
            Sheet::MapFind => self.map_find_sheet(ui),
            Sheet::MapSpot => self.map_spot_sheet(ui),
            Sheet::MapMark => self.map_mark_sheet(ui),
            Sheet::MapStop(index) => self.map_stop_sheet(ui, index),
            Sheet::MapJourney => self.map_journey_sheet(ui),
            Sheet::MapSteps => self.map_steps_sheet(ui),
            Sheet::MapTimes => self.map_times_sheet(ui),
            Sheet::WatchSeries => self.watch_series_sheet(ui),
            Sheet::WatchWhere => self.watch_where_sheet(ui),
            Sheet::WatchPicture => self.watch_picture_sheet(ui),
            Sheet::WatchOpen => self.watch_open_sheet(ui),
            Sheet::WatchServices => self.watch_settings(ui),
            Sheet::WatchKey(key) => self.watch_key_sheet(ui, key),
            Sheet::NewWork(sort) => self.new_work_sheet(ui, sort),
            Sheet::Work(tools) => self.work_sheet(ui, tools),
            Sheet::Reminder(id, date) => self.reminder_sheet(ui, id, date),
        }
    }

    fn places_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let mut places = self.places();
        if !self.settings.simple.on {
            places.extend(crate::app::MORE);
        }
        let tiles: Vec<_> = places.iter().map(|(icon, page)| Tile { icon: Some(*icon), title: crate::app::page_name(*page), about: "", kind: Kind::Open }).collect();
        if let Some(index) = layout::tiles(ui, &look, 200.0, 3, &tiles) {
            let page = places.get(index).map_or(companion_core::intent::Page::Home, |place| place.1);
            self.go(page, &ctx);
            self.say(format!("This is {}.", crate::app::page_name(page)));
        }
    }
}
