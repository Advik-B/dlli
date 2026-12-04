# Chooser

A list you scroll, drag or step through to choose: moving the cursor is the choice, like a Picker that shows more. It comes in three depths, each for a place.

- Provide: `items` (strings, or `{ label, value, hint, disabled }`), `value` or `defaultValue`, `onChange(value, index)`, and optionally `onActivate` (Enter, Space, or a tap on the current row), `depth`, `strength`, `rows`, `cols`, `label`.
- `depth: 'fisheye'` (default): rows shrink and close up with distance from the cursor, so more of the list fits in the same height. Use it where people should see as many options as possible, on a phone ("swipe to choose") or a desktop.
- `depth: 'drum'`: the cursor stays in the middle and a few rows bulge around it, as on the Picker. Use it where a few options at a time is the point, on either platform. Default height 5 rows.
- `depth: 'flat'`: rows stay full size; only the bar glides. Use it anywhere, and for people who prefer less motion. Reduced motion always gets `flat`, whatever you pass.
- `strength`: `'subtle'`, `'medium'` (default) or `'strong'`.
- Rows are 18px on desktop and 54px inside a MobileScreen (text on the middle row), detected from where it sits. Height defaults to 9 rows (7 in a MobileScreen).
- Input: ↑/↓, `k`/`j`, Page Up/Down (five), Home and End; the mouse wheel steps one row; drag follows the finger and settles on the nearest row; a tap picks the row drawn under it. The cursor row is bold `highlight` with `> ` on a `bg-raised` bar that glides; a focused Chooser draws an `accent` rail on the bar.
- Don't use one for menus of actions or anything people read top to bottom: use a List, a Select or an ActionSheet.
