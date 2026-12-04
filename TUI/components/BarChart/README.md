# BarChart

Bars of whole blocks with an eighth-block tip, so a bar ends between cells without leaving the grid.

- Provide: `data` (`[{label, value, color?}]`), `cols` (the longest bar), and optionally `max`, `unit`, `digits`, `labelCols`, `label`.
- `orientation="vertical"` draws columns `rows` tall and `barCols` wide (default 2) with a `gap`, labels under them.
- Horizontal bars put the label left in `fg` and the value right in `fg-muted`: the value is always printed, so colour is never the only key.
- Colours: `chart-1` by default; give each bar a `color` only when the colour means something you also say in words.
- Draws in once over `duration-slow`; vertical bars rise from the axis.

Don't sort by anything but value or a natural order (days, versions), and don't put more than about 12 bars in one chart.
