//! Typed commands that write buffers to disk: `:write` and its variants, formatting on save,
//! `:write-all`, `:update`.

use super::*;
use crate::events::{BeforeSave, BeforeUnformattedSave};
use crate::job::Job;
use vortex_core::command_line::Args;

pub(super) fn write_impl(
    cx: &mut compositor::Context,
    path: Option<&str>,
    options: WriteOptions,
) -> anyhow::Result<()> {
    // a screen with a file of its own (the hex view) writes it
    if let Some((screen, file)) = crate::screens::file(cx.editor) {
        return file.write(cx.editor, screen, path, options.force);
    }
    // a past version is the file at a commit, never saved
    if let Some(message) = crate::past::unwritable(cx.editor) {
        bail!(message);
    }
    // a terminal's lines (its normal mode) aren't a file
    if doc!(cx.editor).lines_of().is_some() {
        bail!("a terminal's lines aren't a file: they can't be written");
    }
    // a terminal's command line isn't a file: `:w` sends it back to the shell's line
    if cx
        .editor
        .terminals
        .edits
        .contains_key(&doc!(cx.editor).id())
    {
        if path.is_some() {
            bail!("a command line isn't a file: it can't be written to one (:w sends it to the shell)");
        }
        return crate::terminal::edit::send(cx.editor);
    }
    // a buffer that is not modified is brought up to date instead of overwritten
    if !options.force && path.is_none() {
        let doc_id = doc!(cx.editor).id();
        crate::handlers::disk::check_docs(cx.editor, [doc_id]);
    }
    let (view, doc) = current!(cx.editor);
    let (view_id, doc_id) = (view.id, doc.id());
    // refused before anything of the buffer changes, and before `:wq` goes on to quit
    doc.check_save(path.map(Path::new), options.force)?;
    cx.editor.saving.take_error(doc_id);
    vortex_event::dispatch(BeforeSave {
        doc: doc_id,
        view: view_id,
        fix: options.auto_format,
        editor: cx.editor,
    });
    let config = cx.editor.config();
    let (view, doc) = current!(cx.editor);

    // Save an undo checkpoint for any outstanding changes.
    doc.append_changes_to_history(view);

    let auto_format = config.auto_format && options.auto_format;
    let force = options.force;
    let path: Option<PathBuf> = path.map(Into::into);

    // Does the document configure any code actions to run on save?
    let run_code_actions = options.code_actions
        && doc!(cx.editor, &doc_id)
            .language_config()
            .and_then(|c| c.code_actions_on_save.as_deref())
            .is_some_and(|kinds| !kinds.is_empty());

    // The tail of the on-save chain: re-build the auto-format job against the
    // latest document (so it formats after any code-action edits), or save
    // directly when there's no formatter. Deferred via `Followup`, and always
    // saves, so code-actions-on-save works even with auto-format off. Only
    // built when there is pre-save work. A plain `:w` saves synchronously below.
    let tail = (auto_format || run_code_actions).then(|| {
        let path = path.clone();
        let callback = Callback::Followup(Box::new(move |editor| {
            format_and_save(editor, doc_id, view_id, path, force, auto_format)
        }));
        Job::with_callback(async { Ok(callback) }).wait_before_exiting()
    });

    let job = if run_code_actions {
        code_actions_on_save(cx, doc_id, tail)
    } else {
        tail
    };

    if let Some(job) = job {
        cx.jobs.add(job);
    } else {
        cx.editor.save(doc_id, path, force)?;
    }

    Ok(())
}

/// The tail of the on-save chain: re-builds the auto-format job against the latest document (so
/// it formats after any code-action edits), or saves directly when there's no formatter. For
/// Markdown, no formatter to run means the built-in table alignment first.
fn format_and_save(
    editor: &mut Editor,
    doc_id: DocumentId,
    view_id: ViewId,
    path: Option<PathBuf>,
    force: bool,
    auto_format: bool,
) -> Option<Job> {
    // The document could have been closed mid-chain
    if !editor.documents.contains_key(&doc_id) {
        return None;
    }
    let doc = doc!(editor, &doc_id);
    let fmt_job = auto_format
        .then(|| doc.auto_format(editor))
        .flatten()
        .map(|fmt| {
            let call = make_format_callback(
                doc_id,
                doc.version(),
                view_id,
                fmt,
                Some((path.clone(), force)),
            );
            Job::with_callback(call).wait_before_exiting()
        });
    if fmt_job.is_none() {
        if auto_format {
            vortex_event::dispatch(BeforeUnformattedSave {
                doc: doc_id,
                view: view_id,
                editor,
            });
        }
        if let Err(err) = editor.save(doc_id, path, force) {
            editor.saving.forget_note(doc_id);
            editor.set_error(err.to_string());
        }
    }
    fmt_job
}

#[derive(Debug, Clone, Copy)]
pub struct WriteOptions {
    pub force: bool,
    pub auto_format: bool,
    pub code_actions: bool,
}

pub(super) fn write(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    write_impl(
        cx,
        args.first(),
        WriteOptions {
            force: false,
            auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
            code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
        },
    )
}

pub(super) fn force_write(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    write_impl(
        cx,
        args.first(),
        WriteOptions {
            force: true,
            auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
            code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
        },
    )
}

pub(super) fn write_buffer_close(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    // the buffer that is written, whichever path it is written to
    let doc_id = view!(cx.editor).doc;
    write_impl(
        cx,
        args.first(),
        WriteOptions {
            force: false,
            auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
            code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
        },
    )?;

    buffer_close_by_ids_impl(cx, &[doc_id], false)
}

pub(super) fn force_write_buffer_close(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    // the buffer that is written, whichever path it is written to
    let doc_id = view!(cx.editor).doc;
    write_impl(
        cx,
        args.first(),
        WriteOptions {
            force: true,
            auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
            code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
        },
    )?;

    buffer_close_by_ids_impl(cx, &[doc_id], false)
}

pub(super) fn write_quit(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    write_impl(
        cx,
        args.first(),
        WriteOptions {
            force: false,
            auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
            code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
        },
    )?;
    cx.block_try_flush_writes()?;
    quit(cx, Args::default(), event)
}

pub(super) fn force_write_quit(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    write_impl(
        cx,
        args.first(),
        WriteOptions {
            force: true,
            auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
            code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
        },
    )?;
    cx.block_try_flush_writes()?;
    force_quit(cx, Args::default(), event)
}

#[derive(Debug, Clone, Copy)]
pub struct WriteAllOptions {
    pub force: bool,
    pub write_scratch: bool,
    pub auto_format: bool,
    pub code_actions: bool,
}

/// Writes every buffer it can, then fails with why the others could not be written.
pub fn write_all_impl(
    cx: &mut compositor::Context,
    options: WriteAllOptions,
) -> anyhow::Result<()> {
    let mut errors: Vec<String> = Vec::new();
    // buffers that are not modified are brought up to date instead of overwritten
    if !options.force {
        crate::handlers::disk::check_all(cx.editor);
    }
    // the screens (hex views) write theirs
    for (screen, name) in cx.editor.unwritten_screens() {
        let Some(file) = crate::screens::file_of(cx.editor, screen) else {
            continue;
        };
        if let Err(err) = file.write_with_all(cx.editor, screen, options.force) {
            errors.push(format!("{name}: {err}"));
        }
    }
    let config = cx.editor.config();
    let saves: Vec<_> = cx
        .editor
        .documents
        .keys()
        .cloned()
        .collect::<Vec<_>>()
        .into_iter()
        .filter_map(|id| {
            let doc = doc!(cx.editor, &id);
            if !doc.is_modified() {
                return None;
            }
            if doc.path().is_none() {
                if options.write_scratch {
                    errors.push("cannot write a buffer without a filename".to_string());
                }
                return None;
            }

            // Look for a view to apply the formatting change to.
            let target_view = cx.editor.get_synced_view_id(doc.id());
            Some((id, target_view))
        })
        .collect();

    let mut written = Vec::with_capacity(saves.len());
    for (doc_id, target_view) in saves {
        let doc = doc_mut!(cx.editor, &doc_id);
        if let Err(err) = doc.check_save(None, options.force) {
            errors.push(err.to_string());
            continue;
        }
        vortex_event::dispatch(BeforeSave {
            doc: doc_id,
            view: target_view,
            fix: options.auto_format,
            editor: cx.editor,
        });
        let doc = doc_mut!(cx.editor, &doc_id);
        let view = view_mut!(cx.editor, target_view);

        // Save an undo checkpoint for any outstanding changes.
        doc.append_changes_to_history(view);

        let auto_format = config.auto_format && options.auto_format;
        let force = options.force;

        let run_code_actions = options.code_actions
            && doc!(cx.editor, &doc_id)
                .language_config()
                .and_then(|c| c.code_actions_on_save.as_deref())
                .is_some_and(|kinds| !kinds.is_empty());

        // See `write_impl`: deferred format-or-save tail that always saves, only
        // built when there is pre-save work; otherwise a synchronous save below.
        let tail = (auto_format || run_code_actions).then(|| {
            let callback: job::Callback = Callback::Followup(Box::new(move |editor| {
                format_and_save(editor, doc_id, target_view, None, force, auto_format)
            }));
            Job::with_callback(async { Ok(callback) }).wait_before_exiting()
        });

        let job = if run_code_actions {
            code_actions_on_save(cx, doc_id, tail)
        } else {
            tail
        };

        if let Some(job) = job {
            cx.jobs.add(job);
        } else if let Err(err) = cx.editor.save::<PathBuf>(doc_id, None, force) {
            errors.push(err.to_string());
            continue;
        }
        written.push(doc_id);
    }

    if errors.is_empty() {
        return Ok(());
    }
    let errors = errors.join("; ");
    // the buffers that are written say so later, which would hide the error
    for doc_id in written {
        cx.editor.saving.say_error(doc_id, errors.clone());
    }
    bail!(errors)
}

pub(super) fn write_all(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    write_all_impl(
        cx,
        WriteAllOptions {
            force: false,
            write_scratch: true,
            auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
            code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
        },
    )
}

pub(super) fn force_write_all(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }

    write_all_impl(
        cx,
        WriteAllOptions {
            force: true,
            write_scratch: true,
            auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
            code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
        },
    )
}

pub(super) fn write_all_quit(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    write_all_impl(
        cx,
        WriteAllOptions {
            force: false,
            write_scratch: true,
            auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
            code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
        },
    )?;
    quit_all_impl(cx, false)
}

pub(super) fn force_write_all_quit(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    if event != PromptEvent::Validate {
        return Ok(());
    }
    let _ = write_all_impl(
        cx,
        WriteAllOptions {
            force: true,
            write_scratch: true,
            auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
            code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
        },
    );
    quit_all_impl(cx, true)
}

/// Update the [`Document`] if it has been modified.
pub(super) fn update(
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
            None,
            WriteOptions {
                force: false,
                auto_format: !args.has_flag(WRITE_NO_FORMAT_FLAG.name),
                code_actions: !args.has_flag(WRITE_NO_CODE_ACTIONS_FLAG.name),
            },
        )
    } else {
        Ok(())
    }
}
