//! Dialog templates: parsing both forms, and writing the extended one back
//! (for handing a cleaned-up copy to Windows).

use super::{Rd, u16_at};

/// A name or an ordinal, as templates write them.
#[derive(Clone, Debug, PartialEq)]
pub enum NameOrId {
    None,
    Id(u16),
    Name(String),
}

impl NameOrId {
    pub fn text(&self) -> String {
        match self {
            NameOrId::None => String::new(),
            NameOrId::Id(id) => format!("#{id}"),
            NameOrId::Name(s) => s.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub points: u16,
    pub weight: u16,
    pub italic: bool,
    pub charset: u8,
    pub face: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub help_id: u32,
    pub ex_style: u32,
    pub style: u32,
    /// Position and size in dialog units.
    pub x: i16,
    pub y: i16,
    pub cx: i16,
    pub cy: i16,
    pub id: u32,
    pub class: NameOrId,
    pub text: NameOrId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dialog {
    pub extended: bool,
    pub help_id: u32,
    pub ex_style: u32,
    pub style: u32,
    pub x: i16,
    pub y: i16,
    pub cx: i16,
    pub cy: i16,
    pub menu: NameOrId,
    pub class: NameOrId,
    pub title: String,
    pub font: Option<Font>,
    pub controls: Vec<Control>,
}

pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_DISABLED: u32 = 0x0800_0000;
pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const DS_SETFONT: u32 = 0x40;

/// Parses a `DIALOG` resource, classic (DLGTEMPLATE) or extended (DLGTEMPLATEEX).
pub fn dialog(b: &[u8]) -> Result<Dialog, String> {
    let mut r = Rd {
        what: "dialog template",
        b,
        at: 0,
    };
    let extended = u16_at(b, 0) == Some(1) && u16_at(b, 2) == Some(0xFFFF);
    let (help_id, ex_style, style) = if extended {
        r.at = 4;
        let help = r.u32()?;
        let ex = r.u32()?;
        (help, ex, r.u32()?)
    } else {
        let style = r.u32()?;
        (0, r.u32()?, style)
    };
    let count = r.u16()? as usize;
    let (x, y, cx, cy) = (r.i16()?, r.i16()?, r.i16()?, r.i16()?);
    let menu = r.name_or_id()?;
    let class = r.name_or_id()?;
    let title = r.sz()?;
    let font = if style & DS_SETFONT != 0 {
        let points = r.u16()?;
        let (weight, italic, charset) = if extended {
            (r.u16()?, r.u8()? != 0, r.u8()?)
        } else {
            (400, false, 1)
        };
        Some(Font {
            points,
            weight,
            italic,
            charset,
            face: r.sz()?,
        })
    } else {
        None
    };
    if count > 2000 {
        return Err(format!("{count} controls is not believable"));
    }
    let mut controls = Vec::with_capacity(count);
    for _ in 0..count {
        r.align4();
        let (help_id, ex_style, style) = if extended {
            let help = r.u32()?;
            let ex = r.u32()?;
            (help, ex, r.u32()?)
        } else {
            let style = r.u32()?;
            (0, r.u32()?, style)
        };
        let (x, y, cx, cy) = (r.i16()?, r.i16()?, r.i16()?, r.i16()?);
        let id = if extended { r.u32()? } else { r.u16()? as u32 };
        let class = r.name_or_id()?;
        let text = r.name_or_id()?;
        let extra = r.u16()? as usize;
        r.at += extra;
        controls.push(Control {
            help_id,
            ex_style,
            style,
            x,
            y,
            cx,
            cy,
            id,
            class,
            text,
        });
    }
    Ok(Dialog {
        extended,
        help_id,
        ex_style,
        style,
        x,
        y,
        cx,
        cy,
        menu,
        class,
        title,
        font,
        controls,
    })
}

/// The predefined classes, by the atom a template may use instead of a name.
pub fn class_name(c: &NameOrId) -> String {
    match c {
        NameOrId::Id(0x80) => "Button".into(),
        NameOrId::Id(0x81) => "Edit".into(),
        NameOrId::Id(0x82) => "Static".into(),
        NameOrId::Id(0x83) => "ListBox".into(),
        NameOrId::Id(0x84) => "ScrollBar".into(),
        NameOrId::Id(0x85) => "ComboBox".into(),
        other => other.text(),
    }
}

/// `&Save` → (`Save`, Some(0)): the text without mnemonic marks, and which
/// character the `&` underlined.
pub fn mnemonic(s: &str) -> (String, Option<usize>) {
    let mut out = String::new();
    let mut mark = None;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            match chars.next() {
                Some('&') => out.push('&'),
                Some(n) => {
                    mark.get_or_insert(out.chars().count());
                    out.push(n);
                }
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    (out, mark)
}

/// Writes `d` back as a DLGTEMPLATEEX (for handing to Windows).
pub fn write_dialog(d: &Dialog) -> Vec<u8> {
    let mut o: Vec<u8> = Vec::new();
    let w16 = |o: &mut Vec<u8>, v: u16| o.extend_from_slice(&v.to_le_bytes());
    let w32 = |o: &mut Vec<u8>, v: u32| o.extend_from_slice(&v.to_le_bytes());
    let wsz = |o: &mut Vec<u8>, s: &str| {
        for u in s.encode_utf16() {
            o.extend_from_slice(&u.to_le_bytes());
        }
        o.extend_from_slice(&[0, 0]);
    };
    let wname = |o: &mut Vec<u8>, n: &NameOrId| match n {
        NameOrId::None => o.extend_from_slice(&[0, 0]),
        NameOrId::Id(id) => {
            o.extend_from_slice(&[0xFF, 0xFF]);
            o.extend_from_slice(&id.to_le_bytes());
        }
        NameOrId::Name(s) => wsz(o, s),
    };
    w16(&mut o, 1);
    w16(&mut o, 0xFFFF);
    w32(&mut o, d.help_id);
    w32(&mut o, d.ex_style);
    w32(&mut o, d.style);
    w16(&mut o, d.controls.len() as u16);
    for v in [d.x, d.y, d.cx, d.cy] {
        w16(&mut o, v as u16);
    }
    wname(&mut o, &d.menu);
    wname(&mut o, &d.class);
    wsz(&mut o, &d.title);
    if d.style & DS_SETFONT != 0 {
        let f = d.font.clone().unwrap_or(Font {
            points: 8,
            weight: 400,
            italic: false,
            charset: 1,
            face: "MS Shell Dlg".into(),
        });
        w16(&mut o, f.points);
        w16(&mut o, f.weight);
        o.push(f.italic as u8);
        o.push(f.charset);
        wsz(&mut o, &f.face);
    }
    for c in &d.controls {
        o.resize(o.len().next_multiple_of(4), 0);
        w32(&mut o, c.help_id);
        w32(&mut o, c.ex_style);
        w32(&mut o, c.style);
        for v in [c.x, c.y, c.cx, c.cy] {
            w16(&mut o, v as u16);
        }
        w32(&mut o, c.id);
        wname(&mut o, &c.class);
        wname(&mut o, &c.text);
        w16(&mut o, 0);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::res::tests::{system_mui, utf16};

    /// A classic DLGTEMPLATE: "Hi" with one OK button and one static.
    fn classic() -> Vec<u8> {
        let mut b = Vec::new();
        b.extend((WS_POPUP | WS_CAPTION | DS_SETFONT).to_le_bytes());
        b.extend(0u32.to_le_bytes());
        b.extend(2u16.to_le_bytes());
        for v in [0i16, 0, 120, 60] {
            b.extend(v.to_le_bytes());
        }
        b.extend([0, 0, 0, 0]); // no menu, no class
        b.extend(utf16("Hi"));
        b.extend(8u16.to_le_bytes());
        b.extend(utf16("MS Shell Dlg"));
        // OK button
        b.resize(b.len().next_multiple_of(4), 0);
        b.extend((WS_CHILD | WS_VISIBLE | 1).to_le_bytes());
        b.extend(0u32.to_le_bytes());
        for v in [60i16, 40, 50, 14] {
            b.extend(v.to_le_bytes());
        }
        b.extend(1u16.to_le_bytes());
        b.extend([0xFF, 0xFF, 0x80, 0x00]);
        b.extend(utf16("&OK"));
        b.extend(0u16.to_le_bytes());
        // static
        b.resize(b.len().next_multiple_of(4), 0);
        b.extend((WS_CHILD | WS_VISIBLE).to_le_bytes());
        b.extend(0u32.to_le_bytes());
        for v in [7i16, 7, 100, 8] {
            b.extend(v.to_le_bytes());
        }
        b.extend(0xFFFFu16.to_le_bytes());
        b.extend(utf16("Static"));
        b.extend(utf16("Hello"));
        b.extend(0u16.to_le_bytes());
        b
    }

    #[test]
    fn parses_a_classic_template() {
        let d = dialog(&classic()).unwrap();
        assert!(!d.extended);
        assert_eq!(d.title, "Hi");
        assert_eq!((d.cx, d.cy), (120, 60));
        assert_eq!(d.font.as_ref().unwrap().face, "MS Shell Dlg");
        assert_eq!(d.controls.len(), 2);
        assert_eq!(class_name(&d.controls[0].class), "Button");
        assert_eq!(d.controls[0].text, NameOrId::Name("&OK".into()));
        assert_eq!(class_name(&d.controls[1].class), "Static");
        assert_eq!(d.controls[1].id, 0xFFFF);
    }

    #[test]
    fn extended_round_trip() {
        let d = dialog(&classic()).unwrap();
        let ex = write_dialog(&d);
        let back = dialog(&ex).unwrap();
        assert!(back.extended);
        assert_eq!(back.controls, d.controls);
        assert_eq!((back.title, back.style), (d.title, d.style));
    }

    #[test]
    fn mnemonics() {
        assert_eq!(mnemonic("&Save"), ("Save".into(), Some(0)));
        assert_eq!(mnemonic("Fish && &Chips"), ("Fish & Chips".into(), Some(7)));
        assert_eq!(mnemonic("plain"), ("plain".into(), None));
    }

    #[test]
    fn real_dialogs_parse() {
        // comdlg32 ships several classic and extended templates.
        let doc = crate::pe::parse::load(&system_mui("comdlg32.dll")).unwrap();
        let mut n = 0;
        for r in doc.resources.iter().filter(|r| r.kind == "DIALOG") {
            let bytes = &doc.bytes[r.offset.unwrap()..][..r.size as usize];
            let d = dialog(bytes).unwrap_or_else(|e| panic!("{}: {e}", r.name));
            assert!(d.cx >= 0 && d.cy >= 0, "{}", r.name);
            // Writing it out and reading it back loses nothing the preview uses.
            let back = dialog(&write_dialog(&d)).unwrap();
            assert_eq!(back.controls, d.controls, "{}", r.name);
            n += 1;
        }
        assert!(n > 3, "only {n} dialogs");
    }
}
