# Cell

A touch row: three rows tall with one line, four with a description, text on the grid and a light rule between rows.

- Provide: `title`, and optionally `description` (a second line in `fg-muted`), `icon` (one character, `accent`), `value` (right-aligned, `fg-muted`), `onClick` or `href` (makes the whole row tappable and adds `›`), `chevron` (force `›` on or off), `tone` (`error`, `accent` or `highlight` colours the title), `disabled`, and `trailing` for a small non-interactive mark such as a `Badge`.
- `toggle` with `onToggle` makes the whole row a switch (`role="switch"`): `off █━━━` in `fg-muted`, `on ━━━█` in `success`. The word repeats the state, so colour never carries it alone.
- `selected` with `role="radio"` adds a `✓` column and colours the title `highlight`: use a run of these for single choice instead of `Select` on touch.
- Pressed rows fill with `bg-raised`; a keyboard focus adds the heavy `highlight` rail on the left. With a pointer that hovers, the title turns `highlight`.
- `actions` (`[{ label, tone, onSelect }]`, `tone: 'error'` or `'accent'`) puts buttons behind the row: swipe left to reveal them, tap one, swipe right or tap the row to close; a tap anywhere else closes it too. Each action is its label plus four columns wide and the row's full height, in filled runs (`bg-control`, `error` with `bg` text, `selection-bg`). They stay in the tab order and open the row when focused, but a swipe is still a gesture: offer the same actions in the row's own screen or an ActionSheet.
- Inside a MobileScreen the press shows after a short beat (90ms) and a scroll cancels it, so rows never light up as a list flies past; a quick tap still shows it for 120ms.
- Do put Cells in a `CellGroup`; a single Cell can stand alone in a Sheet.
- Don't put a `Switch`, `Button` or link inside a tappable Cell: one row, one target.
