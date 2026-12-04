# Diff

Changes between two versions: unified by default, side by side with `split`.

- Provide: `patch` (a unified diff), or `oldText` and `newText` (compared line by line). Optionally `title` (file name, sets the language), `language`, `split`, `context` (lines around a change, default 3), `cols`, `frame={false}`.
- Added lines carry `+` in `success` on a 6% `success` wash, removed lines `-` in `error` on an `error` wash; the mark says it, the colour repeats it. Code inside keeps its highlighting.
- The frame's bottom border counts the change: `+3 -2`.
- Hunk headers (`@@ -1 +1 @@`) are `info`.

Don't diff generated files or more than a few hundred lines in one view.
