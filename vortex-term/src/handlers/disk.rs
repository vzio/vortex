//! Stale-buffer protection (fork feature): documents whose file changed on disk.
//!
//! There is no background watcher. The disk is looked at when it matters: after switching to a
//! buffer, when the terminal or the editor (coming back from the terminal panel) regains focus,
//! and right before writing. A document without unsaved changes is reloaded silently, as an
//! undoable step. One with unsaved changes is left alone and the user is warned once per
//! distinct disk content; writing it is refused (see `Document::save_impl`) until `:reload` or
//! `:write!`. A new file that another program created before the buffer was written is a change like
//! any other. A file that was deleted is ignored. The same goes for the hex views (screens) of
//! files, which compare the file's metadata: unwritten bytes keep the view and warn once.

use std::path::PathBuf;

use vortex_event::register_hook;
use vortex_view::{
    document::DiskChange,
    events::{DocumentFocusLost, ScreenFocusLost},
    handlers::Handlers,
    hex::HexView,
    DocumentId, Editor,
};

use crate::events::TerminalFocusGained;
use crate::job;

/// Applies the rule above to these documents.
pub fn check_docs(editor: &mut Editor, docs: impl IntoIterator<Item = DocumentId>) {
    for doc_id in docs {
        check_doc(editor, doc_id);
    }
}

/// The documents whose path is one of `paths` (absolute; compare canonicalized).
pub fn check_paths(editor: &mut Editor, paths: &[PathBuf]) {
    let paths: Vec<_> = paths.iter().map(vortex_stdx::path::canonicalize).collect();
    let docs: Vec<_> = editor
        .documents()
        .filter(|doc| {
            doc.path()
                .is_some_and(|path| paths.iter().any(|p| p == path))
        })
        .map(|doc| doc.id())
        .collect();
    check_docs(editor, docs);
    check_hex(editor, Some(&paths));
}

pub(crate) fn focus_gained(event: &mut TerminalFocusGained) {
    check_all(event.editor);
}

/// Checks all open documents. Called when the editor regains focus, so it also looks at which
/// files git reports as unmerged (a merge may have started or ended in the meantime) and at the
/// bases of git's gutter (a commit may have moved `HEAD`).
pub fn check_all(editor: &mut Editor) {
    let docs: Vec<_> = editor.documents().map(|doc| doc.id()).collect();
    check_docs(editor, docs);
    check_hex(editor, None);
    super::conflicts::refresh(editor);
    // and `HEAD` may have moved: the base of git's gutter
    super::diff_base::refresh_all(editor);
    // and Codex, while it is open, looks for what changed: files, repositories, Folio documents
    crate::codex::session::disk_changed(editor);
}

/// Checks the hex views of files (those of `paths`, canonical, when given): one that changed on
/// disk and has no unwritten bytes reads the file again, keeping its cursor; with unwritten bytes
/// it is left alone and the user is warned once.
fn check_hex(editor: &mut Editor, paths: Option<&[PathBuf]>) {
    let screens: Vec<_> = editor
        .hex_screens()
        .filter(|(_, hex)| {
            hex.path
                .as_ref()
                .is_some_and(|path| paths.is_none_or(|paths| paths.contains(path)))
        })
        .map(|(id, _)| id)
        .collect();
    for id in screens {
        let name = editor
            .screens
            .get(id)
            .map(|screen| screen.name.clone())
            .unwrap_or_default();
        let Some(hex) = editor.screens.state_mut::<HexView>(id) else {
            continue;
        };
        if hex.disk_change() != DiskChange::Changed {
            continue;
        }
        if hex.is_modified() {
            if hex.take_disk_change_warning() {
                editor.set_warning(format!("{name} changed on disk"));
            }
        } else if let Err(err) = hex.reload() {
            editor.set_error(err.to_string());
        }
    }
}

fn check_doc(editor: &mut Editor, doc_id: DocumentId) {
    let Some(doc) = editor.document_mut(doc_id) else {
        return;
    };
    let what = match doc.disk_change() {
        DiskChange::Changed => "changed on disk",
        DiskChange::Created => "was created by another program",
        DiskChange::Unchanged | DiskChange::Missing => return,
    };
    if doc.is_modified() {
        if doc.take_disk_change_warning() {
            let message = format!("{} {what}", doc.display_name());
            editor.set_warning(message);
        }
        return;
    }
    reload(editor, doc_id);
}

/// Reloads a document that has no unsaved changes, through a view that shows it.
fn reload(editor: &mut Editor, doc_id: DocumentId) {
    let scrolloff = editor.config().scrolloff;
    let view_id = editor.get_synced_view_id(doc_id);
    let doc = editor.documents.get_mut(&doc_id).unwrap();
    let trust_full = editor
        .workspace_trust
        .query(
            doc.workspace_root(),
            vortex_loader::workspace_trust::TrustQuery::Git,
        )
        .is_trusted();
    let view = editor.tree.get_mut(view_id);
    if let Err(err) = doc.reload(view, &editor.diff_providers, trust_full) {
        editor.set_error(err.to_string());
        return;
    }
    let view_ids: Vec<_> = doc.selections().keys().copied().collect();
    for id in view_ids {
        if editor.tree.contains(id) {
            let view = editor.tree.get_mut(id);
            if view.doc == doc_id {
                view.sync_changes(doc);
                if id == view_id {
                    view.ensure_cursor_in_view(doc, scrolloff);
                }
            }
        }
    }
    if let Some(path) = doc.path().map(ToOwned::to_owned) {
        editor
            .language_servers
            .file_event_handler
            .file_changed(path);
    }
    super::blame::request(editor, doc_id);
}

pub(super) fn register_hooks(_handlers: &Handlers) {
    // leaving a terminal: its shell may have changed any file
    register_hook!(move |event: &mut ScreenFocusLost<'_>| {
        if event.editor.terminals.is_terminal(event.screen) {
            job::dispatch_blocking(|editor, _| check_all(editor));
        }
        Ok(())
    });
    register_hook!(move |event: &mut DocumentFocusLost<'_>| {
        // leaving a terminal's lines in view mode: its shell may have changed any file
        let left_terminal = event.editor.terminals.of_lines(event.doc).is_some();
        // The caller may still change the new document's selection, so look later.
        job::dispatch_blocking(move |editor, _| {
            if left_terminal {
                check_all(editor);
                return;
            }
            let doc_id = view!(editor).doc;
            check_docs(editor, [doc_id]);
        });
        Ok(())
    });
}
