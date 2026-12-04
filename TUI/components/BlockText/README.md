# BlockText

Letters drawn in pixels on the grid, for a splash, an empty screen or the wordmark. At scale 1 a pixel is half a cell (`▀ ▄ █`, 9 x 9 px), so a letter is 5 columns by 3 rows; at `scale={2}` a pixel is two whole cells.

- Provide: `text` (or children); optionally `color` (default `accent`), `scale`, `shadow` (a copy in `border`, one column right and one row down, like `shadow-overlay`), `shadowColor`, `reveal` (draws in once).
- Letters A to Z, digits and `. , ! ? - _ : / > < ( ) + = # * ' @ & |`; anything else prints as `?`.
- It is a `role="img"` labelled with the text.

One BlockText per screen, never in a control, and never for anything people must read quickly: it is a picture of words.
