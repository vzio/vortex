//! Codex: the repository as an Atlas, from its folders down to one file's functions and their
//! calls. Facts only: what the code and the language servers say, never a guess.
//!
//! - [`screen`]: the screen's state, its cursor, focus, zoom and keys; [`kind`], what the windows
//!   and the editor ask of it.
//! - [`animate`]: the minimap's and the Atlas's camera gliding instead of snapping, their frames
//!   and their clock.
//! - [`session`]: what Codex knows, kept in memory for the session, invalidated per file.
//! - [`opening`]: what is shown while it reads the repository for the first time: the book that
//!   opens, or the plain screen; `waiting`, the keys typed meanwhile.
//! - `gather`: the task that asks the language servers, in the order the screen needs.
//! - [`folio`]: the Folio, what was chosen from Codex with the relations among it, in a
//!   window beside it.
//! - [`browse`]: `:codex-browse [package]` opens Codex on a package outside the repository (its
//!   importers and the parts used), or the buffer's file's Dependencies.
//!
//! Opening: `V` on a file that is not Markdown (the file, the cursor on the symbol under the
//! editor's cursor), `Space V` (the file's folder), `:codex [path]`, the dashboard's `c`, and
//! `vx --codex [path]`.

pub mod animate;
pub mod folio;
mod gather;
pub mod kind;
pub mod opening;
#[allow(dead_code)]
pub mod screen;
pub mod session;
pub(crate) mod waiting;

/// ROUGH: what the Flow draws with.
pub(crate) mod design {
    pub use super::screen::design::*;
}

use crate::events::Started;
use std::path::{Path, PathBuf};

use vortex_view::{
    screen::{Placement, Screen},
    Editor, ViewId,
};

pub use kind::KIND;
pub use screen::{Codex, Target};

/// The repository a path is in (the current directory's for none).
pub(crate) fn root_of(path: Option<&Path>) -> PathBuf {
    match path {
        Some(path) => {
            let dir = if path.is_dir() {
                path
            } else {
                path.parent().unwrap_or(path)
            };
            vortex_loader::find_workspace_in(dir).0
        }
        None => vortex_loader::find_workspace().0,
    }
}

/// `vx --codex [path]`: on the book.
pub(crate) fn started(event: &mut Started) {
    if event.args.plain {
        event.editor.extensions.insert(opening::Plain);
    }
    let Some(path) = &event.args.codex else {
        return;
    };
    let target = match path {
        Some(path) => Target::Path(path.clone()),
        None => Target::Repo,
    };
    match open(event.editor, target) {
        Ok(()) => opening::show(event.compositor, opening::over(event.editor, None)),
        Err(err) => event.editor.set_error(err.to_string()),
    }
}

/// Opens Codex over the focused window at `target`.
pub fn open(editor: &mut Editor, target: Target) -> anyhow::Result<()> {
    let path = match &target {
        Target::Repo => None,
        Target::Path(path)
        | Target::Folder(path)
        | Target::Dependencies(path)
        | Target::Place { file: path, .. } => Some(path.clone()),
        Target::Package { file, .. } => file.clone(),
    };
    let path = match path {
        Some(path) => {
            let absolute = vortex_stdx::path::canonicalize(&path);
            if !absolute.exists() {
                anyhow::bail!("No such file or folder: {}", path.display());
            }
            Some(absolute)
        }
        None => None,
    };
    // the whole repository: the buffer's, in Codex its own, else the current directory's
    let buffer = editor
        .tree
        .try_get(editor.tree.focus)
        .and_then(|view| editor.document(view.doc))
        .and_then(|doc| doc.path().map(Path::to_path_buf));
    let shown = editor
        .focused_screen()
        .filter(|screen| screen.kind == KIND)
        .and_then(|_| session::root(editor));
    let root = match (path.as_deref().or(buffer.as_deref()), shown) {
        (None, Some(root)) => root,
        (path, _) => root_of(path),
    };
    let target = match (target, path) {
        (Target::Path(_), Some(path)) => Target::Path(path),
        (Target::Folder(_), Some(path)) => Target::Folder(path),
        (Target::Place { at, .. }, Some(path)) => Target::Place { file: path, at },
        (Target::Dependencies(_), Some(path)) => Target::Dependencies(path),
        (Target::Package { name, .. }, path) => Target::Package { name, file: path },
        (target, _) => target,
    };
    let lease = session::acquire(editor, &root);
    let name = format!(
        "codex {}",
        root.file_name().unwrap_or_default().to_string_lossy()
    );
    let source = editor
        .tree
        .try_get(editor.tree.focus)
        .map(|view| view.doc)
        .filter(|_| !editor.is_screen_view(editor.tree.focus));
    let id = editor.add_screen(
        Screen::new(KIND, name)
            .with_state(Codex::new(root, lease, target))
            .with_source(source),
    );
    editor.open_screen(id, Placement::Cover);
    Ok(())
}

/// `V`: Codex at the buffer's file, the cursor on the symbol under the editor's cursor; on a
/// Markdown buffer, its render mode instead.
pub fn view(editor: &mut Editor) -> anyhow::Result<()> {
    let (view, doc) = current_ref!(editor);
    if crate::markdown_view::is_markdown(doc) {
        crate::markdown_view::toggle(editor);
        return Ok(());
    }
    let Some(path) = doc.path().map(Path::to_path_buf) else {
        anyhow::bail!("The buffer has no file");
    };
    let text = doc.text().slice(..);
    let cursor = doc.selection(view.id).primary().cursor(text);
    let line = text.char_to_line(cursor);
    let column = cursor - text.line_to_char(line);
    open(
        editor,
        Target::Place {
            file: path,
            at: (line as u32, column as u32),
        },
    )
}

/// `Space V`: Codex at the buffer's file's folder, the cursor on the file (or at the
/// repository from a buffer without a file).
pub fn folder(editor: &mut Editor) -> anyhow::Result<()> {
    let doc = doc!(editor);
    match doc.path().map(Path::to_path_buf) {
        Some(path) => open(editor, Target::Folder(path)),
        None => open(editor, Target::Repo),
    }
}

/// `:codex-browse [package]`: Codex at a package outside the repository, as a node (who
/// imports it, the parts of it used); without one, the buffer's file's Bibliography at its
/// Dependencies.
pub fn browse(editor: &mut Editor, package: Option<&str>) -> anyhow::Result<()> {
    let file = editor
        .tree
        .try_get(editor.tree.focus)
        .and_then(|view| editor.document(view.doc))
        .and_then(|doc| doc.path().map(Path::to_path_buf));
    match (package, file) {
        (Some(name), file) => open(
            editor,
            Target::Package {
                name: name.to_string(),
                file,
            },
        ),
        (None, Some(file)) => open(editor, Target::Dependencies(file)),
        (None, None) => anyhow::bail!("The buffer has no file: name a package"),
    }
}

/// Closes the Codex that the focused window `view` shows, if it shows one.
pub fn close(editor: &mut Editor, view: ViewId) {
    if editor.focused_screen().map(|screen| screen.kind) == Some(KIND) {
        crate::screens::close(editor, view);
    }
}

/// The packages outside the repository Codex knows of (for `:codex-browse`'s completion):
/// those an answer pointed into this session.
pub fn packages(editor: &Editor) -> Vec<String> {
    session::with(editor, |session| {
        session
            .model
            .as_ref()
            .map(|model| model.packages().into_iter().map(String::from).collect())
    })
    .flatten()
    .unwrap_or_default()
}

/// Opens `path` in the focused window, the cursor at the start of `line` (from 0).
pub fn open_file(editor: &mut Editor, path: &Path, line: Option<usize>) {
    let id = match editor.open(path, vortex_view::editor::Action::Replace) {
        Ok(id) => id,
        Err(error) => {
            editor.set_error(format!("Failed to open {}: {error}", path.display()));
            return;
        }
    };
    let Some(line) = line else {
        return;
    };
    let view = view_mut!(editor);
    let doc = doc_mut!(editor, &id);
    let text = doc.text().slice(..);
    let line = line.min(text.len_lines().saturating_sub(1));
    let at = text.line_to_char(line);
    doc.set_selection(view.id, vortex_core::Selection::point(at));
    vortex_view::align_view(doc, view, vortex_view::Align::Center);
}
