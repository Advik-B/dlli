# SpinBox

A number with `−` and `+`: Qt's QSpinBox and QDoubleSpinBox.

- Provide: `value` or `defaultValue`, `onChange`, `min`, `max`, `step` (decimals follow the step), `cols` (width of the number), `prefix`, `suffix`, `label`.
- Keyboard: Up/Down or `+`/`-` step, Page Up/Down step ten times, Home/End go to the limits. The wheel steps while it has focus.
- The number is right-aligned on a `bg-control` run with tabular figures; `−` and `+` are `accent` and fade to `fg-faint` at the limits.
- Motion: the new number rolls in from the direction of the change.
