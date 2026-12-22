use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

/// The most directories `:pushd` remembers.
pub const DIR_STACK_CAP: usize = 10;

/// The working directories the editor remembers: the one before the last `:cd`, and the stack
/// of `:pushd` and `:popd`.
pub struct WorkingDir {
    last: Option<PathBuf>,
    stack: VecDeque<PathBuf>,
}

impl WorkingDir {
    pub fn new() -> Self {
        Self {
            last: None,
            stack: VecDeque::with_capacity(DIR_STACK_CAP),
        }
    }

    /// The working directory before the last change, if there was one.
    pub fn last(&self) -> Option<&Path> {
        self.last.as_deref()
    }

    pub(super) fn set_last(&mut self, last: Option<PathBuf>) {
        self.last = last;
    }

    /// The stacked directories, the most recently pushed first.
    pub fn stack(&self) -> impl Iterator<Item = &PathBuf> {
        self.stack.iter()
    }

    /// Pushes `dir` on the stack; the oldest one goes when the stack is full.
    pub fn push(&mut self, dir: PathBuf) {
        // avoid an unbounded directory stack and reallocs for perf
        if self.stack.len() == self.stack.capacity() {
            self.stack.pop_back();
        }

        self.stack.push_front(dir);
    }

    /// Takes the most recently pushed directory.
    pub fn pop(&mut self) -> Option<PathBuf> {
        self.stack.pop_front()
    }
}

impl Default for WorkingDir {
    fn default() -> Self {
        Self::new()
    }
}
