---@meta
-- The dlli table scripts run with. dlli writes this file; edits are lost.

--- LuaJIT's FFI library, there without a `require`.
---@type ffilib
ffi = {}

--- What `ffi.new` and `ffi.cast` give: a C value. Its fields and
--- elements are whatever its C type has, which the server can't see from
--- a string like "SDL_Event" or "int[1]", so any of them reads.
---@class (partial) ffi.cdata*
---@field [string] any
---@field [integer] any

---@class dlli
dlli = {}

--- The full path of the open file.
---@type string
dlli.module = ""

--- Its declarations as `ffi.cdef` text: what `dlli.load` declared.
---@type string
dlli.cdef = ""

--- The open file's library, with its declarations in place: call its
--- functions and read its constants (`lib.SDL_INIT_VIDEO`) by name.
--- The first call declares everything to LuaJIT; later ones return the
--- same library.
---@return dlli.lib
function dlli.load() end

--- Another library, with its declarations in place, as `dlli.load` gives
--- the open file. A name given here in a plain string is read for before
--- the run: its functions come from `decls\<name>.h`, which dlli writes
--- the first time from its PDB or Windows metadata. A relative name is
--- looked for beside the script, beside the open file, in System32, then
--- on PATH, and `.dll` is added when it has no extension. It has to be
--- built for the open file's bitness.
---@load_from_overloads
---@param name string `"SDL2_mixer.dll"`, `[[lib\zlib1]]`, a full path
---@return dlli.lib
function dlli.load_from(name) end

--- Runs the window messages waiting for this thread, so windows the
--- library made stay responsive while a script loops.
---@return integer handled how many messages were run
function dlli.pump() end

--- Waits `ms` milliseconds, running window messages meanwhile.
---@param ms integer
function dlli.sleep(ms) end

--- A value as readable text, the way dlli shows what a script returns:
--- strings quoted, tables as `{ k = v, ... }` (two levels deep, 20 items),
--- a NULL pointer as `NULL`. C structs show their fields
--- (`SDL_Rect { x = 20, y = 20, w = 60, h = 60 }`), arrays their
--- elements, char arrays their text and enums their names.
---@param v any
---@return string
function dlli.inspect(v) end

--- A `wchar_t` copy of `s`, NUL-terminated, for `LPCWSTR` and
--- `const wchar_t*` parameters:
--- `lib.MessageBoxW(nil, dlli.wstr("Hi"), dlli.wstr("dlli"), 0)`.
---@param s string
---@return ffi.cdata* text a `wchar_t[]`
function dlli.wstr(s) end

--- C text as a Lua string: a `char*` or `wchar_t*` (or an array of
--- them), read up to its NUL, or `len` characters. NULL gives nil.
--- `dlli.string(lib.SDL_GetError())`.
---@param p ffi.cdata*|string|nil
---@param len? integer characters, not bytes
---@return string?
function dlli.string(p, len) end

--- `n` (default 1) zeroed values of `ctype`, for a function to write
--- into; read them back with `[0]`:
--- `local w = dlli.out("int"); lib.SDL_GetWindowSize(win, w, nil); print(w[0])`.
---@param ctype string a C type, such as "int" or "HWND"
---@param n? integer
---@return ffi.cdata*
function dlli.out(ctype, n) end

--- A zeroed buffer of `n` chars, or `wchar_t`s when `wide`, and `n`, for
--- functions that fill in text:
--- `local buf, n = dlli.buffer(260, true); lib.GetModuleFileNameW(nil, buf, n)`,
--- then `dlli.string(buf)`.
---@param n integer
---@param wide? boolean
---@return ffi.cdata* buffer
---@return integer n
function dlli.buffer(n, wide) end

--- The name of the constant (a `#define` or an enum value) that equals
--- `value`, among those starting with `prefix`: `dlli.name(3, "SDL_PIXELTYPE_")`.
---@param value integer|ffi.cdata*
---@param prefix? string
---@return string?
function dlli.name(value, prefix) end

--- `value` as the flag constants starting with `prefix` that make it up,
--- single bits first: `"SDL_WINDOW_SHOWN | SDL_WINDOW_RESIZABLE"`. Bits
--- no constant covers come last, in hex. Also gives the names as a list.
---@param value integer|ffi.cdata*
---@param prefix? string
---@return string text
---@return string[] names
function dlli.flags(value, prefix) end

--- `GetLastError()` right after a call (or `code`), and what Windows says
--- it means: `local code, why = dlli.last_error()`.
---@param code? integer
---@return integer code
---@return string message
function dlli.last_error(code) end

--- `len` bytes at `p` (or a Lua string) as a hex dump, 16 bytes a row,
--- with the printable ones beside. `len` defaults to `p`'s size when it's
--- an array or struct.
---@param p ffi.cdata*|string
---@param len? integer
---@return string
function dlli.hex(p, len) end
