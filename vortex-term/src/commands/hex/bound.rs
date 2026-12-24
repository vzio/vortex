//! The commands of the hex view, which `[keys.hex]` binds to keys. With a count they go further:
//! as many bytes, rows, words, pages, matches or steps. Without a hex screen in focus they do
//! nothing.

use vortex_view::hex::{Column, Layout};

use super::{search, state, Context, Target};
use crate::ui;

/// Moves the cursor of the focused hex view: `to` has its window and the count.
fn moving(cx: &mut Context, to: impl FnOnce(&mut Target, u64)) {
    let count = cx.count() as u64;
    if let Some(mut target) = Target::of(cx.editor) {
        to(&mut target, count);
    }
}

pub fn hex_prev_byte(cx: &mut Context) {
    moving(cx, |target, count| {
        target.move_to(target.cursor().offset.saturating_sub(count))
    });
}

pub fn hex_next_byte(cx: &mut Context) {
    moving(cx, |target, count| {
        target.move_to(target.cursor().offset.saturating_add(count))
    });
}

pub fn hex_next_row(cx: &mut Context) {
    moving(cx, |target, count| target.move_rows(count as i64));
}

pub fn hex_prev_row(cx: &mut Context) {
    moving(cx, |target, count| target.move_rows(-(count as i64)));
}

// a word is 4 bytes, from a multiple of 4

pub fn hex_next_word(cx: &mut Context) {
    moving(cx, |target, count| {
        target.move_to(
            (target.cursor().offset / 4)
                .saturating_add(count)
                .saturating_mul(4),
        )
    });
}

pub fn hex_prev_word(cx: &mut Context) {
    moving(cx, |target, count| {
        let word = target.cursor().offset.div_ceil(4);
        target.move_to(word.saturating_sub(count) * 4)
    });
}

pub fn hex_half_page_down(cx: &mut Context) {
    moving(cx, |target, count| {
        target.page(((target.height / 2).max(1) * count) as i64)
    });
}

pub fn hex_half_page_up(cx: &mut Context) {
    moving(cx, |target, count| {
        target.page(-(((target.height / 2).max(1) * count) as i64))
    });
}

pub fn hex_page_down(cx: &mut Context) {
    moving(cx, |target, count| {
        target.page((target.height * count) as i64)
    });
}

pub fn hex_page_up(cx: &mut Context) {
    moving(cx, |target, count| {
        target.page(-((target.height * count) as i64))
    });
}

/// The first byte of the row the cursor is in.
fn row_start(target: &Target) -> u64 {
    target.cursor().offset / target.per_row() * target.per_row()
}

pub fn hex_row_start(cx: &mut Context) {
    moving(cx, |target, _| target.move_to(row_start(target)));
}

pub fn hex_row_end(cx: &mut Context) {
    moving(cx, |target, _| {
        target.move_to(row_start(target) + target.per_row() - 1)
    });
}

pub fn hex_first_byte(cx: &mut Context) {
    to_an_end(cx, 0);
}

pub fn hex_last_byte(cx: &mut Context) {
    to_an_end(cx, u64::MAX);
}

fn to_an_end(cx: &mut Context, offset: u64) {
    if super::focused_memory(cx.editor) {
        cx.editor.set_status("memory has no first or last byte");
        return;
    }
    moving(cx, |target, _| target.move_to(offset));
}

/// With a count, to that offset: `420G`.
pub fn hex_goto_offset(cx: &mut Context) {
    match cx.count {
        Some(offset) => {
            if let Err(err) = super::goto(cx.editor, &offset.to_string()) {
                cx.editor.set_error(err.to_string());
            }
        }
        None if super::focused(cx.editor) => super::goto_prompt(cx),
        None => {}
    }
}

pub fn hex_switch_column(cx: &mut Context) {
    moving(cx, |target, _| {
        let cursor = target.hex.cursor_mut(target.view);
        cursor.column = match cursor.column {
            Column::Bytes => Column::Ascii,
            Column::Ascii => Column::Bytes,
        };
    });
}

pub fn hex_switch_bits(cx: &mut Context) {
    moving(cx, |target, _| {
        let cursor = target.hex.cursor_mut(target.view);
        cursor.layout = match cursor.layout {
            Layout::Hex => Layout::Bin,
            Layout::Bin => Layout::Hex,
        };
    });
    // the rows change width
    moving(cx, |target, _| target.scroll_to_cursor());
}

pub fn hex_search(cx: &mut Context) {
    if super::focused(cx.editor) {
        search::prompt(cx);
    }
}

pub fn hex_next_match(cx: &mut Context) {
    search::go(cx.editor, true, cx.count());
}

pub fn hex_prev_match(cx: &mut Context) {
    search::go(cx.editor, false, cx.count());
}

pub fn hex_select(cx: &mut Context) {
    moving(cx, |target, _| {
        let cursor = target.hex.cursor_mut(target.view);
        cursor.anchor = match cursor.anchor {
            Some(_) => None,
            None => Some(cursor.offset),
        };
    });
}

pub fn hex_collapse_selection(cx: &mut Context) {
    moving(cx, |target, _| {
        target.hex.cursor_mut(target.view).anchor = None
    });
}

pub fn hex_yank(cx: &mut Context) {
    super::yank(cx);
}

pub fn hex_overwrite(cx: &mut Context) {
    if super::focused_memory(cx.editor) {
        if let Some(why) = crate::debug::memory::not_editable(cx.editor) {
            cx.editor.set_status(why);
            return;
        }
    }
    let Some(target) = Target::of(cx.editor) else {
        return;
    };
    if target.hex.is_empty() {
        cx.editor
            .set_status("the file is empty: no byte to overwrite");
        return;
    }
    let cursor = target.hex.cursor_mut(target.view);
    cursor.overwrite = true;
    cursor.anchor = None;
    cursor.digit = 0;
}

pub fn hex_undo(cx: &mut Context) {
    for _ in 0..cx.count() {
        if !super::undo(cx, true) {
            break;
        }
    }
}

pub fn hex_redo(cx: &mut Context) {
    for _ in 0..cx.count() {
        if !super::undo(cx, false) {
            break;
        }
    }
}

/// `Esc` ends one thing at a time: a count, the search under way, the selection, debug mode's
/// overwriting, then the view.
pub fn hex_close(cx: &mut Context) {
    if cx.count.is_some() {
        return;
    }
    let Some(state) = state(cx.editor) else {
        return;
    };
    if state.searching.take().is_some() {
        return;
    }
    let Some(target) = Target::of(cx.editor) else {
        return;
    };
    match target.cursor().anchor {
        Some(_) => target.hex.cursor_mut(target.view).anchor = None,
        // (the view's keys come before debug mode's, whose `Esc` ends it too)
        None if crate::debug::overwrite::is_on(cx.editor) => {
            crate::debug::overwrite::off(cx.editor)
        }
        None => super::close(cx),
    }
}

pub fn hex_help(cx: &mut Context) {
    if !super::focused(cx.editor) {
        return;
    }
    cx.callback.push(Box::new(|compositor, _cx| {
        let info = compositor.find::<ui::EditorView>().and_then(|view| {
            let layer = crate::keymap::Layer::Hex;
            // in its own box, "Hex view: " goes without saying
            view.keymaps
                .layer_help(layer, " Hex view · any key closes ", "Hex view: ")
        });
        if let Some(info) = info {
            compositor.push(Box::new(ui::keyhelp::KeyHelp::from_info(info)));
        }
    }));
}
