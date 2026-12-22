//! State for `x` (`extend_line_below`) on empty lines.
//!
//! On an empty line the range `x` selects (the line ending) is the same as the 1-wide cursor on
//! that line, so the range alone can't tell "`x` was just pressed" from "the cursor is here".
//! `extend_line_below` remembers the selection it last set (the marker); the marker is dropped by
//! any other selection change in that view, and by any edit of that document, so only an
//! untouched selection that `x` itself produced counts as a selected line.
//!
//! The hooks that drop it have no editor: they share it with the editor's extensions.

use std::sync::Arc;

use parking_lot::Mutex;
use vortex_core::Selection;
use vortex_event::register_hook;
use vortex_view::events::{DocumentDidChange, SelectionDidChange};
use vortex_view::handlers::Handlers;
use vortex_view::{DocumentId, Editor, ViewId};

/// The selection `x` last set, and where.
#[derive(Clone, Default)]
struct Marker(Arc<Mutex<Option<(DocumentId, ViewId, Selection)>>>);

impl Marker {
    fn mark(&self, doc: DocumentId, view: ViewId, selection: &Selection) {
        *self.0.lock() = Some((doc, view, selection.clone()));
    }

    fn is_on(&self, doc: DocumentId, view: ViewId, selection: &Selection) -> bool {
        let marker = self.0.lock();
        matches!(&*marker, Some((d, v, s)) if *d == doc && *v == view && s == selection)
    }

    fn clear_if(&self, matches: impl FnOnce(DocumentId, ViewId) -> bool) {
        let mut marker = self.0.lock();
        if marker.as_ref().is_some_and(|(d, v, _)| matches(*d, *v)) {
            *marker = None;
        }
    }
}

/// Remembers `selection` as the one `x` just set in this view. Call it after `set_selection`,
/// which clears the marker through the hook below.
pub fn mark(editor: &Editor, doc: DocumentId, view: ViewId) {
    if let Some(marker) = editor.extensions.get::<Marker>() {
        marker.mark(doc, view, editor.documents[&doc].selection(view));
    }
}

/// Whether the selection of `doc` in `view` is exactly what `x` last set in this view, with
/// nothing changed since.
pub fn is_marked(editor: &Editor, doc: DocumentId, view: ViewId) -> bool {
    let marker = editor.extensions.get::<Marker>();
    marker.is_some_and(|marker| marker.is_on(doc, view, editor.documents[&doc].selection(view)))
}

pub(super) fn register_hooks(handlers: &mut Handlers) {
    let marker = Marker::default();
    handlers.extensions.insert(marker.clone());
    let selected = marker.clone();
    register_hook!(move |event: &mut SelectionDidChange<'_>| {
        // Not only the selection of the marked document: another buffer shown in the same view
        // must not inherit the marker.
        selected.clear_if(|_, view| view == event.view);
        Ok(())
    });
    register_hook!(move |event: &mut DocumentDidChange<'_>| {
        // Edits move the selection without a `SelectionDidChange`.
        marker.clear_if(|doc, _| doc == event.doc.id());
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_matches_only_the_exact_selection() {
        let doc = DocumentId::default();
        let view = ViewId::default();
        let selection = Selection::single(2, 3);
        let marker = Marker::default();
        assert!(!marker.is_on(doc, view, &selection));
        marker.mark(doc, view, &selection);
        assert!(marker.is_on(doc, view, &selection));
        assert!(!marker.is_on(doc, view, &Selection::single(2, 4)));
        assert!(!marker.is_on(doc, view, &Selection::single(3, 2)));
        marker.clear_if(|_, v| v == view);
        assert!(!marker.is_on(doc, view, &selection));
    }
}
