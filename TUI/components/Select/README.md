# Select

Huh's single choice: one option per row, `> ` on the cursor row, the chosen option in `success`.

- Provide: `options` as `{label, value}`, `value`, optional `cursor`, `onChange`.
- Do keep labels short and in sentence case.
- Don't show more than about eight options; scroll or filter beyond that.
- In a MobileScreen each option is three rows tall (54px) with its label on the middle row, and the `>` steps by 54px; on desktop rows stay 18px. The step comes from `--tui-row`.

Reference: `huh.NewSelect` with `ThemeCharm`.

Motion: the `>` selector is one glyph that glides from row to row (`duration-fast`, `ease-snap`). Arrow keys, `j`/`k`, Home and End move it; Enter or Space chooses; hovering moves it too. The component keeps its own cursor unless you pass `cursor`.
