# MenuBar

A row of menus at the top of the screen: Qt's QMenuBar with QMenus.

- Provide: `menus` as `{label, items}`, `onAction(item)`, optional `right` (text at the right end), `cols`.
- Labels take an `&` before the mnemonic letter (`&File`); the letter is underlined and Alt with that letter opens the menu. F10 opens the first menu.
- Items are `{label, shortcut, disabled, checked, submenu, onSelect}` or `{separator: true}`; see Menu.
- Keyboard: Left and Right move between menus (open or not), Down/Enter opens, Escape closes and returns focus to the menu title.
- Pointer: once one menu is open, hovering another title switches to it.
- The bar uses `bg-bar` and `fg-bar`; the open title is a `highlight` fill.
- `defaultOpen` (a menu index) starts with a menu open (used by the preview).
