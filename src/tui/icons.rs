//! Nerd Font icons, named as `TUI.icons` names them. They come from TUI
//! Symbols, which `fonts.rs` puts behind every face, so each is one cell.
//! An icon goes beside a word, never in its place (`TUI/README.md`).

use egui::{Color32, Context, Id};

use super::tokens::Palette;

pub const INFO: char = '\u{F449}';
pub const HASH: char = '\u{F4DF}';
pub const DATABASE: char = '\u{F472}';
pub const PACKAGE: char = '\u{F487}';
pub const LINK: char = '\u{F44C}';
pub const MEDIA: char = '\u{F40F}';
pub const TAG: char = '\u{F412}';
pub const CODE: char = '\u{F44F}';
pub const WORKFLOW: char = '\u{F52E}';
pub const FILE: char = '\u{F4A5}';
pub const FILE_CODE: char = '\u{F40D}';
pub const FILE_BINARY: char = '\u{F471}';
pub const IMAGE: char = '\u{E60D}';
pub const CONFIG: char = '\u{E615}';
pub const GEAR: char = '\u{F423}';
pub const SEARCH: char = '\u{F422}';
pub const CPU: char = '\u{F4BC}';
pub const TERMINAL: char = '\u{F489}';
pub const LOG: char = '\u{F4ED}';
pub const PLAY: char = '\u{F500}';
pub const STOP: char = '\u{F46E}';
pub const COPY: char = '\u{F4BB}';
pub const DOWNLOAD: char = '\u{F409}';
pub const X: char = '\u{F467}';
pub const ALERT: char = '\u{F421}';
pub const FOLDER: char = '\u{E5FF}';
pub const FOLDER_OPEN: char = '\u{E5FE}';
pub const HISTORY: char = '\u{F464}';
pub const BOOK: char = '\u{F405}';
pub const KEYBOARD: char = '\u{F40B}';
/// Codicons' window, for dialog templates.
pub const WINDOW: char = '\u{EB7F}';
/// Octicons' three bars, for menus.
pub const THREE_BARS: char = '\u{F44E}';
/// Codicons' method symbol, for an export.
pub const METHOD: char = '\u{EA8C}';
pub const LANG_C: char = '\u{E61E}';
pub const LANG_H: char = '\u{E649}';
pub const LANG_LUA: char = '\u{E620}';
pub const LANG_MD: char = '\u{E609}';
/// Powerline separators. JetBrains Mono has them, edge to edge in the cell.
pub const PL_RIGHT: char = '\u{E0B0}';
pub const PL_LEFT: char = '\u{E0B2}';

#[cfg(test)]
const ALL: &[char] = &[
    INFO,
    HASH,
    DATABASE,
    PACKAGE,
    LINK,
    MEDIA,
    TAG,
    CODE,
    WORKFLOW,
    FILE,
    FILE_CODE,
    FILE_BINARY,
    IMAGE,
    CONFIG,
    GEAR,
    SEARCH,
    CPU,
    TERMINAL,
    LOG,
    PLAY,
    STOP,
    COPY,
    DOWNLOAD,
    X,
    ALERT,
    FOLDER,
    FOLDER_OPEN,
    HISTORY,
    BOOK,
    KEYBOARD,
    WINDOW,
    THREE_BARS,
    METHOD,
    LANG_C,
    LANG_H,
    LANG_LUA,
    LANG_MD,
    PL_RIGHT,
    PL_LEFT,
];

/// The tones an icon takes, as `Icon`'s `tone` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Fg,
    Muted,
    Accent,
    Highlight,
    Info,
    Success,
    Warning,
    Error,
}

impl Tone {
    pub fn color(self, p: &Palette) -> Color32 {
        match self {
            Tone::Fg => p.fg,
            Tone::Muted => p.fg_muted,
            Tone::Accent => p.accent,
            Tone::Highlight => p.highlight,
            Tone::Info => p.info,
            Tone::Success => p.success,
            Tone::Warning => p.warning,
            Tone::Error => p.error,
        }
    }
}

/// The icon and tone for a file name: `fileIcon` in the design system,
/// with the kinds of file dlli opens and writes.
pub fn for_file(name: &str) -> (char, Tone) {
    let base = name.rsplit(['\\', '/']).next().unwrap_or(name);
    let ext = base
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "h" | "hpp" | "hh" => (LANG_H, Tone::Info),
        "c" | "cc" | "cpp" | "cxx" => (LANG_C, Tone::Info),
        "lua" => (LANG_LUA, Tone::Info),
        "md" => (LANG_MD, Tone::Fg),
        "dll" | "exe" | "sys" | "ocx" | "cpl" | "drv" | "efi" | "mun" | "mui" | "winmd" => {
            (FILE_BINARY, Tone::Highlight)
        }
        "toml" | "ini" | "yml" | "yaml" | "json" => (CONFIG, Tone::Muted),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "ico" | "cur" | "svg" => (IMAGE, Tone::Highlight),
        _ => (FILE, Tone::Muted),
    }
}

fn menu_id() -> Id {
    Id::unique("tui-menu-icons")
}

fn powerline_id() -> Id {
    Id::unique("tui-powerline")
}

/// Whether menus show their items' icons.
pub fn menu_icons(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(menu_id())).unwrap_or(true)
}

pub fn set_menu_icons(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(menu_id(), on));
}

/// Whether the status bar joins its segments with powerline arrows.
pub fn powerline(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(powerline_id())).unwrap_or(false)
}

pub fn set_powerline(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(powerline_id(), on));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::fonts::{Face, definitions};
    use crate::tui::grid::width;

    #[test]
    fn every_icon_has_a_glyph() {
        let ctx = Context::default();
        ctx.set_fonts(definitions(true));
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        for face in [Face::Body, Face::Bold, Face::Plain] {
            let font = egui::FontId::new(15.0, face.family());
            // The check can fail: a private-use char no font has.
            assert!(!ctx.fonts_mut(|f| f.has_glyph(&font, '\u{10FFFD}')));
            for &c in ALL {
                assert!(
                    ctx.fonts_mut(|f| f.has_glyph(&font, c)),
                    "U+{:04X} has no glyph in {face:?}",
                    c as u32
                );
                assert_eq!(width(&c.to_string()), 1);
            }
        }
    }

    #[test]
    fn files_get_their_icons() {
        assert_eq!(for_file("decls\\SDL2.dll.h"), (LANG_H, Tone::Info));
        assert_eq!(for_file("scripts/a.LUA"), (LANG_LUA, Tone::Info));
        assert_eq!(for_file("kernel32.dll"), (FILE_BINARY, Tone::Highlight));
        assert_eq!(for_file("README"), (FILE, Tone::Muted));
    }
}
