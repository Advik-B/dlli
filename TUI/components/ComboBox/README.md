# ComboBox

A drop-down list: the current value on a `bg-control` run with `▾`, and a floating panel of options. Qt's QComboBox.

- Provide: `options` as `{label, value, disabled}`, `value` or `defaultValue`, `onChange`, `cols` (width), `placeholder`, `label`.
- Keyboard: Down, Up, Enter or Space opens; arrows, Home and End move; Enter or Space chooses; Escape or Tab closes; typing a letter jumps to the next option that starts with it.
- The panel is the floating-panel frame (`radius-overlay`, `shadow-overlay`); the highlight bar uses `selection-bg` and glides between rows. Focus and the open state show an `accent` rail on the left of the control.
- In a MobileScreen the button reaches 54px and it opens a bottom Sheet instead of a panel: a list of Cells (icon, label, `description`, a ✓ on the current one) that chooses on tap, or with `mobile: 'wheel'` a Picker and a Done button. Use the wheel for ordered values (sizes, counts), the list when options need a description. Menus opened from a MenuBar or ContextMenu get 54px rows.
- Options may carry `icon` and `description`; the desktop panel shows the label only.
- `defaultOpen` starts it open (used by the preview).
- Motion: the panel pops in, the arrow flips, the bar glides.

Reference: Textual's Select.
