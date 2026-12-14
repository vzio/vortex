//! The base of git's gutter follows `HEAD` (this fork).
//!
//! The gutter diffs a buffer against its file at `HEAD`, read when the file is opened or
//! reloaded. A commit, a checkout or a reset made by another program moves `HEAD` without
//! changing the file, so nothing reloads it and the gutter goes on showing as uncommitted what
//! was just committed. So the bases are read again when `HEAD` may have moved: when the editor
//! (or a terminal window) gives focus back to the text, and when a watcher of the working tree
//! (watch mode's, a live view's) sees the git directory change. The reading happens on a thread
//! for blocking work; a base is only replaced when it differs.

use std::path::PathBuf;

use vortex_loader::workspace_trust::TrustQuery;
use vortex_view::{DocumentId, Editor};

use crate::job;

/// Reads the base of every open file again, and replaces those that changed.
pub fn refresh_all(editor: &mut Editor) {
    // (there is no runtime in some tests)
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    let files: Vec<(DocumentId, PathBuf, bool)> = editor
        .documents()
        .filter_map(|doc| {
            let path = doc.path()?.to_owned();
            let trust_full = editor
                .workspace_trust
                .query(doc.workspace_root(), TrustQuery::Git)
                .is_trusted();
            Some((doc.id(), path, trust_full))
        })
        .collect();
    if files.is_empty() {
        return;
    }
    let providers = editor.diff_providers.clone();
    tokio::spawn(async move {
        let read = tokio::task::spawn_blocking(move || {
            files
                .into_iter()
                .map(|(id, path, trust_full)| (id, providers.get_diff_base(&path, trust_full)))
                .collect::<Vec<_>>()
        })
        .await;
        let Ok(bases) = read else {
            return;
        };
        job::dispatch(move |editor, _| apply(editor, bases)).await;
    });
}

fn apply(editor: &mut Editor, bases: Vec<(DocumentId, Option<Vec<u8>>)>) {
    let mut changed = false;
    for (id, base) in bases {
        let Some(doc) = editor.document_mut(id) else {
            continue;
        };
        let current = doc
            .diff_handle()
            .map(|diff| diff.load().diff_base().to_string());
        match base {
            Some(base) if current.as_deref().map(str::as_bytes) != Some(base.as_slice()) => {
                doc.set_diff_base(base);
                changed = true;
            }
            // no longer in `HEAD` (or no longer in a repository)
            None if current.is_some() => {
                doc.clear_diff_base();
                changed = true;
            }
            _ => (),
        }
    }
    if changed {
        vortex_event::request_redraw();
    }
}
