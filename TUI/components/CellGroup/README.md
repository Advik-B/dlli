# CellGroup

A section of Cells inside a rounded Box, with the section title set into the top border and an optional note underneath.

- Provide: `title`, children (`Cell`s), and optionally `footer` (a note in `fg-muted`, wrapped on the grid) and `titleColor` (default `accent`).
- Groups stack with one blank row between them. The frame is `border`; it marks a section, not focus.
- Do write titles in sentence case without a trailing colon: `Notifications`, `Account`.
- Don't nest groups, or put anything other than Cells inside; a form belongs in a `Sheet` with `Field`s.

Reference: Lip Gloss's rounded border with a Textual border title.
