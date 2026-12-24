//! The lines selected in a diff of the uncommitted changes, and which lines the index has.

use std::ops::RangeInclusive;

use vortex_vcs::staging::{Change, HunkState, Lines};

use super::{rows::RowKind, DiffView, Row, Target};

/// Rows of the diff, from the one the selection started at to the one the keys move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Selection {
    pub(super) anchor: usize,
    pub(super) end: usize,
}

impl Selection {
    pub(super) fn rows(&self) -> RangeInclusive<usize> {
        self.anchor.min(self.end)..=self.anchor.max(self.end)
    }
}

/// Which of the changes beside a row the index has, for the mark on the separator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Staged {
    pub(super) left: bool,
    pub(super) right: bool,
    pub(super) mark: Option<HunkState>,
}

impl DiffView {
    /// Whether the lines of the diff can be staged or reverted.
    pub(super) fn can_select(&self) -> bool {
        self.actions.as_ref().is_some_and(|actions| {
            actions.staging.is_some() || matches!(actions.target, Target::Buffer(_))
        })
    }

    /// Starts a selection at the first changed line of the current hunk, or of what is visible of
    /// it. With one, drops it.
    pub(super) fn toggle_selection(&mut self) {
        if self.selection.take().is_some() || self.hunks.is_empty() {
            return;
        }
        let rows = self.current_rows();
        let visible = self.scroll..self.scroll + self.visible.max(1);
        let first = rows.clone().find(|row| visible.contains(row));
        let row = first.unwrap_or(rows.start);
        self.selection = Some(Selection {
            anchor: row,
            end: row,
        });
        self.show_row(row);
    }

    /// Moves the end of the selection to `row`, and the view with it.
    pub(super) fn select_to(&mut self, row: usize) {
        let row = row.min(self.rows.len().saturating_sub(1));
        let Some(selection) = &mut self.selection else {
            return;
        };
        selection.end = row;
        let before = self.hunks.partition_point(|start| *start <= row);
        self.current = before.saturating_sub(1);
        self.show_row(row);
    }

    /// Moves the end of the selection by `delta` rows.
    pub(super) fn select_by(&mut self, delta: isize) {
        if let Some(selection) = self.selection {
            self.select_to(selection.end.saturating_add_signed(delta));
        }
    }

    /// Moves the end of the selection to the next or the previous hunk: to its last line when it
    /// is after the start of the selection, to its first one when it is before.
    pub(super) fn select_hunk(&mut self, forward: bool) {
        let Some(Selection { anchor, end }) = self.selection else {
            return;
        };
        let hunk = match (forward, self.hunk_of_row(end)) {
            (true, Some(hunk)) => Some(hunk + 1),
            (true, None) => Some(self.hunks.partition_point(|start| *start <= end)),
            (false, Some(hunk)) => hunk.checked_sub(1),
            (false, None) => self
                .hunks
                .partition_point(|start| *start <= end)
                .checked_sub(1),
        };
        let Some(&first) = hunk.and_then(|hunk| self.hunks.get(hunk)) else {
            // no other hunk: to the end of this one
            let rows = self.current_rows();
            return self.select_to(match forward {
                true => rows.end.saturating_sub(1),
                false => rows.start,
            });
        };
        let len = self.rows[first..]
            .iter()
            .take_while(|row| row.kind != RowKind::Equal)
            .count();
        let last = first + len - 1;
        self.select_to(match (first..=last).contains(&anchor) {
            true if forward => last,
            true => first,
            false if first > anchor => last,
            false => first,
        });
    }

    /// Swaps the ends of the selection.
    pub(super) fn swap_ends(&mut self) {
        if let Some(selection) = &mut self.selection {
            std::mem::swap(&mut selection.anchor, &mut selection.end);
            let end = selection.end;
            self.select_to(end);
        }
    }

    /// Scrolls as little as it takes to show the row whole.
    pub(super) fn show_row(&mut self, row: usize) {
        if row <= self.scroll {
            return self.set_position(row, 0);
        }
        let height = self.height.max(1);
        let mut lines = 0;
        for index in (self.scroll..=row).rev() {
            lines += self.row_height(&self.rows[index]);
            if index == self.scroll {
                lines = lines.saturating_sub(self.offset);
            }
            if lines > height {
                // the last row at the bottom, or the start of one that doesn't fit
                return match index == row {
                    true => self.set_position(row, 0),
                    false => self.set_position(index, lines - height),
                };
            }
        }
    }

    /// The changed lines that are selected.
    pub(super) fn selected_lines(&self) -> Option<Lines> {
        let selection = self.selection?;
        let mut lines = Lines {
            old: vec![false; self.left.lines.len()],
            new: vec![false; self.right.lines.len()],
        };
        for row in self.rows.get(selection.rows())? {
            if row.kind == RowKind::Equal {
                continue;
            }
            if let Some(line) = row.left {
                lines.old[line] = true;
            }
            if let Some(line) = row.right {
                lines.new[line] = true;
            }
        }
        Some(lines)
    }

    /// Reads which changed lines the index has. `known`: what a hunk action left there.
    pub(super) fn update_states(&mut self, known: Option<Lines>) {
        let staging = self.actions.as_ref().and_then(|a| a.staging.as_ref());
        let Some(staging) = staging else {
            (self.states, self.staged) = (Vec::new(), None);
            return;
        };
        let index = staging.index.as_deref().unwrap_or("");
        let change = Change::new(&self.left.text, index, &self.right.text);
        let known = known.or(self.staged.take());
        self.staged = change.staged(known.as_ref());
        self.states = change.states(self.staged.as_ref());
    }

    /// What the index has of a row.
    pub(super) fn staged_of(&self, index: usize, row: &Row) -> Staged {
        let state = self
            .hunk_of_row(index)
            .and_then(|hunk| self.states.get(hunk).copied());
        match (state, &self.staged) {
            (Some(HunkState::PartlyStaged), Some(staged)) => {
                let left = row.left.is_some_and(|line| staged.has_old(line));
                let right = row.right.is_some_and(|line| staged.has_new(line));
                Staged {
                    left,
                    right,
                    mark: (left || right).then_some(HunkState::PartlyStaged),
                }
            }
            (state, _) => {
                let all = state == Some(HunkState::Staged);
                Staged {
                    left: all,
                    right: all,
                    mark: state.filter(|state| *state != HunkState::Unstaged),
                }
            }
        }
    }
}
