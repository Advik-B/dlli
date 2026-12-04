# Window

An ImGui-style subwindow drawn as a TUI panel: a rounded frame with the title in the top border, a collapse arrow, an optional close button, a scroll thumb on the right frame line, and a resize grip in the bottom-right corner of the frame.

- Provide: `title`, children, `x`, `y`, `cols`, `rows` (all in cells), and optionally `id`, `closable`, `onClose`, `collapsible` (default true), `resizable` (default true), `draggable` (default true), `minCols`, `minRows`, `onMove`, `onResize`, `onCollapse`. Put it inside a `Desktop`.
- `x`, `y`, `cols`, `rows`, `collapsed` and `focused` can be controlled; leave them out after the first render and the window keeps its own state.
- Drag the title bar to move it; drag the bottom-right corner to resize. That corner is drawn as a heavy stroke over the frame's own arc: `fg-faint` at rest, `accent` when the window is in front, `highlight` on hover and while dragging. It follows the pointer freely and settles on the cell grid when released (`duration-fast`, `ease-snap`), so it always comes to rest like a terminal pane.
- Click anywhere in it to bring it to the front. The front window's frame is `accent` and its title bold; the others drop to `border` and `fg-muted`. While dragging, the frame turns `highlight`.
- `▾` or a double-click on the title collapses it to its title bar; the arrow turns to `▸`. `×` closes it with a short exit.
- Keyboard, with the title bar focused: arrows move one cell, Shift and arrows resize by one cell, Enter or Space collapses, Escape or `w` closes.
- Content scrolls inside; the native scrollbar is hidden and a thumb rides on the right frame line, `accent` when the window is in front.
- Do size windows so their content fits at rest; scrolling is for logs and long lists.
- Don't put a Window inside a Window, or use it for a confirmation: that is a `Dialog`.

Reference: Dear ImGui's windows (title bar, collapse, close, resize grip, focus order), drawn with Lip Gloss's rounded border.
