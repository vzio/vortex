//! Typed commands that quit: `:quit`, `:exit`, `:quit-all`, `:cquit` and their forced forms.

use super::*;
use vortex_core::command_line::Args;

pub(super) fn exit(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    if focused_is_modified(cx.editor) {
        write_impl(
            cx,
            args.first(),
            WriteOptions {
                force: false,
                auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
                code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
            },
        )?;
    }
    cx.block_try_flush_writes()?;
    quit(cx, Args::default(), event)
}

pub(super) fn force_exit(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    if focused_is_modified(cx.editor) {
        write_impl(
            cx,
            args.first(),
            WriteOptions {
                force: true,
                auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
                code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
            },
        )?;
    }
    cx.block_try_flush_writes()?;
    quit(cx, Args::default(), event)
}

pub(super) fn quit(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    log::debug!("quitting...");

    if event != PromptEvent::Validate {
        return Ok(());
    }

    // a screen's changes that aren't written (the hex view's bytes) stay
    if let Some(name) = crate::screens::unwritten(cx.editor) {
        bail!("1 unsaved buffer remaining: {:?}", [name]);
    }

    // a buffer a `vx` in a terminal waits on (`git commit`), or a terminal's command line being
    // edited: close it, and go back to the terminal, rather than closing the split or the editor
    let focus = cx.editor.tree.focus;
    if let Some(doc_id) = cx.editor.tree.try_get(focus).map(|view| view.doc) {
        if cx.editor.terminals.is_awaited(doc_id) || cx.editor.terminals.edits.contains_key(&doc_id)
        {
            return buffer_close_by_ids_impl(cx, &[doc_id], false);
        }
    }
    // a past version (this fork) closes, and what it was opened from comes back
    if let Some(doc) = crate::past::focused(cx.editor) {
        crate::past::close(cx.editor, doc);
        return Ok(());
    }

    // the last window (this fork: of either kind) and we have unsaved changes
    if cx.editor.tree.windows().count() == 1 {
        buffers_remaining_impl(cx.editor)?
    }

    cx.block_try_flush_writes()?;
    // the focused window, a screen's too (this fork), with what it covers
    cx.editor.close(focus);

    Ok(())
}

/// Whether what the focused window shows has unsaved changes: the text buffer, or the file of a
/// screen (the hex view's bytes).
pub(super) fn focused_is_modified(editor: &Editor) -> bool {
    if crate::screens::file(editor).is_some() {
        return crate::screens::unwritten(editor).is_some();
    }
    doc!(editor).is_modified()
}

pub(super) fn force_quit(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    // a buffer a `vx` in a terminal waits on (`git commit`), or a terminal's command line being
    // edited: close it, and go back to the terminal, rather than closing the split or the editor
    let focus = cx.editor.tree.focus;
    if let Some(doc_id) = cx.editor.tree.try_get(focus).map(|view| view.doc) {
        if cx.editor.terminals.is_awaited(doc_id) || cx.editor.terminals.edits.contains_key(&doc_id)
        {
            return buffer_close_by_ids_impl(cx, &[doc_id], true);
        }
    }
    if let Some(doc) = crate::past::focused(cx.editor) {
        crate::past::close(cx.editor, doc);
        return Ok(());
    }

    cx.block_try_flush_writes()?;
    cx.editor.close(focus);

    Ok(())
}

/// Results in an error if there are modified buffers remaining and sets editor
/// error, otherwise returns `Ok(())`. If the current document is unmodified,
/// and there are modified documents, switches focus to one of them.
pub(in crate::commands) fn buffers_remaining_impl(editor: &mut Editor) -> anyhow::Result<()> {
    let modified_ids: Vec<_> = editor
        .documents()
        .filter(|doc| doc.is_modified())
        .map(|doc| doc.id())
        .collect();

    // the screens (hex views) with changes that aren't written
    let screens = editor.unwritten_screens();

    if !modified_ids.is_empty() || !screens.is_empty() {
        if let Some(first) = modified_ids.first() {
            let current = doc!(editor);
            // If the current document is unmodified, and there are modified
            // documents, switch focus to the first modified doc (not from a screen's window,
            // which a switch would close).
            if !modified_ids.contains(&current.id()) && !editor.is_screen_view(editor.tree.focus) {
                editor.switch(*first, Action::Replace);
            }
        } else if let Some((screen, _)) = screens.first() {
            editor.show_screen(*screen);
        }

        let modified_names: Vec<_> = modified_ids
            .iter()
            .map(|doc_id| doc!(editor, doc_id).display_name().into_owned())
            .chain(screens.into_iter().map(|(_, name)| name))
            .collect();

        bail!(
            "{} unsaved buffer{} remaining: {:?}",
            modified_names.len(),
            if modified_names.len() == 1 { "" } else { "s" },
            modified_names,
        );
    }
    Ok(())
}

pub(super) fn quit_all_impl(cx: &mut compositor::Context, force: bool) -> anyhow::Result<()> {
    cx.block_try_flush_writes()?;
    if !force {
        buffers_remaining_impl(cx.editor)?;
    }

    // close all windows, the screens' too (this fork)
    loop {
        let Some(window) = cx
            .editor
            .tree
            .windows()
            .next()
            .map(|(window, _)| window.id())
        else {
            break;
        };
        cx.editor.close_window(window);
    }

    Ok(())
}

pub(super) fn quit_all(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    quit_all_impl(cx, false)
}

pub(super) fn force_quit_all(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    quit_all_impl(cx, true)
}

pub(super) fn cquit(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let exit_code = args
        .first()
        .and_then(|code| code.parse::<i32>().ok())
        .unwrap_or(1);

    cx.editor.exit_code = exit_code;
    quit_all_impl(cx, false)
}

pub(super) fn force_cquit(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let exit_code = args
        .first()
        .and_then(|code| code.parse::<i32>().ok())
        .unwrap_or(1);
    cx.editor.exit_code = exit_code;

    quit_all_impl(cx, true)
}
