# ActionSheet

A Sheet of actions and a full-width Cancel: the mobile replacement for `Menu`, `ContextMenu` and a toolbar overflow.

- Provide: `items`, `open`, `onClose`, and optionally `title`, `description` (one `fg-muted` line under it), `onAction` (called with the chosen item), `cancelLabel` (default "Cancel") and `inline`.
- An item is `{ label, icon, description, tone, disabled, checked, submenu, keepOpen, onSelect }`, or `{ divider: true }` for a rule between groups.
- `icon` sits in a `bg-control` tile on the left. `description` adds a `fg-muted` line under the label.
- `checked` (true or false) makes a toggle: `role="menuitemcheckbox"` and a `success` ✓ on the right when on. Choosing it calls `onSelect`; set `keepOpen` to leave the sheet open.
- `submenu` (an array of items) shows `›` on the right. Choosing it pushes the submenu into the same sheet with a `←` row back; the sheet resets to the top level after it closes.
- Choosing an action calls `onSelect`, then `onAction`, then `onClose`.
- Mark a destructive action with `tone: 'error'` and put it last, after a divider; its label says what it does (`Delete build`), so colour repeats the word.
- Cancel is three rows of `bg-control`; it fills `highlight` while pressed or focused.
- Do put the most common action first.
- Don't put more than six actions in one level, or ask for confirmation in a second ActionSheet: a destructive action that can be undone shows a `Toast` with `undo` instead.

Reference: Purrimer's action sheet.
