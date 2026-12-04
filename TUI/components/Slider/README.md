# Slider

A value on a track: a light line, a heavy `accent` fill up to a one-cell knob, and the value after it. Qt's QSlider.

- Provide: `value` or `defaultValue`, `onChange`, `min`, `max`, `step`, `cols` (track width), `suffix`, `showValue`, `label`.
- Drag anywhere on the track; the knob follows the pointer and the value snaps to `step`. Arrow keys and `h`/`l` step, Page Up/Down move a tenth, Home/End go to the ends.
- The knob is `fg`, `highlight` on hover, drag and focus (with a glow).
- Motion: clicks and keys glide the knob and fill (`duration-fast`); dragging follows the pointer exactly.
