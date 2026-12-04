# Menu

A floating list of commands: Qt's QMenu, used by MenuBar and ContextMenu and on its own.

- Provide: `items`, `onAction(item)`, `onClose`, optional `cols` (default: fits the longest label plus the shortcut column).
- Items: `label`; `shortcut` (right-aligned, `fg-muted`); `disabled` (`fg-faint`, skipped by the keyboard); `checked` (`true` or `false`: adds a `✓` column); `submenu` (items for one level of submenu, marked `▸`, opened by hover, Right or Enter); `onSelect`. `{separator: true}` draws a rule that meets the frame.
- Keyboard: Up/Down and `j`/`k` move, Home/End, Enter or Space activates, Right opens a submenu, Left or Escape closes it.
- The highlight bar is `selection-bg`; it glides between items. The frame turns `accent` while the menu has focus.
