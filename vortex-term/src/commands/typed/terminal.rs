//! Typed commands that run a shell or open a terminal: shell commands, pipes and the terminal
//! prompts.

use super::*;
use vortex_core::command_line::Args;

pub(super) fn append_output(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    shell(cx, &args.join(" "), &ShellBehavior::Append);
    Ok(())
}

pub(super) fn insert_output(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    shell(cx, &args.join(" "), &ShellBehavior::Insert);
    Ok(())
}

pub(super) fn pipe_to(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    pipe_impl(cx, args, event, &ShellBehavior::Ignore)
}

pub(super) fn pipe(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    pipe_impl(cx, args, event, &ShellBehavior::Replace)
}

fn pipe_impl(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
    behavior: &ShellBehavior,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    shell(cx, &args.join(" "), behavior);
    Ok(())
}

/// `:terminal`, `:vterminal`: a new terminal in a horizontal or vertical split.
pub(super) fn new_terminal(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::terminal::window::open_new(cx.editor, vortex_view::tree::Layout::Horizontal);
    Ok(())
}

pub(super) fn new_vterminal(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::terminal::window::open_new(cx.editor, vortex_view::tree::Layout::Vertical);
    Ok(())
}

fn terminal_prompt(cx: &mut compositor::Context, args: Args, forward: bool) -> anyhow::Result<()> {
    let count = match args.first() {
        Some(count) => count
            .parse::<usize>()
            .ok()
            .filter(|&count| count > 0)
            .ok_or_else(|| anyhow!("not a count: {count}"))?,
        None => 1,
    };
    crate::terminal::modes::goto_prompt(cx.editor, forward, count);
    Ok(())
}

pub(super) fn terminal_next_prompt(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    terminal_prompt(cx, args, true)
}

pub(super) fn terminal_prev_prompt(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    terminal_prompt(cx, args, false)
}

/// `:terminal-select-output`: selects the output of the command under the cursor in a terminal's
/// lines.
pub(super) fn terminal_select_output(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::terminal::modes::select_output(cx.editor);
    Ok(())
}

/// `:terminal-edit-command`: edits a terminal's command line in a buffer.
pub(super) fn terminal_edit_command(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::terminal::edit::request(cx.editor);
    Ok(())
}

/// `:sh`: types the command in the scratch terminal's shell and focuses it.
pub(super) fn run_shell_command(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::terminal::window::run(cx.editor, &args.join(" "));
    Ok(())
}

/// `:!`: runs the command and shows its output in a popup.
pub(super) fn shell_popup(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let shell = cx.editor.config().shell.clone();
    let args = args.join(" ");

    let callback = async move {
        let output = shell_output(&shell, &args, None).await?;
        let failure = (!output.status.success()).then(|| match output.status.code() {
            Some(code) => format!("Command failed: status {code}"),
            None => "Command failed".to_string(),
        });
        // all that it printed, as a terminal shows it
        let output = [output.stdout, output.stderr].concat();
        let output = String::from_utf8_lossy(&output).into_owned();
        let call: job::Callback = Callback::EditorCompositor(Box::new(
            move |editor: &mut Editor, compositor: &mut Compositor| {
                if !output.trim().is_empty() {
                    let contents = ui::Markdown::new(
                        format!("```sh\n{}\n```", output.trim_end()),
                        editor.syn_loader.clone(),
                    );
                    let popup = Popup::new("shell", contents).position(Some(
                        vortex_core::Position::new(editor.cursor().0.unwrap_or_default().row, 2),
                    ));
                    compositor.replace_or_push("shell", popup);
                }
                match failure {
                    Some(failure) => editor.set_error(failure),
                    None => editor.set_status("Command run"),
                }
            },
        ));
        Ok(call)
    };
    cx.jobs.callback(callback);

    Ok(())
}
