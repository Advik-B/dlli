# StatusBar

The bottom bar from the Lip Gloss layout example: a `highlight` mode segment, text on `bg-bar`, and filled segments on the right.

- Provide: `mode`, `text`, `items` as `{label, tone}` (`selection` default, `badge`, `accent`), `cols`.
- Do keep it as the last row of the screen and one row tall.
- Don't put more than three segments on the right.

Reference: `examples/layout` in Lip Gloss. The mode segment uses ink on `highlight` rather than cream on `#FF5F87`, which is 2.9:1.

Motion: when `mode` changes, the new mode segment pops in (`duration-base`, `ease-snap`).
