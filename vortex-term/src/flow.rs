//! ROUGH: the Flow. A function read by what it does: what it decides, what it calls, what it
//! writes, where it leaves. Calls unfold where they stand; a condition can be assumed; and beside
//! it is what must hold for the program to arrive at the step of the cursor.
//!
//! - `steps`: the steps of a function, off the syntax tree. `ask`: where calls lead and who
//!   calls, from the language server; the text of a message, found in the files.
//! - `screen`: the screen. `run`: what ran, from a debugger's log points.

mod ask;
mod kind;
mod run;
mod screen;
mod steps;

use std::path::PathBuf;

use vortex_view::screen::{Placement, Screen};
use vortex_view::Editor;

pub use kind::{FlowUi, KIND};
use screen::Flow;

/// The flow of the function at `line` of `path`, over the focused window.
pub fn open_at(editor: &mut Editor, path: PathBuf, line: usize) {
    let root = crate::codex::root_of(Some(&path));
    let flow = Flow::of(editor, root, path, line);
    show(editor, flow);
}

/// `:flow`: of the function at the cursor. `:flow TEXT`: from a message the program printed.
pub fn open(editor: &mut Editor, message: &str) {
    let place = editor.tree.try_get(editor.tree.focus).and_then(|view| {
        let doc = editor.document(view.doc)?;
        let text = doc.text().slice(..);
        let line = text.char_to_line(doc.selection(view.id).primary().cursor(text));
        Some((doc.path()?.to_path_buf(), line))
    });
    if !message.is_empty() {
        let root = crate::codex::root_of(place.as_ref().map(|(path, _)| path.as_path()));
        let flow = Flow::from_message(editor, root, message);
        return show(editor, flow);
    }
    match place {
        Some((path, line)) => open_at(editor, path, line),
        None => editor.set_error("No function here"),
    }
}

fn show(editor: &mut Editor, flow: Flow) {
    let source = editor
        .tree
        .try_get(editor.tree.focus)
        .map(|view| view.doc)
        .filter(|_| !editor.is_screen_view(editor.tree.focus));
    let id = editor.add_screen(Screen::new(KIND, "flow".to_string()).with_state(flow).with_source(source));
    editor.open_screen(id, Placement::Cover);
}
