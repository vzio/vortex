//! Broken links as diagnostics (this fork): a link of an open Markdown buffer whose file or
//! heading doesn't exist is a hint (the least severity) on the link, from the editor itself
//! ([`DiagnosticProvider::Links`], as conflicts are [`DiagnosticProvider::Conflict`]), so it
//! shows in the gutter, in `]d`/`[d` and in the diagnostics pickers like any other. `space D`
//! also lists those of the work tree's other Markdown files (see
//! [`super::scan::broken_links`]).
//!
//! - **When**: a Markdown buffer is checked when it opens and 250 ms after it stops changing,
//!   and every open one again after switching buffers (a file may have been created). Buffers
//!   that aren't Markdown are never looked at.
//! - **How**: the buffer's links are parsed again and resolved, on a background thread; the
//!   result is dropped if the buffer changed meanwhile (the next check comes). Resolving is cheap
//!   and reuses what it can: a normal link is a look at one path; a wiki link a look in the names
//!   of the work tree, listed once (and again only for a name not found, at most every 5
//!   seconds); a heading of another file comes from its buffer if it is open, else from the file,
//!   read again only when it changed. Nothing scans the files' contents.
//! - Web links are never checked: no network.

use std::{collections::HashMap, collections::HashSet, path::Path, time::Duration};

use tokio::{sync::mpsc::Sender, time::Instant};
use vortex_core::{
    diagnostic::{Diagnostic, DiagnosticProvider, Range, Severity},
    Rope,
};
use vortex_event::{register_hook, send_blocking};
use vortex_view::{
    events::{DocumentDidChange, DocumentDidOpen, DocumentFocusLost},
    DocumentId, Editor,
};

use super::{
    parse::{self, Kind},
    resolve::{self, Cache, NameSource, Open},
};
use crate::{job, markdown_view::is_markdown};

/// How long a buffer stays unchanged before it is checked.
const DEBOUNCE: Duration = Duration::from_millis(250);

/// A wiki link whose name isn't found lists the work tree's names again, if they are older.
pub const STALE_NAMES: Duration = Duration::from_secs(5);

/// The diagnostics' source, in the pickers.
pub const SOURCE: &str = "markdown";

/// Waits for Markdown buffers to stop changing, then checks them.
#[derive(Default)]
pub struct Checker {
    docs: HashSet<DocumentId>,
}

impl vortex_event::AsyncHook for Checker {
    type Event = DocumentId;

    fn handle_event(&mut self, doc: Self::Event, _timeout: Option<Instant>) -> Option<Instant> {
        self.docs.insert(doc);
        Some(Instant::now() + DEBOUNCE)
    }

    fn finish_debounce(&mut self) {
        let docs = std::mem::take(&mut self.docs);
        job::dispatch_blocking(move |editor, _compositor| {
            for doc in docs {
                check(editor, doc);
            }
        });
    }
}

pub fn register_hooks(checker: Sender<DocumentId>) {
    let opened = checker.clone();
    register_hook!(move |event: &mut DocumentDidOpen<'_>| {
        if event.editor.document(event.doc).is_some_and(is_markdown) {
            send_blocking(&opened, event.doc);
        }
        Ok(())
    });
    register_hook!(move |event: &mut DocumentDidChange<'_>| {
        if !event.ghost_transaction && is_markdown(event.doc) {
            send_blocking(&checker, event.doc.id());
        }
        Ok(())
    });
    register_hook!(move |event: &mut DocumentFocusLost<'_>| {
        check_all(event.editor);
        Ok(())
    });
}

/// Checks every open Markdown buffer again: a file may have been created or deleted (after
/// switching buffers, back from a terminal).
pub fn check_all(editor: &mut Editor) {
    let docs: Vec<DocumentId> = editor
        .documents()
        .filter(|doc| is_markdown(doc))
        .map(|doc| doc.id())
        .collect();
    for doc in docs {
        check(editor, doc);
    }
}

/// Checks the links of the buffer `doc_id` in the background, and puts what is broken in its
/// diagnostics; a buffer that is no longer Markdown loses them.
pub fn check(editor: &mut Editor, doc_id: DocumentId) {
    let Some(doc) = editor.document_mut(doc_id) else {
        return;
    };
    let provider = DiagnosticProvider::Links;
    if !is_markdown(doc) {
        if doc.diagnostics().iter().any(|d| d.provider == provider) {
            doc.replace_diagnostics([], &[], Some(&provider));
        }
        return;
    }
    let text = doc.text().clone();
    let version = doc.version();
    let path = doc.path().map(Path::to_path_buf);
    let open: Open = editor
        .documents()
        .filter_map(|doc| Some((doc.path()?.to_path_buf(), doc.text().clone())))
        .collect();
    let cache = Cache::of(editor);
    tokio::task::spawn_blocking(move || {
        let found = problems(&cache, &text, path.as_deref(), &open);
        job::dispatch_blocking(move |editor, _compositor| apply(editor, doc_id, version, found));
    });
}

/// The broken links of `text` (the buffer of `path`): their ranges in characters, and what is
/// wrong.
pub fn problems(
    cache: &Cache,
    text: &Rope,
    path: Option<&Path>,
    open: &Open,
) -> Vec<(Range, String)> {
    let string = text.to_string();
    let (_, root) = resolve::base(path);
    let names = NameSource {
        root: &root,
        stale_after: STALE_NAMES,
        cache,
    };
    // a link written several times is resolved once
    let mut seen: HashMap<(Kind, String, Option<String>), Option<String>> = HashMap::new();
    let mut own = None;
    parse::links(&string)
        .into_iter()
        .filter(|link| link.kind != Kind::Web)
        .filter_map(|link| {
            let key = (link.kind, link.target.clone(), link.anchor.clone());
            let problem = seen
                .entry(key)
                .or_insert_with(|| {
                    if link.target.is_empty() {
                        // a heading of this buffer, as it is now (saved or not, with a file or not)
                        let anchor = link.anchor.as_deref().filter(|anchor| !anchor.is_empty())?;
                        let headings = own.get_or_insert_with(|| parse::headings(&string));
                        return parse::find_heading(headings, anchor)
                            .is_none()
                            .then(|| format!("No heading #{anchor}"));
                    }
                    resolve::problem(&link, path, &names, open)
                })
                .clone()?;
            let range = Range {
                start: text.byte_to_char(link.span.start),
                end: text.byte_to_char(link.span.end),
            };
            Some((range, problem))
        })
        .collect()
}

/// Puts the broken links found in version `version` of the buffer in its diagnostics, unless it
/// changed since.
fn apply(editor: &mut Editor, doc_id: DocumentId, version: i32, found: Vec<(Range, String)>) {
    let Some(doc) = editor.document_mut(doc_id) else {
        return;
    };
    if doc.version() != version || !is_markdown(doc) {
        return;
    }
    let text = doc.text().slice(..);
    let provider = DiagnosticProvider::Links;
    let diagnostics: Vec<Diagnostic> = found
        .into_iter()
        .map(|(range, message)| Diagnostic {
            line: text.char_to_line(range.start),
            range,
            ends_at_word: false,
            starts_at_word: false,
            zero_width: range.start == range.end,
            message,
            // the least severity: a broken link never hides a real problem
            severity: Some(Severity::Hint),
            code: None,
            provider: provider.clone(),
            tags: Vec::new(),
            source: Some(SOURCE.to_string()),
            data: None,
        })
        .collect();
    let unchanged = doc
        .diagnostics()
        .iter()
        .filter(|d| d.provider == provider)
        .count()
        == 0
        && diagnostics.is_empty();
    if !unchanged {
        doc.replace_diagnostics(diagnostics, &[], Some(&provider));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buffer_without_a_file_checks_its_own_headings() {
        let text = Rope::from("# Install\n\n[ok](#install) [bad](#nope) [[#install]]\n");
        let found: Vec<String> = problems(&Cache::default(), &text, None, &Open::new())
            .into_iter()
            .map(|(range, message)| format!("{}: {message}", text.slice(range.start..range.end)))
            .collect();
        assert_eq!(found, ["[bad](#nope): No heading #nope"]);
    }

    #[test]
    fn the_ranges_are_the_links_in_characters() {
        let text = Rope::from("é ü [x](missing.md)\n");
        let found = problems(&Cache::default(), &text, None, &Open::new());
        assert_eq!(found.len(), 1);
        let (range, _) = &found[0];
        assert_eq!(
            text.slice(range.start..range.end).to_string(),
            "[x](missing.md)"
        );
    }
}
