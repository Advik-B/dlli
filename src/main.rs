// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod call;
mod config;
mod ctype;
mod dlglive;
mod dlgrender;
mod opendlg;
mod panels;
mod pe;
mod runner;
mod sigs;
mod tui;
mod win;

use tui::grid::{CH, CW};

fn main() -> eframe::Result {
    // A live dialog preview running apart from the app (see dlglive).
    let flag = std::env::args_os().nth(1);
    if flag.as_ref().is_some_and(|a| a == dlglive::CHILD_FLAG) {
        std::process::exit(dlglive::child_main());
    }
    // A call into the open file's code, also apart from the app (see runner).
    #[cfg(windows)]
    if flag.as_ref().is_some_and(|a| a == runner::CHILD_FLAG) {
        std::process::exit(runner::child_main());
    }
    let path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    // Portable: every setting lives in dlli.toml beside dlli.exe.
    let (config, settings, problem) = config::Config::load();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("dlli")
        .with_app_id("dlli")
        .with_decorations(false)
        .with_transparent(false)
        // Whole cells: 132 × 40 (fits a 1080p screen at 150%), never smaller than 80 × 24.
        .with_inner_size([132.0 * CW, 40.0 * CH])
        .with_min_inner_size([80.0 * CW, 24.0 * CH])
        .with_drag_and_drop(true);
    let mut centered = true;
    if let Some(w) = settings.window {
        viewport = viewport
            .with_position([w.x as f32, w.y as f32])
            .with_inner_size([w.width as f32, w.height as f32])
            .with_maximized(w.maximized);
        centered = false;
    }
    let options = eframe::NativeOptions {
        viewport,
        centered,
        ..Default::default()
    };
    eframe::run_native(
        "dlli",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, path, settings, config, problem)))),
    )
}
