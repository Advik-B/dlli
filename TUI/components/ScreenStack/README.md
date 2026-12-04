# ScreenStack

Moves between screens in a MobileScreen: pushes slide in from the right and pops slide back; tabs shift one column in the direction you moved.

- Provide: `screenKey` (changes when the screen changes), `order` (a number: higher means forward), `kind` (`push` or `tab` for this change) and the current screen as its child; optionally `className`, `style`.
- For a stack, `order` is its depth; for tabs, the tab's index. Use a large number for detail screens (`100`) so leaving one is always a pop.
- A push travels four columns (eight in `snap`) and the old screen leaves half that way; a tab travels one column (two in `snap`); the same order fades. Exits run at `duration-fast`.
- A forward push scrolls the MobileScreen body back to the top.
- The leaving screen is `aria-hidden`, `inert` and ignores taps.
- Do wrap the `AppBar` title in a `Swap` keyed by the title, so the header changes with the screen.
- Don't nest ScreenStacks, or use one for a Sheet's content (Sheets rise on their own).
