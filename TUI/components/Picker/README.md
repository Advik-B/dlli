# Picker

A wheel: one or more columns of values that scroll under a fixed band, the iOS-style picker set on the TUI grid. The value in the band is the value.

- One column: `options` (strings, or `{label, value, disabled}`), `value`, `onChange(value, index)`, `label`.
- Several columns: `columns` as `[{ options, value, label, align, cols, onChange }]`, and `onChange(columnIndex, value, index)` on the Picker.
- `rows` sets how many rows show (default 5, odd). Each row is 54px with its text on the middle 18px line, so a five-row wheel is 270px tall.
- The band is `bg-raised` across every column. The value in it is `fg` bold; one row away is `fg-muted`; further rows are `fg-faint`.
- CRT fisheye: the rows sit on a drum behind the glass. Each row away from the band turns about 22 degrees, so it slides toward the band, shrinks and flattens (about 95% then 80% wide), and rows past the second fade out at the edge. It is depth, not a type size (sizes are whole cells; see Text), and it follows the scroll frame by frame. Lists, menus and tables stay flat: you read every row of those.
- Scroll, flick or tap a row: rows snap to the band and the value commits once scrolling settles. Arrow keys (or `k` and `j`) step one; Page Up and Page Down jump five; Home and End go to the ends. A focused column draws an `accent` frame on the band.
- `align: 'start' | 'end'` puts a column's text to one side; `cols` fixes a column's width in cells.
- Do use a wheel for ordered values with a known range: hours, minutes, sizes, a year.
- Don't use one for more than about 60 values, or for choices that need a description: use a sheet of Cells.

Reference: Purrimer's wheel picker; UIPickerView.
