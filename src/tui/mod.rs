//! The TUI design system (see `TUI/README.md`), ported to egui.
//! It is the whole system, so some pieces (Stat, Sparkline, Kbd, …) wait for a use here.
#![allow(dead_code)]

pub mod codeblock;
pub mod crossfade;
pub mod dock;
pub mod fonts;
pub mod frame;
pub mod grid;
pub mod gridlint;
pub mod icons;
pub mod input;
pub mod list;
pub mod menubar;
pub mod motion;
pub mod palette;
pub mod pick;
pub mod presence;
pub mod select;
pub mod statusbar;
pub mod table;
pub mod tabs;
pub mod theme;
pub mod titlebar;
pub mod tokens;
pub mod tree;
pub mod widgets;
