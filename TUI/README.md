## Principles

- A screenshot of any app made with this design system should make people think this is some form of a TUI.
- Use rich and texual libraries as reference, since they can even export to svg.

The visual reference is Charm's open-source terminal stack: Lip Gloss for borders and layout, Bubbles for components, Huh for forms. Textual is the second reference, for widgets Charm doesn't have (border titles).

TUI is TUI-like, not a terminal replica. A screenshot must read as a terminal app; a screen in motion should feel better than one. Nothing here is bound to a TTY: screens resize, scroll, take a mouse, animate smoothly and run in a browser.

What keeps the screenshot honest:

1. **Text on the grid.** Every character sits in a 9 x 18 px cell: JetBrains Mono at 15px with an 18px line. Layout distances are whole columns (`col-1` = 9px) and rows (`row-1` = 18px).
2. **Sizes in whole cells.** Text is `body` (15px/18px) unless it has a reason not to be. Bigger text fills whole blocks of cells, the way kitty's text sizing protocol draws it: at `scale-2` every character is 2 x 2 cells, at `scale-3` 3 x 3, so a headline still lines up with every column below it. Smaller text, `fine`, is a 4/5 scale inside one row whose run rounds up to whole columns. Hierarchy comes first from `bold`, tone and position; size is for one headline or one number per screen, and for fine print.
3. **Lines look drawn with box characters.** Borders, rules and rails sit at the centre of their cells at the glyph weights (`stroke-light` 1.5px, `stroke-heavy` 3px, `stroke-double` 4.5px). Corners are square, except a `rounded` border's `radius-round` (4.5px), which is the arc of `╭`, and floating panels, which round frame, fill and shadow together at `radius-overlay` (9px).
4. **Flat at rest.** Surfaces differ by fill colour, in runs of whole cells.

What the web adds:

- **Motion between cells.** Selectors, rails and highlight bars glide from row to row; the tab opening slides; frames draw in; text types out; progress fills smoothly instead of in half-cell jumps. Things may pass between cells while they move; they come to rest on the grid.
- **One elevation.** Floating panels (Dialog, Window) round their corners at `radius-overlay` and cast `shadow-overlay`, a hard shadow exactly one cell down and right, the way TUIs fake depth. A Dialog also dims the screen with `scrim`. A Spotlight (the first-run tour) washes out all but one part with `veil` and rings that part in `highlight`, so it reads apart from the `accent` focus border.
- **Glow for focus.** The focused Button and a focused selector carry `shadow-glow`, a faint phosphor glow. Panels never glow.
- **Gradients only with meaning.** The Progress blend, and nothing decorative.

## Content

- Write in sentence case. Field titles end with `?` when they ask something: `Create it?`, `Project name`.
- Address the person as "you" only when you must; most strings are labels.
- Key help uses the keys a terminal user types, lowercase: `↑/k up • ↓/j down • / filter • q quit`. It is always optional: `?` or a click hides it, a faint `? keys` hint remains, and the choice is remembered. Mouse-first screens can start it hidden or put it in `auto` mode, which hides it after a click and brings it back on a navigation key.
- Status words beat colour: `✓ done`, `* required`, `error: no such file`. Colour repeats the word; it never replaces it.
- No emoji in UI chrome. Unicode symbols that live in terminals are fine: `✓ • › → ← ↑ ↓ ░ ▌ █ ⣾`, and Nerd Font icons beside a word (see Iconography).
- Numbers right-align in tables. Paths and commands appear as-is, in `fg`.

## Colour

The ground is the terminal: `bg` with `fg` on it. Everything else is a foreground colour on that ground, or a small filled run of cells.

- Body text: `fg` on `bg`. Secondary text (descriptions, counts, help descriptions): `fg-muted`.
- Decoration only (separators, branch lines, placeholder text, inactive dots, empty progress): `fg-faint`. It is below 4.5:1 on purpose; never put information only there.
- Titles and focus: `accent`. Field titles are bold `accent`; the focus rail, focused frames and tab outlines are `accent`.
- Prompt and selection: `highlight`. The `> ` prompt, the selector, the selected list item, the focused Button fill (text `on-highlight`).
- State: `success` (checked, done, the cursor), `warning`, `error`, `info`. Always with a word or mark.
- Fills: `selection-bg`/`selection-fg` for a selected table row and status segments; `badge-bg`/`badge-fg` for titles; `bg-control` for unfocused buttons; `bg-bar`/`fg-bar` for the status bar; `bg-raised` for the cursor line.
- The 16 `ansi-*` tokens are the VHS terminal palette. Use them for raw terminal output (`Log` with `palette="ansi"`), not for chrome; they hold contrast on dark grounds only.
- Charts take `chart-1` to `chart-6`, in that order. Dark aliases them to the VHS colours; Light and Phosphor give values that hold 3:1 on `bg`. A legend or a printed value always names a series.
- Code is coloured with the tones above, never with `ansi-*`, so it reads in every theme: keywords `highlight`, strings `success`, numbers `warning`, functions and keys `info`, types `accent`, comments italic `fg-muted`.
- Frames are `border` unless they mean something.

Dark is the primary theme. Light keeps the same structure on Huh's cream ground, with darker text colours where Charm's light values fail contrast.

Phosphor (`data-theme="phosphor"`) is a P1 green CRT: every token is one green hue, told apart by lightness, and text blooms faintly. Because `success`, `warning` and `error` are all green there, the words and marks (`✓`, `*`, `warning:`) carry state on their own: one more reason never to drop them.

## Type

One family, JetBrains Mono (`mono`), four styles: `body`, `bold`, `italic`, `bold-italic`. Ligatures and kerning are off so every character is one cell. Underline is allowed for links (`info`, underlined).

Two fallback faces join the family through `unicode-range`, so you never name them: TUI Braille (`U+2800-28FF`) draws Braille with its dots on the cell's 2 x 4 grid, for spinners and LineChart; TUI Symbols (`U+E000-F8FF`, and `U+F0000-F1AFF` for Material Design) holds the Nerd Font icons, each refitted to one cell. Browsers fetch them only when a page uses one of those characters.

Sizes follow kitty's text sizing protocol (OSC 66): a scale is a whole number of cells, never a free pixel size. Pass `size` to `Text`.

| Size | Font / line | A character takes | Use it for |
| --- | --- | --- | --- |
| `4` (`scale-4`) | 60px / 72px | 4 x 4 cells | the one number a screen is about |
| `3` (`scale-3`) | 45px / 54px | 3 x 3 cells | a hero title, an EmptyState mark |
| `2` (`scale-2`) | 30px / 36px | 2 x 2 cells | a page or sheet title |
| `1` (`body`) | 15px / 18px | 1 cell | everything else |
| `fine` | 12px / 18px | 4/5 of a cell; the run rounds up to whole columns | units, timestamps, captions, axis labels |

- Sizes 5 to 7 exist for covers and splash screens only.
- At most one size above `body` per region, and never inside a control: Buttons, inputs, list rows and tabs stay `body`, so they keep their 18px and 54px rows.
- `fine` is still text people read: `fg` or `fg-muted`, never `fg-faint`, and never the only place something important is said.
- Big text is usually `bold`; a big `accent` or `highlight` word is the screen's title or its number, so there is one.

## Layout

- Wrap each surface in a `Screen`. Default padding is one row and two columns.
- Panels are `Box`es. Put them side by side with a one- or two-column gap (`col-1`, `col-2`) and stack them with no gap or one row.
- Separate form fields with one blank row; separate sections with one blank row and a bold title.
- The last row is a `StatusBar` or a `Help` line.
- Size panes in columns when the layout is fixed; let them grow by whole columns when it is fluid.
- For tool-style apps (editors, inspectors, dashboards people arrange themselves), use a `Desktop` with `Window`s, ImGui style. Windows move and resize freely under the pointer and settle on the cell grid when released. Keep one window in front at a time; its frame is `accent`.

## Motion

Motion is quick and travels in cells. Use the tokens: `duration-fast` (140ms) for selectors and highlight bars, `duration-base` (220ms) for the tab gap, focus rails, dialogs and button wipes, `duration-slow` (420ms) for frames drawing in and progress catching up, `duration-blink` for the cursor, `duration-type` per typed character.

- `ease-glide` is the default for anything moving. `ease-snap` adds a small overshoot for selectors and highlight bars, so the landing reads; never use it on a line that must meet another line, such as the tab gap. `ease-in-out` is for frames drawing and loops. `ease-terminal` (`steps(1, end)`) gives a raw, instant terminal change where you want one.
- Animate position, size, colour, opacity and clip. Never animate font size, letter spacing or line height: text stays on the grid. Depth is a transform on rows that you scroll to choose, never a type size: the Picker's CRT drum, and the Chooser's three depths. Pick by where the choice happens: `fisheye` to see as many options as possible (phones and desktop), `drum` to show only a few around the middle, `flat` anywhere. Reduced motion always gets `flat`. Lists you read, menus and tables stay flat.
- Enter once. Lists stagger in by 40ms, trees by 45ms, boxes draw in on first show. Nothing loops except Spinner, the cursor, indeterminate Progress and the Skeleton sweep: each of them tells you something is still happening.
- With reduced motion, every transition ends at once, the cursor stops blinking, Typewriter shows its full text, Spinner holds a frame and Skeleton stops sweeping.

### Choreography

Motion has three scopes, named for the easing tokens. Set one with `MotionScope` or `data-motion` on any element; the nearest wins.

- **`glide`** is how the system moves all day: half a row of travel, `duration-base`, `ease-glide`.
- **`snap`** is for moments: a success, an inbox cleared, a first run. A full row of travel, `duration-slow`, `ease-snap`, so things land with a small overshoot. Use it once per screen at most. If two things celebrate, neither does. Never for errors, destructive confirmations, settings or lists people scan all day.
- **`terminal`** is a raw redraw: no travel, `ease-terminal`, and lists print one line per `duration-type`, like output.

The catalog classes (`tui-m-print`, `tui-m-type`, `tui-m-flash`, `tui-m-shake`, `tui-m-bell`…) read the scope, so the same screen is calm in settings and lively on a success page. Use them through `Motion`, `Presence`, `Stagger`, `Swap` and `ScreenStack` rather than writing keyframes.

- **Order.** Containers before content, content before actions: an EmptyState prints its mark, then its title, its help, its button.
- **Exits are faster than entrances** (`duration-fast`), never overshoot and are never staggered.
- **Lists.** Stagger a list's first load (`Stagger`; the first twelve rows, then the rest together). A removed row clears and its gap closes (`Presence collapse`); a restored one flashes where it landed. A list you return to does not stagger again (`Presence appear={false}`).
- **Screens.** A push slides four columns from the right and the old screen leaves half that way; a pop reverses it; tabs shift one column in the direction you moved (`ScreenStack`). The AppBar title rolls with it (`Swap`).
- **Loading, then content.** A `Skeleton` holds the shape, then the content staggers in. Never a Spinner and a Skeleton in one region.
- **Motion never carries meaning alone.** A shake comes with its error message, a bell with the count that changed, a flash with the value that moved.

## Iconography

Marks are characters first: `✓` done, `•` bullet or unchecked, `>` prompt and selector, `→ ←` next and previous, `↑ ↓` keys, `*` required or error, `░ ▌ █` for bars. JetBrains Mono covers all of these; Braille comes from TUI Braille.

Icons are Nerd Fonts glyphs, set with `Icon`: `TUI.icons` names about 90 of them (git, files, status, things) and any Nerd Fonts codepoint works. `Icon file="main.go"` picks the icon and tone for a file name. Rules:

- An icon sits beside a word, never in place of one: in a list row, a box title, a status bar segment. Icons are hidden from screen readers unless you give them a `label`.
- One icon per row, in the row's tone or the file type's tone. Not in buttons that already have a word, not in key help.
- Powerline separators (`TUI.icons['pl-right']` and its kin) come from JetBrains Mono itself and fill the cell edge to edge.

## Logo

The wordmark is `TUI` in BlockText's 5 x 5 pixel letters with a hard shadow one pixel down and right, the same offset as `shadow-overlay`. Use the files in the Logos assets: `tui-wordmark-dark.svg` on dark grounds, `tui-wordmark-light.svg` on light ones, `tui-mark.svg` (a `>` prompt and a block cursor) where only a square fits. In a running screen, draw it live with `<BlockText text="TUI" scale={2} shadow />`. Never redraw it in another font or round its pixels.

## Accessibility

- Text pairs that pass 4.5:1 in both themes: `fg`, `fg-muted`, `accent`, `highlight`, `highlight-dim`, `success`, `warning`, `error`, `info` on `bg`; `fg` on `bg-raised` and `bg-control`; `fg-bar` on `bg-bar`; `on-highlight` on `highlight`; `selection-fg` on `selection-bg`; `badge-fg` on `badge-bg`.
- `fg-faint` (2.9:1 dark, 2.3:1 light) and `border` are decoration only.
- Focus is the `accent` rail in a `Field`, an `accent` or `highlight` frame on a `Box`, the `highlight` fill and glow on a `Button`, the glow on a list selector, or the thickened `highlight` rail on a List. Never remove one without adding another.
- Lists, selects, tables and tabs work from the keyboard: arrow keys or `j`/`k`, Home, End, Enter and Space. Dialog closes on Escape. A Window's title bar takes arrows to move, Shift and arrows to resize, Enter to collapse and Escape to close.
- State is never colour alone: checked options have `✓`, errors have `*` and a message.
- Box-drawing, tree branches, bullets, check marks and other drawn glyphs are `aria-hidden`; the state they draw is in an ARIA attribute (`aria-checked`, `aria-selected`, `aria-expanded`) or in hidden text. A new component follows the same rule: a screen reader should hear "Changes, src/cart.ts, checked", never "left half block, check mark".
- Charts are images with a summary (`role="img"`, count, low, high, last); the printed numbers beside them stay the source of truth.
- Where this system departs from Charm's values, it is to pass these checks: Huh's focus rail, cream-on-fuchsia buttons, Bubbles help text and Lip Gloss's status segment all fail AA as shipped.

## Desktop widgets (Qt)

The usual desktop controls exist, drawn as TUI: QPushButton is `Button`, QCheckBox `Checkbox` (`[✓]`), QRadioButton `RadioGroup` (`(●)`), a toggle `Switch` (`━━━█`), QComboBox `ComboBox`, QSpinBox `SpinBox`, QSlider `Slider`, QLineEdit `TextInput`, QTextEdit `TextArea`, QDateEdit `DateEdit`, QCalendarWidget `Calendar`, QProgressBar `Progress`, QLabel `Text`, QGroupBox a `Box` with a title, QFrame lines `Rule`, QTabWidget `TabView`, QListView `List`, QTableView `Table`, QTreeView `TreeView`, QMenuBar and QMenu `MenuBar`, `Menu` and `ContextMenu`, QToolBar `Toolbar`, QStatusBar `StatusBar`, QSplitter `Splitter`, QScrollArea `ScrollArea`, QToolTip `Tooltip`, QMessageBox `Dialog`, QColorDialog `ColorDialog` (its picker alone is `ColorPicker`), QFileDialog `FileDialog`, QMainWindow dock areas with QDockWidget panels `DockArea`, and free-floating panels `Window` on a `Desktop`.

- Marks are characters: `[✓]`, `[-]`, `(●)`, `▾`, `▸`, `−`, `+`. Values sit on a `bg-control` run; focus adds an `accent` rail on the left of that run, or a `highlight` glow on a mark.
- Floating parts (combo lists, menus, the date popup) use the floating-panel frame: `radius-overlay`, `shadow-overlay`, a frame that turns `accent` while focused, and a `selection-bg` highlight bar that glides between rows.
- Every control works from the keyboard the way its Qt counterpart does, plus `h`/`j`/`k`/`l` where arrows apply.
- `ColorDialog` and `FileDialog` are `Dialog`s with OK/Cancel; they report through `onAccept` and `onCancel` and close only when you set `open` to false. `FileDialog` reads any `fs` with a `list(path)` method; `TUI.createMemoryFS` makes one from an object.
- `DockArea` docks panels as tabs in left, right, bottom and center regions and floats them as `Window`s. Use it when panels should snap into a layout; use a `Desktop` when people arrange windows freely.

## Mobile

A phone screen is still a terminal: the same 9 x 18 cell, the same 15px JetBrains Mono, the same colours. A 360px phone is 40 columns and a 390px phone 43, so design for 40. What changes is the finger.

- **Wrap the app in a `MobileScreen`.** `AppBar` on top, `TabBar` at the bottom, the body scrolls between them, and sheets and toasts sit above it. Inside it, every existing component keeps its look; Buttons grow to three rows and inputs stop iOS from zooming.
- **Touch rows are three rows tall.** A tap target is 54px with its text on the middle row, so text stays on the grid and nothing is under 44px: `Cell`, `AppBar` actions, `TabBar` tabs, Buttons and `ActionSheet` rows. A two-line `Cell` is four rows. Where a control must stay one row tall (`SegmentedControl`), its hit area reaches one blank row above and below instead.
- **One exception to whole cells: the safe area.** The header and footer pad by `env(safe-area-inset-top)` and `env(safe-area-inset-bottom)`. Use `<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">`.
- **One exception to the column grid: typed text.** Real `<input>` and `<textarea>` elements are 16px inside a MobileScreen, because iOS zooms the page on focus below that. The typed value runs slightly wider than the grid; everything around it stays on it.
- **Presses wait a beat.** A press shows after 90ms and any scroll cancels it, so a flicked list never lights up the rows it passes; a quick tap still shows for 120ms. Long presses don't select text or open the callout. Vertical scrolling and pinch zoom always stay the browser's.
- **The gestures.** Swipe a `Cell` left for its `actions`; pull the body down from the top to refresh (`onRefresh`); drag right from the left edge to go back (`onBack`); swipe a `Toast` sideways to dismiss it; drag a `Sheet` down by its handle, or by its content once that is scrolled to the top. Each follows the finger, and settles or springs back on release.
- **Desktop controls on a phone.** Checkbox, RadioGroup, Switch, Slider, SpinBox's − and +, ComboBox's button, Calendar's arrows, List rows and the Splitter and ScrollArea handles keep their look but reach 54px through an invisible layer; vertical RadioGroups spread out so their reaches don't overlap. Lists grow instead: Select and MultiSelect options, ComboBox and menu rows are three rows tall with the label on the middle row, and a ComboBox list scrolls after five; the Calendar's days become five columns by three rows (45 x 54px). Their positions read `--tui-row`, `--tui-cal-col` and `--tui-cal-row`, which fall back to the desktop sizes outside a MobileScreen. For a long choice with details, a `CellGroup` of `selected` Cells still reads better.
- **Gestures always have a button.** Drag a Sheet down to close it, and it also has `×`, a scrim tap and Escape. No action lives only behind a long press or a swipe.
- **No hover.** Pressed rows fill with `bg-raised`; hover colours never stick after a tap. Key help is hidden on touch: leave `Help` out of a MobileScreen, or pass `auto`, and the keys still work with a hardware keyboard.
- **Motion.** A Sheet rises with `duration-base` and `ease-glide` and follows the finger while dragged; a Toast rises one row; the TabBar rail glides along its rule. Reduced motion ends all of them at once.
- **Loading and nothing.** While a list loads, a `Skeleton` holds its shape; then the rows `Stagger` in. When a screen is empty, an `EmptyState` says what is missing and what happens next, warmly and plainly ("Inbox zero. Enjoy the quiet."), with at most one action. An empty state after an accomplishment sits in a `snap` scope; empty search results stay `glide`.

What replaces the desktop widgets on a phone:

| Desktop | Mobile |
| --- | --- |
| `Desktop`, `Window`, `DockArea`, `Splitter` | one screen at a time; `TabBar` between sections, `Sheet` for a panel |
| `Dialog`, `ColorDialog`, `FileDialog` | `Sheet` with the same content (`ColorPicker`, `FileDialog` `embedded`) |
| `MenuBar`, `Menu`, `ContextMenu`, `Toolbar` overflow | `AppBar` actions (two at most) and an `ActionSheet` behind `≡` |
| `Tabs`, `TabView` | `SegmentedControl` inside a screen, `TabBar` between screens |
| `List`, `Select`, `MultiSelect`, `RadioGroup` | `CellGroup` of `Cell`s (`selected` for single choice, `toggle` for on/off) |
| `ComboBox`, `DateEdit` | the same components: in a MobileScreen they open a bottom `Sheet`, a list of Cells or a `Picker` wheel (`mobile: 'wheel'`); DateEdit gets a day, month and year wheel |
| `Switch`, `Checkbox` | a `Cell` with `toggle`, so the whole row is the target |
| `Tooltip` | the words on screen, or a `description` line |
| `StatusBar` | `Toast` for events; the `AppBar` title for where you are |
| `Table` | a `CellGroup` of rows; a wide Table scrolls sideways inside a MobileScreen |

Under 600px wide without a MobileScreen (a narrow pane on desktop), the desktop components still work; give them `cols` that fit, or let them grow by whole columns.

## Data

Charts are text on the grid, so they line up with everything else and survive a snapshot to a real terminal.

- `Sparkline` for a trend in one row, beside the number it ends on. `BarChart` for comparing a handful of values; the value is always printed. `LineChart` for a series over time, in Braille, at most three series. `Heatmap` for density over a grid, in `░ ▒ ▓ █`. `Gauge` for a level with limits. `Stat` for the one number a screen is about.
- Bars and blocks are clipped to their cell, so rows of bars keep a two-pixel gap and never run into each other.
- Charts draw in once (`duration-slow`); values update without replaying it. A Stat rolls to a new value.

## Code and output

- `CodeBlock` shows source, `Diff` shows a change, `Log` shows output as it arrives, `Traceback` shows an exception, `Markdown` shows a document (Glamour's style).
- They share one highlighter and one frame: a rounded `border` Box with the file icon and name on the top border and a fact (the language, `+3 -2`) on the bottom.
- Text in them never becomes HTML.

## Commands

- `CommandPalette` (`mod+k`) finds any command by a few letters, fzf style. `WhichKey` shows what can follow a leader key. `Kbd` writes a key in prose.
- Every command in a palette or a keymap is also reachable some other way: a menu, a button, key help.

## Dev tools

- Wrap a screen in `GridLint` while you build it: it draws the grid and outlines anything off it. `TUI.gridLint(element)` runs the same check in a test.
- `TUI.snapshot(element, {format})` exports a mounted screen as plain text, ANSI (kitty OSC 66 for big text) or SVG.

## Patterns

`GitClient`, `FileManager` and `Chat` are whole screens made only of these components. Start from them rather than from a blank Screen.

## Using the components

Load `project/tokens.css`, the fonts under `project/fonts/` (JetBrains Mono, TUI Braille and TUI Symbols; their licences are in `project/licenses/`), `project/components/bundle.css`, React 18, and `project/components/bundle.js`; the components are on `window.TUI`. Each component's `README.md` says what to pass it; `project/components/index.d.ts` has the props. Without React, the class names in `bundle.css` (`tui-box tui-box--rounded`, `tui-badge`, `tui-help__key` …) work on plain HTML.
