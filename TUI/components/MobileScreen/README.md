# MobileScreen

A phone app shell: a fixed header, a body that scrolls, a fixed footer, and a layer for sheets and toasts, all on the 9 x 18 grid.

- Provide: children (the body), and optionally `header` (an `AppBar`), `footer` (a `TabBar`), `overlay` (a `Sheet`, `ActionSheet` or `Toast`), `pad` as `[rows, cols]` (default `[1, 2]`), `cols` and `rows` to fix the size. Without `rows` it fills the viewport (`100dvh`).
- It adds `tui-mobile` to the screen. Inside it, Buttons become three rows tall (54px) with the label on the middle row, real inputs use 16px text so iOS does not zoom on focus, Tables scroll sideways, and hover colours do not stick after a tap.
- The header pads by `env(safe-area-inset-top)` and the footer by `env(safe-area-inset-bottom)`: the only distances in the system that are not whole cells. Put `viewport-fit=cover` in the page's viewport meta so they apply.
- `onRefresh` turns on pull to refresh: pull the body down from the top; past three rows the words change from `↓ pull to refresh` to `↑ release to refresh`, and on release a Spinner shows (`refreshLabel`, default "refreshing") until the promise `onRefresh` returns settles. Also put a refresh action somewhere a mouse or keyboard can reach.
- `onBack` turns on the back swipe: drag right from the left two columns of the body; past a third of the width (or with a flick) it calls `onBack`, and a `ScreenStack` pop carries on from where the finger let go. In a browser tab, the browser's own edge swipe may win; keep the AppBar's back button.
- Touch inside it: a press shows after a short beat and a scroll cancels it; long presses don't select text or open the callout; vertical scroll and pinch zoom stay the browser's. One-row desktop controls (Checkbox, RadioGroup, Switch, Slider, SpinBox's − and +, ComboBox's button, Calendar's arrows, List rows, Splitter and ScrollArea handles) keep their look but reach 54px through an invisible layer; vertical RadioGroups spread to one item every three rows so their reaches don't overlap.
- `device` draws a phone-sized frame with `shadow-overlay`, for docs and previews only.
- Design for 40 columns (a 360px phone). A 390px phone gives 43.
- Do keep one MobileScreen per page; switch its body when the TabBar changes.
- Don't put a `Desktop`, `Window`, `DockArea`, `MenuBar` or `Splitter` in it: the brand book's Mobile section lists what replaces each.
