# FileManager

A pattern: Miller columns in the manner of ranger and yazi, built from Box, Icon, CodeBlock, Markdown, StatusBar and Help.

- Three panes in a row with a one-column gap: the parent folder, the current one (its frame `accent`, its cursor row `selection-bg`), and a preview of what is under the cursor (a folder's contents, a CodeBlock, or Markdown for `.md`).
- File icons come from `TUI.fileIcon`: folders bold `accent`, a tone per language. The name always says it; the icon only helps you scan.
- The status bar holds the path, the size and the position; key help is the last row.
- Reads any `fs` with `list(path)`, like FileDialog: `TUI.createMemoryFS` builds one from an object.

Keys: `h/j/k/l` or arrows, `enter` opens, `backspace` goes up.
