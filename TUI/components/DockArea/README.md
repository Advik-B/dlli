# DockArea

Panels docked as tabs in left, right, bottom and center regions, or floating as `Window`s: Qt's QMainWindow dock areas with QDockWidget panels.

- Provide `panels`: `[{ id, title, content, closable, floatCols, floatRows }]`. `closable` defaults to true; a floated panel opens at `floatCols` x `floatRows` (default 34 x 10). Set `cols` and `rows` for the whole area.
- Layout: `defaultLayout`, or a controlled `layout` with `onLayoutChange`. Its shape is `{ left, right, bottom, center: { panels: [ids], active, size }, floating: [{ id, x, y, cols, rows }] }`. `size` is columns for left and right (default 26 and 30) and rows for bottom (default 8). With no layout, every panel is a tab in the center. Save `onLayoutChange` output to restore an arrangement.
- Each region has a tab row; the active tab's region shows `⊡` (float) and `×` (close) at the right. `onClose(id)` is called after a panel leaves the layout. An empty center reads `emptyText` (default "Drop a panel here").
- Drag a tab to move it. Dropped within five columns of the left or right edge, or three rows of the bottom, it docks there. Dropped on a region's tab row, it joins that region. Dropped anywhere else, it floats as a `Window`. Drag a floating window onto a target to dock it again. While you drag, the target shows an outline labelled `dock <side>`.
- The one-cell handles between regions resize them in whole cells, from 8 cells up to half the area.
- Keyboard: Enter or Space on a tab shows it. Alt+left, Alt+right and Alt+down dock it to that side; Alt+up moves it to the center. Alt+F floats it and Alt+W closes it. Floating windows take `Window` keys.
- Use `DockArea` when panels should snap into a fixed layout, as in an editor or inspector. Use `Desktop` with `Window`s when people arrange everything freely.
