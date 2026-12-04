# AppBar

The top bar of a MobileScreen: three rows tall, with back, a bold `accent` title and character actions on the middle row, and a light rule through the third.

- Provide: `title`, and optionally `back` (`true` or the previous screen's name, shown as `← name`), `onBack`, `actions` (`[{ icon, label, onClick, tone }]`, where `icon` is one character and `label` is the accessible name), and children for a second line such as a `SegmentedControl` or a `TextInput` search.
- Every action is at least five columns wide and three rows tall (45 x 54px). The back arrow is `highlight`, its label `fg-muted`; pressing or focusing either turns it `highlight`.
- The title truncates with `…` before the actions move.
- Do use at most two actions; put the rest behind `≡` in an `ActionSheet`.
- Don't put a `MenuBar` on mobile, or make the title larger: hierarchy is weight and colour, as everywhere else.
- Icons are characters: `/` search, `+` new, `≡` more, `×` close, `✓` done.
