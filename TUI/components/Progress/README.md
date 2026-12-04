# Progress

The Bubbles progress bar: a `progress-from` to `progress-to` blend in half-cell steps, `░` for the rest, and a percentage.

- Provide: `value` (0 to 1), `cols`, `showPercent`.
- The blend spans the whole bar, so the colour at the tip shows how far along it is.
- Don't put a label inside the bar.

Reference: Bubbles `progress.WithDefaultBlend()`.

Motion: the fill glides to each new value over `duration-slow` instead of jumping a cell at a time; `stepped` restores half-cell steps. `indeterminate` sweeps a short blended segment across the track.
