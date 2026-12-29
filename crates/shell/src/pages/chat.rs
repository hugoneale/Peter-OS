//! The conversation on Home: words on the left, and what they are about on the
//! right. "Back to Home" is always in the same corner.

use crate::{
    app::{App, Mood, page_name},
    chat::{Private, Shown, Turn},
    layout,
    suggest,
    theme::Look,
    widgets::{self, Icon, Style},
};
use companion_core::{files::Item, intent::{Intent, Page}};
use eframe::egui::{self, Context, CornerRadius, Frame, Margin, Role, ScrollArea, Stroke, Ui, WidgetInfo, vec2};

pub fn bubble(ui: &mut Ui, look: &Look, turn: &Turn) {
    let (fill, who) = if turn.mine { (look.accent_faint, "You") } else { (look.surface, "Companion") };
    let room = ui.available_width();
    ui.horizontal_top(|ui| {
        // The user's own words stand a little to the right, and each says whose it is.
        if turn.mine {
            ui.add_space(room * 0.12);
        }
        let corner = CornerRadius::same(12);
        Frame::new().fill(fill).corner_radius(corner).stroke(Stroke::new(1.0, look.ink_soft)).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(room * 0.88 - 40.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                widgets::ink(ui, look, who, 16.0, true);
                widgets::ink(ui, look, &turn.text, 21.0, false);
            });
        });
    });
}

impl App {
    /// The last answer, large, with what it is about beside it.
    pub fn chat_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let (mut back, mut before) = (false, false);
        widgets::header(ui, &look, "Companion", "Ask me anything.", |ui| {
            before = self.chat.turns.len() > 2 && widgets::small(ui, &look, "What we said before", look.surface, look.ink).clicked();
            back = widgets::small_with(ui, &look, Some(Icon::Back), "Back to Home", look.surface, look.ink).clicked();
        });
        if back {
            self.end_chat();
            self.brain.forget();
            return self.say("This is Home.");
        }
        if before {
            self.chat.back = 0;
            self.open_sheet(crate::sheets::Sheet::SaidBefore);
        }
        let gap = 16.0;
        let height = layout::room_left(ui, 20.0).max(330.0);
        let wide = ui.available_width() > 860.0 * look.scale.sqrt();
        let nothing = matches!(self.chat.shown, Shown::Nothing);
        if !wide && !nothing {
            // No room side by side: what was found first, and the last answer under it.
            if matches!(self.chat.shown, Shown::Pin) {
                return self.locked_page(ui, "Your PIN");
            }
            self.beside_chat(ui, &ctx);
            return self.answer(ui, &ctx, 0.0);
        }
        let left = if nothing { ui.available_width() } else { ((ui.available_width() - gap) * 0.46).floor() };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(left, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(left);
                self.answer(ui, &ctx, height);
            });
            if !nothing {
                let right = ui.available_width();
                ui.allocate_ui_with_layout(vec2(right, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(right);
                    ui.set_max_height(height);
                    self.beside_chat(ui, &ctx);
                });
            }
        });
    }

    /// What was asked and what the answer is, with what can be done next.
    fn answer(&mut self, ui: &mut Ui, ctx: &Context, height: f32) {
        let look = self.look;
        let mood = self.mood();
        let asked = self.chat.turns.iter().rposition(|turn| turn.mine);
        let question = asked.map(|at| self.chat.turns[at].text.clone());
        let answer: Vec<String> = self.chat.turns.iter().skip(asked.map_or(0, |at| at + 1)).map(|turn| turn.text.clone()).collect();
        // Only the newest few: the rest are under What we said before.
        let answer = answer[answer.len().saturating_sub(2)..].join("\n");
        let speaking = self.is_speaking();
        let mut pressed = "";
        widgets::panel(ui, &look, |ui| {
            let top = ui.cursor().top();
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.horizontal_top(|ui| {
                super::companion::face(ui, &look, mood, 92.0);
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    super::companion::state(ui, &look, if mood == Mood::Listening { "I'm listening" } else { mood.label() }, 17.0);
                    if let Some(question) = &question {
                        ui.add(egui::Label::new(egui::RichText::new(format!("You asked: “{question}”")).font(look.text(18.0)).color(look.ink_soft)).wrap());
                    }
                });
            });
            // The buttons and the box keep their places at the foot.
            let foot = 142.0 * look.scale;
            let used = ui.cursor().top() - top;
            let room = (height - 40.0 - used - foot).max(110.0);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), if height > 0.0 { room } else { 0.0 }), egui::Layout::top_down(egui::Align::Min), |ui| {
                if height > 0.0 {
                    ui.set_min_height(room);
                }
                ScrollArea::vertical().id_salt("answer").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                    // A short answer is written larger than a long one.
                    widgets::ink(ui, &look, &answer, if answer.chars().count() < 160 { 27.0 } else { 22.0 }, true);
                });
            });
            ui.horizontal_wrapped(|ui| {
                if speaking {
                    if widgets::small(ui, &look, "Stop speaking now", look.accent, look.on_accent).clicked() {
                        pressed = "stop";
                    }
                } else if widgets::small_with(ui, &look, Some(Icon::Speaker), "Hear the answer", look.surface, look.ink).clicked() {
                    pressed = "hear";
                }
            });
            let names = self.own_names(&self.ask);
            let (before, files) = (&self.words.before, &self.files);
            let ready = std::mem::take(&mut self.chat.type_now);
            if widgets::search_beside(ui, &look, "Ask something else", "Ask", &mut self.ask, ready, &|typed| suggest::for_home(typed, files, before, &names)) {
                pressed = "ask";
            }
        });
        match pressed {
            "stop" => self.stop_speaking(),
            "hear" => self.read_aloud(&answer),
            "ask" => {
                let text = std::mem::take(&mut self.ask);
                self.search_everything(&text, ctx);
            }
            _ => {}
        }
    }

    /// What the conversation is about.
    fn beside_chat(&mut self, ui: &mut Ui, ctx: &Context) {
        let look = self.look;
        self.photos.receive(ctx);
        // Taken out while it is drawn, and put back unless something new came.
        let mut shown = std::mem::take(&mut self.chat.shown);
        let mut at = self.chat.at;
        match &mut shown {
            Shown::Nothing => {}
            Shown::Photos { title, items } => {
                let (mut every, mut back) = (false, false);
                ui.horizontal_wrapped(|ui| {
                    widgets::subheading(ui, &look, title);
                    every = widgets::small(ui, &look, "Open Pictures", look.navigation, look.on_dark).clicked();
                    back = self.back_to_found(ui);
                });
                if back {
                    return self.chat.show(Shown::Found);
                }
                let open = self.some_photos(ui, items, &mut at);
                if every || open.is_some() {
                    self.go(Page::Photos, ctx);
                    if let Some(item) = open {
                        self.photos.open_one(&item.path);
                    }
                    return;
                }
            }
            Shown::Found => return self.found_list(ui, &mut at, ctx),
            Shown::Paper(paper) => {
                let (mut open, mut back) = (false, false);
                ui.horizontal_wrapped(|ui| {
                    widgets::subheading(ui, &look, paper.title());
                    open = widgets::small(ui, &look, "Open it large", look.navigation, look.on_dark).clicked();
                    back = self.back_to_found(ui);
                });
                if back {
                    return self.chat.show(Shown::Found);
                }
                paper.show_beside(ui, &look, self.settings.reading);
                if open {
                    let path = paper.path().to_owned();
                    self.chat.shown = shown;
                    return self.read_file(&path, ctx);
                }
            }
            Shown::Plan(plan) => {
                let (mut yes, mut no, mut undo) = (false, false, false);
                widgets::subheading(ui, &look, if plan.done { "The new folders" } else { "Folders I would make" });
                ui.horizontal_wrapped(|ui| {
                    if plan.done {
                        undo = self.photos.can_undo() && widgets::button(ui, &look, None, "Undo that", Style::Main).clicked();
                    } else {
                        yes = widgets::button(ui, &look, Some(Icon::Tick), "Yes, make these", Style::Main).clicked();
                        no = widgets::button(ui, &look, None, "No, leave them", Style::Outline).clicked();
                    }
                });
                const EACH: usize = 3;
                let pages = plan.folders.len().div_ceil(EACH);
                at = at.min(pages.max(1) - 1);
                for (name, items) in plan.folders.iter().skip(at * EACH).take(EACH) {
                    widgets::panel(ui, &look, |ui| {
                        widgets::ink(ui, &look, &format!("{name}: {}", crate::devices::files(items.len(), "photograph", "photographs")), 21.0, true);
                        ui.horizontal(|ui| {
                            let size = vec2(104.0, 72.0);
                            let fit = ((ui.available_width() + 8.0) / (size.x + ui.spacing().item_spacing.x)).floor().max(1.0) as usize;
                            for item in items.iter().take(fit) {
                                self.thumbnail(ui, item, &format!("Photograph {}, for {name}", item.name), size, None);
                            }
                        });
                    });
                }
                layout::page_turner(ui, &look, &mut at, pages);
                if yes || undo || no {
                    self.chat.shown = shown;
                    self.chat.at = at;
                    if yes {
                        self.agree_to_plan(ctx);
                    } else if undo {
                        self.undo_plan(ctx);
                    } else {
                        self.chat.show(Shown::Nothing);
                        self.say("I have left them as they are.");
                    }
                    return;
                }
            }
            Shown::Lines { title, lines, page } => {
                let page = *page;
                let mut open = false;
                ui.horizontal_wrapped(|ui| {
                    widgets::subheading(ui, &look, title);
                    open = widgets::small(ui, &look, &format!("Open {}", page_name(page)), look.navigation, look.on_dark).clicked();
                });
                let each = layout::rows_that_fit(ui, 74.0 * look.scale, 2, 80.0 * look.scale);
                let pages = lines.len().div_ceil(each);
                at = at.min(pages.max(1) - 1);
                widgets::panel(ui, &look, |ui| {
                    for line in lines.iter().skip(at * each).take(each) {
                        widgets::ink(ui, &look, &line.title, 21.0, true);
                        widgets::ink(ui, &look, &line.about, 18.0, false);
                        ui.add_space(6.0);
                    }
                });
                layout::page_turner(ui, &look, &mut at, pages);
                if open {
                    self.go(page, ctx);
                    return;
                }
            }
            Shown::Pin => {
                self.chat.shown = Shown::Pin;
                ScrollArea::vertical().id_salt("pin").auto_shrink([false, true]).show(ui, |ui| self.locked_page(ui, "Your PIN"));
                return;
            }
        }
        if matches!(self.chat.shown, Shown::Nothing) {
            self.chat.shown = shown;
            self.chat.at = at;
        }
    }

    fn back_to_found(&self, ui: &mut Ui) -> bool {
        let look = self.look;
        !self.chat.found.is_empty() && widgets::small_with(ui, &look, Some(Icon::Back), "Back to what I found", look.surface, look.ink).clicked()
    }

    /// What was found, a page at a time, and where else to look.
    fn found_list(&mut self, ui: &mut Ui, at: &mut usize, ctx: &Context) {
        let look = self.look;
        self.chat.shown = Shown::Found;
        widgets::subheading(ui, &look, "What I found");
        let elsewhere = 130.0 * look.scale;
        let each = layout::rows_that_fit(ui, widgets::file_height(ui, &look) + 4.0, 2, elsewhere + 60.0 * look.scale);
        let pages = self.chat.found.len().div_ceil(each);
        *at = (*at).min(pages.max(1) - 1);
        let mut open = None;
        widgets::panel(ui, &look, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for thing in self.chat.found.iter().skip(*at * each).take(each) {
                if widgets::file(ui, &look, thing.icon, &thing.title, &thing.about, "Open").clicked() {
                    open = Some(thing.to.clone());
                }
            }
        });
        layout::page_turner(ui, &look, at, pages);
        self.chat.at = *at;
        if let Some(to) = open {
            return self.open_found(to, ctx);
        }
        widgets::ink(ui, &look, "Not there? I can also look here.", 18.0, false);
        let mut pressed = "";
        ui.horizontal_wrapped(|ui| {
            let mut small = |icon, label: &str, does| {
                if widgets::small_with(ui, &look, Some(icon), label, look.surface, look.ink).clicked() {
                    pressed = does;
                }
            };
            small(Icon::Mail, "Look in my email", "email");
            small(Icon::Money, "Look in my money", "money");
            small(Icon::Globe, "Search the internet", "web");
            if self.watch.shelf.on {
                small(Icon::Television, "Look for it in Watch", "watch");
            }
            if self.brain.is_connected() {
                small(Icon::Assistant, &format!("Ask {}", self.brain.name()), "ai");
            }
        });
        let sought = self.chat.sought.clone();
        match pressed {
            "email" => self.may_look(Private::Email, sought, None, ctx),
            "money" => self.may_look(Private::Money, sought, None, ctx),
            "web" => self.carry_out(Intent::SearchWeb(sought), ctx),
            "watch" => self.told_to_watch(companion_core::watch::Watching::Find(companion_core::watch::Wanted { words: sought, ..Default::default() }), ctx),
            "ai" => self.ask_ai(&sought, ctx),
            _ => {}
        }
    }

    /// Photographs that fill the space, one page at a time. Gives back one that was pressed.
    fn some_photos(&mut self, ui: &mut Ui, items: &[Item], at: &mut usize) -> Option<Item> {
        let look = self.look;
        let columns = if ui.available_width() > 560.0 { 3 } else { 2 };
        let gap = ui.spacing().item_spacing;
        let width = ((ui.available_width() + gap.x) / columns as f32 - gap.x).floor();
        let room = layout::room_left(ui, 70.0 * look.scale);
        let rows = ((room / (width * 0.7 + gap.y)).floor() as usize).clamp(1, 4);
        let height = (room / rows as f32 - gap.y).clamp(80.0, width * 0.75);
        let many = columns * rows;
        let pages = items.len().div_ceil(many);
        *at = (*at).min(pages.max(1) - 1);
        let mut open = None;
        for row in items.iter().skip(*at * many).take(many).collect::<Vec<_>>().chunks(columns) {
            ui.horizontal(|ui| {
                for item in row {
                    let name = format!("Photograph {}, {}", item.name, super::files::day(item.taken));
                    if self.thumbnail(ui, item, &name, vec2(width, height), None).clicked() {
                        open = Some((*item).clone());
                    }
                }
            });
        }
        layout::page_turner(ui, &look, at, pages);
        open
    }

    // ---- Who is in a photograph ---------------------------------------------

    /// Everybody in the photograph that is open, each with a name or a question.
    pub fn faces_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(path) = self.photos.open_now() else { return };
        self.photos.receive(&ctx);
        let Some(faces) = self.recall.faces(&path) else {
            self.recall.first(&path);
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            return widgets::words(ui, &look, "Looking for faces in this picture…");
        };
        if faces.is_empty() {
            return widgets::words(ui, &look, "I can't see a face in this picture. It works best when people look towards the camera.");
        }
        widgets::words(ui, &look, "Tell me who somebody is once, and I will look for them in your other pictures. It stays on this computer.");
        let (mut ask, mut right, mut wrong) = (None, None, None);
        layout::blocks(ui, &look, faces.len().min(6), 240.0, 3, |ui, index, width| {
            let face = &faces[index];
            let who = self.recall.names.who(face).map(|(name, sure)| (name.to_owned(), sure));
            widgets::panel(ui, &look, |ui| ui.vertical(|ui| {
                ui.set_width(width - 44.0);
                let said = match &who {
                    Some((name, true)) => name.clone(),
                    Some((name, false)) => format!("I think this is {name}"),
                    None => format!("Person {}", index + 1),
                };
                self.photos.face(ui, &path, face.place, &said);
                widgets::ink(ui, &look, &said, 21.0, true);
                let small = |ui: &mut Ui, words: &str, name: String, main: bool| {
                    let shown = widgets::small(ui, &look, words, if main { look.accent } else { look.navigation }, if main { look.on_accent } else { look.on_dark });
                    shown.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
                    shown.clicked()
                };
                ui.horizontal_wrapped(|ui| match &who {
                    Some((name, false)) => {
                        if small(ui, "Yes, that's right", format!("Yes, person {} is {name}", index + 1), true) {
                            right = Some((index, name.clone()));
                        }
                        if small(ui, "No", format!("No, person {} is not {name}", index + 1), false) {
                            wrong = Some((index, name.clone()));
                        }
                    }
                    Some((_, true)) => {
                        if small(ui, "Change", format!("Change who person {} is", index + 1), false) {
                            ask = Some(index);
                        }
                    }
                    None => {
                        if small(ui, "Who is this?", format!("Who is person {}?", index + 1), true) {
                            ask = Some(index);
                        }
                    }
                });
            }));
        });
        if let Some((index, name)) = right {
            self.name_face(&faces[index], &name);
        } else if let Some((index, name)) = wrong {
            self.recall.names.not(&faces[index], Some(&name));
            self.recall.names_changed();
            self.say(format!("Thank you. I won't call that person {name}."));
        } else if let Some(index) = ask {
            self.photos.naming_face = Some((faces[index].clone(), String::new()));
            self.open_sheet(crate::sheets::Sheet::NameFace);
        }
    }

    fn name_face(&mut self, face: &companion_sense::faces::Face, name: &str) {
        self.recall.names.name(face, name);
        self.recall.names_changed();
        let name = name.trim();
        if name.is_empty() {
            return self.say("I have forgotten who that is.");
        }
        let count = self.photos_of_people().iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map_or(0, |(_, items)| items.len());
        let more = if self.recall.left() > 0 { " I am still looking through the others." } else { "" };
        self.say(format!("Thank you. I think {name} is in {}. Press People in Pictures to see them and put right any I got wrong.{more}", crate::devices::files(count, "photograph", "photographs")));
    }

    pub fn name_face_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some((face, mut name)) = self.photos.naming_face.clone() else { return };
        let mut done = widgets::ask_line(ui, &look, "Their name", "Save", &mut name);
        let mut known: Vec<(String, String)> = self.known_people().iter().map(|one| (one.name.to_owned(), one.who.to_owned())).collect();
        known.truncate(9);
        if !known.is_empty() {
            widgets::words(ui, &look, "Or press somebody I know already.");
            let tiles: Vec<layout::Tile> = known.iter().map(|(name, who)| layout::Tile { icon: Some(Icon::People), title: name, about: who, kind: layout::Kind::Action("Choose") }).collect();
            if let Some(index) = layout::tiles(ui, &look, 210.0, 3, &tiles) {
                name = known[index].0.clone();
                done = true;
            }
        }
        if self.recall.names.who(&face).is_some_and(|(_, sure)| sure) && widgets::button(ui, &look, None, "Forget who this is", Style::Outline).clicked() {
            name.clear();
            done = true;
        }
        if done {
            self.sheets.pop();
            self.photos.naming_face = None;
            self.name_face(&face, &name);
        } else {
            self.photos.naming_face = Some((face, name));
        }
    }
}
