# Calendar

A month grid laid out like `cal`: Qt's QCalendarWidget.

- Provide: `value` or `defaultValue` (`YYYY-MM-DD`), `onChange`, `onActivate`, `today` (defaults to the real date), `weekStart` (1 = Monday, default; 0 = Sunday).
- Each day takes three columns, so the grid is 20 columns wide. Today is bold, underlined `accent`; the chosen day is `success`. The cursor is a three-column block that glides between days: `bg-raised`, `selection-bg` while focused.
- In a MobileScreen each day is five columns by three rows (45 x 54px) with its number on the middle row, so the month is 315px wide; the arrows reach 45 x 54px, and the cursor and the weekday header follow the wider columns. The steps come from `--tui-cal-col` and `--tui-cal-row`.
- Keyboard: arrows and `h`/`j`/`k`/`l` move by a day or a week (and choose), Page Up/Down change month, Home goes to today, Enter confirms.
- Motion: a new month slides in from the side it came from.
