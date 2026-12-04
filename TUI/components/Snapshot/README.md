# Snapshot

`TUI.snapshot(element, {format})` turns a mounted screen back into terminal text, the way Rich and Textual export a screen.

- `format: "text"` gives plain text: box frames become `┌─┐ ╭─╮ ┏━┓ ╔═╗`, rules `─`, thin rails and bars `│ ┃ ─ ━`, filled runs spaces.
- `format: "ansi"` adds 24-bit colour, bold, italic and underline as SGR codes. Text bigger than `body` is written with kitty's text sizing protocol (OSC 66, `s=2…7`), so a `scale-4` number comes out 4 x 4 cells in kitty.
- `format: "svg"` gives an SVG: fills as rects, text as JetBrains Mono at its cell positions. It names the font; embed the font yourself if the SVG leaves your system.
- `format: "grid"` returns the cells themselves: `{width, height, cells: [{ch, fg, bg, bold, italic, underline, scale}]}`.
- It reads layout from the page: take it after motion settles. Gradients come out as their first colour, SVG drawings (the Tabs outline, the cover) are skipped.

Use it for docs, bug reports and tests: a snapshot diff catches a screen that changed.
