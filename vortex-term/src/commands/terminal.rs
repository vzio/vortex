//! Terminal commands: toggling and splitting terminals, their prompts and output, rerunning the last command and suspending.

use super::*;

pub(super) fn toggle_terminal(cx: &mut Context) {
    crate::terminal::window::toggle_scratch(cx.editor);
    // the popups belong to the window that was left
    cx.callback
        .push(Box::new(|compositor, _| compositor.close_popups()));
}

pub(super) fn rerun_last_command(cx: &mut Context) {
    crate::terminal::window::rerun(cx.editor);
}

pub(super) fn hsplit_terminal(cx: &mut Context) {
    crate::terminal::window::open_new(cx.editor, tree::Layout::Horizontal);
}

pub(super) fn vsplit_terminal(cx: &mut Context) {
    crate::terminal::window::open_new(cx.editor, tree::Layout::Vertical);
}

pub(super) fn terminal_edit_command(cx: &mut Context) {
    crate::terminal::edit::request(cx.editor);
}

pub(super) fn terminal_next_prompt(cx: &mut Context) {
    crate::terminal::modes::goto_prompt(cx.editor, true, cx.count());
}

pub(super) fn terminal_prev_prompt(cx: &mut Context) {
    crate::terminal::modes::goto_prompt(cx.editor, false, cx.count());
}

pub(super) fn terminal_select_output(cx: &mut Context) {
    crate::terminal::modes::select_output(cx.editor);
}

pub(super) fn suspend(_cx: &mut Context) {
    {
        // SAFETY: These are calls to standard POSIX functions.
        // Unsafe is necessary since we are calling outside of Rust.
        let is_session_leader = unsafe { libc::getpid() == libc::getsid(0) };

        // If vortex is the session leader, there is nothing to suspend to, so skip
        if is_session_leader {
            return;
        }
        _cx.block_try_flush_writes().ok();
        signal_hook::low_level::raise(signal_hook::consts::signal::SIGTSTP).unwrap();
    }
}
