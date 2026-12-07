//! The System info report: plain text in `## Section` blocks, to paste into
//! an issue or a message.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::wgpu;

use crate::render::{self, Active, Renderer};

/// What only the UI thread knows, handed to the collector.
#[derive(Default)]
pub struct Snapshot {
    /// What draws dlli now; none from the command line.
    pub render: Option<Active>,
    /// The `renderer` setting as it is now (it may wait for a restart).
    pub setting: Renderer,
    /// One line per open window: size, scale, maximised.
    pub windows: Vec<String>,
    /// The open file's name (not its folder).
    pub open_file: Option<String>,
    /// The settings in force, as TOML.
    pub settings: Option<String>,
    pub settings_path: Option<PathBuf>,
    /// What's wrong with `dlli.toml`, if anything.
    pub settings_problem: Option<String>,
    pub helpers: String,
    pub winmd: String,
    pub docs: String,
    /// The Log panel, oldest first.
    pub log: Vec<String>,
}

/// A report being collected on a thread of its own: enumerating every
/// graphics adapter takes a while.
pub struct Job {
    rx: Receiver<String>,
}

impl Job {
    pub fn start(snap: Snapshot, wake: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("system info".into())
            .spawn(move || {
                let _ = tx.send(collect(&snap));
                wake();
            })
            .expect("a thread for System info");
        Self { rx }
    }

    /// The report once it's ready; an error if collecting it failed.
    pub fn poll(&self) -> Option<Result<String, String>> {
        match self.rx.try_recv() {
            Ok(text) => Some(Ok(text)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("collecting system info failed (see crash.txt)".into()))
            }
        }
    }
}

/// Lines of `name   value`, the names lined up.
struct Block(String);

impl Block {
    fn new(title: &str) -> Self {
        Self(format!("\n## {title}\n"))
    }

    fn row(&mut self, name: &str, value: impl std::fmt::Display) -> &mut Self {
        let _ = writeln!(self.0, "{name:<18}{value}");
        self
    }

    fn line(&mut self, text: impl std::fmt::Display) -> &mut Self {
        let _ = writeln!(self.0, "{text}");
        self
    }
}

pub fn collect(s: &Snapshot) -> String {
    let mut out = format!(
        "dlli system info, {}\n",
        jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S %:z")
    );

    let mut b = Block::new("dlli");
    let bits = if cfg!(target_pointer_width = "64") {
        "x64"
    } else {
        "x86"
    };
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    b.row(
        "Version",
        format!("{} ({bits}, {build})", env!("CARGO_PKG_VERSION")),
    )
    .row("Commit", env!("DLLI_GIT"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(t) = std::fs::metadata(&exe)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| jiff::Timestamp::try_from(t).ok())
        {
            b.row("Built", t.strftime("%Y-%m-%d %H:%M UTC"));
        }
        if let Some(dir) = exe.parent() {
            b.row("Folder", dir.display());
        }
    }
    b.row("Helpers", &s.helpers)
        .row("Windows metadata", &s.winmd)
        .row("Windows docs", &s.docs)
        .row("Open file", s.open_file.as_deref().unwrap_or("none"));
    out += &b.0;

    out += &renderer(s);
    out += &adapters();
    out += &system();

    let mut b = Block::new("Displays");
    for m in super::system::monitors() {
        b.line(m);
    }
    for w in &s.windows {
        b.line(w);
    }
    out += &b.0;

    let mut b = Block::new("Settings");
    if let Some(p) = &s.settings_path {
        b.row("File", p.display());
    }
    if let Some(e) = &s.settings_problem {
        b.row("Problem", e);
    }
    if let Some(t) = &s.settings {
        b.line(t.trim_end());
    }
    out += &b.0;

    let mut b = Block::new("Log");
    for l in &s.log {
        b.line(l);
    }
    out += &b.0;

    let mut b = Block::new("Library log (wgpu, eframe, …)");
    let records = super::records();
    if records.is_empty() {
        b.line("nothing");
    }
    for r in records {
        b.line(r);
    }
    out += &b.0;

    let mut b = Block::new("Last crash");
    match super::crash_path().and_then(|p| std::fs::read_to_string(p).ok()) {
        Some(c) => b.line(c.trim_end()),
        None => b.line("none"),
    };
    out += &b.0;
    out
}

fn renderer(s: &Snapshot) -> String {
    let mut b = Block::new("Renderer");
    match &s.render {
        Some(a) => {
            b.row("In use", &a.summary);
            if s.setting != a.start.choice {
                b.row(
                    "Setting",
                    format!(
                        "{} (from the next start; this run started on {})",
                        s.setting.name(),
                        a.start.choice.name()
                    ),
                );
            } else {
                b.row("Setting", s.setting.name());
            }
            let tried: Vec<&str> = render::attempts(a.start.choice)
                .iter()
                .map(|t| t.name())
                .collect();
            b.row("Order", tried.join(", "));
            for f in &a.start.failed {
                b.row("Didn't start", format!("{}: {}", f.attempt.name(), f.error));
            }
            for (k, v) in &a.details {
                b.row(k, v);
            }
        }
        None => {
            b.row("In use", "none (run from the command line)");
            b.row("Setting", s.setting.name());
        }
    }
    b.0
}

/// Every adapter on every backend this build has, so a report shows what
/// the machine could run on, not just what dlli picked.
fn adapters() -> String {
    let mut b = Block::new("Graphics adapters");
    let backends = wgpu::Backends::DX12 | wgpu::Backends::VULKAN | wgpu::Backends::GL;
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    // As render.rs: 32-bit debug builds abort on Vulkan's debug messages.
    if cfg!(target_pointer_width = "32") {
        desc.flags.remove(wgpu::InstanceFlags::DEBUG);
    }
    let instance = wgpu::Instance::new(desc);
    let found = pollster::block_on(instance.enumerate_adapters(backends));
    if found.is_empty() {
        b.line("none found");
    }
    for a in found {
        let i = a.get_info();
        b.line(format!(
            "{:<7}{} ({:?}, {:04X}:{:04X}) driver: {} {}",
            i.backend.to_str(),
            i.name,
            i.device_type,
            i.vendor,
            i.device,
            i.driver,
            i.driver_info,
        ));
    }
    b.0
}

fn system() -> String {
    use sysinfo::{CpuRefreshKind, System};
    let mut b = Block::new("System");
    b.row("Windows", super::system::windows());
    match System::new() {
        Ok(mut sys) => {
            sys.refresh_memory();
            sys.refresh_cpu_list(CpuRefreshKind::nothing().with_frequency());
            let cpus = sys.cpus();
            if let Some(c) = cpus.first() {
                let cores = System::physical_core_count()
                    .map(|n| format!("{n} cores, "))
                    .unwrap_or_default();
                b.row(
                    "CPU",
                    format!(
                        "{} ({cores}{} threads, {})",
                        c.brand().trim(),
                        cpus.len(),
                        System::cpu_arch()
                    ),
                );
            }
            let gib = |n: u64| n as f64 / (1u64 << 30) as f64;
            b.row(
                "Memory",
                format!(
                    "{:.1} GiB, {:.1} GiB free",
                    gib(sys.total_memory()),
                    gib(sys.available_memory())
                ),
            );
        }
        Err(e) => {
            b.row("CPU, memory", format!("unknown: {e}"));
        }
    }
    b.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_has_every_section() {
        let text = collect(&Snapshot {
            log: vec!["dlli ready.".into()],
            ..Default::default()
        });
        for s in [
            "## dlli",
            "## Renderer",
            "## Graphics adapters",
            "## System",
            "## Displays",
            "## Settings",
            "## Log",
            "## Last crash",
        ] {
            assert!(text.contains(s), "no {s} in:\n{text}");
        }
        assert!(text.contains("dlli ready."));
    }
}
