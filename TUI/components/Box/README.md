# Box

A Lip Gloss border around content, drawn on the cell grid so it reads as box-drawing characters.

The frame takes the outer ring of cells: one column each side and one row top and bottom. Strokes sit at the centre of their cell and use the measured glyph weights (`stroke-light` 1.5px, `stroke-heavy` 3px, `stroke-double` 4.5px).

- Provide: children; `variant` (`normal`, `rounded`, `thick`, `double`, `block`, `outer-half`, `inner-half`, `hidden`), `color`, `cols`.
- `title` and `subtitle` sit in the top and bottom borders, two columns in from the corner.
- Default padding is one column, no rows. Set `padY: 1` for breathing room.
- Do use `rounded` for panels and dialogs, `normal` for tables and plain frames, `thick` for the focused pane.
- Do frame in `border` by default; use `accent` or `highlight` only when the frame means focus or selection.
- Don't use `double` or the half-block variants for more than one element per screen.

With a `title`, a Box is Qt's QGroupBox.

Reference: `lipgloss.NormalBorder()`, `RoundedBorder()`, `ThickBorder()`, `DoubleBorder()`, `BlockBorder()`, `OuterHalfBlockBorder()`, `InnerHalfBlockBorder()`. Titles are borrowed from Textual's `border_title`.

Motion: `reveal` draws the frame in from the top-left corner over `duration-slow`, then fades the content in; `revealDelay` (ms) staggers several boxes. `elevated` makes it a floating panel: frame, fill and the one-cell `shadow-overlay` rounded together at `radius-overlay`; use it only for floating panels. Frame colour changes cross-fade.
