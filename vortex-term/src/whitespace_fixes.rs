//! The whitespace fixes of a save (this fork): trimming trailing whitespace, trimming extra final
//! newlines and inserting a missing final newline, each when the config or `.editorconfig` asks
//! for it.
//!
//! They never touch lines you didn't edit: in a file git tracks, trailing whitespace is trimmed
//! only on the lines that differ from `HEAD` (the new side of the gutter's hunks), and the
//! final-newline fixes apply only when the end of the file differs from `HEAD`. A file not in
//! `HEAD`, or outside git, is all yours: the whole file. `editor.whitespace-fixes = "whole-file"`
//! brings back whole-file fixes, and `:w --no-format` skips them all.
//!
//! The diff is the gutter's when it is of the text being saved, else computed here in memory
//! against the same base ([`DiffHandle::changed_lines`]): a stale diff never decides what is
//! trimmed. There is no git call and no disk read on save.

use std::ops::Range;

use vortex_core::{line_ending, Rope, RopeSlice, Selection, Transaction};
use vortex_stdx::rope::RopeSliceExt;
use vortex_vcs::DiffHandle;
use vortex_view::{doc_mut, editor::WhitespaceFixes, Document, ViewId};

use crate::events::BeforeSave;

/// Where the fixes apply.
enum Scope {
    WholeFile,
    /// The changed lines (indices of the text being saved), and whether the end of the file
    /// differs from the base.
    Changed {
        lines: Vec<Range<u32>>,
        end: bool,
    },
}

pub(crate) fn before_save(event: &mut BeforeSave) {
    let config = event.editor.config();
    let doc = doc_mut!(event.editor, &event.doc);
    fix(doc, event.view, &config, event.fix);
}

/// Runs the whitespace fixes the config and `.editorconfig` ask for on `doc`, where they apply.
/// `asked` is false for `--no-format`: write exactly what you see.
fn fix(doc: &mut Document, view_id: ViewId, config: &vortex_view::editor::Config, asked: bool) {
    let trim_whitespace = doc.trim_trailing_whitespace();
    let trim_newlines = config.trim_final_newlines;
    let insert_newline = doc.insert_final_newline();
    if !asked || !(trim_whitespace || trim_newlines || insert_newline) {
        return;
    }
    let scope = match (config.whitespace_fixes, doc.diff_handle()) {
        (WhitespaceFixes::WholeFile, _) | (WhitespaceFixes::ChangedLines, None) => Scope::WholeFile,
        (WhitespaceFixes::ChangedLines, Some(diff)) => match scope_of(diff, doc.text()) {
            Some(scope) => scope,
            // too large to diff: which lines changed is unknown, so none is fixed
            None => return,
        },
    };
    let (lines, end) = match &scope {
        Scope::WholeFile => (None, true),
        Scope::Changed { lines, end } => (Some(lines.as_slice()), *end),
    };
    if trim_whitespace {
        trim_trailing_whitespace(doc, view_id, lines);
    }
    if end && trim_newlines {
        trim_final_newlines(doc, view_id);
    }
    if end && insert_newline {
        insert_final_newline(doc, view_id);
    }
}

fn scope_of(diff: &DiffHandle, text: &Rope) -> Option<Scope> {
    let lines = diff.changed_lines(text)?;
    let end = tail(diff.diff_base().slice(..)) != tail(text.slice(..));
    Some(Scope::Changed { lines, end })
}

/// The end of a text: its last line with text, and the line endings after it.
fn tail(text: RopeSlice) -> RopeSlice {
    let mut content_end = text.len_chars();
    while let Some(ending) = line_ending::get_line_ending(&text.slice(..content_end)) {
        content_end -= ending.len_chars();
    }
    let start = text.line_to_char(text.char_to_line(content_end));
    text.slice(start..)
}

/// Trims the whitespace before the line endings of `lines` (all of them when `None`).
fn trim_trailing_whitespace(doc: &mut Document, view_id: ViewId, lines: Option<&[Range<u32>]>) {
    let text = doc.text();
    let trim = |line: usize| {
        let slice = text.line(line);
        let start = text.line_to_char(line);
        let line_end_len_chars = line_ending::get_line_ending(&slice)
            .map(|le| le.len_chars())
            .unwrap_or_default();
        // after the last non-whitespace character, or the line's start if it is all whitespace
        let first_trailing_whitespace =
            start + slice.last_non_whitespace_char().map_or(0, |idx| idx + 1);
        let line_end = start + slice.len_chars() - line_end_len_chars;
        (first_trailing_whitespace < line_end).then_some((first_trailing_whitespace, line_end))
    };
    let len_lines = text.len_lines();
    let deletions: Vec<(usize, usize)> = match lines {
        None => (0..len_lines).filter_map(trim).collect(),
        Some(ranges) => ranges
            .iter()
            .flat_map(|range| range.start as usize..(range.end as usize).min(len_lines))
            .filter_map(trim)
            .collect(),
    };
    if deletions.is_empty() {
        return;
    }
    let transaction = Transaction::delete(text, deletions.into_iter());
    doc.apply(&transaction, view_id);
}

/// Trims any extra line endings after the final one.
fn trim_final_newlines(doc: &mut Document, view_id: ViewId) {
    let rope = doc.text();
    let mut text = rope.slice(..);
    let mut total_char_len = 0;
    let mut final_char_len = 0;
    while let Some(line_ending) = line_ending::get_line_ending(&text) {
        total_char_len += line_ending.len_chars();
        final_char_len = line_ending.len_chars();
        text = text.slice(..text.len_chars() - line_ending.len_chars());
    }
    let chars_to_delete = total_char_len - final_char_len;
    if chars_to_delete != 0 {
        let transaction = Transaction::delete(
            rope,
            [(rope.len_chars() - chars_to_delete, rope.len_chars())].into_iter(),
        );
        doc.apply(&transaction, view_id);
    }
}

/// Ends the document with a line ending.
fn insert_final_newline(doc: &mut Document, view_id: ViewId) {
    let text = doc.text();
    if text.len_chars() > 0 && line_ending::get_line_ending(&text.slice(..)).is_none() {
        let eof = Selection::point(text.len_chars());
        let insert = Transaction::insert(text, &eof, doc.line_ending.as_str().into());
        doc.apply(&insert, view_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tail_is_the_last_line_with_text_and_the_line_endings_after_it() {
        let tail = |s: &str| tail(Rope::from_str(s).slice(..)).to_string();
        assert_eq!(tail("a\nb\n"), "b\n");
        assert_eq!(tail("a\nb"), "b");
        assert_eq!(tail("a\nb\n\n\n"), "b\n\n\n");
        assert_eq!(tail("\n\n"), "\n\n");
        assert_eq!(tail(""), "");
        assert_eq!(tail("a\r\nb\r\n"), "b\r\n");
    }

    use std::sync::Arc;

    use arc_swap::ArcSwap;
    use vortex_core::syntax;
    use vortex_view::{editor::Config, graphics::Rect, DocumentId, View};

    const BASE: &str = "one  \ntwo  \nthree  \nfour  \n";

    fn config() -> Config {
        Config {
            trim_trailing_whitespace: true,
            ..Default::default()
        }
    }

    /// A document of `text` with `BASE` as its diff base, and the view it is in.
    fn document(text: &str) -> (Document, ViewId) {
        let mut doc = Document::from(
            Rope::from_str(text),
            None,
            Arc::new(ArcSwap::from_pointee(config())),
            Arc::new(ArcSwap::from_pointee(syntax::Loader::default())),
        );
        let mut view = View::new(DocumentId::default(), Default::default());
        view.area = Rect::new(0, 0, 40, 10);
        doc.ensure_view_init(view.id);
        doc.set_diff_base(BASE.as_bytes().to_vec());
        (doc, view.id)
    }

    /// Appends `x` to the end of the line `line`.
    fn append(doc: &mut Document, view_id: ViewId, line: usize, x: &str) {
        let text = doc.text();
        // before the line ending, after the trailing whitespace
        let end = text.line_to_char(line + 1) - 1;
        let transaction = Transaction::insert(text, &Selection::point(end), x.into());
        doc.apply(&transaction, view_id);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_stale_diff_never_decides_what_is_trimmed() {
        // nothing is awaited: the worker never runs, its diff is the empty default
        let (mut doc, view_id) = document(BASE);
        append(&mut doc, view_id, 2, "!");
        assert_eq!(doc.text().to_string(), "one  \ntwo  \nthree  !\nfour  \n");
        assert_ne!(*doc.diff_handle().unwrap().load().doc(), *doc.text());

        fix(&mut doc, view_id, &config(), true);
        // only the edited line lost its trailing whitespace
        assert_eq!(doc.text().to_string(), "one  \ntwo  \nthree  !\nfour  \n");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_stale_diff_trims_the_edited_whitespace() {
        let (mut doc, view_id) = document(BASE);
        // the edit leaves whitespace after it: "two" -> "two2  " (insert before the spaces)
        let text = doc.text();
        let at = text.line_to_char(1) + 3;
        let transaction = Transaction::insert(text, &Selection::point(at), "2".into());
        doc.apply(&transaction, view_id);
        assert_ne!(*doc.diff_handle().unwrap().load().doc(), *doc.text());

        fix(&mut doc, view_id, &config(), true);
        assert_eq!(doc.text().to_string(), "one  \ntwo2\nthree  \nfour  \n");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_current_diff_is_used_as_it_is() {
        let (mut doc, view_id) = document(BASE);
        let text = doc.text();
        let at = text.line_to_char(3) + 4;
        let transaction = Transaction::insert(text, &Selection::point(at), "4".into());
        doc.apply(&transaction, view_id);
        let handle = doc.diff_handle().unwrap().clone();
        // the worker catches up with the edit
        handle.update_document(doc.text().clone(), true);
        for _ in 0..200 {
            if *handle.load().doc() == *doc.text() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(*handle.load().doc(), *doc.text());

        fix(&mut doc, view_id, &config(), true);
        assert_eq!(doc.text().to_string(), "one  \ntwo  \nthree  \nfour4\n");
    }
}
