# Table

Rows and columns on the grid, in two styles: `plain` (the Bubbles table) and `grid` (the Lip Gloss table).

- Provide: `columns` as `{title, width, align}` (width in columns, padding excluded), `rows` as arrays of strings, `variant`, `selected` (plain only), `color`.
- Every cell has one column of padding each side. Rules sit at cell centres.
- `plain`: a header row, a rule row, then data. The selected row uses `selection-bg` and `selection-fg`. Put it in a `Box` for a frame.
- `grid`: a full frame, a header rule, centred bold `accent` headers, and alternating `fg-muted` and `fg` rows.
- Do right-align numbers.
- Don't add zebra fills or row dividers; terminals don't.

Reference: Bubbles `table` with the example's 229-on-57 selection, and `lipgloss/table`.

Motion: in `plain`, the selection bar glides between rows (`duration-fast`, `ease-snap`) and the row's text cross-fades to `selection-fg`. With focus, arrow keys and `j`/`k` move it; `hoverSelect` follows the pointer.
