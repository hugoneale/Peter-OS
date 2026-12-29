#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Companion Desktop.
//!
//! The program runs as two processes. The first one, started by Windows, only
//! watches. It opens the second one, which draws the screen, and makes sure the
//! user always ends up at a working desktop if that one closes or fails. It also
//! changes to new versions (`keeper`).

mod aloud;
mod app;
mod around;
mod assistant;
mod calendar;
mod chat;
mod context;
mod devices;
mod email;
mod finish;
mod find;
mod games;
mod guard;
mod guides;
mod installer;
mod layout;
mod helps;
mod keeper;
mod links;
mod lookout;
mod map;
mod map_paper;
mod needs;
mod office;
mod pages;
mod people;
mod player;
mod paper;
mod parts;
mod reader;
mod recall;
mod report;
mod sheets;
mod suggest;
mod theme;
mod tree;
mod turns;
mod typing;
mod update;
mod watch;
mod weather;
mod web;
mod widgets;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod helps_tests;

use app::App;
use companion_core::{log, supervise::Graphics};
use companion_platform as platform;
use eframe::egui::{IconData, ViewportBuilder};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if parts::was_part(&args) {
        return ExitCode::SUCCESS;
    }
    let has = |name: &str| args.iter().any(|arg| arg == name);
    if has(installer::SCREEN) {
        return installer::screen(graphics(has("--alternative-graphics")), has(installer::REMOVE));
    }
    if has("--uninstall") {
        return match (platform::CAN_SET_UP, has("--quiet")) {
            (true, true) => installer::remove_quietly(),
            (true, false) => installer::run(true),
            (false, _) => uninstall(),
        };
    }
    // For a helper who needs to stop Companion opening by itself.
    if has("--stop-starting") {
        let done = platform::set_starts_with_computer(false, false);
        if has("--say") {
            let words = match &done {
                Ok(()) => "Companion no longer opens by itself. This computer starts with normal Windows from now on.\n\nTo change it back, open Companion, then Settings, then Starting up.",
                Err(why) => why,
            };
            platform::show_message("Companion Desktop", words);
        }
        return if done.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    // For a helper setting up many computers: the same choice as in Settings,
    // under Starting up. It changes only the account that it is run in.
    if has("--start-instead") {
        return match platform::set_starts_with_computer(true, true) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    // For a helper: whether this computer can reach the email companies. It
    // signs in to nothing and sends nothing.
    if has("--check-email") {
        for (company, server, answers) in companion_mail::reachable() {
            println!("{} {company:<14} {server}", if answers { "answers  " } else { "NO ANSWER" });
        }
        return ExitCode::SUCCESS;
    }
    if has("--check-map") {
        for (service, answer) in companion_feeds::maps::reachable() {
            match answer {
                Ok(found) => println!("answers   {service:<20} {found}"),
                Err(why) => println!("NO ANSWER {service:<20} {why}"),
            }
        }
        return ExitCode::SUCCESS;
    }
    if has("--check-watch") {
        for (question, answer) in companion_feeds::watch::reachable() {
            match answer {
                Ok(found) => println!("answers   {question:<20} {found}"),
                Err(why) => println!("NO ANSWER {question:<20} {why}"),
            }
        }
        return ExitCode::SUCCESS;
    }
    // For a helper, when Companion will not open: the same report as in Help.
    if has("--save-report") {
        return match report::save_without_screen() {
            Some(path) => {
                platform::show_message("Companion Desktop", &format!("The report is saved here:\n\n{}", path.display()));
                ExitCode::SUCCESS
            }
            None => ExitCode::FAILURE,
        };
    }
    if has("--screen") {
        return screen(graphics(has("--alternative-graphics")), has("--window"), has("--trial"));
    }
    if platform::CAN_SET_UP && (has("--setup") || std::env::current_exe().is_ok_and(|program| installer::is_named_so(&program))) {
        return if has("--quiet") { installer::install_quietly(has("--with-computer")) } else { installer::run(false) };
    }
    if has(platform::AS_SHELL) {
        return guard::guard();
    }
    keeper::watch(has("--window"), has(platform::GUARDED))
}

fn graphics(alternative: bool) -> Graphics {
    if alternative { Graphics::Alternative } else { Graphics::OpenGl }
}

/// The sign on the taskbar and in the corner of the window.
fn window_icon() -> IconData {
    let Ok(icon) = image::load_from_memory(include_bytes!("../../../assets/icon.png")) else { return IconData::default() };
    let icon = icon.into_rgba8();
    let (width, height) = icon.dimensions();
    IconData { rgba: icon.into_raw(), width, height }
}

fn show_windows() -> ExitCode {
    match platform::show_windows_desktop() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            platform::show_message("Companion Desktop", &why);
            ExitCode::FAILURE
        }
    }
}

fn uninstall() -> ExitCode {
    match platform::uninstall() {
        Ok(()) => {
            platform::show_message("Companion Desktop", "Companion Desktop has been removed. Your letters and records are still on this computer.");
            ExitCode::SUCCESS
        }
        Err(why) => {
            platform::show_message("Companion Desktop", &why);
            ExitCode::FAILURE
        }
    }
}

fn screen(graphics: Graphics, in_window: bool, trial: bool) -> ExitCode {
    log::start(&report::folder(), if trial { "trial" } else { "screen" });
    log::note(if graphics == Graphics::OpenGl { "drawing with OpenGL" } else { "drawing with the other graphics" });
    let mut viewport = ViewportBuilder::default()
        .with_title("Companion Desktop")
        .with_app_id("CompanionDesktop")
        .with_icon(window_icon())
        .with_active(true);
    // Windows would shrink the full screen to this size if both were asked for.
    viewport = if in_window {
        viewport.with_inner_size([1280.0, 760.0])
    } else {
        viewport.with_fullscreen(true).with_decorations(false)
    };
    let options = eframe::NativeOptions {
        viewport,
        renderer: match graphics {
            Graphics::OpenGl => eframe::Renderer::Glow,
            Graphics::Alternative => eframe::Renderer::Wgpu,
        },
        ..Default::default()
    };
    let result = eframe::run_native(
        "Companion Desktop",
        options,
        Box::new(|cc| {
            let mut app = App::new(&cc.egui_ctx, &platform::data_dir(), platform::folders(), true);
            app.updates.trial = trial;
            app.listen_to_computer(&cc.egui_ctx);
            report::watch_the_screen();
            update::watch_the_place(&platform::data_dir());
            // A version on trial is not put in place until it has worked.
            if app.settings.setup_done && !trial {
                std::thread::spawn(move || {
                    // Only an installed copy can take new versions. In a window it is being tested.
                    if platform::CAN_UPDATE && platform::installed().is_none() && !in_window {
                        let _ = platform::install();
                    }
                    platform::update_installed_copy();
                });
            }
            Ok(Box::new(app))
        }),
    );
    match result {
        Ok(()) if update::is_leaving() => ExitCode::from(companion_update::EXIT_TO_UPDATE as u8),
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::fault("opening the screen", &error);
            ExitCode::FAILURE
        }
    }
}
