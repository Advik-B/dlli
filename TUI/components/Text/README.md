# Text

One run of text with a tone, the three terminal attributes (bold, italic, underline) and a size in whole cells.

- Provide: children and a `tone` (`fg`, `muted`, `faint`, `accent`, `highlight`, `success`, `warning`, `error`, `info`), or a `color` token name.
- `block` makes it a line of its own.
- `size` follows kitty's text sizing protocol. `2` to `7` draw each character in an n x n block of cells: `2` is 30px on two rows and two columns a character, `3` is 45px on three, `4` is 60px on four. `'fine'` is 12px inside one row (4/5 scale); an inline run of fine text rounds its width up to whole columns and sits on the body baseline.
- Do make hierarchy with `bold` and `tone` first. Use one size above body per region: a page title at `2`, a hero at `3`, the number the screen is about at `4`.
- Do use `fine` for units, timestamps and captions (`2m 14s` + fine `ago`), in `fg` or `muted`.
- Don't size text inside controls (Buttons, inputs, list rows, tabs), and don't put `faint` on anything a person must read: it is below 4.5:1 on purpose.
- Don't rely on colour alone for status; say the word (`✓ done`, `* required`).
