//! Typed commands of the folio.

use super::*;
use vortex_core::command_line::Args;

pub(super) fn folio(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::folio::show(cx.editor, false);
    Ok(())
}

pub(super) fn folio_add(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let path = (!args.is_empty()).then(|| args.join(" "));
    crate::codex::folio::command_add(cx.editor, path.as_deref())
}

pub(super) fn folio_both(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::folio::command_both(cx.editor)
}

pub(super) fn folio_story(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::folio::command_story(cx.editor, args.first().unwrap_or_default())
}

pub(super) fn folio_remove(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let path = (!args.is_empty()).then(|| args.join(" "));
    crate::codex::folio::remove(cx.editor, path.as_deref())
}

pub(super) fn folio_clear(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::folio::clear(cx.editor);
    Ok(())
}

pub(super) fn folio_restore(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::folio::restore(cx.editor)
}

pub(super) fn folio_save(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::folios::commands::save(cx.editor, &args.join(" "), false)
}

pub(super) fn force_folio_save(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::folios::commands::save(cx.editor, &args.join(" "), true)
}

pub(super) fn folio_new(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::folios::commands::new(cx.editor, &args.join(" "))
}

pub(super) fn folio_open(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    if !args.is_empty() {
        return crate::folios::commands::open(cx.editor, &args.join(" "));
    }
    cx.jobs.callback(async move {
        let call = move |editor: &mut Editor, compositor: &mut Compositor| {
            match crate::folios::show::picker(editor) {
                Some(picker) => compositor.push(Box::new(overlaid(picker))),
                None => editor.set_error("No Folio documents in this repository yet"),
            }
        };
        Ok(Callback::EditorCompositor(Box::new(call)))
    });
    Ok(())
}

pub(super) fn folio_load(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::folios::commands::load(cx.editor)
}

pub(super) fn folio_run(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    if let Some(ask) = crate::folios::runs::run_focused(cx.editor) {
        cx.jobs.callback(async move {
            let call = move |_editor: &mut Editor, compositor: &mut Compositor| {
                compositor.push(Box::new(crate::folios::runs::question(ask)));
            };
            Ok(Callback::EditorCompositor(Box::new(call)))
        });
    }
    Ok(())
}

pub(super) fn folio_run_stop(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::folios::runs::stop(cx.editor)
}

pub(super) fn folio_unbind(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::folio::unbind(cx.editor)
}

pub(super) fn folio_repin(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    if let Some(done) = crate::folios::repin::repin(cx.editor)? {
        cx.editor.set_status(done);
    }
    Ok(())
}

fn folio_export_impl(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
    force: bool,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let path = (!args.is_empty()).then(|| args.join(" "));
    let done = crate::folios::commands::export(cx.editor, path.as_deref(), force)?;
    cx.editor.set_status(done);
    Ok(())
}

pub(super) fn folio_export(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    folio_export_impl(cx, args, event, false)
}

pub(super) fn force_folio_export(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    folio_export_impl(cx, args, event, true)
}
