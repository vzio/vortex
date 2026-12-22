//! The commands of the debug mode.

use super::*;

pub(super) fn debug_mode(cx: &mut Context) {
    crate::debug::mode::enter(cx.editor);
}

pub(super) fn debug_leave(cx: &mut Context) {
    crate::debug::mode::leave(cx.editor);
}

pub(super) fn debug_view(cx: &mut Context) {
    crate::debug::mode::toggle_view(cx.editor);
}

pub(super) fn debug_play_pause(cx: &mut Context) {
    crate::debug::mode::play_pause(cx.editor, |editor| {
        // the spectated thread, else the one the panel shows, else the first
        let key = crate::debug::playback::spectated(editor).or_else(|| {
            let client = editor.debug.adapters.get_active_client()?;
            let thread = client
                .thread_id
                .or_else(|| editor.debug.threads_of(client.id()).first().map(|t| t.id))?;
            Some(crate::debug::spectator_key(client.id(), thread))
        });
        if let Some(key) = key {
            crate::debug::playback::pause_thread(editor, key);
        }
    });
}

pub(super) fn debug_line_forward(cx: &mut Context) {
    crate::debug::mode::line_forward(cx.editor);
}

pub(super) fn debug_line_back(cx: &mut Context) {
    crate::debug::mode::line_back(cx.editor);
}

pub(super) fn debug_breakpoint_forward(cx: &mut Context) {
    if cx.editor.debug.is_rewinding() || !crate::debug::bar::has_session(cx.editor) {
        crate::debug::mode::breakpoint_forward(cx.editor, |_| {});
    } else {
        dap_continue(cx);
    }
}

pub(super) fn debug_breakpoint_back(cx: &mut Context) {
    crate::debug::mode::breakpoint_back(cx.editor);
}

pub(super) fn debug_breakpoint_kind(cx: &mut Context) {
    if crate::debug::breakpoints::outside_debug_mode(cx.editor) {
        return;
    }
    crate::debug::mode::cycle_breakpoint_kind(cx.editor);
}

pub(super) fn debug_help(cx: &mut Context) {
    cx.callback.push(Box::new(|compositor, _cx| {
        let Some(view) = compositor.find::<ui::EditorView>() else {
            return;
        };
        let Some(mut info) = view
            .keymaps
            .layer_infobox(crate::keymap::Layer::Debug, " Debug mode · any key closes ")
        else {
            return;
        };
        // in its own box, "Debug mode: " goes without saying
        info.text = info.text.replace("Debug mode: ", "");
        info.width = info
            .text
            .lines()
            .filter(|line| !line.starts_with('─'))
            .map(|line| vortex_core::unicode::width::UnicodeWidthStr::width(line) as u16)
            .max()
            .unwrap_or(info.width);
        compositor.push(Box::new(ui::keyhelp::KeyHelp::from_info(info)));
    }));
}
