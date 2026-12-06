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

--- Runs the window messages waiting for this thread, so windows the
--- library made stay responsive while a script loops.
---@return integer handled how many messages were run
function dlli.pump() end

--- Waits `ms` milliseconds, running window messages meanwhile.
---@param ms integer
function dlli.sleep(ms) end

--- A value as readable text, the way dlli shows what a script returns:
--- strings quoted, tables as `{ k = v, ... }` (two levels deep, 20 items),
--- a NULL pointer as `NULL`.
---@param v any
---@return string
function dlli.inspect(v) end
