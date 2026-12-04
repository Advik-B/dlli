# Stagger

Wraps each child and staggers their entrance on first load: 40ms apart in `glide`, 60ms in `snap`, one `duration-type` in `terminal`.

- Provide: children; optionally `name` (default `print`), `as`, `itemAs`, `itemClassName`, `className`, `style`.
- The first twelve children are staggered; from the thirteenth on they arrive together, so long lists never keep people waiting.
- Children added after the first load arrive at once.
- Cells inside keep their rules between rows.
- Do use it for a list's first appearance after loading, or the lines of a result.
- Don't restagger a list people return to all day; use `Presence` with `appear={false}` for those rows.
