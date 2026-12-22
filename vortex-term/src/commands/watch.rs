//! The commands of the watch mode.

use super::*;

pub(super) fn watch_look(cx: &mut Context) {
    crate::watch::look(cx.editor);
}

pub(super) fn watch_next_change(cx: &mut Context) {
    if !crate::watch::jump(cx.editor, true) {
        cx.editor.set_error("no watch session");
    }
}

pub(super) fn watch_prev_change(cx: &mut Context) {
    if !crate::watch::jump(cx.editor, false) {
        cx.editor.set_error("no watch session");
    }
}

pub(super) fn watch_changes(cx: &mut Context) {
    cx.callback.push(Box::new(|compositor, cx| {
        crate::watch::open_changes(cx.editor, compositor);
    }));
}

pub(super) fn watch_leave(cx: &mut Context) {
    crate::watch::leave(cx.editor);
}

pub(super) fn watch_accept(cx: &mut Context) {
    crate::watch::accept(cx.editor);
}

pub(super) fn watch_reject(cx: &mut Context) {
    match crate::watch::reject(cx.editor) {
        Ok(crate::watch::Rejection::Done(message)) => cx.editor.set_status(message),
        Ok(crate::watch::Rejection::ConfirmDelete(path)) => {
            let shown = crate::yank_place::shown_path(&path, false);
            // a question that waits for its answer
            cx.editor
                .set_warning(format!("Delete {shown}, created this session? (y/n)"));
            cx.on_next_key(move |cx, event| {
                if event.code != KeyCode::Char('y') || !event.modifiers.is_empty() {
                    cx.editor.set_status(format!("Kept {shown}"));
                    return;
                }
                match crate::watch::delete_created(cx.editor, &path) {
                    Ok(message) => cx.editor.set_status(message),
                    Err(err) => cx.editor.set_error(err.to_string()),
                }
            });
        }
        Err(err) => cx.editor.set_error(err.to_string()),
    }
}

pub(super) fn watch_yank(cx: &mut Context) {
    crate::watch::yank(cx.editor);
}
