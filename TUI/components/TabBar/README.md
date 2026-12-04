# TabBar

Bottom navigation for a MobileScreen: two to five tabs, each a character over a label, with a heavy `highlight` rail that glides along the top rule to the active tab.

- Provide: `items` (`[{ icon, label, badge }]`), and `active` with `onChange` to control it, or `defaultActive` to let it keep its own. `label` names the `nav` (default "Main").
- Three rows tall: the rule runs through the first row, the icon sits on the second, the label on the third. Tabs share the width equally.
- The active tab is `highlight` with a bold label and `aria-current="page"`; the others are `fg-muted`. `badge` shows a count on a `highlight` fill beside the icon.
- The rail glides with `duration-base` and `ease-glide` (never `ease-snap`: it must meet the rule).
- Keyboard: Left and Right or `h` and `l` move between tabs, Home and End jump.
- Do keep labels to eight characters at four tabs, six at five; longer ones end in `…`.
- Don't use it for filters inside a screen: that is a `SegmentedControl`.

Reference: the Bubbles tabs gap, laid along a bottom rule.
