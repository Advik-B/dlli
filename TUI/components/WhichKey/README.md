# WhichKey

Press the leader, see every key you can press next; groups open, actions run. Like which-key in Neovim and Helix.

- Provide: `keymap`, an object of keys to `{label, run?}` or `{label, children}`. Optionally `leader` (default space), `delay` before the panel shows (default 300ms, so fast typists never see it), `onRun(path, node)`, `onMiss`, `cols`, `colCols`, `title`, `hint`, `hintText`.
- Groups print `+label` in `accent`; keys are bold `highlight`; the bottom border shows the keys typed so far (`spc g`).
- `esc` closes, `backspace` steps back a level. Keys typed into an input never trigger it.
- When closed it shows a one-line hint (`spc commands`), which `hint={false}` removes.

Keep each level to a dozen keys or fewer, and use the first letter of the word where you can.
