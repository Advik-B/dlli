# CommandPalette

A fuzzy finder in the manner of fzf: a `>` prompt, a count, and a list that narrows as you type, with the matched letters in bold `highlight`.

- Provide: `commands` (`[{id, label, icon?, group?, shortcut?, keywords?, run?}]`) and `onRun(command)`. Optionally `hotkey` (`"mod+k"`: ctrl, or cmd on a Mac), `open`/`defaultOpen` with `onClose`, `inline`, `cols`, `maxRows`, `placeholder`, `prompt`, `title`, `emptyText`.
- Matching is a subsequence: `gcom` finds "Git: commit staged". Letters in a row and letters that start a word score higher. `keywords` are searched too but not shown.
- Keys: type to filter; `↑ ↓` or `ctrl+n ctrl+p` (also `ctrl+j ctrl+k`) move; `enter` runs; `esc` clears the query, then closes. The selection bar glides between rows with `ease-snap`.
- It floats like a Dialog: `radius-overlay`-free, rounded `accent` frame, `shadow-overlay`, `scrim` behind. `inline` puts it in the page instead.
- Screen readers get a combobox with a listbox, and the count is announced.

Don't hide a command only in the palette: every command also lives in a menu, a button or key help.
