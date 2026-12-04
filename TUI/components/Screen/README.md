# Screen

The terminal ground: sets the font, the 9 x 18 cell, the `bg` and `fg` colours, and padding in cells.

Wrap every TUI surface in exactly one `Screen`. Everything inside inherits JetBrains Mono at 15px/18px with ligatures and kerning off, so text lands on the grid.

- Provide: children; optionally `cols`, `rows` and `pad` as `[rows, cols]` (default `[1, 2]`).
- Do size the content in cells (`cols`) when the layout is fixed, as a terminal would be.
- Don't nest a second `Screen`, set another font, or add a different font size inside it.

Reference: the terminal itself (VHS's default ground `#171717`, foreground `#dddddd`).
