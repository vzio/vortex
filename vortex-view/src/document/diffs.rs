use std::sync::Arc;

use arc_swap::ArcSwap;
use vortex_core::Rope;
use vortex_vcs::DiffHandle;

/// What a document is compared against: the diff against the version control base, the diff
/// against the baseline of a watch session, and the head of the repository.
#[derive(Default)]
pub struct Diffs {
    handle: Option<DiffHandle>,
    /// The diff against the baseline of the watch session, for its gutter markers (fork
    /// feature, see `crate::watch`).
    watch: Option<DiffHandle>,
    head: Option<Arc<ArcSwap<Box<str>>>>,
}

impl Diffs {
    /// The diff against the version control base.
    pub fn handle(&self) -> Option<&DiffHandle> {
        self.handle.as_ref()
    }

    /// Intialize/updates the differ with a new base, for the document's `text`.
    pub(super) fn set_base(&mut self, base: Rope, text: &Rope) {
        if let Some(differ) = &self.handle {
            differ.update_diff_base(base);
            return;
        }
        self.handle = Some(DiffHandle::new(base, text.clone()))
    }

    /// Drops the differ: the file has no base any more.
    pub(super) fn clear_base(&mut self) {
        self.handle = None;
    }

    /// The diff against the baseline of the watch session: its hunks are the changes of the
    /// session.
    pub fn watch(&self) -> Option<&DiffHandle> {
        self.watch.as_ref()
    }

    /// Diffs against `base`, for the document's `text`.
    pub(super) fn set_watch_base(&mut self, base: Rope, text: &Rope) {
        match &self.watch {
            Some(differ) => {
                differ.update_diff_base(base);
            }
            None => self.watch = Some(DiffHandle::new(base, text.clone())),
        }
    }

    pub(super) fn clear_watch_base(&mut self) {
        self.watch = None;
    }

    /// Starts computing the diffs in parallel for the new `text` of the document.
    pub(super) fn update_document(&self, text: &Rope) {
        if let Some(diff_handle) = &self.handle {
            diff_handle.update_document(text.clone(), false);
        }
        if let Some(watch_diff) = &self.watch {
            watch_diff.update_document(text.clone(), false);
        }
    }

    pub fn head(&self) -> Option<Arc<Box<str>>> {
        self.head.as_ref().map(|a| a.load_full())
    }

    pub(super) fn set_head(&mut self, head: Option<Arc<ArcSwap<Box<str>>>>) {
        self.head = head;
    }
}
