#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Companion Desktop.
//!
//! The program runs as two processes. The first one, started by Windows, only
//! watches. It opens the second one, which draws the screen, and makes sure the
//! user always ends up at a working desktop if that one closes or fails.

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
mod guides;
mod layout;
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
mod touch;
mod tree;
mod typing;
mod weather;
mod web;
mod widgets;

#[cfg(test)]
mod tests;

use app::App;
use companion_core::{
    log,
    supervise::{EXIT_TO_WINDOWS, Graphics, Next, Supervisor},
};
use companion_platform as platform;
use eframe::egui::{IconData, ViewportBuilder};
use std::{
    process::{Command, ExitCode},
    time::{Duration, Instant},
};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if parts::was_part(&args) {
        return ExitCode::SUCCESS;
    }
    let has = |name: &str| args.iter().any(|arg| arg == name);
    if has("--uninstall") {
        return uninstall();
    }
    // For a helper who needs to stop Companion opening by itself.
    if has("--stop-starting") {
        return match platform::set_starts_with_computer(false, false) {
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
        let graphics = if has("--alternative-graphics") { Graphics::Alternative } else { Graphics::OpenGl };
        return screen(graphics, has("--window"));
    }
    watch(has("--window"))
}

fn watch(in_window: bool) -> ExitCode {
    if platform::rescue_key_held() {
        return show_windows();
    }
    if !platform::only_copy_running() {
        platform::bring_to_front();
        return ExitCode::SUCCESS;
    }
    log::start(&report::folder(), "start");
    let mut supervisor = Supervisor::default();
    loop {
        let started = Instant::now();
        let mut command = Command::new(std::env::current_exe().unwrap_or_else(|_| "CompanionDesktop.exe".into()));
        command.arg("--screen").env(log::FOLDER, report::folder());
        if supervisor.graphics() == Graphics::Alternative {
            command.arg("--alternative-graphics");
        }
        if in_window {
            command.arg("--window");
        }
        platform::prepare_screen(&mut command);
        let ended = command.status();
        let code = ended.as_ref().ok().and_then(|status| status.code());
        if code != Some(EXIT_TO_WINDOWS) {
            // Signing out also ends the screen. Without this check that would
            // look like a fault, and stop Companion starting next time.
            std::thread::sleep(Duration::from_secs(1));
            if !platform::desktop_is_running() {
                return ExitCode::SUCCESS;
            }
        }
        match supervisor.closed(code, started.elapsed(), Instant::now()) {
            Next::ShowWindows => return show_windows(),
            Next::TryAgain(_) => {
                log::fault("the screen closed by itself, so it is started again", &ended);
            }
            Next::GiveUp => {
                log::fault("the screen kept closing, so the normal desktop is shown", &ended);
                let report = report::save_without_screen().map(|path| format!("\n\nA report for whoever is helping is saved here:\n{}", path.display())).unwrap_or_default();
                // Also stops Companion starting next time, so a fault cannot repeat.
                let _ = platform::set_starts_with_computer(false, false);
                let _ = platform::show_windows_desktop();
                platform::show_message(
                    "Companion Desktop",
                    &format!("Companion could not start, so the normal desktop is showing instead. Nothing has been lost.\n\nTo try again, open Companion Desktop like any other app.{report}"),
                );
                return ExitCode::FAILURE;
            }
        }
    }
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

fn screen(graphics: Graphics, in_window: bool) -> ExitCode {
    log::start(&report::folder(), "screen");
    log::note(if graphics == Graphics::OpenGl { "drawing with OpenGL" } else { "drawing with the other graphics" });
    let mut viewport = ViewportBuilder::default()
        .with_title("Companion Desktop")
        .with_app_id("CompanionDesktop")
        .with_active(true);
    if let Ok(icon) = image::load_from_memory(include_bytes!("../../../assets/icon.png")) {
        let icon = icon.into_rgba8();
        let (width, height) = icon.dimensions();
        viewport = viewport.with_icon(IconData { rgba: icon.into_raw(), width, height });
    }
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
            let app = App::new(&cc.egui_ctx, &platform::data_dir(), platform::folders(), true);
            report::watch_the_screen();
            if app.settings.setup_done {
                std::thread::spawn(platform::update_installed_copy);
            }
            Ok(Box::new(app))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::fault("opening the screen", &error);
            ExitCode::FAILURE
        }
    }
}
