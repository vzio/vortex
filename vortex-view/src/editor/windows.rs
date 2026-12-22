//! The windows (views) of the editor: switching documents in them, splitting, closing, resizing,
//! focusing and keeping the cursor in view.

use crate::{
    document::Mode,
    events::DocumentFocusLost,
    graphics::Rect,
    tree::{self},
    Document, DocumentId, View, ViewId,
};
use vortex_event::dispatch;

use vortex_core::Range;

use super::{Action, Editor};

impl Editor {
    /// Tells each terminal shown (this fork) the size of its window.
    pub fn resize_terminals(&self) {
        for (window, _) in self.tree.windows() {
            let crate::tree::Window::Screen(view) = window else {
                continue;
            };
            if let Some(terminal) = self.terminals.get(view.screen) {
                let area = view.inner_area();
                terminal.shell.resize(crate::terminal::Size {
                    rows: area.height,
                    cols: area.width,
                });
            }
        }
    }

    pub(super) fn replace_document_in_view(&mut self, current_view: ViewId, doc_id: DocumentId) {
        let scrolloff = self.config().scrolloff;
        let view = self.tree.get_mut(current_view);

        view.doc = doc_id;
        let doc = doc_mut!(self, &doc_id);

        doc.ensure_view_init(view.id);
        view.sync_changes(doc);
        doc.mark_as_focused();

        view.ensure_cursor_in_view(doc, scrolloff)
    }

    /// From a screen's window (this fork), a document opens in the window for documents; else
    /// in the window of the screen, when the screen covers a text window (it closes); else in a
    /// new split (`action` becomes a split). Does nothing for the split actions, for
    /// `Action::Load` (it loads a buffer in the background: reverting a hunk from the diff, LSP
    /// edits, watch), or from a text window. Leaves the focus on the text window the document
    /// opens in.
    pub(crate) fn leave_screen_for_text(&mut self, action: &mut Action) {
        // a terminal's lines (its normal mode, this fork) are the terminal's, as its window is
        let on_lines = self
            .tree
            .try_get(self.tree.focus)
            .and_then(|view| self.documents.get(&view.doc))
            .is_some_and(|doc| doc.lines_of().is_some());
        if matches!(*action, Action::Replace) && on_lines {
            match self.document_view() {
                Some(view) => self.focus(view),
                None => *action = Action::VerticalSplit,
            }
            return;
        }
        if on_lines && matches!(*action, Action::HorizontalSplit | Action::VerticalSplit) {
            // a split splits the terminal's own window, its lines gone first: they are only ever
            // in the one window over it
            let screen = self
                .tree
                .try_get(self.tree.focus)
                .and_then(|view| self.documents.get(&view.doc))
                .and_then(|doc| doc.lines_of());
            if let Some(screen) = screen {
                self.drop_terminal_lines(screen);
            }
            return;
        }
        if matches!(*action, Action::Replace) && self.is_screen_view(self.tree.focus) {
            let focus = self.tree.focus;
            match self.document_view() {
                Some(view) => self.focus(view),
                None if self
                    .tree
                    .chain(focus)
                    .iter()
                    .any(|&id| self.tree.try_get(id).is_some()) =>
                {
                    // the covers go, down to the text window
                    while self.tree.try_get(self.tree.focus).is_none() {
                        let top = self.tree.focus;
                        let Some(screen) = self.tree.screen_view(top).map(|view| view.screen)
                        else {
                            break;
                        };
                        self.close_screen(screen);
                        if self.tree.focus == top {
                            break;
                        }
                    }
                }
                None => *action = Action::VerticalSplit,
            }
        }
    }

    pub fn switch(&mut self, id: DocumentId, mut action: Action) {
        use crate::tree::Layout;

        if !self.documents.contains_key(&id) {
            log::error!("cannot switch to document that does not exist (anymore)");
            return;
        }

        self.leave_screen_for_text(&mut action);

        if !matches!(action, Action::Load) {
            self.enter_normal_mode();
        }

        let focust_lost = match action {
            Action::Replace => {
                // another buffer is a jump (this fork: history)
                let from = self.place();
                let (view, doc) = current_ref!(self);
                // If the current view is an empty scratch buffer and is not displayed in any other views, delete it.
                // Boolean value is determined before the call to `view_mut` because the operation requires a borrow
                // of `self.tree`, which is mutably borrowed when `view_mut` is called.
                let remove_empty_scratch = !doc.is_modified()
                    // If the buffer has no path and is not modified, it is an empty scratch buffer.
                    && doc.path().is_none()
                    // a past version (this fork) stays until it is closed
                    && doc.past().is_none()
                    // If the buffer we are changing to is not this buffer
                    && id != doc.id
                    // Ensure the buffer is not displayed in any other splits.
                    && !self
                        .tree
                        .all_views()
                        .any(|v| v.doc == doc.id && v.id != view.id);

                let (view, doc) = current!(self);
                let view_id = view.id;

                // Append any outstanding changes to history in the old document.
                doc.append_changes_to_history(view);

                if remove_empty_scratch {
                    // Copy `doc.id` into a variable before calling `self.documents.remove`, which requires a mutable
                    // borrow, invalidating direct access to `doc.id`.
                    let id = doc.id;
                    self.documents.remove(&id);

                    // Remove the scratch buffer from any history
                    for view in self.tree.all_views_mut() {
                        view.remove_document(&id);
                    }
                } else {
                    // Set last accessed doc if it is a different document
                    if doc.id != id {
                        view.add_to_history(view.doc);
                        // Set last modified doc if modified and last modified doc is different
                        if std::mem::take(&mut doc.modified_since_accessed)
                            && view.last_modified_docs[0] != Some(view.doc)
                        {
                            view.last_modified_docs = [Some(view.doc), view.last_modified_docs[0]];
                        }
                    }
                }

                self.replace_document_in_view(view_id, id);
                self.record_jump(crate::history::Jump::Switch, from);

                dispatch(DocumentFocusLost {
                    editor: self,
                    doc: id,
                });
                return;
            }
            Action::Load => {
                let view_id = view!(self).id;
                let doc = doc_mut!(self, &id);
                doc.ensure_view_init(view_id);
                doc.mark_as_focused();
                return;
            }
            Action::HorizontalSplit | Action::VerticalSplit => {
                let focus_lost = self.tree.try_get(self.tree.focus).map(|view| view.doc);
                let left = self.window_content(self.tree.focus);
                // copy the current view, unless there is no view yet
                let view = self
                    .tree
                    .try_get(self.tree.focus)
                    .filter(|v| id == v.doc) // Different Document
                    .cloned()
                    .unwrap_or_else(|| View::new(id, self.config().gutters.clone()));
                let view_id = self.tree.split(
                    view,
                    match action {
                        Action::HorizontalSplit => Layout::Horizontal,
                        Action::VerticalSplit => Layout::Vertical,
                        _ => unreachable!(),
                    },
                );
                // initialize selection for view
                let doc = doc_mut!(self, &id);
                doc.ensure_view_init(view_id);
                doc.mark_as_focused();
                // leaving a terminal (this fork) gives normal mode back
                self.focus_moved(left);
                focus_lost
            }
        };

        self._refresh();
        if let Some(focus_lost) = focust_lost {
            dispatch(DocumentFocusLost {
                editor: self,
                doc: focus_lost,
            });
        }
    }

    /// `:q`, `C-w q`: closes the window `id` with what it covers (this fork: a screen opened
    /// over a buffer goes with it). A window that shows the scratch terminal or the debug panel,
    /// unless it is the last window, is only hidden, to come back where it was.
    pub fn close(&mut self, id: ViewId) {
        let chain = self.tree.chain(id);
        let kept = chain.iter().find_map(|&window| {
            let screen = self.tree.screen_view(window)?.screen;
            self.screen_hides(screen).then_some((window, screen))
        });
        if let Some((window, screen)) = kept {
            if self.tree.windows().count() > 1 {
                // a terminal's lines (its normal mode) go, so it shows live when it comes back
                self.drop_terminal_lines(screen);
                // the covers over it close
                let window = self.view_of(screen).unwrap_or(window);
                while self.tree.top_of(window) != window {
                    let top = self.tree.top_of(window);
                    let Some(shown) = self.tree.uncover(top) else {
                        break;
                    };
                    self.close_lines_of(top, shown);
                }
                self.hide_kept_screen(screen, window);
                return;
            }
        }
        self.close_window(id);
    }

    /// A text window of a screen's lines (`top`) just left the tree, uncovered: its document goes
    /// too. `shown` is the window under it, now shown.
    fn close_lines_of(&mut self, top: ViewId, _shown: ViewId) {
        let docs: Vec<DocumentId> = self
            .documents
            .values()
            .filter(|doc| doc.lines_of().is_some() && doc.selections().contains_key(&top))
            .map(|doc| doc.id())
            .collect();
        for doc in docs {
            let _ = self.close_document(doc, true);
        }
    }

    /// Closes the window `id`, whatever it shows, with what it covers (this fork): the screens
    /// among them close (a terminal's shell is killed), the documents forget the text windows.
    /// The last text window, closed while screens' windows stay, is kept, parked out of the
    /// layout, so that text commands always have one to act on.
    pub fn close_window(&mut self, id: ViewId) {
        let chain = self.tree.chain(id);
        let screens: Vec<crate::screen::ScreenId> = chain
            .iter()
            .filter_map(|&window| self.tree.screen_view(window).map(|view| view.screen))
            .collect();
        // a terminal's lines shown as text (view mode) go with the window
        let lines: Vec<DocumentId> = chain
            .iter()
            .filter_map(|&window| self.tree.try_get(window))
            .map(|view| view.doc)
            .filter(|&doc| !self.is_buffer(doc))
            .collect();
        let focused = self.tree.focus == id;
        let from = self.window_content(id);
        // the last text window of a buffer, alone or under the screens closing with it
        let last_text = (self.tree.windows().count() > 1)
            .then(|| {
                chain.iter().rev().copied().find(|&window| {
                    self.tree
                        .try_get(window)
                        .is_some_and(|view| self.is_buffer(view.doc))
                })
            })
            .flatten()
            .filter(|&keep| {
                !self
                    .tree
                    .all_views()
                    .any(|view| view.id != keep && self.is_buffer(view.doc))
            });
        if let Some(keep) = last_text {
            // the windows over it leave, the ones it covers go with it
            while self.tree.top_of(keep) != keep {
                let top = self.tree.top_of(keep);
                for doc in self.documents.values_mut() {
                    doc.remove_view(top);
                }
                if self.tree.uncover(top).is_none() {
                    break;
                }
            }
            self.tree.park(keep);
        } else {
            for &window in &chain {
                for doc in self.documents.values_mut() {
                    doc.remove_view(window);
                }
            }
            self.tree.remove(id);
        }
        for screen in screens {
            if self.screen_hides(screen) {
                // the last window: the editor quits, or another screen stays
                continue;
            }
            self.drop_screen(screen);
        }
        for doc in lines {
            let _ = self.close_document(doc, true);
        }
        // the focus may land on a terminal, or leave one (this fork)
        if focused {
            self.focus_moved(from);
        }
        self._refresh();
    }

    pub fn resize(&mut self, area: Rect) {
        if self.tree.resize(area) {
            self._refresh();
        };
    }

    pub fn focus(&mut self, view_id: ViewId) {
        if self.tree.focus == view_id {
            return;
        }

        // Reset mode to normal and ensure any pending changes are committed in the old document.
        self.enter_normal_mode();
        let (view, doc) = current!(self);
        doc.append_changes_to_history(view);
        // a screen's window (this fork) has no cursor of the editor's
        if self.tree.try_get(view_id).is_some() {
            self.ensure_cursor_in_view(view_id);
        }
        // Update history places with new document changes.
        for (view, _focused) in self.tree.views_mut() {
            let doc = doc_mut!(self, &view.doc);
            view.sync_changes(doc);
        }

        let prev_id = std::mem::replace(&mut self.tree.focus, view_id);
        if self.tree.try_get(view_id).is_some() {
            doc_mut!(self).mark_as_focused();
        }
        // a screen (this fork): a terminal entered types, one left is told
        self.screen_focused(prev_id);

        if let Some(focus_lost) = self.tree.try_get(prev_id).map(|view| view.doc) {
            dispatch(DocumentFocusLost {
                editor: self,
                doc: focus_lost,
            });
        }
    }

    pub fn focus_next(&mut self) {
        self.focus(self.tree.next());
    }

    pub fn focus_prev(&mut self) {
        self.focus(self.tree.prev());
    }

    pub fn focus_direction(&mut self, direction: tree::Direction) {
        let current_view = self.tree.focus;
        if let Some(id) = self.tree.find_split_in_direction(current_view, direction) {
            self.focus(id)
        }
    }

    pub fn swap_split_in_direction(&mut self, direction: tree::Direction) {
        self.tree.swap_split_in_direction(direction);
    }

    pub fn transpose_view(&mut self) {
        self.tree.transpose();
    }

    pub fn should_close(&self) -> bool {
        self.tree.is_empty()
    }

    pub fn ensure_cursor_in_view(&mut self, id: ViewId) {
        let config = self.config();
        let view = self.tree.get(id);
        let doc = doc_mut!(self, &view.doc);
        view.ensure_cursor_in_view(doc, config.scrolloff)
    }

    /// Switches the editor into normal mode.
    pub fn enter_normal_mode(&mut self) {
        use vortex_core::graphemes;

        if self.mode == Mode::Normal {
            return;
        }

        self.mode = Mode::Normal;
        let (view, doc) = current!(self);

        try_restore_indent(doc, view);

        // if leaving append mode, move cursor back by 1
        if doc.restore_cursor {
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let mut head = range.to();
                if range.head > range.anchor {
                    head = graphemes::prev_grapheme_boundary(text, head);
                }

                Range::new(range.from(), head)
            });

            doc.set_selection(view.id, selection);
            doc.restore_cursor = false;
        }

        // a line break is a space you can see (this fork): the spaces `a` put before breaks stay
        // only once text followed them
        doc.remove_bare_line_end_spaces(view.id);
    }
}

fn try_restore_indent(doc: &mut Document, view: &mut View) {
    use vortex_core::{
        chars::char_is_whitespace,
        line_ending::{line_end_char_index, str_is_line_ending},
        unicode::segmentation::UnicodeSegmentation,
        Operation, Transaction,
    };

    fn inserted_a_new_blank_line(changes: &[Operation], pos: usize, line_end_pos: usize) -> bool {
        if let [Operation::Retain(move_pos), Operation::Insert(ref inserted_str), Operation::Retain(_)] =
            changes
        {
            let mut graphemes = inserted_str.graphemes(true);
            move_pos + inserted_str.len() == pos
                && graphemes.next().is_some_and(str_is_line_ending)
                && graphemes.all(|g| g.chars().all(char_is_whitespace))
                && pos == line_end_pos // ensure no characters exists after current position
        } else {
            false
        }
    }

    let doc_changes = doc.changes().changes();
    let text = doc.text().slice(..);
    let range = doc.selection(view.id).primary();
    let pos = range.cursor(text);
    let line_end_pos = line_end_char_index(&text, range.cursor_line(text));

    if inserted_a_new_blank_line(doc_changes, pos, line_end_pos) {
        // Removes tailing whitespaces for the primary selection only, preserving existing behavior
        let line_start_pos = text.line_to_char(range.cursor_line(text));
        let transaction =
            Transaction::change(doc.text(), [(line_start_pos, pos, None)].into_iter());
        doc.apply(&transaction, view.id);
    }
}
