# TreeView

An expandable tree with a moving selection: Qt's QTreeView, drawn like the Lip Gloss tree.

- Provide: `root` as `{label, children, id, tone, expanded}` (a child may be a string), `expandDepth` (levels open at start, default 1), `selected` or uncontrolled, `onSelect(id, node)`, `onToggle(id, open)`, `onActivate`, `enumerator`, `cols`.
- Nodes with children get `▸`, which turns to `▾` when open; leaves get none, as in Textual's Tree.
- Keyboard: Up/Down and `j`/`k` move; Right opens a node or steps into it; Left closes it or jumps to the parent; Enter or Space toggles; Home/End.
- Selection is a `bg-raised` bar, `selection-bg` while the tree has focus; it glides between rows. Newly shown rows slide in.

Reference: Textual's Tree.
