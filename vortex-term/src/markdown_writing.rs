//! Markdown writing helpers (this fork): list continuation on `Enter` and `o`/`O`, the built-in
//! Markdown actions of `space a`, and the table alignment that formats on save when the
//! formatter is missing or fails. All of it only for buffers whose language is `markdown`.

pub mod actions;
pub mod format;
pub mod lists;
pub mod tables;

use vortex_core::{Rope, Transaction};
use vortex_view::Document;

/// The language whose buffers get these helpers, by the language configuration, never by the
/// file's extension.
pub const LANGUAGE: &str = "markdown";

/// Whether `doc` gets these helpers: a Markdown buffer, but not a `:practice` exercise's, whose
/// keys are counted as plain editing (an exercise may be Markdown, for its highlighting).
pub fn is_markdown(doc: &Document) -> bool {
    doc.language_name() == Some(LANGUAGE) && !crate::practice::session::is_exercise(doc.id())
}

/// `transaction` (on `text`) with the renumbering of the ordered lists its new items are in, as
/// one change, so one undo step: `new_items` are the indexes of the ranges of its selection that
/// are on a new item.
pub(crate) fn with_renumbering(
    text: &Rope,
    transaction: Transaction,
    new_items: &[usize],
) -> Transaction {
    if new_items.is_empty() {
        return transaction;
    }
    let Some(selection) = transaction.selection().cloned() else {
        return transaction;
    };
    let mut after = text.clone();
    if !transaction.apply(&mut after) {
        return transaction;
    }
    let lines: Vec<usize> = new_items
        .iter()
        .filter_map(|&i| selection.ranges().get(i))
        .map(|range| after.char_to_line(range.cursor(after.slice(..))))
        .collect();
    let changes = lists::renumber(after.slice(..), &lines);
    if changes.is_empty() {
        return transaction;
    }
    let renumbering = Transaction::change(
        &after,
        changes
            .into_iter()
            .map(|(from, to, number)| (from, to, Some(number.into()))),
    );
    let selection = selection.map(renumbering.changes());
    transaction.compose(renumbering).with_selection(selection)
}
