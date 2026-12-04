# Heatmap

A grid of values drawn as shade blocks: `░ ▒ ▓ █` from low to high, and `·` for none.

- Provide: `data` (rows of numbers), and optionally `rowLabels`, `colLabels` with `colStep` (print every nth), `cellCols` (default 2, so a cell is square), `min`, `max`, `color`, `unit`, `label`.
- The density of the block carries the value, so it reads in every theme and without colour; the colour (`chart-1`) only repeats it.
- Each cell has a tooltip with its value; the legend reads "less ░▒▓█ more".

Don't use more than the four shades plus empty, and don't use a Heatmap where people need exact values: use a Table.
