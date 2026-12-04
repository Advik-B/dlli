# Stat

The one number a screen is about: a label, the value at `scale-4` (each digit 4 x 4 cells), a change and a trend.

- Provide: `label`, `value`; optionally `unit` (set in `fine`), `size` (2 to 4, default 4), `delta` with `goodWhen` (`up` or `down`), `deltaUnit`, `caption`, `trend` (a Sparkline), `format`, `digits`.
- The delta reads `↑ 48` or `↓ 31 ms`: the arrow and the number say it; `success` or `error` repeats whether that is good.
- When the value changes it rolls to the new one over `duration-slow`; digits are tabular so nothing jitters, and screen readers hear only the final value. Reduced motion jumps.
- One Stat at size 4 per screen; a row of them steps down to size 2 or 3.

Don't roll values that change every second (pass the number plainly with `duration: 0`), or roll money in a confirmation.
