# Field

Huh's field wrapper: a bold title, an optional muted description, the control, and a heavy rail in the first column when focused.

- Provide: `title`, optional `description`, a control as children (`TextInput`, `Select`, `MultiSelect`, `TextArea`, a row of `Button`s), `focused`, `error`.
- Content starts at column 2; the rail is `stroke-heavy` in `accent`, the full height of the field.
- `error: true` adds `*` to the title; a string also prints `* message` under the control in `error`.
- Do separate fields with one blank row.
- Don't mark focus any other way: no glow, no fill, no frame.

Reference: `huh.ThemeCharm`. Huh draws the rail in xterm 238, which is 1.8:1; this system uses `accent` so focus is visible.

Motion: the rail grows down from the title over `duration-base` when the field gains focus, either from `focused` or from keyboard focus inside it. An error message slides in from one column to the left.
