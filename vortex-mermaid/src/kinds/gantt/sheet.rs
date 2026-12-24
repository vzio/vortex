//! A page of text placed cell by cell, for the charts and lists that are not graphs: the canvas
//! is made as large as what was put on it, so that nothing can fall outside.

use crate::canvas::Canvas;
use crate::{text, Charset, Drawing, Error, Ink};

/// The most rows a chart or a list may have.
const TALLEST: usize = 20_000;

#[derive(Default)]
pub(in crate::kinds) struct Sheet {
    rows: Vec<Vec<(usize, String, Ink)>>,
}

impl Sheet {
    /// How many rows are used.
    pub fn height(&self) -> usize {
        self.rows.len()
    }

    /// Writes `text` from column `x` of `row`; what was there before is covered.
    pub fn put(&mut self, x: usize, row: usize, text: impl Into<String>, ink: Ink) {
        if row >= TALLEST {
            self.rows.resize_with(TALLEST + 1, Vec::new);
            return;
        }
        if self.rows.len() <= row {
            self.rows.resize_with(row + 1, Vec::new);
        }
        self.rows[row].push((x, text.into(), ink));
    }

    /// Leaves `row` in the drawing even if nothing is written on it.
    pub fn blank(&mut self) -> usize {
        let row = self.height();
        self.put(0, row, "", Ink::Text);
        row
    }

    /// The title, wrapped to `width`, and a blank row under it.
    pub fn title(&mut self, title: &[String], width: usize) {
        if title.is_empty() {
            return;
        }
        for line in text::wrap_all(title, width.max(20)) {
            let row = self.height();
            self.put(0, row, line, Ink::Text);
        }
        self.blank();
    }

    pub fn finish(self, charset: Charset) -> Result<Drawing, Error> {
        if self.rows.len() > TALLEST {
            return Err(Error::whole("the diagram is too large to draw"));
        }
        let width = self
            .rows
            .iter()
            .flatten()
            .map(|(x, t, _)| x.saturating_add(text::width(t)))
            .max()
            .unwrap_or(0);
        let cells = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
        let mut canvas = Canvas::new(cells(width), cells(self.rows.len()))?;
        for (row, items) in self.rows.iter().enumerate() {
            for (x, t, ink) in items {
                canvas.text((cells(*x), cells(row)), t, *ink);
            }
        }
        Ok(canvas.finish(charset))
    }
}
