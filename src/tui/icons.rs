//! Nerd Font icons, named as `TUI.icons` names them. Each carries its name
//! in Nerd Fonts' cheat sheet (nerdfonts.com/cheat-sheet). The glyphs come
//! from TUI Symbols, which `fonts.rs` puts behind every face, so each is
//! one cell. An icon goes beside a word, never in its place (`TUI/README.md`).
//!
//! The `nerd_font` crate has these as enums, but its proc macro builds
//! zlib-ng through CMake, which links the DLL C runtime and fails with our
//! `crt-static`. A test checks the names against the `nerd_fonts` crate's
//! table instead.

use egui::{Color32, Context, Id};

use super::tokens::Palette;

macro_rules! icons {
    ($($name:ident = $cp:literal $nf:literal;)*) => {
        $(#[doc = concat!("`", $nf, "`")] pub const $name: char = $cp;)*
        #[cfg(test)]
        const ALL: &[char] = &[$($name),*];
        #[cfg(test)]
        const NAMED: &[(char, &str)] = &[$(($name, $nf)),*];
    };
}

icons! {
    INFO = '\u{F449}' "oct-info";
    HASH = '\u{F4DF}' "oct-hash";
    DATABASE = '\u{F472}' "oct-database";
    PACKAGE = '\u{F487}' "oct-package";
    LINK = '\u{F44C}' "oct-link";
    MEDIA = '\u{F40F}' "oct-file_media";
    TAG = '\u{F412}' "oct-tag";
    CODE = '\u{F44F}' "oct-code";
    WORKFLOW = '\u{F52E}' "oct-workflow";
    FILE = '\u{F4A5}' "oct-file";
    FILE_CODE = '\u{F40D}' "oct-file_code";
    FILE_BINARY = '\u{F471}' "oct-file_binary";
    IMAGE = '\u{E60D}' "seti-image";
    CONFIG = '\u{E615}' "seti-config";
    GEAR = '\u{F423}' "oct-gear";
    SEARCH = '\u{F422}' "oct-search";
    CPU = '\u{F4BC}' "oct-cpu";
    TERMINAL = '\u{F489}' "oct-terminal";
    LOG = '\u{F4ED}' "oct-log";
    PLAY = '\u{F500}' "oct-play";
    STOP = '\u{F46E}' "oct-stop";
    COPY = '\u{F4BB}' "oct-copy";
    DOWNLOAD = '\u{F409}' "oct-download";
    X = '\u{F467}' "oct-x";
    ALERT = '\u{F421}' "oct-alert";
    FOLDER = '\u{E5FF}' "custom-folder";
    FOLDER_OPEN = '\u{E5FE}' "custom-folder_open";
    HISTORY = '\u{F464}' "oct-history";
    BOOK = '\u{F405}' "oct-book";
    KEYBOARD = '\u{EA65}' "cod-record_keys";
    COMMAND = '\u{F4B5}' "oct-command_palette";
    ROCKET = '\u{F427}' "oct-rocket";
    WINDOW = '\u{EB7F}' "cod-window";
    THREE_BARS = '\u{F44E}' "oct-three_bars";
    METHOD = '\u{EA8C}' "cod-symbol_method";
    LANG_C = '\u{E61E}' "custom-c";
    LANG_H = '\u{E649}' "seti-c";
    LANG_LUA = '\u{E620}' "seti-lua";
    LANG_MD = '\u{E609}' "seti-markdown";
    // JetBrains Mono has these, edge to edge in the cell.
    PL_RIGHT = '\u{E0B0}' "pl-left_hard_divider";
    PL_LEFT = '\u{E0B2}' "pl-right_hard_divider";
    PL_LEFT_THIN = '\u{E0B3}' "pl-right_soft_divider";
}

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
    fn names_match_nerd_fonts() {
        let nf = nerd_fonts::NerdFonts {
            nf: nerd_fonts::NerdFonts::load(),
        };
        let wrong: Vec<String> = NAMED
            .iter()
            .filter(|&&(c, name)| nf.get(name) != Some(c))
            .map(|&(c, name)| format!("{name} isn't U+{:04X}", c as u32))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn files_get_their_icons() {
        assert_eq!(for_file("decls\\SDL2.dll.h"), (LANG_H, Tone::Info));
        assert_eq!(for_file("scripts/a.LUA"), (LANG_LUA, Tone::Info));
        assert_eq!(for_file("kernel32.dll"), (FILE_BINARY, Tone::Highlight));
        assert_eq!(for_file("README"), (FILE, Tone::Muted));
    }
}
