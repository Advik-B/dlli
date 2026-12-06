# Scripts

The [Call window](call.md)'s Advanced (Scripting) tab, `scripts\<file>.lua`, runs LuaJIT against the open DLL. Each run
(ctrl+enter) starts a new process, loads the DLL, runs the script from the
top and ends. Whatever the script prints or returns shows in OUTPUT, in
the panel at the bottom (ctrl+j shows or hides it).
Scripts are saved as `scripts\<file>.lua` beside dlli.exe.

```lua
local sdl = dlli.load()
sdl.SDL_Init(sdl.SDL_INIT_VIDEO)
print(dlli.string(sdl.SDL_GetError()))
```

`ffi` is LuaJIT's FFI library and needs no `require`. Hover anything in the
editor for its docs.

## Declarations

`dlli.load()` declares everything in `decls\<file>.h` and `decls\common.h`
to LuaJIT, then returns the library. Its functions and constants
(`#define`s and enum values) are read by name, and so are the Windows
types (`DWORD`, `HANDLE`, `LPCWSTR`, ...).

The first time the Call window sees a DLL, dlli writes `decls\<file>.h`
with every export it can declare: from the DLL's PDB, from Windows
metadata, or from C++ name mangling. When none of those know an export,
dlli reads its machine code for how many parameters it takes, integer or
float, and what it returns; that line ends in `// dlli:code`. When the
code says nothing either, the line is only a guess and ends in
`// dlli:guess`. Functions from
Windows metadata get Microsoft's docs in a comment above them, which the
editor's hovers and the Call window show; Settings › Windows docs gets a
newer copy when NuGet has one. Scripts aren't given
guessed functions, nor ones read from the code. Calling one stops the
script and says so, because a wrong declaration makes LuaJIT pass junk
arguments. Write the real declaration on that line, or take the mark off
if it's right.

## Other libraries

`dlli.load_from(name)` loads another library and declares its functions the
same way, from `decls\<name>.h`:

```lua
local user32 = dlli.load_from("user32.dll")
print(user32.GetSystemMetrics(user32.SM_CXSCREEN))
```

A relative name is looked for beside the script, beside the open file, in
System32, then along PATH, and `.dll` is added when it has no extension.
Loading the same library twice gives the same table.

dlli reads the script for the names it gives in plain strings before each
run, so it can declare their functions first, and writes
`decls\<name>.h` the first time from the library's PDB or Windows
metadata. Completions and hovers in the editor know those functions too.
A name built while the script runs still loads, but only with the types
in `decls\common.h`.

The script runs in a process of the open file's bitness, so a library
built for the other one can't load. dlli refuses to start the run and
marks the line that names it.

## Helpers

| | |
|---|---|
| `dlli.wstr(s)` | `s` as a NUL-terminated `wchar_t[]`, for `LPCWSTR` parameters |
| `dlli.string(p [, len])` | C text (`char*` or `wchar_t*`) as a Lua string; NULL gives nil |
| `dlli.out(ctype [, n])` | `n` zeroed values for a function to write into; read `[0]` after |
| `dlli.buffer(n [, wide])` | a zeroed text buffer and its size |
| `dlli.flags(v, prefix)` | `v` as flag names: `"SDL_WINDOW_SHOWN \| SDL_WINDOW_RESIZABLE"` |
| `dlli.name(v, prefix)` | the constant that equals `v` |
| `dlli.last_error()` | `GetLastError()` and its message |
| `dlli.hex(p, len)` | a hex dump of memory |
| `dlli.inspect(v)` | a value as text; structs show their fields |
| `dlli.sleep(ms)` | waits, keeping the DLL's windows responsive |
| `dlli.pump()` | runs waiting window messages |
| `dlli.module`, `dlli.cdef` | the DLL's path, and the declarations as `ffi.cdef` text |

```lua
local k = dlli.load()

-- Text out of a function.
local buf, n = dlli.buffer(260, true)
k.GetModuleFileNameW(nil, buf, n)
print(dlli.string(buf))

-- Why a call failed.
if k.SetCurrentDirectoryW(dlli.wstr([[Z:\nowhere]])) == 0 then
    print(dlli.last_error())   --> 3  The system cannot find the path specified.
end

-- A value written through a pointer.
local count = dlli.out("DWORD")
```

Returned values are shown the way `dlli.inspect` shows them, so
`return rect` gives `SDL_Rect { x = 20, y = 20, w = 60, h = 60 }`.

## Stopping

Stop (or the time-out in Settings) ends the run. LuaJIT's compiler would
keep a busy loop from hearing that, so scripts run in the interpreter. A
script that needs the speed can call `jit.on()` and accept that Stop
then ends the process outright.
