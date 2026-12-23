//! The [glides](crate::ui::glide) of the text windows.
//!
//! A window that glides is drawn as a window that is scrolled there: its view offset is the one
//! of the moment while the text windows are drawn ([`before_windows`]), and its own again after
//! ([`after_windows`]). So everything in it moves together, whatever draws it, and other windows,
//! also of the same buffer, stay where they are.

use vortex_core::{
    char_idx_at_visual_offset, visual_offset_from_anchor, Selection, VisualOffsetError,
};
use vortex_view::{
    input::{MouseEvent, MouseEventKind},
    view::ViewPosition,
    Document, DocumentId, Editor, View, ViewId,
};

use crate::ui::glide::{is_on, Glide};

/// The windows whose drawing catches up, in the editor's extensions.
#[derive(Default)]
struct Gliding(Vec<(ViewId, DocumentId, Glide<ViewPosition>)>);

/// Where the focused text window is, before a scroll that glides; `None` when scrolls don't.
pub(crate) fn start(editor: &Editor) -> Option<ViewPosition> {
    let (view, doc) = current_ref!(editor);
    is_on(editor).then(|| doc.view_offset(view.id))
}

/// The focused text window was scrolled, from `from`: its drawing catches up.
pub(crate) fn scrolled(editor: &mut Editor, from: ViewPosition) {
    let scrolloff = editor.config().scrolloff;
    let (view, doc) = current!(editor);
    let (view_id, doc_id) = (view.id, view.doc);
    // where the window is once the key is handled: the cursor may move it, at the end of the text
    view.ensure_cursor_in_view(doc, scrolloff);
    let rest = doc.view_offset(view_id);
    if rest == from {
        return;
    }
    let page = view.inner_height();
    let rows = rows_between(view, doc, from, rest, page);
    let gliding = &mut editor.extensions.get_or_default::<Gliding>().0;
    let index = gliding
        .iter()
        .position(|&(view, doc, _)| (view, doc) == (view_id, doc_id))
        .unwrap_or_else(|| {
            gliding.push((view_id, doc_id, Glide::default()));
            gliding.len() - 1
        });
    gliding[index].2.scrolled(from, rest, rows, page);
}

/// The screen rows from `from` to `to`, at most `page` (the drawing starts no farther away).
fn rows_between(
    view: &View,
    doc: &Document,
    from: ViewPosition,
    to: ViewPosition,
    page: usize,
) -> isize {
    if to.anchor < from.anchor {
        return -rows_between(view, doc, to, from, page);
    }
    let text_fmt = doc.text_format(view.inner_width(doc), None);
    let rows = match visual_offset_from_anchor(
        doc.text().slice(..),
        from.anchor,
        to.anchor,
        &text_fmt,
        &view.text_annotations(doc, None),
        from.vertical_offset + page,
    ) {
        Ok((position, _)) => position.row as isize,
        Err(VisualOffsetError::PosAfterMaxRow) => return page as isize,
        Err(VisualOffsetError::PosBeforeAnchorRow) => 0,
    };
    rows + to.vertical_offset as isize - from.vertical_offset as isize
}

/// The position `rows` screen rows above `position` (below it, when negative).
fn rows_before(view: &View, doc: &Document, position: ViewPosition, rows: isize) -> ViewPosition {
    let (anchor, vertical_offset) = char_idx_at_visual_offset(
        doc.text().slice(..),
        position.anchor,
        position.vertical_offset as isize - rows,
        0,
        &doc.text_format(view.inner_width(doc), None),
        &view.text_annotations(doc, None),
    );
    ViewPosition {
        anchor,
        vertical_offset,
        ..position
    }
}

/// Puts the windows that glide where they are drawn at the moment. Returns where they are, for
/// [`after_windows`].
pub(super) fn before_windows(editor: &mut Editor) -> Vec<(ViewId, DocumentId, ViewPosition)> {
    let gliding = match editor.extensions.get_mut::<Gliding>() {
        Some(gliding) if !gliding.0.is_empty() => std::mem::take(&mut gliding.0),
        _ => return Vec::new(),
    };
    let on = is_on(editor);
    let mut moved = Vec::new();
    let mut still_gliding = Vec::new();
    for (view_id, doc_id, mut glide) in gliding {
        let Some(view) = editor.tree.try_get(view_id).filter(|_| on) else {
            continue;
        };
        let Some(doc) = editor.documents.get_mut(&doc_id) else {
            continue;
        };
        if view.doc != doc_id {
            continue;
        }
        let rest = doc.view_offset(view_id);
        if let Some(shown) = glide.frame(rest, |rows| rows_before(view, doc, rest, rows)) {
            doc.set_view_offset(view_id, shown);
            moved.push((view_id, doc_id, rest));
            still_gliding.push((view_id, doc_id, glide));
        }
    }
    editor.extensions.get_or_default::<Gliding>().0 = still_gliding;
    moved
}

/// Puts the windows back where they are.
pub(super) fn after_windows(editor: &mut Editor, moved: Vec<(ViewId, DocumentId, ViewPosition)>) {
    for (view, doc, rest) in moved {
        if let Some(doc) = editor.documents.get_mut(&doc) {
            doc.set_view_offset(view, rest);
        }
    }
}

/// A window held where it is drawn, for the mouse.
pub(super) struct Held {
    view: ViewId,
    doc: DocumentId,
    shown: ViewPosition,
    rest: ViewPosition,
    selection: Selection,
}

/// Puts the window under the mouse, if it glides, where it is drawn, for as long as a press, a
/// drag or a release is handled: it is about the text that is seen there.
pub(super) fn hold(editor: &mut Editor, mouse: &MouseEvent) -> Option<Held> {
    use MouseEventKind::{Down, Drag, Up};
    if !matches!(mouse.kind, Down(_) | Drag(_) | Up(_)) {
        return None;
    }
    let (view, doc, shown) = shown_under(editor, mouse)?;
    let document = doc_mut!(editor, &doc);
    let held = Held {
        view,
        doc,
        shown,
        rest: document.view_offset(view),
        selection: document.selection(view).clone(),
    };
    document.set_view_offset(view, shown);
    Some(held)
}

/// The window stays where it was held if the mouse moved its selection, and glides on otherwise.
pub(super) fn release(editor: &mut Editor, held: Held) {
    if editor.tree.try_get(held.view).is_none() {
        return;
    }
    if let Some(doc) = editor.documents.get_mut(&held.doc) {
        if doc.view_offset(held.view) == held.shown && *doc.selection(held.view) == held.selection {
            doc.set_view_offset(held.view, held.rest);
        }
    }
}

/// The window under the mouse, if it glides, and where it is drawn.
fn shown_under(editor: &Editor, mouse: &MouseEvent) -> Option<(ViewId, DocumentId, ViewPosition)> {
    let gliding = editor.extensions.get::<Gliding>()?;
    gliding.0.iter().find_map(|(view_id, doc_id, glide)| {
        let view = editor.tree.try_get(*view_id)?;
        let area = view.area.clip_bottom(1);
        let inside = (area.left()..area.right()).contains(&mouse.column)
            && (area.top()..area.bottom()).contains(&mouse.row);
        let doc = editor.document(*doc_id)?;
        if !inside || view.doc != *doc_id {
            return None;
        }
        let shown = glide.shown(doc.view_offset(*view_id))?;
        Some((*view_id, *doc_id, shown))
    })
}
