# Dialog

A floating `Box` over a scrim: an `accent` frame rounded at `radius-overlay` with its fill and the one-cell `shadow-overlay` rounded to match, two columns of padding, and buttons in a row at the bottom.

- Provide: `title`, children, `actions` (usually two `Button`s, affirmative first and `focused`), `open`, `onClose`, `cols`.
- Escape and a click on the scrim call `onClose`. The first button takes focus when it opens.
- `inline` positions it inside the nearest positioned parent instead of the viewport (for previews and embedded panes).
- Motion: the scrim fades in and the panel pops up six pixels with `ease-snap`; closing reverses both.
- Do keep the message to one or two lines and put the object of the action in `highlight`.
- Don't stack dialogs or put forms longer than three fields in one.

Reference: the dialog in Lip Gloss's layout example, and Lip Gloss v2's compositing for the floating layer.
