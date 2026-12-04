# Sparkline

A trend in one row of eighth blocks (`▁▂▃▄▅▆▇█`), one value per column.

- Provide: `values`, and optionally `cols` (resamples to that many columns), `min`, `max`, `color` (a token, default `chart-1`) and a `label` for screen readers.
- Put the number it ends on next to it, in `fg`: the line shows the shape, the number says the value.
- Screen readers hear "label: N values, low, high, last".
- Draws in once from the left over `duration-slow`; `reveal={false}` turns that off.

Don't use a Sparkline as the only place a value appears, or stretch it with CSS: it is text, so it is as wide as its values.
