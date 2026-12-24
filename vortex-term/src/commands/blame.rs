//! Commands of inline git blame.

use anyhow::Context as _;
use vortex_vcs::CommitInfo;
use vortex_view::{
    blame::{BlameState, LineBlameResult, NOT_COMMITTED_YET},
    editor::{Config, ConfigEvent},
    DocumentId, Editor,
};

use super::Context;
use crate::handlers::blame as handler;

/// Show the blame of the line of the cursor in the statusline, using the configured format.
pub fn blame_line(cx: &mut Context) {
    let (view, doc) = current_ref!(cx.editor);
    let doc_id = doc.id();
    if doc.path().is_none() {
        cx.editor.set_error("Buffer has no file to blame");
        return;
    }
    let line = doc
        .selection(view.id)
        .primary()
        .cursor_line(doc.text().slice(..));
    if matches!(
        doc.blame().state(),
        BlameState::Unknown | BlameState::Pending
    ) {
        // show it as soon as it is known
        handler::request_unconditionally(cx.editor, doc_id);
        // (after the request, which starts over for another file)
        doc_mut!(cx.editor, &doc_id)
            .blame_mut()
            .set_status_line(Some(line));
    } else {
        show_in_statusline(cx.editor, doc_id, line);
    }
}

pub(crate) fn show_in_statusline(editor: &mut Editor, doc_id: DocumentId, line: usize) {
    match handler::describe(editor, doc_id, line) {
        Ok(text) => editor.set_status(text),
        Err(err) => editor.set_error(err),
    }
}

/// Opens the diff of this file in the commit that last changed the line of the cursor, at the
/// line. With inline blame off too: the blame is read first, or is checked to be of today's HEAD.
pub fn line_commit_diff(cx: &mut Context) {
    let (view, doc) = current_ref!(cx.editor);
    let doc_id = doc.id();
    if doc.path().is_none() {
        cx.editor.set_error("Buffer has no file to blame");
        return;
    }
    let line = doc
        .selection(view.id)
        .primary()
        .cursor_line(doc.text().slice(..));
    handler::request_unconditionally(cx.editor, doc_id);
    // (after the request, which starts over for another file)
    doc_mut!(cx.editor, &doc_id)
        .blame_mut()
        .set_commit_line(Some(line));
}

/// Opens the commit that last changed `line` of the document, now that its blame is known, if the
/// document is still the one with the focus.
pub(crate) fn open_commit_of(editor: &mut Editor, doc_id: DocumentId, line: usize) {
    let is_shown = move |editor: &Editor| {
        let focus = editor.tree.focus;
        editor.tree.screen_view(focus).is_none()
            && editor
                .tree
                .try_get(focus)
                .is_some_and(|view| view.doc == doc_id)
    };
    if !is_shown(editor) {
        return;
    }
    let doc = doc!(editor, &doc_id);
    if matches!(doc.blame().state(), BlameState::Unavailable) {
        return editor.set_error("No blame available for this file");
    }
    let blame = match doc.line_blame(line) {
        LineBlameResult::Blame(blame) => blame,
        LineBlameResult::NotCommittedYet => return editor.set_status(NOT_COMMITTED_YET),
        LineBlameResult::Nothing => return editor.set_error("No blame available for this line"),
    };
    let (path, line) = blame.origin();
    let (path, commit) = (path.to_path_buf(), blame.commit());
    let commit = CommitInfo {
        id: commit.id.to_string(),
        short_id: commit.short_id.clone(),
        summary: commit.title.clone().unwrap_or_default(),
        author: commit.author_name.clone().unwrap_or_default(),
        date: commit.date.clone().unwrap_or_default(),
    };
    let cwd = doc.workspace_root().to_path_buf();
    let trust_full = super::git_log::trust_full(editor, &cwd);
    let providers = editor.diff_providers.clone();
    tokio::task::spawn_blocking(move || {
        let changes = providers.range_changes(&cwd, trust_full, &commit.id, &commit.id);
        let change = changes.map(|changes| {
            let mut changes = changes.into_iter();
            changes.find(|change| change.path() == path)
        });
        crate::job::dispatch_blocking(move |editor, compositor| {
            if !is_shown(editor) {
                return;
            }
            let opened = change.and_then(|change| {
                let change = change.with_context(|| {
                    format!(
                        "{} doesn't change this file in its first parent",
                        commit.short_id
                    )
                })?;
                super::diff_view::open_line_in_commit(
                    editor, compositor, &cwd, &commit, &change, line,
                )
            });
            if let Err(err) = opened {
                editor.set_error(err.to_string());
            }
        });
    });
}

/// Flip `inline-blame.enable`, like `:toggle inline-blame.enable` does.
pub fn toggle_inline_blame(cx: &mut Context) {
    if let Err(err) = toggle(cx.editor) {
        cx.editor.set_error(err.to_string());
    }
}

pub(crate) fn toggle(editor: &mut Editor) -> anyhow::Result<()> {
    let mut config: Config = Config::clone(&editor.config());
    config.inline_blame.enable = !config.inline_blame.enable;
    let enabled = config.inline_blame.enable;
    editor
        .config_events
        .0
        .send(ConfigEvent::Update(Box::new(config)))?;
    editor.set_status(format!(
        "Inline blame {}",
        if enabled { "enabled" } else { "disabled" }
    ));
    Ok(())
}

/// The full hash of the commit that last changed `line` of `doc`, for `:yank-diagnostic` when
/// there is no diagnostic to yank, or why there is none (to append to "No diagnostics...").
pub(crate) fn line_commit(
    editor: &Editor,
    doc: &vortex_view::Document,
    line: usize,
) -> Result<String, &'static str> {
    if !editor.config().inline_blame.enable {
        return Err("");
    }
    match doc.blame().state() {
        BlameState::Unknown | BlameState::Pending => Err(", and the blame isn't ready yet"),
        BlameState::Unavailable => Err(", and no blame for this file"),
        BlameState::NotCommitted | BlameState::Ready(_) => match doc.line_blame(line) {
            LineBlameResult::Blame(blame) => Ok(blame.commit().id.to_string()),
            LineBlameResult::NotCommittedYet => Err(", and the line isn't committed yet"),
            LineBlameResult::Nothing => Err(", and no blame for this line"),
        },
    }
}
