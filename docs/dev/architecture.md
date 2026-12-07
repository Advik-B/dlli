# Architecture

dlli opens one PE file and shows it in panels around a dock. It can also run
the file's code: calling its exports, running Lua scripts against it, and
showing its dialogs and menus live. Anything that runs foreign code runs in
a separate process.

## One exe, many roles

`src/main.rs` reads the first argument and decides what this process is:

| Flag | Role | Module |
|---|---|---|
| (none, or a path) | the app | `app` |
| `--preview` | a live dialog or menu preview | `dlglive` |
| `--call` | one call into an export | `runner` |
| `--session` | one run of a Lua script | `session` |
| `--lua-ls` | the Lua language server (emmylua_ls), on stdio | `lsp` |
| `--default-settings <file>` | writes a fresh `dlli.toml` for the download | `config` |

Child processes go into Windows job objects (`jobs`, and a job per call or
run), so nothing a module starts outlives dlli or the run that started it.

A process can only load a module of its own bitness. When the module is
32-bit, `runner::helper` and `session` start `dlli-x86.exe` beside the exe
instead, and the 32-bit build goes the other way to `dlli-x64.exe` or
`dlli.exe`. `build-helpers.ps1` builds the pair.

## Layers

- **`pe/`: parsing, with no UI.** `parse.rs` turns pelite's view into a
  `PeDoc` (`model.rs`). It is one body, written as a macro and expanded for
  PE32 and PE32+. After that, `finish` fills in the parts that don't depend
  on bitness: `hybrid` (the CHPE metadata of ARM64X, ARM64EC and x86 CHPE
  files), `insight` (imphash, overlay, Rich header, TLS), `sign`
  (Authenticode, checked in the background) and `res/` (resource decoders).
  Strings and block entropy come later from a background scan (`scan.rs`),
  so big files are usable at once. A damaged file must open with warnings,
  never panic (`fuzz.rs`).
- **`sigs/`: where an export's signature comes from.** In priority order:
  the user's C declarations (`decls\<file>.h`, `decls\common.h`), the PDB,
  Windows metadata (`Windows.Win32.winmd`, bundled by `build.rs`), the
  mangled C++ name, the export's machine code, and finally a guess.
  `infer.rs` reads the code with iced-x86 on a thread when the sources
  load: it walks each export's branches, tail jumps and calls for a few
  hundred instructions, taking registers read before they're written as
  parameters (by slot, so integer or float) and what last wrote rax or
  xmm0 at the `ret`s as the return. A function whose every path ends in
  a call through a function pointer kept in data (GLFW's platform table,
  GL's entry points, a callback) reads as void; Control Flow Guard's
  pointers (`PeDoc::cfg_slots`) and imports don't count, as Windows'
  wrappers return what they call. Exports that jump through a table the
  DLL fills (SDL's dynamic API) are read through it, from a sweep of the
  code for the stores that fill it. Its tests score it against SDL2,
  GLFW, raylib and CSFML (`examples\<library>\shapes.txt`) and against
  Windows metadata for System32 DLLs. It was tuned on SDL2 only. The first time the Call window
  sees a file, and once the PDB and metadata are read, `generate.rs` writes
  `decls\<file>.h` with every export declared from those sources, on a
  thread, with a progress bar (`call/prefill.rs`). Each
  line it writes ends in `// dlli:<source> <check>`. While the check
  matches, the line follows its source (and is rewritten when the source
  changes). Once the line is edited, it is the user's own. A prototype
  from the metadata gets Microsoft's docs above it as a doc comment, from
  the Win32Docs package (`apidocs.rs`), which `build.rs` also bundles. The
  build converts it once (`apidocs/convert.rs`) to plain text in deflated
  blocks of 128 names, so a lookup unpacks one block. The prototype's
  mark carries a check of that comment (`doc:3f9a1c`), so `refresh` can
  tell dlli's comment from an edited or deleted one: newer docs replace
  it only while it's as dlli wrote it, and a deleted one stays deleted.
  Headers from before the docs get them. The `/* Types */` block above
  the prototypes is marked the same way, with its length and a check
  (`// dlli:types 1524 3f9a1c`). While it's dlli's, `refresh` writes it
  again from the sources, the way `generate` would, so a fix to how
  types are written, or a type a newer source needs, reaches old headers.
  The blocks "+ Add N undeclared" leaves are merged into the first. A
  rewrite that would take out a type something uses, or define one the
  header defines itself, is dropped. Hovers, the Call sheet and Lua
  stubs read the docs from the header, like any doc comment. Scripts aren't
  given the functions whose line is still an unedited guess or read from
  the code (`Sources::script`): LuaJIT would trust it and call with junk
  arguments. Calling one says so and names the file to fix.
- **`ctype/`: C types as plain data.** It holds the parser (`cparse`), MSVC
  layout, and the encoding and decoding of values to and from raw memory.
  A pointer parameter keeps its SAL (`sal.rs`): its direction, whether
  it's optional and which argument gives its buffer's size. winmd fills
  it from the metadata's `[In]`/`[Out]`/`[Optional]`, `NativeArrayInfo`
  and `MemorySize`; `prototype` writes it into headers and `cparse` reads
  it back. The Call sheet starts arguments from it (`call::args::starting`).
  `cdef` leaves it out, as LuaJIT can't read it. It
  also generates Lua `ffi.cdef` text and type stubs (`cdef`, `luameta`).
  Neither the runner nor the session parse C themselves.
- **`runner/`, `session/` and `dlglive/`: the child sides.** Each has a
  `parent` half and a `child` half that talk over a pipe with a small wire
  format (`wire.rs`). The runner encodes arguments and calls through a thunk
  (`thunk.rs`). `session/runtime.lua` is the Lua side of a script run,
  with the `dlli` helpers scripts use (listed in `docs/user/scripts.md`,
  and stubbed for the language server in `dlli.meta.lua`). To show a
  struct's fields it walks the type with LuaJIT's internal
  `ffi.typeinfo`, and without that falls back to plain `tostring`.
  `dlli.load_from` loads other libraries. The child can't parse C, so
  before a run `call/script.rs` reads the script for the names it gives
  in plain strings (`session/libs.rs`), finds each library, refuses one
  of the wrong bitness on its line, and on a thread loads its `Sources`
  (writing its header the first time). Their dbs are merged into the
  open file's (`ctype/merge.rs`): LuaJIT has one cdef namespace, so a
  type both declare comes out once and a function they declare
  differently keeps the first. The libraries go to the child in
  `Hello.libs`. The same scan, on each edit, writes a stub per library
  for the language server and a `---@overload` per name in `dlli.lua`,
  so `dlli.load_from("user32.dll")` is typed `dlli.lib.user32`.
- **`call/`: the Call window.** It is a separate OS window (an egui
  viewport), laid out as VS Code's workbench (`window.rs`): menus in
  its title bar (a Run or Stop picked there is left in `CallView::asked`
  for the tab shown, beside its key), a side bar
  listing the exports, the open export's presets and the file's runs
  (`sidebar.rs`; the export rows are made on a thread), editor tabs
  named for what they're for (Simple Mode, the export's form;
  Declarations, `<file>.h`; Common, `common.h`; Advanced (Scripting),
  `<file>.lua`; the files are in their tooltips; the form opens on a card with the export's
  prototype, coloured and wrapped, and its doc comment, and shows the
  export's last run under its Run button as a notebook cell), the panel under
  them with the runs,
  the script's output and the editors' problems (`panel.rs`), and the
  key hints with the status on their right. The side bar's width and the panel's height are kept in
  `dlli.toml` (`[call_layout]`). It drives `runner` and
  `session`, and keeps presets and history in `calls\<file>.toml`
  (`store.rs`). By each prototype in a `.h` tab is a `▷` in
  the gutter, shown on the cursor's line and the pointer's, that opens
  it in Simple Mode. Its right-click menu adds "Add doc comment"
  (`call/glyphs.rs`, which finds the prototypes on a thread).
- **`editor/` and `lsp/`: the editor.** The editor is dlli's own text
  widget on ropey 2, not egui's TextEdit. Its language services are
  emmylua_ls for Lua, run through `dlli --lua-ls`, and an in-house service
  on `ctype` for C (`editor/c.rs`). Both are compiled into dlli, so nothing
  needs installing. A header dlli writes can run to thousands of lines, so
  the editor lays out only the lines on screen (`editor/layout.rs`), and a
  big file is highlighted and parsed for the C service on threads. Until
  new colours come, the old ones are shifted over each edit
  (`layout::shift`). The owner can set glyphs (`Glyph`): a `▷` in a
  column of the gutter by a line, whose acts the right-click menu on that
  line offers too. They take no rows, so nothing moves when they come.
- **`panels/`: one view of the `PeDoc` each.** The views are overview,
  headers, sections, imports, exports, resources and so on. `preview/`
  draws dialog wireframes, menus and string tables. `dlgrender.rs` makes
  native snapshots of dialogs, with the module loaded as data only.
- **`app.rs`: the window.** It holds the open file, the dock, the menus,
  search (`search.rs`), the tour (`tour.rs`) and the custom title bar
  (`win.rs`).
- **`guide.rs`: the user guide.** `docs/user/*.md` is bundled into the
  exe with `include_str!` and shown in a window of its own (F1, or Help ›
  User guide in dlli's window or the Call window's). It lays the pages out with the cards' Markdown
  (`editor::card::page`), which also gives it tables, the links and where
  each heading is, so a link to another page goes to that heading.

## UI

`tui/` is the design system in `TUI/` (web), ported to egui. `build.rs`
turns `TUI/tokens.json` into a `Palette` for each theme (dark, light and
phosphor), with the motion timings, and converts `TUI/fonts/*.woff2` to TTF.
Everything lays out on a 9 × 18 px cell grid (`tui::grid::{CW, CH}`). The
dock (`tui/dock/`) has left, right, bottom and centre regions. A floating
panel becomes an OS window of its own once it crosses the edge of the main
window.

Icons are Nerd Font glyphs from TUI Symbols, which sits behind every face
in `tui/fonts.rs`, so each one takes a single cell. `tui/icons.rs` names the
ones dlli uses, as `TUI.icons` names them, and gives each one's Nerd Fonts name.
`for_file` picks the icon for a file name. A test checks that every icon
has a glyph. The `nerd_font` crate has the same table as enums, but its
proc macro builds zlib-ng through CMake against the DLL C runtime, and
that fails to link under our `crt-static`, so a test checks the names against the `nerd_fonts` crate's table instead. Dock tabs, the trees' group rows,
the status bar, the palette and the Call window's tabs show icons. Menus
show them only while `menu_icons` is on, a flag kept in egui's data the
way reduced motion is.

Motion goes through `tui/motion.rs`, which times everything with the
tokens and ends it at once under reduced motion. `motion::enter` restarts
a popup's entrance each time it opens. egui forgets a popup the pass its
owner stops drawing it, so `tui/presence.rs` gives popups their exits: a
surface calls `presence::keep` with its layer each pass. When a kept layer
goes missing, its last shapes are painted again on a ghost layer, fading
and sliding out over `DURATION_FAST`. The ghost has no `Area`, so clicks
go straight through it. A theme change cross-fades (`tui/crossfade.rs`):
lerping the palette would lay text out again every frame, since galleys
bake their colours in. So each window screenshots its last frame in the
old theme, the new theme goes on once the shots are in (at most 150 ms
later), and the shot fades out over it. In a tree, opening a node grows
a gap under it (`list::Fold`) that the rows below glide with. Closing one
keeps a copy of its children, fading in a gap that shuts. Dock regions
glide to where the layout puts them, and a side that opens grows from its
edge. Resizing the window or dragging a handle follows at once. Set `DLLI_SLOW_MOTION=10` to run every tween,
entrance and ghost ten times slower, so you can watch motion closely or
catch it mid-way in a screenshot.

Modals are `widgets::Dialog`, a builder after the README's Dialog:
padding, an icon and title in the top border, a `×`, buttons at the
bottom with key hints after them, and the panel rising in with Snap and
sinking out as a ghost. Everything in one can be clicked. Keys are
shortcuts, never the only way to do something.

dlli deliberately differs from `TUI/README.md` in these ways:

- **Ligatures are on.** Hex dumps, offsets and extracted strings use a
  `-plain` face without GSUB. Kerning (GPOS) is always stripped.
- **The status bar can be powerline.** With `powerline` on (the
  default), arrows from JetBrains Mono join its segments, where the
  README's StatusBar has flat blocks. Off, it's the README's.
- **Menus can have icons.** The README's Menu has none. `menu_icons`
  turns them off.
- **The title bar is custom but native.** `win.rs` answers `WM_NCHITTEST`,
  so Snap Layouts, edge snap, resizing and the DWM shadow keep working.
- **Scroll bars are slim and animated.** The README's ScrollArea has a
  bulky thumb on a light track. dlli's thumb is a slim pill on the frame
  line, which swells and lights towards `highlight` while the pointer is
  on it or it's held (`frame::scroll_bar`, `frame::paint_thumb`). A press
  on the track jumps there, as in VS Code, where the README pages: in a
  list of thousands of rows one click goes where you point. Dragging
  follows the pointer row for row.
- **Tooltips follow the pointer.** They are a floating box near the
  pointer, not a strip under the target. A click puts one away until the
  pointer leaves its target, as in VS Code.
- **The editor's hover cards work like VS Code's.** They come after a
  300 ms rest and stay while the pointer is on the word, on the card or
  on its way there. Once the pointer is off both they go 300 ms later.
  A press elsewhere or a key shuts them at once. A click or a selection
  on a card keeps it until Esc or a click off it. Its text can be
  selected and copied (`editor/card.rs`).

## Rendering

`render.rs` picks what draws the windows. `main.rs` tries each start in
turn, and the first that gets as far as making the app wins. In order:
wgpu on DirectX 12, wgpu on Vulkan, eframe's glow (OpenGL), then wgpu
on WARP (DirectX 12 on the CPU). The `renderer` setting moves one of them
to the front and the rest follow, so a setting the machine can't do
still starts. It takes over from `WGPU_BACKEND`. A start that fails
leaves a Warning in the Log, and the winner leaves an Info line naming
the adapter.

The order matters because every window shares one egui renderer: one
vertex buffer and one index buffer. Each paint copies into them, then
draws. Older Intel graphics lose the sync between the two on Vulkan and
on wgpu's own OpenGL. The draw then reads another frame's or another
window's shapes: torn text, long triangles, blank panes, mostly once the
Call window is open. wgpu lists Vulkan before DX12, so dlli asks for one
backend per try instead of letting wgpu choose. It never uses wgpu's GL
backend, because glow covers OpenGL with the driver's own sync.

## System info

`diag` puts together the report users send. Help › System info hands it a
snapshot of what only the UI thread knows: the renderer, the windows, the
settings and the Log. The rest it collects on a thread, because listing
every adapter on every backend takes seconds in a debug build. That
includes the OS, CPU, memory and monitors (sysinfo and Win32). `dlli
--system-info [file]` writes the same report with no window.
`diag::install` runs first thing in `main`. It keeps the newest 500
`log` records, which nothing showed before: warnings from anyone, info
from wgpu and eframe. It also writes the last panic to `crash.txt`
beside the exe. `DLLI_GIT`, from `build.rs`, is the commit.

## Settings and files

dlli is portable. `config.rs` keeps every setting in a human-readable
`dlli.toml` beside the exe, edited in place with toml_edit, so comments
survive and hand edits reload while dlli runs. `decls\`, `scripts\` and
`calls\` sit beside it too. Nothing goes in AppData or the registry, and
eframe's persistence is off.
