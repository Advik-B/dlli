# RadioGroup

One choice from a few, `(●) Label`. Qt's QRadioButton in a group.

- Provide: `options` as `{label, value, disabled}`, `value` or `defaultValue`, `onChange`, `orientation` (`vertical` default, `horizontal`), `label` for screen readers.
- Arrow keys and `h`/`j`/`k`/`l` move the choice and focus together, as Qt does; only the chosen radio is in the tab order.
- The dot is `success` and scales in; the parentheses stay `fg-muted`.
- Use a ComboBox past about five options.

Reference: Textual's RadioSet.
