# ContextMenu

A Menu that opens where the person right-clicks inside an area: Qt's context menu.

- Provide: `items`, `onAction`, and the area as children.
- The menu opens snapped to the nearest cell under the pointer, with no item highlighted until the pointer or a key moves into it. A click outside or Escape closes it.
- `defaultPosition` as `[col, row]` starts it open (used by the preview).
