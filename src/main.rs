// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod call;
mod config;
mod ctype;
mod dlglive;
mod dlgrender;
mod editor;
mod guide;
mod jobs;
mod lsp;
mod opendlg;
mod panels;
mod pe;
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
    // Renderers, best first:
    //   1. wgpu on a graphics card (DX12, Vulkan or its own OpenGL);
    //   2. glow, for older cards that have only an OpenGL driver;
    //   3. wgpu on the CPU (WARP on Windows): slow, but dlli still opens.
    // wgpu would take the CPU adapter by itself when there's no card, so
    // the first try turns it down to give glow its go.
    // Whichever renderer gets as far as making the app takes the state.
    let state = std::cell::RefCell::new(Some((path, settings, config, problem)));
    let run = |renderer, cpu: bool| {
        let mut options = eframe::NativeOptions {
            viewport: viewport.clone(),
            centered,
            renderer,
            ..Default::default()
        };
        if !cpu {
            no_cpu_adapter(&mut options.wgpu_options);
        }
        no_debug_messages_in_x86(&mut options.wgpu_options);
        eframe::run_native(
            "dlli",
            options,
            Box::new(|cc| {
                let (path, settings, config, problem) = state
                    .borrow_mut()
                    .take()
                    .expect("the app is made only once");
                Ok(Box::new(app::App::new(cc, path, settings, config, problem)))
            }),
        )
    };
    // Only a start that failed before the app was made goes on to the next
    // renderer; a failure later, after the user has been working, ends it.
    let unmade = || state.borrow().is_some();
    let mut result = run(eframe::Renderer::Wgpu, false);
    if result.is_err() && unmade() {
        result = run(eframe::Renderer::Glow, false);
    }
    if result.is_err() && unmade() {
        result = run(eframe::Renderer::Wgpu, true);
    }
    result
}

/// A debug build asks Vulkan for its debug messages, and in a 32-bit
/// build wgpu-hal reads them through a pointer that trips Rust's debug
/// checks: dlli-x86.exe aborts as it starts. Validation stays on.
fn no_debug_messages_in_x86(wgpu: &mut eframe::egui_wgpu::WgpuConfiguration) {
    if cfg!(target_pointer_width = "32")
        && let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu.wgpu_setup
    {
        setup
            .instance_descriptor
            .flags
            .remove(eframe::wgpu::InstanceFlags::DEBUG);
    }
}

/// Has wgpu pick as it would, but never a CPU adapter: that's left to
/// the last try, once glow has failed too.
fn no_cpu_adapter(wgpu: &mut eframe::egui_wgpu::WgpuConfiguration) {
    use eframe::wgpu::DeviceType;
    let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu.wgpu_setup else {
        return;
    };
    setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, surface| {
        adapters
            .iter()
            .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
            .filter_map(|a| {
                let rank = match a.get_info().device_type {
                    DeviceType::DiscreteGpu => 0,
                    DeviceType::IntegratedGpu => 1,
                    DeviceType::VirtualGpu => 2,
                    DeviceType::Other => 3,
                    DeviceType::Cpu => return None,
                };
                Some((rank, a))
            })
            // The first of the best, as wgpu's own pick does.
            .min_by_key(|&(rank, _)| rank)
            .map(|(_, a)| a.clone())
            .ok_or_else(|| "no graphics card adapter".to_owned())
    }));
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
