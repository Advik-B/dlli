# Logos

The TUI wordmark: `TUI` in BlockText's 5 x 5 pixel letters, each pixel 18 x 18 px (two cells), with a hard shadow one pixel down and right.

- `tui-wordmark-dark.svg`: `accent` (#7571f9) letters, `border` (#585858) shadow, for dark grounds (`bg` #171717).
- `tui-wordmark-light.svg`: Light's `accent` (#5a56e0) and `border` (#bcbcbc), for light grounds.
- `tui-mark.svg`: a square for app icons and favicons, a `highlight` `>` prompt and a `success` block cursor on `bg`.

Keep clear space of one pixel (18 px) around the wordmark. Scale it only by whole numbers so pixels stay square and sharp. Never recolour it outside the theme's own `accent` and `border`, and never set it in a font.
