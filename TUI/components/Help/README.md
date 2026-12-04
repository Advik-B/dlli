# Help

A one-line key help, `key desc • key desc`, that people can switch off: mouse users often don't need it.

- Provide: `bindings` as `{key, desc}`.
- Keys in `fg`, descriptions in `fg-muted`, separators in `fg-faint`.
- Toggling: `?` anywhere on the page (except while typing in a field) shows or hides the line, and so does clicking. While shown, the line ends with `? hide`; while hidden, a faint `? keys` hint stays in its place so keyboard users can find it again. The row keeps its height either way, so nothing below it jumps.
- The choice is remembered in the browser under `storageKey` (default `tui-help`); every Help on the page that shares the key starts from the same choice. `persist: false` turns that off.
- `auto` follows the input device: the line hides after the first mouse click and comes back on an arrow key, Tab, `j`/`k`/`h`/`l`, Home or End. Auto mode is not stored.
- Control it with `shown` and `onToggle`, start it hidden with `defaultShown: false`, change the key with `toggleKey`, drop the hint with `hint: false`, or pin it on with `toggle: false`.
- Motion: the bindings slide in one column when shown; the hint fades in.
- Do name keys the way a terminal user types them: `↑/k`, `enter`, `ctrl+c`.
- Don't bind `?` to anything else on a screen that shows Help.
- Do keep it to one row.

Reference: Bubbles `help`. Bubbles draws keys and descriptions at 2.9:1 and 1.9:1; this system lifts both to pass AA.
