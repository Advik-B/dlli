# Log

Terminal output that follows its tail: ANSI colours, Charm-log levels, a filter.

- Provide: `lines`, an array (or one string) of text with ANSI escapes, or objects `{time, level, text, fields}` with `level` one of `debug`, `info`, `warn`, `error`, `fatal`. Optionally `rows` (height), `cols`, `follow` (default true), `filter` (matches on `selection-bg`), `filterMode: "hide"`, `lineNumbers`, `wrap`, `palette`, `label`.
- Levels print the way Charm's log does: `INFO` bold in `info`, `WARN` `warning`, `ERRO` `error`, then the message and `key=value` fields with the keys in `fg-muted`.
- ANSI colours map to the theme's tones by default (red to `error`, green to `success`, yellow to `warning`, blue to `accent`, magenta to `highlight`, cyan to `info`), so output stays readable in Light. `palette="ansi"` uses the raw `ansi-*` colours, which are right on dark grounds only.
- It sticks to the bottom while you are there. Scroll up and it stays put; a `↓ 3 new` button in `highlight` takes you back. It is a `role="log"`.
- New lines appear at once, the way a terminal prints them (`ease-terminal`).

Don't put user-facing messages in a Log: use a Toast, a Dialog or the StatusBar.
