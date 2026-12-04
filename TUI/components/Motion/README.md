# Motion

Plays one catalog animation on its element when it mounts; change `replay` to play it again.

- Provide: `name` and children; optionally `index` (stagger position; the thirteenth on arrive together), `cols` (for `type` and `backspace`: how many columns to reveal), `replay`, `as`, `className`, `style`.
- The catalog, as classes on any element with `tui-m`:
  - **Enter and exit pairs:** `print` and `clear` (the default: rows, cards, empty states arrive from half a row below), `drop` and `lift` (from above: top notices), `type` and `backspace` (a clip reveals whole columns, one per `duration-type`, in every scope), `fade-in` and `fade-out`.
  - **Feedback on something already on screen:** `flash` (where a change landed: a `bg-control` fill fades out), `shake` (one column left and right in hard steps: a wrong password, always with a message), `bell` (two blinks, the terminal's visual bell: a count that just changed).
  - **Used by the components:** `roll-in` and `roll-out` (Swap), `push-*` and `tab-*` (ScreenStack).
- Plain HTML: `<div class="tui-m tui-m-print">`. Put `tui-m-stagger` on a parent to number its children.
- Every class reads the nearest MotionScope. Under reduced motion every animation ends at once.
- Do keep a class on a wrapper when the element already uses `transform`.
- Don't loop attention: `bell` once is a notification, forever is a nag. Don't animate on every keystroke.
