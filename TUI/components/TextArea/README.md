# TextArea

A multi-line editor: a rail, a line-number gutter, and a raised cursor line.

- Provide: `value`, `rows`, `cols`, `focused`, optional `cursorLine`, `lineNumbers`.
- The gutter is four columns: three digits right-aligned and one space.
- The cursor line uses `bg-raised`; keep only `fg` text on it.
- Don't wrap it in a `Box`; the rail is its edge.

Reference: Bubbles `textarea` defaults.

Motion: the cursor line glides between lines (`duration-fast`, `ease-snap`), and the rail thickens to `accent` on focus.
