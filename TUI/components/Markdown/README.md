# Markdown

Markdown drawn the way Glamour's dark style draws it: a filled first heading, `##` prefixes, `•` bullets, `│` quotes, box-drawn tables.

- Provide: `source` (or children) and `cols`.
- Supports headings, paragraphs, **bold**, *italic*, ~~strike~~, `code`, links, lists (nested, ordered, tasks), quotes, fenced code (highlighted like CodeBlock), tables with alignment and rules.
- `#` is bold `badge-fg` on `badge-bg`; `##` and `###` are bold `accent`; inline code is `highlight` on `bg-raised`; links are underlined `info` with the address after them in `fg-muted`.
- The text only ever becomes elements: HTML inside it is shown as text, never run. Only `http`, `https`, `mailto` and `#` links are live; images print as `[image: alt]`.

Don't use it for UI copy (use Text), or for very long documents in one view.
