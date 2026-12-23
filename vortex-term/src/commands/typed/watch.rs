//! Typed commands of the watch view and the debug mode.

use super::*;
use vortex_core::command_line::Args;

pub(super) fn watch(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::watch::toggle(cx.editor)
}

pub(super) fn debug_mode(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::debug::mode::toggle(cx.editor);
    Ok(())
}

pub(super) fn watch_stop(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    match crate::watch::stop(cx.editor) {
        Some(count) => cx.editor.set_status(crate::watch::ended_message(count)),
        None => bail!("no watch session to stop"),
    }
    Ok(())
}

pub(super) fn watch_clear(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    if cx.editor.watch.session.is_none() {
        bail!("no watch session");
    }
    let watching = cx.editor.watch.live().is_some();
    crate::watch::clear(cx.editor);
    cx.editor.set_status(if watching {
        "Watch ended and its changes forgotten"
    } else {
        "Watch session forgotten"
    });
    Ok(())
}

pub(super) fn watch_changes(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    cx.jobs.callback(async move {
        let call = move |editor: &mut Editor, compositor: &mut Compositor| {
            crate::watch::open_changes(editor, compositor);
        };
        Ok(Callback::EditorCompositor(Box::new(call)))
    });
    Ok(())
}
