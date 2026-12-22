//! Format on save for Markdown, with a fallback: when the formatter (prettier) is missing or
//! fails, the built-in table alignment runs instead and the file is still written, with a note
//! after the `written` message. `:w --no-format` skips both, and so does `auto-format = false`.

use crate::events::BeforeUnformattedSave;
use vortex_view::{Document, DocumentId, Editor, ViewId};

use super::{is_markdown, tables};

/// Why the fallback runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The formatter isn't installed (or none is configured), and no language server formats.
    Missing,
    /// The formatter failed.
    Failed,
}

/// Whether `doc` falls back to the table alignment when its formatter is missing or fails:
/// Markdown only, other languages keep their formatter's behaviour.
pub fn falls_back(doc: &Document) -> bool {
    is_markdown(doc)
}

/// Whether saving `doc` formats it, so that a missing formatter means the fallback (`auto-format`
/// of its language; `:w --no-format` and the editor's `auto-format` are checked by the caller).
pub fn formats_on_save(doc: &Document) -> bool {
    falls_back(doc)
        && doc
            .language_config()
            .is_some_and(|config| config.auto_format)
}

/// The short note saying why the fallback ran: `prettier not found: tables aligned`.
pub fn note(doc: &Document, why: Why) -> String {
    let formatter = doc
        .language_config()
        .and_then(|config| config.formatter.as_ref())
        .map(|formatter| formatter.command.as_str());
    match (formatter, why) {
        (Some(command), Why::Missing) => format!("{command} not found: tables aligned"),
        (Some(command), Why::Failed) => format!("{command} failed: tables aligned"),
        (None, _) => "no formatter: tables aligned".to_string(),
    }
}

/// Aligns the tables of document `doc` in `view`, as one undo step, and returns the note saying
/// why. The note goes after the `written` message when the document is written next.
pub fn fall_back(editor: &mut Editor, doc: DocumentId, view: ViewId, why: Why) -> Option<String> {
    let note = {
        let doc = editor.documents.get(&doc)?;
        falls_back(doc).then(|| note(doc, why))?
    };
    if editor.tree.contains(view) {
        let doc = vortex_view::doc_mut!(editor, &doc);
        let view = vortex_view::view_mut!(editor, view);
        if let Some(transaction) = tables::align(doc.text()) {
            doc.apply(&transaction, view.id);
            doc.append_changes_to_history(view);
        }
    }
    Some(note)
}

/// Before saving document `doc` that has no formatter to run: the fallback, if it formats on
/// save, with its note kept for the `written` message.
pub(crate) fn before_save(event: &mut BeforeUnformattedSave) {
    let (editor, doc, view) = (&mut *event.editor, event.doc, event.view);
    if !editor.documents.get(&doc).is_some_and(formats_on_save) {
        return;
    }
    if let Some(note) = fall_back(editor, doc, view, Why::Missing) {
        editor.save_notes.insert(doc, note);
    }
}
