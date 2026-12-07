// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod call;
mod config;
mod ctype;
mod diag;
mod dlglive;
mod dlgrender;
mod editor;
mod guide;
mod jobs;
mod lsp;
mod opendlg;
mod panels;
mod pe;
mod render;
mod runner;
mod search;
mod session;
mod sigs;
mod tour;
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
    // A script session on the open file's code (see session).
    #[cfg(windows)]
    if flag.as_ref().is_some_and(|a| a == session::CHILD_FLAG) {
        std::process::exit(session::child_main());
    }
    // The Lua language server, for the editor or an outside one (see lsp).
    if flag.as_ref().is_some_and(|a| a == lsp::LUA_FLAG) {
        std::process::exit(lsp::lua_main());
    }
    // Library log records and panics, for Help › System info. (The child
    // processes above report their own panics to the app.)
    diag::install();
    // `dlli --system-info <file>`: the System info report with no window,
    // for when dlli's window is too broken to reach the Help menu.
    if flag.as_ref().is_some_and(|a| a == "--system-info") {
        // The monitors' real sizes and scales, as the app (winit) sees them.
        #[cfg(windows)]
        // SAFETY: a process-wide flag, set before any window exists.
        unsafe {
            windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
                windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            );
        }
        let (config, settings, problem) = config::Config::load();
        let snap = diag::report::Snapshot {
            setting: settings.renderer,
            settings: config::settings_text(&settings),
            settings_path: config.path.clone(),
            settings_problem: problem,
            helpers: app::helpers_row().0,
            winmd: app::winmd_row().0,
            docs: app::docs_row().0,
            ..Default::default()
        };
        // A release build has no console to print to: it's always a file.
        let out = std::env::args_os()
            .nth(2)
            .unwrap_or_else(|| "dlli-system-info.txt".into());
        let ok = std::fs::write(out, diag::report::collect(&snap)).is_ok();
        std::process::exit(if ok { 0 } else { 1 });
    }
    // `dlli --default-settings <file>`: what a fresh copy starts with, for
    // the download (build-helpers.ps1 -Dist).
    if flag.as_ref().is_some_and(|a| a == "--default-settings") {
        let text = config::to_text(&config::Settings::default());
        let ok = std::env::args_os()
            .nth(2)
            .is_some_and(|out| std::fs::write(out, text).is_ok());
        std::process::exit(if ok { 0 } else { 1 });
    }
    // Absolute, because calls and scripts load it from processes that
    // don't start in this one's working directory.
    let path = std::env::args_os()
        .nth(1)
        .map(|p| std::path::absolute(&p).unwrap_or_else(|_| p.into()));
    // Portable: every setting lives in dlli.toml beside dlli.exe.
    let (config, settings, problem) = config::Config::load();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("dlli")
        .with_app_id("dlli")
        .with_decorations(false)
        .with_transparent(false)
        // None of eframe's (the egui logo): win puts the exe's own icon on.
        .with_icon(egui::IconData::default())
        // Whole cells: 132 × 40, or as much of the screen's work area as
        // fits in 90% of it; never smaller than 80 × 24.
        .with_inner_size(first_size())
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
    // Renderers, best first (see render.rs for why this order):
    //   1. wgpu on DirectX 12, on a graphics card;
    //   2. wgpu on Vulkan, on a graphics card;
    //   3. glow, for cards that have only an OpenGL driver;
    //   4. wgpu on the CPU (WARP): slow, but dlli still opens.
    // The `renderer` setting moves one of them to the front.
    // Whichever renderer gets as far as making the app takes the state.
    let choice = settings.renderer;
    let state = std::cell::RefCell::new(Some((path, settings, config, problem)));
    let run = |attempt: render::Attempt, failed: Vec<render::Failed>| {
        let mut options = eframe::NativeOptions {
            viewport: viewport.clone(),
            centered,
            renderer: attempt.renderer(),
            ..Default::default()
        };
        attempt.configure(&mut options.wgpu_options);
        let start = render::Start {
            choice,
            attempt,
            failed,
        };
        eframe::run_native(
            "dlli",
            options,
            Box::new(|cc| {
                let (path, settings, config, problem) = state
                    .borrow_mut()
                    .take()
                    .expect("the app is made only once");
                let render = render::Active::read(cc, start);
                Ok(Box::new(app::App::new(
                    cc, path, settings, config, problem, render,
                )))
            }),
        )
    };
    // Only a start that failed before the app was made goes on to the next
    // renderer; a failure later, after the user has been working, ends it.
    let unmade = || state.borrow().is_some();
    let mut failed = Vec::new();
    let mut result = Ok(());
    for attempt in render::attempts(choice) {
        result = run(attempt, failed.clone());
        match &result {
            Err(e) if unmade() => failed.push(render::Failed {
                attempt,
                error: e.to_string(),
            }),
            _ => break,
        }
    }
    result
}

/// The window's size the first time: 132 × 40 cells, trimmed to whole cells
/// within 90% of the screen's work area.
fn first_size() -> [f32; 2] {
    let (mut cols, mut rows) = (132.0, 40.0);
    if let Some(a) = win::work_area() {
        cols = f32::min(cols, (a.x * 0.9 / CW).floor()).max(80.0);
        rows = f32::min(rows, (a.y * 0.9 / CH).floor()).max(24.0);
    }
    [cols * CW, rows * CH]
}
