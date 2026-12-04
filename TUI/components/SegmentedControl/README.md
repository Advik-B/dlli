# SegmentedControl

Two to four mutually exclusive choices on one row, drawn as a `bg-control` run with a `highlight` thumb that glides to the chosen segment.

- Provide: `options` (`[{ label, value }]`), `value` with `onChange` to control it, or `defaultValue`, and `label` for the group's accessible name. `block` stretches it to the full width with equal segments.
- Segments are as wide as the longest label plus four columns. The row is one cell tall but each segment's tap area reaches one row above and below (54px), so leave those rows free of other controls.
- The chosen segment is `on-highlight` on `highlight`; keyboard focus adds `shadow-glow` to the thumb. The thumb moves with `duration-fast` and `ease-snap`.
- Keyboard: arrows or `h` and `l` move and choose, Home and End jump (`role="radiogroup"`).
- Do use it for filters and views inside a screen (`all • unread • flagged`, `day • week • month`).
- Don't use it for navigation between screens (that is a `TabBar`) or for more than four options (use a `CellGroup` with `selected` Cells).
