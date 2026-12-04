# GitClient

A pattern, not a component: a lazygit-style client built only from the system's parts.

- Left, three rounded Boxes stacked with no gap: Branches (`*` and `success` for the current one), Changes (`[✓]` staged, a status letter in a tone: `M` `warning`, `A` `success`, `D` `error`), Commit (a TextInput).
- Right: the Diff of the selected file, then the Log, hashes in `warning`, authors in `accent`.
- The focused pane's frame turns `accent`; the others stay `border`. The cursor row is `bg-raised` with a `highlight` `▌`.
- The last rows are a StatusBar (mode `GIT`, branch, ahead and behind) and key help.
- A commit flashes once in a `snap` scope: it is a moment. Nothing else moves.

Keys: `j/k` move, `space` stages, `c` jumps to the message, `enter` commits.
