# LineChart

Lines plotted in Braille dots: each cell holds 2 x 4 dots, so a 40 x 8 chart has 80 x 32 points.

- Provide: `series` (`[{name, values, color?}]`) or `values`, plus `cols`, `rows`, and optionally `min`, `max`, `digits`, `xLabels`, `fill` (dots under the first series), `legend`, `label`.
- The y axis prints the top, middle and bottom values with `┤` ticks, in `fg-muted`; `└───` closes it.
- Each series takes the next `chart-*` colour and is named in the legend; two series cross freely, because each draws on its own layer of dots.
- The Braille comes from TUI Braille, bundled with the fonts, whose dots sit exactly on the cell: never set a chart in a font without it.
- Screen readers hear each series' count, low, high and last value.

Don't plot more than three series in one chart, and don't use it for parts of a whole.
