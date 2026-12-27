use crate::{
    app::App,
    devices::{Entry, Screen, about, files},
    layout::{self, Kind as Act, Tile},
    widgets::{self, Icon, Style},
};
use companion_core::{files::{Item, Kind}, player::clock};
use companion_platform::{self as platform, Device, DeviceKind, DiscMusic, FilmDisc, JoinStep, portable};
use eframe::egui::{Context, ProgressBar, Ui};

pub fn icon(kind: DeviceKind) -> Icon {
    match kind {
        DeviceKind::Stick => Icon::Stick,
        DeviceKind::Drive => Icon::Drive,
        DeviceKind::Card => Icon::Card,
        DeviceKind::Camera => Icon::Camera,
        DeviceKind::Phone => Icon::Phone,
        DeviceKind::Disc | DeviceKind::MusicDisc => Icon::Disc,
        DeviceKind::Headphones => Icon::Headphones,
        DeviceKind::Keyboard => Icon::Keyboard,
        DeviceKind::Mouse => Icon::Mouse,
        DeviceKind::Other => Icon::Wireless,
    }
}

pub fn kind_icon(kind: Option<Kind>) -> Icon {
    match kind {
        None => Icon::Folder,
        Some(Kind::Document) => Icon::Document,
        Some(Kind::Spreadsheet) => Icon::Grid,
        Some(Kind::Presentation) => Icon::Slides,
        Some(Kind::Photo) => Icon::Photo,
        Some(Kind::Film) => Icon::Film,
        Some(Kind::Music) => Icon::Music,
    }
}

const MOST_ROWS: usize = 60;

impl App {
    /// What is being copied, on any screen that can start a copy.
    pub fn copy_panel(&mut self, ui: &mut Ui) {
        let look = self.look;
        let backing = self.devices.backing.as_ref().map(|progress| progress.files.load(std::sync::atomic::Ordering::Relaxed));
        let copying = self.copy_progress();
        if copying.is_none() && backing.is_none() && self.devices.busy.is_none() {
            return;
        }
        let mut stop = false;
        widgets::panel(ui, &look, |ui| {
            if let Some((text, part)) = &copying {
                widgets::ink(ui, &look, text, 20.0, true);
                ui.add(ProgressBar::new(*part).desired_height(18.0).fill(look.accent));
                stop = widgets::button(ui, &look, None, "Stop copying", Style::Outline).clicked();
            } else if let Some(count) = backing {
                widgets::ink(ui, &look, &format!("Making a backup: {count} files checked"), 20.0, true);
            } else if let Some(busy) = &self.devices.busy {
                widgets::ink(ui, &look, busy, 20.0, true);
            }
        });
        if stop {
            self.stop_copying();
        }
    }

    /// The large tiles at the top of My Files.
    pub fn device_tiles(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let found: Vec<Device> = self.devices.storage().cloned().collect();
        let abouts: Vec<_> = found.iter().map(about).collect();
        let tiles: Vec<_> = found.iter().zip(&abouts).map(|(device, about)| Tile { icon: Some(icon(device.kind)), title: &device.name, about, kind: Act::Open }).collect();
        if let Some(index) = layout::tiles(ui, &look, 250.0, 4, &tiles) {
            self.open_device(&found[index], &ctx);
        }
    }

    pub fn devices_page(&mut self, ui: &mut Ui) {
        match self.devices.screen {
            Screen::Browse if self.devices.browse.is_some() => self.browse_page(ui),
            _ => self.device_list(ui),
        }
    }

    fn device_list(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        if widgets::heading_with_back(ui, &look, "Connected devices", 34.0, "Back to My Files") {
            self.stop_looking(&ctx);
            self.devices.screen = Screen::Files;
        }
        self.copy_panel(ui);
        self.join_step(ui);
        let list = self.devices.list.clone();
        let (here, near): (Vec<_>, Vec<_>) = list.iter().partition(|device| device.known);
        if here.is_empty() {
            widgets::words(ui, &look, "Nothing is connected. Plug something in and it will appear here by itself.");
        }
        for device in here {
            self.device_panel(ui, device, &ctx);
        }
        widgets::subheading(ui, &look, "Connect something new");
        widgets::words(ui, &look, "Anything with a lead can just be plugged in. For headphones, keyboards and mice without a lead, press the button below.");
        if self.devices.looking.is_none() {
            if widgets::button(ui, &look, Some(Icon::Wireless), "Look for wireless devices", Style::Main).clicked() {
                self.look_for_wireless(&ctx);
            }
            return;
        }
        widgets::panel(ui, &look, |ui| {
            for step in ["1.  Switch the device on, and keep it close to the computer.", "2.  Hold its pairing button until a light flashes. It often has this sign: Bluetooth.", "3.  Press its name below when it appears."] {
                widgets::ink(ui, &look, step, 20.0, false);
            }
        });
        if near.is_empty() {
            widgets::words(ui, &look, "Still looking…");
        }
        for device in near {
            if widgets::row_card(ui, &look, icon(device.kind), &device.name, device.kind.name(), "Connect").clicked() {
                self.join_wireless(device, &ctx);
            }
        }
        if widgets::button(ui, &look, None, "Stop looking", Style::Outline).clicked() {
            self.stop_looking(&ctx);
        }
    }

    fn device_panel(&mut self, ui: &mut Ui, device: &Device, ctx: &Context) {
        let look = self.look;
        let help = eframe::egui::Id::unique(("device help", &device.id));
        let mut open_help = ui.data(|data| data.get_temp::<bool>(help)).unwrap_or(false);
        let mut state = about(device);
        if device.wireless {
            state = format!("{}, {}", device.kind.name(), if device.connected { "in use" } else { "not in use" });
        }
        if let Some(battery) = device.battery {
            state += &format!(", battery {battery}%");
        }
        widgets::panel(ui, &look, |ui| {
            widgets::titled(ui, &look, icon(device.kind), &device.name, &state);
            if let Some(trouble) = &device.trouble {
                widgets::ink(ui, &look, trouble, 18.0, false);
            }
            ui.horizontal_wrapped(|ui| {
                if device.kind.is_storage() {
                    if device.trouble.is_none() && widgets::named_button(ui, &look, "Open", &format!("Open {}", device.name), Style::Main).clicked() {
                        self.open_device(device, ctx);
                    }
                    if widgets::named_button(ui, &look, "Safe to remove", &format!("Make {} safe to remove", device.name), Style::Outline).clicked() {
                        self.remove_device(device, ctx);
                    }
                } else if device.wireless && device.connected {
                    if widgets::named_button(ui, &look, "Disconnect", &format!("Disconnect {}", device.name), Style::Outline).clicked() {
                        self.leave_wireless(device, ctx);
                    }
                } else if device.wireless && widgets::named_button(ui, &look, "Connect", &format!("Connect {}", device.name), Style::Main).clicked() {
                    self.join_wireless(device, ctx);
                }
                if widgets::named_button(ui, &look, "Not working?", &format!("{} is not working", device.name), Style::Outline).clicked() {
                    open_help = !open_help;
                }
            });
            if open_help {
                for step in trouble_steps(device) {
                    widgets::ink(ui, &look, &format!("•  {step}"), 19.0, false);
                }
            }
        });
        ui.data_mut(|data| data.insert_temp(help, open_help));
    }

    fn join_step(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some((step, reply)) = &self.devices.step else { return };
        let mut answer = None;
        widgets::panel(ui, &look, |ui| match step {
            JoinStep::TypeCode(code) => {
                widgets::ink(ui, &look, "Type this on the new keyboard, then press Enter on it:", 20.0, false);
                widgets::ink(ui, &look, code, 44.0, true);
            }
            JoinStep::SameCode(code) => {
                widgets::ink(ui, &look, "Is the other device showing this same number?", 20.0, false);
                widgets::ink(ui, &look, code, 44.0, true);
                ui.horizontal(|ui| {
                    if widgets::button(ui, &look, None, "Yes, it is the same", Style::Main).clicked() {
                        answer = Some(true);
                    }
                    if widgets::button(ui, &look, None, "No", Style::Outline).clicked() {
                        answer = Some(false);
                    }
                });
            }
        });
        if let Some(answer) = answer {
            let _ = reply.send(answer);
            self.devices.step = None;
        }
    }

    fn browse_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(browse) = &self.devices.browse else { return };
        let (device, root, folder, entries) = (browse.device.clone(), browse.root.clone(), browse.folder.clone(), browse.entries.clone());
        let mut go_to = None;
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Back to My Files", Style::Outline).clicked() {
                self.devices.browse = None;
                self.devices.screen = Screen::Files;
            }
            if widgets::button(ui, &look, None, "Safe to remove", Style::Plain).clicked() {
                self.remove_device(&device, &ctx);
            }
        });
        widgets::heading(ui, &look, &device.name);
        self.copy_panel(ui);
        let mut parts = companion_core::albums::place(&root, &folder);
        parts[0].0.clone_from(&device.name);
        if let Some(path) = widgets::place(ui, &look, &parts) {
            go_to = Some(path);
        }
        if device.kind == DeviceKind::MusicDisc && folder == root {
            let Some(music) = self.devices.browse.as_ref().and_then(|browse| browse.music.clone()) else {
                return widgets::words(ui, &look, "Finding the songs…");
            };
            self.disc_songs(ui, &music);
            // Some have photographs or a film as well.
            if entries.as_ref().is_none_or(Vec::is_empty) || music.songs.is_empty() {
                return;
            }
        }
        if device.kind == DeviceKind::Disc && folder == root {
            match self.devices.browse.as_ref().and_then(|browse| browse.films.clone()) {
                None => return widgets::words(ui, &look, "Reading it…"),
                Some(Some((_, Some(films)))) => return self.disc_films(ui, &films),
                Some(Some((kind, None))) => return self.film_disc(ui, kind),
                Some(None) => {}
            }
        }
        let Some(entries) = entries else {
            return widgets::words(ui, &look, "Reading it…");
        };
        let camera = matches!(device.kind, DeviceKind::Camera | DeviceKind::Phone | DeviceKind::Card);
        let photos = entries.iter().any(|entry| entry.kind == Some(Kind::Photo));
        ui.horizontal_wrapped(|ui| {
            if (camera || photos) && widgets::button(ui, &look, Some(Icon::Photo), "Copy new photographs to my Pictures", Style::Main).clicked() {
                self.copy_new_photos(&ctx);
            }
            if !device.read_only && !matches!(device.kind, DeviceKind::Camera | DeviceKind::Phone) && widgets::button(ui, &look, None, "Put files on it", Style::Plain).clicked() {
                self.devices.sending = Some(Device { place: Some(folder.clone()), ..device.clone() });
                self.devices.screen = Screen::Files;
                self.say(format!("Press Copy beside each file you would like on “{}”.", device.name));
            }
        });
        if entries.is_empty() {
            widgets::words(ui, &look, "There are no documents, photographs, films or music in this folder.");
        }
        // Names such as IMG_0042 help nobody, so a camera's pictures are shown.
        let (pictures, entries): (Vec<_>, Vec<_>) = entries.into_iter().partition(|entry| portable::holds(&entry.path) && matches!(entry.kind, Some(Kind::Photo | Kind::Film)));
        if !entries.is_empty() {
            widgets::panel(ui, &look, |ui| {
                for entry in entries.iter().take(MOST_ROWS) {
                    let Some(kind) = entry.kind else {
                        if widgets::row(ui, &look, Icon::Folder, &entry.name, "Folder", "Open").clicked() {
                            go_to = Some(entry.path.clone());
                        }
                        continue;
                    };
                    ui.horizontal(|ui| {
                        let width = ui.available_width() - 100.0 * look.scale;
                        ui.scope(|ui| {
                            ui.set_max_width(width);
                            if widgets::row(ui, &look, kind_icon(Some(kind)), &entry.name, kind.name(), "Open").clicked() {
                                self.open_from_device(&entry.path, &ctx);
                            }
                        });
                        let copy = widgets::small(ui, &look, "Copy", look.navigation, look.on_dark);
                        ui.ctx().accesskit_node_builder(copy.id, |node| node.set_label(format!("Copy {} to this computer", entry.name)));
                        if copy.clicked() {
                            self.copy_here(entry.path.clone(), kind, &ctx);
                        }
                    });
                }
            });
        }
        if entries.len() > MOST_ROWS {
            widgets::words(ui, &look, &format!("There are {} more. Copy them to this computer to see them all.", entries.len() - MOST_ROWS));
        }
        self.camera_pictures(ui, &pictures);
        if let Some(path) = go_to {
            self.show_folder(path, &ctx);
        }
    }

    /// The films on a disc that is not locked, such as one made at home.
    fn disc_films(&mut self, ui: &mut Ui, films: &DiscMusic) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let mut chosen = None;
        if let [film] = films.songs.as_slice() {
            widgets::words(ui, &look, &format!("There is one film on this disc. It lasts {}.", companion_core::player::said(film.seconds.into())));
            if widgets::button(ui, &look, Some(Icon::Film), "Play the film", Style::Main).clicked() {
                chosen = Some(0);
            }
        } else {
            widgets::words(ui, &look, &format!("There are {} films on this disc. Press the one you would like to see.", films.songs.len()));
            widgets::panel(ui, &look, |ui| {
                for (index, film) in films.songs.iter().enumerate() {
                    if widgets::row(ui, &look, Icon::Film, &film.title, &companion_core::player::said(film.seconds.into()), "Play").clicked() {
                        chosen = Some(index);
                    }
                }
            });
        }
        if let Some(place) = chosen {
            self.play_disc_film(place, &ctx);
        }
    }

    /// Small pictures of what is on a camera, with a button to copy each one.
    fn camera_pictures(&mut self, ui: &mut Ui, pictures: &[Entry]) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(mut page) = self.devices.browse.as_ref().map(|browse| browse.page) else { return };
        if pictures.is_empty() {
            return;
        }
        self.photos.receive(&ctx);
        let below = 44.0 + ui.spacing().item_spacing.y;
        let (columns, rows, size) = layout::pictures(ui, &look, pictures.len(), below);
        let many = columns * rows;
        let pages = pictures.len().div_ceil(many);
        page = page.min(pages - 1);
        widgets::words(ui, &look, "Newest first. Press one to see it larger.");
        for row in pictures.iter().skip(page * many).take(many).collect::<Vec<_>>().chunks(columns) {
            ui.horizontal(|ui| {
                for entry in row {
                    let kind = entry.kind.unwrap_or(Kind::Photo);
                    let changed = entry.changed.map(chrono::DateTime::from).unwrap_or_default();
                    let name = entry.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    let mut says = format!("{} {name}", kind.name());
                    if entry.changed.is_some() {
                        says += &changed.format(", %-d %B %Y").to_string();
                    }
                    let item = Item { path: entry.path.clone(), name: if kind == Kind::Film { format!("Film {name}") } else { name }, folder: String::new(), kind, changed, taken: changed, online_only: false };
                    ui.vertical(|ui| {
                        ui.set_width(size.x);
                        if self.thumbnail(ui, &item, &says, size, None).clicked() {
                            self.open_from_device(&entry.path, &ctx);
                        }
                        let copy = widgets::small(ui, &look, if kind == Kind::Film { "Copy this film" } else { "Copy" }, look.navigation, look.on_dark);
                        ui.ctx().accesskit_node_builder(copy.id, |node| node.set_label(format!("Copy {} to this computer", entry.name)));
                        if copy.clicked() {
                            self.copy_here(entry.path.clone(), kind, &ctx);
                        }
                    });
                }
            });
        }
        layout::page_turner(ui, &look, &mut page, pages);
        if let Some(browse) = &mut self.devices.browse {
            browse.page = page;
        }
    }

    fn film_disc(&mut self, ui: &mut Ui, kind: FilmDisc) {
        let look = self.look;
        if !platform::has_vlc() {
            widgets::words(ui, &look, "This film disc is locked, or I can't read it. Most discs from a shop are locked. To play it, this computer needs VLC, a free program. A helper can get it from videolan.org, and should open it once to answer its first question. After that, a button to play the film shows here.");
            return;
        }
        if widgets::button(ui, &look, Some(Icon::Film), "Play the film", Style::Main).clicked() {
            self.play_film_disc();
        }
        widgets::words(ui, &look, "The film fills the screen. If it begins with a list, press Play in the list with the mouse. To stop it and come back, press the Home button on the screen.");
        if kind == FilmDisc::BluRay {
            widgets::words(ui, &look, "This is a Blu-ray disc. Shop-bought ones are locked very tightly, and most will not play on a computer.");
        }
    }

    fn disc_songs(&mut self, ui: &mut Ui, music: &DiscMusic) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        if music.songs.is_empty() {
            return widgets::words(ui, &look, "I could not read the songs on this disc. Take it out, wipe it from the middle outwards with a soft cloth, and put it in again.");
        }
        let seconds: u32 = music.songs.iter().map(|song| song.seconds).sum();
        let title = [music.title.as_str(), music.by.as_str()].into_iter().filter(|name| !name.is_empty()).collect::<Vec<_>>().join(", by ");
        if !title.is_empty() {
            widgets::subheading(ui, &look, &title);
        }
        widgets::words(ui, &look, &format!("{}, {} altogether.", files(music.songs.len(), "song", "songs"), companion_core::player::said(seconds.into())));
        let mut chosen = None;
        if widgets::button(ui, &look, Some(Icon::Music), "Play the whole disc", Style::Main).clicked() {
            chosen = Some(0);
        }
        widgets::panel(ui, &look, |ui| {
            for (index, song) in music.songs.iter().enumerate() {
                let length = clock(song.seconds.into());
                let about = if song.by.is_empty() || song.by == music.by { length } else { format!("{}, {length}", song.by) };
                if widgets::row(ui, &look, Icon::Music, &song.title, &about, "Play").clicked() {
                    chosen = Some(index);
                }
            }
        });
        if let Some(place) = chosen {
            self.play_disc_song(place, &ctx);
        }
    }

    // ---- Backups, in Settings ---------------------------------------------

    pub fn backup_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        self.copy_panel(ui);
        let plan = self.devices.plan.clone();
        if plan.drive.is_empty() {
            widgets::words(ui, &look, "A backup is a second copy, kept on a drive that you can put away. If this computer breaks or is lost, you still have the copy.");
            let drives: Vec<Device> = self.devices.storage().filter(|d| matches!(d.kind, DeviceKind::Stick | DeviceKind::Drive | DeviceKind::Card) && !d.read_only && d.trouble.is_none()).cloned().collect();
            widgets::subheading(ui, &look, if drives.is_empty() { "Plug in a drive or a USB stick to begin" } else { "Which drive shall I use?" });
            for device in drives {
                if widgets::row_card(ui, &look, icon(device.kind), &device.name, &about(&device), "Use this").clicked() {
                    self.choose_backup_drive(&device, &ctx);
                }
            }
            self.what_is_backed_up(ui);
            return;
        }
        let drive = self.devices.backup_drive().cloned();
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, &format!("Backups go to “{}”", plan.drive_name), 24.0, true);
            let last = match plan.last {
                None => "There is no finished backup yet.".to_owned(),
                Some(day) => format!("The last one was on {}.", day.format("%A, %-d %B %Y")),
            };
            widgets::ink(ui, &look, &last, 20.0, false);
            if plan.incomplete {
                widgets::ink(ui, &look, "Some files could not be copied that time. I will try them again.", 20.0, false);
            }
            let now = if drive.is_some() { "It is plugged in. I back up once a day while it is." } else { "It is not plugged in. When it is, I will back up by myself." };
            widgets::ink(ui, &look, now, 20.0, false);
        });
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Back up now", Style::Main).clicked() {
                self.back_up(&ctx);
            }
            if widgets::button(ui, &look, None, "Use a different drive", Style::Outline).clicked() {
                self.stop_backups();
            }
        });
        self.what_is_backed_up(ui);
        widgets::subheading(ui, &look, "Bring something back");
        let Some(drive) = drive else {
            return widgets::words(ui, &look, &format!("Plug in “{}” first.", plan.drive_name));
        };
        let Some(missing) = self.devices.missing.clone() else {
            if widgets::button(ui, &look, None, "See what is missing here", Style::Plain).clicked() {
                self.look_in_backup(&drive, &ctx);
            }
            return;
        };
        widgets::panel(ui, &look, |ui| {
            if missing.files.is_empty() {
                widgets::ink(ui, &look, "Every document and photograph in the backup is still on this computer.", 20.0, false);
                return;
            }
            widgets::ink(ui, &look, &format!("{} in the backup but not here:", crate::devices::files(missing.files.len(), "file is", "files are")), 20.0, true);
            for (_, to) in missing.files.iter().take(12) {
                let folder = to.parent().and_then(|folder| folder.file_name()).unwrap_or_default().to_string_lossy();
                widgets::ink(ui, &look, &format!("•  {}, in {folder}", to.file_name().unwrap_or_default().to_string_lossy()), 18.0, false);
            }
            if missing.files.len() > 12 {
                widgets::ink(ui, &look, &format!("and {} more", missing.files.len() - 12), 18.0, false);
            }
        });
        ui.horizontal_wrapped(|ui| {
            if !missing.files.is_empty() && widgets::button(ui, &look, None, "Bring these back", Style::Main).clicked() {
                self.restore_files(&ctx);
            }
            if missing.has_records && widgets::button(ui, &look, Some(Icon::Lock), "Bring back my private records", Style::Outline).clicked() {
                self.dialog = Some(crate::app::Dialog::RestoreRecords);
            }
        });
    }

    fn what_is_backed_up(&self, ui: &mut Ui) {
        let look = self.look;
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "What is copied", 22.0, true);
            for line in [
                "Everything in Documents and Pictures, including your letters.",
                "Your money records and saved passwords, still locked.",
                "When a file changes, the older copy is kept as well.",
            ] {
                widgets::ink(ui, &look, &format!("•  {line}"), 20.0, false);
            }
            if !self.vault.has_pin() {
                widgets::ink(ui, &look, "You have no PIN, so anyone who finds the drive could open your private records. Choose one in Settings, under Privacy and PIN.", 20.0, true);
            }
        });
    }
}

fn trouble_steps(device: &Device) -> &'static [&'static str] {
    match device.kind {
        DeviceKind::Phone => &[
            "Unlock the phone and look at its screen.",
            "Android: pull down from the top, press the USB message, and choose File transfer.",
            "iPhone: press Trust, then type the phone's passcode.",
            "Try a different lead. Some leads only charge.",
        ],
        DeviceKind::Camera => &["Switch the camera on, and set it to look at pictures.", "Try a different lead.", "Or take out its memory card and put that in the computer."],
        DeviceKind::Disc | DeviceKind::MusicDisc => &[
            "Take the disc out and wipe it from the middle outwards with a soft cloth.",
            "Put it in with the printed side up.",
            "Film discs, such as DVDs, need a free program called VLC. Open the disc in My Files to see if it is here.",
        ],
        DeviceKind::Headphones | DeviceKind::Keyboard | DeviceKind::Mouse | DeviceKind::Other if device.wireless => {
            &["Check that it is charged and switched on.", "Bring it closer to the computer.", "Switch it off, count to ten, and switch it on again."]
        }
        _ => &["Unplug it, count to ten, and plug it in again.", "Try a different socket on the computer.", "Try it in another computer. If it fails there too, it may be broken."],
    }
}
