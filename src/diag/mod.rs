//! System info: what a user sends when dlli misbehaves on their machine.
//!
//! Some of it has to be caught as dlli runs: what wgpu, eframe and the
//! other libraries log (nothing showed it before), and the last crash.
//! `report` puts it together with the machine's details.

pub mod report;
mod system;

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

/// Library log lines kept for the report: the newest this many.
const KEPT: usize = 500;

static RECORDS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Keeps library log records for the report. Warnings and errors from
/// anyone; info too from the renderer's crates, which say which adapter and
/// driver they found.
struct Ring;

impl log::Log for Ring {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn
            || (m.level() <= log::Level::Info
                && ["wgpu", "naga", "eframe", "egui_wgpu", "egui_glow"]
                    .iter()
                    .any(|c| m.target().starts_with(c)))
    }

    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let at = STARTED.get_or_init(Instant::now).elapsed().as_secs_f64();
        let line = format!("{at:8.3}s {:5} {}: {}", r.level(), r.target(), r.args());
        let mut q = RECORDS.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() == KEPT {
            q.pop_front();
        }
        q.push_back(line);
    }

    fn flush(&self) {}
}

/// Starts catching log records and panics. Called once, as dlli starts.
pub fn install() {
    STARTED.get_or_init(Instant::now);
    if log::set_logger(&Ring).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        note_crash(info);
        before(info);
    }));
}

/// The library log lines kept so far, oldest first.
pub fn records() -> Vec<String> {
    let q = RECORDS.lock().unwrap_or_else(|e| e.into_inner());
    q.iter().cloned().collect()
}

/// `crash.txt`, beside dlli.exe like everything else dlli keeps.
pub fn crash_path() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("crash.txt"))
}

/// Writes down a panic, for the next report. Only the newest is kept.
fn note_crash(info: &std::panic::PanicHookInfo) {
    let Some(path) = crash_path() else {
        return;
    };
    let mut s = String::new();
    let _ = writeln!(
        s,
        "dlli {} ({}) crashed at {}",
        env!("CARGO_PKG_VERSION"),
        env!("DLLI_GIT"),
        jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S %:z")
    );
    let thread = std::thread::current();
    let _ = writeln!(s, "thread: {}", thread.name().unwrap_or("unnamed"));
    let _ = writeln!(s, "{info}");
    let _ = writeln!(s, "{}", std::backtrace::Backtrace::force_capture());
    let _ = std::fs::write(path, s);
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_panic_lands_in_crash_txt_and_the_report() {
        let path = super::crash_path().unwrap();
        super::install();
        let _ = std::panic::catch_unwind(|| panic!("diag test panic"));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("diag test panic"), "{text}");
        let report = super::report::collect(&Default::default());
        let _ = std::fs::remove_file(&path);
        assert!(report.contains("diag test panic"));
    }
}
