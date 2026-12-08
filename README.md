<div align="center">

<img src="assets/dlli.svg" width="96" alt="">

# dlli

**Look inside Windows DLLs and EXEs, then call their functions.**

[![Windows](https://img.shields.io/badge/Windows-x64%20%C2%B7%20x86-5b4fe9?style=flat-square)](https://github.com/Advik-B/dlli/releases/latest)
[![License](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-5b4fe9?style=flat-square)](#license)

[Download](https://github.com/Advik-B/dlli/releases/latest) |
[The Call window](docs/user/call.md) |
[Scripts](docs/user/scripts.md) |
[Troubleshooting](docs/user/troubleshooting.md)

<img src="docs/images/themes.webp" alt="The Call window in dlli's three themes: light, phosphor and dark">

</div>

dlli opens a PE file (a DLL, EXE, SYS or MUI file) and lays out what's in it:
headers, sections, exports, imports, dependencies, resources, strings and
the raw bytes. When you want to know what a function does, you can call it.
dlli works out each export's signature, lets you fill in the arguments and
runs the call in a separate process. You can also write a LuaJIT script
against the whole library.

## Download

1. Get `dlli-<version>-windows.zip` from the
   [latest release](https://github.com/Advik-B/dlli/releases/latest).
2. Unzip it anywhere, such as a folder on a USB stick.
3. Run `dlli.exe`. Drop a DLL or EXE on the window, or press <kbd>Ctrl</kbd>+<kbd>O</kbd>.

dlli is portable. It writes only to the folder it's in: its settings
(`dlli.toml`), the declarations it generates (`decls\`), your scripts
(`scripts\`) and your call history (`calls\`). It doesn't write to AppData
or the registry.

Keep `dlli-x86.exe` beside `dlli.exe`. dlli uses it to call into 32-bit
DLLs.

**Note:** The exe isn't code-signed yet, so SmartScreen may stop it the
first time. Click **More info**, then **Run anyway**.

## Look inside a file

![The overview of shell32.dll: versions, checksum, signature, imphash and the Rich header](docs/images/overview.webp)

The overview has the facts you'd look up first: versions, sizes, the entry
point, whether the checksum matches, who signed the file, the imphash, the
Rich header (the tools that built the file), TLS callbacks, the overlay and
the PDB's name. dlli also reads ARM64X, ARM64EC and x86 CHPE files. A
damaged file still opens, with warnings for what's wrong.

Big files open at once. Strings are found in the background while you
look around.

### Exports, imports and dependencies

![Exports of shell32.dll filtered to SHGet, with the selected export's address and first bytes](docs/images/exports.webp)

Type <kbd>/</kbd> in any list to filter it. Select a row and the Details panel on
the right shows its RVA, file offset, section and first bytes.

![The Dependencies tree beside the imports of msvcp_win.dll, with C++ names demangled](docs/images/deps.webp)

Dependencies shows every DLL the file loads, and what those load in turn,
with where each one was found on this machine. API sets (`api-ms-win-*`)
are marked as such. C++ names are shown as they were declared. <kbd>Ctrl</kbd>+<kbd>D</kbd> switches
that off.

### Resources

![A dialog from regedit drawn natively, with its size and font](docs/images/resources.webp)

Dialogs are drawn by Windows itself, from the file's own template, without
running any of its code. You can also see a dialog as a wireframe, list its
controls, or press <kbd>O</kbd> to open it live in a separate process.

<details>
<summary>The same dialog as a wireframe</summary>

![The dialog drawn as a wireframe](docs/images/wireframe.webp)

</details>

![regedit's main menu, with the File menu open](docs/images/menu.webp)

Menus open the way they would in the program: point at an item for its
ID. String tables, accelerators, version info and the rest are listed too.

### Strings and hex

![The hex view at a UTF-16 string, with the Strings panel below it](docs/images/hex-strings.webp)

Strings lists every ASCII and UTF-16 string with its offset and section.
Press <kbd>Enter</kbd> on one to see it in the hex view. <kbd>Ctrl</kbd>+<kbd>G</kbd> goes to any offset.
Details shows the selected bytes as 8-, 16-, 32- and 64-bit numbers.

### Search everything

![Search everything, finding KnownFolder in strings, exports and imports](docs/images/search.webp)

<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> searches strings, exports, imports and the rest in one go.

Every panel can be dragged to another side of the window, or floated out
into a window of its own (<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd>). dlli remembers where you put them.

## Call a function

![The Call window: GetSystemMetrics with its argument set to SM_CXSCREEN, and the result 1463](docs/images/call.webp)

Press <kbd>Alt</kbd>+<kbd>8</kbd> for the Call window, or <kbd>R</kbd> on an export. Pick a function, fill
in its arguments and press <kbd>F5</kbd>. Enums and flags offer their values. Structs
unfold into their fields. The result, `GetLastError` and the arguments
show under the Run button, and each run is kept in the history.

The side bar shows where each signature came from:

| Mark | Source |
|---|---|
| `pdb` | a PDB with types, beside the file or in your symbol cache |
| `winmd` | Windows API metadata, with Microsoft's docs |
| `mangled` | a C++ name, which carries its own types |
| `code` | read from the function's machine code: how many arguments, and what it returns |
| `guess` | nothing else knew it |

Calls run in their own process, so a crash or a hang can't take dlli down.
A call that runs too long is stopped (10 seconds by default).

### Declarations

![The declarations file for user32.dll, with a hover card showing Microsoft's docs for GetSystemMetrics](docs/images/declarations.webp)

The first time you open the Call window on a DLL, dlli writes
`decls\<file>.h`: a C declaration for every export it can work out, with
Microsoft's docs above the ones that have them. It's an ordinary header in
dlli's own editor, with completion, hover cards, go to definition and
problems as you type. Fix a declaration that's wrong and the Call window
uses yours from then on. The ▷ beside a prototype opens it in Simple Mode.

`decls\common.h` is read for every file, for types you share between DLLs.

### Scripts

![A Lua script driving SDL2.dll, with the SDL window it opened in front](docs/images/scripting.webp)

Advanced (Scripting) runs LuaJIT against the open DLL. `dlli.load()` gives
you the library with everything in its header declared, and
`dlli.load_from("user32.dll")` loads any other:

```lua
local user32 = dlli.load_from("user32.dll")
print(user32.GetSystemMetrics(user32.SM_CXSCREEN))
```

Press <kbd>Ctrl</kbd>+<kbd>Enter</kbd> to run the script. Each run starts a new process, so
nothing a script does stays behind. The editor completes and documents the
library's functions, constants and types as you type. The release includes
`examples\sdl2`, the SDL example in the screenshot above. See
[Scripts](docs/user/scripts.md) for the `dlli` helpers.

## Themes

Dark, light and phosphor. Change it under **View > Theme**, or set `theme`
in `dlli.toml`.

<details>
<summary>Dark</summary>

![dlli's dark theme](docs/images/theme-dark.webp)

</details>
<details>
<summary>Light</summary>

![dlli's light theme](docs/images/theme-light.webp)

</details>
<details>
<summary>Phosphor</summary>

![dlli's phosphor theme](docs/images/theme-phosphor.webp)

</details>

**View** also has switches for ligatures, menu icons, the powerline status
bar and reduced motion.

## Keys

Every key is also in a menu, and the line along the bottom of the window
shows the ones that work where you are (<kbd>?</kbd> hides it).

| Key | Does |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>O</kbd> | open a file |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> | search everything |
| <kbd>Ctrl</kbd>+<kbd>G</kbd> | go to an offset |
| <kbd>Ctrl</kbd>+<kbd>K</kbd> | every command, by name |
| <kbd>Alt</kbd>+<kbd>8</kbd> | the Call window |
| <kbd>F6</kbd>, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> | next panel, next tab |
| <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> | float the panel |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | settings |
| <kbd>F1</kbd> | the user guide |

![The built-in user guide](docs/images/guide.webp)

The guide (<kbd>F1</kbd>) is built in: [the Call window](docs/user/call.md),
[scripts](docs/user/scripts.md) and
[what to do when something looks wrong](docs/user/troubleshooting.md).

## When something goes wrong

If text tears, flickers or panes go blank, choose another renderer under
**File > Settings > Renderer**. Some older Intel graphics need it.

**Help > System info** puts together a report of your Windows, graphics
and settings to attach to an issue. If dlli crashes, it writes
`crash.txt` beside the exe.

## License

dlli is licensed under either of [MIT](LICENSE-MIT) or
[Apache 2.0](LICENSE-APACHE), at your option.

The release also contains other people's work under their own licenses:
JetBrains Mono and the TUI Symbols icons (SIL Open Font License, in
`licenses\`), and SDL 2 in `examples\sdl2` (zlib).
