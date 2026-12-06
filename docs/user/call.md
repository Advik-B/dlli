# The Call window

alt+8 opens the Call window on the open DLL. Press r on an export in
dlli's Exports list to open it on that export. It is laid out like VS Code:

- **The side bar** lists the exports, with where each one's declaration
  comes from (`pdb`, `winmd`, `mangled` or `guess`). Under them are the
  open export's presets and the file's run history.
- **The editor tabs:** Simple Mode calls the open export with arguments
  you fill in. Declarations is `decls\<file>.h`, Common is
  `decls\common.h`, and Advanced (Scripting) is `scripts\<file>.lua`.
- **The panel** underneath has the runs (RESULTS), a script's OUTPUT and
  the editors' PROBLEMS.
- **The menus** in the title bar (File, View, Run, Help) do what the keys
  do, and show them. Help › User guide opens this guide beside the
  window; in dlli's own window it's F1.

| Key | Does |
|---|---|
| ctrl+p | find an export |
| ctrl+b | show or hide the side bar |
| ctrl+j | show or hide the panel |
| ctrl+1 to ctrl+4, ctrl+tab | go to a tab |
| ? | show or hide the keys along the bottom |

## Calling an export

Simple Mode opens on a card with the export's prototype, where the
declaration came from, its ordinal, and the first lines of its docs.
Its arguments are under that, as a tree:

| Key | Does |
|---|---|
| enter | edit the argument |
| [ and ] | step through its choices (an enum's values, flags) |
| ← and → | fold or unfold a struct |
| tab | the next argument |
| F5 or ctrl+enter | run it |
| esc | stop a run |

A pointer whose declaration has a SAL annotation (`_In_`, `_Out_`,
`_Inout_`) is tagged `in`, `out` or `in out`, and starts as it says. An
optional input (`_In_opt_`) starts NULL. An output with a size
(`_Out_writes_(n)`, `_Out_writes_bytes_(n)`) starts as a buffer to fill,
and its size argument starts at that buffer's size: ReadFile opens with a
256-byte buffer and 256 in `nNumberOfBytesToRead`.

The run's result shows under the Run button, and in RESULTS and the
history. Presets ▾ saves the arguments under a name, and puts them back.
Presets and history are kept in `calls\<file>.toml` beside dlli.exe.

## Declarations

The first time the Call window sees a DLL, it writes `decls\<file>.h` with
every export declared, on a thread with a progress bar. Each line dlli
wrote ends in a mark such as `// dlli:winmd 3f9a1c`. While the line is as
dlli wrote it, it follows its source: a PDB that turns up later, or newer
Windows metadata, rewrites it. Once you change the line, or take the mark
off, it's yours. Lines marked `// dlli:code` were read from the export's
machine code, which gives the number of parameters, integer or float, and
the return, but not which pointer or struct. They're grouped under "Read
from its machine code". Lines marked `// dlli:guess` are guesses. Check
both (see [scripts](scripts.md#declarations)). In the Call window's list,
◎ marks one read from the code and ○ a guess.

Prototypes from Windows metadata carry its SAL on their pointers, such
as `_Out_writes_bytes_opt_(nNumberOfBytesToRead)`, so the Call sheet
reads them back from the header. Write your own the same way.

Functions from Windows metadata get Microsoft's docs in a comment above
them, and the line's mark ends in `doc:` and a check of that comment.
While the comment is as dlli wrote it, newer docs replace it. Change it
and it's yours; delete it and dlli doesn't put it back. Doc comments of
your own (`/** ... */` just above a prototype) are left alone. Hovers,
the export's card and scripts' completions show both kinds.

The types the prototypes use come first, under `/* Types */ // dlli:types`
and the block's length and check. While the block is as dlli wrote it,
dlli writes it again whenever its sources change. Edit the block, or
delete it, and dlli leaves it alone.

A `▷` shows in the gutter by the prototype on the cursor's line and the
one under the pointer. Click it, or press F5 on the line, to open the
export in Simple Mode. Its tooltip counts the export's runs. Right-click
a prototype for the same, and for "Add doc comment" when it has no doc
comment yet. When the DLL has exports the header doesn't declare,
`+ Add N undeclared` at the top declares them at the end.

Hover a name to see its declaration and docs. The card stays while the
pointer is on the name or the card, and you can select and copy its text.
Esc or a click elsewhere puts it away.

| Key | Does |
|---|---|
| F5 | call the prototype on the line |
| ctrl+s | save |
| ctrl+space | complete |
| F12 | go to the definition |
| F8 | the next problem |
| ctrl+f | find |
| ctrl+/ | comment the line out or back in |

## Scripts

`<file>.lua` runs LuaJIT against the DLL: see [scripts](scripts.md).
