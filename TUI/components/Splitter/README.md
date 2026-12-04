# Splitter

Two panes divided by a line you can drag: Qt's QSplitter.

- Provide: two children; `orientation` (`horizontal`: side by side, `vertical`: stacked); `size` or `defaultSize` (first pane, in columns or rows); `onChange`; `min`, `minAfter`; `cols`, `rows` (default: fill the parent).
- The handle is one cell, drawn as a light box line; hover, focus and dragging thicken it to `stroke-heavy` in `accent`. A splitter nested in the other direction reaches into its parent's line so the two form a junction.
- Drag follows the pointer and settles on a whole cell. Arrow keys move one cell, Shift and arrows five.
