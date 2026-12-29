use crate::{
    app::App,
    layout::{self, Kind, Tile},
    widgets::{self, Icon, Style},
};
use crate::sheets::Sheet;
use companion_core::intent::Page;
use eframe::egui::Ui;

struct Lesson {
    title: &'static str,
    about: &'static str,
    icon: Icon,
    steps: &'static [&'static str],
}

const LESSONS: [Lesson; 16] = [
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
    Lesson {
        title: "How to use the mouse",
        about: "Four short steps",
        icon: Icon::Mouse,
        steps: &[
            "Rest your hand on the mouse, with your first finger on the left button.",
            "Slide it slowly. The arrow on the screen moves the same way.",
            "Put the tip of the arrow on what you want. Then press the left button once, and let go.",
            "If your hand shakes, open Settings, then What is hard for me, and press Keeping my hands steady.",
        ],
    },
    Lesson {
        title: "How to use the keyboard",
        about: "Four short steps",
        icon: Icon::Keyboard,
        steps: &[
            "Press a key once, lightly, and let go. Holding it down types the letter again and again.",
            "For a capital letter, hold Shift with one hand and press the letter with the other.",
            "The long key at the bottom puts in a space. The key with a long arrow at the top right rubs out the letter before.",
            "Enter means yes, or go. Escape, at the top left, closes what has just opened.",
        ],
    },
    Lesson {
        title: "How to write an email",
        about: "Five short steps",
        icon: Icon::Mail,
        steps: &[
            "Press Email in the list on the left.",
            "Press Write an email.",
            "Type who it is for. When their name comes up, press it.",
            "Type what it is about, and then what you want to say.",
            "Press Send. I ask you once more before it goes.",
        ],
    },
    Lesson {
        title: "How to tell a true email from a false one",
        about: "Four short steps",
        icon: Icon::Shield,
        steps: &[
            "Be careful of anything that hurries you, frightens you, or says you have won.",
            "No bank, and not the police or the tax office, asks for your PIN, a password or a code by email or telephone.",
            "Don't press the link in it. Look up the company yourself instead.",
            "Press Is this a scam? on Home, and type in what it says. If you are still not sure, ask somebody you trust.",
        ],
    },
    Lesson {
        title: "What to do if a caller asks for money",
        about: "Four short steps",
        icon: Icon::Phone,
        steps: &[
            "Put the telephone down. A real company will not mind.",
            "Never let somebody who rang you look at or use this computer.",
            "Wait a few minutes, or use another telephone. Then ring the number on the back of your bank card.",
            "If money has gone already, ring your bank straight away. You have done nothing wrong.",
        ],
    },
    Lesson {
        title: "How to look something up",
        about: "Three short steps",
        icon: Icon::Globe,
        steps: &[
            "Press Internet in the list on the left.",
            "Type a few words about what you want to know, and press Enter.",
            "Press a blue heading to open it. Press Back to return to the list.",
        ],
    },
    Lesson {
        title: "How to join the Wi-Fi",
        about: "Four short steps",
        icon: Icon::Wifi,
        steps: &[
            "Press Settings in the list on the left. Then press Internet, sound and screen.",
            "Press the name of your own Wi-Fi. It is often on a sticker on the box from your internet company.",
            "Type the password from the same sticker. Capital letters matter.",
            "It is remembered, so you only do this once.",
        ],
    },
    Lesson {
        title: "How to make it louder or quieter",
        about: "Two short steps",
        icon: Icon::Speaker,
        steps: &[
            "Press Settings in the list on the left. Then press Internet, sound and screen.",
            "Press Louder or Quieter. You can also tell me “turn it up” on Home.",
        ],
    },
    Lesson {
        title: "How to get a reminder",
        about: "Three short steps",
        icon: Icon::Calendar,
        steps: &[
            "Press Calendar on Home.",
            "Type it in your own words, such as “dentist on Tuesday at 2:30”, and press Add.",
            "Check what I understood, then save it. I remind you when it is time, if the computer is on.",
        ],
    },
    Lesson {
        title: "How to have your screen read to you",
        about: "Two short steps",
        icon: Icon::Eye,
        steps: &[
            "Press Read this page, at the bottom of the screen, or the F8 key. Press it again to stop.",
            "To hear only what the arrow is on, open Settings, then Seeing, moving and reading, and press Read out what I point at.",
        ],
    },
    Lesson {
        title: "What a file and a folder are",
        about: "Three short steps",
        icon: Icon::Folder,
        steps: &[
            "A file is one thing you have saved, such as a letter or a photograph.",
            "A folder keeps files together, like a drawer. It can have other folders inside it.",
            "You don't have to know where things are. Type a word from the name on Home, and I will find it.",
        ],
    },
    Lesson {
        title: "How to turn the computer off",
        about: "Two short steps",
        icon: Icon::Power,
        steps: &[
            "Press Turn off, at the very bottom of the list on the left. I ask if you are sure.",
            "Wait until the screen is dark before you pull out the plug or close the lid.",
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
            Tile { icon: Some(Icon::Phone), title: "Help now", about: "Who to ring, and what to tell them", kind: Kind::Open },
            Tile { icon: Some(Icon::Home), title: "What was I doing?", about: "Goes back to the last thing you had open", kind: Kind::Open },
            Tile { icon: Some(Icon::Shield), title: "Is this a scam?", about: "Check a message, a call or a website", kind: Kind::Open },
            Tile { icon: Some(Icon::Pin), title: "Where I put things", about: "Keys, glasses and anything else", kind: Kind::Open },
            Tile { icon: Some(Icon::Medicine), title: "Did I take my tablets?", about: "Looks at what you ticked off today", kind: Kind::Open },
            Tile { icon: Some(Icon::Tick), title: "Everyday jobs", about: "Shown one step at a time", kind: Kind::Open },
            Tile { icon: Some(Icon::Microphone), title: "Talk with somebody beside me", about: "Writes down what they say, and says what I type", kind: Kind::Open },
            Tile { icon: Some(Icon::Keyboard), title: "The keys", about: "Everything that can be done without the mouse", kind: Kind::Open },
            Tile { icon: Some(Icon::Help), title: "Something is not working", about: "Saves a report to send to whoever helps you", kind: Kind::Open },
        ];
        if self.settings.simple.on {
            // It is not in the list on the left then.
            tiles.push(Tile { icon: Some(Icon::Settings), title: "Settings", about: "Change how Companion works, or bring back everything", kind: Kind::Open });
        }
        match layout::tiles(ui, &look, 270.0, 3, &tiles) {
            Some(0) => return self.help_now(),
            Some(1) => return self.what_was_i_doing(&ctx),
            Some(2) => return self.check_for_scam(Default::default(), None, &ctx),
            Some(3) => self.open_sheet(Sheet::Things),
            Some(4) => {
                self.ask_memory("Did I take my tablets?");
            }
            Some(5) => self.open_sheet(Sheet::Everyday),
            Some(6) => self.open_sheet(Sheet::Beside),
            Some(7) => self.open_sheet(Sheet::Keys),
            Some(8) => self.open_report(),
            Some(_) => {
                self.go(Page::Settings, &ctx);
                return;
            }
            None => {}
        }
        widgets::subheading(ui, &look, "Learn how, one step at a time");
        let tiles: Vec<_> = LESSONS.iter().map(|lesson| Tile { icon: Some(lesson.icon), title: lesson.title, about: lesson.about, kind: Kind::Open }).collect();
        if let Some(index) = layout::tiles(ui, &look, 270.0, 3, &tiles) {
            self.open_lesson(index);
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
            Page::Home if self.settings.simple.on => ("This is the main screen.", "Press one of the large buttons."),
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
