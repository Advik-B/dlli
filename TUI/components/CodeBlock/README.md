# CodeBlock

Source code in a rounded frame: file icon and name on the top border, language on the bottom, line numbers in a gutter.

- Provide: `code` (or children), and `title` (a file name; the language comes from its extension) or `language`. Optionally `cols`, `startLine`, `lineNumbers`, `highlight` (line numbers to lift onto `bg-raised`), `markers` (`{12: {char, tone}}` in the gutter), `frame={false}` for no frame, `variant`, `color`.
- Languages: js and ts (also jsx, tsx, c, java and the like), python, go, rust, shell, json, yaml, toml, css, html, sql, plain.
- Colours are the theme's tones, so code passes contrast in Dark, Light and Phosphor: keywords `highlight`, strings `success`, numbers `warning`, functions and keys `info`, types `accent`, comments `fg-muted` italic.
- Long lines scroll sideways inside the frame; the frame keeps its width. The scroll area takes focus so keyboard users can scroll it.

Don't use it to edit code (use TextArea), and don't highlight more than three lines.
