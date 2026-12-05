//! Menu templates, classic (MENUITEMTEMPLATE) and extended (MENUEX).

use super::Rd;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct MenuItem {
    /// As written, e.g. `&Open...\tCtrl+O`; [`MenuItem::label`] splits it.
    pub text: String,
    pub id: u32,
    pub separator: bool,
    pub checked: bool,
    /// Checked items show a dot instead of a tick.
    pub radio: bool,
    pub grayed: bool,
    /// Drawn bold: what a double click on the parent would do.
    pub default: bool,
    /// Starts a new column (or, in a bar, a new line).
    pub column_break: bool,
    /// Pushed to the right end of a menu bar (help menus).
    pub right: bool,
    /// The program draws it; the template has no text worth showing.
    pub owner_draw: bool,
    /// A submenu, for items that open one.
    pub items: Option<Vec<MenuItem>>,
}

impl MenuItem {
    /// The text and the shortcut shown at the right edge (after a tab).
    pub fn label(&self) -> (&str, &str) {
        self.text.split_once('\t').unwrap_or((&self.text, ""))
    }

    /// Its type flags (`MFT_*`), as MENUEX and MENUITEMINFO take them.
    pub fn mft(&self) -> u32 {
        [
            (self.separator, MFT_SEPARATOR),
            (self.radio, MFT_RADIOCHECK),
            (self.column_break, MFT_MENUBARBREAK),
            (self.right, MFT_RIGHTJUSTIFY),
            (self.owner_draw, MFT_OWNERDRAW),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .fold(0, |f, (_, bit)| f | bit)
    }

    /// Its state flags (`MFS_*`).
    pub fn mfs(&self) -> u32 {
        [
            (self.checked, MFS_CHECKED),
            (self.grayed, MFS_GRAYED),
            (self.default, MFS_DEFAULT),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .fold(0, |f, (_, bit)| f | bit)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub extended: bool,
    pub items: Vec<MenuItem>,
}

impl Menu {
    /// Every item, depth first, with its depth.
    pub fn walk(&self) -> Vec<(usize, &MenuItem)> {
        fn go<'a>(items: &'a [MenuItem], depth: usize, out: &mut Vec<(usize, &'a MenuItem)>) {
            for it in items {
                out.push((depth, it));
                if let Some(sub) = &it.items {
                    go(sub, depth + 1, out);
                }
            }
        }
        let mut out = Vec::new();
        go(&self.items, 0, &mut out);
        out
    }
}

// Classic item flags.
const MF_GRAYED: u16 = 0x1;
const MF_DISABLED: u16 = 0x2;
const MF_CHECKED: u16 = 0x8;
const MF_POPUP: u16 = 0x10;
const MF_MENUBARBREAK: u16 = 0x20;
const MF_MENUBREAK: u16 = 0x40;
const MF_END: u16 = 0x80;
const MF_OWNERDRAW: u16 = 0x100;
const MF_SEPARATOR: u16 = 0x800;
const MF_HELP: u16 = 0x4000;

// Extended types and states.
const MFT_MENUBARBREAK: u32 = 0x20;
const MFT_MENUBREAK: u32 = 0x40;
const MFT_OWNERDRAW: u32 = 0x100;
const MFT_RADIOCHECK: u32 = 0x200;
const MFT_SEPARATOR: u32 = 0x800;
const MFT_RIGHTJUSTIFY: u32 = 0x4000;
const MFS_GRAYED: u32 = 0x3;
const MFS_CHECKED: u32 = 0x8;
const MFS_DEFAULT: u32 = 0x1000;

/// Deeper than any real menu; stops a malformed one recursing forever.
const MAX_DEPTH: usize = 16;
const MAX_ITEMS: usize = 10_000;

/// Parses a `MENU` resource.
pub fn menu(b: &[u8]) -> Result<Menu, String> {
    let mut r = Rd {
        what: "menu template",
        b,
        at: 0,
    };
    let version = r.u16()?;
    let offset = r.u16()? as usize;
    let mut count = 0;
    match version {
        0 => {
            r.at = 4 + offset;
            Ok(Menu {
                extended: false,
                items: classic(&mut r, 0, &mut count)?,
            })
        }
        1 => {
            // The offset counts from the end of its own field.
            r.at = 4 + offset;
            Ok(Menu {
                extended: true,
                items: extended(&mut r, 0, &mut count)?,
            })
        }
        v => Err(format!("unknown menu template version {v}")),
    }
}

fn guard(depth: usize, count: &mut usize) -> Result<(), String> {
    *count += 1;
    if depth > MAX_DEPTH {
        return Err("menus nested too deep".into());
    }
    if *count > MAX_ITEMS {
        return Err("too many menu items".into());
    }
    Ok(())
}

fn classic(r: &mut Rd, depth: usize, count: &mut usize) -> Result<Vec<MenuItem>, String> {
    let mut items = Vec::new();
    loop {
        guard(depth, count)?;
        let flags = r.u16()?;
        let id = if flags & MF_POPUP == 0 {
            r.u16()? as u32
        } else {
            0
        };
        let text = r.sz()?;
        let sub = if flags & MF_POPUP != 0 {
            Some(classic(r, depth + 1, count)?)
        } else {
            None
        };
        items.push(MenuItem {
            // `MENUITEM SEPARATOR` compiles to no flags, no id and no text.
            separator: flags & MF_SEPARATOR != 0
                || (flags & !MF_END == 0 && id == 0 && text.is_empty() && sub.is_none()),
            checked: flags & MF_CHECKED != 0,
            grayed: flags & (MF_GRAYED | MF_DISABLED) != 0,
            column_break: flags & (MF_MENUBREAK | MF_MENUBARBREAK) != 0,
            right: flags & MF_HELP != 0,
            owner_draw: flags & MF_OWNERDRAW != 0,
            text,
            id,
            items: sub,
            ..Default::default()
        });
        if flags & MF_END != 0 {
            return Ok(items);
        }
    }
}

fn extended(r: &mut Rd, depth: usize, count: &mut usize) -> Result<Vec<MenuItem>, String> {
    let mut items = Vec::new();
    loop {
        guard(depth, count)?;
        r.align4();
        let kind = r.u32()?;
        let state = r.u32()?;
        let id = r.u32()?;
        let flags = r.u16()?;
        let text = r.sz()?;
        let sub = if flags & 0x01 != 0 {
            r.align4();
            let _help_id = r.u32()?;
            Some(extended(r, depth + 1, count)?)
        } else {
            None
        };
        items.push(MenuItem {
            separator: kind & MFT_SEPARATOR != 0,
            checked: state & MFS_CHECKED != 0,
            radio: kind & MFT_RADIOCHECK != 0,
            grayed: state & MFS_GRAYED != 0,
            default: state & MFS_DEFAULT != 0,
            column_break: kind & (MFT_MENUBREAK | MFT_MENUBARBREAK) != 0,
            right: kind & MFT_RIGHTJUSTIFY != 0,
            owner_draw: kind & MFT_OWNERDRAW != 0,
            text,
            id,
            items: sub,
        });
        if flags & 0x80 != 0 {
            return Ok(items);
        }
    }
}

/// Writes `m` as a MENUEX template, to hand it to a preview process.
pub fn write_menu(m: &Menu) -> Vec<u8> {
    fn items(b: &mut Vec<u8>, list: &[MenuItem]) {
        for (n, it) in list.iter().enumerate() {
            b.resize(b.len().next_multiple_of(4), 0);
            b.extend(it.mft().to_le_bytes());
            b.extend(it.mfs().to_le_bytes());
            b.extend(it.id.to_le_bytes());
            let last = if n + 1 == list.len() { 0x80 } else { 0 };
            b.extend((it.items.is_some() as u16 | last).to_le_bytes());
            b.extend(
                it.text
                    .encode_utf16()
                    .chain([0])
                    .flat_map(|u| u.to_le_bytes()),
            );
            if let Some(sub) = &it.items {
                b.resize(b.len().next_multiple_of(4), 0);
                b.extend(0u32.to_le_bytes()); // help id
                items(b, sub);
            }
        }
    }
    let mut b = vec![1, 0, 4, 0, 0, 0, 0, 0];
    items(&mut b, &m.items);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::res::tests::{system_mui, utf16};

    #[test]
    fn menus_survive_being_written_out() {
        for m in [
            menu(&classic_bytes()).unwrap(),
            menu(&write_menu(&menu(&classic_bytes()).unwrap())).unwrap(),
        ] {
            let back = menu(&write_menu(&m)).unwrap();
            assert!(back.extended);
            assert_eq!(back.items, m.items);
        }
        // And every menu regedit has, classic and extended alike.
        let doc = crate::pe::parse::load(&system_mui("regedit.exe")).unwrap();
        for r in doc.resources.iter().filter(|r| r.kind == "MENU") {
            let m = menu(&doc.bytes[r.offset.unwrap()..][..r.size as usize]).unwrap();
            assert_eq!(menu(&write_menu(&m)).unwrap().items, m.items, "{}", r.name);
        }
    }

    /// File (Open… ctrl+O, a separator, a ticked Exit) and a greyed Help.
    fn classic_bytes() -> Vec<u8> {
        let mut b = vec![0, 0, 0, 0];
        b.extend(MF_POPUP.to_le_bytes());
        b.extend(utf16("&File"));
        b.extend(0u16.to_le_bytes());
        b.extend(100u16.to_le_bytes());
        b.extend(utf16("&Open...\tCtrl+O"));
        b.extend([0, 0, 0, 0]); // separator: no flags, id 0
        b.extend([0, 0]);
        b.extend((MF_END | MF_CHECKED).to_le_bytes());
        b.extend(101u16.to_le_bytes());
        b.extend(utf16("E&xit"));
        b.extend((MF_POPUP | MF_END | MF_GRAYED).to_le_bytes());
        b.extend(utf16("&Help"));
        b.extend(MF_END.to_le_bytes());
        b.extend(200u16.to_le_bytes());
        b.extend(utf16("&About"));
        b
    }

    #[test]
    fn parses_a_classic_menu() {
        let m = menu(&classic_bytes()).unwrap();
        assert!(!m.extended);
        assert_eq!(m.items.len(), 2);
        let file = m.items[0].items.as_ref().unwrap();
        assert_eq!(file.len(), 3);
        assert_eq!(file[0].label(), ("&Open...", "Ctrl+O"));
        assert_eq!(file[0].id, 100);
        assert!(file[1].separator);
        assert!(file[2].checked && !file[2].separator);
        assert!(m.items[1].grayed);
        assert_eq!(m.items[1].items.as_ref().unwrap()[0].id, 200);
        assert_eq!(m.walk().len(), 6);
    }

    #[test]
    fn parses_an_extended_menu() {
        let item = |b: &mut Vec<u8>, kind: u32, state: u32, id: u32, flags: u16, text: &str| {
            b.resize(b.len().next_multiple_of(4), 0);
            b.extend(kind.to_le_bytes());
            b.extend(state.to_le_bytes());
            b.extend(id.to_le_bytes());
            b.extend(flags.to_le_bytes());
            b.extend(utf16(text));
        };
        let mut b = vec![1, 0, 4, 0, 0, 0, 0, 0];
        item(&mut b, 0, 0, 0, 0x81, "&View");
        b.resize(b.len().next_multiple_of(4), 0);
        b.extend(0u32.to_le_bytes()); // help id
        item(
            &mut b,
            MFT_RADIOCHECK,
            MFS_CHECKED | MFS_DEFAULT,
            7,
            0,
            "&Large",
        );
        item(&mut b, MFT_SEPARATOR, 0, 0, 0, "");
        item(&mut b, 0, MFS_GRAYED, 8, 0x80, "&Small");
        let m = menu(&b).unwrap();
        assert!(m.extended);
        let view = m.items[0].items.as_ref().unwrap();
        assert!(view[0].radio && view[0].checked && view[0].default);
        assert!(view[1].separator);
        assert!(view[2].grayed && view[2].id == 8);
    }

    #[test]
    fn broken_menus_are_errors() {
        assert!(menu(&[]).is_err());
        assert!(menu(&[0, 0, 0, 0, 0x10, 0]).is_err());
        // A popup that never ends.
        let mut b = vec![0, 0, 0, 0];
        for _ in 0..40 {
            b.extend(MF_POPUP.to_le_bytes());
            b.extend(utf16("x"));
        }
        assert!(menu(&b).is_err());
    }

    #[test]
    fn real_menus_parse() {
        let doc = crate::pe::parse::load(&system_mui("regedit.exe")).unwrap();
        let mut n = 0;
        for r in doc.resources.iter().filter(|r| r.kind == "MENU") {
            let m = menu(&doc.bytes[r.offset.unwrap()..][..r.size as usize])
                .unwrap_or_else(|e| panic!("{}: {e}", r.name));
            assert!(!m.items.is_empty(), "{}", r.name);
            n += 1;
        }
        assert!(n > 0);
    }
}
