# Toast

A short message in a floating panel one row above the TabBar, with an optional action such as `undo`. It leaves on its own.

- Provide: `message`, and optionally `tone` (`success`, `error`, `warning`, `info`), `action` (`{ label, onClick }`), `open` (default true), `onClose`, `duration` in ms (default 4000; 0 keeps it until closed), `offset` in rows from the bottom (default 4: above a TabBar) and `inline`.
- The tone sets the mark (`✓`, `*`, `!`, `•`) and the frame colour. The panel sits on `bg`, where every tone passes 4.5:1 in both themes; on `bg-bar` several fail in light, so it never uses that ground.
- It rises one row and fades in with `duration-base` and `ease-glide`. Touching, hovering or focusing it holds the timer.
- Swipe it sideways to dismiss it: it follows the finger, fades as it goes, and past six columns (or with a flick) leaves the way it was thrown. Holding it pauses the timer.
- `success` and `info` are announced politely (`role="status"`); `error` interrupts (`role="alert"`).
- Do keep the message to one line at 40 columns and the action to one word.
- Don't stack toasts: show the newest, and don't use a Toast for anything the person must read or act on before going on; that is a `Sheet`.
