# ColorDialog

A `ColorPicker` in a `Dialog` with OK and Cancel, as Qt's QColorDialog.

- Provide: `value` (the starting colour, `#rrggbb`, which is also shown as "old"), `onAccept`, which gets the chosen `#rrggbb`, and `onCancel`. Optional: `open`, `inline`, `title` (default "Select colour") and `swatches`, which is passed to the picker.
- The dialog does not close itself. Set `open` to false in both `onAccept` and `onCancel`. Cancel, Escape and a click on the scrim all call `onCancel`. With `inline`, Escape does nothing, as for any inline `Dialog`.
- Edits stay inside the dialog until OK. Opening it again, or passing a new `value`, resets the working colour to `value`.
- The panel is 58 columns wide and follows `Dialog`: `rounded` `accent` frame, `radius-overlay`, `shadow-overlay`, `scrim`. OK is the focused Button.
