# List

The Bubbles list: a title badge, a status line, two-row items, a paginator and help.

- Provide: `title`, `items` as `{title, description}`, `selected`, optional `status`, `pages`, `page`, `help`, `onSelect`.
- The selected item gets a light rail in `highlight-dim` at column 1, its title in `highlight` and its description in `highlight-dim`.
- Items are separated by one blank row and indented two columns.
- Do write descriptions as one short line.
- Don't put more than one list title on screen.

Reference: Bubbles `list.NewDefaultDelegate()` and `list.DefaultStyles()`.

The help line is a `Help`; pass `helpProps` to configure it (`{ auto: true }`, `{ defaultShown: false }`).

Motion: the selection rail glides between items, colours cross-fade, and items slide in one column with a 40ms stagger on mount. Arrow keys and `j`/`k` move the selection when the list has focus. Pass `selected` to control it or `defaultSelected` to start somewhere else.
