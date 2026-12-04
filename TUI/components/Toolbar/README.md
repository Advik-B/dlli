# Toolbar

A row of tool buttons: a glyph and a label each, with separators. Qt's QToolBar with QToolButtons.

- Provide: `items` as `{icon, label, onClick, checked, disabled, tone, tooltip}` or `{separator: true}`; `showLabels: false` for an icon-only bar (labels become accessible names and tooltips); `label` for the bar.
- Icons are characters from the font: `▶ ■ ⊕ ⊖ ◆ ◂ ▸ ✓ ✗ ⌘ ⏎`. They are `accent`; `tone: "success"` or `"error"` recolours one.
- `checked` tools (toggles) sit on a `bg-control` fill. Hover is `bg-raised`; keyboard focus is a `highlight` fill.
- Left and Right move between tools; only the first is in the tab order.
