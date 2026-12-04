# Presence

Keeps its child mounted until its exit has played, so things leave as cleanly as they arrive.

- Provide: `show` and one child; optionally `enter` (default `print`), `exit` (default `clear`), `collapse`, `index`, `appear`, `onExited`, `as`, `className`, `style`.
- `collapse` closes the height after the exit, so the rows below slide up instead of jumping. Use it for every row removed from a list.
- `index` staggers the first entrance only; a row that comes back (an undo) arrives at once.
- `appear={false}` skips the entrance on first mount, for a list that remounts when you navigate back to it. Rows shown later still animate.
- While it leaves, the child is `aria-hidden` and `inert`.
- Do pair a removal with a `Toast` that offers `undo`, and put `flash` on the row when it returns, so people see where it landed.
- Don't wrap things that toggle many times a second, or nest two Presences around one element.

Reference: Purrimer's Presence, with its collapse.
