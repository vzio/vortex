//! Where the view is: scrolling, the position in the text and the hunks, and going to a line.

use std::ops::Range;

use super::{
    render::layout,
    rows::{Row, RowKind},
    DiffView, Side, HUNK_CONTEXT,
};

impl DiffView {
    /// The last scroll position, `scroll` and `offset`: the one that shows the end of the diff at
    /// the bottom of the screen.
    pub(super) fn max_position(&self) -> (usize, usize) {
        let height = self.height.max(1);
        if !self.wrap {
            return (self.rows.len().saturating_sub(height), 0);
        }
        let mut lines = 0;
        for (index, row) in self.rows.iter().enumerate().rev() {
            lines += self.row_height(row);
            if lines > height {
                return (index, lines - height);
            }
        }
        (0, 0)
    }

    /// Sets the scroll position, no further than `max_position`.
    pub(super) fn set_position(&mut self, scroll: usize, offset: usize) {
        (self.scroll, self.offset) = (scroll, offset).min(self.max_position());
    }

    /// Screen lines taken by `row`: more than one when one of its lines wraps.
    pub(super) fn row_height(&self, row: &Row) -> usize {
        let (left_width, right_width) = self.text_widths;
        if !self.wrap || left_width == 0 || right_width == 0 {
            return 1;
        }
        let height = |side: &Side, line: Option<usize>, width: usize| {
            line.map_or(1, |line| {
                layout(
                    side.line(line),
                    self.tab_width,
                    Some(width),
                    |_, _, _, _, _| true,
                )
                .0
            })
        };
        height(&self.left, row.left, left_width).max(height(&self.right, row.right, right_width))
    }

    /// The sideways scroll that shows the end of the longest line.
    pub(super) fn max_hscroll(&self) -> usize {
        let (left_width, right_width) = self.text_widths;
        self.widest.saturating_sub(left_width.min(right_width))
    }

    /// Scrolls by `delta` rows, or by screen lines when lines wrap.
    pub(super) fn scroll_by(&mut self, delta: isize) {
        if !self.wrap {
            self.scroll_to(self.scroll.saturating_add_signed(delta));
            return;
        }
        let max = self.max_position();
        for _ in 0..delta.unsigned_abs() {
            if delta > 0 {
                if (self.scroll, self.offset) >= max {
                    break;
                }
                if self.offset + 1 < self.row_height(&self.rows[self.scroll]) {
                    self.offset += 1;
                } else {
                    self.scroll += 1;
                    self.offset = 0;
                }
            } else if self.offset > 0 {
                self.offset -= 1;
            } else if self.scroll > 0 {
                self.scroll -= 1;
                self.offset = self.row_height(&self.rows[self.scroll]) - 1;
            } else {
                break;
            }
        }
        self.follow_hunk();
    }

    pub(super) fn scroll_to(&mut self, scroll: usize) {
        self.set_position(scroll, 0);
        self.follow_hunk();
    }

    /// Keeps the current hunk, unless it went out of view: then the first hunk in view (or the
    /// closest one) becomes the current one.
    pub(super) fn follow_hunk(&mut self) {
        let in_view = |hunk: usize| hunk >= self.scroll && hunk < self.scroll + self.visible;
        if self
            .hunks
            .get(self.current)
            .is_some_and(|&hunk| in_view(hunk))
        {
            return;
        }
        self.current = match self.hunks.iter().position(|&hunk| hunk >= self.scroll) {
            Some(index) => index,
            None => self.hunks.len().saturating_sub(1),
        };
    }

    /// Makes hunk `index` the current one, and scrolls to it.
    pub(super) fn go_to_hunk(&mut self, index: usize) {
        self.current = index.min(self.hunks.len().saturating_sub(1));
        if let Some(&hunk) = self.hunks.get(self.current) {
            self.set_position(hunk.saturating_sub(HUNK_CONTEXT), 0);
        }
    }

    /// Makes the hunk at `line` of the right side (from 0) the current one, or the first hunk
    /// after it, or the last hunk.
    pub fn go_to_line(&mut self, line: u32) {
        let index = self
            .line_hunks
            .iter()
            .position(|hunk| hunk.after.end > line || hunk.after.start >= line)
            .unwrap_or(usize::MAX);
        self.go_to_hunk(index);
    }

    /// Makes the first hunk that touches `lines` of the right side (from 0) the current one
    /// (see [`vortex_vcs::line_history::touches`]), or else the hunk at the first of them.
    pub fn go_to_lines(&mut self, lines: &[std::ops::Range<u32>]) {
        // no lines (the file history): the first hunk
        if lines.is_empty() && !self.line_hunks.is_empty() {
            return self.go_to_hunk(0);
        }
        let touching = vortex_vcs::line_history::touching(&self.line_hunks, lines).next();
        match touching.and_then(|hunk| self.line_hunks.iter().position(|h| h == hunk)) {
            Some(index) => self.go_to_hunk(index),
            None => self.go_to_line(lines.first().map_or(0, |lines| lines.start)),
        }
    }

    /// The hunk `row` is part of.
    pub(super) fn hunk_of_row(&self, row: usize) -> Option<usize> {
        let hunk = self
            .hunks
            .partition_point(|&start| start <= row)
            .checked_sub(1)?;
        (self.rows.get(row)?.kind != RowKind::Equal).then_some(hunk)
    }

    /// The number of the file among the files of the entry `n`/`N` go through, and how many there
    /// are.
    pub(super) fn file_position(&self) -> Option<(usize, usize)> {
        let nav = self.nav.as_ref()?;
        let files: Vec<_> = (nav.files)()
            .into_iter()
            .filter(|(_, skip)| !skip)
            .collect();
        let index = files
            .iter()
            .position(|(change, _)| change.path() == nav.current.path())?;
        Some((index + 1, files.len()))
    }

    /// Rows of the current hunk.
    pub(super) fn current_rows(&self) -> Range<usize> {
        let Some(&start) = self.hunks.get(self.current) else {
            return 0..0;
        };
        let len = self.rows[start..]
            .iter()
            .take_while(|row| row.kind != RowKind::Equal)
            .count();
        start..start + len
    }

    /// The current file line of the current hunk, or the closest one below it.
    pub(super) fn current_right_line(&self) -> Option<usize> {
        self.rows[self.current_rows().start..]
            .iter()
            .find_map(|row| row.right)
            .or_else(|| self.rows.iter().rev().find_map(|row| row.right))
    }
}
