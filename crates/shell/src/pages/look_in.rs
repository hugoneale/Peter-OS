//! Which folders are looked in for the user's own files, how that went, and
//! choosing others. It is where to go when something is missing.

use crate::{
    app::App,
    layout::{self, Kind, Tile},
    sheets::Sheet,
    widgets::{self, Icon, Style},
};
use companion_core::finder::{Place, State};
use companion_platform as platform;
use eframe::egui::Ui;
use std::path::{Path, PathBuf};

/// What a folder is called, for somebody who does not think in paths.
fn called(path: &Path) -> String {
    path.file_name().map_or_else(|| format!("The disk {}", path.display()), |name| name.to_string_lossy().into_owned())
}

/// Where it is, so that two called Documents can be told apart.
fn inside_of(path: &Path) -> String {
    path.parent().map_or_else(String::new, |above| format!("In {}", above.display()))
}

fn how_it_went(place: &Place) -> String {
    let mut said = match place.state {
        State::Missing => "It is not there just now".to_owned(),
        State::Refused => format!("{} will not let me look in it", if cfg!(windows) { "Windows" } else { "The computer" }),
        State::Fine if place.count == 0 => "Nothing of yours is in it".to_owned(),
        State::Fine => crate::devices::files(place.count, "file", "files"),
    };
    if place.full {
        said += ", and more than I can list";
    }
    if place.refused > 0 {
        said += &format!(". {} inside it would not open", crate::devices::files(place.refused, "folder", "folders"));
    }
    said
}

/// The folders inside one, in order. Hidden ones and links are left out.
fn folders_in(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut all: Vec<PathBuf> = entries.filter(|entry| !entry.file_name().to_string_lossy().starts_with(['.', '$']) && entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).collect();
    all.sort_by_key(|path| called(path).to_lowercase());
    all
}

impl App {
    pub fn look_in_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let looking = self.is_looking_for_files();
        widgets::words(ui, &look, if looking { "I am looking through these now. The numbers may still go up." } else { "I look in all of these, and in every folder inside them. Press one to switch it off or on." });
        let shown: Vec<(PathBuf, String, bool)> = self.lookout.places.iter().map(|place| (place.path.clone(), format!("{}. {}", how_it_went(place), inside_of(&place.path)), true))
            .chain(self.settings.not_in.iter().map(|path| (path.clone(), format!("I leave this one alone. {}", inside_of(path)), false))).collect();
        let names: Vec<String> = shown.iter().map(|(path, _, _)| called(path)).collect();
        let tiles: Vec<Tile> = shown.iter().zip(&names).map(|((_, about, on), name)| Tile { icon: Some(Icon::Folder), title: name, about, kind: Kind::Switch(*on) }).collect();
        if let Some(at) = layout::tiles(ui, &look, 280.0, 3, &tiles) {
            let (path, _, on) = &shown[at];
            if *on {
                self.settings.look_in.retain(|one| one != path);
                self.settings.not_in.push(path.clone());
            } else {
                self.settings.not_in.retain(|one| one != path);
                // One that the user chose is not among the usual ones.
                self.settings.look_in.push(path.clone());
            }
            self.places_changed(ui);
        }
        if !self.lookout.others.is_empty() {
            let who = self.lookout.others.join(" and ");
            widgets::words(ui, &look, &format!("There are also files belonging to {who} on this computer. Windows keeps those private to them. To see them here, they can sign in and put them in the Public folders."));
        }
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, Some(Icon::Folder), "Look somewhere else too", Style::Main).clicked() {
                self.show_folders_in(None);
                self.open_sheet(Sheet::PickFolder);
            }
            if !looking && widgets::button(ui, &look, None, "Look through them all again", Style::Outline).clicked() {
                self.look_everywhere();
            }
        });
    }

    fn places_changed(&mut self, ui: &Ui) {
        self.settings_changed(&ui.ctx().clone());
        self.look_everywhere();
    }

    fn show_folders_in(&mut self, folder: Option<PathBuf>) {
        self.lookout.inside = Some(folder.as_deref().map_or_else(platform::beginnings, folders_in));
        self.lookout.picking = folder;
    }

    pub fn pick_folder_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let here = self.lookout.picking.clone();
        if let Some(folder) = &here {
            widgets::words(ui, &look, &format!("This is {}.", folder.display()));
            let mut up = false;
            ui.horizontal_wrapped(|ui| {
                if widgets::button(ui, &look, Some(Icon::Folder), "Look in this folder", Style::Main).clicked() {
                    self.settings.not_in.retain(|one| one != folder);
                    if !self.settings.look_in.contains(folder) {
                        self.settings.look_in.push(folder.clone());
                    }
                    self.places_changed(ui);
                    self.say(format!("I am looking through “{}” now.", called(folder)));
                    self.sheets.pop();
                }
                up = widgets::button(ui, &look, None, "Up one folder", Style::Outline).clicked();
            });
            if up {
                let top = platform::beginnings().contains(folder);
                self.show_folders_in(folder.parent().filter(|_| !top).map(Path::to_owned));
            }
        } else {
            widgets::words(ui, &look, "Open the one that your files are in.");
        }
        let inside = self.lookout.inside.clone().unwrap_or_default();
        if inside.is_empty() {
            widgets::words(ui, &look, "There are no more folders inside this one.");
        }
        let names: Vec<String> = inside.iter().map(|path| if here.is_none() && platform::beginnings().first() == Some(path) { "Your own folder".to_owned() } else { called(path) }).collect();
        let tiles: Vec<Tile> = names.iter().map(|name| Tile { icon: Some(Icon::Folder), title: name, about: "", kind: Kind::Open }).collect();
        if let Some(at) = layout::tiles(ui, &look, 220.0, 4, &tiles) {
            self.show_folders_in(Some(inside[at].clone()));
        }
    }
}
