# Chat

A pattern for a phone: a MobileScreen with an AppBar, a thread, and a composer pinned above the safe area.

- Each run of messages from one person starts with their name in bold (`accent`, or `highlight` for you) and a time in `fg-muted`, then the messages on a `│` rail like a Markdown quote: `border` for others, `highlight` for you. No bubbles: a TUI has no round speech boxes.
- Messages are Markdown, so `code`, **bold** and links work.
- While a reply is coming, `points` Spinner and "lena is typing" in `fg-muted`; never a Spinner on its own.
- The composer is a TextInput and a Button on `bg-bar`; Enter sends.
- New messages Stagger in once; the thread scrolls to the newest.
