# Sheet

A floating panel that rises from the bottom edge over a scrim: the mobile replacement for a Dialog or Window.

- Provide: children, and optionally `title`, `actions` (usually two `Button`s, affirmative first), `open` (default true; false plays the exit, then unmounts), `onClose`, `closable` (default true: shows `×`), `inline` (position inside the nearest positioned parent, such as a MobileScreen, instead of the viewport) and `autoFocus` (default true).
- The panel has an `accent` frame on three sides, rounded top corners at `radius-overlay`, a `━━━━` handle in `fg-faint`, the title in bold `accent`, and pads the bottom by the safe area. It is never taller than the screen less three rows; its body scrolls.
- Close it by dragging the handle or title row down more than four rows (or flicking), tapping the scrim, tapping `×`, or pressing Escape. A short drag springs back. The panel follows the finger while dragging and settles with `duration-base` and `ease-glide`.
- Its content drags it too: when the body is scrolled to the top, pulling down moves the sheet instead of scrolling, and lets go the same way the handle does.
- The body pads one row above and below, so a control's reach is never clipped at its edges.
- It takes focus on open and gives it back on close.
- Do keep one Sheet open at a time; put a form in it with `Field`s.
- Don't make dragging the only way out: keep `×` unless the Sheet has its own Cancel, as `ActionSheet` does.
