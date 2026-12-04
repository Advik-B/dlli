# Switch

An on/off toggle drawn as a one-cell knob on a heavy track: `█━━━` becomes `━━━█`.

- Provide: `label`, `checked` or `defaultChecked`, `onChange`, `disabled`.
- Off: knob `fg-muted`, track `fg-faint`. On: knob and track `success`.
- Use it for settings that take effect at once; use Checkbox for choices that are saved with a form.
- Motion: the knob glides four columns with `ease-snap`; colours cross-fade.

Reference: Textual's Switch.
