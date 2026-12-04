# Tabs

The tab row from the Lip Gloss layout example: rounded tops, an `accent` baseline, and an open bottom under the active tab.

- Provide: `tabs` (labels), `active`, `onChange`, `cols` (baseline width).
- Each tab is three rows tall with one column of padding inside its frame. The row starts two columns in, so the baseline always has a run to the left of the first tab and never ends in a stub.
- Do keep labels to one or two words.
- Don't style the active tab with a fill; the open bottom is the indicator.

Reference: `examples/layout` in Lip Gloss.

The whole bar is one SVG: tab outlines and baseline share `stroke-light`, rounded tops at `radius-round`, and the active tab's sides turn into the baseline as `┘ └`.

Motion: when a tab becomes active, its bottom line parts in the middle and each half retracts into the tab's side, while the previous tab's halves grow back out to meet (`duration-base`, `ease-glide`). The lines stay anchored to the tab sides throughout, so the bar never shows a loose end. Labels cross-fade between `fg-muted` and `fg`. Left and right arrows move between tabs when one has focus.
