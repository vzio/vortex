//! The built-in Markdown actions of `space a`: toggle task, make a link.

use vortex_core::{Range, Rope, Selection, Transaction};
use vortex_view::{action::Action, Document, Editor, ViewId};

use super::{is_markdown, lists};
use crate::builtin_actions::{PRIORITY, SOURCE};

/// The Markdown actions that apply where the cursors are (the provider of `builtin_actions`).
pub fn actions(editor: &mut Editor) -> Vec<Action> {
    let (view, doc) = vortex_view::current_ref!(editor);
    if !is_markdown(doc) {
        return Vec::new();
    }
    let mut actions = Vec::new();
    if !tasks(doc, view.id).is_empty() {
        actions.push(Action::new("Toggle task", PRIORITY, toggle_task).with_source(SOURCE));
    }
    let selection = doc.selection(view.id);
    if link_text(doc.text(), &selection.primary()).is_some() {
        if let Some(url) = clipboard_url(editor) {
            actions.push(
                Action::new("Make a link", PRIORITY, move |editor| {
                    make_link(editor, &url)
                })
                .with_source(SOURCE),
            );
        }
    }
    actions
}

/// The task boxes on the lines of the selections: where each mark (` ` or `x`) is, and whether it
/// is checked. One per line, in order; none in code blocks or the front matter.
fn tasks(doc: &Document, view: ViewId) -> Vec<(usize, bool)> {
    let text = doc.text().slice(..);
    let mut lines: Vec<usize> = doc
        .selection(view)
        .iter()
        .flat_map(|range| {
            let (first, last) = range.line_range(text);
            first..=last
        })
        .collect();
    lines.sort_unstable();
    lines.dedup();
    lines
        .into_iter()
        .filter_map(|line| {
            let leader = lists::leader(&lists::line_text(text, line));
            let item = leader.item?;
            let checked = item.task?;
            (!lists::plain_newline(doc.syntax(), text, line))
                .then(|| (text.line_to_char(line) + item.mark, checked))
        })
        .collect()
}

/// Checks the unchecked task boxes under the selections and unchecks the checked ones.
fn toggle_task(editor: &mut Editor) {
    let (view, doc) = vortex_view::current!(editor);
    let tasks = tasks(doc, view.id);
    if tasks.is_empty() {
        return;
    }
    let transaction = Transaction::change(
        doc.text(),
        tasks.into_iter().map(|(at, checked)| {
            let mark = if checked { " " } else { "x" };
            (at, at + 1, Some(mark.into()))
        }),
    );
    doc.apply(&transaction, view.id);
    doc.append_changes_to_history(view);
}

/// The part of `range` a link would wrap: its text without the whitespace around it, when it is
/// more than a character (a cursor alone selects one).
fn link_text(text: &Rope, range: &Range) -> Option<(usize, usize)> {
    if range.len() < 2 {
        return None;
    }
    let slice = text.slice(range.from()..range.to());
    let chars: Vec<char> = slice.chars().collect();
    let start = chars.iter().position(|c| !c.is_whitespace())?;
    let end = chars.len() - chars.iter().rev().position(|c| !c.is_whitespace())?;
    Some((range.from() + start, range.from() + end))
}

/// The URL in the clipboard: the default yank register, or else the system clipboard register.
fn clipboard_url(editor: &Editor) -> Option<String> {
    let default = editor.config().default_yank_register;
    [default, '+']
        .into_iter()
        .filter_map(|register| editor.registers.first(register, editor))
        .map(|value| value.trim().to_string())
        .find(|value| is_url(value))
}

/// Whether `text` is one URL: a scheme with `//` (`https://...`), or a `mailto:` address.
fn is_url(text: &str) -> bool {
    !text.is_empty()
        && !text.chars().any(char::is_whitespace)
        && crate::markdown_view::is_web(text)
        && (text.contains("://") || text.starts_with("mailto:"))
}

/// Wraps each selection's text in a link to `url`: `[text](url)`.
fn make_link(editor: &mut Editor, url: &str) {
    let (view, doc) = vortex_view::current!(editor);
    let text = doc.text().clone();
    let selection = doc.selection(view.id).clone();
    let spans: Vec<(usize, usize)> = selection
        .iter()
        .filter_map(|range| link_text(&text, range))
        .collect();
    if spans.is_empty() {
        return;
    }
    let mut changes = Vec::new();
    for &(from, to) in &spans {
        changes.push((from, from, Some("[".into())));
        changes.push((to, to, Some(format!("]({url})").into())));
    }
    let transaction = Transaction::change(&text, changes.into_iter());
    // each selection on its link
    let mut offset = 0;
    let ranges = spans.iter().map(|&(from, to)| {
        let start = from + offset;
        offset += 3 + url.chars().count() + 1;
        Range::new(start, to + offset)
    });
    let selection = Selection::new(
        ranges.collect(),
        selection.primary_index().min(spans.len() - 1),
    );
    doc.apply(&transaction.with_selection(selection), view.id);
    doc.append_changes_to_history(view);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        for url in [
            "https://example.com/a?b=c#d",
            "mailto:a@b.c",
            "ftp://host/file",
        ] {
            assert!(is_url(url), "{url}");
        }
        for text in [
            "example.com",
            "see https://a.b",
            "notes.md",
            "c:/x",
            "",
            "a:b",
        ] {
            assert!(!is_url(text), "{text}");
        }
    }

    #[test]
    fn the_link_wraps_the_text_without_its_spaces() {
        let text = Rope::from("see the docs here\n");
        assert_eq!(link_text(&text, &Range::new(4, 13)), Some((4, 12)));
        assert_eq!(link_text(&text, &Range::new(4, 5)), None);
        assert_eq!(link_text(&text, &Range::new(3, 5)), Some((4, 5)));
        assert_eq!(link_text(&text, &Range::new(3, 4)), None);
    }
}
