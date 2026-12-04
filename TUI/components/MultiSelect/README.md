# MultiSelect

Huh's multiple choice: `✓` in `success` for chosen options, `•` in `fg-muted` for the rest.

- Provide: `options`, `value` (array), optional `cursor`, `onChange`.
- The mark and the colour change together, so the state never depends on colour alone.
- In a MobileScreen each option is three rows tall (54px) with its label on the middle row, like Select's.

Reference: `huh.NewMultiSelect` with `ThemeCharm`.

Motion: the selector glides like Select's, and toggling swaps `•` for `✓` with a small scale-in. Enter or Space toggles the option under the cursor.
