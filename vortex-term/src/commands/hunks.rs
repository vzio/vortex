//! Stage, unstage and revert some lines of a diff of the working tree, its hunks, or whole files.
//! Called by the diff view (`ui/diff_view.rs`), which shows the result.
//!
//! - Staging and unstaging write the index with the git CLI (see `vortex_vcs`'s
//!   `set_index_file`), from the texts the diff shows: they change no text, so they are not
//!   part of undo; unstaging is the inverse of staging.
//! - Reverting is an edit of the file's buffer (opened if needed), one transaction, then a write:
//!   `u` in the buffer undoes it. It goes back to the index version, so what is staged is never
//!   lost; in a buffer without a file (`:practice`), to the diff base.
//! - An untracked file has nothing to go back to: reverting it deletes it, after a confirmation.

pub(crate) mod versions;

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, ensure, Result};
use vortex_core::Rope;
use vortex_vcs::staging::{Change, LineHunk, Lines};
use vortex_vcs::FileChange;
use vortex_view::editor::Action;
use vortex_view::{DocumentId, Editor};

use crate::ui::diff_view::{Actions, Target};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Stage,
    Unstage,
    Revert,
}

/// What an action applies to.
pub(crate) enum Scope {
    /// A hunk of the diff from HEAD (the left side) to the working tree (the right side).
    Hunk(LineHunk),
    /// Some of the changed lines of that diff.
    Lines(Lines),
    File,
}

impl Scope {
    /// As a message names it.
    fn name(&self, path: &Path) -> String {
        match self {
            Scope::Hunk(_) => "the hunk".to_string(),
            Scope::Lines(lines) => {
                let (added, removed) = lines.count();
                format!("the lines (+{added} -{removed})")
            }
            Scope::File => relative(path),
        }
    }

    /// The changed lines it has.
    fn lines(&self, change: &Change) -> Lines {
        match self {
            Scope::Hunk(hunk) => change.lines_of(hunk),
            Scope::Lines(lines) => lines.clone(),
            Scope::File => change.all_lines(),
        }
    }
}

pub(crate) enum Outcome {
    /// Done, with a message for the statusline.
    Done(String),
    /// There was nothing to do, for the reason of the message.
    Nothing(String),
    /// The index was written, with these changed lines (`None`: it isn't HEAD with some of them).
    Staged(String, Option<Lines>),
    /// Reverting this untracked file deletes it: ask first, then call [`delete_untracked`].
    ConfirmDelete(PathBuf),
}

/// Runs `op` on `scope`. `head` and `work` are the texts the diff shows (left and right side), and
/// `staged` the changed lines it shows as staged.
pub(crate) fn run(
    editor: &mut Editor,
    actions: &Actions,
    head: &str,
    work: &str,
    staged: Option<&Lines>,
    op: Op,
    scope: Scope,
) -> Result<Outcome> {
    let path = match &actions.target {
        Target::File(path) => path.clone(),
        Target::Buffer(doc) => {
            ensure!(
                op == Op::Revert,
                "only the files of a git working tree can be staged"
            );
            return revert_buffer(editor, *doc, head, work, &scope).map(Outcome::Done);
        }
    };
    let Some(staging) = &actions.staging else {
        bail!("only the files of a git working tree can be staged");
    };
    let trust_full = trust_full(editor, &path);

    // the diff must show what is there now, or the hunk is not the one on screen: it is built
    // again after any action, so the next key works on what is there
    if op != Op::Unstage {
        crate::handlers::disk::check_paths(editor, std::slice::from_ref(&path));
    }
    let on_disk = versions::working_tree(editor, &path);
    let index = versions::index(
        editor,
        &staging.change,
        on_disk.as_ref().ok().and_then(Option::as_ref),
        trust_full,
    )?;
    if op != Op::Unstage {
        if let Some(doc) = editor.document_by_path(&path) {
            ensure!(
                !doc.is_modified(),
                "{} has unsaved changes: write it first",
                relative(&path)
            );
        }
        let on_disk = on_disk.as_ref().map_err(|err| anyhow!("{err}"))?.as_ref();
        ensure!(
            on_disk.map_or("", |version| &version.text) == work,
            "{} changed: try again",
            relative(&path)
        );
    }
    let index_text = index.version.as_ref().map(|version| version.text.as_str());
    ensure!(
        index_text == staging.index.as_deref(),
        "the index changed: try again"
    );
    if op == Op::Unstage || (op == Op::Stage && !matches!(scope, Scope::File)) {
        editor.diff_providers.no_conflict(&path, trust_full)?;
    }

    let what = scope.name(&path);
    let is_file = matches!(scope, Scope::File);
    match op {
        Op::Stage if is_file => {
            for path in paths(&staging.change) {
                editor.diff_providers.stage_file(&path, trust_full)?;
            }
            return Ok(Outcome::Done(format!("Staged {what}")));
        }
        Op::Unstage if is_file => {
            for path in paths(&staging.change) {
                editor.diff_providers.reset_index_file(&path, trust_full)?;
            }
            return Ok(Outcome::Done(format!("Unstaged {what}")));
        }
        _ => (),
    }

    let change = Change::new(head, index_text.unwrap_or_default(), work);
    let staged = change.staged(staged);
    let lines = scope.lines(&change);
    match op {
        Op::Stage | Op::Unstage => {
            let (text, staged) = match op {
                Op::Stage => change.stage(&lines, staged.as_ref()),
                _ => change.unstage(&lines, staged.as_ref()),
            };
            if op == Op::Unstage && index_text.is_none() && !staging.in_head {
                return Ok(Outcome::Nothing("Nothing is staged".into()));
            }
            if text == index_text.unwrap_or_default() && (index_text.is_some() || text.is_empty()) {
                return Ok(Outcome::Nothing(match (op, &scope) {
                    (Op::Stage, Scope::Hunk(_)) => "The hunk is already staged".into(),
                    (Op::Stage, _) => "The lines are already staged".into(),
                    (_, Scope::Hunk(_)) => "Nothing of the hunk is staged".into(),
                    _ => "The lines aren't staged".into(),
                }));
            }
            // a new file with nothing staged left is untracked again, and a deleted one is
            // deleted once none of its lines is left
            let on_disk = on_disk.ok().flatten();
            let gone = match op {
                Op::Stage => on_disk.is_none(),
                _ => !staging.in_head,
            };
            let bytes = match (text.is_empty() && gone, index.version.or(on_disk)) {
                (true, _) => None,
                (false, Some(version)) => Some(version.encode(&text)?),
                (false, None) => Some(text.into_bytes()),
            };
            let providers = &editor.diff_providers;
            providers.set_index_file(&path, bytes.as_deref(), trust_full)?;
            if let (Op::Stage, Some(from)) = (op, &index.moved_from) {
                providers.set_index_file(from, None, trust_full)?;
            }
            let done = if op == Op::Stage {
                "Staged"
            } else {
                "Unstaged"
            };
            Ok(Outcome::Staged(format!("{done} {what}"), staged))
        }
        Op::Revert => {
            // a removal that is staged (`git rm`): the file is in neither
            let is_staged = || {
                Outcome::Nothing(match &scope {
                    Scope::Hunk(_) => "The hunk is staged: unstage it first".into(),
                    Scope::Lines(_) => "The lines are staged: unstage them first".into(),
                    Scope::File => format!("{} is staged: unstage it first", relative(&path)),
                })
            };
            if index_text.is_none() {
                if path.symlink_metadata().is_err() {
                    return Ok(is_staged());
                }
                editor.diff_providers.ensure_untracked(&path, trust_full)?;
                if !matches!(scope, Scope::Lines(_)) {
                    // untracked: git has no version of it to go back to
                    return Ok(Outcome::ConfirmDelete(path));
                }
            }
            let reverted = match (&scope, index_text) {
                (Scope::File, Some(index)) => index.to_string(),
                _ => change.revert(&lines, staged.as_ref()),
            };
            if reverted == work {
                return Ok(is_staged());
            }
            let doc = match editor.document_by_path(&path) {
                Some(doc) => doc.id(),
                None => editor.open(&path, Action::Load)?,
            };
            edit(editor, doc, &reverted);
            // shown once it is written, instead of `'file' written`
            let message = format!("Reverted {what} and wrote {}", relative(&path));
            editor.saving.say(doc, message.clone());
            if let Err(err) = editor.save::<PathBuf>(doc, None, false) {
                editor.saving.forget_message(doc);
                return Err(err);
            }
            Ok(Outcome::Done(message))
        }
    }
}

/// Deletes the untracked file at `path`, closing its buffer.
pub(crate) fn delete_untracked(editor: &mut Editor, path: &Path) -> Result<String> {
    // a merge may have stopped on it since the question
    let trust_full = trust_full(editor, path);
    editor.diff_providers.ensure_untracked(path, trust_full)?;
    if let Some(doc) = editor.document_by_path(path) {
        ensure!(
            !doc.is_modified(),
            "{} has unsaved changes: write it first",
            relative(path)
        );
        let doc = doc.id();
        editor
            .close_document(doc, true)
            .map_err(|_| anyhow!("failed to close the buffer of {}", relative(path)))?;
    }
    std::fs::remove_file(path)
        .map_err(|err| anyhow!("failed to delete {}: {err}", relative(path)))?;
    Ok(format!("Deleted {}", relative(path)))
}

/// Reverts a buffer without a file to the left side of its diff (its diff base).
fn revert_buffer(
    editor: &mut Editor,
    doc: DocumentId,
    base: &str,
    work: &str,
    scope: &Scope,
) -> Result<String> {
    let text = editor
        .document(doc)
        .ok_or_else(|| anyhow!("the buffer is closed"))?
        .text()
        .to_string();
    ensure!(text == work, "the buffer changed: try again");
    let (reverted, what) = match scope {
        Scope::File => (base.to_string(), "the buffer".to_string()),
        scope => {
            let change = Change::new(base, base, work);
            let lines = scope.lines(&change);
            let reverted = change.revert(&lines, Some(&change.no_lines()));
            (reverted, scope.name(Path::new("")))
        }
    };
    edit(editor, doc, &reverted);
    let it = match scope {
        Scope::Lines(_) => "them",
        _ => "it",
    };
    Ok(format!("Reverted {what}: u brings {it} back"))
}

/// Changes the text of `doc` to `text`, as one undoable step.
fn edit(editor: &mut Editor, doc: DocumentId, text: &str) {
    let view = editor.get_synced_view_id(doc);
    let document = editor
        .documents
        .get_mut(&doc)
        .expect("the document is open");
    let transaction = vortex_core::diff::compare_ropes(document.text(), &Rope::from(text));
    let view = editor.tree.get_mut(view);
    document.apply(&transaction, view.id);
    document.append_changes_to_history(view);
}

/// The paths a whole-file action changes: both for a rename.
fn paths(change: &FileChange) -> Vec<PathBuf> {
    match change {
        FileChange::Renamed { from_path, to_path } => vec![from_path.clone(), to_path.clone()],
        change => vec![change.path().to_path_buf()],
    }
}

fn trust_full(editor: &Editor, path: &Path) -> bool {
    let workspace = vortex_loader::find_workspace_in(path.parent().unwrap_or(path)).0;
    editor
        .workspace_trust
        .query(&workspace, vortex_loader::workspace_trust::TrustQuery::Git)
        .is_trusted()
}

fn relative(path: &Path) -> String {
    vortex_stdx::path::get_relative_path(path)
        .display()
        .to_string()
}
