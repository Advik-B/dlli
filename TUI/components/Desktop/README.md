# Desktop

The ground that Windows float on: a positioned area with a faint dot at every second cell, which keeps track of which window is in front.

- Provide: `Window`s as children; `cols` and `rows` for a fixed size (default: fill the parent); `pattern: false` for a plain ground; `defaultFocus` (a window id).
- Windows are clamped inside it and snap to its cell grid.
- Use one Desktop per screen region that holds windows. A full-screen app can make the whole screen a Desktop.
