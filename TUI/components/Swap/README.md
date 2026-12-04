# Swap

Changes a one-row label by rolling: the old text rolls up out of its row while the new one rolls in from below. Copy becomes ✓ Copied; 3 unread becomes 4 unread.

- Provide: `swapKey` and the current child; optionally `enter` (default `roll-in`), `exit` (default `roll-out`), `aria-live`, `as`, `className`, `style`.
- Both labels share one cell, so the width is the wider of the two while they overlap; the row clips them.
- Set `aria-live="polite"` when the change matters to someone using a screen reader.
- Do use it for button labels after an action, counts and screen titles in an `AppBar`.
- Don't swap more than one row of text, or whole panels (that is `ScreenStack`).
