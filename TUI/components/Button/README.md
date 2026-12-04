# Button

Huh's button: a filled run with two columns of padding and one column after it.

- Provide: the label as children; `focused` for the default action; `onClick`.
- Keyboard focus paints the same `highlight` fill, so a focused and a hovered button look alike, as in a terminal.
- Do put buttons in a row and make the affirmative one first and `focused`.
- Do keep labels to one word where possible (`Yes`, `No`, `Deploy`).
- Don't add icons, borders or rounded corners.

Reference: `huh.ThemeCharm` focused and blurred buttons. The focused text is ink on `highlight` rather than Huh's cream, which is 2.3:1.

Motion: the `highlight` fill wipes in from the left on hover and focus (`duration-base`, `ease-glide`), the text cross-fades to `on-highlight`, and the focused button picks up `shadow-glow`.
