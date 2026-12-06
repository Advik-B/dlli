---
name: run-dlli
description: Build, run, launch, drive and screenshot dlli (the Windows DLL inspector) to check a change in the real app. Opens a DLL, sends keys and clicks to the main window or the Call window, runs exports and Lua scripts, and saves PNGs of the windows. Use when asked to run, start, test in the app, click through, or take a screenshot of dlli.
---

# Run dlli

dlli is a native Windows egui app. Drive it from PowerShell with
`.claude/skills/run-dlli/drive.ps1`: the script finds a window by its
title, brings it to the front, sends SendKeys strings, clicks, drags or
scrolls, and saves a PNG of the window. Read the PNG to see what happened.
Each call does one step and exits. Paths here are relative to the repo
root. The real desktop is used, so dlli takes focus while you drive it.

## Build

Stop any running dlli first (it locks the exe), and clear
`NoDefaultCurrentDirectoryInExePath` in the same command, or LuaJIT's build
fails:

```powershell
Get-Process dlli -ErrorAction SilentlyContinue | Stop-Process -Force; Remove-Item Env:NoDefaultCurrentDirectoryInExePath -ErrorAction SilentlyContinue; cargo build
```

About 2 minutes from a clean `target\debug`. The result is `target\debug\dlli.exe`.

## Run (agent path)

Launch it on a DLL and wait for the window. `-Timeout` keeps looking for
it, which a fresh debug start needs:

```powershell
$d = ".claude\skills\run-dlli\drive.ps1"
Start-Process target\debug\dlli.exe C:\Windows\System32\kernel32.dll
& $d -Title "kernel32" -Timeout 30000 -Wait 3000 -Shot "$env:TEMP\dlli-main.png"
```

Then drive it, one step per call:

```powershell
& $d -Title "kernel32" -Keys "{ESC}" -Wait 500                   # skip the first-run tour
& $d -Title "kernel32" -Keys "%8" -Wait 500                      # alt+8 opens the Call window
& $d -Title "Call" -Timeout 15000 -Wait 3000 -Shot "$env:TEMP\dlli-call.png"
& $d -Title "kernel32.dll —" -ClickX 190 -ClickY 207 -Wait 1000  # Exports in the Structure tree
& $d -List                                                       # every visible window, with its rect
```

| Param | What it does |
|---|---|
| `-Title` | The window: its title contains this and "dlli", or starts with this |
| `-Keys` | A SendKeys string, sent at once: `^` ctrl, `%` alt, `+` shift, `{ENTER}`, `{ESC}`, `{TAB}`, `{F5}` |
| `-Type` | Text typed a character at a time, 60 ms apart, so completion keeps up |
| `-ClickX/-ClickY` | A click, in pixels from the window's top-left. `-Right` for the right button |
| `-DragX/-DragY` | Drags from the click point to here |
| `-Hold` | `ctrl`, `alt`, `shift` (comma-separated) held through the click or drag |
| `-MoveX/-MoveY` | Moves the pointer without clicking (rest it there for hover cards) |
| `-Wheel` | Wheel notches at the pointer, + up, - down |
| `-Wait` | ms after the input, before the screenshot (default 400) |
| `-Timeout` | ms to keep looking for the window (default 0) |
| `-Shot` | Saves a PNG of the window. Prints its size, position and title |
| `-List` | Prints the visible windows' titles and rects, then exits |

It exits 1 with `no window '<title>'` when nothing matches.

### Flow: call an export (Simple Mode)

```powershell
& $d -Title "Call" -Keys "^1" -Wait 300
& $d -Title "Call" -Keys "^p" -Wait 400
& $d -Title "Call" -Type "GetTickCount64" -Wait 400
& $d -Title "Call" -Keys "{ENTER}" -Wait 800
& $d -Title "Call" -Keys "{F5}" -Wait 800
& $d -Title "Call" -Keys "{F5}" -Wait 3000 -Shot "$env:TEMP\dlli-simple.png"
Get-Content target\debug\calls\kernel32.dll.toml
```

The second F5 answers the run confirmation (see Gotchas). The run's
result is shown in the shot, and also saved as text in
`calls\<file>.toml`, which is the place to assert on it.

### Flow: run a Lua script

The script tab edits `target\debug\scripts\<file>.lua`. Put one there
before the tab opens, then run it. Press ctrl+enter twice, for the
confirmation:

```powershell
New-Item -ItemType Directory -Force target\debug\scripts | Out-Null
Copy-Item examples\windows\user32.lua target\debug\scripts\kernel32.dll.lua
& $d -Title "Call" -Keys "^4" -Wait 1500
& $d -Title "Call" -Keys "^{ENTER}" -Wait 800
& $d -Title "Call" -Keys "^{ENTER}" -Wait 5000 -Shot "$env:TEMP\dlli-script.png"
```

OUTPUT shows `screen …`, `in front Call · dlli` and `✓ returned …`.
Script output isn't saved anywhere, so read it from the shot.

### Flow: SDL2

`examples\sdl2\SDL2.dll` (SDL 2.28.5 from LÖVE 11.5, x64, no PDB) is the
test DLL for guessed declarations. It's in Git LFS, so check that it's
the real DLL (about 1.6 MB) and not a pointer, then copy the example
header and script beside the exe:

```powershell
if ((Get-Item examples\sdl2\SDL2.dll).Length -lt 4096) { git lfs pull }
Get-Process dlli -ErrorAction SilentlyContinue | Stop-Process -Force
New-Item -ItemType Directory -Force target\debug\decls, target\debug\scripts | Out-Null
Copy-Item examples\sdl2\SDL2.dll.h target\debug\decls\
Copy-Item examples\sdl2\hello.lua target\debug\scripts\SDL2.dll.lua
Start-Process target\debug\dlli.exe examples\sdl2\SDL2.dll
& $d -Title "SDL2.dll" -Timeout 30000 -Wait 1500
& $d -Title "SDL2.dll" -Keys "%8" -Wait 500
& $d -Title "Call" -Timeout 15000 -Keys "^4" -Wait 1500
& $d -Title "Call" -Keys "^{ENTER}" -Wait 800
& $d -Title "Call" -Keys "^{ENTER}" -Wait 0
& $d -Title "Hello from dlli" -Timeout 10000 -Wait 600 -Shot "$env:TEMP\dlli-sdl.png"
```

SDL's window ("Hello from dlli") bounces a square for about 2 s. Then
OUTPUT says `drew 120 frames in a 480x320 window`.

### Stop

```powershell
Get-Process dlli -ErrorAction SilentlyContinue | Stop-Process -Force
```

Calls and scripts run in child `dlli.exe` processes, so right after the
stop `Get-Process dlli` can still list one or two. They are gone a few
seconds later.

## Run (human path)

The same `Start-Process` without the driver: the window opens and stays
open until it's closed. That's all it gives an agent.

## Test

```powershell
Remove-Item Env:NoDefaultCurrentDirectoryInExePath -ErrorAction SilentlyContinue; cargo test
```

About 35 s with the debug build already done: 232 pass, 2 ignored. See
CONTRIBUTING.md for the tests that need outside files. A missing file
makes a test return early and pass.

## Gotchas

- **Never `-Title "dlli"`.** A debug build also opens a console window
  titled `C:\...\target\debug\dlli.exe`, and that title contains "dlli"
  too. It is often found first. Name the file (`kernel32`, `SDL2.dll`) or
  `Call`. The console stays empty: dlli logs nothing there, even with
  output redirected.
- **Window titles:** the main window is `kernel32.dll — x64` (an em dash,
  which FindWindow can't match, hence the partial match). The Call window
  is always `Call · dlli` to the OS. Its painted title bar shows the
  export (`GetTickCount64 — kernel32.dll`), but the OS title stays, so
  `-Title "Call"` always finds it and the file name finds only the main
  window.
- **First-run tour:** a fresh `target\debug\dlli.toml` starts with the
  tour ("Open a file, 1 of 5") over everything. Esc skips it and writes
  `tour_done = true`.
- **Run confirmation, once per DLL per session.** The first run of a
  dlli session into a DLL, from Simple Mode or a script, stops at "This
  runs kernel32.dll's own code (DllMain, …) Run it / Cancel". The run key
  again (F5 or ctrl+enter) confirms it. After that, runs go
  straight through, so a second press is a second run. That's harmless
  for these flows, but check the history count if it matters.
- **The Call window has four tabs:** ctrl+1 Simple Mode, ctrl+2
  Declarations, ctrl+3 Common, ctrl+4 Advanced (Scripting). Older notes
  say ctrl+3 is the script tab: that's wrong now.
- **Coordinates are real pixels.** The driver calls `SetProcessDPIAware`,
  so a pixel in a `-Shot` PNG is the same `-ClickX/-ClickY` offset. Pick
  click targets off the last shot. A script running in dlli isn't DPI
  aware: `GetSystemMetrics` there gave 1463×914 on a display whose
  shots are much bigger.
- **SendKeys specials:** `( ) { } + ^ % ~` must be written as `{(}`,
  `{+}` and so on in `-Keys`/`-Type`, or SendWait throws "Group delimiters
  are not balanced".
- **No UI Automation:** UIA sees only the frame (title bar,
  min/max/close), not egui's content. Read the PNG, or the files dlli
  writes beside the exe: `decls\<file>.h`, `calls\<file>.toml`,
  `dlli.toml`.
- **Everything is beside the exe.** `target\debug\` holds `dlli.toml`,
  `decls\`, `scripts\` and `calls\`. Delete them for a fresh start. The
  Call window writes `decls\<file>.h` on a thread the first time it sees a
  DLL (kernel32's is about 1.3 MB). `dlli.load_from` writes the other
  library's header on the first run.
- **Bitness:** `cargo build` makes only the x64 exe. Calls into 32-bit
  DLLs need `dlli-x86.exe` beside it (see CONTRIBUTING.md,
  `build-helpers.ps1`). Every flow here is x64.

## Troubleshooting

| Symptom | Fix |
|---|---|
| `'minilua' is not recognized` during cargo | `Remove-Item Env:NoDefaultCurrentDirectoryInExePath` in the same command as cargo |
| Build fails because the exe is locked | `Get-Process dlli \| Stop-Process -Force` first |
| `no window 'X'` right after `Start-Process` | Add `-Timeout 30000`. A debug build takes a few seconds to show |
| Shot is of a console window | `-Title` was too loose (see the first gotcha) |
| `examples\sdl2\SDL2.dll` is ~130 bytes and dlli can't open it | It's the Git LFS pointer: `git lfs pull` |
