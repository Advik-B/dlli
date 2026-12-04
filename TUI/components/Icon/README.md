# Icon

A Nerd Font glyph from TUI Symbols, refitted to sit in one cell like any other character.

- Provide: `name` (a name from `TUI.icons`, a codepoint, or the character itself), or `file` (with `dir`, `open`) to get the icon and tone for a file name. Optionally `tone`, `color` and `label`.
- Icons are decoration unless you pass `label`: without one they are hidden from screen readers, so the word next to them must say it.
- `TUI.icons` names about 90 common glyphs (git, files, status, things). Any other Nerd Fonts codepoint works too: `name: 0xF0219`.
- The fonts load only when a page uses an icon: `TUISymbols.woff2` for the classic sets, `TUISymbols-MD.woff2` for Material Design.

Don't put an icon in place of a word in a status, a button or key help, and don't use more than one per row.
