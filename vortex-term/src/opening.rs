//! Opening a large file: it is read in the background, and the keys go on working in the window
//! until it is there. A small one opens at once, so what is typed right after goes to it.

use std::path::{Path, PathBuf};

use vortex_core::unicode::width::UnicodeWidthStr;
use vortex_core::{pos_at_coords, Position, Range};
use vortex_view::document::DocumentOpenError;
use vortex_view::editor::Action;
use vortex_view::{align_view, current, Align, DocumentId, Editor, ViewId};

use crate::events::AfterWindows;
use crate::job;

/// The size in bytes up to which a file is read at once: about a frame, from a disk that has it in
/// memory.
const READ_AT_ONCE: u64 = 4 * 1024 * 1024;

/// The files being read now.
#[derive(Default)]
struct Reading(Vec<PathBuf>);

/// Whether opening `path` reads it in the background.
pub fn is_large(editor: &Editor, path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|file| file.is_file() && file.len() > READ_AT_ONCE)
        && editor.document_id_by_path(path).is_none()
        // the hex view reads only what it shows
        && !vortex_view::hex::file_is_binary(path)
}

/// Opens the file at `path` as [`Editor::open`] does, then runs `then` on it, in the window it is
/// in. `None` when it is large: it opens once it is read, in the window that has the focus now. If
/// that shows something else by then, or another has the focus, the file is only loaded.
pub fn open(
    editor: &mut Editor,
    path: &Path,
    action: Action,
    then: impl FnOnce(&mut Editor, DocumentId) + Send + 'static,
) -> Result<Option<DocumentId>, DocumentOpenError> {
    let path = vortex_stdx::path::canonicalize(path);
    if !is_large(editor, &path) {
        let id = editor.open(&path, action)?;
        then(editor, id);
        return Ok(Some(id));
    }
    let reading = editor.extensions.get_or_default::<Reading>();
    if reading.0.contains(&path) {
        return Ok(None);
    }
    reading.0.push(path.clone());
    let place = focus(editor);
    let opener = editor.opener(path.clone());
    tokio::task::spawn_blocking(move || {
        let read = opener.read();
        job::dispatch_blocking(move |editor, _| {
            if let Some(reading) = editor.extensions.get_mut::<Reading>() {
                reading.0.retain(|other| *other != path);
            }
            match read {
                Ok(read) if focus(editor) == place => {
                    let id = editor.open_read(read, action);
                    then(editor, id);
                }
                Ok(read) => {
                    editor.open_read(read, Action::Load);
                }
                Err(err) => {
                    editor.set_error(format!("unable to open \"{}\": {err}", path.display()))
                }
            }
            vortex_event::request_redraw();
        });
    });
    Ok(None)
}

/// Opens the file at `path` in the focused window, with a cursor at each of `positions`.
pub fn open_at(
    editor: &mut Editor,
    path: &Path,
    positions: Vec<Position>,
) -> Result<Option<DocumentId>, DocumentOpenError> {
    open(editor, path, Action::Replace, move |editor, _| {
        let (view, doc) = current!(editor);
        let text = doc.text().slice(..);
        let ranges = positions.into_iter();
        let ranges = ranges.map(|at| Range::point(pos_at_coords(text, at, true)));
        let selection = ranges.collect();
        doc.set_selection(view.id, selection);
        align_view(doc, view, Align::Center);
    })
}

/// The focused window and what it shows.
fn focus(editor: &Editor) -> (ViewId, Option<DocumentId>) {
    let view = editor.tree.focus;
    (view, editor.tree.try_get(view).map(|view| view.doc))
}

/// Whether a file is being read.
pub fn any(editor: &Editor) -> bool {
    let reading = editor.extensions.get::<Reading>();
    reading.is_some_and(|reading| !reading.0.is_empty())
}

/// The names of the files being read, in the corner above the statusline.
pub fn after_windows(event: &mut AfterWindows) {
    let Some(reading) = event.editor.extensions.get::<Reading>() else {
        return;
    };
    let names: Vec<_> = reading
        .0
        .iter()
        .filter_map(|path| path.file_name())
        .collect();
    let names: Vec<_> = names.iter().map(|name| name.to_string_lossy()).collect();
    let text = format!(" Reading {} … ", names.join(", "));
    let area = event.area;
    let width = (text.width() as u16).min(area.width);
    if area.height < 2 {
        return;
    }
    let style = event.editor.theme.get("ui.popup.info");
    let (x, y) = (area.right() - width, area.bottom() - 2);
    event
        .surface
        .set_stringn(x, y, &text, width as usize, style);
}
