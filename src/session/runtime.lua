-- What a session's scripts run with: the dlli table. It runs once, when
-- the session starts, with these from dlli:
--   __dlli_module  the module's full path
--   __dlli_cdef    its declarations, for ffi.cdef
--   __dlli_consts  every constant by name
--   __dlli_print   sends a line to dlli
--   __dlli_pump    runs waiting window messages; errors when stopped
--   __dlli_sleep   waits, pumping messages; errors when stopped

-- Scripts have ffi without requiring it.
ffi = require("ffi")
local ffi = ffi

-- LuaJIT runs compiled code without ever looking at hooks, so a loop the
-- JIT compiled couldn't hear Stop. The interpreter is quick enough for
-- poking at a library; a script that wants speed can call jit.on().
jit.off()

local module, cdef, consts = __dlli_module, __dlli_cdef, __dlli_consts
local send, pump, sleep = __dlli_print, __dlli_pump, __dlli_sleep
__dlli_module, __dlli_cdef, __dlli_consts = nil, nil, nil
__dlli_print, __dlli_pump, __dlli_sleep = nil, nil, nil

dlli = {
    module = module,
    cdef = cdef,
    pump = pump,
    sleep = sleep,
}

local lib

function dlli.load()
    if lib then
        return lib
    end
    ffi.cdef(cdef)
    local clib = ffi.load(module)
    -- Constants first (C's own and the wide ones), then the library.
    lib = setmetatable({}, {
        __index = function(_, k)
            local c = consts[k]
            if c ~= nil then
                return c
            end
            return clib[k]
        end,
        __tostring = function()
            return "dlli.lib: " .. module
        end,
    })
    return lib
end

function print(...)
    local n = select("#", ...)
    local parts = {}
    for i = 1, n do
        parts[i] = tostring((select(i, ...)))
    end
    send(table.concat(parts, "\t"))
end

-- A value as text, for what a run returns.
local function inspect(v, depth)
    local t = type(v)
    if t == "string" then
        return string.format("%q", v)
    elseif t == "cdata" then
        local s = tostring(v)
        -- A NULL pointer equals nil.
        if v == nil then
            return "NULL " .. s:gsub(":.*$", "")
        end
        return s
    elseif t == "table" then
        if (depth or 0) >= 2 then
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
            parts[#parts + 1] = key .. " = " .. inspect(x, (depth or 0) + 1)
        end
        return "{ " .. table.concat(parts, ", ") .. " }"
    end
    return tostring(v)
end
dlli.inspect = inspect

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
