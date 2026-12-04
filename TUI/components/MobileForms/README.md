# Mobile forms

Select, MultiSelect, ComboBox, DateEdit and Calendar inside a MobileScreen: the same components, sized for a thumb.

- Nothing to pass: inside `.tui-mobile` the option rows and popup rows are three rows tall (54px) with the text on the middle row, and the `>` selector and the highlight bar step by 54px. Outside a MobileScreen they are the desktop 18px rows, unchanged.
- ComboBox and DateEdit don't drop a panel on a phone. ComboBox opens a bottom Sheet: a list of Cells that chooses on tap, or with `mobile: 'wheel'` a Picker and Done. DateEdit opens a Sheet with a day, month and year wheel. The sheet covers the MobileScreen it sits in, not the page.
- The Calendar's days become five columns by three rows (45 x 54px), so the month is 315px wide and 324px tall; the arrows reach 45 x 54px. The cursor block and the weekday header follow the same columns.
- Positions read CSS variables: `--tui-row` for option and popup rows, `--tui-cal-col` and `--tui-cal-row` for calendar cells. Set them on a parent to size a list another way; leave them alone to get 18px on desktop and 54px in a MobileScreen.
- Do still prefer a `CellGroup` of Cells for a long choice on a phone: a Cell row carries a description and a value too.
