# Tree

The Lip Gloss tree: branches drawn with box-drawing text (`├──`, `╰──`, `│`), so they match a terminal exactly.

- Provide: `root` as `{label, children}`, where a child is a string or another node; optional `tone` per node; `enumerator` (`rounded` or `default`).
- The root is bold; branches are `fg-faint` because they are decoration.
- Don't colour branches to carry meaning; put meaning in the labels.

Reference: `lipgloss/tree` with `tree.RoundedEnumerator`.

Motion: `reveal` slides the lines in one by one, 45ms apart.
