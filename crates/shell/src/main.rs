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
use companion_core::supervise::{EXIT_TO_WINDOWS, Graphics, Next, Supervisor};
use companion_platform as platform;
use eframe::egui::{IconData, ViewportBuilder};
use std::{
    io::Write,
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
    let mut supervisor = Supervisor::default();
    loop {
        let started = Instant::now();
        let mut command = Command::new(std::env::current_exe().unwrap_or_else(|_| "CompanionDesktop.exe".into()));
        command.arg("--screen");
        if supervisor.graphics() == Graphics::Alternative {
            command.arg("--alternative-graphics");
        }
        if in_window {
            command.arg("--window");
        }
        platform::prepare_screen(&mut command);
        let code = command.status().ok().and_then(|status| status.code());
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
                log(&format!("The screen closed unexpectedly with code {code:?}. Trying again."));
            }
            Next::GiveUp => {
                log("Too many failures. Going back to the normal desktop.");
                // Also stops Companion starting next time, so a fault cannot repeat.
                let _ = platform::set_starts_with_computer(false, false);
                let _ = platform::show_windows_desktop();
                platform::show_message(
                    "Companion Desktop",
                    "Companion could not start, so the normal desktop is showing instead. Nothing has been lost.\n\nTo try again, open Companion Desktop like any other app.",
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
    std::panic::set_hook(Box::new(|info| log(&info.to_string())));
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
            if app.settings.setup_done {
                std::thread::spawn(platform::update_installed_copy);
            }
            Ok(Box::new(app))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log(&error.to_string());
            ExitCode::FAILURE
        }
    }
}

/// A short note for whoever is helping. It never contains the user's own words.
fn log(text: &str) {
    let folder = platform::data_dir();
    let _ = std::fs::create_dir_all(&folder);
    let path = folder.join("problems.txt");
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > 200_000) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut file) = std::fs::File::options().create(true).append(true).open(path) {
        let _ = writeln!(file, "{} {text}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}
