//! Typed commands that save, delete and watch macros.

use super::*;
use vortex_core::command_line::Args;

/// `:terminal-next-prompt [count]`, `:terminal-prev-prompt [count]` (this fork): the next or
/// previous prompt in a terminal's lines, in its normal mode.
/// `:save-macro [--all] <name>` (this fork): saves the macro of the register typed before (the
/// macro register by default) for the current file's language, or with `--all` for every
/// language.
pub(super) fn save_macro(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let register = cx.editor.selected_register.unwrap_or('@');
    let name = args.join(" ");
    let message = crate::macros::saved::save(cx.editor, &name, args.has_flag("all"), register)?;
    cx.editor.set_status(message);
    Ok(())
}

/// `:delete-macro <name>` (this fork): removes a saved macro, the current language's first.
pub(super) fn delete_macro(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let message = crate::macros::saved::delete(cx.editor, &args.join(" "))?;
    cx.editor.set_status(message);
    Ok(())
}

/// `:macro-watch [count]` (this fork): plays the macro of the register typed before at
/// `macro-speed`, or at the default speed while `macro-speed` is `0`.
pub(super) fn macro_watch(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let count = match args.first() {
        Some(count) => count
            .parse::<usize>()
            .ok()
            .filter(|&count| count > 0)
            .ok_or_else(|| anyhow!("not a count: {count}"))?,
        None => 1,
    };
    let register = cx.editor.selected_register.unwrap_or('@');
    let speed = crate::macros::play::watch_speed(cx.editor);
    // the event loop plays it from its first step, at once
    crate::macros::play::replay_register(cx.editor, register, count, Some(speed));
    Ok(())
}
