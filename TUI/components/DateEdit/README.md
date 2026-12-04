# DateEdit

A date field that opens a Calendar: Qt's QDateEdit with a popup.

- Provide: `value` or `defaultValue` (`YYYY-MM-DD`), `onChange`, `placeholder`, `today`, `weekStart`, `label`.
- The closed field looks like a ComboBox. Down, Enter or Space opens the calendar with focus in it; arrows move without committing; Enter or a click chooses and closes; Escape closes and returns focus.
- In a MobileScreen it opens a bottom Sheet with a three-column Picker (day, month, year) and Done instead of the calendar. The day column shortens to the month's length as the month changes. `yearRange` (`[from, to]`, default 100 years back to 20 ahead) sets the year column.
- `defaultOpen` starts it open (used by the preview).
