//! Editing a document: selections, applying transactions, undo and redo, savepoints, history and
//! revisions.

use arc_swap::access::DynAccess;

use ::parking_lot::Mutex;
use std::sync::Arc;
use std::time::SystemTime;

use vortex_core::{
    history::{State, UndoKind},
    ChangeSet, Range, Selection, Transaction,
};

use crate::{
    document::DocumentSavedEvent,
    events::{DocumentDidChange, SelectionDidChange},
    View, ViewId,
};

use std::mem;

use super::{DiskState, Document};

#[derive(Debug)]
pub struct SavePoint {
    /// The view this savepoint is associated with
    pub view: ViewId,
    revert: Mutex<Transaction>,
}

/// See [`Document::set_line_end_spaces`].
#[derive(Debug, Clone)]
pub struct LineEndSpaces {
    /// Where each space is.
    pub positions: Vec<usize>,
    /// The document's version right after the spaces went in: still the same while no text
    /// followed them.
    pub version: i32,
}

impl LineEndSpaces {
    /// Moves the spaces along with `changes`.
    fn map(&mut self, changes: &ChangeSet) {
        for pos in &mut self.positions {
            *pos = changes.map_pos(*pos, vortex_core::Assoc::After);
        }
    }
}

fn take_with<T, F>(mut_ref: &mut T, f: F)
where
    T: Default,
    F: FnOnce(T) -> T,
{
    *mut_ref = f(mem::take(mut_ref));
}

impl Document {
    /// Select text within the [`Document`].
    pub fn set_selection(&mut self, view_id: ViewId, selection: Selection) {
        // TODO: use a transaction?
        self.selections
            .insert(view_id, selection.ensure_invariants(self.text().slice(..)));
        vortex_event::dispatch(SelectionDidChange {
            doc: self,
            view: view_id,
        })
    }

    /// Find the origin selection of the text in a document, i.e. where
    /// a single cursor would go if it were on the first grapheme. If
    /// the text is empty, returns (0, 0).
    pub fn origin(&self) -> Range {
        if self.text().len_chars() == 0 {
            return Range::new(0, 0);
        }

        Range::new(0, 1).grapheme_aligned(self.text().slice(..))
    }

    /// Reset the view's selection on this document to the
    /// [origin](Document::origin) cursor.
    pub fn reset_selection(&mut self, view_id: ViewId) {
        let origin = self.origin();
        self.set_selection(view_id, Selection::single(origin.anchor, origin.head));
    }

    /// Initializes a new selection and view_data for the given view
    /// if it does not already have them.
    pub fn ensure_view_init(&mut self, view_id: ViewId) {
        if !self.selections.contains_key(&view_id) {
            self.reset_selection(view_id);
        }

        self.view_data_mut(view_id);
    }

    /// Mark document as recent used for MRU sorting
    pub fn mark_as_focused(&mut self) {
        self.focused_at = std::time::Instant::now();
    }

    /// Remove a view's selection and inlay hints from this document.
    pub fn remove_view(&mut self, view_id: ViewId) {
        self.selections.remove(&view_id);
        self.view_data.remove(&view_id);
        self.decorations.inlay_hints.remove(&view_id);
        self.decorations.jump_labels.remove(&view_id);
        self.decorations.document_highlights.remove(&view_id);
        self.decorations
            .document_highlight_controllers
            .remove(&view_id);
        self.decorations.code_action_hints.remove(&view_id);
        self.decorations.code_action_controllers.remove(&view_id);
    }

    /// Apply a [`Transaction`] to the [`Document`] to change its text.
    fn apply_impl(
        &mut self,
        transaction: &Transaction,
        view_id: ViewId,
        emit_lsp_notification: bool,
    ) -> bool {
        use vortex_core::Assoc;

        // a screen's lines are as the screen showed them
        if self.read_only.lines_of().is_some() {
            return false;
        }
        // a past version is as the commit had it
        if self.read_only.refuses(transaction.changes()) {
            return false;
        }

        let old_doc = self.text().clone();
        let changes = transaction.changes();
        if !changes.apply(&mut self.text) {
            return false;
        }

        if changes.is_empty() {
            if let Some(selection) = transaction.selection() {
                self.selections.insert(
                    view_id,
                    selection.clone().ensure_invariants(self.text.slice(..)),
                );
                vortex_event::dispatch(SelectionDidChange {
                    doc: self,
                    view: view_id,
                });
            }
            return true;
        }

        self.modified_since_accessed = true;
        self.version += 1;

        if let Some(spaces) = &mut self.line_end_spaces {
            spaces.map(transaction.changes());
        }

        for selection in self.selections.values_mut() {
            *selection = selection
                .clone()
                // Map through changes
                .map(transaction.changes())
                // Ensure all selections across all views still adhere to invariants.
                .ensure_invariants(self.text.slice(..));
        }

        self.bookmarks
            .apply(&old_doc, self.text.slice(..), transaction.changes());

        for view_data in self.view_data.values_mut() {
            view_data.view_position.anchor = transaction
                .changes()
                .map_pos(view_data.view_position.anchor, Assoc::Before);
        }

        // generate revert to savepoint
        if !self.savepoints.is_empty() {
            let revert = transaction.invert(&old_doc);
            self.savepoints
                .retain_mut(|save_point| match save_point.upgrade() {
                    Some(savepoint) => {
                        let mut revert_to_savepoint = savepoint.revert.lock();
                        *revert_to_savepoint =
                            revert.clone().compose(mem::take(&mut revert_to_savepoint));
                        true
                    }
                    None => false,
                })
        }

        // update tree-sitter syntax tree
        if let Some(syntax) = &mut self.syntax {
            let loader = self.syn_loader.load();
            if let Err(err) = syntax.update(
                old_doc.slice(..),
                self.text.slice(..),
                transaction.changes(),
                &loader,
            ) {
                self.syntax = None;
                if err == vortex_core::syntax::HighlighterError::Timeout {
                    self.unparsed = true;
                } else {
                    log::error!("TS parser failed, disabling TS for the current buffer: {err}");
                }
            }
        }

        // TODO: all of that should likely just be hooks
        // start computing the diff in parallel
        self.diffs.update_document(&self.text);

        // map diagnostics over changes too
        changes.update_positions(self.diagnostics.iter_mut().map(|diagnostic| {
            let assoc = if diagnostic.starts_at_word {
                Assoc::BeforeWord
            } else {
                Assoc::After
            };
            (&mut diagnostic.range.start, assoc)
        }));
        changes.update_positions(self.diagnostics.iter_mut().filter_map(|diagnostic| {
            if diagnostic.zero_width {
                // for zero width diagnostics treat the diagnostic as a point
                // rather than a range
                return None;
            }
            let assoc = if diagnostic.ends_at_word {
                Assoc::AfterWord
            } else {
                Assoc::Before
            };
            Some((&mut diagnostic.range.end, assoc))
        }));
        self.diagnostics.retain_mut(|diagnostic| {
            if diagnostic.zero_width {
                diagnostic.range.end = diagnostic.range.start
            } else if diagnostic.range.start >= diagnostic.range.end {
                return false;
            }
            diagnostic.line = self.text.char_to_line(diagnostic.range.start);
            true
        });

        self.diagnostics.sort_by_key(|diagnostic| {
            (
                diagnostic.range,
                diagnostic.severity,
                diagnostic.provider.clone(),
            )
        });

        self.decorations.map(changes, &self.text);

        vortex_event::dispatch(DocumentDidChange {
            doc: self,
            view: view_id,
            old_text: &old_doc,
            changes,
            ghost_transaction: !emit_lsp_notification,
        });

        // if specified, the current selection should instead be replaced by transaction.selection
        if let Some(selection) = transaction.selection() {
            self.selections.insert(
                view_id,
                selection.clone().ensure_invariants(self.text.slice(..)),
            );
            vortex_event::dispatch(SelectionDidChange {
                doc: self,
                view: view_id,
            });
        }

        true
    }

    fn apply_inner(
        &mut self,
        transaction: &Transaction,
        view_id: ViewId,
        emit_lsp_notification: bool,
    ) -> bool {
        // a past version refuses the edit before anything is recorded: no pending changes, no undo
        // step, not modified
        if self.read_only.refuses(transaction.changes()) {
            return false;
        }
        // store the state just before any changes are made. This allows us to undo to the
        // state just before a transaction was applied.
        if self.changes.is_empty() && !transaction.changes().is_empty() {
            self.old_state = Some(State {
                doc: self.text.clone(),
                selection: self.selection(view_id).clone(),
            });
            self.bookmarks.leave();
        }

        let success = self.apply_impl(transaction, view_id, emit_lsp_notification);

        if !transaction.changes().is_empty() {
            // Compose this transaction with the previous one
            take_with(&mut self.changes, |changes| {
                changes.compose(transaction.changes().clone())
            });
        }
        success
    }

    /// Remembers the spaces `a` put before line breaks, or forgets them (`None`).
    pub fn set_line_end_spaces(&mut self, spaces: Option<LineEndSpaces>) {
        self.line_end_spaces = spaces;
    }

    /// Whether no text followed the spaces `a` put before line breaks since they went in.
    pub fn only_line_end_spaces(&self) -> bool {
        self.line_end_spaces
            .as_ref()
            .is_some_and(|spaces| spaces.version == self.version())
    }

    /// Removes the spaces `a` put before line breaks that are still bare: followed by the break,
    /// with no text after them. Composed into the pending changes, so a space and the text after it
    /// are one undo step, and a bare one leaves no change at all.
    pub fn remove_bare_line_end_spaces(&mut self, view_id: ViewId) {
        let Some(spaces) = self.line_end_spaces.take() else {
            return;
        };
        let text = self.text.slice(..);
        let len = text.len_chars();
        let mut bare: Vec<usize> = spaces
            .positions
            .into_iter()
            .filter(|&pos| {
                pos + 1 < len
                    && text.char(pos) == ' '
                    && vortex_core::chars::char_is_line_ending(text.char(pos + 1))
            })
            .collect();
        if bare.is_empty() {
            return;
        }
        bare.sort_unstable();
        bare.dedup();
        let transaction =
            Transaction::change(&self.text, bare.into_iter().map(|pos| (pos, pos + 1, None)));
        self.apply(&transaction, view_id);
    }

    /// Apply a [`Transaction`] to the [`Document`] to change its text.
    pub fn apply(&mut self, transaction: &Transaction, view_id: ViewId) -> bool {
        self.apply_inner(transaction, view_id, true)
    }

    /// [`Self::apply`] for a transaction that moves lines: the line `line` is `to(line)` after it,
    /// and its bookmark goes with it.
    pub fn apply_moving_lines(
        &mut self,
        transaction: &Transaction,
        view_id: ViewId,
        to: impl Fn(usize) -> usize,
    ) -> bool {
        let marks: Vec<_> = self.bookmarks.lines(self.text.slice(..)).collect();
        let success = self.apply(transaction, view_id);
        if success && !marks.is_empty() {
            let marks = marks.into_iter().map(|(seq, line)| (seq, to(line)));
            self.bookmarks.place(self.text.slice(..), marks);
        }
        success
    }

    /// Apply a [`Transaction`] to the [`Document`] to change its text
    /// without notifying the language servers. This is useful for temporary transactions
    /// that must not influence the server.
    pub fn apply_temporary(&mut self, transaction: &Transaction, view_id: ViewId) -> bool {
        self.apply_inner(transaction, view_id, false)
    }

    fn undo_redo_impl(&mut self, view: &mut View, undo: bool) -> bool {
        if undo {
            self.append_changes_to_history(view);
        } else if !self.changes.is_empty() {
            return false;
        }
        let mut history = self.history.take();
        let from = history.current_revision();
        self.bookmarks.leave();
        let txn = if undo { history.undo() } else { history.redo() };
        let success = if let Some(txn) = txn {
            self.apply_impl(txn, view.id, true)
        } else {
            false
        };
        self.bookmarks.moved(from);
        self.bookmarks.arrive(history.current_revision());
        self.history.set(history);

        if success {
            // reset changeset to fix len
            self.changes = ChangeSet::new(self.text().slice(..));
            // Sync with changes with the jumplist selections.
            view.sync_changes(self);
        }
        success
    }

    /// Undo the last modification to the [`Document`]. Returns whether the undo was successful.
    pub fn undo(&mut self, view: &mut View) -> bool {
        self.undo_redo_impl(view, true)
    }

    /// Redo the last modification to the [`Document`]. Returns whether the redo was successful.
    pub fn redo(&mut self, view: &mut View) -> bool {
        self.undo_redo_impl(view, false)
    }

    /// Creates a reference counted snapshot (called savpepoint) of the document.
    ///
    /// The snapshot will remain valid (and updated) idenfinitly as long as ereferences to it exist.
    /// Restoring the snapshot will restore the selection and the contents of the document to
    /// the state it had when this function was called.
    pub fn savepoint(&mut self, view: &View) -> Arc<SavePoint> {
        let revert = Transaction::new(self.text()).with_selection(self.selection(view.id).clone());
        // check if there is already an existing (identical) savepoint around
        if let Some(savepoint) = self
            .savepoints
            .iter()
            .rev()
            .find_map(|savepoint| savepoint.upgrade())
        {
            let transaction = savepoint.revert.lock();
            if savepoint.view == view.id
                && transaction.changes().is_empty()
                && transaction.selection() == revert.selection()
            {
                drop(transaction);
                return savepoint;
            }
        }
        let savepoint = Arc::new(SavePoint {
            view: view.id,
            revert: Mutex::new(revert),
        });
        self.savepoints.push(Arc::downgrade(&savepoint));
        savepoint
    }

    pub fn restore(&mut self, view: &mut View, savepoint: &SavePoint, emit_lsp_notification: bool) {
        assert_eq!(
            savepoint.view, view.id,
            "Savepoint must not be used with a different view!"
        );
        // search and remove savepoint using a ptr comparison
        // this avoids a deadlock as we need to lock the mutex
        let savepoint_idx = self
            .savepoints
            .iter()
            .position(|savepoint_ref| std::ptr::eq(savepoint_ref.as_ptr(), savepoint))
            .expect("Savepoint must belong to this document");

        let savepoint_ref = self.savepoints.remove(savepoint_idx);
        let mut revert = savepoint.revert.lock();
        self.apply_inner(&revert, view.id, emit_lsp_notification);
        *revert = Transaction::new(self.text()).with_selection(self.selection(view.id).clone());
        self.savepoints.push(savepoint_ref)
    }

    fn earlier_later_impl(&mut self, view: &mut View, uk: UndoKind, earlier: bool) -> bool {
        if earlier {
            self.append_changes_to_history(view);
        } else if !self.changes.is_empty() {
            return false;
        }
        let from = self.get_current_revision();
        self.bookmarks.leave();
        let txns = if earlier {
            self.history.get_mut().earlier(uk)
        } else {
            self.history.get_mut().later(uk)
        };
        let mut success = false;
        for txn in txns {
            if self.apply_impl(&txn, view.id, true) {
                success = true;
            }
        }
        self.bookmarks.moved(from);
        let to = self.get_current_revision();
        self.bookmarks.arrive(to);
        if success {
            // reset changeset to fix len
            self.changes = ChangeSet::new(self.text().slice(..));
            // Sync with changes with the jumplist selections.
            view.sync_changes(self);
        }
        success
    }

    /// Undo modifications to the [`Document`] according to `uk`.
    pub fn earlier(&mut self, view: &mut View, uk: UndoKind) -> bool {
        self.earlier_later_impl(view, uk, true)
    }

    /// Redo modifications to the [`Document`] according to `uk`.
    pub fn later(&mut self, view: &mut View, uk: UndoKind) -> bool {
        self.earlier_later_impl(view, uk, false)
    }

    /// Commit pending changes to history
    pub fn append_changes_to_history(&mut self, view: &mut View) {
        if self.changes.is_empty() {
            return;
        }

        let new_changeset = ChangeSet::new(self.text().slice(..));
        let changes = std::mem::replace(&mut self.changes, new_changeset);
        // Instead of doing this messy merge we could always commit, and based on transaction
        // annotations either add a new layer or compose into the previous one.
        let transaction =
            Transaction::from(changes).with_selection(self.selection(view.id).clone());

        // HAXX: we need to reconstruct the state as it was before the changes..
        let old_state = self.old_state.take().expect("no old_state available");

        let mut history = self.history.take();
        self.bookmarks.left(history.current_revision());
        history.commit_revision(&transaction, &old_state);
        self.history.set(history);

        // Update jumplist entries in the view.
        view.apply(&transaction, self);
    }

    /// If there are unsaved modifications.
    pub fn is_modified(&self) -> bool {
        let history = self.history.take();
        let current_revision = history.current_revision();
        self.history.set(history);
        log::debug!(
            "id {} modified - last saved: {}, current: {}",
            self.id,
            self.last_saved_revision,
            current_revision
        );
        current_revision != self.last_saved_revision || !self.changes.is_empty()
    }

    /// Save modifications to history, and so [`Self::is_modified`] will return false.
    /// Where the history stands now, to fold what follows into one revision with
    /// [`Self::squash_history`] (a macro is one undo step).
    pub fn undo_base(&self, view: Option<ViewId>) -> crate::key_macro::UndoBase {
        let history = self.history.take();
        let (revision, len) = (history.current_revision(), history.len());
        self.history.set(history);
        let selection = view
            .and_then(|view| self.selections.get(&view))
            .or_else(|| self.selections.values().next())
            .cloned()
            .unwrap_or_else(|| Selection::point(0));
        crate::key_macro::UndoBase {
            doc: self.id,
            revision,
            len,
            original: State {
                doc: self.text.clone(),
                selection,
            },
            bookmarks: self.bookmarks.base(),
        }
    }

    /// Folds the revisions committed since `base` into one (see
    /// [`vortex_core::history::History::squash`]): changes not yet committed must be committed
    /// first. Returns whether the history changed.
    pub fn squash_history(
        &mut self,
        base: &crate::key_macro::UndoBase,
        selection: Option<Selection>,
    ) -> bool {
        let mut history = self.history.take();
        let saved_current = self.last_saved_revision == history.current_revision();
        let squashed = history.squash(base.revision, base.len, &base.original, selection);
        if squashed {
            self.bookmarks
                .squash(base.revision, base.len, &base.bookmarks);
            if saved_current {
                self.last_saved_revision = history.current_revision();
            } else if self.last_saved_revision >= base.len {
                // saved in between: neither the start nor the end is what is on disk
                self.last_saved_revision = usize::MAX;
            }
        }
        self.history.set(history);
        squashed
    }

    pub fn reset_modified(&mut self) {
        let history = self.history.take();
        let current_revision = history.current_revision();
        self.history.set(history);
        self.last_saved_revision = current_revision;
    }

    /// Remembers what a save wrote.
    pub fn saved(&mut self, event: &DocumentSavedEvent) {
        self.set_last_saved_revision(event.revision, event.save_time, event.disk);
    }

    /// Set the document's latest saved revision to the given one, written as `disk` says.
    pub(super) fn set_last_saved_revision(
        &mut self,
        rev: usize,
        save_time: SystemTime,
        disk: Option<DiskState>,
    ) {
        log::debug!(
            "doc {} revision updated {} -> {}",
            self.id,
            self.last_saved_revision,
            rev
        );
        self.last_saved_revision = rev;
        self.disk.set_last_saved_time(save_time);
        match disk {
            Some(disk) => self.disk.loaded(Some(disk)),
            // gone again since: one that comes is another program's
            None => self.refresh_disk_state(),
        }
    }

    /// Get the current revision number
    pub fn get_current_revision(&mut self) -> usize {
        let history = self.history.take();
        let current_revision = history.current_revision();
        self.history.set(history);
        current_revision
    }
}
