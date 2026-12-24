//! Settings for the internet, how loud it is, and how bright.

use crate::{
    app::App,
    around::STEP,
    layout::{self, Kind, Tile},
    widgets::{self, Icon, Style},
};
use companion_core::intent::Sound;
use eframe::egui::{Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};

/// How full something is, as a bar that also says it in words.
fn level(ui: &mut Ui, look: &crate::theme::Look, name: &str, percent: u8) {
    let (rect, response) = ui.allocate_exact_size(vec2((ui.available_width() - 8.0).min(420.0), 26.0), Sense::empty());
    response.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, format!("{name}: {percent}%")));
    ui.painter().rect(rect, 8.0, look.background, Stroke::new(2.0, look.ink), StrokeKind::Inside);
    let full = Rect::from_min_size(rect.min, vec2(rect.width() * f32::from(percent) / 100.0, rect.height())).shrink(4.0);
    if percent > 3 {
        ui.painter().rect_filled(full, 5.0, look.accent);
    }
}

impl App {
    pub fn around_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let now = self.around.now.clone();
        let (mut sound, mut bright) = (None, None);
        layout::beside(ui, &look, 330.0, 2, |ui, index| {
            widgets::panel(ui, &look, |ui| {
                if index == 0 {
                    widgets::ink(ui, &look, "Sound", 24.0, true);
                    let Some((loud, off)) = now.as_ref().and_then(|now| now.volume) else {
                        return widgets::ink(ui, &look, "I can't find any speakers or headphones.", 20.0, false);
                    };
                    widgets::ink(ui, &look, &if off { "The sound is off".to_owned() } else { format!("{loud}% loud") }, 20.0, false);
                    level(ui, &look, "Sound", if off { 0 } else { loud });
                    ui.horizontal_wrapped(|ui| {
                        for (name, change) in [("Quieter", Sound::Quieter), ("Louder", Sound::Louder), if off { ("Turn the sound on", Sound::On) } else { ("Turn the sound off", Sound::Off) }] {
                            if widgets::small(ui, &look, name, look.navigation, look.on_dark).clicked() {
                                sound = Some(change);
                            }
                        }
                    });
                } else {
                    widgets::ink(ui, &look, "Screen", 24.0, true);
                    let Some(percent) = now.as_ref().and_then(|now| now.brightness) else {
                        return widgets::ink(ui, &look, "This screen is made brighter with its own buttons, usually along its edge.", 20.0, false);
                    };
                    widgets::ink(ui, &look, &format!("{percent}% bright"), 20.0, false);
                    level(ui, &look, "Brightness", percent);
                    ui.horizontal_wrapped(|ui| {
                        for (name, to) in [("Darker", percent.saturating_sub(STEP).max(STEP)), ("Brighter", percent.saturating_add(STEP).min(100))] {
                            if widgets::small(ui, &look, name, look.navigation, look.on_dark).clicked() {
                                bright = Some(to);
                            }
                        }
                    });
                }
            });
        });
        if let Some(sound) = sound {
            self.change_sound(sound);
        }
        if let Some(bright) = bright {
            self.set_bright(bright);
        }

        let online = now.map(|now| now.online).unwrap_or_default();
        let state = match &online {
            online if online.cable && online.works => "The internet is working, through a cable.".to_owned(),
            online if online.works => online.wifi.as_ref().map_or_else(|| "The internet is working.".to_owned(), |name| format!("The internet is working, through “{name}”.")),
            online if online.wifi.is_some() || online.cable => "This computer is connected, but the internet does not answer. Try turning the box off, waiting a minute, and turning it on again.".to_owned(),
            online if online.has_wifi && !online.wifi_on => "The Wi-Fi is switched off.".to_owned(),
            online if online.has_wifi => "This computer is not connected. Choose your network below.".to_owned(),
            _ => "I can't tell how this computer is connected.".to_owned(),
        };
        ui.horizontal_wrapped(|ui| {
            widgets::subheading(ui, &look, "Internet");
            ui.add_space(12.0);
            if online.has_wifi && online.wifi_on {
                let looking = self.around.is_looking();
                if widgets::small(ui, &look, if looking { "Looking…" } else { "Look for networks" }, look.accent, look.on_accent).clicked() && !looking {
                    self.look_for_networks(&ctx);
                }
            } else if online.has_wifi && widgets::small(ui, &look, "Switch the Wi-Fi on", look.accent, look.on_accent).clicked() {
                match companion_platform::switch_wifi(true) {
                    Ok(()) => {
                        self.around.ask_again();
                        self.say("The Wi-Fi is on. Give it a moment, then press Look for networks.");
                    }
                    Err(why) => self.say(why),
                }
            }
        });
        widgets::words(ui, &look, &state);
        if self.around.found.is_empty() {
            return;
        }
        let count = self.around.found.len();
        let columns = layout::columns(ui.available_width(), 270.0 * look.scale, ui.spacing().item_spacing.x, count, 4);
        let shown = columns * layout::rows_that_fit(ui, 82.0 * look.scale, 1, 60.0);
        let pages = count.div_ceil(shown);
        self.list_page = self.list_page.min(pages - 1);
        let start = self.list_page * shown;
        let list = &self.around.found[start..(start + shown).min(count)];
        let abouts: Vec<String> = list
            .iter()
            .map(|network| {
                let strength = match network.strength {
                    70.. => "Strong",
                    40.. => "Good",
                    _ => "Weak",
                };
                let more = if network.needs_helper {
                    "for an office or college"
                } else if network.known {
                    "used before"
                } else if network.needs_password {
                    "needs a password"
                } else {
                    "open to everybody"
                };
                format!("{strength}, {more}")
            })
            .collect();
        let tiles: Vec<Tile> = list.iter().zip(&abouts).map(|(network, about)| Tile { icon: Some(if network.needs_password { Icon::Lock } else { Icon::Wireless }), title: &network.name, about, kind: if network.here { Kind::Now("Connected") } else { Kind::Action("Join") } }).collect();
        if let Some(index) = layout::tiles(ui, &look, 270.0, 4, &tiles) {
            let network = self.around.found[start + index].clone();
            if network.here {
                self.say(format!("You are already using “{}”.", network.name));
            } else {
                self.choose_network(network, &ctx);
            }
        }
        layout::page_turner(ui, &look, &mut self.list_page, pages);
    }

    pub fn join_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        if self.around.joining.is_none() {
            return widgets::words(ui, &look, "Choose a network first.");
        }
        widgets::words(ui, &look, "The password is usually on a sticker on the box, and may be called the key.");
        let width = ui.available_width() - 4.0;
        let typed = widgets::secret(ui, &look, "Its password", &mut self.around.password, width);
        let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(eframe::egui::Key::Enter));
        if let Some(trouble) = &self.around.trouble {
            widgets::subheading(ui, &look, trouble);
        }
        if self.around.is_trying() {
            widgets::words(ui, &look, "Joining…");
        } else if (widgets::button(ui, &look, None, "Join", Style::Main).clicked() || enter) && !self.around.password.is_empty() {
            self.try_network(&ctx);
        }
    }
}
