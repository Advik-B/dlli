# ScrollArea

A fixed-size area that scrolls its content by whole rows, with a TUI scrollbar: a light track in the last column and a heavy thumb. Qt's QScrollArea.

- Provide: children, `cols`, `rows`, `label`.
- The content area is two columns narrower than `cols` (the gap and the track). The thumb is `fg-muted`, `accent` while the area has focus, `highlight` while dragged.
- Drag the thumb, click the track to page, or use the wheel and keys; scrolling snaps to rows.
