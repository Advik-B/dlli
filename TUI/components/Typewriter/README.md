# Typewriter

Text that types itself out, or decodes from noise, one cell at a time, with a blinking block cursor.

- Provide: `text`, optional `mode` (`type` default, `scramble`), `speed` (ms per character, default `duration-type`), `delay`, `cursor` (`true`, `false` or `"while-typing"`), `tone`, `bold`, `block`, `onDone`.
- Change the `key` to replay it.
- Do use it for one line that matters: a command being run, a result arriving, a heading on first load.
- Don't type out paragraphs or anything the person must read quickly. Screen readers get the full text at once; with reduced motion it renders complete.
