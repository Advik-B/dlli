# Checkbox

A two-state (or mixed) check: `[✓] Label`. Qt's QCheckBox.

- Provide: `label`, `checked` or `defaultChecked`, `onChange`. `checked: "mixed"` shows `[-]` for a partly selected group; clicking it checks it.
- Brackets are `fg-muted`, the tick `success`. Keyboard focus turns the brackets `highlight` with a glow and the label `highlight`.
- Space or Enter toggles (it is a button with `role="checkbox"`).
- Motion: the tick and dash scale in with `ease-snap`.
- Use MultiSelect inside forms that list options; use Checkbox for standalone settings.

Reference: Textual's Checkbox (state shown inside a mark, label after it).
