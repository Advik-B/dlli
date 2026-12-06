-- What a script runs with: the dlli table. It runs once, before the
-- script, with these from dlli:
--   __dlli_module  the module's full path
--   __dlli_cdef    its declarations, for ffi.cdef
--   __dlli_consts  every constant by name
--   __dlli_unverified  exports left out of the cdef, their declaration
--                  only a guess or read from their code (name -> true)
--   __dlli_libs    the libraries the script names to dlli.load_from, by
--                  that name: {path, unverified}
--   __dlli_find    where a name given to dlli.load_from is
--   __dlli_load_library  loads one, checking it's the process's bitness
--   __dlli_print   sends a line to dlli
--   __dlli_pump    runs waiting window messages; errors when stopped
--   __dlli_sleep   waits, pumping messages; errors when stopped
--   __dlli_last_error  GetLastError() (or a code given) and its message
--   __dlli_to16    a string as UTF-16LE bytes, NUL included
--   __dlli_from16  UTF-16LE bytes as a string

-- Scripts have ffi without requiring it.
ffi = require("ffi")
local ffi = ffi
local bit = require("bit")

-- LuaJIT runs compiled code without ever looking at hooks, so a loop the
-- JIT compiled couldn't hear Stop. The interpreter is quick enough for
-- poking at a library; a script that wants speed can call jit.on().
jit.off()

local module, cdef, consts = __dlli_module, __dlli_cdef, __dlli_consts
local unverified = __dlli_unverified or {}
local libs, find, load_library = __dlli_libs or {}, __dlli_find, __dlli_load_library
local send, pump, sleep = __dlli_print, __dlli_pump, __dlli_sleep
local last_error, to16, from16 = __dlli_last_error, __dlli_to16, __dlli_from16
__dlli_module, __dlli_cdef, __dlli_consts, __dlli_unverified = nil, nil, nil, nil
__dlli_libs, __dlli_find, __dlli_load_library = nil, nil, nil
__dlli_print, __dlli_pump, __dlli_sleep = nil, nil, nil
__dlli_last_error, __dlli_to16, __dlli_from16 = nil, nil, nil

dlli = {
    module = module,
    cdef = cdef,
    pump = pump,
    sleep = sleep,
}

local lib

-- decls\SDL2.dll.h, for messages.
local function decls_file(path)
    return "decls\\" .. (path:match("[^\\/]+$") or path) .. ".h"
end

-- Everything is declared to LuaJIT once: the open file's declarations and
-- those of the libraries the script names, together.
local declared = false
local function declare()
    if not declared then
        ffi.cdef(cdef)
        declared = true
    end
end

-- A library as scripts see it: constants first (C's own and the wide
-- ones), then its functions, with a word on any it doesn't declare.
local function wrap(clib, path, unverified)
    local lib
    lib = setmetatable({}, {
        __index = function(_, k)
            local c = consts[k]
            if c ~= nil then
                return c
            end
            if unverified[k] then
                error(string.format(
                    "%s: dlli only guessed what it takes, so it isn't declared for scripts. "
                        .. "Write its declaration in %s (or take the // dlli:guess or "
                        .. "// dlli:code mark off its line there if it's right)",
                    k, decls_file(path)), 2)
            end
            local ok, v = pcall(function()
                return clib[k]
            end)
            if not ok then
                error(string.format("%s isn't declared: add it to %s", tostring(k), decls_file(path)), 2)
            end
            -- Looked up once.
            rawset(lib, k, v)
            return v
        end,
        __tostring = function()
            return "dlli.lib: " .. path
        end,
    })
    return lib
end

function dlli.load()
    if lib then
        return lib
    end
    declare()
    lib = wrap(ffi.load(module), module, unverified)
    return lib
end

-- Other libraries, by their full path in lower case.
local others = {}

function dlli.load_from(name)
    if type(name) ~= "string" then
        error("dlli.load_from: give it the library's name or path", 2)
    end
    local known = libs[name]
    local path, why
    if known then
        path = known.path
    else
        path, why = find(name)
        if not path then
            error(why, 2)
        end
    end
    local key = path:lower()
    if others[key] then
        return others[key]
    end
    local ok, err = load_library(path)
    if not ok then
        error(err, 2)
    end
    declare()
    if not known then
        print(string.format(
            "dlli: %s isn't named in a plain string, so dlli didn't read its declarations; "
                .. "only common.h and the Windows types are declared for it",
            name))
    end
    local l = wrap(ffi.load(path), path, known and known.unverified or {})
    others[key] = l
    return l
end

function print(...)
    local n = select("#", ...)
    local parts = {}
    for i = 1, n do
        parts[i] = tostring((select(i, ...)))
    end
    send(table.concat(parts, "\t"))
end

---------------------------------------------------------------------------
-- What LuaJIT knows of a C type. `ffi.typeinfo` is LuaJIT's own and
-- unofficial, so everything here copes without it.

local typeinfo = ffi.typeinfo
local CT_NUM, CT_STRUCT, CT_PTR, CT_ARRAY = 0, 1, 2, 3
local CT_ENUM, CT_TYPEDEF, CT_ATTRIB = 5, 7, 8
local CT_FIELD, CT_BITFIELD, CT_CONSTVAL = 9, 10, 11
-- The same bit: a reference for PTR, unsigned for NUM.
local CTF_REF, CTF_UNSIGNED = 0x00800000, 0x00800000

local function info(id)
    if not typeinfo then
        return nil
    end
    local ok, t = pcall(typeinfo, id)
    return ok and t or nil
end

local function kind(t)
    return bit.rshift(t.info, 28)
end

local function child(t)
    return bit.band(t.info, 0xffff)
end

-- Past typedefs and attributes, to the type itself.
local function resolve(id)
    local t = info(id)
    while t and (kind(t) == CT_TYPEDEF or kind(t) == CT_ATTRIB) do
        id = child(t)
        t = info(id)
    end
    return id, t
end

-- The ctype id of a cdata value, and its type (a reference counts as
-- what it refers to).
local function type_of(v)
    local id, t = resolve(tonumber(ffi.typeof(v)))
    if t and kind(t) == CT_PTR and bit.band(t.info, CTF_REF) ~= 0 then
        id, t = resolve(child(t))
    end
    return id, t
end

-- A struct or union's field names, those of unnamed members inlined, in
-- order: LuaJIT reads them by name either way.
local function fields(t, out)
    out = out or {}
    local id = t.sib
    while id do
        local f = info(id)
        if not f then
            break
        end
        local k = kind(f)
        if k == CT_FIELD or k == CT_BITFIELD then
            if f.name then
                out[#out + 1] = { f.name, child(f) }
            else
                local _, sub = resolve(child(f))
                if sub and kind(sub) == CT_STRUCT then
                    fields(sub, out)
                end
            end
        end
        id = f.sib
    end
    return out
end

-- The name of `value` among an enum type's constants.
local function enum_name(t, value)
    local id = t.sib
    while id do
        local c = info(id)
        if not c then
            return nil
        end
        if kind(c) == CT_CONSTVAL and c.size == value then
            return c.name
        end
        id = c.sib
    end
end

-- Whether `v` points to (or is) 16-bit text. LuaJIT tells wchar_t from
-- unsigned short only by type id, and not at all once it's const, so any
-- 16-bit unsigned element counts.
local function is_wide(v)
    local _, t = type_of(v)
    if not t then
        local s = tostring(ffi.typeof(v))
        return s:find("wchar_t", 1, true) ~= nil or s:find("unsigned short", 1, true) ~= nil
    end
    local k = kind(t)
    if k ~= CT_PTR and k ~= CT_ARRAY then
        return false
    end
    local _, e = resolve(child(t))
    return e ~= nil and kind(e) == CT_NUM and e.size == 2 and bit.band(e.info, CTF_UNSIGNED) ~= 0
end

---------------------------------------------------------------------------
-- Text in and out of C.

--- A wchar_t copy of `s`, NUL-terminated: for LPCWSTR parameters.
function dlli.wstr(s)
    local bytes = to16(tostring(s))
    local buf = ffi.new("wchar_t[?]", #bytes / 2)
    ffi.copy(buf, bytes, #bytes)
    return buf
end

--- C text as a Lua string: char or wchar_t, up to its NUL or `len`
--- characters. NULL gives nil.
function dlli.string(p, len)
    if type(p) == "string" then
        return len and p:sub(1, len) or p
    end
    if p == nil then
        return nil
    end
    if is_wide(p) then
        local w = ffi.cast("const wchar_t *", p)
        local n = len
        if not n then
            n = 0
            while w[n] ~= 0 do
                n = n + 1
            end
        end
        return from16(ffi.string(w, n * 2))
    end
    return ffi.string(ffi.cast("const char *", p), len)
end

--- `n` (default 1) zeroed `ctype`s, for a function to write into:
--- `local count = dlli.out("DWORD")`, then `count[0]` after the call.
function dlli.out(ctype, n)
    return ffi.new(ctype .. "[?]", n or 1)
end

--- A zeroed buffer of `n` chars (wchar_t when `wide`), and `n`: for
--- functions that fill in text. `dlli.string(buf)` reads it back.
function dlli.buffer(n, wide)
    return ffi.new(wide and "wchar_t[?]" or "char[?]", n), n
end

---------------------------------------------------------------------------
-- Constants by name.

local function i64(x)
    return ffi.cast("int64_t", x)
end

-- The constants starting with `prefix` (all of them without one).
local function named(prefix)
    local out = {}
    for n, c in pairs(consts) do
        if prefix == nil or n:sub(1, #prefix) == prefix then
            out[#out + 1] = { n, c }
        end
    end
    return out
end

--- The name of the constant starting with `prefix` that equals `value`.
function dlli.name(value, prefix)
    local v = i64(value)
    local best
    for _, nc in ipairs(named(prefix)) do
        if i64(nc[2]) == v and (best == nil or nc[1] < best) then
            best = nc[1]
        end
    end
    return best
end

--- `value` as the flags starting with `prefix` that make it up:
--- "SDL_WINDOW_SHOWN | SDL_WINDOW_RESIZABLE", with any bits no flag
--- covers as hex at the end. Also gives the names as a list.
function dlli.flags(value, prefix)
    local rest = i64(value)
    if rest == 0 then
        local z = dlli.name(0, prefix)
        return z or "0", { z }
    end
    local function bits(x)
        local n = 0
        while x ~= 0 do
            x = bit.band(x, x - 1)
            n = n + 1
        end
        return n
    end
    -- Single bits before masks, so a value reads as its parts.
    local cands = {}
    for _, nc in ipairs(named(prefix)) do
        local c = i64(nc[2])
        if c > 0 then
            cands[#cands + 1] = { nc[1], c, bits(c) }
        end
    end
    table.sort(cands, function(a, b)
        if a[3] ~= b[3] then
            return a[3] < b[3]
        end
        if a[2] ~= b[2] then
            return a[2] < b[2]
        end
        return a[1] < b[1]
    end)
    local names = {}
    for _, c in ipairs(cands) do
        if bit.band(rest, c[2]) == c[2] then
            names[#names + 1] = c[1]
            rest = bit.band(rest, bit.bnot(c[2]))
        end
    end
    local text = table.concat(names, " | ")
    if rest ~= 0 then
        local hex = "0x" .. (bit.tohex(rest):gsub("^0+", ""))
        text = text == "" and hex or text .. " | " .. hex
    end
    return text, names
end

---------------------------------------------------------------------------

--- GetLastError() (or `code`) and what Windows says it means.
function dlli.last_error(code)
    return last_error(code)
end

--- `len` bytes at `p` (or a Lua string) as a hex dump, 16 to a row.
function dlli.hex(p, len)
    local s
    if type(p) == "string" then
        s = len and p:sub(1, len) or p
    else
        if p == nil then
            return "NULL"
        end
        if not len then
            -- An array or struct has a size; what a pointer points to doesn't.
            local _, t = type_of(p)
            if t and kind(t) == CT_PTR then
                error("dlli.hex(p, len): how many bytes? p is a pointer", 2)
            end
            len = ffi.sizeof(p)
        end
        s = ffi.string(ffi.cast("const char *", p), len)
    end
    local rows = {}
    for at = 1, #s, 16 do
        local chunk = s:sub(at, at + 15)
        local hex = chunk:gsub(".", function(c)
            return string.format("%02x ", c:byte())
        end)
        local text = chunk:gsub("[^\32-\126]", ".")
        rows[#rows + 1] = string.format("%08x  %-48s %s", at - 1, hex, text)
    end
    return table.concat(rows, "\n")
end

---------------------------------------------------------------------------
-- A value as text, for what a run returns.

local inspect

-- An enum's value as "NAME (value)", or the value when none is its.
local function enum_text(t, v)
    local n = tonumber(v)
    local name = n and enum_name(t, n)
    return name and string.format("%s (%d)", name, n) or tostring(n or v)
end

-- 123LL -> 123
local function integer(v)
    return (tostring(v):gsub("U?LL$", ""))
end

local function cdata(v, depth)
    local s = tostring(v)
    -- A NULL pointer equals nil.
    if v == nil then
        return "NULL"
    end
    local _, t = type_of(v)
    if not t then
        return s
    end
    local k = kind(t)
    if k == CT_NUM then
        return integer(v)
    elseif k == CT_ENUM then
        return enum_text(t, v)
    elseif k == CT_STRUCT then
        local tag = tostring(ffi.typeof(v)):match("^ctype<%a+ ([%w_]+)") or ""
        if tag:match("^%d+$") or tag:match("^__dlli") then
            tag = ""
        end
        if depth >= 3 then
            return (tag ~= "" and tag .. " " or "") .. "{ ... }"
        end
        local parts = {}
        for i, f in ipairs(fields(t)) do
            if i > 40 then
                parts[#parts + 1] = "..."
                break
            end
            local x = v[f[1]]
            local _, ft = resolve(f[2])
            local shown
            if ft and kind(ft) == CT_ENUM then
                shown = enum_text(ft, x)
            else
                shown = inspect(x, depth + 1)
            end
            parts[#parts + 1] = f[1] .. " = " .. shown
        end
        return (tag ~= "" and tag .. " " or "") .. "{ " .. table.concat(parts, ", ") .. " }"
    elseif k == CT_ARRAY then
        local _, et = resolve(child(t))
        if not (et and et.size and et.size > 0 and t.size) then
            return s
        end
        local n = t.size / et.size
        -- char text, not unsigned char bytes.
        local text = s:match("^cdata<char[ (]") or s:match("^cdata<const char[ (]")
        if kind(et) == CT_NUM and et.size == 1 and text then
            return string.format("%q", (ffi.string(v, n):gsub("%z.*$", "")))
        end
        if is_wide(v) then
            return string.format("%q", (dlli.string(v, n):gsub("%z.*$", "")))
        end
        if depth >= 3 then
            return "{ ... }"
        end
        local parts = {}
        for i = 0, n - 1 do
            if i >= 20 then
                parts[#parts + 1] = "... (" .. n .. ")"
                break
            end
            parts[#parts + 1] = inspect(v[i], depth + 1)
        end
        return "{ " .. table.concat(parts, ", ") .. " }"
    end
    return s
end

inspect = function(v, depth)
    depth = depth or 0
    local t = type(v)
    if t == "string" then
        return string.format("%q", v)
    elseif t == "cdata" then
        return cdata(v, depth)
    elseif t == "table" then
        if depth >= 2 then
            return tostring(v)
        end
        if getmetatable(v) and getmetatable(v).__tostring then
            return tostring(v)
        end
        local parts, n = {}, 0
        for k, x in pairs(v) do
            n = n + 1
            if n > 20 then
                parts[#parts + 1] = "..."
                break
            end
            local key = type(k) == "string" and k:match("^[%a_][%w_]*$") and k or "[" .. inspect(k, 2) .. "]"
            parts[#parts + 1] = key .. " = " .. inspect(x, depth + 1)
        end
        return "{ " .. table.concat(parts, ", ") .. " }"
    end
    return tostring(v)
end
dlli.inspect = function(v)
    return inspect(v)
end

-- Runs `fn` for dlli: true and what it returned as text, or false, the
-- error and where it happened.
function __dlli_run(fn)
    local function pack(...)
        return { n = select("#", ...), ... }
    end
    local r = pack(xpcall(fn, function(e)
        return { tostring(e), debug.traceback("", 2) }
    end))
    if r[1] then
        local out = {}
        for i = 2, r.n do
            out[#out + 1] = inspect(r[i])
        end
        return true, out
    end
    return false, r[2][1], r[2][2]
end
