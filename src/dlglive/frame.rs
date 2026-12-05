//! The preview window itself: dlli's frame (a title bar with a `preview`
//! badge, the resource and the file, and what the last button would have
//! done) around the dialog, which Windows builds as a child of it. Its own
//! message loop runs `IsDialogMessage` so Tab, arrows, Enter and mnemonics
//! behave.

use std::os::windows::ffi::OsStrExt;
use std::sync::Once;

use windows_sys::Win32::Foundation::{
    FreeLibrary, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    AddFontMemResourceEx, BeginPaint, CLEARTYPE_QUALITY, CreateFontW, CreateSolidBrush,
    DEFAULT_CHARSET, DeleteObject, EndPaint, FillRect, GetMonitorInfoW, GetTextExtentPoint32W, HDC,
    HFONT, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, PAINTSTRUCT,
    ScreenToClient, SelectObject, SetBkMode, SetTextColor, TRANSPARENT, TextOutW,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleW, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW,
};
use windows_sys::Win32::UI::Controls::{INITCOMMONCONTROLSEX, InitCommonControlsEx, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DROPSHADOW, CreateDialogIndirectParamW, CreateWindowExW, DLGTEMPLATE, DefWindowProcW,
    DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMenu, GetMessageW, GetParent,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextW, HMENU, HTCAPTION, HTCLIENT, IDC_ARROW,
    IsDialogMessageW, LoadCursorW, MF_POPUP, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
    SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE, SC_SIZE, SW_SHOW, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SendMessageW, SetDlgItemTextW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_INITDIALOG, WM_LBUTTONUP, WM_MENUCOMMAND,
    WM_MENUSELECT, WM_MOUSEMOVE, WM_MOVE, WM_NCACTIVATE, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
    WM_PAINT, WM_SETFOCUS, WM_SYSCOMMAND, WNDCLASSEXW, WS_CLIPCHILDREN, WS_POPUP,
};

use super::menu::{HOVER, attach_menu, describe, menu_dialog};
use super::{Content, Look, Request, fit};
use crate::dlgrender::sanitize_live;
use crate::pe::res;

const CLASS: &str = "dlli.preview";
const RELAYOUT: u32 = WM_APP + 1;

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

struct Host {
    look: Look,
    name: String,
    file: String,
    /// What the last button press would have done, or a hint.
    event: String,
    /// The dialog: a child of the frame, or for a menu a window of its own
    /// that the frame owns (menu bars only go on top-level windows).
    dlg: HWND,
    owned: bool,
    font: HFONT,
    bold: HFONT,
    scale: f32,
    active: bool,
    /// The owned dialog has focus, which counts as the frame having it.
    content_active: bool,
    hover_close: bool,
    tracking: bool,
}

impl Host {
    fn cell(&self) -> (i32, i32) {
        (
            (9.0 * self.scale).round() as i32,
            (18.0 * self.scale).round() as i32,
        )
    }
    /// Title bar height and the gap around the dialog.
    fn metrics(&self) -> (i32, i32) {
        let (cw, ch) = self.cell();
        (ch, (cw / 2).max(4))
    }
    fn close_rect(&self, w: i32) -> RECT {
        let (cw, ch) = self.cell();
        RECT {
            left: w - 3 * cw,
            top: 0,
            right: w,
            bottom: ch,
        }
    }
    unsafe fn fonts(&mut self) {
        unsafe {
            for f in [self.font, self.bold] {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
            let face = wide("JetBrains Mono");
            let px = -(15.0 * self.scale).round() as i32;
            let make = |weight| {
                CreateFontW(
                    px,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    CLEARTYPE_QUALITY as u32,
                    0,
                    face.as_ptr(),
                )
            };
            self.font = make(400);
            self.bold = make(700);
        }
    }
}

unsafe fn host<'a>(hwnd: HWND) -> Option<&'a mut Host> {
    unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Host).as_mut() }
}

fn point(lp: LPARAM) -> POINT {
    POINT {
        x: (lp & 0xFFFF) as i16 as i32,
        y: ((lp >> 16) & 0xFFFF) as i16 as i32,
    }
}

fn inside(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

unsafe fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetWindowRect(hwnd, &mut r) };
    (r.right - r.left, r.bottom - r.top)
}

/// Puts the dialog in the frame, under the title bar. An owned one is placed
/// on screen, so this runs again whenever the frame moves.
unsafe fn place(hwnd: HWND, h: &Host) {
    unsafe {
        let (bar, gap) = h.metrics();
        let (mut x, mut y) = (gap, bar + gap);
        if h.owned {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut r);
            (x, y) = (r.left + x, r.top + y);
        }
        SetWindowPos(
            h.dlg,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Sizes the frame around the dialog; `at` moves its top-left corner.
unsafe fn layout(hwnd: HWND, h: &Host, at: Option<(i32, i32)>) {
    unsafe {
        let (dw, dh) = client_size(h.dlg);
        let (bar, gap) = h.metrics();
        let (w, ht) = (dw + 2 * gap, dh + bar + 2 * gap);
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        match at {
            Some((x, y)) => SetWindowPos(hwnd, std::ptr::null_mut(), x, y, w, ht, flags),
            None => {
                let mut r: RECT = std::mem::zeroed();
                GetWindowRect(hwnd, &mut r);
                SetWindowPos(hwnd, std::ptr::null_mut(), r.left, r.top, w, ht, flags)
            }
        };
        place(hwnd, h);
        InvalidateRect(hwnd, std::ptr::null(), 1);
    }
}

unsafe fn text(dc: HDC, x: i32, bar: i32, s: &str, color: u32) -> i32 {
    unsafe {
        let w: Vec<u16> = s.encode_utf16().collect();
        let mut size = std::mem::zeroed();
        GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut size);
        SetTextColor(dc, color);
        TextOutW(dc, x, (bar - size.cy) / 2, w.as_ptr(), w.len() as i32);
        x + size.cx
    }
}

unsafe fn measure(dc: HDC, s: &str) -> i32 {
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut size = unsafe { std::mem::zeroed() };
    unsafe { GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut size) };
    size.cx
}

unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    unsafe {
        let b = CreateSolidBrush(color);
        FillRect(dc, &r, b);
        DeleteObject(b);
    }
}

unsafe fn paint(hwnd: HWND, h: &Host) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        let (w, ht) = client_size(hwnd);
        let (cw, _) = h.cell();
        let (bar, _) = h.metrics();
        let l = h.look;
        fill(
            dc,
            RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: ht,
            },
            l.bg,
        );
        fill(
            dc,
            RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: bar,
            },
            l.bar,
        );
        SetBkMode(dc, TRANSPARENT as i32);

        // The badge first: this is dlli showing a dialog, not the dialog.
        SelectObject(dc, h.bold);
        let badge = " preview ";
        let bw = measure(dc, badge);
        fill(
            dc,
            RECT {
                left: cw,
                top: 0,
                right: cw + bw,
                bottom: bar,
            },
            l.badge_bg,
        );
        let mut x = text(dc, cw, bar, badge, l.badge_fg) + cw;
        SelectObject(dc, h.font);
        x = text(dc, x, bar, &h.name, l.fg_bar);

        let close = h.close_rect(w);
        if h.hover_close {
            fill(dc, close, l.danger);
        }
        let xw = measure(dc, "×");
        let cx = close.left + (close.right - close.left - xw) / 2;
        text(
            dc,
            cx,
            bar,
            "×",
            if h.hover_close { l.badge_fg } else { l.fg_bar },
        );

        // The last event, right-aligned. It says nothing real happened, so
        // it beats the file name for room, and is cut short only if it must.
        let right = close.left - cw;
        let event = fit(&h.event, right - x - cw, |s| measure(dc, s));
        let ex = right - measure(dc, &event);
        let file = format!(" · {}", h.file);
        if x + measure(dc, &file) + 2 * cw <= ex {
            text(dc, x, bar, &file, l.muted);
        }
        text(dc, ex, bar, &event, l.muted);

        // A frame line around it all; accent while it has focus, like dlli's own.
        let line = ((1.5 * h.scale).round() as i32).max(1);
        let c = if h.active || h.content_active {
            l.accent
        } else {
            l.border
        };
        for r in [
            RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: line,
            },
            RECT {
                left: 0,
                top: ht - line,
                right: w,
                bottom: ht,
            },
            RECT {
                left: 0,
                top: 0,
                right: line,
                bottom: ht,
            },
            RECT {
                left: w - line,
                top: 0,
                right: w,
                bottom: ht,
            },
        ] {
            fill(dc, r, c);
        }
        EndPaint(hwnd, &ps);
    }
}

unsafe fn redraw_bar(hwnd: HWND, h: &Host) {
    let (w, _) = unsafe { client_size(hwnd) };
    let (bar, _) = h.metrics();
    let r = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: bar,
    };
    unsafe { InvalidateRect(hwnd, &r, 0) };
}

unsafe extern "system" fn frame_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(h) = host(hwnd) else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                paint(hwnd, h);
                0
            }
            WM_NCHITTEST => {
                let mut p = point(lp);
                ScreenToClient(hwnd, &mut p);
                let (w, _) = client_size(hwnd);
                let (bar, _) = h.metrics();
                if p.y < bar && !inside(&h.close_rect(w), p) {
                    HTCAPTION as LRESULT
                } else {
                    HTCLIENT as LRESULT
                }
            }
            // Fixed size: no maximise from a double click or Win+Up.
            WM_NCLBUTTONDBLCLK => 0,
            WM_SYSCOMMAND if matches!(wp as u32 & 0xFFF0, SC_MAXIMIZE | SC_SIZE) => 0,
            WM_MOUSEMOVE => {
                let (w, _) = client_size(hwnd);
                let over = inside(&h.close_rect(w), point(lp));
                if !h.tracking {
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut t);
                    h.tracking = true;
                }
                if over != h.hover_close {
                    h.hover_close = over;
                    redraw_bar(hwnd, h);
                }
                0
            }
            WM_MOUSELEAVE => {
                h.tracking = false;
                if h.hover_close {
                    h.hover_close = false;
                    redraw_bar(hwnd, h);
                }
                0
            }
            WM_LBUTTONUP => {
                let (w, _) = client_size(hwnd);
                if inside(&h.close_rect(w), point(lp)) {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
                0
            }
            // A child's caption only looks active when told so. An owned
            // dialog keeps its own state: the frame goes inactive whenever
            // it takes focus, and must not grey out its menu bar.
            WM_NCACTIVATE => {
                if !h.owned {
                    SendMessageW(h.dlg, WM_NCACTIVATE, wp, 0);
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_MOVE if h.owned => {
                place(hwnd, h);
                0
            }
            WM_ACTIVATE => {
                h.active = (wp & 0xFFFF) as u32 != WA_INACTIVE;
                if !h.owned {
                    SendMessageW(h.dlg, WM_NCACTIVATE, h.active as usize, 0);
                }
                redraw_bar(hwnd, h);
                if h.active {
                    SetFocus(h.dlg);
                }
                0
            }
            WM_SETFOCUS => {
                SetFocus(h.dlg);
                0
            }
            WM_DPICHANGED => {
                h.scale = (wp & 0xFFFF) as f32 / 96.0;
                h.fonts();
                let r = &*(lp as *const RECT);
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                // The dialog rescales itself; fit around it once it has.
                PostMessageW(hwnd, RELAYOUT, 0, 0);
                0
            }
            RELAYOUT => {
                layout(hwnd, h, None);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Ours, not the module's: lets the controls work and reports what the
/// buttons would have done.
unsafe extern "system" fn dialog_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    unsafe {
        match msg {
            WM_INITDIALOG => 1,
            // It stays where the frame put it, at its own size.
            WM_SYSCOMMAND => matches!(
                wp as u32 & 0xFFF0,
                SC_MOVE | SC_SIZE | SC_MINIMIZE | SC_MAXIMIZE
            ) as isize,
            // The rest is for a menu's dialog, which is a window of its own.
            WM_ACTIVATE => {
                if let Some(h) = host(GetParent(hwnd)) {
                    h.content_active = (wp & 0xFFFF) as u32 != WA_INACTIVE;
                    redraw_bar(GetParent(hwnd), h);
                }
                0
            }
            // Alt+F4 there closes the preview.
            WM_CLOSE => {
                PostMessageW(GetParent(hwnd), WM_CLOSE, 0, 0);
                1
            }
            WM_MENUSELECT => {
                let (item, flags) = ((wp & 0xFFFF) as u32, ((wp >> 16) & 0xFFFF) as u32);
                // lp is 0 when the menu closes; the last line stays.
                if lp != 0
                    && let Some(line) = describe(lp as HMENU, item, flags & MF_POPUP != 0)
                {
                    SetDlgItemTextW(hwnd, HOVER as i32, wide(&line).as_ptr());
                }
                1
            }
            // An item was chosen (by position, from MNS_NOTIFYBYPOS).
            WM_MENUCOMMAND => {
                let frame = GetParent(hwnd);
                if let Some(h) = host(frame)
                    && let Some(line) = describe(lp as HMENU, wp as u32, true)
                {
                    h.event = line;
                    redraw_bar(frame, h);
                }
                1
            }
            // Enter and Esc in a menu's dialog: no buttons to press.
            WM_COMMAND if lp == 0 && !GetMenu(hwnd).is_null() => 1,
            WM_COMMAND => {
                let (id, code) = (wp & 0xFFFF, (wp >> 16) & 0xFFFF);
                let frame = GetParent(hwnd);
                // 0 is BN_CLICKED (and menus, accelerators, Enter and Esc).
                if code == 0
                    && let Some(h) = host(frame)
                {
                    let mut buf = [0u16; 128];
                    let n = if lp != 0 {
                        GetWindowTextW(lp as HWND, buf.as_mut_ptr(), buf.len() as i32)
                    } else {
                        0
                    };
                    let (label, _) = res::mnemonic(&String::from_utf16_lossy(&buf[..n as usize]));
                    let tail = match id {
                        1 => "IDOK, would close".to_owned(),
                        2 => "IDCANCEL, would close".to_owned(),
                        _ => format!("id {id}"),
                    };
                    h.event = if label.is_empty() {
                        tail
                    } else {
                        format!("\"{label}\" · {tail}")
                    };
                    redraw_bar(frame, h);
                }
                1
            }
            _ => 0,
        }
    }
}

fn register() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        // Private to dlli: the frame's title bar uses the app's own face.
        for ttf in [
            &include_bytes!(concat!(env!("OUT_DIR"), "/JetBrainsMono-Regular-plain.ttf"))[..],
            &include_bytes!(concat!(env!("OUT_DIR"), "/JetBrainsMono-Bold-plain.ttf"))[..],
        ] {
            let n = 0u32;
            AddFontMemResourceEx(ttf.as_ptr().cast(), ttf.len() as u32, std::ptr::null(), &n);
        }
        let name = wide(CLASS);
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(frame_proc),
            hInstance: GetModuleHandleW(std::ptr::null()),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&class);
        // RegisterClassExW copies the name; `name` may go.
    });
}

/// Shows the preview and runs it until it closes. `opened` hears, once,
/// whether the window came up.
pub fn run(req: Request, opened: impl FnOnce(Result<(), String>)) {
    let (template, placeholders, menu) = match &req.content {
        Content::Dialog(d) => {
            let (t, p) = sanitize_live(d);
            (t, p, None)
        }
        Content::Menu(m) => (menu_dialog(), Vec::new(), Some(&m.items)),
    };
    let bytes = res::write_dialog(&template);
    let mut aligned = vec![0u32; bytes.len().div_ceil(4)];
    // SAFETY: `aligned` holds at least bytes.len() bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(
            bytes.as_ptr(),
            aligned.as_mut_ptr().cast::<u8>(),
            bytes.len(),
        )
    };
    register();

    // SAFETY: Win32 calls on windows this thread owns. `host` outlives the
    // windows: it's freed only after the message loop ends.
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: 0xFFFF,
        };
        InitCommonControlsEx(&icc);
        // A dialog's template can name the module's own images and icons; a
        // menu's dialog is ours, so the module isn't needed for it.
        let path: Vec<u16> = crate::pe::deps::native(&req.module)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        let module = if menu.is_none() {
            LoadLibraryExW(
                path.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
            )
        } else {
            std::ptr::null_mut()
        };

        let class = wide(CLASS);
        let title = wide(&format!("dlli preview · {} · {}", req.name, req.file));
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            100,
            100,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            opened(Err(format!(
                "couldn't make a window (error {})",
                GetLastError()
            )));
            if !module.is_null() {
                FreeLibrary(module);
            }
            return;
        }
        let event = if placeholders.is_empty() {
            "no DLL code runs here".to_owned()
        } else {
            format!("no DLL code runs · boxes for {}", placeholders.join(", "))
        };
        let host = Box::into_raw(Box::new(Host {
            look: req.look,
            name: req.name,
            file: req.file,
            event,
            dlg: std::ptr::null_mut(),
            owned: menu.is_some(),
            font: std::ptr::null_mut(),
            bold: std::ptr::null_mut(),
            scale: GetDpiForWindow(hwnd) as f32 / 96.0,
            active: true,
            content_active: false,
            hover_close: false,
            tracking: false,
        }));
        (*host).fonts();

        let dlg = CreateDialogIndirectParamW(
            if module.is_null() {
                GetModuleHandleW(std::ptr::null())
            } else {
                module
            },
            aligned.as_ptr().cast::<DLGTEMPLATE>(),
            hwnd,
            Some(dialog_proc),
            0,
        );
        if dlg.is_null() {
            let e = GetLastError();
            DestroyWindow(hwnd);
            drop(Box::from_raw(host));
            if !module.is_null() {
                FreeLibrary(module);
            }
            opened(Err(format!(
                "Windows couldn't build this dialog (error {e})"
            )));
            return;
        }
        (*host).dlg = dlg;
        if let Some(items) = menu {
            attach_menu(dlg, items, (*host).scale);
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, host as _);
        let square = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&square as *const i32).cast(),
            4,
        );

        // Centred on dlli (or the cursor's screen), kept inside the work area.
        layout(hwnd, &*host, None);
        let (w, ht) = client_size(hwnd);
        let mut c = POINT { x: 0, y: 0 };
        match req.center {
            Some((x, y)) => c = POINT { x, y },
            None => {
                GetCursorPos(&mut c);
            }
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(c, MONITOR_DEFAULTTONEAREST), &mut mi);
        let wa = mi.rcWork;
        let x = (c.x - w / 2).clamp(wa.left, (wa.right - w).max(wa.left));
        let y = (c.y - ht / 2).clamp(wa.top, (wa.bottom - ht).max(wa.top));
        layout(hwnd, &*host, Some((x, y)));

        // The frame first: an owned dialog is shown above it.
        ShowWindow(hwnd, SW_SHOW);
        ShowWindow(dlg, SW_SHOW);
        if menu.is_some() {
            SetForegroundWindow(dlg);
        } else {
            SetForegroundWindow(hwnd);
            SendMessageW(dlg, WM_NCACTIVATE, 1, 0);
        }
        opened(Ok(()));

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(dlg, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let host = Box::from_raw(host);
        for f in [host.font, host.bold] {
            DeleteObject(f);
        }
        if !module.is_null() {
            FreeLibrary(module);
        }
    }
}
