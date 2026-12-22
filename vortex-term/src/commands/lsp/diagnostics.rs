//! The diagnostics pickers of the document and of the workspace.

use super::*;
use crate::commands::{Context, Editor};
use crate::ui;
use crate::ui::overlay::overlaid;
use crate::ui::Picker;
use tui::text::Span;
use vortex_core::diagnostic::{DiagnosticProvider, Severity};
use vortex_core::Uri;
use vortex_lsp::lsp::{DiagnosticSeverity, NumberOrString};
use vortex_lsp::util::range_to_lsp_range;
use vortex_lsp::{lsp, OffsetEncoding};
use vortex_stdx::path;
use vortex_view::theme::Style;
use vortex_view::Document;

struct DiagnosticStyles {
    hint: Style,
    info: Style,
    warning: Style,
    error: Style,
    conflict: Style,
}

struct PickerDiagnostic {
    location: Location,
    diag: lsp::Diagnostic,
    /// The severity, which a conflict (this fork) can't have in `diag`.
    severity: Option<Severity>,
}

fn lsp_severity(severity: Option<DiagnosticSeverity>) -> Option<Severity> {
    match severity? {
        DiagnosticSeverity::ERROR => Some(Severity::Error),
        DiagnosticSeverity::WARNING => Some(Severity::Warning),
        DiagnosticSeverity::INFORMATION => Some(Severity::Info),
        DiagnosticSeverity::HINT => Some(Severity::Hint),
        _ => None,
    }
}

/// A git merge conflict block (this fork) as a picker row, from `start` to `end` in `uri`.
fn conflict_row(
    uri: Uri,
    start: lsp::Position,
    end: lsp::Position,
    message: String,
) -> PickerDiagnostic {
    own_row(uri, start, end, message, "git", Severity::Conflict)
}

/// A diagnostic of the editor's own (this fork: a conflict block, a broken link) as a picker row.
fn own_row(
    uri: Uri,
    start: lsp::Position,
    end: lsp::Position,
    message: String,
    source: &str,
    severity: Severity,
) -> PickerDiagnostic {
    let range = lsp::Range { start, end };
    PickerDiagnostic {
        location: Location {
            uri,
            range,
            offset_encoding: OffsetEncoding::Utf32,
        },
        diag: lsp::Diagnostic {
            range,
            source: Some(source.to_string()),
            message,
            ..Default::default()
        },
        severity: Some(severity),
    }
}

/// The diagnostics of `provider` (the editor's own) in a document, as they are now.
fn doc_own_rows(doc: &Document, provider: DiagnosticProvider) -> Vec<PickerDiagnostic> {
    let Some(uri) = doc.uri() else {
        return Vec::new();
    };
    doc.diagnostics()
        .iter()
        .filter(|diag| diag.provider == provider)
        .map(|diag| {
            let range = vortex_core::Range::new(diag.range.start, diag.range.end);
            let range = range_to_lsp_range(doc.text(), range, OffsetEncoding::Utf32);
            own_row(
                uri.clone(),
                range.start,
                range.end,
                diag.message.clone(),
                diag.source.as_deref().unwrap_or_default(),
                diag.severity(),
            )
        })
        .collect()
}

/// The conflict blocks of a document, as they are now.
fn doc_conflict_rows(doc: &Document) -> Vec<PickerDiagnostic> {
    doc_own_rows(doc, DiagnosticProvider::Conflict)
}

/// The editor's own diagnostics of a document: its conflicts and broken links.
fn doc_editor_rows(doc: &Document) -> Vec<PickerDiagnostic> {
    let mut rows = doc_conflict_rows(doc);
    rows.extend(doc_own_rows(doc, DiagnosticProvider::Links));
    rows
}

/// The conflict blocks of all the unmerged files: as the document is now for an open file, as
/// on disk for the others.
fn workspace_conflict_rows(editor: &Editor) -> Vec<PickerDiagnostic> {
    let mut rows = Vec::new();
    for (path, blocks) in crate::handlers::conflicts::files(editor) {
        if let Some(doc) = editor.document_by_path(path) {
            rows.extend(doc_conflict_rows(doc));
            continue;
        }
        let uri = Uri::from(path.clone());
        rows.extend(blocks.iter().map(|block| {
            let start = lsp::Position::new(*block.lines.start() as u32, 0);
            // to the end of the `>>>>>>>` line: the character is capped to the line's length
            let end = lsp::Position::new(*block.lines.end() as u32, u32::MAX);
            conflict_row(uri.clone(), start, end, block.message())
        }));
    }
    // the broken links of the open Markdown buffers
    for doc in editor.documents() {
        rows.extend(doc_own_rows(doc, DiagnosticProvider::Links));
    }
    rows
}

#[derive(Copy, Clone, PartialEq)]
enum DiagnosticsFormat {
    ShowSourcePath,
    HideSourcePath,
}

type DiagnosticsPicker = Picker<PickerDiagnostic, DiagnosticStyles>;

fn diag_picker(
    cx: &Context,
    diagnostics: impl IntoIterator<Item = (Uri, Vec<(lsp::Diagnostic, DiagnosticProvider)>)>,
    conflicts: Vec<PickerDiagnostic>,
    format: DiagnosticsFormat,
) -> DiagnosticsPicker {
    // TODO: drop current_path comparison and instead use workspace: bool flag?

    // flatten the map to a vec of (url, diag) pairs
    let mut flat_diag = conflicts;
    for (uri, diags) in diagnostics {
        flat_diag.reserve(diags.len());

        for (diag, provider) in diags {
            if let Some(ls) = provider
                .language_server_id()
                .and_then(|id| cx.editor.language_server_by_id(id))
            {
                flat_diag.push(PickerDiagnostic {
                    location: Location {
                        uri: uri.clone(),
                        range: diag.range,
                        offset_encoding: ls.offset_encoding(),
                    },
                    severity: lsp_severity(diag.severity),
                    diag,
                });
            }
        }
    }

    // the most severe first: conflicts, then errors (a stable sort keeps the files' order)
    flat_diag.sort_by_key(|item| std::cmp::Reverse(item.severity.unwrap_or(Severity::Hint)));

    let styles = DiagnosticStyles {
        hint: cx.editor.theme.get("hint"),
        info: cx.editor.theme.get("info"),
        warning: cx.editor.theme.get("warning"),
        error: cx.editor.theme.get("error"),
        conflict: cx.editor.theme.get_or("conflict", "error"),
    };

    let mut columns = vec![
        ui::PickerColumn::new(
            "severity",
            |item: &PickerDiagnostic, styles: &DiagnosticStyles| {
                match item.severity {
                    Some(Severity::Hint) => Span::styled("HINT", styles.hint),
                    Some(Severity::Info) => Span::styled("INFO", styles.info),
                    Some(Severity::Warning) => Span::styled("WARN", styles.warning),
                    Some(Severity::Error) => Span::styled("ERROR", styles.error),
                    Some(Severity::Conflict) => Span::styled("CONFLICT", styles.conflict),
                    None => Span::raw(""),
                }
                .into()
            },
        ),
        ui::PickerColumn::new("source", |item: &PickerDiagnostic, _| {
            item.diag.source.as_deref().unwrap_or("").into()
        }),
        ui::PickerColumn::new("code", |item: &PickerDiagnostic, _| {
            match item.diag.code.as_ref() {
                Some(NumberOrString::Number(n)) => n.to_string().into(),
                Some(NumberOrString::String(s)) => s.as_str().into(),
                None => "".into(),
            }
        }),
        ui::PickerColumn::new("message", |item: &PickerDiagnostic, _| {
            item.diag.message.as_str().into()
        }),
    ];
    let mut primary_column = 3; // message

    if format == DiagnosticsFormat::ShowSourcePath {
        columns.insert(
            // between message code and message
            3,
            ui::PickerColumn::new("path", |item: &PickerDiagnostic, _| {
                if let Some(path) = item.location.uri.as_path() {
                    path::get_truncated_path(path)
                        .to_string_lossy()
                        .to_string()
                        .into()
                } else {
                    Default::default()
                }
            }),
        );
        primary_column += 1;
    }

    Picker::new(
        columns,
        primary_column,
        flat_diag,
        styles,
        move |cx, diag, action| {
            jump_to_location(cx.editor, &diag.location, action);
            let (view, doc) = current!(cx.editor);
            view.diagnostics_handler
                .immediately_show_diagnostic(doc, view.id);
        },
    )
    .with_preview(move |_editor, diag| location_to_file_location(&diag.location))
    .truncate_start(false)
}

pub fn diagnostics_picker(cx: &mut Context) {
    let doc = doc!(cx.editor);
    if let Some(uri) = doc.uri() {
        let diagnostics = cx.editor.diagnostics.get(&uri).cloned().unwrap_or_default();
        let conflicts = doc_editor_rows(doc);
        let picker = diag_picker(
            cx,
            [(uri, diagnostics)],
            conflicts,
            DiagnosticsFormat::HideSourcePath,
        );
        cx.push_layer(Box::new(overlaid(picker)));
    }
}

/// The broken links of the work tree's Markdown files that aren't open (this fork: the open ones
/// are diagnostics of their buffers already), as hints, streamed into `space D` from a fresh scan
/// on a background thread that stops when the picker closes.
fn stream_broken_links(
    editor: &Editor,
    injector: ui::picker::Injector<PickerDiagnostic, DiagnosticStyles>,
) {
    use crate::markdown_links::{resolve, scan};
    let file = doc!(editor).path().map(std::path::Path::to_path_buf);
    let (_, root) = resolve::base(file.as_deref());
    let open = scan::open_texts(editor);
    let cache = resolve::Cache::of(editor);
    tokio::task::spawn_blocking(move || {
        scan::broken_links(&cache, &root, &open, |row| {
            if open.contains_key(&row.file) {
                return true;
            }
            let start = lsp::Position::new(row.line as u32, row.columns.0 as u32);
            let end = lsp::Position::new(row.line as u32, row.columns.1 as u32);
            let message = row.problem.unwrap_or_default();
            let item = own_row(
                Uri::from(row.file),
                start,
                end,
                message,
                crate::markdown_links::check::SOURCE,
                Severity::Hint,
            );
            injector.push(item).is_ok()
        });
    });
}

pub fn workspace_diagnostics_picker(cx: &mut Context) {
    // TODO not yet filtered by LanguageServerFeature, need to do something similar as Document::shown_diagnostics here for all open documents
    let diagnostics = cx.editor.diagnostics.clone();
    // with the conflicts of the unmerged files that aren't open, as git reports them now
    crate::handlers::conflicts::refresh_now(cx.editor);
    let conflicts = workspace_conflict_rows(cx.editor);
    let picker = diag_picker(
        cx,
        diagnostics,
        conflicts,
        DiagnosticsFormat::ShowSourcePath,
    );
    stream_broken_links(cx.editor, picker.injector());
    cx.push_layer(Box::new(overlaid(picker)));
}
