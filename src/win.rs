//! Native window behaviour for our custom title bar on Windows.
//!
//! winit's undecorated window keeps `WS_CAPTION | WS_SIZEBOX`, so Aero Snap and
//! the DWM shadow survive; what it lacks is non-client hit-testing. We wrap its
//! window procedure and answer `WM_NCHITTEST` from rects the title bar publishes
//! each frame:
//!
//! - over our maximise button: `HTMAXBUTTON`, which is what makes Windows 11
//!   show the Snap Layouts flyout on hover. Windows then sends the clicks as
//!   non-client messages, so we track hover/press ourselves and toggle on release.
//! - over empty title-bar cells: `HTCAPTION` (drag, edge snap, double-click,
//!   system menu on right-click).
//! - along the edges: `HTLEFT` … `HTBOTTOMRIGHT` for native resizing.
//!
//! dlli's own window is set up by [`install`]; other windows with this title
//! bar (the Call window) by [`adopt`]. Each keeps its own rects and button state.

use egui::Rect;

/// What the title bar tells the window procedure, in physical client pixels.
#[derive(Clone, Debug)]
pub struct Hits {
    pub caption: Rect,
    pub max_button: Rect,
    /// Interactive things inside the caption (menus, other buttons).
    pub no_drag: Vec<Rect>,
}

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;
    use std::sync::{
        LazyLock, Mutex, OnceLock,
        atomic::{AtomicIsize, Ordering},
    };

    use egui::{Pos2, Rect};
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{
                DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE,
                DWMWCP_DONOTROUND, DWMWCP_ROUND, DwmSetWindowAttribute,
            },
            Gdi::{
                ClientToScreen, CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject,
                RGN_OR, ScreenToClient, SetWindowRgn,
            },
        },
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
                VK_LBUTTON, VK_RBUTTON,
            },
            WindowsAndMessaging::*,
        },
    };

    use super::Hits;

    /// What one window with our title bar knows.
    struct WinState {
        hits: Option<Hits>,
        /// Over the maximise button, as Windows tells us.
        hover: bool,
        /// The maximise button is held down.
        pressed: bool,
        /// The border colour last set, as a COLORREF.
        border: u32,
    }

    static WINS: LazyLock<Mutex<HashMap<isize, WinState>>> = LazyLock::new(Default::default);
    /// winit's window procedure, the same for every window it makes.
    static ORIGINAL: AtomicIsize = AtomicIsize::new(0);
    static CTX: OnceLock<egui::Context> = OnceLock::new();

    /// Sets up dlli's own window.
    pub fn install(hwnd: isize, ctx: egui::Context) {
        let _ = CTX.set(ctx);
        HWND_VAL.store(hwnd, Ordering::Relaxed);
        subclass(hwnd as HWND);
    }

    /// Sets up another of our windows with this title bar, found by its
    /// title. Returns its handle; calling it again for the same window is fine.
    pub fn adopt(title: &str) -> Option<isize> {
        let h = find_window(title)?;
        subclass(h);
        Some(h as isize)
    }

    /// Rounded corners and our window procedure, once per window.
    fn subclass(hwnd: HWND) {
        let mut wins = WINS.lock().unwrap_or_else(|e| e.into_inner());
        wins.retain(|&h, _| unsafe { IsWindow(h as HWND) } != 0);
        if wins.contains_key(&(hwnd as isize)) {
            return;
        }
        wins.insert(
            hwnd as isize,
            WinState {
                hits: None,
                hover: false,
                pressed: false,
                border: u32::MAX,
            },
        );
        drop(wins);
        unsafe {
            let pref = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &pref as *const _ as *const _,
                std::mem::size_of_val(&pref) as u32,
            );
            let old = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, wndproc as *const () as _);
            ORIGINAL.store(old as isize, Ordering::SeqCst);
            set_icons(hwnd, GetDpiForWindow(hwnd));
        }
    }

    /// The exe's own icon (built from assets/dlli.svg) on the window, at the
    /// sizes Windows draws it for this DPI. Windows would pick the nearest
    /// image of a single size and scale it, which blurs pixel art.
    fn set_icons(hwnd: HWND, dpi: u32) {
        static ICONS: LazyLock<Mutex<HashMap<i32, isize>>> = LazyLock::new(Default::default);
        for (which, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let size = unsafe { GetSystemMetricsForDpi(metric, dpi) };
            // One handle per size, kept for the life of the process.
            let icon = *ICONS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .entry(size)
                .or_insert_with(|| unsafe {
                    let exe = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(
                        std::ptr::null(),
                    );
                    LoadImageW(exe, 1 as _, IMAGE_ICON, size, size, LR_DEFAULTCOLOR) as isize
                });
            if icon != 0 {
                unsafe { SendMessageW(hwnd, WM_SETICON, which as WPARAM, icon) };
            }
        }
    }

    /// dlli's own window, or 0 before it is set up.
    pub fn main_window() -> isize {
        HWND_VAL.load(Ordering::Relaxed)
    }

    static HWND_VAL: AtomicIsize = AtomicIsize::new(0);

    /// Colours the native one-pixel window border (Windows 11). Cheap to call every frame.
    pub fn set_border(hwnd: isize, c: egui::Color32) {
        let colorref = c.r() as u32 | (c.g() as u32) << 8 | (c.b() as u32) << 16;
        {
            let mut wins = WINS.lock().unwrap_or_else(|e| e.into_inner());
            let Some(w) = wins.get_mut(&hwnd) else { return };
            if w.border == colorref {
                return;
            }
            w.border = colorref;
        }
        let hwnd = hwnd as HWND;
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                &colorref as *const _ as *const _,
                4,
            );
        }
    }

    /// The cursor in physical screen pixels, and whether the primary button is held.
    pub fn cursor() -> Option<(Pos2, bool)> {
        let mut pt = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut pt) } == 0 {
            return None;
        }
        // GetAsyncKeyState reads the physical buttons, so undo a swap here.
        let vk = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        let down = unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0;
        Some((Pos2::new(pt.x as f32, pt.y as f32), down))
    }

    /// The top-left of dlli's client area, in physical screen pixels.
    pub fn client_origin() -> Option<Pos2> {
        let hwnd = HWND_VAL.load(Ordering::Relaxed) as HWND;
        if hwnd.is_null() {
            return None;
        }
        let mut pt = POINT { x: 0, y: 0 };
        unsafe { ClientToScreen(hwnd, &mut pt) };
        Some(Pos2::new(pt.x as f32, pt.y as f32))
    }

    /// The primary monitor's work area (less the taskbar), in points at
    /// the system's scale: what a first window should fit in.
    pub fn work_area() -> Option<egui::Vec2> {
        use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
        use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETWORKAREA, SystemParametersInfoW};
        let mut r: RECT = unsafe { std::mem::zeroed() };
        let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut r).cast(), 0) };
        if ok == 0 {
            return None;
        }
        let scale = unsafe { GetDpiForSystem() }.max(96) as f32 / 96.0;
        Some(egui::Vec2::new(
            (r.right - r.left) as f32 / scale,
            (r.bottom - r.top) as f32 / scale,
        ))
    }

    /// dlli's window is minimised.
    pub fn minimised() -> bool {
        let hwnd = HWND_VAL.load(Ordering::Relaxed) as HWND;
        !hwnd.is_null() && unsafe { IsIconic(hwnd) } != 0
    }

    /// Our top-level window titled `title`. Another dlli can have one by the
    /// same name, hence the process check.
    fn find_window(title: &str) -> Option<HWND> {
        let wide: Vec<u16> = title.encode_utf16().chain([0]).collect();
        let me = std::process::id();
        let mut after: HWND = std::ptr::null_mut();
        loop {
            let h = unsafe {
                FindWindowExW(std::ptr::null_mut(), after, std::ptr::null(), wide.as_ptr())
            };
            if h.is_null() {
                return None;
            }
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(h, &mut pid) };
            if pid == me {
                return Some(h);
            }
            after = h;
        }
    }

    /// winit's window procedure as the first floating panel had it; one
    /// procedure serves them all, so it's kept once.
    static FLOAT_ORIGINAL: AtomicIsize = AtomicIsize::new(0);

    /// For a window without decorations winit moves the client area down a
    /// pixel to get Windows' drop shadow, and the row it leaves shows light.
    /// A floating panel draws its own shadow, so its client area is all of it.
    unsafe extern "system" fn float_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_NCCALCSIZE && wparam != 0 {
            return 0;
        }
        // Windows hides a window along with its owner when the owner is
        // minimised, and shows it again after. A floating panel stays out.
        if msg == WM_SHOWWINDOW
            && (lparam as u32 == SW_PARENTCLOSING || lparam as u32 == SW_PARENTOPENING)
        {
            return 0;
        }
        unsafe {
            let proc: WNDPROC = std::mem::transmute(FLOAT_ORIGINAL.load(Ordering::SeqCst));
            CallWindowProcW(proc, hwnd, msg, wparam, lparam)
        }
    }

    /// A window made for a floating panel.
    struct Float {
        title: String,
        hwnd: isize,
        /// The shape it was last cut to.
        shaped: Vec<[i32; 4]>,
        /// Brought back to the front since dlli's window was minimised.
        raised: bool,
    }
    static FLOATS: Mutex<Vec<Float>> = Mutex::new(Vec::new());

    /// Puts a floating panel's window at `r` (physical screen pixels), owned
    /// by dlli's window so it stays above it, with no taskbar button. The
    /// window is cut to what dlli draws in it: `body`, a box with corners of
    /// `radius`, and `tabs` (both in the window's own physical pixels), with
    /// Windows' own border and rounding off. Cheap when nothing changed.
    pub fn place_float(title: &str, r: Rect, body: Rect, radius: f32, tabs: &[Rect]) {
        let main = HWND_VAL.load(Ordering::Relaxed) as HWND;
        if main.is_null() {
            return;
        }
        let mut floats = FLOATS.lock().unwrap_or_else(|e| e.into_inner());
        floats.retain(|f| unsafe { IsWindow(f.hwnd as HWND) } != 0);
        let i = match floats.iter().position(|f| f.title == title) {
            Some(i) => i,
            None => {
                let Some(h) = find_window(title) else { return };
                unsafe {
                    SetWindowLongPtrW(h, GWLP_HWNDPARENT, main as _);
                    let old = SetWindowLongPtrW(h, GWLP_WNDPROC, float_proc as *const () as _);
                    FLOAT_ORIGINAL.store(old as isize, Ordering::SeqCst);
                    SetWindowPos(
                        h,
                        std::ptr::null_mut(),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                    );
                    let corners = DWMWCP_DONOTROUND;
                    DwmSetWindowAttribute(
                        h,
                        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                        &corners as *const _ as *const _,
                        std::mem::size_of_val(&corners) as u32,
                    );
                    let none = DWMWA_COLOR_NONE;
                    DwmSetWindowAttribute(
                        h,
                        DWMWA_BORDER_COLOR as u32,
                        &none as *const _ as *const _,
                        std::mem::size_of_val(&none) as u32,
                    );
                }
                floats.push(Float {
                    title: title.to_owned(),
                    hwnd: h as isize,
                    shaped: Vec::new(),
                    raised: false,
                });
                floats.len() - 1
            }
        };
        let Float {
            hwnd,
            shaped,
            raised,
            ..
        } = &mut floats[i];
        let hwnd = *hwnd as HWND;
        // Minimising dlli's window brings up whatever is next, and that would
        // cover the panel: once dlli is down, put the panel back in front.
        let iconic = unsafe { IsIconic(main) } != 0;
        if iconic && !*raised {
            unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        }
        *raised = iconic;
        // Whole pixels only: a pixel the fill only partly covers is blended
        // with black, and would show as a dark line along the edge.
        let whole = |r: &Rect| {
            [
                r.min.x.ceil() as i32,
                r.min.y.ceil() as i32,
                r.max.x.floor() as i32,
                r.max.y.floor() as i32,
            ]
        };
        let shape: Vec<[i32; 4]> = std::iter::once(&body).chain(tabs).map(whole).collect();
        if *shaped != shape {
            let d = (2.0 * radius).round() as i32;
            let [l, t, r, b] = shape[0];
            unsafe {
                // A round rect's region leaves out its right and bottom edges.
                let rgn = CreateRoundRectRgn(l, t, r + 1, b + 1, d, d);
                for &[l, t, r, b] in &shape[1..] {
                    let tab = CreateRectRgn(l, t, r, b);
                    CombineRgn(rgn, rgn, tab, RGN_OR);
                    DeleteObject(tab);
                }
                // The window owns `rgn` from here on.
                SetWindowRgn(hwnd, rgn, 1);
            }
            *shaped = shape;
        }
        let want = (
            r.min.x.round() as i32,
            r.min.y.round() as i32,
            r.width().round() as i32,
            r.height().round() as i32,
        );
        let mut cur = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe { GetWindowRect(hwnd, &mut cur) };
        if (
            cur.left,
            cur.top,
            cur.right - cur.left,
            cur.bottom - cur.top,
        ) != want
        {
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    want.0,
                    want.1,
                    want.2,
                    want.3,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    /// What the title bar of `hwnd` is made of this frame.
    pub fn publish(hwnd: isize, h: Hits) {
        if let Some(w) = WINS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(&hwnd)
        {
            w.hits = Some(h);
        }
    }

    fn state<T>(hwnd: isize, f: impl FnOnce(&mut WinState) -> T) -> Option<T> {
        WINS.lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(&hwnd)
            .map(f)
    }

    pub fn max_hovered(hwnd: isize) -> bool {
        state(hwnd, |w| w.hover).unwrap_or(false)
    }

    pub fn max_pressed(hwnd: isize) -> bool {
        state(hwnd, |w| w.pressed).unwrap_or(false)
    }

    fn repaint() {
        if let Some(ctx) = CTX.get() {
            ctx.request_repaint();
        }
    }

    fn set_hover(hwnd: HWND, on: bool) {
        let was = state(hwnd as isize, |w| std::mem::replace(&mut w.hover, on));
        if was.is_some_and(|was| was != on) {
            repaint();
        }
    }

    fn set_pressed(hwnd: HWND, on: bool) -> bool {
        state(hwnd as isize, |w| std::mem::replace(&mut w.pressed, on)).unwrap_or(false)
    }

    fn lparam_point(lparam: LPARAM) -> POINT {
        POINT {
            x: (lparam & 0xffff) as i16 as i32,
            y: ((lparam >> 16) & 0xffff) as i16 as i32,
        }
    }

    unsafe fn call_original(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let original = ORIGINAL.load(Ordering::SeqCst);
        unsafe {
            let proc: WNDPROC = std::mem::transmute(original);
            CallWindowProcW(proc, hwnd, msg, wparam, lparam)
        }
    }

    fn hit_test(hwnd: HWND, lparam: LPARAM) -> Option<u32> {
        let mut pt = lparam_point(lparam);
        let mut client = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            ScreenToClient(hwnd, &mut pt);
            GetClientRect(hwnd, &mut client);
        }
        let (x, y) = (pt.x, pt.y);

        if unsafe { IsZoomed(hwnd) } == 0 {
            let dpi = unsafe { GetDpiForWindow(hwnd) };
            let frame = unsafe {
                GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                    + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
            };
            let top_band = (frame / 2).max(2);
            let left = x < client.left + frame;
            let right = x >= client.right - frame;
            let top = y < client.top + top_band;
            let bottom = y >= client.bottom - frame;
            let corner = frame * 2;
            let near_left = x < client.left + corner;
            let near_right = x >= client.right - corner;
            let near_top = y < client.top + corner;
            let near_bottom = y >= client.bottom - corner;
            let ht = match () {
                _ if (top && near_left) || (left && near_top) => Some(HTTOPLEFT),
                _ if (top && near_right) || (right && near_top) => Some(HTTOPRIGHT),
                _ if (bottom && near_left) || (left && near_bottom) => Some(HTBOTTOMLEFT),
                _ if (bottom && near_right) || (right && near_bottom) => Some(HTBOTTOMRIGHT),
                _ if left => Some(HTLEFT),
                _ if right => Some(HTRIGHT),
                _ if top => Some(HTTOP),
                _ if bottom => Some(HTBOTTOM),
                _ => None,
            };
            if ht.is_some() {
                return ht;
            }
        }

        let p = Pos2::new(x as f32, y as f32);
        let wins = WINS.lock().unwrap_or_else(|e| e.into_inner());
        let hits = wins.get(&(hwnd as isize))?.hits.as_ref()?;
        if hits.max_button.contains(p) {
            return Some(HTMAXBUTTON);
        }
        if hits.caption.contains(p) && !hits.no_drag.iter().any(|r: &Rect| r.contains(p)) {
            return Some(HTCAPTION);
        }
        None
    }

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_NCHITTEST => {
                if let Some(ht) = hit_test(hwnd, lparam) {
                    return ht as LRESULT;
                }
            }
            // Moved to a screen of another scale: icons sized for it.
            WM_DPICHANGED => set_icons(hwnd, (wparam >> 16) as u32 & 0xffff),
            WM_NCMOUSEMOVE => {
                let over = wparam as u32 == HTMAXBUTTON;
                set_hover(hwnd, over);
                if over {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE | TME_NONCLIENT,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe { TrackMouseEvent(&mut tme) };
                }
            }
            WM_NCMOUSELEAVE => {
                set_hover(hwnd, false);
                set_pressed(hwnd, false);
            }
            WM_MOUSEMOVE => set_hover(hwnd, false),
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if wparam as u32 == HTMAXBUTTON => {
                set_pressed(hwnd, true);
                repaint();
                return 0;
            }
            WM_NCLBUTTONUP if wparam as u32 == HTMAXBUTTON => {
                if set_pressed(hwnd, false) {
                    let cmd = if unsafe { IsZoomed(hwnd) } != 0 {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    };
                    unsafe { ShowWindow(hwnd, cmd) };
                }
                repaint();
                return 0;
            }
            // Nothing else asks for a frame once the window is minimised, and
            // the floating panels need one to get windows of their own.
            WM_SIZE if wparam as u32 == SIZE_MINIMIZED => repaint(),
            _ => {}
        }
        unsafe { call_original(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(windows)]
pub use imp::{
    adopt, client_origin, cursor, install, main_window, max_hovered, max_pressed, minimised,
    place_float, publish, set_border, work_area,
};

#[cfg(not(windows))]
pub fn install(_: isize, _: egui::Context) {}
#[cfg(not(windows))]
pub fn adopt(_: &str) -> Option<isize> {
    None
}
#[cfg(not(windows))]
pub fn main_window() -> isize {
    0
}
#[cfg(not(windows))]
pub fn publish(_: isize, _: Hits) {}
#[cfg(not(windows))]
pub fn cursor() -> Option<(egui::Pos2, bool)> {
    None
}
#[cfg(not(windows))]
pub fn client_origin() -> Option<egui::Pos2> {
    None
}
#[cfg(not(windows))]
pub fn minimised() -> bool {
    false
}
#[cfg(not(windows))]
pub fn place_float(_: &str, _: Rect, _: Rect, _: f32, _: &[Rect]) {}
#[cfg(not(windows))]
pub fn set_border(_: isize, _: egui::Color32) {}
#[cfg(not(windows))]
pub fn max_hovered(_: isize) -> bool {
    false
}
#[cfg(not(windows))]
pub fn max_pressed(_: isize) -> bool {
    false
}

/// True when this platform handles title-bar dragging and resizing natively.
pub const NATIVE: bool = cfg!(windows);

/// The window handle eframe created, as an integer.
pub fn hwnd(cc: &eframe::CreationContext<'_>) -> Option<isize> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match cc.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = cc;
        None
    }
}
#[cfg(not(windows))]
pub fn work_area() -> Option<egui::Vec2> {
    None
}
