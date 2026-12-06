//! A table's text, to copy or save: the rows a panel shows, as a
//! tab-separated row (it pastes into a spreadsheet's cells), Markdown or
//! CSV.

/// Headings, and the rows' cells under them.
pub struct Sheet {
    pub head: Vec<String>,
    /// Columns that hold numbers, right-aligned in Markdown.
    pub right: Vec<bool>,
    pub rows: Vec<Vec<String>>,
}

impl Sheet {
    /// From a table's columns and its cell text: `cell(row, col)`.
    pub fn new(
        cols: &[crate::tui::table::Col],
        rows: impl IntoIterator<Item = usize>,
        mut cell: impl FnMut(usize, usize) -> String,
    ) -> Self {
        Self {
            head: cols.iter().map(|c| c.title.to_owned()).collect(),
            right: cols.iter().map(|c| c.right).collect(),
            rows: rows
                .into_iter()
                .map(|r| (0..cols.len()).map(|c| cell(r, c)).collect())
                .collect(),
        }
    }

    /// Without column `c` (one drawn as a picture, say).
    pub fn without(mut self, c: usize) -> Self {
        self.head.remove(c);
        self.right.remove(c);
        for r in &mut self.rows {
            r.remove(c);
        }
        self
    }

    /// One row, its cells split by tabs.
    pub fn tsv(cells: &[String]) -> String {
        cells
            .iter()
            .map(|c| c.replace(['\t', '\r', '\n'], " "))
            .collect::<Vec<_>>()
            .join("\t")
    }

    /// A GitHub-style Markdown table.
    pub fn markdown(&self) -> String {
        let cell = |s: &str| {
            s.replace('\\', "\\\\")
                .replace('|', "\\|")
                .replace(['\r', '\n'], " ")
        };
        let line = |cells: &[String]| {
            let mut s = String::from("|");
            for c in cells {
                s.push(' ');
                s.push_str(&cell(c));
                s.push_str(" |");
            }
            s.push('\n');
            s
        };
        let mut out = line(&self.head);
        out.push('|');
        for &r in &self.right {
            out.push_str(if r { " ---: |" } else { " --- |" });
        }
        out.push('\n');
        for row in &self.rows {
            out.push_str(&line(row));
        }
        out
    }

    /// CSV, as Excel reads it: UTF-8 with a byte-order mark, CRLF lines.
    pub fn csv(&self) -> Vec<u8> {
        let mut w = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(b"\xEF\xBB\xBF".to_vec());
        // Writing to a Vec can't fail.
        let _ = w.write_record(&self.head);
        for row in &self.rows {
            let _ = w.write_record(row);
        }
        w.into_inner().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::Sheet;
    use crate::tui::table::Col;

    fn sheet() -> Sheet {
        const COLS: [Col; 2] = [Col::new("Name", 8), Col::num("RVA", 8)];
        let data = [("a|b", "10"), ("say \"hi\", then go", "2F")];
        Sheet::new(&COLS, 0..2, |r, c| {
            if c == 0 { data[r].0 } else { data[r].1 }.to_owned()
        })
    }

    #[test]
    fn markdown_escapes_pipes_and_aligns_numbers() {
        assert_eq!(
            sheet().markdown(),
            "| Name | RVA |\n| --- | ---: |\n| a\\|b | 10 |\n| say \"hi\", then go | 2F |\n"
        );
    }

    #[test]
    fn csv_quotes_what_it_must() {
        let csv = String::from_utf8(sheet().csv()).unwrap();
        assert_eq!(
            csv,
            "\u{feff}Name,RVA\r\na|b,10\r\n\"say \"\"hi\"\", then go\",2F\r\n"
        );
    }

    #[test]
    fn a_row_is_tab_separated() {
        assert_eq!(Sheet::tsv(&["a\tb".into(), "c".into()]), "a b\tc");
    }
}
