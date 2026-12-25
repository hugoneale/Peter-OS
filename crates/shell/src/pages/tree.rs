//! The family tree on the Contacts page: an old-fashioned chart when there is
//! room for it, and one person at a time when the writing is very large.

use crate::{
    app::App,
    layout::{self, Kind, Tile},
    sheets::Sheet,
    theme::Look,
    tree::{Chart, UNKNOWN, initials, with_unknown_parents},
    widgets::{self, Icon},
};
use companion_core::{
    family::{Family, ME, Near, known_through, whose},
    people::{Person, Tie},
};
use eframe::egui::{self, Align2, Color32, Mesh, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, pos2, text::LayoutJob, vec2};

/// The least room for one person on the chart.
const LEAST: egui::Vec2 = vec2(186.0, 108.0);

/// "Lucy", "Lucy and Tom", or "Lucy, Tom and Jack".
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

fn counted(count: usize, one: &str, many: &str) -> String {
    const WORDS: [&str; 11] = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten"];
    format!("{} {}", WORDS.get(count).map_or_else(|| count.to_string(), |word| (*word).to_owned()), if count == 1 { one } else { many })
}

/// What was pressed on a tree.
enum Press {
    Person(u64),
    Centre(u64),
    Add,
}

impl App {
    /// "Your daughter", "You" or "Friend from church".
    fn on_tree(&self, id: u64) -> String {
        match id {
            // Without a name the plate already says "You".
            ME if self.settings.name.trim().is_empty() => String::new(),
            ME => "You".to_owned(),
            _ => self.circle.people.relation(id),
        }
    }

    fn first_on_tree(&self, id: u64) -> String {
        self.circle.people.get(id).map_or_else(|| "You".to_owned(), |person| person.first_name().to_owned())
    }

    /// "Married to", unless they are said to be partners.
    fn joined(&self, one: u64, other: u64) -> &'static str {
        let partner = |from: u64, to: u64| {
            self.circle.people.get(from).is_some_and(|person| {
                let tied = person.ties.iter().filter(|tie| tie.to == to).any(|tie| tie.how.to_lowercase().contains("partner"));
                tied || to == ME && person.who.to_lowercase().contains("partner")
            })
        };
        if partner(one, other) || partner(other, one) { "Partner" } else { "Married to" }
    }

    /// Everything a plate shows and every line that leaves it, in words.
    fn said_on_tree(&self, id: u64, near: &Near) -> String {
        let years = self.circle.people.get(id).map(Person::years).unwrap_or_default().replace('–', "to").replace("Born", "born").replace("Died", "died");
        let about: Vec<String> = [self.on_tree(id), years].into_iter().filter(|part| !part.is_empty()).collect();
        let mut said = vec![self.name_on_tree(id)];
        if !about.is_empty() {
            said.push(about.join(", "));
        }
        if self.circle.people.get(id).is_some_and(|person| !person.is_living() && person.died.is_none()) {
            said.push("Has died".to_owned());
        }
        for partner in &near.partners {
            let name = if *partner == ME { "you".to_owned() } else { self.name_on_tree(*partner) };
            said.push(format!("{} {name}", self.joined(id, *partner)));
        }
        if !near.children.is_empty() {
            let names: Vec<String> = near.children.iter().map(|child| if *child == ME { "you".to_owned() } else { self.first_on_tree(*child) }).collect();
            said.push(format!("{}, {}", counted(near.children.len(), "child", "children"), listed(&names)));
        }
        said.join(". ") + "."
    }

    pub fn tree_page(&mut self, ui: &mut Ui, centre: u64) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        // They may have been taken out of the contacts since.
        let centre = if self.circle.people.get(centre).is_some() { centre } else { ME };
        self.circle.tree = Some(centre);
        let family = Family::of(&self.circle.people);
        let others = !family.others(&self.circle.people).is_empty();
        let one_by_one = ui.available_width() < 660.0 * look.scale || layout::room_left(ui, 0.0) < 380.0 * look.scale;
        let (title, about) = if one_by_one {
            let years = self.circle.people.get(centre).map(Person::years).unwrap_or_default().replace("Born", "born").replace("Died", "died");
            (self.name_on_tree(centre), [self.on_tree(centre), years].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", "))
        } else {
            ("Contacts".to_owned(), "Press anybody to see their number.".to_owned())
        };
        let mut press = None;
        let quiet = |ui: &mut Ui, label: &str| widgets::small(ui, &look, label, look.navigation, look.on_dark).clicked();
        widgets::header(ui, &look, &title, &about, |ui| {
            if one_by_one {
                if quiet(ui, "All names") {
                    self.circle.tree = None;
                }
                if centre != ME && quiet(ui, "My tree") {
                    press = Some(Press::Centre(ME));
                }
                return;
            }
            if widgets::segments(ui, &look, Role::RadioButton, &[("Names", false), ("Family tree", true)]) == Some(0) {
                self.circle.tree = None;
            }
            if centre != ME && quiet(ui, "My own family") {
                press = Some(Press::Centre(ME));
            }
            if others && centre == ME && quiet(ui, "Another family") {
                self.open_sheet(Sheet::Families);
            }
            if quiet(ui, "Print") {
                self.print_tree(centre, &ctx);
            }
            if widgets::small_with(ui, &look, Some(Icon::Add), "Add family", look.accent, look.on_accent).clicked() {
                press = Some(Press::Add);
            }
        });
        let nowhere = self.nowhere(&family);
        if one_by_one {
            self.one_at_a_time(ui, &family, centre, others, &mut press);
        } else {
            let below = if nowhere.is_empty() { 0.0 } else { widgets::small_height(ui, &look) + ui.spacing().item_spacing.y };
            self.whole_tree(ui, &family, centre, below, &mut press);
        }
        self.not_placed(ui, &nowhere);
        match press {
            Some(Press::Person(ME)) if centre == ME => self.open_sheet(Sheet::Name),
            Some(Press::Person(ME)) => self.circle.tree = Some(ME),
            Some(Press::Person(id)) => self.open_sheet(Sheet::Reach(id)),
            Some(Press::Centre(id)) => {
                self.circle.tree = Some(id);
                self.circle.trees.shown = None;
            }
            Some(Press::Add) => self.open_sheet(Sheet::AddKin(centre)),
            None => {}
        }
    }

    fn whole_tree(&mut self, ui: &mut Ui, family: &Family, centre: u64, below: f32, press: &mut Option<Press>) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let mut tree = family.tree(centre);
        if family.near(centre).parents.is_empty() {
            tree = with_unknown_parents(tree, centre);
        }
        self.look_for_portraits(&tree.spots.iter().map(|spot| spot.id).collect::<Vec<_>>(), &ctx);
        let title = self.family_title(centre);
        let head = 58.0 * look.scale;
        let least = LEAST * look.scale;
        let wide = ui.available_width();
        let tall = layout::room_left(ui, below + 4.0).max(head + tree.rows as f32 * least.y + 24.0);
        let (panel, _) = ui.allocate_exact_size(vec2(wide, tall), Sense::hover());
        let gold = if look.paper { Color32::from_rgb(0xb3, 0x92, 0x4e) } else { look.accent_soft };
        let painter = ui.painter().clone();
        painter.rect(panel, 6.0, look.navigation, look.edge(), StrokeKind::Inside);
        // Strong contrast is there for reading, so nothing is drawn behind the words.
        if look.background != Color32::BLACK {
            let oak = self.circle.trees.oak(&ctx);
            let inside = panel.shrink(10.0);
            let part = widgets::crop(oak.resolution_vec2(), inside.size());
            // The trunk stands on the bottom edge.
            let part = part.translate(vec2(0.0, 1.0 - part.bottom()));
            painter.image(oak.id(), inside, part, look.on_dark.gamma_multiply(0.11));
        }
        for (in_from_edge, width) in [(9.0, 2.0), (14.0, 1.0)] {
            painter.rect_stroke(panel.shrink(in_from_edge), 2.0, Stroke::new(width, gold), StrokeKind::Inside);
        }
        let name = painter.layout_no_wrap(title.clone(), look.title(27.0), look.on_dark);
        let at = pos2(panel.center().x - name.size().x / 2.0, panel.top() + 20.0);
        let heading = Rect::from_min_size(at, name.size());
        painter.galley(at, name, look.on_dark);
        let read = ui.interact(heading, ui.scope_id().with("whose family"), Sense::hover());
        read.widget_info(|| WidgetInfo::labeled(Role::Label, true, &title));
        let middle = pos2(panel.center().x, heading.bottom() + 8.0);
        for side in [-1.0, 1.0] {
            painter.line_segment([middle + vec2(side * 14.0, 0.0), middle + vec2(side * 90.0, 0.0)], Stroke::new(1.5, gold));
        }
        diamond(&painter, middle, 6.0, gold, look.on_dark);

        let inside = Rect::from_min_max(pos2(panel.left() + 20.0, panel.top() + head + 10.0), panel.max - vec2(20.0, 18.0));
        let whole = tree.width * least.x;
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(inside).id_salt("tree"));
        if whole <= inside.width() {
            self.chart(&mut inner, family, &tree, inside, centre, gold, press);
            return;
        }
        // Too many people for one screen: it moves sideways, and starts at whoever it is about.
        let mut area = egui::ScrollArea::horizontal().id_salt("across the tree").auto_shrink([false, false]);
        if self.circle.trees.shown != Some(centre) {
            self.circle.trees.shown = Some(centre);
            let x = tree.spots.iter().find(|spot| spot.id == centre).map_or(0.0, |spot| spot.x);
            area = area.horizontal_scroll_offset((x * least.x - inside.width() / 2.0).clamp(0.0, whole - inside.width()));
        }
        area.show(&mut inner, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(whole, inside.height() - 24.0), Sense::hover());
            self.chart(ui, family, &tree, rect, centre, gold, press);
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn chart(&mut self, ui: &mut Ui, family: &Family, tree: &companion_core::family::Tree, area: Rect, centre: u64, gold: Color32, press: &mut Option<Press>) {
        let look = self.look;
        let chart = Chart::new(tree, area, vec2(276.0, 122.0) * look.scale, vec2(22.0 * look.scale, 28.0 * look.scale));
        let painter = ui.painter().clone();
        // A pale edge under every line, so that it shows on the oak.
        let double = |[one, other]: [egui::Pos2; 2]| [-3.5, 3.5].map(|apart| [one + vec2(0.0, apart), other + vec2(0.0, apart)]);
        for (width, colour) in [(7.0, look.navigation), (2.5, look.on_dark)] {
            for line in chart.couples.iter().flat_map(|couple| double(*couple)).chain(chart.lines.iter().copied()) {
                painter.line_segment(line, Stroke::new(width, colour));
            }
        }
        for at in &chart.joints {
            diamond(&painter, *at, 8.0, gold, look.on_dark);
        }
        for (id, rect) in chart.plates {
            if id == UNKNOWN {
                let response = ui.interact(rect, ui.scope_id().with(("person", id)), Sense::click());
                let label = if centre == ME { "Add your parents".to_owned() } else { format!("Add {}'s parents", self.first_on_tree(centre)) };
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{label}. Not known yet")));
                painter.rect_filled(rect, 4.0, widgets::shade(look.background, &response));
                let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
                painter.extend(Shape::dashed_line(&corners, Stroke::new(2.0, look.on_dark), 8.0, 6.0));
                painter.text(rect.center() - vec2(0.0, 2.0), Align2::CENTER_BOTTOM, "+ Add parents", look.bold(18.0), look.on_dark);
                painter.text(rect.center() + vec2(0.0, 4.0), Align2::CENTER_TOP, "Not known yet", look.text(16.0), look.on_dark);
                widgets::focus_ring(ui, &look, &response, 4.0);
                if response.clicked() {
                    *press = Some(Press::Add);
                }
                continue;
            }
            if self.plate(ui, id, rect, id == centre, gold, &family.near(id)) {
                *press = Some(Press::Person(id));
            }
        }
    }

    /// One person: a portrait, their name, who they are and their years.
    fn plate(&self, ui: &mut Ui, id: u64, rect: Rect, centre: bool, gold: Color32, near: &Near) -> bool {
        let look = self.look;
        let person = self.circle.people.get(id);
        let gone = person.is_some_and(|person| !person.is_living());
        let response = ui.interact(rect, ui.scope_id().with(("person", id)), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, self.said_on_tree(id, near)));
        let (fill, ink) = match (centre, gone) {
            (true, _) => (look.accent, look.on_accent),
            (_, true) => (look.background, look.on_dark),
            _ => (look.surface, look.ink),
        };
        let painter = ui.painter();
        painter.rect(rect, 6.0, widgets::shade(fill, &response), look.press_edge(), StrokeKind::Inside);
        if centre {
            painter.rect_stroke(rect.shrink(5.0), 2.0, Stroke::new(1.5, gold), StrokeKind::Inside);
        }
        let pad = 11.0 * look.scale;
        let mut left = rect.left() + pad;
        let name = self.name_on_tree(id);
        if rect.width() >= 212.0 * look.scale {
            let tall = (rect.height() - 2.0 * pad).min(92.0 * look.scale);
            let oval = Rect::from_center_size(pos2(left + tall * 0.4, rect.center().y), vec2(tall * 0.8, tall));
            portrait(painter, &look, oval, self.circle.trees.portrait(id), &initials(&name), gold);
            left = oval.right() + 11.0 * look.scale;
        }
        let room = rect.right() - pad * 0.7 - left;
        let short = |text: String, font, rows: usize| {
            let mut job = LayoutJob::simple(text, font, ink, room);
            job.wrap.max_rows = rows;
            painter.layout_job(job)
        };
        let about = [self.on_tree(id), person.map(Person::years).unwrap_or_default()];
        let few = about.iter().filter(|line| !line.is_empty()).count();
        let one = short(name.clone(), look.bold(19.0), 1).size().y;
        let line = short("Born".to_owned(), look.text(16.0), 1).size().y;
        // A long name takes a second line when there is room for it.
        let rows = if 2.0 * one + few as f32 * line <= rect.height() - 10.0 { 2 } else { 1 };
        let mut lines = vec![short(name, look.bold(19.0), rows)];
        lines.extend(about.into_iter().filter(|line| !line.is_empty()).map(|line| short(line, look.text(16.0), 1)));
        let mut y = rect.center().y - lines.iter().map(|line| line.size().y).sum::<f32>() / 2.0;
        for line in lines {
            let height = line.size().y;
            painter.galley(pos2(left, y), line, ink);
            y += height;
        }
        widgets::focus_ring(ui, &look, &response, 6.0);
        response.clicked()
    }

    /// The same tree in very large writing: one person, and a button for everybody
    /// one step away.
    fn one_at_a_time(&mut self, ui: &mut Ui, family: &Family, centre: u64, others: bool, press: &mut Option<Press>) {
        let look = self.look;
        let near = family.near(centre);
        let joined = near.partners.first().map_or("Married to", |partner| self.joined(centre, *partner));
        let groups = [
            (if near.parents.len() == 1 { "Parent" } else { "Parents" }, &near.parents),
            (joined, &near.partners),
            ("Brothers and sisters", &near.siblings),
            (if near.children.len() == 1 { "Child" } else { "Children" }, &near.children),
        ];
        let nobody = groups.iter().all(|(_, ids)| ids.is_empty());
        widgets::panel(ui, &look, |ui| {
            if nobody {
                widgets::ink(ui, &look, "Nobody is on this tree yet. Press Add family.", 20.0, false);
            }
            for (what, ids) in groups.iter().filter(|(_, ids)| !ids.is_empty()) {
                // As high as the buttons, so that the words are level with theirs.
                ui.spacing_mut().interact_size.y = widgets::small_height(ui, &look);
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(*what).font(look.bold(18.0)).color(look.ink));
                    for id in ids.iter() {
                        let shown = widgets::small(ui, &look, &self.first_on_tree(*id), look.navigation, look.on_dark);
                        let said = self.said_on_tree(*id, &family.near(*id));
                        ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(said));
                        if shown.clicked() {
                            *press = Some(Press::Centre(*id));
                        }
                    }
                });
            }
        });
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            if let Some(person) = self.circle.people.get(centre) {
                let label = if person.is_living() { format!("See {}'s number", person.first_name()) } else { format!("More about {}", person.first_name()) };
                if widgets::small(ui, &look, &label, look.accent, look.on_accent).clicked() {
                    *press = Some(Press::Person(centre));
                }
            }
            if widgets::small_with(ui, &look, Some(Icon::Add), "Add family", look.navigation, look.on_dark).clicked() {
                *press = Some(Press::Add);
            }
            if others && widgets::small(ui, &look, "Another family", look.navigation, look.on_dark).clicked() {
                self.open_sheet(Sheet::Families);
            }
            if widgets::small(ui, &look, "Print", look.navigation, look.on_dark).clicked() {
                self.print_tree(centre, &ctx);
            }
        });
    }

    /// Relations who can't be drawn until it is known whose they are, and anybody
    /// who has died and would otherwise be nowhere at all.
    fn nowhere(&self, family: &Family) -> Vec<u64> {
        let gone = self.circle.people.0.iter().filter(|person| !person.is_living() && family.all_from(person.id).len() == 1).map(|person| person.id);
        let mut ids: Vec<u64> = family.unplaced.iter().copied().chain(gone).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    fn not_placed(&mut self, ui: &mut Ui, ids: &[u64]) {
        let look = self.look;
        let mut chosen = None;
        if !ids.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for id in ids.iter().copied() {
                    if widgets::small(ui, &look, &format!("Where does {} belong?", self.first_on_tree(id)), look.navigation, look.on_dark).clicked() {
                        chosen = self.circle.people.get(id).cloned();
                    }
                }
            });
        }
        if let Some(person) = chosen {
            self.change_person(person);
            self.circle.how.clear();
            self.circle.choosing.clear();
            // The form asks whose they are by itself when it knows what to ask.
            if whose(&self.circle.form.who).is_none() {
                self.open_sheet(Sheet::Relate);
            }
        }
    }

    /// Asks who somebody new is, then opens the form with that filled in.
    pub fn add_kin_sheet(&mut self, ui: &mut Ui, to: u64) {
        const KIN: [&str; 9] = ["Mother", "Father", "Husband", "Wife", "Partner", "Brother", "Sister", "Son", "Daughter"];
        let look = self.look;
        // Grandchildren, cousins and the rest are in the list on the form.
        let more = (to == ME).then_some("Somebody else");
        let tiles: Vec<Tile> = KIN.iter().copied().chain(more).map(|kin| Tile { icon: Some(Icon::People), title: kin, about: "", kind: Kind::Open }).collect();
        let pressed = layout::tiles(ui, &look, 200.0, 3, &tiles);
        if pressed == Some(KIN.len()) {
            self.sheets.retain(|sheet| !matches!(sheet, Sheet::AddKin(_) | Sheet::Reach(_)));
            self.change_person(Person::default());
            self.circle.who_open = true;
        } else if let Some(index) = pressed {
            let person = if to == ME { Person { who: KIN[index].to_owned(), ..Person::default() } } else {
                // Beside a daughter, a son is a grandson.
                let who = known_through(&Family::of(&self.circle.people), to, KIN[index]).unwrap_or_default().to_owned();
                Person { who, ties: vec![Tie { to, how: KIN[index].to_lowercase() }], ..Person::default() }
            };
            self.sheets.retain(|sheet| !matches!(sheet, Sheet::AddKin(_) | Sheet::Reach(_)));
            self.change_person(person);
        }
        widgets::words(ui, &look, if to == ME { "Press Somebody else for a grandchild, an aunt, a cousin and so on." } else { "You can add somebody who has died as well. They are shown only on the tree." });
    }

    /// Every family among the contacts, once each.
    pub fn families_sheet(&mut self, ui: &mut Ui) {
        const MOST: usize = 9;
        let look = self.look;
        let family = Family::of(&self.circle.people);
        let mut left = family.others(&self.circle.people);
        let mut families = Vec::new();
        while let Some(first) = left.first().copied() {
            let all = family.all_from(first);
            // Named after whoever the user knows best.
            let known = left.iter().copied().find(|id| all.contains(id) && self.circle.people.get(*id).is_some_and(|person| !person.who.is_empty())).unwrap_or(first);
            let names: Vec<String> = all.iter().filter(|id| **id != known).map(|id| self.first_on_tree(*id)).collect();
            families.push((known, self.name_on_tree(known), format!("With {}", listed(&names))));
            left.retain(|id| !all.contains(id));
        }
        let pages = families.len().div_ceil(MOST);
        self.list_page = self.list_page.min(pages.saturating_sub(1));
        let from = self.list_page * MOST;
        let tiles: Vec<Tile> = families.iter().skip(from).take(MOST).map(|(_, name, about)| Tile { icon: Some(Icon::People), title: name, about, kind: Kind::Open }).collect();
        if tiles.is_empty() {
            widgets::words(ui, &look, "When you say how two of your contacts are related, their family is here.");
        }
        if let Some(index) = layout::tiles(ui, &look, 240.0, 3, &tiles) {
            self.circle.tree = Some(families[from + index].0);
            self.circle.trees.shown = None;
            self.sheets.retain(|sheet| *sheet != Sheet::Families);
        }
        layout::page_turner(ui, &look, &mut self.list_page, pages);
    }
}

fn diamond(painter: &egui::Painter, at: egui::Pos2, size: f32, fill: Color32, edge: Color32) {
    let corners = vec![at - vec2(0.0, size), at + vec2(size, 0.0), at + vec2(0.0, size), at - vec2(size, 0.0)];
    painter.add(Shape::convex_polygon(corners, fill, Stroke::new(1.0, edge)));
}

/// A photograph in an oval, or their initials.
fn portrait(painter: &egui::Painter, look: &Look, area: Rect, picture: Option<&egui::TextureHandle>, initials: &str, gold: Color32) {
    const SIDES: u32 = 48;
    let half = area.size() / 2.0;
    if let Some(picture) = picture {
        let mut mesh = Mesh::with_texture(picture.id());
        let mut put = |x: f32, y: f32| {
            mesh.vertices.push(egui::epaint::Vertex { pos: area.center() + vec2(x * half.x, y * half.y), uv: pos2(0.5 + x / 2.0, 0.5 + y / 2.0), color: Color32::WHITE });
        };
        put(0.0, 0.0);
        for side in 0..SIDES {
            let (y, x) = (side as f32 * std::f32::consts::TAU / SIDES as f32).sin_cos();
            put(x, y);
        }
        for side in 0..SIDES {
            mesh.add_triangle(0, side + 1, (side + 1) % SIDES + 1);
        }
        painter.add(mesh);
    } else {
        painter.add(Shape::ellipse_filled(area.center(), half, look.navigation));
        painter.text(area.center(), Align2::CENTER_CENTER, initials, look.bold(24.0), look.on_dark);
    }
    painter.add(Shape::ellipse_stroke(area.center(), half, Stroke::new(3.0, gold)));
}
