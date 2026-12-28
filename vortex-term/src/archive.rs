//! The Archive: the history of the repository, which plays from its first commit to HEAD, and is
//! then walked through, a commit at a time. The commit graph on the left, the map of the
//! repository at the commit on the right (see docs/guide/codex/archive.md).
//!
//! - `screen`: the screen's state, how it follows what is read, and its drawing; `keys`, what
//!   the keys do; `kind`, what the windows and the editor ask of it.
//! - `graph`: the pane of the commit graph. `map`: the files at a commit, and the lights on
//!   the ones it changed.
//! - `motion`: the map's camera, which glides. `play`: the pace of the play.
//! - [`session`]: what was read, kept in memory for the session. `load`: the reading, in the
//!   background.
//!
//! What a history is, and how the files at a commit are found, is `vortex_codex::archive`; the
//! rows and lines of the graph are `vortex_codex_layout::commits`. The working tree is never
//! touched.
//!
//! Opening: `:archive`, or `a` in Codex, at the place of its cursor.

mod graph;
mod keys;
mod kind;
mod load;
mod map;
mod motion;
mod play;
mod screen;
pub mod session;

use std::path::{Path, PathBuf};

use vortex_view::screen::{Closed, Placement, Screen};
use vortex_view::{Editor, ViewId};

pub use kind::{ArchiveUi, KIND};
pub use screen::Archive;

/// `:archive`: the Archive of the repository of the current buffer, or of the current directory.
pub fn open(editor: &mut Editor) {
    // (of a page, the Markdown it is of)
    let text = editor.tree.try_get(editor.tree.focus).map(|view| view.doc);
    let doc = text.or_else(|| editor.focused_screen()?.source);
    let buffer = doc
        .and_then(|doc| editor.document(doc))
        .and_then(|doc| doc.path().map(Path::to_path_buf));
    let root = crate::codex::root_of(buffer.as_deref());
    open_at(editor, root, PathBuf::new());
}

/// The Archive of the repository at `root` over the focused window, its map at `place` (relative
/// to the root; empty for all of it).
pub fn open_at(editor: &mut Editor, root: PathBuf, place: PathBuf) {
    let lease = session::acquire(editor, &root);
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let name = format!("archive {name}");
    let source = editor
        .tree
        .try_get(editor.tree.focus)
        .map(|view| view.doc)
        .filter(|_| !editor.is_screen_view(editor.tree.focus));
    let archive = Archive::new(root, lease, place);
    let id = editor.add_screen(
        Screen::new(KIND, name)
            .with_state(archive)
            .with_source(source),
    );
    editor.open_screen(id, Placement::Cover);
}

/// `V`: leaves the Archive in the window `view`, and the Codex it was opened from. `ga` in the
/// text comes back to the Archive.
fn close_all(editor: &mut Editor, view: ViewId) {
    let Closed::Uncovered(under, mut screen) = editor.close_screen_window(view) else {
        return;
    };
    crate::codex::close(editor, under);
    if let Some(archive) = screen.state_mut::<Archive>() {
        archive.lighten();
    }
    let shown = editor.tree.focus;
    if editor.tree.try_get(shown).is_some() {
        editor.record_closed_screen(shown, screen);
    }
}
