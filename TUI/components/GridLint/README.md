# GridLint

A development overlay: draws the 9 x 18 grid faintly over its children and outlines everything that is off it. The badge in the corner counts what it found.

- Wrap a screen: `<GridLint hotkey="ctrl+g">…</GridLint>`. Optionally `on`/`defaultOn`, `badge={false}`, `tolerance` (px, default 0.6), `settle` (ms to wait after a change, default 600), `onReport(issues)`.
- It flags painted boxes (a fill or a border) whose position or size is not whole cells, text in a size that is not a cell scale (12, 15, 30, 45, 60… px), line heights that are not whole rows, and text that starts between columns.
- It skips what is moving (a transform or a running animation), what is hidden, `aria-hidden` decoration, SVG, and real inputs inside a MobileScreen (16px by design). Mark anything else with `tui-gridlint-ignore`.
- The same check runs without the overlay: `TUI.gridLint(element)` returns `[{element, rule, detail}]`, so a test or CI job can fail a screen that drifts.

For development only: leave it out of shipped screens.
