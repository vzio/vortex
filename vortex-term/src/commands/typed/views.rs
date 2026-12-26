//! Typed commands that open a view or a screen: the tutor, the dashboard, markdown, git history
//! and the worktrees.

use super::*;
use vortex_core::command_line::Args;

pub(super) fn tutor(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let path = vortex_loader::runtime_file(Path::new("tutor"));
    cx.editor.open(&path, Action::Replace)?;
    // Unset path to prevent accidentally saving to the original tutor file.
    doc_mut!(cx.editor).set_path(None);
    Ok(())
}

/// `:dashboard`: the dashboard over the focused view.
pub(super) fn dashboard(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let callback = async move {
        let call: job::Callback = job::Callback::EditorCompositor(Box::new(
            move |editor: &mut Editor, compositor: &mut Compositor| {
                crate::dashboard::open(compositor, editor, false);
            },
        ));
        Ok(call)
    };
    cx.jobs.callback(callback);
    Ok(())
}

/// `:markdown-view`: the Markdown render mode of the buffer, or back to its source.
pub(super) fn markdown_view(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let callback = async move {
        let call: job::Callback = job::Callback::EditorCompositor(Box::new(
            move |editor: &mut Editor, compositor: &mut Compositor| {
                let _ = compositor;
                crate::markdown_view::toggle(editor);
            },
        ));
        Ok(call)
    };
    cx.jobs.callback(callback);
    Ok(())
}

/// `:vortex`: only the dashboard's vortex, without its blocks.
pub(super) fn vortex(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let callback = async move {
        let call: job::Callback = job::Callback::EditorCompositor(Box::new(
            move |editor: &mut Editor, compositor: &mut Compositor| {
                crate::dashboard::open(compositor, editor, true);
            },
        ));
        Ok(call)
    };
    cx.jobs.callback(callback);
    Ok(())
}

/// `:git-log`: the commit log, as `Space l`, or with a name the log of it.
pub(super) fn git_log(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    if let Some(name) = args.first() {
        super::git_log::rev::open(cx, name.to_string());
        return Ok(());
    }
    cx.jobs.callback(async move {
        let call = move |editor: &mut Editor, compositor: &mut Compositor| {
            if let Some(picker) = super::git_log::commit_picker(editor) {
                compositor.push(Box::new(overlaid(picker)));
            }
        };
        Ok(Callback::EditorCompositor(Box::new(call)))
    });
    Ok(())
}

/// `:line-history`: the commits that changed the selected lines, or the file when they are all of
/// it, as `Space L`.
pub(super) fn line_history(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    open_history(cx, event, None)
}

/// `:file-history`: the commits that changed the file.
pub(super) fn file_history(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    open_history(cx, event, Some(super::line_history::Mode::File))
}

fn open_history(
    cx: &mut compositor::Context,
    event: PromptEvent,
    mode: Option<super::line_history::Mode>,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    if let Some(place) = crate::screens::place(cx.editor) {
        super::line_history::open_place(cx.editor, cx.jobs, place);
        return Ok(());
    }
    cx.jobs.callback(async move {
        let call = move |editor: &mut Editor, compositor: &mut Compositor| {
            if let Some(picker) = super::line_history::open_in(editor, mode) {
                compositor.push(Box::new(overlaid(picker)));
            }
        };
        Ok(Callback::EditorCompositor(Box::new(call)))
    });
    Ok(())
}

/// `:worktrees`: the picker of the repository's worktrees.
pub(super) fn worktrees(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    cx.jobs.callback(async move {
        let call = move |editor: &mut Editor, compositor: &mut Compositor| {
            if let Some(picker) = super::worktrees::worktree_picker(editor) {
                compositor.push(Box::new(overlaid(picker)));
            }
        };
        Ok(Callback::EditorCompositor(Box::new(call)))
    });
    Ok(())
}

pub(super) fn codex_browse(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::browse(cx.editor, args.first())
}

pub(super) fn flow(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event == PromptEvent::Validate {
        crate::flow::open(cx.editor, args.join(" ").trim().trim_matches('"'));
    }
    Ok(())
}

pub(super) fn archive(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event == PromptEvent::Validate {
        crate::archive::open(cx.editor);
    }
    Ok(())
}

pub(super) fn codex(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let target = match args.first() {
        Some(path) => crate::codex::Target::Path(path.into()),
        None => crate::codex::Target::Repo,
    };
    crate::codex::open(cx.editor, target)
}
