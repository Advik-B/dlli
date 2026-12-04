# EmptyState

What a screen shows when there is nothing in it yet: a small mark, a title, one line of help and at most one action, printing in that order.

- Provide: `title`; optionally `description`, `action` (one `Button`), `mark` (any node; the default is a rounded Box holding a `>` prompt and a blinking cursor, like a shell waiting for input; `false` hides it), `motion` (default `print`), `role`, `className`, `style`.
- The title is bold `accent`; the help is `fg-muted`. Everything stays left on the grid.
- **Voice.** Say what is empty and what happens next, warmly and plainly. A short fragment is welcome: "Inbox zero. Enjoy the quiet." "No alerts. We'll list anything that needs you here." Not "Oops! Nothing here!", not "No data", no emoji.
- The action is a verb first, one to three words: "Write a message", "Show all".
- Wrap the empty state that follows an accomplishment (an inbox cleared, a checklist done) in `MotionScope kind="snap"`; empty search results and filters stay `glide`.
- Don't use it for errors (say what failed and how to retry) or while loading (that is `Skeleton`).

Reference: Purrimer's empty-state voice.
