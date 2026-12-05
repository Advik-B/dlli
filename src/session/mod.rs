//! Sessions: one live child per module that runs LuaJIT scripts against it,
//! so state (an `SDL_Init`, a handle) lasts from one run to the next.

/// The `dlli` table as Lua type annotations, for the language server.
/// Written beside the scripts so an outside editor sees it too.
pub const API_META: &str = include_str!("dlli.meta.lua");

/// A Lua state with LuaJIT's `ffi` library, which can call any native code.
pub fn new_lua() -> mlua::Result<mlua::Lua> {
    // SAFETY: the FFI library is the point: scripts call into the module.
    let lua = unsafe { mlua::Lua::unsafe_new_with(mlua::StdLib::ALL_SAFE | mlua::StdLib::FFI, mlua::LuaOptions::default()) };
    Ok(lua)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_calls_into_windows() {
        let lua = new_lua().unwrap();
        let (n, size): (u32, u32) = lua
            .load(
                r#"
                local ffi = require("ffi")
                ffi.cdef[[
                    unsigned long __stdcall GetTickCount(void);
                    typedef struct { int left, top, right, bottom; } RECT;
                ]]
                return ffi.C.GetTickCount(), ffi.sizeof("RECT")
                "#,
            )
            .eval()
            .unwrap();
        assert!(n > 0);
        assert_eq!(size, 16);
    }
}
