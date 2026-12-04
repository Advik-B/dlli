# Traceback

An exception the way Rich prints one: a rounded `error` frame, each stack frame with its source, the failing line marked `❱`.

- Provide: `frames` (`[{file, line, fn, source: {start, lines}}]`, outermost first) and `error` (`{type, message}`); optionally `title`, `cols`.
- In each frame the file is `info`, the line number `warning`, the function `success`; the source is highlighted by the file's language with the failing line on `bg-raised`.
- The last line says what went wrong in words: `KeyError: 'port'`, with the type in bold `error`.

For developers only. People using the product get a message that says what to do next, not a stack.
