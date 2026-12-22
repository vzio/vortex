//! Code actions: the picker, the actions run on save and applying the edits they resolve to.

use crate::commands::{Context, Editor};
use crate::compositor::Compositor;
use crate::job::{Callback, Job};
use crate::ui::{Popup, PromptEvent};
use crate::{compositor, ui};
use futures_util::stream::FuturesUnordered;
use std::collections::{HashSet, VecDeque};
use std::fmt::Display;
use std::future::Future;
use tokio_stream::StreamExt;
use tui::text::Span;
use tui::widgets::{Cell, Row};
use vortex_core::diagnostic::Severity;
use vortex_core::syntax::config::LanguageServerFeature;
use vortex_lsp::lsp::{CodeAction, CodeActionKind, CodeActionOrCommand, CodeActionTriggerKind};
use vortex_lsp::util::{diagnostic_to_lsp_diagnostic, range_to_lsp_range};
use vortex_lsp::{lsp, LanguageServerId, OffsetEncoding};
use vortex_view::action::Action as CodeActionItem;
use vortex_view::theme::Style;
use vortex_view::{Document, DocumentId};

impl ui::menu::Item for CodeActionItem {
    /// The style of the source column.
    type Data = Style;
    fn format(&self, source: &Self::Data) -> Row<'_> {
        Row::new([
            Cell::from(self.title()),
            Cell::from(Span::styled(self.source().unwrap_or_default(), *source)),
        ])
    }
}

pub fn code_action(cx: &mut Context) {
    // the editor's own actions (this fork), merged with the language servers'
    let builtin = crate::builtin_actions::actions(cx.editor);
    let source_style = cx.editor.theme.get("ui.text.inactive");
    let (view, doc) = current!(cx.editor);

    let selection_range = doc.selection(view.id).primary();

    let mut futures: FuturesUnordered<_> =
        code_actions_for_range(doc, selection_range, None, CodeActionTriggerKind::INVOKED)
            .into_iter()
            .map(|(request, ls_id)| {
                let name = doc
                    .language_servers()
                    .find(|server| server.id() == ls_id)
                    .map(|server| server.name().to_string())
                    .unwrap_or_default();
                (request, ls_id, name)
            })
            .map(|(request, ls_id, name)| async move {
                let Some(mut actions) = request.await? else {
                    return anyhow::Ok(Vec::new());
                };

                // remove disabled code actions
                actions.retain(|action| {
                    matches!(
                        action,
                        CodeActionOrCommand::Command(_)
                            | CodeActionOrCommand::CodeAction(CodeAction { disabled: None, .. })
                    )
                });

                Ok(actions
                    .into_iter()
                    .map(|lsp_item| CodeActionItem::lsp(ls_id, lsp_item).with_source(name.clone()))
                    .collect())
            })
            .collect();

    if futures.is_empty() && builtin.is_empty() {
        // a provider's error (a broken macro file) says more
        let reported = matches!(cx.editor.get_status(), Some((_, &Severity::Error)));
        if !reported {
            cx.editor
                .set_error("No actions here: no language server offers any, nor Vortex");
        }
        return;
    }

    cx.jobs.callback(async move {
        // the built-in actions first among equals: the sort below is stable
        let mut actions = builtin;

        while let Some(output) = futures.next().await {
            match output {
                Ok(mut items) => actions.append(&mut items),
                Err(err) => log::error!("while gathering code actions: {err}"),
            }
        }

        // Sort the gathered actions into a useful order, highest priority first. See
        // `lsp_code_action_priority` for how LSP actions are ranked.
        actions.sort_by_key(|action| std::cmp::Reverse(action.priority));

        let call = move |editor: &mut Editor, compositor: &mut Compositor| {
            if actions.is_empty() {
                editor.set_error("No actions available");
                return;
            }
            let mut picker = ui::Menu::new(actions, source_style, move |editor, action, event| {
                if event != PromptEvent::Validate {
                    return;
                }
                // Always present on validate.
                action.unwrap().execute(editor);
            });
            picker.move_down(); // pre-select the first item

            let popup = Popup::new("code-action", picker)
                .with_scrollbar(false)
                .auto_close(true);

            compositor.replace_or_push("code-action", popup);
        };

        Ok(Callback::EditorCompositor(Box::new(call)))
    });
}

// Extracting this to a type alias would require boxing this future
#[allow(clippy::type_complexity)]
pub(crate) fn code_actions_for_range(
    doc: &Document,
    range: vortex_core::Range,
    only: Option<Vec<CodeActionKind>>,
    trigger_kind: CodeActionTriggerKind,
) -> Vec<(
    impl Future<Output = Result<Option<Vec<CodeActionOrCommand>>, vortex_lsp::Error>>,
    LanguageServerId,
)> {
    let mut seen_language_servers = HashSet::new();

    doc.language_servers_with_feature(LanguageServerFeature::CodeAction)
        .filter(|ls| seen_language_servers.insert(ls.id()))
        // TODO this should probably already been filtered in something like "language_servers_with_feature"
        .filter_map(|language_server| {
            let offset_encoding = language_server.offset_encoding();
            let language_server_id = language_server.id();
            let lsp_range = range_to_lsp_range(doc.text(), range, offset_encoding);
            // Filter and convert overlapping diagnostics
            let code_action_context = lsp::CodeActionContext {
                diagnostics: doc
                    .diagnostics()
                    .iter()
                    .filter(|&diag| {
                        // conflicts and broken links (this fork) are the editor's own, no
                        // server knows them
                        diag.provider.language_server_id().is_some()
                            && range.overlaps(&vortex_core::Range::new(
                                diag.range.start,
                                diag.range.end,
                            ))
                    })
                    .map(|diag| diagnostic_to_lsp_diagnostic(doc.text(), diag, offset_encoding))
                    .collect(),
                only: only.clone(),
                trigger_kind: Some(trigger_kind),
            };
            let code_action_request =
                language_server.code_actions(doc.identifier(), lsp_range, code_action_context)?;
            Some((code_action_request, language_server_id))
        })
        .collect::<Vec<_>>()
}

/// Build the job chain that runs a document's configured `code-actions-on-save`
/// kinds, in order, each against the latest document state, before running
/// `tail` (the auto-format / save job). Returns `tail` unchanged when nothing is
/// configured.
pub fn code_actions_on_save(
    cx: &compositor::Context,
    doc_id: DocumentId,
    tail: Option<Job>,
) -> Option<Job> {
    let kinds = doc!(cx.editor, &doc_id)
        .language_config()
        .and_then(|config| config.code_actions_on_save.clone());
    let Some(kinds) = kinds else {
        return tail;
    };
    let kinds: VecDeque<CodeActionKind> = kinds.into_iter().map(CodeActionKind::from).collect();
    code_action_on_save_step(doc_id, kinds, tail)
}

/// One link of the on-save chain: request the next kind's actions on the current
/// document, apply them, then recurse for the rest. Each link is built lazily (as
/// a `Followup`) so it reads the document after the previous link's edits, and
/// runs the configured kinds strictly in order.
fn code_action_on_save_step(
    doc_id: DocumentId,
    mut kinds: VecDeque<CodeActionKind>,
    tail: Option<Job>,
) -> Option<Job> {
    let Some(kind) = kinds.pop_front() else {
        // All kinds applied. Fall through to auto-format / save.
        return tail;
    };

    let build_request = move |editor: &mut Editor| -> Option<Job> {
        // The document could have been closed mid-chain
        if !editor.documents.contains_key(&doc_id) {
            return None;
        }
        let doc = doc!(editor, &doc_id);
        let version = doc.version();
        let full_range = vortex_core::Range::new(0, doc.text().len_chars());
        let Some((request, ls_id)) = code_actions_for_range(
            doc,
            full_range,
            Some(vec![kind.clone()]),
            CodeActionTriggerKind::INVOKED,
        )
        .into_iter()
        .next() else {
            // No server offers this kind for the document: skip to the next.
            return code_action_on_save_step(doc_id, kinds, tail);
        };

        let future = async move {
            let actions = request.await?;
            let resolve = move |editor: &mut Editor| -> Option<Job> {
                resolve_and_apply_code_actions_of_kind(
                    editor, doc_id, version, ls_id, kind, kinds, tail, actions,
                )
            };
            Ok(Callback::Followup(Box::new(resolve)))
        };
        Some(Job::with_callback(future).wait_before_exiting())
    };

    Some(
        Job::with_callback(async move { Ok(Callback::Followup(Box::new(build_request))) })
            .wait_before_exiting(),
    )
}

/// An action matches a requested kind when its kind equals the request or is a
/// sub-kind (`source.fixAll.eslint` matches `source.fixAll`, per the LSP kind
/// hierarchy). Actions without a kind are skipped, so a server that ignores the
/// `only` filter can't slip an unrelated action into a save.
fn code_action_kind_matches(action: &CodeAction, requested: &CodeActionKind) -> bool {
    action.kind.as_ref().is_some_and(|kind| {
        let (kind, requested) = (kind.as_str(), requested.as_str());
        kind == requested
            || (kind.starts_with(requested) && kind[requested.len()..].starts_with('.'))
    })
}

/// One matching action, in server order: an edit ready to apply, or a  future
/// resolving the action's edit off the event loop.
///
/// Keeping one ordered list preserves apply order, which matters when a kind yields
/// several edits.
type ResolveFuture =
    std::pin::Pin<Box<dyn Future<Output = Result<lsp::CodeAction, vortex_lsp::Error>> + Send>>;

enum ResolveStep {
    Ready(lsp::WorkspaceEdit),
    Resolve(ResolveFuture),
}

/// Resolve (off the event loop) and apply the actions matching `kind`, then
/// continue the on-save chain. The resolve is awaited in the returned job.
#[allow(clippy::too_many_arguments)]
fn resolve_and_apply_code_actions_of_kind(
    editor: &mut Editor,
    doc_id: DocumentId,
    version: i32,
    ls_id: LanguageServerId,
    kind: CodeActionKind,
    kinds: VecDeque<CodeActionKind>,
    tail: Option<Job>,
    actions: Option<Vec<CodeActionOrCommand>>,
) -> Option<Job> {
    // Build the matching actions, in order, while holding the language-server
    // borrow, resolving only those the server left incomplete.
    let prepared = (|| -> Option<(OffsetEncoding, Vec<ResolveStep>)> {
        let actions = actions?;
        if editor.documents.get(&doc_id)?.version() != version {
            log::debug!("code-actions-on-save: document changed, skipping {kind:?}");
            return None;
        }
        let ls = editor.language_server_by_id(ls_id)?;
        let steps = actions
            .iter()
            .filter_map(|action| match action {
                CodeActionOrCommand::CodeAction(ca) if ca.disabled.is_none() => Some(ca),
                _ => None,
            })
            .filter(|ca| code_action_kind_matches(ca, &kind))
            .filter_map(|ca| {
                // Resolve only when the server left out the edit or command.
                if ca.edit.is_none() || ca.command.is_none() {
                    if let Some(future) = ls.resolve_code_action(ca) {
                        return Some(ResolveStep::Resolve(Box::pin(future)));
                    }
                }
                ca.edit.clone().map(ResolveStep::Ready)
            })
            .collect();
        Some((ls.offset_encoding(), steps))
    })();
    let Some((offset_encoding, steps)) = prepared else {
        return code_action_on_save_step(doc_id, kinds, tail);
    };

    let future = async move {
        let mut edits = Vec::new();
        for step in steps {
            match step {
                ResolveStep::Ready(edit) => edits.push(edit),
                ResolveStep::Resolve(future) => match future.await {
                    Ok(resolved) => edits.extend(resolved.edit),
                    Err(err) => log::error!("code-actions-on-save: resolve failed: {err:?}"),
                },
            }
        }
        let apply = move |editor: &mut Editor| -> Option<Job> {
            // A plain :w runs this in the live event loop so the document can
            // change while resolving: re-check the version and skip rather than
            // applying a stale edit.
            if editor
                .documents
                .get(&doc_id)
                .is_some_and(|doc| doc.version() == version)
            {
                for edit in &edits {
                    if let Err(err) = editor.apply_workspace_edit(offset_encoding, edit) {
                        log::error!("code-actions-on-save: failed to apply edit: {err:?}");
                    }
                }
            } else {
                log::debug!("code-actions-on-save: document changed, skipping {kind:?}");
            }
            code_action_on_save_step(doc_id, kinds, tail)
        };
        Ok(Callback::Followup(Box::new(apply)))
    };
    Some(Job::with_callback(future).wait_before_exiting())
}

#[derive(Debug)]
pub struct ApplyEditError {
    pub kind: ApplyEditErrorKind,
    pub failed_change_idx: usize,
}

#[derive(Debug)]
pub enum ApplyEditErrorKind {
    DocumentChanged,
    FileNotFound,
    UnknownURISchema,
    IoError(std::io::Error),
    // TODO: check edits before applying and propagate failure
    // InvalidEdit,
}

impl Display for ApplyEditErrorKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApplyEditErrorKind::DocumentChanged => f.write_str("document has changed"),
            ApplyEditErrorKind::FileNotFound => f.write_str("file not found"),
            ApplyEditErrorKind::UnknownURISchema => f.write_str("URI schema not supported"),
            ApplyEditErrorKind::IoError(err) => f.write_str(&format!("{err}")),
        }
    }
}
