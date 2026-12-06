//! What a run said, as lines of coloured text: the return value, the
//! arguments as they came back, GetLastError, output, or how it failed.

use std::time::Duration;

use crate::ctype::Type;
use crate::ctype::decode::{self, Node};
use crate::runner::wire::{Reply, Stage};
use crate::runner::{self, End, Outcome};
use crate::tui::widgets::Level;

use super::Pending;
use super::store::{Entry, Saved};
use jiff::Timestamp;

/// Lines of a node tree shown for one run.
const TREE_LINES_MAX: usize = 400;
/// Lines of output shown for one run, per stream.
const OUTPUT_LINES_MAX: usize = 40;

#[derive(Clone, Copy)]
pub enum Role {
    Fg,
    Muted,
    Faint,
    Accent,
    Good,
    Warn,
    Bad,
    Changed,
}

pub type Line = Vec<(String, Role)>;

/// One finished run: its first line says what happened, the rest the detail.
pub struct Run {
    pub lines: Vec<Line>,
    /// The detail is shown.
    pub open: bool,
    /// The export, by the name `calls/*.toml` keys it by.
    pub export: String,
    /// What it was given, to give it again.
    pub args: Vec<Saved>,
    pub at: Timestamp,
    /// How it went.
    pub level: Level,
}

/// When a run was: the time today, the date and time before that.
pub fn when(at: Timestamp) -> String {
    let tz = jiff::tz::TimeZone::system();
    let z = at.to_zoned(tz.clone());
    let today = Timestamp::now().to_zoned(tz).date();
    if z.date() == today {
        z.strftime("%H:%M:%S").to_string()
    } else {
        z.strftime("%m-%d %H:%M").to_string()
    }
}

impl Run {
    /// A run from an earlier session, from its plain text: the first line
    /// coloured by how it went, the rest muted.
    pub fn from_entry(export: &str, e: &Entry) -> Self {
        let role = match e.level.as_str() {
            "error" => Role::Bad,
            "warning" => Role::Warn,
            _ => Role::Fg,
        };
        let mut lines: Vec<Line> = Vec::new();
        for (k, l) in e.result.lines().enumerate() {
            if k == 0 {
                lines.push(vec![
                    (format!("{} ", when(e.at)), Role::Faint),
                    (l.to_owned(), role),
                ]);
            } else {
                lines.push(vec![(l.to_owned(), Role::Muted)]);
            }
        }
        Run {
            lines,
            open: false,
            export: export.to_owned(),
            args: e.args.clone(),
            at: e.at,
            level: match e.level.as_str() {
                "error" => Level::Error,
                "warning" => Level::Warning,
                _ => Level::Success,
            },
        }
    }

    /// The text kept in `calls/*.toml`: all of it but the time.
    pub fn result_text(&self) -> String {
        let lines: Vec<String> = self
            .lines
            .iter()
            .enumerate()
            .map(|(k, l)| {
                let skip = usize::from(k == 0);
                l.iter()
                    .skip(skip)
                    .map(|(s, _)| s.as_str())
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect();
        lines.join(
            "
",
        )
    }

    /// All of it as plain text, a line each, the detail too.
    pub fn text(&self) -> String {
        let lines: Vec<String> = self
            .lines
            .iter()
            .map(|l| {
                l.iter()
                    .map(|(s, _)| s.as_str())
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect();
        lines.join(
            "
",
        )
    }
}

/// Whether an exit code is an exception that ended the process (an NTSTATUS
/// error or warning), not a code the process or someone ending it chose.
pub(crate) fn is_exception(code: u32) -> bool {
    matches!(code >> 28, 0x8 | 0xC) && code != u32::MAX
}

/// An exit code as people write them: -1, not 4294967295.
pub(crate) fn exit_code(code: u32) -> String {
    if code > i32::MAX as u32 && !is_exception(code) {
        (code as i32).to_string()
    } else {
        code.to_string()
    }
}

pub(crate) fn exception_name(code: u32) -> &'static str {
    match code {
        0xC000_0005 => "access violation",
        0xC000_0094 => "integer divide by zero",
        0xC000_0095 => "integer overflow",
        0xC000_00FD => "stack overflow",
        0xC000_001D => "illegal instruction",
        0xC000_0096 => "privileged instruction",
        0xC000_0409 => "fail fast (stack buffer overrun)",
        0xC000_0374 => "heap corruption",
        0xC000_008E => "float divide by zero",
        0xC000_0090 => "float invalid operation",
        0x8000_0003 => "breakpoint",
        0x8000_0002 => "misaligned data",
        0xE06D_7363 => "C++ exception",
        _ => "exception",
    }
}

fn node_lines(n: &Node, depth: usize, out: &mut Vec<Line>) {
    if out.len() >= TREE_LINES_MAX {
        return;
    }
    let mark = if n.changed { "* " } else { "  " };
    let mut line: Line = vec![
        (format!("{}{mark}", "  ".repeat(depth)), Role::Changed),
        (n.name.clone(), Role::Fg),
    ];
    if !n.ty.is_empty() {
        line.push((format!(" {}", n.ty), Role::Faint));
    }
    if !n.value.is_empty() {
        line.push(("  ".into(), Role::Fg));
        line.push((
            n.value.clone(),
            if n.changed { Role::Changed } else { Role::Fg },
        ));
    }
    out.push(line);
    for k in &n.kids {
        node_lines(k, depth + 1, out);
    }
}

fn output_lines(label: &str, bytes: &[u8], out: &mut Vec<Line>) {
    if bytes.is_empty() {
        return;
    }
    let text = String::from_utf8_lossy(bytes);
    let all: Vec<&str> = text.lines().collect();
    for l in all.iter().take(OUTPUT_LINES_MAX) {
        out.push(vec![
            (format!("  {label} │ "), Role::Faint),
            (l.replace('\t', "    "), Role::Fg),
        ]);
    }
    if all.len() > OUTPUT_LINES_MAX {
        out.push(vec![(
            format!("  {label} │ … {} more lines", all.len() - OUTPUT_LINES_MAX),
            Role::Faint,
        )]);
    }
}

fn duration(d: Duration) -> String {
    let us = d.as_micros();
    if us < 1000 {
        format!("{us} µs")
    } else if us < 1_000_000 {
        format!("{:.1} ms", us as f64 / 1000.0)
    } else {
        format!("{:.2} s", d.as_secs_f64())
    }
}

/// The lines a run shows, and its line for the Log.
pub(super) fn run_lines(p: &Pending, o: &Outcome, at: Timestamp) -> (Vec<Line>, Level, String) {
    let mut lines: Vec<Line> = Vec::new();
    let mut head: Line = vec![
        (format!("{} ", when(at)), Role::Faint),
        (p.export.clone(), Role::Accent),
    ];
    let name = &p.export;
    let (level, summary);
    match &o.end {
        End::Reply(Reply::Done {
            regs,
            last_error,
            micros,
            addrs,
            blocks,
            follows,
        }) => {
            let d = decode::decode(
                &p.db,
                &p.sig,
                &p.args,
                &p.enc,
                decode::Reply {
                    regs,
                    addrs,
                    blocks,
                    follows,
                },
            );
            let void = matches!(p.sig.ret.bare(), Type::Void);
            if void {
                head.push(("  returned".into(), Role::Muted));
            } else {
                head.push(("  → ".into(), Role::Muted));
                head.push((d.ret.value.clone(), Role::Good));
            }
            head.push((
                format!("   {}", duration(Duration::from_micros(*micros))),
                Role::Faint,
            ));
            lines.push(head);
            for k in &d.ret.kids {
                node_lines(k, 1, &mut lines);
            }
            let le = if *last_error == 0 {
                vec![("  GetLastError  0".into(), Role::Faint)]
            } else {
                vec![
                    ("  GetLastError  ".into(), Role::Muted),
                    (format!("{last_error} (0x{last_error:X})"), Role::Warn),
                    (
                        format!("  {}", runner::error_text(*last_error)),
                        Role::Muted,
                    ),
                ]
            };
            lines.push(le);
            for n in &d.params {
                node_lines(n, 0, &mut lines);
            }
            for n in &d.notes {
                lines.push(vec![(format!("  note: {n}"), Role::Warn)]);
            }
            level = Level::Success;
            summary = if void {
                format!("{name} returned")
            } else {
                format!("{name} returned {}", d.ret.value)
            };
        }
        End::Reply(Reply::Crashed {
            code,
            addr,
            module,
            access,
        }) => {
            let what = format!("crashed: {} (0x{code:08X})", exception_name(*code));
            head.push((format!("  {what}"), Role::Bad));
            lines.push(head);
            let at = match module {
                Some((m, off)) => format!("{m}+0x{off:X}"),
                None => format!("0x{addr:X}"),
            };
            lines.push(vec![("  at ".into(), Role::Muted), (at.clone(), Role::Fg)]);
            if let Some((kind, target)) = access {
                let verb = match kind {
                    0 => "reading",
                    1 => "writing",
                    8 => "executing",
                    _ => "touching",
                };
                lines.push(vec![(format!("  {verb} 0x{target:X}"), Role::Muted)]);
            }
            level = Level::Error;
            summary = format!("{name} {what} at {at}");
        }
        End::Reply(Reply::Failed {
            stage,
            code,
            message,
        }) => {
            let what = match stage {
                Stage::Load => "couldn't load the module",
                Stage::Lookup => "couldn't find the export",
                Stage::Request => "the helper refused the call",
            };
            head.push((format!("  {what}"), Role::Bad));
            lines.push(head);
            let mut detail = message.trim().to_owned();
            if *code != 0 {
                detail = format!("{detail} ({code})");
            }
            lines.push(vec![(format!("  {detail}"), Role::Muted)]);
            level = Level::Error;
            summary = format!("{name}: {what}: {detail}");
        }
        End::TimedOut(t) => {
            let what = format!("timed out after {}: stopped it", duration(*t));
            head.push((format!("  {what}"), Role::Bad));
            lines.push(head);
            level = Level::Warning;
            summary = format!("{name} {what}");
        }
        End::Stopped => {
            head.push(("  stopped".into(), Role::Warn));
            lines.push(head);
            level = Level::Warning;
            summary = format!("{name} stopped");
        }
        End::Vanished(code) => {
            let what = if is_exception(*code) {
                format!("crashed: {} (0x{code:08X})", exception_name(*code))
            } else {
                format!(
                    "the process exited with code {} before answering",
                    exit_code(*code)
                )
            };
            head.push((format!("  {what}"), Role::Bad));
            lines.push(head);
            level = Level::Error;
            summary = format!("{name}: {what}");
        }
        End::NoStart(msg) => {
            head.push((format!("  {msg}"), Role::Bad));
            lines.push(head);
            level = Level::Error;
            summary = format!("{name}: {msg}");
        }
    }
    if !matches!(&o.end, End::Reply(Reply::Done { .. }))
        && let Some(l) = lines.first_mut()
    {
        l.push((format!("   {}", duration(o.wall)), Role::Faint));
    }
    output_lines("out", &o.stdout, &mut lines);
    output_lines("err", &o.stderr, &mut lines);
    (lines, level, summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_and_exceptions() {
        assert!(is_exception(0xC000_0005));
        assert!(is_exception(0x8000_0003));
        // TerminateProcess(-1), as Task Manager and Stop-Process do.
        assert!(!is_exception(u32::MAX));
        assert!(!is_exception(1));
        assert_eq!(exit_code(u32::MAX), "-1");
        assert_eq!(exit_code(3), "3");
        assert_eq!(exit_code(0xC000_0005), "3221225477");
    }
}
