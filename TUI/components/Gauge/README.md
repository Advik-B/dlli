# Gauge

A meter for a value with limits: `▕████████┊░░░░┊░░▏ 81% high`.

- Provide: `value` (0 to 1), `label`, `cols`, and `thresholds` (`[{at, tone, word}]`); optionally `tone` and `word` for the value below every threshold (default `success`).
- Each threshold shows as `┊` in the empty track. Past one, the fill takes its tone and the word prints after the percentage: the word says it, the colour repeats it.
- It is a `role="meter"`; screen readers hear the percentage and the word.

Use Progress for work that finishes, Gauge for a level that goes up and down. Don't use more than two thresholds.
