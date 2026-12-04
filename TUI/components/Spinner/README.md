# Spinner

An animated glyph from the Bubbles spinner set, at the Bubbles frame rates.

- Provide: `kind` (`dot` default, `line`, `minidot`, `jump`, `pulse`, `points`, `meter`, `ellipsis`), `label`, optional `tone`.
- `still` holds one frame; use it when the person prefers reduced motion.
- The glyph box is as wide as the longest frame, so text after it never shifts.
- `dot`, `minidot` and `jump` use Braille, which JetBrains Mono lacks; the browser falls back to another font for them. Prefer `line` or `points` where that matters.

Reference: Bubbles `spinner` frames.
