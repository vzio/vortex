use vortex_core::ChangeSet;
use vortex_vcs::DiffHandle;

use crate::screen::ScreenId;

use std::path::PathBuf;

/// What a past version is (this fork): a file as it was at a commit, opened from the commit log
/// or the line history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Past {
    /// The file, under the path it had in that commit (absolute).
    pub path: PathBuf,
    /// The commit whose version it is (its full id).
    pub commit: String,
    /// The commit as git abbreviates it (`core.abbrev`).
    pub short_id: String,
    /// `src/main.rs @ a1b2c3d`.
    pub name: String,
}

/// What makes a document a text that is not a buffer of its own, read-only: a screen's lines, or
/// a file as it was at a commit. Empty for an ordinary buffer.
#[derive(Default)]
pub struct ReadOnly {
    /// The screen whose lines this text is (this fork: a terminal's in view mode), with the
    /// screen's name: a read-only text that isn't a buffer of its own (no path, never modified;
    /// the buffer picker and the window for documents leave it out). Transactions are refused.
    lines_of: Option<(ScreenId, String)>,
    /// A file as it was at a commit (this fork, see [`Past`]): read-only, never saved, no path.
    past: Option<Box<Past>>,
    /// The hunks of a past version's commit (see [`Self::past_marks`]).
    marks: Option<DiffHandle>,
    /// An edit was refused since this was last asked (a past version, see [`Self::past`]).
    refused_edit: bool,
}

impl ReadOnly {
    pub(super) fn set_lines_of(&mut self, screen: ScreenId, name: String) {
        self.lines_of = Some((screen, name));
    }

    /// The screen whose lines this text is, if it is one's.
    pub fn lines_of(&self) -> Option<ScreenId> {
        self.lines_of.as_ref().map(|(screen, _)| *screen)
    }

    /// The name of the screen whose lines this text is, if it is one's.
    pub(super) fn screen_name(&self) -> Option<&str> {
        self.lines_of.as_ref().map(|(_, name)| name.as_str())
    }

    pub(super) fn set_past(&mut self, past: Past, marks: DiffHandle) {
        self.marks = Some(marks);
        self.past = Some(Box::new(past));
    }

    /// The commit and file this is a past version of, if it is one.
    pub fn past(&self) -> Option<&Past> {
        self.past.as_deref()
    }

    /// The hunks a past version marks: the commit's, against the other side of it.
    pub fn past_marks(&self) -> Option<&DiffHandle> {
        self.past.as_ref().and(self.marks.as_ref())
    }

    /// Whether an edit was refused since the last call (a past version can't change).
    pub fn take_refused_edit(&mut self) -> bool {
        std::mem::take(&mut self.refused_edit)
    }

    /// Whether a past version refuses the edit that makes `changes`, which it remembers if it
    /// changes anything.
    pub(super) fn refuses(&mut self, changes: &ChangeSet) -> bool {
        if self.past.is_some() {
            if !changes.is_empty() {
                self.refused_edit = true;
            }
            return true;
        }
        false
    }
}
