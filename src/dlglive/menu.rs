//! Menus in the preview window. Windows only draws a menu bar on a window,
//! so a menu is shown in a small dialog made for it: the menu on its bar,
//! built from the parsed items, and a few lines of text under it.

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateMenu, CreatePopupMenu, GetClientRect, GetMenuItemCount, GetMenuItemInfoW,
    GetMenuItemRect, GetWindowRect, HMENU, InsertMenuItemW, MENUINFO, MENUITEMINFOW, MFT_OWNERDRAW,
    MFT_SEPARATOR, MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, MIM_APPLYTOSUBMENUS,
    MIM_STYLE, MNS_NOTIFYBYPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetMenu, SetMenuInfo,
    SetWindowPos,
};

use super::frame::wide;
use crate::pe::res::{self, Control, Dialog, Font, MenuItem, NameOrId};

/// The line in a menu's dialog that names the item under the pointer.
pub(super) const HOVER: u32 = 101;

/// The dialog a menu is shown in: the menu on its bar, three lines of text
/// under it. Windows draws the lot, in the user's own dialog font.
pub(super) fn menu_dialog() -> Dialog {
    const SS_NOPREFIX: u32 = 0x80;
    const SS_ENDELLIPSIS: u32 = 0x4000;
    let line = |y, id, text: &str| Control {
        help_id: 0,
        ex_style: 0,
        style: res::WS_CHILD | res::WS_VISIBLE | SS_NOPREFIX | SS_ENDELLIPSIS,
        x: 7,
        y,
        cx: 246,
        cy: 9,
        id,
        class: NameOrId::Id(0x82),
        text: NameOrId::Name(text.into()),
    };
    Dialog {
        extended: true,
        help_id: 0,
        ex_style: 0,
        style: res::WS_POPUP | res::DS_SETFONT,
        x: 0,
        y: 0,
        cx: 260,
        cy: 44,
        menu: NameOrId::None,
        class: NameOrId::None,
        title: String::new(),
        font: Some(Font {
            points: 9,
            weight: 400,
            italic: false,
            charset: 1,
            face: "Segoe UI".into(),
        }),
        controls: vec![
            line(
                7,
                0xFFFF,
                "Windows draws this menu: open it from the bar, or with Alt.",
            ),
            line(19, HOVER, "Point at an item to see its ID."),
            line(
                31,
                0xFFFF,
                "Choosing an item names it in the title bar. Nothing runs.",
            ),
        ],
    }
}

/// The menu, built from its items. Owner-drawn items get text instead: the
/// program that would draw them isn't running.
unsafe fn build_menu(items: &[MenuItem], bar: bool) -> HMENU {
    unsafe {
        let menu = if bar { CreateMenu() } else { CreatePopupMenu() };
        for (n, it) in items.iter().enumerate() {
            let text = match it.text.as_str() {
                "" if it.owner_draw => "(drawn by the program)",
                t => t,
            };
            let mut text = wide(text);
            let mut mii: MENUITEMINFOW = std::mem::zeroed();
            mii.cbSize = size_of::<MENUITEMINFOW>() as u32;
            mii.fMask = MIIM_FTYPE | MIIM_STATE | MIIM_ID;
            mii.fType = it.mft() & !MFT_OWNERDRAW;
            mii.fState = it.mfs();
            mii.wID = it.id;
            if !it.separator {
                mii.fMask |= MIIM_STRING;
                mii.dwTypeData = text.as_mut_ptr();
                mii.cch = (text.len() - 1) as u32;
            }
            if let Some(sub) = &it.items {
                mii.fMask |= MIIM_SUBMENU;
                mii.hSubMenu = build_menu(sub, false);
            }
            InsertMenuItemW(menu, n as u32, 1, &mii);
        }
        menu
    }
}

/// `"Open..." · id 41002 · Ctrl+O`, for an item of `menu`; None for separators.
pub(super) unsafe fn describe(menu: HMENU, item: u32, by_position: bool) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut mii: MENUITEMINFOW = unsafe { std::mem::zeroed() };
    mii.cbSize = size_of::<MENUITEMINFOW>() as u32;
    mii.fMask = MIIM_FTYPE | MIIM_ID | MIIM_STRING | MIIM_SUBMENU;
    mii.dwTypeData = buf.as_mut_ptr();
    mii.cch = buf.len() as u32;
    let ok = unsafe { GetMenuItemInfoW(menu, item, by_position as i32, &mut mii) };
    if ok == 0 || mii.fType & MFT_SEPARATOR != 0 {
        return None;
    }
    let text = String::from_utf16_lossy(&buf[..(mii.cch as usize).min(buf.len())]);
    let (label, keys) = text.split_once('\t').unwrap_or((&text, ""));
    let mut parts = vec![format!("\"{}\"", res::mnemonic(label).0)];
    parts.push(if mii.hSubMenu.is_null() {
        format!("id {}", mii.wID)
    } else {
        "opens a submenu".into()
    });
    if !keys.is_empty() {
        parts.push(keys.to_owned());
    }
    Some(parts.join(" · "))
}

/// Gives a menu's dialog its menu, wide enough for the bar on one line when
/// a screen allows, its text area kept the height the template gave it.
pub(super) unsafe fn attach_menu(dlg: HWND, items: &[MenuItem], scale: f32) {
    unsafe {
        let menu = build_menu(items, true);
        let info = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_STYLE | MIM_APPLYTOSUBMENUS,
            dwStyle: MNS_NOTIFYBYPOS,
            ..std::mem::zeroed()
        };
        SetMenuInfo(menu, &info);
        let mut c: RECT = std::mem::zeroed();
        GetClientRect(dlg, &mut c);
        let (body, w0) = (c.bottom, c.right);
        SetMenu(dlg, menu);

        // Laid out wide first, then cut to what its items need.
        let wide = ((900.0 * scale) as i32).max(w0);
        let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        SetWindowPos(dlg, std::ptr::null_mut(), 0, 0, wide, body, flags);
        let (mut need, mut top, mut one_line) = (0, None, true);
        for i in 0..GetMenuItemCount(menu).max(0) {
            let mut r: RECT = std::mem::zeroed();
            if GetMenuItemRect(dlg, menu, i as u32, &mut r) == 0 {
                continue;
            }
            need += r.right - r.left;
            one_line &= *top.get_or_insert(r.top) == r.top;
        }
        let w = if one_line {
            (need + (16.0 * scale) as i32).clamp(w0, wide)
        } else {
            wide
        };
        SetWindowPos(dlg, std::ptr::null_mut(), 0, 0, w, body, flags);
        // The bar takes its height from the window; give it back to the text.
        let (mut wr, mut cr): (RECT, RECT) = (std::mem::zeroed(), std::mem::zeroed());
        GetWindowRect(dlg, &mut wr);
        GetClientRect(dlg, &mut cr);
        let h = wr.bottom - wr.top - cr.bottom + body;
        SetWindowPos(dlg, std::ptr::null_mut(), 0, 0, w, h, flags);
    }
}
