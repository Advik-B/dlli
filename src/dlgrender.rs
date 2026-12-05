//! Native dialog previews: Windows builds the dialog from its template,
//! off-screen, and we keep a snapshot. The module is loaded as data only, so
//! none of its code runs; the dialog procedure is ours and does nothing.

use std::path::Path;

use crate::pe::res::{self, Dialog, Image, NameOrId};

/// A rendered dialog and what had to change to render it safely.
pub struct Rendered {
    pub image: Image,
    /// Physical pixels per point when it was drawn (the window's DPI / 96).
    pub scale: f32,
    /// Control classes drawn as placeholders: custom ones Windows can't create.
    pub placeholders: Vec<String>,
}

/// Classes Windows provides (user32 and comctl32). Anything else is a custom
/// control from the module (or a class dlli itself registered), so it is
/// swapped for a labelled placeholder instead of being created.
const KNOWN: &[&str] = &[
    "button",
    "edit",
    "static",
    "listbox",
    "scrollbar",
    "combobox",
    "sysListView32",
    "sysTreeView32",
    "sysTabControl32",
    "sysHeader32",
    "sysDateTimePick32",
    "sysMonthCal32",
    "sysIPAddress32",
    "sysLink",
    "sysAnimate32",
    "sysPager",
    "msctls_progress32",
    "msctls_trackbar32",
    "msctls_updown32",
    "msctls_hotkey32",
    "msctls_statusbar32",
    "comboBoxEx32",
    "toolbarWindow32",
    "reBarWindow32",
    "nativeFontCtl",
];

const SS_CENTER: u32 = 0x1;
const SS_CENTERIMAGE: u32 = 0x200;
const SS_SUNKEN: u32 = 0x1000;
const DS_SYSMODAL: u32 = 0x2;
const DS_NOFAILCREATE: u32 = 0x10;
const DS_SETFOREGROUND: u32 = 0x200;
const DS_CONTROL: u32 = 0x400;
const WS_EX_TOPMOST: u32 = 0x8;
const WS_EX_TRANSPARENT: u32 = 0x20;
const WS_EX_TOOLWINDOW: u32 = 0x80;
const WS_EX_APPWINDOW: u32 = 0x4_0000;
const WS_EX_LAYERED: u32 = 0x8_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

/// The template Windows gets: a plain, unowned, never-activated popup.
pub fn sanitize(d: &Dialog) -> (Dialog, Vec<String>) {
    let mut d = d.clone();
    d.style &= !(res::WS_CHILD
        | res::WS_VISIBLE
        | res::WS_DISABLED
        | DS_SYSMODAL
        | DS_SETFOREGROUND
        | DS_CONTROL);
    d.style |= res::WS_POPUP | DS_NOFAILCREATE;
    d.ex_style &= !(WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_APPWINDOW | WS_EX_LAYERED);
    d.ex_style |= WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let placeholders = swap_custom(&mut d);
    (d, placeholders)
}

/// The template for a live preview: a child of dlli's frame window. Its own
/// caption (if any) stays, so it looks as it would, inside a frame that says
/// it is a preview.
pub fn sanitize_live(d: &Dialog) -> (Dialog, Vec<String>) {
    const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
    const WS_EX_CONTROLPARENT: u32 = 0x1_0000;
    let mut d = d.clone();
    d.style &= !(res::WS_POPUP
        | res::WS_VISIBLE
        | res::WS_DISABLED
        | DS_SYSMODAL
        | DS_SETFOREGROUND
        | DS_CONTROL);
    d.style |= res::WS_CHILD | WS_CLIPSIBLINGS | DS_NOFAILCREATE;
    d.ex_style &= !(WS_EX_TOPMOST
        | WS_EX_TRANSPARENT
        | WS_EX_APPWINDOW
        | WS_EX_LAYERED
        | WS_EX_TOOLWINDOW
        | WS_EX_NOACTIVATE);
    // Tab moves between its controls from the frame's message loop.
    d.ex_style |= WS_EX_CONTROLPARENT;
    let placeholders = swap_custom(&mut d);
    (d, placeholders)
}

/// Custom control classes become labelled placeholders, and a private class
/// for the dialog itself is dropped: either would be the module's code (or a
/// class dlli registered, which must never be created from a template).
fn swap_custom(d: &mut Dialog) -> Vec<String> {
    d.class = NameOrId::None;
    let mut placeholders = Vec::new();
    for c in &mut d.controls {
        let class = res::class_name(&c.class);
        if KNOWN.iter().any(|k| k.eq_ignore_ascii_case(&class)) {
            continue;
        }
        if !placeholders.contains(&class) {
            placeholders.push(class.clone());
        }
        c.class = NameOrId::Id(0x82);
        c.style =
            res::WS_CHILD | (c.style & res::WS_VISIBLE) | SS_CENTER | SS_CENTERIMAGE | SS_SUNKEN;
        c.ex_style = 0;
        c.text = NameOrId::Name(class);
    }
    placeholders
}

#[cfg(windows)]
pub fn render(module: &Path, dialog: &Dialog) -> Result<Rendered, String> {
    use std::os::windows::ffi::OsStrExt;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{FreeLibrary, GetLastError, HWND, LPARAM, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmFlush, DwmSetWindowAttribute,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
        RDW_UPDATENOW, RedrawWindow, SelectObject,
    };
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW,
    };
    use windows_sys::Win32::UI::Controls::{INITCOMMONCONTROLSEX, InitCommonControlsEx};
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateDialogIndirectParamW, DLGTEMPLATE, DestroyWindow, DispatchMessageW, GetSystemMetrics,
        GetWindowRect, MSG, PM_REMOVE, PeekMessageW, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
        SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow,
        TranslateMessage,
    };

    const PW_RENDERFULLCONTENT: u32 = 2;

    // One at a time, so stepping through a long list never has dozens of
    // hidden dialogs alive at once.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());

    unsafe extern "system" fn proc(_: HWND, _: u32, _: WPARAM, _: LPARAM) -> isize {
        // FALSE from WM_INITDIALOG: no control gets focus, so the snapshot has
        // no caret or focus rectangle. Nothing else is handled.
        0
    }

    let (template, placeholders) = sanitize(dialog);
    let bytes = res::write_dialog(&template);
    // Templates must be DWORD-aligned in memory.
    let mut aligned = vec![0u32; bytes.len().div_ceil(4)];
    // SAFETY: `aligned` has at least bytes.len() bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(
            bytes.as_ptr(),
            aligned.as_mut_ptr().cast::<u8>(),
            bytes.len(),
        )
    };

    let wide: Vec<u16> = crate::pe::deps::native(module)
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    // SAFETY: plain Win32 calls on handles we own, all on this thread; every
    // handle is released before returning.
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: 0xFFFF,
        };
        InitCommonControlsEx(&icc);
        // As data: icons, bitmaps and menus the dialog names resolve, no code runs.
        let module = LoadLibraryExW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        );
        let hwnd = CreateDialogIndirectParamW(
            module,
            aligned.as_ptr().cast::<DLGTEMPLATE>(),
            std::ptr::null_mut(),
            Some(proc),
            0,
        );
        if hwnd.is_null() {
            let e = GetLastError();
            if !module.is_null() {
                FreeLibrary(module);
            }
            return Err(format!("Windows couldn't build this dialog (error {e})"));
        }

        let square = DWMWCP_DONOTROUND;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&square as *const i32).cast(),
            4,
        );
        let mut rect: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut rect);
        let (w, h) = (
            (rect.right - rect.left).max(1),
            (rect.bottom - rect.top).max(1),
        );
        // Just left of and above the whole desktop: shown, but never on screen.
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN) - w - 64;
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN) - h - 64;
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        let pump = |for_ms: u64| {
            let until = Instant::now() + Duration::from_millis(for_ms);
            let mut msg: MSG = std::mem::zeroed();
            while Instant::now() < until {
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        pump(60);
        RedrawWindow(
            hwnd,
            std::ptr::null(),
            std::ptr::null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN | RDW_UPDATENOW,
        );
        pump(40);

        // The size may have changed with DPI once placed.
        GetWindowRect(hwnd, &mut rect);
        let (w, h) = (
            (rect.right - rect.left).max(1),
            (rect.bottom - rect.top).max(1),
        );
        let scale = GetDpiForWindow(hwnd) as f32 / 96.0;

        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top row first
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        let result = if bmp.is_null() || bits.is_null() {
            Err("couldn't make a bitmap to draw into".to_owned())
        } else {
            let old = SelectObject(dc, bmp);
            let n = (w * h) as usize;
            let bgra = std::slice::from_raw_parts(bits.cast::<u8>(), n * 4);
            // DWM hands back its copy of the window. That copy can be empty
            // (all zero) before DWM draws it, or one flat black for windows it
            // never draws, like borderless child pages held off-screen; the call
            // succeeds either way. A real dialog is never one flat colour, so
            // wait a frame and retry, then have the window paint itself into our
            // DC instead, which doesn't go through DWM.
            let flat = || {
                GdiFlush();
                let px = bgra.as_chunks::<4>().0;
                px.iter().all(|p| p[..3] == px[0][..3])
            };
            let mut ok = false;
            for attempt in 1..=3 {
                DwmFlush();
                if PrintWindow(hwnd, dc, PW_RENDERFULLCONTENT) != 0 && !flat() {
                    ok = true;
                    break;
                }
                pump(20 * attempt);
            }
            if !ok {
                // The window painted itself, so a flat result is what it is:
                // a dialog with no controls really is one colour.
                ok = PrintWindow(hwnd, dc, 0) != 0;
            }
            let rgba: Vec<u8> = bgra
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0], 255])
                .collect();
            SelectObject(dc, old);
            DeleteObject(bmp);
            if ok {
                let about = format!("{}×{} px", w, h);
                Ok(Rendered {
                    image: Image {
                        width: w as usize,
                        height: h as usize,
                        rgba,
                        about,
                    },
                    scale,
                    placeholders,
                })
            } else {
                Err("Windows couldn't draw the dialog".to_owned())
            }
        };
        DeleteDC(dc);
        DestroyWindow(hwnd);
        pump(0);
        if !module.is_null() {
            FreeLibrary(module);
        }
        result
    }
}

#[cfg(not(windows))]
pub fn render(_: &Path, _: &Dialog) -> Result<Rendered, String> {
    Err("native previews need Windows".into())
}

pub const NATIVE: bool = cfg!(windows);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::res::{Control, dialog};

    #[test]
    fn custom_classes_become_placeholders() {
        let mut d = dialog(&res::write_dialog(&Dialog {
            extended: true,
            help_id: 0,
            ex_style: WS_EX_TOPMOST,
            style: res::WS_CHILD | res::WS_VISIBLE,
            x: 0,
            y: 0,
            cx: 100,
            cy: 50,
            menu: NameOrId::None,
            class: NameOrId::Name("MyDialogClass".into()),
            title: String::new(),
            font: None,
            controls: vec![],
        }))
        .unwrap();
        let ctl = |class: NameOrId| Control {
            help_id: 0,
            ex_style: 0,
            style: res::WS_CHILD | res::WS_VISIBLE,
            x: 0,
            y: 0,
            cx: 10,
            cy: 10,
            id: 1,
            class,
            text: NameOrId::None,
        };
        d.controls = vec![
            ctl(NameOrId::Id(0x80)),
            ctl(NameOrId::Name("SysListView32".into())),
            ctl(NameOrId::Name("Window Class".into())),
        ];
        let (s, ph) = sanitize(&d);
        assert_eq!(ph, vec!["Window Class".to_owned()]);
        assert_eq!(s.controls[2].class, NameOrId::Id(0x82));
        assert_eq!(s.controls[1].class, NameOrId::Name("SysListView32".into()));
        assert_eq!(s.class, NameOrId::None);
        assert_eq!(s.style & res::WS_CHILD, 0);
        assert_ne!(s.style & res::WS_POPUP, 0);
        assert_eq!(s.ex_style & WS_EX_TOPMOST, 0);

        // The live variant is a child of our frame, keeps the caption, and
        // swaps the same custom classes.
        d.style = res::WS_POPUP | res::WS_CAPTION | res::WS_VISIBLE;
        let (l, ph) = sanitize_live(&d);
        assert_eq!(ph, vec!["Window Class".to_owned()]);
        assert_eq!(l.style & res::WS_POPUP, 0);
        assert_ne!(l.style & res::WS_CHILD, 0);
        assert_eq!(l.style & res::WS_CAPTION, res::WS_CAPTION);
        assert_eq!(l.style & res::WS_VISIBLE, 0);
        assert_eq!(l.class, NameOrId::None);
        assert_eq!(l.controls[2].class, NameOrId::Id(0x82));
    }

    #[cfg(windows)]
    #[test]
    fn renders_real_dialogs() {
        let path = crate::pe::res::tests::system_mui("comdlg32.dll");
        let doc = crate::pe::parse::load(&path).unwrap();
        let mut drawn = 0;
        for r in doc.resources.iter().filter(|r| r.kind == "DIALOG").take(4) {
            let d = dialog(&doc.bytes[r.offset.unwrap()..][..r.size as usize]).unwrap();
            if d.cx == 0 || d.cy == 0 {
                continue;
            }
            let out = render(&path, &d).unwrap_or_else(|e| panic!("{}: {e}", r.name));
            let px = &out.image.rgba;
            assert_eq!(px.len(), out.image.width * out.image.height * 4);
            // Not one flat colour: something (text, frames) got drawn.
            assert!(
                px.as_chunks::<4>().0.iter().any(|p| p[..] != px[..4]),
                "{} is blank",
                r.name
            );
            drawn += 1;
        }
        assert!(drawn > 0);
    }

    /// A page with no controls is one flat colour, which is also what a
    /// failed capture looks like; it must still come back as a picture.
    #[cfg(windows)]
    #[test]
    fn renders_an_empty_page() {
        let d = Dialog {
            extended: true,
            help_id: 0,
            ex_style: 0,
            style: res::WS_CHILD | DS_CONTROL | res::DS_SETFONT,
            x: 0,
            y: 0,
            cx: 120,
            cy: 60,
            menu: NameOrId::None,
            class: NameOrId::None,
            title: String::new(),
            font: Some(res::Font {
                points: 8,
                weight: 400,
                italic: false,
                charset: 1,
                face: "MS Shell Dlg".into(),
            }),
            controls: vec![],
        };
        let out = render(Path::new(r"C:\Windows\System32\comdlg32.dll"), &d).unwrap();
        assert!(out.image.width > 0 && out.image.height > 0);
    }
}
