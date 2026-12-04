//! JetBrains Mono plus the TUI fallback faces, registered as egui families.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

macro_rules! ttf {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".ttf"))
    };
}

/// Which face of the one family to draw with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Face {
    #[default]
    Body,
    Bold,
    Italic,
    BoldItalic,
    /// No ligatures, whatever the setting: hex dumps, offsets, raw strings.
    Plain,
    PlainBold,
}

impl Face {
    pub fn family(self) -> FontFamily {
        let name = match self {
            Face::Body => "mono",
            Face::Bold => "bold",
            Face::Italic => "italic",
            Face::BoldItalic => "bold-italic",
            Face::Plain => "mono-plain",
            Face::PlainBold => "bold-plain",
        };
        FontFamily::Name(name.into())
    }
}

/// Font definitions with ligatures on or off. Switch at runtime with `ctx.set_fonts`.
pub fn definitions(ligatures: bool) -> FontDefinitions {
    let mut defs = FontDefinitions::empty();
    let mut add = |name: &str, bytes: &'static [u8]| {
        defs.font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };

    add("regular", ttf!("JetBrainsMono-Regular"));
    add("bold", ttf!("JetBrainsMono-Bold"));
    add("italic", ttf!("JetBrainsMono-Italic"));
    add("bold-italic", ttf!("JetBrainsMono-BoldItalic"));
    add("regular-plain", ttf!("JetBrainsMono-Regular-plain"));
    add("bold-plain", ttf!("JetBrainsMono-Bold-plain"));
    add("italic-plain", ttf!("JetBrainsMono-Italic-plain"));
    add("bold-italic-plain", ttf!("JetBrainsMono-BoldItalic-plain"));
    add("braille", ttf!("TUIBraille"));
    add("symbols", ttf!("TUISymbols"));
    add("symbols-md", ttf!("TUISymbols-MD"));

    let sfx = if ligatures { "" } else { "-plain" };
    // JetBrains Mono comes first so it sets the row metrics; TUI Braille only
    // covers U+2800..28FF and TUI Symbols the private-use planes, so they fill in.
    let chain = |face: &str| -> Vec<String> {
        vec![
            face.to_owned(),
            "braille".into(),
            "symbols".into(),
            "symbols-md".into(),
        ]
    };

    let families = [
        ("mono", format!("regular{sfx}")),
        ("bold", format!("bold{sfx}")),
        ("italic", format!("italic{sfx}")),
        ("bold-italic", format!("bold-italic{sfx}")),
        ("mono-plain", "regular-plain".to_owned()),
        ("bold-plain", "bold-plain".to_owned()),
    ];
    for (family, face) in families {
        defs.families
            .insert(FontFamily::Name(family.into()), chain(&face));
    }
    defs.families
        .insert(FontFamily::Monospace, chain(&format!("regular{sfx}")));
    defs.families
        .insert(FontFamily::Proportional, chain(&format!("regular{sfx}")));
    defs
}
