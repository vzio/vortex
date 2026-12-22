//! Entering and leaving the modes: insert, append, normal and select mode.

use super::*;

/// Enters insert mode: every command that does goes through here, before it changes anything,
/// and stops when it returns `false`. A past version (this fork) refuses it, saying why in the
/// status line: the mode stays, nothing is edited, and a playing macro stops there, as it would
/// on a typo it can't take back.
#[must_use]
pub(super) fn enter_insert_mode(cx: &mut Context) -> bool {
    if crate::past::refuses_insert(cx.editor) {
        if let Some(playback) = cx.editor.macros.playback.as_mut() {
            playback.queue.clear();
        }
        return false;
    }
    cx.editor.mode = Mode::Insert;
    true
}

// inserts at the start of each selection
pub(super) fn insert_mode(cx: &mut Context) {
    if !enter_insert_mode(cx) {
        return;
    }
    let (view, doc) = current!(cx.editor);

    log::trace!(
        "entering insert mode with sel: {:?}, text: {:?}",
        doc.selection(view.id),
        doc.text().to_string()
    );

    let selection = doc
        .selection(view.id)
        .clone()
        .transform(|range| Range::new(range.to(), range.from()));

    doc.set_selection(view.id, selection);
}

// inserts at the end of each selection
pub(super) fn append_mode(cx: &mut Context) {
    if !enter_insert_mode(cx) {
        return;
    }
    let (view, doc) = current!(cx.editor);
    doc.restore_cursor = true;
    let text = doc.text().slice(..);

    // Make sure there's room at the end of the document if the last
    // selection butts up against it.
    // a line break is a space you can see (this fork): a range that ends on one appends at the
    // end of its line, after a space that leaving insert mode takes back if no text follows it
    let ends: SmallVec<[Option<LineBreakEnd>; 1]> = doc
        .selection(view.id)
        .iter()
        .map(|range| after_line_break(text, range))
        .collect();
    if ends.iter().any(|end| end.is_some_and(|end| end.space)) {
        let spaces: Vec<usize> = ends
            .iter()
            .flatten()
            .filter(|end| end.space)
            .map(|end| end.pos)
            .collect();
        let transaction = Transaction::change(
            doc.text(),
            spaces
                .iter()
                .map(|&pos| (pos, pos, Some(Tendril::from(" ")))),
        );
        let changes = transaction.changes().clone();
        let selection = doc.selection(view.id).clone();
        doc.apply(&transaction, view.id);
        // the ranges as they were, now around their spaces
        let ranges: SmallVec<[Range; 1]> = selection
            .iter()
            .map(|range| {
                Range::new(
                    changes.map_pos(range.from(), Assoc::Before),
                    changes.map_pos(range.to(), Assoc::After),
                )
            })
            .collect();
        doc.set_selection(view.id, Selection::new(ranges, selection.primary_index()));
        doc.set_line_end_spaces(Some(LineEndSpaces {
            positions: spaces
                .iter()
                .map(|&pos| changes.map_pos(pos, Assoc::Before))
                .collect(),
            version: doc.version(),
        }));
    } else {
        doc.set_line_end_spaces(None);
    }
    let text = doc.text().slice(..);

    // Make sure there's room at the end of the document if the last
    // selection butts up against it (and doesn't end on a line break).
    let end = text.len_chars();
    let last_range = doc
        .selection(view.id)
        .iter()
        .last()
        .expect("selection should always have at least one range");
    if !last_range.is_empty() && last_range.to() == end && ends.last().is_some_and(Option::is_none)
    {
        let transaction = Transaction::change(
            doc.text(),
            [(end, end, Some(doc.line_ending.as_str().into()))].into_iter(),
        );
        doc.apply(&transaction, view.id);
    }

    let text = doc.text().slice(..);
    let selection = doc.selection(view.id).clone();
    let ranges: SmallVec<[Range; 1]> = selection
        .iter()
        .zip(&ends)
        .map(|(range, end)| match end {
            // typing goes right before the break
            Some(_) => Range::new(range.from(), range.to()),
            None => Range::new(
                range.from(),
                graphemes::next_grapheme_boundary(text, range.to()),
            ),
        })
        .collect();
    doc.set_selection(view.id, Selection::new(ranges, selection.primary_index()));
}

/// The end of a range that ends on a line break: see [`after_line_break`].
#[derive(Clone, Copy)]
pub(crate) struct LineBreakEnd {
    /// The end of the line's text, right before the break.
    pub pos: usize,
    /// Whether text put after the break goes after a space first: not on an empty line, nor
    /// after a line that already ends in a space or a tab.
    pub space: bool,
}

/// A line break is a space you can see (this fork): text put after a range that ends on one
/// (the cursor on a line's end, a line selected with `x`) goes at the end of that line, after
/// a space, never at the start of the next line.
pub(crate) fn after_line_break(text: RopeSlice, range: &Range) -> Option<LineBreakEnd> {
    let to = range.to();
    if to <= range.from() || !char_is_line_ending(text.char(to - 1)) {
        return None;
    }
    let line = text.char_to_line(to - 1);
    let pos = line_end_char_index(&text, line);
    let start = text.line_to_char(line);
    let space = pos > start && !matches!(text.char(pos - 1), ' ' | '\t');
    Some(LineBreakEnd { pos, space })
}

/// Fallback position to use for [`insert_with_indent`].
pub(super) enum IndentFallbackPos {
    LineStart,
    LineEnd,
}

// `I` inserts at the first nonwhitespace character of each line with a selection.
// If the line is empty, automatically indent.
pub(super) fn insert_at_line_start(cx: &mut Context) {
    insert_with_indent(cx, IndentFallbackPos::LineStart);
}

// `A` inserts at the end of each line with a selection.
// If the line is empty, automatically indent.
pub(super) fn insert_at_line_end(cx: &mut Context) {
    insert_with_indent(cx, IndentFallbackPos::LineEnd);
}

// Enter insert mode and auto-indent the current line if it is empty.
// If the line is not empty, move the cursor to the specified fallback position.
pub(super) fn insert_with_indent(cx: &mut Context, cursor_fallback: IndentFallbackPos) {
    let was_select_mode = cx.editor.mode == Mode::Select;
    if !enter_insert_mode(cx) {
        return;
    }

    let (view, doc) = current!(cx.editor);
    let loader = cx.editor.syn_loader.load();

    let text = doc.text().slice(..);
    let contents = doc.text();
    let selection = doc.selection(view.id);

    let syntax = doc.syntax();
    let tab_width = doc.tab_width();

    let mut ranges = SmallVec::with_capacity(selection.len());
    let mut offs = 0;

    let mut transaction = Transaction::change_by_selection(contents, selection, |range| {
        let cursor_line = range.cursor_line(text);
        let cursor_line_start = text.line_to_char(cursor_line);

        if line_end_char_index(&text, cursor_line) == cursor_line_start {
            // line is empty => auto indent
            let line_end_index = cursor_line_start;

            let indent = indent::indent_for_newline(
                &loader,
                syntax,
                &doc.config.load().indent_heuristic,
                &doc.indent_style,
                tab_width,
                text,
                cursor_line,
                line_end_index,
                cursor_line,
            );

            // calculate new selection ranges
            let pos = offs + cursor_line_start;
            let indent_width = indent.chars().count();
            ranges.push(Range::point(pos + indent_width));
            offs += indent_width;

            (line_end_index, line_end_index, Some(indent.into()))
        } else {
            // move cursor to the fallback position
            let pos = match cursor_fallback {
                IndentFallbackPos::LineStart => text
                    .line(cursor_line)
                    .first_non_whitespace_char()
                    .map(|ws_offset| ws_offset + cursor_line_start)
                    .unwrap_or(cursor_line_start),
                IndentFallbackPos::LineEnd => line_end_char_index(&text, cursor_line),
            };

            ranges.push(range.put_cursor(text, pos + offs, was_select_mode));

            (cursor_line_start, cursor_line_start, None)
        }
    });

    transaction = transaction.with_selection(Selection::new(ranges, selection.primary_index()));
    doc.apply(&transaction, view.id);
}

// Creates an LspCallback that waits for formatting changes to be computed. When they're done,
// it applies them, but only if the doc hasn't changed.
//
// TODO: provide some way to cancel this, probably as part of a more general job cancellation
// scheme
pub(super) async fn make_format_callback(
    doc_id: DocumentId,
    doc_version: i32,
    view_id: ViewId,
    format: impl Future<Output = Result<Transaction, FormatterError>> + Send + 'static,
    write: Option<(Option<PathBuf>, bool)>,
) -> anyhow::Result<job::Callback> {
    let format = format.await;

    let call: job::Callback = Callback::Editor(Box::new(move |editor| {
        if !editor.documents.contains_key(&doc_id) || !editor.tree.contains(view_id) {
            return;
        }

        let scrolloff = editor.config().scrolloff;
        let doc = doc_mut!(editor, &doc_id);
        let view = view_mut!(editor, view_id);

        match format {
            Ok(format) => {
                if doc.version() == doc_version {
                    doc.apply(&format, view.id);
                    doc.append_changes_to_history(view);
                    doc.detect_indent_and_line_ending();
                    view.ensure_cursor_in_view(doc, scrolloff);
                } else {
                    log::info!("discarded formatting changes because the document changed");
                }
            }
            Err(err) => {
                log::info!("failed to format '{}': {err}", doc.display_name());
                // Markdown (this fork): the built-in table alignment instead
                let id = doc.id();
                let why = crate::markdown_writing::format::Why::Failed;
                match crate::markdown_writing::format::fall_back(editor, id, view_id, why) {
                    Some(note) if write.is_some() => {
                        editor.saving.note(id, note);
                    }
                    Some(note) => {
                        editor.set_error(format!("{note} ({err})"));
                        return;
                    }
                    None if write.is_none() => {
                        editor.set_error(err.to_string());
                        return;
                    }
                    None => {}
                }
            }
        }

        if let Some((path, force)) = write {
            let id = doc_id;
            if let Err(err) = editor.save(id, path, force) {
                editor.saving.forget_note(id);
                editor.set_error(format!("Error saving: {}", err));
            }
        }
    }));

    Ok(call)
}

pub(super) fn normal_mode(cx: &mut Context) {
    cx.editor.enter_normal_mode();
}

pub(super) fn select_mode(cx: &mut Context) {
    let (view, doc) = current!(cx.editor);
    let text = doc.text().slice(..);

    // Make sure end-of-document selections are also 1-width.
    // (With the exception of being in an empty document, of course.)
    let selection = doc.selection(view.id).clone().transform(|range| {
        if range.is_empty() && range.head == text.len_chars() {
            Range::new(
                graphemes::prev_grapheme_boundary(text, range.anchor),
                range.head,
            )
        } else {
            range
        }
    });
    doc.set_selection(view.id, selection);

    cx.editor.mode = Mode::Select;
}

pub(super) fn exit_select_mode(cx: &mut Context) {
    if cx.editor.mode == Mode::Select {
        cx.editor.mode = Mode::Normal;
    }
}

pub fn completion(cx: &mut Context) {
    let (view, doc) = current!(cx.editor);
    let range = doc.selection(view.id).primary();
    let text = doc.text().slice(..);
    let cursor = range.cursor(text);

    cx.editor
        .handlers
        .trigger_completions(cursor, doc.id(), view.id);
}
