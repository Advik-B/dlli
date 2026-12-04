//! Live previews: a dialog or menu, working, in a window of its own, inside
//! a frame dlli draws so nobody mistakes it for the real thing. The module is
//! loaded as data and the dialog procedure is ours, so buttons click, boxes
//! tick, fields take text and menus open, but nothing the module wrote runs.
//!
//! A preview runs in a dlli process of its own (`dlli --preview`, the request
//! on stdin) unless the `isolate_previews` setting is off, when it gets a
//! thread in this one. Apart, a preview that hangs or crashes is only itself.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use egui::Color32;

use crate::pe::res::{self, Dialog, Menu};
use crate::tui::tokens::Palette;

#[cfg(windows)]
mod frame;
#[cfg(windows)]
mod menu;
mod process;

pub use process::{CHILD_FLAG, child_main};

/// The frame's colours, as Win32 COLORREFs (0x00BBGGRR).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    bg: u32,
    bar: u32,
    fg_bar: u32,
    muted: u32,
    accent: u32,
    border: u32,
    badge_bg: u32,
    badge_fg: u32,
    danger: u32,
}

fn colorref(c: Color32) -> u32 {
    c.r() as u32 | (c.g() as u32) << 8 | (c.b() as u32) << 16
}

impl Look {
    pub fn new(p: &Palette) -> Self {
        Self {
            bg: colorref(p.bg),
            bar: colorref(p.bg_bar),
            fg_bar: colorref(p.fg_bar),
            muted: colorref(p.fg_muted),
            accent: colorref(p.accent),
            border: colorref(p.border),
            badge_bg: colorref(p.highlight),
            badge_fg: colorref(p.on_highlight),
            danger: colorref(p.error),
        }
    }

    fn to_array(self) -> [u32; 9] {
        [
            self.bg,
            self.bar,
            self.fg_bar,
            self.muted,
            self.accent,
            self.border,
            self.badge_bg,
            self.badge_fg,
            self.danger,
        ]
    }

    fn from_array(a: [u32; 9]) -> Self {
        let [
            bg,
            bar,
            fg_bar,
            muted,
            accent,
            border,
            badge_bg,
            badge_fg,
            danger,
        ] = a;
        Self {
            bg,
            bar,
            fg_bar,
            muted,
            accent,
            border,
            badge_bg,
            badge_fg,
            danger,
        }
    }
}

/// What the preview shows. A menu is shown in a small dialog made for it,
/// since Windows only draws menu bars on windows.
#[derive(Debug, PartialEq)]
pub enum Content {
    Dialog(Dialog),
    Menu(Menu),
}

#[derive(Debug, PartialEq)]
pub struct Request {
    pub module: PathBuf,
    pub content: Content,
    /// `DIALOG #101`, `MENU #1500`
    pub name: String,
    /// `appverifUI.dll`
    pub file: String,
    pub look: Look,
    /// Where to centre it, in physical pixels (dlli's window centre).
    pub center: Option<(i32, i32)>,
}

impl Request {
    /// One `key=value` per line, for the child's stdin. The dialog or menu
    /// travels as its extended template, in hex.
    fn to_wire(&self) -> Result<String, String> {
        let module = self
            .module
            .to_str()
            .ok_or("the file's path isn't valid Unicode")?;
        let one_line = |s: &str| s.replace(['\r', '\n'], " ");
        let look: Vec<String> = self
            .look
            .to_array()
            .iter()
            .map(|c| format!("{c:06x}"))
            .collect();
        let center = match self.center {
            Some((x, y)) => format!("{x},{y}"),
            None => "none".into(),
        };
        let (kind, bytes) = match &self.content {
            Content::Dialog(d) => ("dialog", res::write_dialog(d)),
            Content::Menu(m) => ("menu", res::write_menu(m)),
        };
        let template: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        Ok(format!(
            "module={}\nname={}\nfile={}\nlook={}\ncenter={center}\nkind={kind}\ntemplate={template}\n",
            one_line(module),
            one_line(&self.name),
            one_line(&self.file),
            look.join(","),
        ))
    }

    fn from_wire(text: &str) -> Result<Self, String> {
        let get = |key: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
                .ok_or(format!("the request has no {key}"))
        };
        let look: Vec<u32> = get("look")?
            .split(',')
            .map(|c| u32::from_str_radix(c, 16))
            .collect::<Result<_, _>>()
            .map_err(|e| format!("bad look: {e}"))?;
        let look = Look::from_array(look.try_into().map_err(|_| "look needs 9 colours")?);
        let center = match get("center")? {
            "none" => None,
            xy => {
                let (x, y) = xy.split_once(',').ok_or("bad center")?;
                Some((
                    x.parse().map_err(|_| "bad center")?,
                    y.parse().map_err(|_| "bad center")?,
                ))
            }
        };
        let hex = get("template")?;
        if hex.len() % 2 != 0 {
            return Err("bad template".into());
        }
        let bytes: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
            .collect::<Result<_, _>>()
            .map_err(|_| "bad template")?;
        let content = match get("kind")? {
            "dialog" => Content::Dialog(res::dialog(&bytes)?),
            "menu" => Content::Menu(res::menu(&bytes)?),
            k => return Err(format!("can't preview a {k}")),
        };
        Ok(Self {
            module: PathBuf::from(get("module")?),
            content,
            name: get("name")?.to_owned(),
            file: get("file")?.to_owned(),
            look,
            center,
        })
    }
}

/// Opens the preview, in a process of its own when `isolate`. The receiver
/// gets one message: whether the window opened.
pub fn open(req: Request, isolate: bool) -> Receiver<Result<(), String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        if isolate {
            process::run(&req, |r| {
                let _ = tx.send(r);
            });
            return;
        }
        #[cfg(windows)]
        frame::run(req, |r| {
            let _ = tx.send(r);
        });
        #[cfg(not(windows))]
        {
            let _ = req;
            let _ = tx.send(Err("live previews need Windows".into()));
        }
    });
    rx
}

/// `s`, cut to `max` as `width` measures it and ending in `…` when cut;
/// empty if not even one character fits. At most one try per character.
#[cfg_attr(not(windows), allow(dead_code))]
fn fit(s: &str, max: i32, width: impl Fn(&str) -> i32) -> String {
    if width(s) <= max {
        return s.to_owned();
    }
    let chars: Vec<char> = s.chars().collect();
    for n in (1..chars.len()).rev() {
        let head: String = chars[..n].iter().collect();
        let cut = format!("{}…", head.trim_end());
        if width(&cut) <= max {
            return cut;
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::res::{Control, NameOrId};

    #[test]
    fn fit_cuts_and_always_ends() {
        let w = |s: &str| s.chars().count() as i32;
        assert_eq!(fit("no DLL code runs here", 30, w), "no DLL code runs here");
        assert_eq!(fit("no DLL code runs here", 10, w), "no DLL co…");
        // a cut that lands on a space doesn't leave "no …"
        assert_eq!(fit("no DLL code", 4, w), "no…");
        assert_eq!(fit("abc", 1, w), "");
        assert_eq!(fit("abc", -5, w), "");
        assert_eq!(fit("", 0, w), "");
    }

    #[test]
    fn requests_survive_the_trip_to_the_child() {
        let req = Request {
            module: PathBuf::from(r"C:\Program Files\Notepad++\notepad++.exe"),
            content: Content::Dialog(Dialog {
                extended: true,
                help_id: 0,
                ex_style: 0,
                style: res::WS_POPUP | res::WS_CAPTION,
                x: 0,
                y: 0,
                cx: 270,
                cy: 240,
                menu: NameOrId::None,
                class: NameOrId::None,
                title: "About\nNotepad++ · é".into(),
                font: None,
                controls: vec![Control {
                    help_id: 0,
                    ex_style: 0,
                    style: res::WS_CHILD | res::WS_VISIBLE | 1,
                    x: 110,
                    y: 220,
                    cx: 50,
                    cy: 14,
                    id: 1,
                    class: NameOrId::Id(0x80),
                    text: NameOrId::Name("&OK".into()),
                }],
            }),
            name: "DIALOG #1700".into(),
            file: "notepad++.exe".into(),
            look: Look::from_array([1, 2, 3, 4, 5, 6, 7, 8, 0xFFFFFF]),
            center: Some((-1200, 400)),
        };
        let back = Request::from_wire(&req.to_wire().unwrap()).unwrap();
        assert_eq!(back, req);

        // A menu goes as MENUEX, so a classic one comes back marked extended.
        let item = |text: &str, id| res::MenuItem {
            text: text.into(),
            id,
            ..Default::default()
        };
        let mut file = item("&File", 0);
        file.items = Some(vec![item("&Open...\tCtrl+O", 100), item("E&xit", 101)]);
        let menu = Menu {
            extended: true,
            items: vec![file, item("&Help", 200)],
        };
        let req = Request {
            content: Content::Menu(menu),
            name: "MENU #1".into(),
            ..req
        };
        assert_eq!(Request::from_wire(&req.to_wire().unwrap()).unwrap(), req);

        // Missing pieces are an error, not a panic.
        assert!(Request::from_wire("module=x\n").is_err());
        assert!(Request::from_wire("").is_err());
    }
}
