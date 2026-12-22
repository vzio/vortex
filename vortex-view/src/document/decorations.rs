use std::collections::{HashMap, HashSet};

use vortex_core::{text_annotations::Overlay, Assoc, ChangeSet, Rope};
use vortex_event::TaskController;

use super::{
    CharMarks, DocumentColorSwatches, DocumentHighlights, DocumentInlayHints, DocumentLink,
    InlineAnnotation,
};
use crate::ViewId;

/// What language servers and features draw over a document's text: inlay hints, jump labels,
/// character marks, highlights, code action hints, color swatches and links, with the controllers
/// of the requests that fill them.
#[derive(Default)]
pub struct Decorations {
    /// Inlay hints annotations for the document, by view.
    ///
    /// To know if they're up-to-date, check the `id` field in `DocumentInlayHints`.
    pub inlay_hints: HashMap<ViewId, DocumentInlayHints>,
    /// Set to `true` when the document is updated, reset to `false` on the next inlay hints
    /// update from the LSP
    pub inlay_hints_outdated: bool,
    /// Jump label overlays for each view.
    pub jump_labels: HashMap<ViewId, Vec<Overlay>>,
    /// Marks drawn on characters that may hide (this fork: in a Folio document's shell blocks,
    /// see FORK.md, "Running commands"), kept by the application as the text changes.
    pub char_marks: CharMarks,
    /// LSP document highlights for each view, stored as char ranges.
    pub document_highlights: HashMap<ViewId, DocumentHighlights>,
    /// LSP code action hints for each view.
    pub code_action_hints: HashSet<ViewId>,
    /// Annotations for LSP document color swatches
    pub color_swatches: Option<DocumentColorSwatches>,
    /// Cached LSP document links for navigation (e.g. goto_file).
    pub document_links: Vec<DocumentLink>,
    // NOTE: ideally this would live on the handler for color swatches. This is blocked on a
    // large refactor that would make `&mut Editor` available on the `DocumentDidChange` event.
    pub color_swatch_controller: TaskController,
    /// Per-view task controllers for canceling in-flight document highlight requests.
    pub document_highlight_controllers: HashMap<ViewId, TaskController>,
    /// Per-view task controllers for canceling in-flight code action requests.
    pub code_action_controllers: HashMap<ViewId, TaskController>,
    pub pull_diagnostic_controller: TaskController,
    pub document_link_controller: TaskController,
}

impl Decorations {
    /// Moves the inlay hints and the highlights along with an edit of `text`, which is the text
    /// after it.
    pub(super) fn map(&mut self, changes: &ChangeSet, text: &Rope) {
        // Update the inlay hint annotations' positions, helping ensure they are displayed in the proper place
        let apply_inlay_hint_changes = |annotations: &mut Vec<InlineAnnotation>| {
            changes.update_positions(
                annotations
                    .iter_mut()
                    .map(|annotation| (&mut annotation.char_idx, Assoc::After)),
            );
        };

        self.inlay_hints_outdated = true;
        for text_annotation in self.inlay_hints.values_mut() {
            let DocumentInlayHints {
                id: _,
                type_inlay_hints,
                parameter_inlay_hints,
                other_inlay_hints,
                padding_before_inlay_hints,
                padding_after_inlay_hints,
            } = text_annotation;

            apply_inlay_hint_changes(padding_before_inlay_hints);
            apply_inlay_hint_changes(type_inlay_hints);
            apply_inlay_hint_changes(parameter_inlay_hints);
            apply_inlay_hint_changes(other_inlay_hints);
            apply_inlay_hint_changes(padding_after_inlay_hints);
        }

        for highlights in self.document_highlights.values_mut() {
            let text_len = text.len_chars();
            let mut updated = Vec::with_capacity(highlights.ranges.len());
            for mut range in highlights.ranges.drain(..) {
                changes.update_positions(
                    [
                        (&mut range.start, Assoc::After),
                        (&mut range.end, Assoc::After),
                    ]
                    .into_iter(),
                );
                if range.start >= text_len {
                    continue;
                }
                let end = range.end.min(text_len);
                if range.start < end {
                    updated.push(range.start..end);
                }
            }
            highlights.ranges = updated;
        }
    }
}
