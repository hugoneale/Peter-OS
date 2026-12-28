use crate::{
    app::App,
    layout::{self, Kind, Tile},
    widgets::{self, Icon, Style},
};
use companion_core::intent::Page;
use eframe::egui::Ui;

struct Lesson {
    title: &'static str,
    about: &'static str,
    icon: Icon,
    steps: &'static [&'static str],
}

const LESSONS: [Lesson; 4] = [
    Lesson {
        title: "How to write a letter",
        about: "Four short steps",
        icon: Icon::Document,
        steps: &[
            "Press Documents in the list on the left. It is the fourth button.",
            "Press Write a letter. A letter opens with the date already in it.",
            "Press on the page and type. Your letter saves by itself.",
            "Press Print for a paper copy, or Finish when you are done.",
        ],
    },
    Lesson {
        title: "How to find a photograph",
        about: "Three short steps",
        icon: Icon::Photo,
        steps: &[
            "Press Pictures in the list on the left. It is the fifth button.",
            "Press Older photographs to go back in time.",
            "Press a photograph to see it larger. Press Closer to look at a small part.",
        ],
    },
    Lesson {
        title: "How to make the writing bigger",
        about: "Two short steps",
        icon: Icon::Settings,
        steps: &[
            "Press Settings in the list on the left. Then press Size and reading.",
            "Press Size of the writing, then the size that is easiest to read. It changes straight away.",
        ],
    },
    Lesson {
        title: "How to come back from another app",
        about: "Two short steps",
        icon: Icon::Home,
        steps: &[
            "When another app is open, look for the Home button near the bottom left of the screen.",
            "Press it. You come back here, and the other app stays open behind.",
        ],
    },
];

/// The name of each lesson, in order.
pub fn lessons() -> impl Iterator<Item = (&'static str, Icon)> {
    LESSONS.iter().map(|lesson| (lesson.title, lesson.icon))
}

impl App {
    pub fn open_lesson(&mut self, index: usize) {
        self.lesson = Some((index, 0));
        self.say(LESSONS[index].steps[0]);
    }

    pub fn help_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        if let Some((lesson, step)) = self.lesson {
            return self.show_lesson(ui, lesson, step);
        }
        widgets::header(ui, &look, "Help", "You can't break anything by looking around. Home always brings you back.", |_| ());
        let mut tiles = vec![
            Tile { icon: Some(Icon::Home), title: "What was I doing?", about: "Goes back to the last thing you had open", kind: Kind::Open },
            Tile { icon: Some(Icon::Shield), title: "Is this a scam?", about: "Check a message, a call or a website", kind: Kind::Open },
            Tile { icon: Some(Icon::Help), title: "Something is not working", about: "Saves a report to send to whoever helps you", kind: Kind::Open },
        ];
        tiles.extend(LESSONS.iter().map(|lesson| Tile { icon: Some(lesson.icon), title: lesson.title, about: lesson.about, kind: Kind::Open }));
        match layout::tiles(ui, &look, 270.0, 3, &tiles) {
            Some(0) => return self.what_was_i_doing(&ctx),
            Some(1) => return self.check_for_scam(Default::default(), None, &ctx),
            Some(2) => self.open_report(),
            Some(index) => {
                self.open_lesson(index - 3);
            }
            None => {}
        }
        widgets::subheading(ui, &look, "Things you can ask me. Press one to try it");
        const ASK: [&str; 6] = ["Show my pictures", "Is this a scam?", "Find the letter I wrote last Tuesday", "How much have I spent this month?", "Make the writing bigger", "Go back to the normal desktop"];
        let quoted = ASK.map(|text| format!("“{text}”"));
        let tiles: Vec<_> = quoted.iter().map(|text| Tile { icon: None, title: text, about: "", kind: Kind::Open }).collect();
        if let Some(index) = layout::tiles(ui, &look, 270.0, 3, &tiles) {
            self.request(ASK[index], &ctx);
        }
    }

    pub fn open_report(&mut self) {
        self.report = Default::default();
        self.open_sheet(crate::sheets::Sheet::Report);
        self.say("Tell me what happened, if you like. Then press Save the report.");
    }

    fn show_lesson(&mut self, ui: &mut Ui, index: usize, step: usize) {
        let look = self.look;
        let lesson = &LESSONS[index];
        widgets::heading(ui, &look, lesson.title);
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, &format!("Step {} of {}", step + 1, lesson.steps.len()), 20.0, false);
            widgets::ink(ui, &look, lesson.steps[step], 28.0, true);
        });
        let mut next = None;
        ui.horizontal_wrapped(|ui| {
            if step + 1 < lesson.steps.len() {
                if widgets::button(ui, &look, None, "Next step", Style::Main).clicked() {
                    next = Some(step + 1);
                }
            } else if widgets::button(ui, &look, None, "I have finished", Style::Main).clicked() {
                self.lesson = None;
            }
            if step > 0 && widgets::button(ui, &look, None, "Step before", Style::Plain).clicked() {
                next = Some(step - 1);
            }
            if widgets::button(ui, &look, None, "Back to Help", Style::Outline).clicked() {
                self.lesson = None;
            }
        });
        if let Some(next) = next {
            self.lesson = Some((index, next));
            self.say(lesson.steps[next]);
        }
    }

    /// Guided mode: what this screen is for, and what to do next.
    pub fn guide(&self, ui: &mut Ui) {
        let look = self.look;
        let (now, next) = match self.page {
            Page::Home => ("This is the main screen.", "Press one of the large buttons, or type what you need and press Search."),
            Page::Internet => ("You can look things up on the internet.", "Type what you are looking for, then press Search the internet."),
            Page::Money => ("These are your money records.", "Press Add money spent to write something down."),
            _ if self.desk.work.is_some() => ("We are working on your document.", "Press on it and type. It saves by itself. Press Finish when you are done."),
            Page::Documents if self.letter.is_some() => ("We are writing your letter.", "Press on the page and type. Press Finish when you are done."),
            Page::Documents => ("These are your letters and documents.", "Press Write a letter, or press one to open it."),
            Page::Spreadsheets | Page::Presentations => ("These are the ones saved on this computer.", "Press the one you want to open it."),
            Page::Photos if self.touch.is_some() => ("You are changing a picture. The first one stays as it was.", "Press a button to try it. Undo takes it back."),
            Page::Photos => ("These are your photographs.", "Press a photograph to see it larger."),
            Page::Email if self.email.accounts().is_empty() => ("You can read and write your email here.", "Press Add my email address to begin."),
            Page::Email => ("You can read and write your email here.", "Press an email to read it, or press Write an email."),
            Page::Files => ("This is everything you have saved.", "Type a word from its name, then press Open."),
            Page::Scam => ("Here you can check anything that worries you.", "Say how it came, type what it says, and press Check it."),
            Page::Help => ("This is where you get help.", "Press What was I doing, or choose something to learn."),
            Page::Weather => ("This is your weather, and your own weather journal.", "Press a day to see more, or press My weather journal to write something down."),
            Page::People if self.circle.people.living().next().is_none() => ("This is the place for everybody you know.", "Press Add somebody to begin."),
            Page::People => ("These are your contacts: everybody you know.", "Press a name to see their number, or press Add somebody."),
            Page::Games => ("These are puzzles, made for you when you ask.", "Press one. You can leave it at any time and carry on later."),
            Page::Player => ("This is where your music and films are.", "Press one to play it. The large button in the middle stops and starts it."),
            Page::Hobbies => ("These are guides for plants, cooking and more.", "Press one to look inside."),
            Page::Watch if !self.watch.shelf.on => ("You can watch television and films from here.", "Press the services you have, then press Turn on Watch."),
            Page::Watch if self.watch.open.is_some() => ("This is one programme, with its episodes.", "Press an episode to watch it. The Home button brings you back."),
            Page::Watch => ("This finds television, films and videos.", "Type a name and press Search, or press one of the pictures."),
            Page::Calendar => ("This is your calendar.", "Type what is on and when, then press Add. I will remind you."),
            Page::Map => ("This is a map. You can plan a journey, or keep notes about places.", "Press Where from? to begin, or press anywhere on the map."),
            Page::News => ("These are the latest headlines.", "Press a headline to read a little more."),
            Page::Settings => ("You can change how Companion works for you.", "Press a choice to try it. You can always change it back."),
        };
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, now, 20.0, true);
            widgets::ink(ui, &look, &format!("Next step: {next}"), 20.0, false);
        });
        ui.add_space(8.0);
    }
}
