//! Hobbies: the store with its guides, each guide as a list to look through, and
//! everything about one entry in a pop-up.

use crate::{
    app::App,
    guides::{icon_of, needs_whole_screen},
    layout::{self, Kind, Tile},
    sheets::Sheet,
    typing::{self, Hint},
    widgets::{self, Icon, Style},
};
use companion_core::guides::{Entry, Guide, NEEDED, Recipe, STEPS, amount_for, month_name, people_said};
use eframe::egui::{Role, RichText, Ui, WidgetInfo};

const ALL: &str = "Everything";

impl App {
    pub fn hobbies_page(&mut self, ui: &mut Ui) {
        if let Some(name) = self.guides.showing().map(str::to_owned) {
            let look = self.look;
            let mut end = false;
            widgets::banner(ui, &look, look.warning, look.ink, &format!("{name} is open behind this screen."), &["Close it"], |_| end = true);
            if end {
                self.end_show();
            }
        }
        match self.guides.open.filter(|guide| self.guides.shelf.has(*guide)) {
            Some(guide) => self.guide_page(ui, guide),
            None => self.all_guides(ui),
        }
    }

    fn all_guides(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::heading(ui, &look, "Hobbies");
        widgets::words(ui, &look, "Guides that you can add to Companion. Look inside before you choose.");
        let shelf = &self.guides.shelf;
        let tiles = Guide::ALL.map(|guide| Tile { icon: Some(icon_of(guide)), title: guide.name(), about: guide.about(), kind: Kind::Action(if shelf.has(guide) { "Open" } else { "Look inside" }) });
        if let Some(index) = layout::tiles(ui, &look, 330.0, 2, &tiles) {
            let guide = Guide::ALL[index];
            if self.guides.shelf.has(guide) {
                self.open_guide(Some(guide));
                self.say(format!("This is the {}.", guide.name()));
            } else {
                self.open_sheet(Sheet::Addon(guide));
            }
        }
    }

    pub fn addon_sheet(&mut self, ui: &mut Ui, guide: Guide) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let has = self.guides.shelf.has(guide);
        widgets::panel(ui, &look, |ui| {
            widgets::titled(ui, &look, icon_of(guide), guide.about(), &format!("{} pages", guide.entries().len()));
            widgets::ink(ui, &look, guide.brings(), 21.0, false);
            let names: Vec<&str> = guide.entries().iter().step_by(3).take(6).map(|entry| entry.name.as_str()).collect();
            widgets::ink(ui, &look, &format!("Inside: {}, and more.", names.join(", ")), 19.0, false);
        });
        widgets::words(ui, &look, "It is only words. It can't see your files, email, money or passwords.");
        widgets::subheading(ui, &look, if has { "You have this one" } else { "Free while Companion is being tested. Nothing will be charged." });
        ui.horizontal_wrapped(|ui| {
            if has {
                if widgets::button(ui, &look, None, "Take it out", Style::Outline).clicked() {
                    self.add_guide(guide, false, &ctx);
                }
            } else if widgets::button(ui, &look, None, "Add it", Style::Main).clicked() {
                self.add_guide(guide, true, &ctx);
            }
        });
    }

    fn guide_page(&mut self, ui: &mut Ui, guide: Guide) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let small = |ui: &mut Ui, words: &str, main: bool| widgets::small(ui, &look, words, if main { look.accent } else { look.navigation }, if main { look.ink } else { look.on_dark }).clicked();
        ui.horizontal_wrapped(|ui| {
            widgets::heading(ui, &look, guide.name());
            ui.add_space(12.0);
            match guide {
                Guide::Plants if small(ui, &format!("Jobs for {}", month_name(self.guides.month)), true) => self.open_sheet(Sheet::Jobs),
                Guide::Cooking if small(ui, "Add my own recipe", true) => {
                    self.guides.form = Recipe { serves: 2, ..Recipe::default() };
                    self.guides.wrong = None;
                    self.open_sheet(Sheet::Recipe);
                }
                _ => {}
            }
            if small(ui, "All hobbies", false) {
                self.open_guide(None);
            }
            if small(ui, "About this guide", false) {
                self.open_sheet(Sheet::Addon(guide));
            }
        });
        let shelf = self.guides.shelf.clone();
        let finder = |typed: &str| shelf.find(guide, typed).into_iter().take(5).map(|entry| Hint::new(icon_of(guide), entry.name, entry.about)).collect();
        let before = self.guides.typed.clone();
        let go = widgets::search(ui, &look, &format!("Look in the {}", guide.name()), &mut self.guides.typed, false, &finder);
        if self.guides.typed != before {
            self.list_page = 0;
        }
        let mut sections: Vec<String> = vec![ALL.into()];
        let all = shelf.entries(guide);
        for entry in &all {
            if !sections.contains(&entry.section) {
                sections.push(entry.section.clone());
            }
        }
        if guide == Guide::Plants && !shelf.mine.is_empty() {
            sections.insert(1, "The ones I grow".into());
        }
        if !sections.contains(&self.guides.section) {
            self.guides.section = ALL.into();
        }
        let typed = !self.guides.typed.trim().is_empty();
        if !typed {
            ui.horizontal_wrapped(|ui| {
                for section in &sections {
                    let on = *section == self.guides.section;
                    let words = if on { format!("• {section}") } else { section.clone() };
                    let shown = widgets::small(ui, &look, &words, if on { look.surface } else { look.navigation }, if on { look.ink } else { look.on_dark });
                    shown.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, section));
                    if shown.clicked() {
                        self.guides.section = section.clone();
                        self.list_page = 0;
                    }
                }
            });
        }
        let section = &self.guides.section;
        let list: Vec<Entry> = if typed {
            shelf.find(guide, &self.guides.typed)
        } else {
            all.into_iter().filter(|entry| section == ALL || entry.section == *section || section == "The ones I grow" && shelf.mine.contains(&entry.name)).collect()
        };
        if go && let Some(first) = list.first() {
            return self.open_page_of_guide(first.clone());
        }
        if list.is_empty() {
            let sought = self.guides.typed.trim().to_owned();
            widgets::subheading(ui, &look, &format!("There is nothing about “{sought}” here"));
            if widgets::button(ui, &look, Some(Icon::Globe), "Look on the internet", Style::Main).clicked() {
                let topic = match guide {
                    Guide::Cooking => format!("{sought} recipe"),
                    Guide::Plants => format!("how to grow {sought}"),
                    _ => sought,
                };
                self.carry_out(companion_core::intent::Intent::SearchWeb(topic), &ctx);
            }
            return;
        }
        let columns = layout::columns(ui.available_width(), 270.0 * look.scale, ui.spacing().item_spacing.x, 3, 3);
        let shown = columns * layout::rows_that_fit(ui, 92.0 * look.scale, 2, 66.0 * look.scale);
        let pages = list.len().div_ceil(shown);
        self.list_page = self.list_page.min(pages - 1);
        let these = &list[self.list_page * shown..((self.list_page + 1) * shown).min(list.len())];
        let tiles: Vec<Tile> = these.iter().map(|entry| Tile { icon: None, title: &entry.name, about: &entry.about, kind: Kind::Open }).collect();
        if let Some(index) = layout::tiles(ui, &look, 270.0, 3, &tiles) {
            self.open_page_of_guide(these[index].clone());
        }
        layout::page_turner(ui, &look, &mut self.list_page, pages);
    }

    pub fn entry_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(entry) = self.guides.entry.clone() else { return };
        let people = self.guides.people;
        let mut facts = vec![entry.about.clone()];
        facts.extend((!entry.time.is_empty()).then(|| format!("Takes {}", entry.time)));
        widgets::words(ui, &look, &format!("{}.", facts.join(". ")));
        ui.horizontal_wrapped(|ui| {
            if entry.part(STEPS).is_some_and(|steps| entry.is_recipe() && !steps.lines.is_empty()) && widgets::button(ui, &look, Some(Icon::Pot), "Cook with me", Style::Main).clicked() {
                self.guides.step = 0;
                self.open_sheet(Sheet::Step);
            }
            if !entry.web.is_empty() {
                let words = if needs_whole_screen(&entry) { "Open it" } else { "Open the website" };
                if widgets::button(ui, &look, Some(Icon::Globe), words, Style::Main).clicked() {
                    self.open_service(&ctx);
                }
            }
            if widgets::button(ui, &look, Some(Icon::Speaker), "Read it to me", Style::Outline).clicked() {
                self.read_aloud(&format!("{}. {}", entry.name, entry.words(people)));
            }
            if widgets::button(ui, &look, None, "Print", Style::Outline).clicked() {
                self.print_entry(&ctx);
            }
            if !entry.jobs.is_empty() {
                let mine = self.guides.shelf.mine.contains(&entry.name);
                if widgets::button(ui, &look, None, if mine { "I don't grow this now" } else { "I grow this" }, Style::Outline).clicked() {
                    self.guides.shelf.mine.retain(|name| *name != entry.name);
                    if !mine {
                        self.guides.shelf.mine.push(entry.name.clone());
                    }
                    if self.save_shelf() {
                        self.say(if mine { "It is off your list." } else { "I will show you its jobs each month." });
                    }
                }
            }
            if let Some(own) = self.guides.shelf.recipes.iter().find(|recipe| recipe.entry() == entry).cloned()
                && widgets::button(ui, &look, None, "Change it", Style::Outline).clicked()
            {
                self.guides.form = own;
                self.guides.wrong = None;
                self.sheets.pop();
                self.open_sheet(Sheet::Recipe);
            }
        });
        if entry.is_recipe() {
            ui.horizontal_wrapped(|ui| {
                widgets::subheading(ui, &look, &format!("For {}", people_said(people)));
                if people > 1 && widgets::small(ui, &look, "Fewer people", look.navigation, look.on_dark).clicked() {
                    self.guides.people -= 1;
                }
                if people < 20 && widgets::small(ui, &look, "More people", look.navigation, look.on_dark).clicked() {
                    self.guides.people += 1;
                }
            });
        }
        let mut blocks: Vec<(String, Vec<String>)> = entry
            .parts
            .iter()
            .filter(|part| !part.lines.is_empty())
            .map(|part| {
                let lines = part.lines.iter().enumerate();
                let lines = lines.map(|(index, line)| match part.heading.as_str() {
                    NEEDED if entry.is_recipe() => amount_for(line, entry.serves, people),
                    STEPS if entry.is_recipe() => format!("{}. {line}", index + 1),
                    _ => line.strip_prefix("- ").map_or_else(|| line.clone(), |line| format!("• {line}")),
                });
                (part.heading.clone(), lines.collect())
            })
            .collect();
        if !entry.jobs.is_empty() {
            blocks.push(("Through the year".into(), entry.jobs.iter().map(|(month, job)| format!("{}: {job}", month_name(*month))).collect()));
        }
        if !entry.contains.is_empty() {
            blocks.push(("Contains".into(), vec![format!("{}. Always read the packets too.", entry.contains)]));
        }
        // Long blocks and short ones share the width, so that little is left empty.
        let long = |lines: &[String]| lines.iter().map(|line| 40 + line.chars().count()).sum::<usize>();
        let half = blocks.iter().map(|(_, lines)| long(lines)).sum::<usize>() / 2;
        let mut sides: [Vec<_>; 2] = [Vec::new(), Vec::new()];
        let mut used = 0;
        for block in blocks {
            let size = long(&block.1);
            let side = usize::from(!sides[0].is_empty() && used + size / 2 > half);
            used += size;
            sides[side].push(block);
        }
        layout::beside(ui, &look, 330.0, 2, |ui, side| {
            for (heading, lines) in &sides[side] {
                widgets::panel(ui, &look, |ui| {
                    widgets::ink(ui, &look, heading, 21.0, true);
                    for line in lines {
                        widgets::ink(ui, &look, line, 20.0, false);
                    }
                });
            }
        });
    }

    /// One step of a recipe at a time, large enough to read from the cooker.
    pub fn step_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(entry) = self.guides.entry.clone() else { return };
        let Some(steps) = entry.part(STEPS) else { return };
        let last = steps.lines.len() - 1;
        let step = self.guides.step.min(last);
        let said = &steps.lines[step];
        widgets::subheading(ui, &look, &format!("Step {} of {}", step + 1, last + 1));
        widgets::panel(ui, &look, |ui| widgets::ink(ui, &look, said, 36.0, true));
        let mut now = step;
        ui.horizontal_wrapped(|ui| {
            if step < last && widgets::button(ui, &look, None, "Next step", Style::Main).clicked() {
                now += 1;
            }
            if step == last && widgets::button(ui, &look, None, "Finished", Style::Main).clicked() {
                self.sheets.pop();
                self.say("Well done. Remember to turn off the cooker.");
            }
            if step > 0 && widgets::button(ui, &look, None, "Step before", Style::Outline).clicked() {
                now -= 1;
            }
            if widgets::button(ui, &look, Some(Icon::Speaker), "Read it to me", Style::Outline).clicked() {
                self.read_aloud(said);
            }
        });
        if now != step {
            self.guides.step = now;
            self.read_aloud(&steps.lines[now]);
        }
    }

    pub fn jobs_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let jobs = self.jobs_said();
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Month before", Style::Outline).clicked() {
                self.guides.month = (self.guides.month + 10) % 12 + 1;
            }
            if widgets::button(ui, &look, None, "Next month", Style::Outline).clicked() {
                self.guides.month = self.guides.month % 12 + 1;
            }
            if !jobs.is_empty() {
                if widgets::button(ui, &look, Some(Icon::Speaker), "Read them to me", Style::Outline).clicked() {
                    self.read_aloud(&jobs);
                }
                if widgets::button(ui, &look, None, "Print", Style::Outline).clicked() {
                    self.print_jobs(&ctx);
                }
            }
        });
        let own = !self.guides.shelf.mine.is_empty();
        widgets::words(ui, &look, if own { "These are for the plants that you grow." } else { "Open a plant and press I grow this, and only the jobs for your own plants will be here." });
        widgets::panel(ui, &look, |ui| {
            if jobs.is_empty() {
                widgets::ink(ui, &look, "Nothing to do for your plants this month.", 21.0, true);
            }
            for job in jobs.lines() {
                let (name, job) = job.split_once(": ").unwrap_or(("", job));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    widgets::ink(ui, &look, name, 19.0, true);
                    widgets::ink(ui, &look, job, 20.0, false);
                });
            }
        });
    }

    pub fn recipe_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let width = ui.available_width() - 4.0;
        widgets::wording(ui, &look, "What is it called?", &mut self.guides.form.name, width, true);
        layout::beside(ui, &look, 330.0, 2, |ui, side| {
            let (label, text) = if side == 0 { ("What it needs, one on each line", &mut self.guides.form.needed) } else { ("What to do, one step on each line", &mut self.guides.form.steps) };
            let name = ui.label(RichText::new(label).font(look.bold(18.0)).color(look.on_dark));
            let page = typing::Page { label, named_by: Some(name.id), size: 21.0, margin: 14, rows: 6, width: ui.available_width() };
            typing::page(ui, &look, &page, text);
        });
        ui.horizontal_wrapped(|ui| {
            widgets::subheading(ui, &look, &format!("For {}", people_said(self.guides.form.serves)));
            if self.guides.form.serves > 1 && widgets::small(ui, &look, "Fewer people", look.navigation, look.on_dark).clicked() {
                self.guides.form.serves -= 1;
            }
            if self.guides.form.serves < 20 && widgets::small(ui, &look, "More people", look.navigation, look.on_dark).clicked() {
                self.guides.form.serves += 1;
            }
        });
        if let Some(wrong) = self.guides.wrong {
            widgets::subheading(ui, &look, wrong);
        }
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Save", Style::Main).clicked() {
                self.keep_recipe(&ctx);
            }
            let id = self.guides.form.id;
            if id != 0 && widgets::button(ui, &look, None, "Take it out of the book", Style::Outline).clicked() {
                self.guides.shelf.recipes.retain(|recipe| recipe.id != id);
                if self.save_shelf() {
                    self.close_sheets(&ctx);
                    self.say("That recipe is gone from your book.");
                }
            }
        });
    }
}
