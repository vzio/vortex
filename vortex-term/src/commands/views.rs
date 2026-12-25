//! Opening Vortex's views and pickers: markdown, codex, folio, history, bookmarks, backlinks, git
//! diff, commits, line history and symbols.

use super::*;

/// `:yank-diagnostic` on a key: to the clipboard, or to the register typed before.
pub(super) fn yank_diagnostic(cx: &mut Context) {
    let reg = cx.register.unwrap_or('+');
    if let Err(err) = typed::yank_diagnostic_impl(cx.editor, reg) {
        cx.editor.set_error(err.to_string());
    }
}

//

/// `V`: the Markdown render mode of the buffer, or back to its source (the render mode takes this
/// command over while it is up).
pub(super) fn markdown_view(cx: &mut Context) {
    crate::markdown_view::toggle(cx.editor);
}

/// `V`: Codex at the buffer's file; the render mode on a Markdown buffer.
pub(super) fn codex_view(cx: &mut Context) {
    if let Err(error) = crate::codex::view(cx.editor) {
        cx.editor.set_error(error.to_string());
    }
}

/// `Space V`: Codex at the buffer's file's folder.
pub(super) fn codex_folder(cx: &mut Context) {
    if let Err(error) = crate::codex::folder(cx.editor) {
        cx.editor.set_error(error.to_string());
    }
}

/// `space o`: the diagram block of the Folio document under the cursor, shown in the Folio window
/// and bound to it (see docs/guide/codex/folio-documents.md).
pub(super) fn folio_load(cx: &mut Context) {
    if let Err(error) = crate::folios::commands::load(cx.editor) {
        cx.editor.set_error(error.to_string());
    }
}

/// `space x`: runs the shell block under the cursor of a Folio document, or the selected lines of
/// it; never more than that one block.
pub(super) fn folio_run(cx: &mut Context) {
    if let Some(ask) = crate::folios::runs::run_focused(cx.editor) {
        cx.push_layer(Box::new(crate::folios::runs::question(ask)));
    }
}

/// `C-w V`: the page of the Markdown buffer in a split beside its source.
pub(super) fn markdown_view_vsplit(cx: &mut Context) {
    if !crate::markdown_view::is_markdown(doc!(cx.editor)) {
        cx.editor.set_error("Not a Markdown buffer");
        return;
    }
    split(cx.editor, Action::VerticalSplit);
    crate::markdown_view::open(cx.editor, crate::markdown_view::Start::Source);
}

pub(super) fn history_toggle(cx: &mut Context) {
    crate::history::toggle(cx);
}

pub(super) fn history_back(cx: &mut Context) {
    crate::history::back(cx);
}

pub(super) fn history_forward(cx: &mut Context) {
    crate::history::forward(cx);
}

pub(super) fn backlinks_picker(cx: &mut Context) {
    crate::markdown_links::scan::backlinks_picker(cx);
}

pub(super) fn history_picker(cx: &mut Context) {
    crate::history::history_picker(cx);
}

pub(super) fn toggle_bookmark(cx: &mut Context) {
    crate::history::toggle_bookmark(cx);
}

pub(super) fn next_bookmark(cx: &mut Context) {
    crate::history::next_bookmark(cx);
}

pub(super) fn prev_bookmark(cx: &mut Context) {
    crate::history::prev_bookmark(cx);
}

pub(super) fn bookmark_picker(cx: &mut Context) {
    crate::history::bookmark_picker(cx);
}

pub(super) fn git_diff_view(cx: &mut Context) {
    cx.callback.push(Box::new(|compositor, cx| {
        diff_view::open_current(cx.editor, compositor, false)
    }));
}

/// `C-w =`: the diff of the current file in a split beside it.
pub(super) fn git_diff_view_vsplit(cx: &mut Context) {
    cx.callback.push(Box::new(|compositor, cx| {
        diff_view::open_current(cx.editor, compositor, true)
    }));
}

pub(super) fn commit_picker(cx: &mut Context) {
    if let Some(picker) = git_log::commit_picker(cx.editor) {
        cx.push_layer(Box::new(overlaid(picker)));
    }
}

pub(super) fn line_history(cx: &mut Context) {
    if let Some(place) = crate::screens::place(cx.editor) {
        return line_history::open_place(cx.editor, cx.jobs, place);
    }
    if let Some(picker) = line_history::open(cx.editor) {
        cx.push_layer(Box::new(overlaid(picker)));
    }
}

pub(super) fn lsp_or_syntax_symbol_picker(cx: &mut Context) {
    let doc = doc!(cx.editor);

    if doc
        .language_servers_with_feature(LanguageServerFeature::DocumentSymbols)
        .next()
        .is_some()
    {
        lsp::symbol_picker(cx);
    } else if doc.syntax().is_some() {
        syntax_symbol_picker(cx);
    } else {
        cx.editor
            .set_error("No language server supporting document symbols or syntax info available");
    }
}

pub(super) fn lsp_or_syntax_workspace_symbol_picker(cx: &mut Context) {
    let doc = doc!(cx.editor);

    if doc
        .language_servers_with_feature(LanguageServerFeature::WorkspaceSymbols)
        .next()
        .is_some()
    {
        lsp::workspace_symbol_picker(cx);
    } else {
        syntax_workspace_symbol_picker(cx);
    }
}
