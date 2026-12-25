//! The rows of a diff: the lines of both sides aligned, stacked for a narrow window, and the words that changed.

use std::ops::Range;

use imara_diff::{Algorithm, Diff, InternedInput};
use vortex_core::doc_formatter::TextFormat;
use vortex_vcs::staging::LineHunk;

use super::{render::layout, Side, MAX_WORD_CHANGE_RATIO};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowKind {
    Equal,
    /// A removed line paired with the added line that replaced it.
    Changed,
    Removed,
    Added,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) kind: RowKind,
    pub(super) left: Option<usize>,
    pub(super) right: Option<usize>,
    /// Changed byte ranges within the lines of a `Changed` row.
    pub(super) left_words: Vec<Range<usize>>,
    pub(super) right_words: Vec<Range<usize>>,
}

impl Row {
    pub(super) fn new(kind: RowKind, left: Option<usize>, right: Option<usize>) -> Row {
        Row {
            kind,
            left,
            right,
            left_words: Vec::new(),
            right_words: Vec::new(),
        }
    }
}

/// The width of the longest line of both sides, for horizontal scrolling.
pub(super) fn widest(left: &Side, right: &Side, tab_width: usize) -> usize {
    let format = TextFormat {
        soft_wrap: false,
        tab_width: tab_width as u16,
        ..TextFormat::default()
    };
    [left, right]
        .into_iter()
        .flat_map(|side| (0..side.lines.len()).map(move |line| side.line(line)))
        .map(|line| layout(line, &format, |_, _, _, _, _| true).1)
        .max()
        .unwrap_or(0)
}

/// Splits `text` like imara-diff's line tokenizer does, returning each line without its ending.
pub(super) fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut start = 0;
    text.split_inclusive('\n')
        .map(|line| {
            let content = line.strip_suffix('\n').unwrap_or(line);
            let content = content.strip_suffix('\r').unwrap_or(content);
            let range = start..start + content.len();
            start += line.len();
            range
        })
        .collect()
}

/// The rows of the stacked layout from the side by side `rows` and the start of each hunk
/// among them: unchanged lines once, and each hunk's old lines above its new ones, one side per
/// row. Returns the rows and the start of each hunk among them (the same hunks, in the same
/// order).
pub(super) fn stack_rows(rows: &[Row], hunks: &[usize]) -> (Vec<Row>, Vec<usize>) {
    let mut stacked = Vec::with_capacity(rows.len() + rows.len() / 4);
    let mut starts = Vec::with_capacity(hunks.len());
    let mut i = 0;
    while i < rows.len() {
        if rows[i].kind == RowKind::Equal {
            stacked.push(Row::new(RowKind::Equal, rows[i].left, rows[i].right));
            i += 1;
            continue;
        }
        let end = rows[i..]
            .iter()
            .position(|row| row.kind == RowKind::Equal)
            .map_or(rows.len(), |len| i + len);
        if hunks.binary_search(&i).is_ok() || starts.is_empty() {
            starts.push(stacked.len());
        }
        for row in &rows[i..end] {
            if let Some(left) = row.left {
                let mut removed = Row::new(RowKind::Removed, Some(left), None);
                removed.left_words = row.left_words.clone();
                stacked.push(removed);
            }
        }
        for row in &rows[i..end] {
            if let Some(right) = row.right {
                let mut added = Row::new(RowKind::Added, None, Some(right));
                added.right_words = row.right_words.clone();
                stacked.push(added);
            }
        }
        i = end;
    }
    starts.truncate(hunks.len());
    (stacked, starts)
}

/// How the two sides are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// The old version on the left, the new one on the right, lines aligned.
    SideBySide,
    /// One column: the unchanged lines once, each hunk's old lines above its new ones.
    Stacked,
}

impl Layout {
    /// The layout for a window `width` columns wide: stacked below `stack_below` (0: never).
    pub fn for_width(width: u16, stack_below: u16) -> Layout {
        if width < stack_below {
            Layout::Stacked
        } else {
            Layout::SideBySide
        }
    }

    pub(super) fn other(self) -> Layout {
        match self {
            Layout::SideBySide => Layout::Stacked,
            Layout::Stacked => Layout::SideBySide,
        }
    }
}

/// Aligns the lines of `before` and `after` by the hunks of their diff, returning the rows and the
/// first row of each hunk.
pub(super) fn build_rows(
    before: &str,
    after: &str,
    line_hunks: &[LineHunk],
) -> (Vec<Row>, Vec<usize>) {
    let before_lines = line_ranges(before);
    let after_lines = line_ranges(after);

    let mut rows = Vec::new();
    let mut hunks = Vec::new();
    let (mut b, mut a) = (0, 0);
    for hunk in line_hunks {
        let (before_start, before_end) = (hunk.before.start as usize, hunk.before.end as usize);
        let (after_start, after_end) = (hunk.after.start as usize, hunk.after.end as usize);
        while b < before_start && a < after_start {
            rows.push(Row::new(RowKind::Equal, Some(b), Some(a)));
            b += 1;
            a += 1;
        }

        hunks.push(rows.len());
        let removed = before_end - before_start;
        let added = after_end - after_start;
        let paired = removed.min(added);
        for i in 0..paired {
            let (left, right) = (before_start + i, after_start + i);
            let (left_words, right_words) = word_diff(
                &before[before_lines[left].clone()],
                &after[after_lines[right].clone()],
            );
            rows.push(Row {
                kind: RowKind::Changed,
                left: Some(left),
                right: Some(right),
                left_words,
                right_words,
            });
        }
        for line in before_start + paired..before_end {
            rows.push(Row::new(RowKind::Removed, Some(line), None));
        }
        for line in after_start + paired..after_end {
            rows.push(Row::new(RowKind::Added, None, Some(line)));
        }
        b = before_end;
        a = after_end;
    }
    while b < before_lines.len() || a < after_lines.len() {
        let left = (b < before_lines.len()).then_some(b);
        let right = (a < after_lines.len()).then_some(a);
        rows.push(Row::new(RowKind::Equal, left, right));
        b += 1;
        a += 1;
    }
    (rows, hunks)
}

/// Splits a line into words, runs of whitespace and single punctuation characters.
pub(super) fn word_tokens(line: &str) -> Vec<Range<usize>> {
    #[derive(PartialEq)]
    pub(super) enum Class {
        Word,
        Space,
        Other,
    }
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            Class::Word
        } else if c.is_whitespace() {
            Class::Space
        } else {
            Class::Other
        }
    };

    let mut tokens: Vec<Range<usize>> = Vec::new();
    let mut previous = None;
    for (i, c) in line.char_indices() {
        let current = class(c);
        let extends = current != Class::Other && previous.as_ref() == Some(&current);
        match tokens.last_mut() {
            Some(last) if extends => last.end = i + c.len_utf8(),
            _ => tokens.push(i..i + c.len_utf8()),
        }
        previous = Some(current);
    }
    tokens
}

/// Returns the changed byte ranges of `left` and `right`, compared word by word.
pub(super) fn word_diff(left: &str, right: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let left_tokens = word_tokens(left);
    let right_tokens = word_tokens(right);
    let mut input = InternedInput::default();
    input.update_before(left_tokens.iter().map(|range| &left[range.clone()]));
    input.update_after(right_tokens.iter().map(|range| &right[range.clone()]));
    // the histogram heuristic does not work well for short, repetitive tokens
    let mut diff = Diff::compute(Algorithm::Myers, &input);
    diff.postprocess_no_heuristic(&input);

    let mut left_words = Vec::new();
    let mut right_words = Vec::new();
    for hunk in diff.hunks() {
        if !hunk.before.is_empty() {
            left_words.push(
                left_tokens[hunk.before.start as usize].start
                    ..left_tokens[hunk.before.end as usize - 1].end,
            );
        }
        if !hunk.after.is_empty() {
            right_words.push(
                right_tokens[hunk.after.start as usize].start
                    ..right_tokens[hunk.after.end as usize - 1].end,
            );
        }
    }

    let changed: usize = left_words.iter().chain(&right_words).map(Range::len).sum();
    let total = left.len() + right.len();
    if total == 0 || changed as f32 > total as f32 * MAX_WORD_CHANGE_RATIO {
        return (Vec::new(), Vec::new());
    }
    (left_words, right_words)
}
