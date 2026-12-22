use crate::commands::effect::InMode;
use serde_json::Value;
use std::fmt::Write;
use ui::completers::{self, Completer};
use vortex_core::command_line::{Args, Flag, Signature};
use vortex_view::expansion;

use super::*;

mod buffers;
mod clipboard;
mod complete;
mod config;
mod directories;
mod quit;
mod text;
mod write;

pub use buffers::*;
pub(super) use clipboard::*;
pub use complete::*;
pub(crate) use config::*;
pub(crate) use directories::*;
pub(super) use quit::*;
use text::*;
pub use write::*;

use buffers::{hsplit, hsplit_new, open, vsplit, vsplit_new};
use clipboard::{
    paste_clipboard_after, paste_clipboard_before, paste_primary_clipboard_after,
    paste_primary_clipboard_before, replace_selections_with_clipboard,
    replace_selections_with_primary_clipboard, yank_diagnostic, yank_joined,
    yank_joined_to_clipboard, yank_joined_to_primary_clipboard, yank_main_selection_to_clipboard,
    yank_main_selection_to_primary_clipboard,
};
use text::{earlier, later, move_lines_down, move_lines_up};

#[derive(Clone)]
pub struct TypableCommand {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub doc: &'static str,
    // params, flags, helper, completer
    pub fun: fn(&mut compositor::Context, Args, PromptEvent) -> anyhow::Result<()>,
    /// What completion methods, if any, does this command have?
    pub completer: CommandCompleter,
    pub signature: Signature,
    /// What it does to the mode that is on.
    pub in_mode: InMode,
}

#[derive(Clone)]
pub struct CommandCompleter {
    // Arguments with specific completion methods based on their position.
    positional_args: &'static [Completer],

    // All remaining arguments will use this completion method, if set.
    var_args: Completer,
}

impl CommandCompleter {
    const fn none() -> Self {
        Self {
            positional_args: &[],
            var_args: completers::none,
        }
    }

    const fn positional(completers: &'static [Completer]) -> Self {
        Self {
            positional_args: completers,
            var_args: completers::none,
        }
    }

    const fn all(completer: Completer) -> Self {
        Self {
            positional_args: &[],
            var_args: completer,
        }
    }

    fn for_argument_number(&self, n: usize) -> &Completer {
        match self.positional_args.get(n) {
            Some(completer) => completer,
            _ => &self.var_args,
        }
    }
}

fn lsp_workspace_command(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let doc = doc!(cx.editor);
    let ls_id_commands = doc
        .language_servers_with_feature(LanguageServerFeature::WorkspaceCommand)
        .flat_map(|ls| {
            ls.capabilities()
                .execute_command_provider
                .iter()
                .flat_map(|options| options.commands.iter())
                .map(|command| (ls.id(), command))
        });

    if args.is_empty() {
        let commands = ls_id_commands
            .map(|(ls_id, command)| {
                (
                    ls_id,
                    vortex_lsp::lsp::Command {
                        title: command.clone(),
                        command: command.clone(),
                        arguments: None,
                    },
                )
            })
            .collect::<Vec<_>>();
        let callback = async move {
            let call: job::Callback = Callback::EditorCompositor(Box::new(
                move |_editor: &mut Editor, compositor: &mut Compositor| {
                    let columns = [ui::PickerColumn::new(
                        "title",
                        |(_ls_id, command): &(_, vortex_lsp::lsp::Command), _| {
                            command.title.as_str().into()
                        },
                    )];
                    let picker = ui::Picker::new(
                        columns,
                        0,
                        commands,
                        (),
                        move |cx, (ls_id, command), _action| {
                            cx.editor.execute_lsp_command(command.clone(), *ls_id);
                        },
                    );
                    compositor.push(Box::new(overlaid(picker)))
                },
            ));
            Ok(call)
        };
        cx.jobs.callback(callback);
    } else {
        let command = args[0].to_string();
        let matches: Vec<_> = ls_id_commands
            .filter(|(_ls_id, c)| *c == &command)
            .collect();

        match matches.as_slice() {
            [(ls_id, _command)] => {
                let arguments = args
                    .get(1)
                    .map(|rest| {
                        serde_json::Deserializer::from_str(rest)
                            .into_iter()
                            .collect::<Result<Vec<Value>, _>>()
                            .map_err(|err| anyhow!("failed to parse arguments: {err}"))
                    })
                    .transpose()?
                    .filter(|args| !args.is_empty());

                cx.editor.execute_lsp_command(
                    vortex_lsp::lsp::Command {
                        title: command.clone(),
                        arguments,
                        command,
                    },
                    *ls_id,
                );
            }
            [] => {
                cx.editor.set_status(format!(
                    "`{command}` is not supported for any language server"
                ));
            }
            _ => {
                cx.editor.set_status(format!(
                    "`{command}` supported by multiple language servers"
                ));
            }
        }
    }
    Ok(())
}

fn lsp_restart(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let editor_config = cx.editor.config.load();
    let doc = doc!(cx.editor);
    let config = doc
        .language_config()
        .context("LSP not defined for the current document")?;

    let language_servers: Vec<_> = config
        .language_servers
        .iter()
        .map(|ls| ls.name.as_str())
        .collect();
    let language_servers = if args.is_empty() {
        language_servers
    } else {
        let (valid, invalid): (Vec<_>, Vec<_>) = args
            .iter()
            .map(|arg| arg.as_ref())
            .partition(|name| language_servers.contains(name));
        if !invalid.is_empty() {
            let s = if invalid.len() == 1 { "" } else { "s" };
            bail!("Unknown language server{s}: {}", invalid.join(", "));
        }
        valid
    };

    let mut errors = Vec::new();
    for server in language_servers.iter() {
        match cx
            .editor
            .language_servers
            .restart_server(
                server,
                config,
                doc.path(),
                &editor_config.workspace_lsp_roots,
                editor_config.lsp.snippets,
            )
            .transpose()
        {
            // Ignore the executable-not-found error unless the server was explicitly requested
            // in the arguments.
            Err(vortex_lsp::Error::ExecutableNotFound(_))
                if !args.iter().any(|arg| arg == server) => {}
            Err(err) => errors.push(err.to_string()),
            _ => (),
        }
    }

    // This collect is needed because refresh_language_server would need to re-borrow editor.
    let document_ids_to_refresh: Vec<DocumentId> = cx
        .editor
        .documents()
        .filter_map(|doc| match doc.language_config() {
            Some(config)
                if config.language_servers.iter().any(|ls| {
                    language_servers
                        .iter()
                        .any(|restarted_ls| restarted_ls == &ls.name)
                }) =>
            {
                Some(doc.id())
            }
            _ => None,
        })
        .collect();

    for document_id in document_ids_to_refresh {
        cx.editor.refresh_language_servers(document_id);
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(anyhow::anyhow!(
            "Error restarting language servers: {}",
            errors.join(", ")
        ))
    }
}

fn lsp_stop(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let doc = doc!(cx.editor);

    let language_servers: Vec<_> = doc
        .language_servers()
        .map(|ls| ls.name().to_string())
        .collect();
    let language_servers = if args.is_empty() {
        language_servers
    } else {
        let (valid, invalid): (Vec<_>, Vec<_>) = args
            .iter()
            .map(|arg| arg.to_string())
            .partition(|name| language_servers.contains(name));
        if !invalid.is_empty() {
            let s = if invalid.len() == 1 { "" } else { "s" };
            bail!("Unknown language server{s}: {}", invalid.join(", "));
        }
        valid
    };

    for ls_name in &language_servers {
        cx.editor.language_servers.stop(ls_name);

        for doc in cx.editor.documents_mut() {
            if let Some(client) = doc.remove_language_server_by_name(ls_name) {
                doc.clear_diagnostics_for_language_server(client.id());
                doc.reset_all_inlay_hints();
                doc.decorations.inlay_hints_outdated = true;
            }
        }
    }

    Ok(())
}

fn tree_sitter_scopes(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let (view, doc) = current!(cx.editor);
    let text = doc.text().slice(..);

    let pos = doc.selection(view.id).primary().cursor(text);
    let scopes = indent::get_scopes(doc.syntax(), text, pos);

    let contents = format!("```json\n{:?}\n````", scopes);

    let callback = async move {
        let call: job::Callback = Callback::EditorCompositor(Box::new(
            move |editor: &mut Editor, compositor: &mut Compositor| {
                let contents = ui::Markdown::new(contents, editor.syn_loader.clone());
                let popup = Popup::new("hover", contents).auto_close(true);
                compositor.replace_or_push("hover", popup);
            },
        ));
        Ok(call)
    };

    cx.jobs.callback(callback);

    Ok(())
}

fn tree_sitter_highlight_name(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let (view, doc) = current_ref!(cx.editor);
    let Some(syntax) = doc.syntax() else {
        return Ok(());
    };
    let text = doc.text().slice(..);
    let cursor = doc.selection(view.id).primary().cursor(text);
    let byte = text.char_to_byte(cursor) as u32;
    // Query the same range as the one used in syntax highlighting.
    let range = {
        // Calculate viewport byte ranges:
        let row = text.char_to_line(doc.view_offset(view.id).anchor.min(text.len_chars()));
        // Saturating subs to make it inclusive zero indexing.
        let last_line = text.len_lines().saturating_sub(1);
        let height = view.inner_area(doc).height;
        let last_visible_line = (row + height as usize).saturating_sub(1).min(last_line);
        let start = text.line_to_byte(row.min(last_line)) as u32;
        let end = text.line_to_byte(last_visible_line + 1) as u32;

        start..end
    };

    let loader = cx.editor.syn_loader.load();
    let mut highlighter = syntax.highlighter(text, &loader, range);
    let mut highlights = Vec::new();

    while highlighter.next_event_offset() <= byte {
        let (event, new_highlights) = highlighter.advance();
        if event == vortex_core::syntax::HighlightEvent::Refresh {
            highlights.clear();
        }
        highlights.extend(new_highlights);
    }

    let content = highlights
        .into_iter()
        .fold(String::new(), |mut acc, highlight| {
            if !acc.is_empty() {
                acc.push_str(", ");
            }
            acc.push_str(cx.editor.theme.scope(highlight));
            acc
        });

    let callback = async move {
        let call: job::Callback = Callback::EditorCompositor(Box::new(
            move |editor: &mut Editor, compositor: &mut Compositor| {
                let content = ui::Markdown::new(content, editor.syn_loader.clone());
                let popup = Popup::new("hover", content).auto_close(true);
                compositor.replace_or_push("hover", popup);
            },
        ));
        Ok(call)
    };

    cx.jobs.callback(callback);

    Ok(())
}

fn tree_sitter_layers(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let (view, doc) = current_ref!(cx.editor);
    let Some(syntax) = doc.syntax() else {
        bail!("Syntax information is not available");
    };

    let loader: &vortex_core::syntax::Loader = &cx.editor.syn_loader.load();
    let text = doc.text().slice(..);
    let cursor = doc.selection(view.id).primary().cursor(text);
    let byte = text.char_to_byte(cursor) as u32;
    let languages =
        syntax
            .layers_for_byte_range(byte, byte)
            .fold(String::new(), |mut acc, layer| {
                if !acc.is_empty() {
                    acc.push_str(", ");
                }
                acc.push_str(
                    &loader
                        .language(syntax.layer(layer).language)
                        .config()
                        .language_id,
                );
                acc
            });

    let callback = async move {
        let call: job::Callback = Callback::EditorCompositor(Box::new(
            move |editor: &mut Editor, compositor: &mut Compositor| {
                let content = ui::Markdown::new(languages, editor.syn_loader.clone());
                let popup = Popup::new("hover", content).auto_close(true);
                compositor.replace_or_push("hover", popup);
            },
        ));
        Ok(call)
    };

    cx.jobs.callback(callback);

    Ok(())
}

fn debug_eval(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    if cx.editor.debug.adapters.get_active_client().is_none() {
        bail!("No debug session");
    }
    let expression = args.join(" ");
    crate::debug::show(cx.editor);
    crate::debug::load::evaluate(cx.editor, expression);
    Ok(())
}

fn debug_memory(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let input = args.join(" ");
    crate::debug::memory::command(cx.editor, Some(&input))
}

fn debug_start(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let mut args: Vec<_> = args.into_iter().collect();
    let name = match args.len() {
        0 => None,
        _ => Some(args.remove(0)),
    };
    dap_start_impl(cx, name.as_deref(), None, Some(args))
}

fn debug_remote(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let mut args: Vec<_> = args.into_iter().collect();
    let address = match args.len() {
        0 => None,
        _ => Some(args.remove(0).parse()?),
    };
    let name = match args.len() {
        0 => None,
        _ => Some(args.remove(0)),
    };
    dap_start_impl(cx, name.as_deref(), address, Some(args))
}

fn tutor(cx: &mut compositor::Context, _args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let path = vortex_loader::runtime_file(Path::new("tutor"));
    cx.editor.open(&path, Action::Replace)?;
    // Unset path to prevent accidentally saving to the original tutor file.
    doc_mut!(cx.editor).set_path(None);
    Ok(())
}

/// `:dashboard` (this fork): the dashboard over the focused view.
fn dashboard(cx: &mut compositor::Context, _args: Args, event: PromptEvent) -> anyhow::Result<()> {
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

/// `:markdown-view` (this fork): the Markdown render mode of the buffer, or back to its source.
fn markdown_view(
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

/// `:vortex` (this fork): only the dashboard's vortex, without its blocks.
fn vortex(cx: &mut compositor::Context, _args: Args, event: PromptEvent) -> anyhow::Result<()> {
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

/// The primary Selection prior to starting a goto_line_number preview. This is restored when
/// the preview is aborted, or added to the jumplist when it is confirmed.
#[derive(Default)]
struct GotoPreview {
    last_selection: Option<Selection>,
}

fn abort_goto_line_number_preview(cx: &mut compositor::Context) {
    let last_selection = cx
        .editor
        .extensions
        .get_or_default::<GotoPreview>()
        .last_selection
        .take();
    if let Some(last_selection) = last_selection {
        let scrolloff = cx.editor.config().scrolloff;

        let (view, doc) = current!(cx.editor);
        doc.set_selection(view.id, last_selection);
        view.ensure_cursor_in_view(doc, scrolloff);
    }
}

fn update_goto_line_number_preview(cx: &mut compositor::Context, args: Args) -> anyhow::Result<()> {
    let previewing = cx
        .editor
        .extensions
        .get::<GotoPreview>()
        .is_some_and(|preview| preview.last_selection.is_some());
    if !previewing {
        let (view, doc) = current!(cx.editor);
        let selection = doc.selection(view.id).clone();
        cx.editor
            .extensions
            .get_or_default::<GotoPreview>()
            .last_selection = Some(selection);
    }

    let scrolloff = cx.editor.config().scrolloff;
    let line = args[0].parse::<usize>()?;
    goto_line_without_jumplist(
        cx.editor,
        NonZeroUsize::new(line),
        if cx.editor.mode == Mode::Select {
            Movement::Extend
        } else {
            Movement::Move
        },
    );

    let (view, doc) = current!(cx.editor);
    view.ensure_cursor_in_view(doc, scrolloff);

    Ok(())
}

pub(super) fn goto_line_number(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    // a place in a screen's file: in the hex view, an offset
    if let Some((_, file)) = crate::screens::file(cx.editor) {
        if event == PromptEvent::Validate {
            file.goto(cx.editor, &args[0])?;
        }
        return Ok(());
    }
    match event {
        PromptEvent::Abort => abort_goto_line_number_preview(cx),
        PromptEvent::Validate => {
            // If we are invoked directly via a keybinding, Validate is
            // sent without any prior Update events. Ensure the cursor
            // is moved to the appropriate location.
            update_goto_line_number_preview(cx, args)?;

            let last_selection = cx
                .editor
                .extensions
                .get_or_default::<GotoPreview>()
                .last_selection
                .take()
                .expect("update_goto_line_number_preview should always set last_selection");

            let from = vortex_view::history::Place::Text {
                doc: doc!(cx.editor).id(),
                selection: last_selection,
            };
            cx.editor
                .record_jump(vortex_view::history::Jump::Line, from);
        }

        // When a user hits backspace and there are no numbers left,
        // we can bring them back to their original selection. If they
        // begin typing numbers again, we'll start a new preview session.
        PromptEvent::Update if args.is_empty() => abort_goto_line_number_preview(cx),
        PromptEvent::Update => update_goto_line_number_preview(cx, args)?,
    }

    Ok(())
}

fn tree_sitter_subtree(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let (view, doc) = current!(cx.editor);

    if let Some(syntax) = doc.syntax() {
        let primary_selection = doc.selection(view.id).primary();
        let text = doc.text();
        let from = text.char_to_byte(primary_selection.from()) as u32;
        let to = text.char_to_byte(primary_selection.to()) as u32;
        if let Some(selected_node) = syntax.descendant_for_byte_range(from, to) {
            let mut contents = String::from("```tsq\n");
            vortex_core::syntax::pretty_print_tree(&mut contents, selected_node)?;
            contents.push_str("\n```");

            let callback = async move {
                let call: job::Callback = Callback::EditorCompositor(Box::new(
                    move |editor: &mut Editor, compositor: &mut Compositor| {
                        let contents = ui::Markdown::new(contents, editor.syn_loader.clone());
                        let popup = Popup::new("hover", contents).auto_close(true);
                        compositor.replace_or_push("hover", popup);
                    },
                ));
                Ok(call)
            };

            cx.jobs.callback(callback);
        }
    }

    Ok(())
}

fn append_output(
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

fn insert_output(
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

fn pipe_to(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
    pipe_impl(cx, args, event, &ShellBehavior::Ignore)
}

fn pipe(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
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

fn git_log(cx: &mut compositor::Context, _args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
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

/// `:line-history` (this fork): the commits that changed the selected lines, or the file when
/// they are all of it, as `Space L`.
fn line_history(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    open_history(cx, event, None)
}

/// `:file-history` (this fork): the commits that changed the file.
fn file_history(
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

/// `:worktrees` (this fork): the picker of the repository's worktrees.
fn worktrees(cx: &mut compositor::Context, _args: Args, event: PromptEvent) -> anyhow::Result<()> {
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

fn codex_browse(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::browse(cx.editor, args.first())
}

fn codex(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let target = match args.first() {
        Some(path) => crate::codex::Target::Path(path.into()),
        None => crate::codex::Target::Repo,
    };
    crate::codex::open(cx.editor, target)
}

fn folio(cx: &mut compositor::Context, _args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::folio::show(cx.editor, false);
    Ok(())
}

fn folio_add(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let path = (!args.is_empty()).then(|| args.join(" "));
    crate::codex::folio::command_add(cx.editor, path.as_deref())
}

fn folio_both(cx: &mut compositor::Context, _args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::folio::command_both(cx.editor)
}

fn folio_story(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::folio::command_story(cx.editor, args.first().unwrap_or_default())
}

fn folio_remove(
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

fn folio_clear(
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

fn folio_restore(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::folio::restore(cx.editor)
}

fn folio_save(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::folios::commands::save(cx.editor, &args.join(" "), false)
}

fn force_folio_save(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::folios::commands::save(cx.editor, &args.join(" "), true)
}

fn folio_new(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::folios::commands::new(cx.editor, &args.join(" "))
}

fn folio_open(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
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

fn folio_load(cx: &mut compositor::Context, _args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::folios::commands::load(cx.editor)
}

fn folio_run(cx: &mut compositor::Context, _args: Args, event: PromptEvent) -> anyhow::Result<()> {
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

fn folio_run_stop(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::folios::runs::stop(cx.editor)
}

fn folio_unbind(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::codex::folio::unbind(cx.editor)
}

fn folio_repin(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let done = crate::folios::commands::repin(cx.editor)?;
    cx.editor.set_status(done);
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

fn folio_export(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    folio_export_impl(cx, args, event, false)
}

fn force_folio_export(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    folio_export_impl(cx, args, event, true)
}

fn watch(cx: &mut compositor::Context, _args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::watch::toggle(cx.editor)
}

fn debug_mode(cx: &mut compositor::Context, _args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    crate::debug::mode::toggle(cx.editor);
    Ok(())
}

fn watch_stop(cx: &mut compositor::Context, _args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    match crate::watch::stop(cx.editor) {
        Some(count) => cx.editor.set_status(crate::watch::ended_message(count)),
        None => bail!("no watch session to stop"),
    }
    Ok(())
}

fn watch_clear(
    cx: &mut compositor::Context,
    _args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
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

fn watch_changes(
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

/// `:terminal`, `:vterminal` (this fork): a new terminal in a horizontal or vertical split.
fn new_terminal(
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

fn new_vterminal(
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

/// `:terminal-next-prompt [count]`, `:terminal-prev-prompt [count]` (this fork): the next or
/// previous prompt in a terminal's lines, in its normal mode.
/// `:save-macro [--all] <name>` (this fork): saves the macro of the register typed before (the
/// macro register by default) for the current file's language, or with `--all` for every
/// language.
fn save_macro(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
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
fn delete_macro(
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
fn macro_watch(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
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

fn terminal_next_prompt(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    terminal_prompt(cx, args, true)
}

fn terminal_prev_prompt(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    terminal_prompt(cx, args, false)
}

/// `:terminal-select-output` (this fork): selects the output of the command under the cursor in a
/// terminal's lines.
fn terminal_select_output(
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

/// `:terminal-edit-command` (this fork): edits a terminal's command line in a buffer.
fn terminal_edit_command(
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
fn run_shell_command(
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
fn shell_popup(cx: &mut compositor::Context, args: Args, event: PromptEvent) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    let shell = cx.editor.config().shell.clone();
    let args = args.join(" ");

    let callback = async move {
        let output = shell_impl_async(&shell, &args, None).await?;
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
                editor.set_status("Command run");
            },
        ));
        Ok(call)
    };
    cx.jobs.callback(callback);

    Ok(())
}

/// This command accepts a single boolean --skip-visible flag and no positionals.
const BUFFER_CLOSE_OTHERS_SIGNATURE: Signature = Signature {
    positionals: (0, Some(0)),
    flags: &[Flag {
        name: "skip-visible",
        alias: Some('s'),
        doc: "don't close buffers that are visible",
        ..Flag::DEFAULT
    }],
    ..Signature::DEFAULT
};

// TODO: SHELL_SIGNATURE should specify var args for arguments, so that just completers::filename can be used,
// but Signature does not yet allow for var args.

/// This command handles all of its input as-is with no quoting or flags.
pub const SHELL_SIGNATURE: Signature = Signature {
    positionals: (1, Some(2)),
    raw_after: Some(1),
    ..Signature::DEFAULT
};

pub const SHELL_COMPLETER: CommandCompleter = CommandCompleter::positional(&[
    // Command name
    completers::program,
    // Shell argument(s)
    completers::repeating_filenames,
]);

const WRITE_NO_FORMAT_FLAG: Flag = Flag {
    name: "no-format",
    doc: "skip auto-formatting",
    ..Flag::DEFAULT
};

const WRITE_NO_CODE_ACTIONS_FLAG: Flag = Flag {
    name: "no-code-actions",
    doc: "skip code actions on save",
    ..Flag::DEFAULT
};

pub const TYPABLE_COMMAND_LIST: &[TypableCommand] = &[
    TypableCommand {
        name: "exit",
        aliases: &["x", "xit"],
        doc: "Write changes to disk if the buffer is modified and then quit. Accepts an optional path (:exit some/path.txt).",
        fun: exit,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "exit!",
        aliases: &["x!", "xit!"],
        doc: "Force write changes to disk, creating necessary subdirectories, if the buffer is modified and then quit. Accepts an optional path (:exit! some/path.txt).",
        fun: force_exit,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "quit",
        aliases: &["q"],
        doc: "Close the current view.",
        fun: quit,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "quit!",
        aliases: &["q!"],
        doc: "Force close the current view, ignoring unsaved changes.",
        fun: force_quit,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "open",
        aliases: &["o", "edit", "e"],
        doc: "Open a file from disk into the current view.",
        fun: open,
        completer: CommandCompleter::all(completers::filename),
        signature: Signature {
            positionals: (1, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-close",
        aliases: &["bc", "bclose"],
        doc: "Close the current buffer.",
        fun: buffer_close,
        completer: CommandCompleter::all(completers::buffer),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-close!",
        aliases: &["bc!", "bclose!"],
        doc: "Close the current buffer forcefully, ignoring unsaved changes.",
        fun: force_buffer_close,
        completer: CommandCompleter::all(completers::buffer),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-close-others",
        aliases: &["bco", "bcloseother"],
        doc: "Close all buffers but the currently focused one.",
        fun: buffer_close_others,
        completer: CommandCompleter::none(),
        signature: BUFFER_CLOSE_OTHERS_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-close-others!",
        aliases: &["bco!", "bcloseother!"],
        doc: "Force close all buffers but the currently focused one.",
        fun: force_buffer_close_others,
        completer: CommandCompleter::none(),
        signature: BUFFER_CLOSE_OTHERS_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-close-all",
        aliases: &["bca", "bcloseall"],
        doc: "Close all buffers without quitting.",
        fun: buffer_close_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-close-all!",
        aliases: &["bca!", "bcloseall!"],
        doc: "Force close all buffers ignoring unsaved changes without quitting.",
        fun: force_buffer_close_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-next",
        aliases: &["bn", "bnext"],
        doc: "Goto next buffer.",
        fun: buffer_next,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-previous",
        aliases: &["bp", "bprev"],
        doc: "Goto previous buffer.",
        fun: buffer_previous,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write",
        aliases: &["w"],
        doc: "Write changes to disk. Accepts an optional path (:write some/path.txt)",
        fun: write,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write!",
        aliases: &["w!"],
        doc: "Force write changes to disk creating necessary subdirectories. Accepts an optional path (:write! some/path.txt)",
        fun: force_write,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG,WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-buffer-close",
        aliases: &["wbc"],
        doc: "Write changes to disk and closes the buffer. Accepts an optional path (:write-buffer-close some/path.txt)",
        fun: write_buffer_close,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG,WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-buffer-close!",
        aliases: &["wbc!"],
        doc: "Force write changes to disk creating necessary subdirectories and closes the buffer. Accepts an optional path (:write-buffer-close! some/path.txt)",
        fun: force_write_buffer_close,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG,WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "new",
        aliases: &["n"],
        doc: "Create a new scratch buffer.",
        fun: new_file,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "format",
        aliases: &["fmt"],
        doc: "Format the file using an external formatter or language server.",
        fun: format,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "indent-style",
        aliases: &[],
        doc: "Set the indentation style for editing. ('t' for tabs or 1-16 for number of spaces.)",
        fun: set_indent_style,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "line-ending",
        aliases: &[],
        #[cfg(not(feature = "unicode-lines"))]
        doc: "Set the document's default line ending. Options: crlf, lf.",
        #[cfg(feature = "unicode-lines")]
        doc: "Set the document's default line ending. Options: crlf, lf, cr, ff, nel.",
        fun: set_line_ending,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "earlier",
        aliases: &["ear"],
        doc: "Jump back to an earlier point in edit history. Accepts a number of steps or a time span.",
        fun: earlier,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "later",
        aliases: &["lat"],
        doc: "Jump to a later point in edit history. Accepts a number of steps or a time span.",
        fun: later,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-quit",
        aliases: &["wq"],
        doc: "Write changes to disk and close the current view. Accepts an optional path (:wq some/path.txt)",
        fun: write_quit,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-quit!",
        aliases: &["wq!"],
        doc: "Write changes to disk and close the current view forcefully. Accepts an optional path (:wq! some/path.txt)",
        fun: force_write_quit,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-all",
        aliases: &["wa"],
        doc: "Write changes from all buffers to disk.",
        fun: write_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-all!",
        aliases: &["wa!"],
        doc: "Forcefully write changes from all buffers to disk creating necessary subdirectories.",
        fun: force_write_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-quit-all",
        aliases: &["wqa", "xa"],
        doc: "Write changes from all buffers to disk and close all views.",
        fun: write_all_quit,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-quit-all!",
        aliases: &["wqa!", "xa!"],
        doc: "Forcefully write changes from all buffers to disk, creating necessary subdirectories, and close all views (ignoring unsaved changes).",
        fun: force_write_all_quit,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "quit-all",
        aliases: &["qa"],
        doc: "Close all views.",
        fun: quit_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "quit-all!",
        aliases: &["qa!"],
        doc: "Force close all views ignoring unsaved changes.",
        fun: force_quit_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "cquit",
        aliases: &["cq"],
        doc: "Quit with exit code (default 1). Accepts an optional integer exit code (:cq 2).",
        fun: cquit,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "cquit!",
        aliases: &["cq!"],
        doc: "Force quit with exit code (default 1) ignoring unsaved changes. Accepts an optional integer exit code (:cq! 2).",
        fun: force_cquit,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "language-themes",
        aliases: &[],
        doc: "Turn the languages' themes (`theme` in languages.toml) back on after a :theme, or off.",
        fun: language_themes,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "theme",
        aliases: &[],
        doc: "Change the editor theme (show current theme if no name specified). It overrides the languages' themes until :language-themes.",
        fun: theme,
        completer: CommandCompleter::positional(&[completers::theme]),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "yank-join",
        aliases: &[],
        doc: "Yank joined selections. A separator can be provided as first argument. Default value is newline.",
        fun: yank_joined,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "clipboard-yank",
        aliases: &[],
        doc: "Yank main selection into system clipboard.",
        fun: yank_main_selection_to_clipboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "clipboard-yank-join",
        aliases: &[],
        doc: "Yank joined selections into system clipboard. A separator can be provided as first argument. Default value is newline.", // FIXME: current UI can't display long doc.
        fun: yank_joined_to_clipboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "primary-clipboard-yank",
        aliases: &[],
        doc: "Yank main selection into system primary clipboard.",
        fun: yank_main_selection_to_primary_clipboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "primary-clipboard-yank-join",
        aliases: &[],
        doc: "Yank joined selections into system primary clipboard. A separator can be provided as first argument. Default value is newline.", // FIXME: current UI can't display long doc.
        fun: yank_joined_to_primary_clipboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "clipboard-paste-after",
        aliases: &[],
        doc: "Paste system clipboard after selections.",
        fun: paste_clipboard_after,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "clipboard-paste-before",
        aliases: &[],
        doc: "Paste system clipboard before selections.",
        fun: paste_clipboard_before,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "clipboard-paste-replace",
        aliases: &[],
        doc: "Replace selections with content of system clipboard.",
        fun: replace_selections_with_clipboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "primary-clipboard-paste-after",
        aliases: &[],
        doc: "Paste primary clipboard after selections.",
        fun: paste_primary_clipboard_after,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "primary-clipboard-paste-before",
        aliases: &[],
        doc: "Paste primary clipboard before selections.",
        fun: paste_primary_clipboard_before,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "primary-clipboard-paste-replace",
        aliases: &[],
        doc: "Replace selections with content of system primary clipboard.",
        fun: replace_selections_with_primary_clipboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "show-clipboard-provider",
        aliases: &[],
        doc: "Show clipboard provider name in status bar.",
        fun: show_clipboard_provider,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "change-current-directory",
        aliases: &["cd"],
        doc: "Change the current working directory.",
        fun: change_current_directory,
        completer: CommandCompleter::positional(&[completers::directory]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "show-directory-stack",
        aliases: &[],
        doc: "Show the directory stack as a <space> delimited string.",
        fun: show_directory_stack,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "push-directory",
        aliases: &["pushd"],
        doc: "Save and then change the current directory.",
        fun: push_directory,
        completer: CommandCompleter::positional(&[completers::directory]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "pop-directory",
        aliases: &["popd"],
        doc: "Remove the top entry from the directory stack, and cd to the new top directory..",
        fun: pop_directory,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "show-directory",
        aliases: &["pwd"],
        doc: "Show the current working directory.",
        fun: show_current_directory,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "encoding",
        aliases: &[],
        doc: "Set encoding. Based on `https://encoding.spec.whatwg.org`.",
        fun: set_encoding,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "character-info",
        aliases: &["char"],
        doc: "Get info about the character under the primary cursor.",
        fun: get_character_info,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "reload",
        aliases: &["rl"],
        doc: "Discard changes and reload from the source file.",
        fun: reload,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "hex",
        aliases: &[],
        doc: "Show the current file in the hex view, or back as text.",
        fun: hex_view,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "reload-all",
        aliases: &["rla"],
        doc: "Discard changes and reload all documents from the source files.",
        fun: reload_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "update",
        aliases: &["u"],
        doc: "Write changes only if the file has been modified.",
        fun: update,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            flags: &[WRITE_NO_FORMAT_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "lsp-workspace-command",
        aliases: &[],
        doc: "Open workspace command picker",
        fun: lsp_workspace_command,
        completer: CommandCompleter::positional(&[completers::lsp_workspace_command]),
        signature: Signature {
            positionals: (0, None),
            raw_after: Some(1),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "lsp-restart",
        aliases: &[],
        doc: "Restarts the given language servers, or all language servers that are used by the current file if no arguments are supplied",
        fun: lsp_restart,
        completer: CommandCompleter::all(completers::configured_language_servers),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "lsp-stop",
        aliases: &[],
        doc: "Stops the given language servers, or all language servers that are used by the current file if no arguments are supplied",
        fun: lsp_stop,
        completer: CommandCompleter::all(completers::active_language_servers),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "tree-sitter-scopes",
        aliases: &[],
        doc: "Display tree sitter scopes, primarily for theming and development.",
        fun: tree_sitter_scopes,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "tree-sitter-highlight-name",
        aliases: &[],
        doc: "Display name of tree-sitter highlight scope under the cursor.",
        fun: tree_sitter_highlight_name,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "tree-sitter-layers",
        aliases: &[],
        doc: "Display language names of tree-sitter injection layers under the cursor.",
        fun: tree_sitter_layers,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "debug-start",
        aliases: &["dbg"],
        doc: "Start a debug session from a given template with given parameters.",
        fun: debug_start,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "debug-remote",
        aliases: &["dbg-tcp"],
        doc: "Connect to a debug adapter by TCP address and start a debugging session from a given template with given parameters.",
        fun: debug_remote,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "debug-eval",
        aliases: &[],
        doc: "Evaluate an expression in the selected frame of the debug session; the debug console shows the result.",
        fun: debug_eval,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, Some(1)),
            raw_after: Some(0),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "debug-memory",
        aliases: &[],
        doc: "Show memory of the debugged program in the hex view: at an address (0x7ffee3b4a010), or where an expression's value points; without one, the value under the debug panel's cursor.",
        fun: debug_memory,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            raw_after: Some(0),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "vsplit",
        aliases: &["vs"],
        doc: "Open the file in a vertical split.",
        fun: vsplit,
        completer: CommandCompleter::all(completers::filename),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "vsplit-new",
        aliases: &["vnew"],
        doc: "Open a scratch buffer in a vertical split.",
        fun: vsplit_new,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "hsplit",
        aliases: &["hs", "sp"],
        doc: "Open the file in a horizontal split.",
        fun: hsplit,
        completer: CommandCompleter::all(completers::filename),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "hsplit-new",
        aliases: &["hnew"],
        doc: "Open a scratch buffer in a horizontal split.",
        fun: hsplit_new,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "tutor",
        aliases: &[],
        doc: "Open the tutorial.",
        fun: tutor,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "dashboard",
        aliases: &[],
        doc: "Show the dashboard: the project, its languages and the keys to start with.",
        fun: dashboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "markdown-view",
        aliases: &[],
        doc: "Toggle the Markdown render mode: the buffer rendered as a read-only page, or its source.",
        fun: markdown_view,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "vortex",
        aliases: &[],
        doc: "Show only the dashboard's vortex, as dashboard-background moves it (off shows it still).",
        fun: vortex,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "goto",
        aliases: &["g"],
        doc: "Goto line number (an offset in the hex view: 0x1a4 in hex, 420 in decimal).",
        fun: goto_line_number,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Looks,
    },
    TypableCommand {
        name: "set-language",
        aliases: &["lang"],
        doc: "Set the language of current buffer (show current language if no value specified).",
        fun: language,
        completer: CommandCompleter::positional(&[completers::language]),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "set-option",
        aliases: &["set"],
        doc: "Set a config option at runtime.\nFor example to disable smart case search, use `:set search.smart-case false`.",
        fun: set_option,
        // TODO: Add support for completion of the options value(s), when appropriate.
        completer: CommandCompleter::positional(&[completers::setting]),
        signature: Signature {
            positionals: (2, Some(2)),
            raw_after: Some(1),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "toggle-option",
        aliases: &["toggle"],
        doc: "Toggle a config option at runtime.\nFor example to toggle smart case search, use `:toggle search.smart-case`.",
        fun: toggle_option,
        completer: CommandCompleter::positional(&[completers::setting]),
        signature: Signature {
            positionals: (1, None),
            raw_after: Some(1),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "toggle-inline-blame",
        aliases: &[],
        doc: "Toggle inline git blame, virtual text at the end of lines about the commit that last changed them.",
        fun: toggle_inline_blame_command,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "get-option",
        aliases: &["get"],
        doc: "Get the current value of a config option.",
        fun: get_option,
        completer: CommandCompleter::positional(&[completers::setting]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "sort",
        aliases: &[],
        doc: "Sort ranges in selection.",
        fun: sort,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            flags: &[
                Flag {
                    name: "insensitive",
                    alias: Some('i'),
                    doc: "sort the ranges case-insensitively",
                    ..Flag::DEFAULT
                },
                Flag {
                    name: "reverse",
                    alias: Some('r'),
                    doc: "sort ranges in reverse order",
                    ..Flag::DEFAULT
                },
            ],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "reflow",
        aliases: &[],
        doc: "Hard-wrap the current selection of lines to a given width.",
        fun: reflow,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "move-lines-up",
        aliases: &[],
        doc: "Move the lines of the selections up, by one line or by a given count.",
        fun: move_lines_up,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "move-lines-down",
        aliases: &[],
        doc: "Move the lines of the selections down, by one line or by a given count.",
        fun: move_lines_down,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "tree-sitter-subtree",
        aliases: &["ts-subtree"],
        doc: "Display the smallest tree-sitter subtree that spans the primary selection, primarily for debugging queries.",
        fun: tree_sitter_subtree,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "config-reload",
        aliases: &[],
        doc: "Refresh user config.",
        fun: refresh_config,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "config-open",
        aliases: &[],
        doc: "Open the user config.toml file.",
        fun: open_config,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "config-open-workspace",
        aliases: &[],
        doc: "Open the workspace config.toml file.",
        fun: open_workspace_config,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "log-open",
        aliases: &[],
        doc: "Open the vortex log file.",
        fun: open_log,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "insert-output",
        aliases: &[],
        doc: "Run shell command, inserting output before each selection.",
        fun: insert_output,
        completer: SHELL_COMPLETER,
        signature: SHELL_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "append-output",
        aliases: &[],
        doc: "Run shell command, appending output after each selection.",
        fun: append_output,
        completer: SHELL_COMPLETER,
        signature: SHELL_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "pipe",
        aliases: &["|"],
        doc: "Pipe each selection to the shell command.",
        fun: pipe,
        completer: SHELL_COMPLETER,
        signature: SHELL_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "pipe-to",
        aliases: &[],
        doc: "Pipe each selection to the shell command, ignoring output.",
        fun: pipe_to,
        completer: SHELL_COMPLETER,
        signature: SHELL_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "run-shell-command",
        aliases: &["sh"],
        doc: "Run a shell command in the scratch terminal's shell, as if typed, and focus it. Without a command, just show and focus the scratch terminal.",
        fun: run_shell_command,
        completer: SHELL_COMPLETER,
        signature: Signature {
            positionals: (0, None),
            ..SHELL_SIGNATURE
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "terminal",
        aliases: &["term"],
        doc: "Open a new terminal in a horizontal split.",
        fun: new_terminal,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "vterminal",
        aliases: &["vterm"],
        doc: "Open a new terminal in a vertical split.",
        fun: new_vterminal,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "save-macro",
        aliases: &[],
        doc: "Save the macro just recorded (or of the register typed before) for this file's language, or with --all for every language. It shows in space a.",
        fun: save_macro,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, None),
            flags: &[Flag {
                name: "all",
                doc: "save it for every language",
                ..Flag::DEFAULT
            }],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "delete-macro",
        aliases: &[],
        doc: "Delete a saved macro: this file's language's, or else the one for every language.",
        fun: delete_macro,
        completer: CommandCompleter::all(completers::saved_macro),
        signature: Signature {
            positionals: (1, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "macro-watch",
        aliases: &[],
        doc: "Replay the macro (of the register typed before) at macro-speed, even while it is 0. With a count, that many times.",
        fun: macro_watch,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "terminal-next-prompt",
        aliases: &[],
        doc: "In a terminal's normal mode: the next prompt (with a count, that many).",
        fun: terminal_next_prompt,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "terminal-prev-prompt",
        aliases: &[],
        doc: "In a terminal's normal mode: the previous prompt (with a count, that many).",
        fun: terminal_prev_prompt,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "terminal-select-output",
        aliases: &[],
        doc: "In a terminal's normal mode: select the output of the command under the cursor.",
        fun: terminal_select_output,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "terminal-edit-command",
        aliases: &[],
        doc: "In a terminal: edit the command line at the prompt in a buffer below it.",
        fun: terminal_edit_command,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "shell-popup",
        aliases: &["!"],
        doc: "Run a shell command and show its output in a popup",
        fun: shell_popup,
        completer: SHELL_COMPLETER,
        signature: SHELL_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "line-history",
        aliases: &[],
        doc: "Open the commits that changed the selected lines (the cursor's line in normal mode), like `git log -L`, or the file history when every line is selected. Enter shows the diff at the lines, `o` the whole commit, `%` switches to the file history.",
        fun: line_history,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "file-history",
        aliases: &[],
        doc: "Open the commits that changed the current file, following renames, like `git log --follow`. Enter shows the commit's diff of the file, `o` the whole commit, `%` switches to the line history.",
        fun: file_history,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "git-log",
        aliases: &[],
        doc: "Open the git commit log picker. Enter lists the files changed by a commit, Enter on a file shows its diff.",
        fun: git_log,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "worktrees",
        aliases: &["wt"],
        doc: "Open the picker of the repository's worktrees. Enter changes the working directory to the selected one, like :cd.",
        fun: worktrees,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "codex-browse",
        aliases: &[],
        doc: "Open Codex at a package outside the repository: who imports it and the parts of it used. Without one, the buffer's file's Dependencies.",
        fun: codex_browse,
        completer: CommandCompleter::positional(&[completers::codex_package]),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "codex",
        aliases: &[],
        doc: "Codex: the repository as a map, from its folders down to a file's functions and their calls. With a path, at that folder or file.",
        fun: codex,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio",
        aliases: &[],
        doc: "Show the Folio: what was sent from Codex, with the relations among it. Beside Codex when it is open.",
        fun: folio,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-add",
        aliases: &[],
        doc: "Send to the Folio a file or a symbol (`src/auth.rs > Session > open`); without one, Codex's cursor's item, or the buffer's symbol under the cursor.",
        fun: folio_add,
        completer: CommandCompleter::all(completers::filename),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-both",
        aliases: &[],
        doc: "Send to the Folio both ends of the relation under Codex's cursor (an entry of the Bibliography and its node).",
        fun: folio_both,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-story",
        aliases: &[],
        doc: "Send to the Folio a symbol with its users, callers, callees or implementations: Codex's cursor's, the Folio's card's, or the buffer's under the cursor.",
        fun: folio_story,
        completer: CommandCompleter::positional(&[completers::folio_story]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-remove",
        aliases: &[],
        doc: "Take a card off the Folio: the one under its cursor, or the one at a path.",
        fun: folio_remove,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-clear",
        aliases: &[],
        doc: "Clear the Folio.",
        fun: folio_clear,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-restore",
        aliases: &[],
        doc: "Bring back the Folio as it was before the last clear.",
        fun: folio_restore,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-save",
        aliases: &[],
        doc: "Save the Folio window's page as a Folio document `.vortex/folios/<name>.md` (a heading, the pin, the page's diagram block), open it and bind the window to its block.",
        fun: folio_save,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-save!",
        aliases: &[],
        doc: "Like folio-save, replacing an existing document of that name.",
        fun: force_folio_save,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-new",
        aliases: &[],
        doc: "A new Folio document `.vortex/folios/<name>.md`: a heading, the pin and an empty diagram block, written on :w.",
        fun: folio_new,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-open",
        aliases: &[],
        doc: "Open a Folio document by its name; without one, pick it from the repository's documents.",
        fun: folio_open,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-load",
        aliases: &[],
        doc: "Show the diagram block under the cursor of a Folio document in the Folio window, bound to it.",
        fun: folio_load,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-run",
        aliases: &[],
        doc: "Run the shell block under the cursor of a Folio document (or its selected lines) in a terminal. Never more than that one block.",
        fun: folio_run,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-run-stop",
        aliases: &[],
        doc: "Stop the Folio run of the focused run terminal, or of the block under the cursor: its whole process group.",
        fun: folio_run_stop,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-unbind",
        aliases: &[],
        doc: "Let the Folio window's document diagram go: the session's Folio comes back.",
        fun: folio_unbind,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-repin",
        aliases: &[],
        doc: "Pin the Folio document to HEAD and refresh its snippets, references and diagrams as if written today (undoable, written with :w).",
        fun: folio_repin,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-export",
        aliases: &[],
        doc: "Export the Folio document as plain Markdown (diagrams as Mermaid): to a path, by default `<name>.export.md` beside it.",
        fun: folio_export,
        completer: CommandCompleter::all(completers::filename),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-export!",
        aliases: &[],
        doc: "Like folio-export, replacing an existing file.",
        fun: force_folio_export,
        completer: CommandCompleter::all(completers::filename),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "watch",
        aliases: &[],
        doc: "Watch mode: follow the changes made to the working tree as they happen (an agent at work). Again (or Esc) leaves it and the session goes on recording; then it comes back to it where it was.",
        fun: watch,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Keeps,
    },
    TypableCommand {
        name: "debug-mode",
        aliases: &[],
        doc: "Enter debug mode (the debugger as a video player over the lineline), or leave it.",
        fun: debug_mode,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "watch-stop",
        aliases: &[],
        doc: "Stop the watch session for good. Its changes stay marked, n/N go through them, until :watch-clear.",
        fun: watch_stop,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Keeps,
    },
    TypableCommand {
        name: "watch-clear",
        aliases: &[],
        doc: "Forget the watch session: its markers go, and n/N search again.",
        fun: watch_clear,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Keeps,
    },
    TypableCommand {
        name: "watch-changes",
        aliases: &[],
        doc: "Open the picker of the changes of the watch session, the newest first. Enter goes to the change.",
        fun: watch_changes,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Keeps,
    },
    TypableCommand {
        name: "reset-diff-change",
        aliases: &["diffget", "diffg"],
        doc: "Reset the diff change at the cursor position.",
        fun: reset_diff_change,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "clear-register",
        aliases: &[],
        doc: "Clear given register. If no argument is provided, clear all registers.",
        fun: clear_register,
        completer: CommandCompleter::all(completers::register),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "set-register",
        aliases: &[],
        doc: "Set contents of the given register.",
        fun: set_register,
        completer: CommandCompleter::positional(&[completers::register, completers::none]),
        signature: Signature {
            positionals: (2, Some(2)),
            raw_after: Some(1),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "redraw",
        aliases: &[],
        doc: "Clear and re-render the whole UI",
        fun: redraw,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "move",
        aliases: &["mv"],
        doc: "Move the current buffer and its corresponding file to a different path",
        fun: move_buffer,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "move!",
        aliases: &["mv!"],
        doc: "Move the current buffer and its corresponding file to a different path creating necessary subdirectories",
        fun: force_move_buffer,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "yank-diagnostic",
        aliases: &[],
        doc: "Yank diagnostic(s) under primary cursor to register, or clipboard by default. Without one, and with inline blame on, yank the full hash of the line's commit",
        fun: yank_diagnostic,
        completer: CommandCompleter::all(completers::register),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "read",
        aliases: &["r"],
        doc: "Load a file into buffer",
        fun: read,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "echo",
        aliases: &[],
        doc: "Prints the given arguments to the statusline.",
        fun: echo,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "noop",
        aliases: &[],
        doc: "Does nothing.",
        fun: noop,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "workspace-trust",
        aliases: &[],
        doc: "Allow language servers and local config for the current workspace.",
        fun: trust_workspace,
        completer: CommandCompleter::none(),
        signature: Signature { positionals: (0, None), ..Signature::DEFAULT },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "workspace-untrust",
        aliases: &[],
        doc: "Revoke the current workspace's trust grant or exclusion.",
        fun: untrust_workspace,
        completer: CommandCompleter::none(),
        signature: Signature { positionals: (0, None), ..Signature::DEFAULT },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "workspace-exclude",
        aliases: &[],
        doc: "Mark the current workspace as never-prompt. Never prompts for trust again.",
        fun: exclude_workspace,
        completer: CommandCompleter::none(),
        signature: Signature { positionals: (0, None), ..Signature::DEFAULT },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "practice",
        aliases: &[],
        doc: crate::practice::command::DOC,
        fun: crate::practice::command::practice,
        completer: CommandCompleter::positional(&[crate::practice::command::complete]),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
];

/// Commands that run when typed in full but that neither the command palette nor the command
/// line's completion offer (this fork): unfinished work. None now.
pub const HIDDEN_COMMANDS: &[&str] = &[];

pub static TYPABLE_COMMAND_MAP: LazyLock<HashMap<&'static str, &'static TypableCommand>> =
    LazyLock::new(|| {
        TYPABLE_COMMAND_LIST
            .iter()
            .flat_map(|cmd| {
                std::iter::once((cmd.name, cmd))
                    .chain(cmd.aliases.iter().map(move |&alias| (alias, cmd)))
            })
            .collect()
    });

/// Splits a command line into the command and its arguments, as [`command_line::split`], with
/// `:!cmd` read as `:! cmd`, as in Vim.
pub(crate) fn split_command_line(input: &str) -> (&str, &str, bool) {
    match input.strip_prefix('!') {
        Some(rest) if !rest.is_empty() && !rest.starts_with([' ', '\t']) => ("!", rest, false),
        _ => command_line::split(input),
    }
}

fn execute_command_line(
    cx: &mut compositor::Context,
    input: &str,
    event: PromptEvent,
) -> anyhow::Result<()> {
    let (command, rest, _) = split_command_line(input);
    if command.is_empty() {
        return Ok(());
    }

    // If command is numeric, interpret as line number and go there (an offset in the hex view,
    // where `:0x1a4` goes to one in hex).
    let is_place = command.parse::<usize>().is_ok()
        || crate::screens::file(cx.editor).is_some_and(|(_, file)| file.is_place(command));
    if is_place && rest.trim().is_empty() {
        let cmd = TYPABLE_COMMAND_MAP.get("goto").unwrap();
        return execute_command(cx, cmd, command, event);
    }

    match typed::TYPABLE_COMMAND_MAP.get(command) {
        Some(cmd) => execute_command(cx, cmd, rest, event),
        None if event == PromptEvent::Validate => Err(anyhow!("no such command: '{command}'")),
        None => Ok(()),
    }
}

pub(super) fn execute_command(
    cx: &mut compositor::Context,
    cmd: &TypableCommand,
    args: &str,
    event: PromptEvent,
) -> anyhow::Result<()> {
    let args = if event == PromptEvent::Validate {
        Args::parse(args, cmd.signature, true, |token| {
            expansion::expand(cx.editor, token).map_err(|err| err.into())
        })
        .map_err(|err| anyhow!("'{}': {err}", cmd.name))?
    } else {
        Args::parse(args, cmd.signature, false, |token| Ok(token.content))
            .expect("arg parsing cannot fail when validation is turned off")
    };

    if event == PromptEvent::Validate {
        crate::modes::before_typed(cx.editor, cmd.in_mode);
        // the palette lists the commands run this session first (this fork)
        super::remember_command(cx.editor, &format!(":{}", cmd.name));
    }
    (cmd.fun)(cx, args, event).map_err(|err| anyhow!("'{}': {err}", cmd.name))
}
