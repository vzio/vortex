//! Window commands: rotating, jumping, swapping, transposing, splitting and closing views.

use super::*;

pub(super) fn rotate_view(cx: &mut Context) {
    cx.editor.focus_next()
}

pub(super) fn rotate_view_reverse(cx: &mut Context) {
    cx.editor.focus_prev()
}

pub(super) fn jump_view_right(cx: &mut Context) {
    cx.editor.focus_direction(tree::Direction::Right)
}

pub(super) fn jump_view_left(cx: &mut Context) {
    cx.editor.focus_direction(tree::Direction::Left)
}

pub(super) fn jump_view_up(cx: &mut Context) {
    cx.editor.focus_direction(tree::Direction::Up)
}

pub(super) fn jump_view_down(cx: &mut Context) {
    cx.editor.focus_direction(tree::Direction::Down)
}

pub(super) fn swap_view_right(cx: &mut Context) {
    cx.editor.swap_split_in_direction(tree::Direction::Right)
}

pub(super) fn swap_view_left(cx: &mut Context) {
    cx.editor.swap_split_in_direction(tree::Direction::Left)
}

pub(super) fn swap_view_up(cx: &mut Context) {
    cx.editor.swap_split_in_direction(tree::Direction::Up)
}

pub(super) fn swap_view_down(cx: &mut Context) {
    cx.editor.swap_split_in_direction(tree::Direction::Down)
}

pub(super) fn transpose_view(cx: &mut Context) {
    cx.editor.transpose_view()
}

/// Open a new split in the given direction specified by the action.
///
/// Maintain the current view (both the cursor's position and view in document).
pub(super) fn split(editor: &mut Editor, action: Action) {
    let (view, doc) = current!(editor);
    let id = doc.id();
    let selection = doc.selection(view.id).clone();
    let offset = doc.view_offset(view.id);

    editor.switch(id, action);

    // match the selection in the previous view
    let (view, doc) = current!(editor);
    doc.set_selection(view.id, selection);
    // match the view scroll offset (switch doesn't handle this fully
    // since the selection is only matched after the split)
    doc.set_view_offset(view.id, offset);
}

pub(super) fn hsplit(cx: &mut Context) {
    if !crate::screens::split(cx.editor, tree::Layout::Horizontal) {
        split(cx.editor, Action::HorizontalSplit);
    }
}

pub(super) fn hsplit_new(cx: &mut Context) {
    cx.editor.new_file(Action::HorizontalSplit);
}

pub(super) fn vsplit(cx: &mut Context) {
    if !crate::screens::split(cx.editor, tree::Layout::Vertical) {
        split(cx.editor, Action::VerticalSplit);
    }
}

pub(super) fn vsplit_new(cx: &mut Context) {
    cx.editor.new_file(Action::VerticalSplit);
}

pub(super) fn wclose(cx: &mut Context) {
    // the last window (this fork: of either kind)
    if cx.editor.tree.windows().count() == 1 {
        if let Err(err) = typed::buffers_remaining_impl(cx.editor) {
            cx.editor.set_error(err.to_string());
            return;
        }
    }
    // close the focused window, a screen's too (this fork), with what it covers
    let focus = cx.editor.tree.focus;
    cx.editor.close(focus);
}

pub(super) fn wonly(cx: &mut Context) {
    // every other window, of either kind (this fork)
    let windows = cx
        .editor
        .tree
        .windows()
        .map(|(window, focus)| (window.id(), focus))
        .collect::<Vec<_>>();
    for (id, focus) in windows {
        if !focus && cx.editor.tree.contains(id) {
            cx.editor.close(id);
        }
    }
}
