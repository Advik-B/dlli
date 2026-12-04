# ColorPicker

An HSV colour field with a hue strip, hex and RGB entry and a row of swatches. It is the picker inside Qt's QColorDialog, and you can use it on its own.

- Provide: `value` or `defaultValue` (`#rrggbb`, default `#7571f9`) and `onChange`, which gets `#rrggbb`. Pass `original` to show the colour being replaced as "old" beside "new". `swatches` takes token names or CSS colours and defaults to the 16 `ansi-*` tokens; `[]` hides the row. `cols` and `rows` size the saturation/brightness field in cells (default 24 x 8).
- Layout: the field sits on the left with the hue strip under it at the same width. On the right are the new/old preview, a `hex` TextInput and `r g b` SpinBoxes (0–255). The swatches run underneath. The hex input takes six-digit hex only, and it applies as soon as what you type is valid.
- The field and hue strip are the only gradients here, and they show the colour itself. A swatch resolves its token in the current theme, so `ansi-blue` picks a different hex in dark and light.
- Greys keep their hue: when saturation or brightness reaches zero, the hue strip stays where it was.
- Keyboard: in the field, left/right and `h`/`l` change saturation by one column, and up/down and `k`/`j` change brightness by one row. Shift+left/right turns the hue by 15°. On the hue strip, left/right move one column and Shift moves 30°. The RGB SpinBoxes take SpinBox keys.
- Use it inside your own panel when the colour belongs to a form. Use `ColorDialog` when choosing a colour is a separate step with OK and Cancel.
