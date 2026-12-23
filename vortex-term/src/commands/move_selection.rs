//! Moving the selections sideways, within their lines.
//!
//! `move_selections` is a pure function from a text and a selection to a transaction, as
//! `move_lines` is for lines; the commands only apply its result.

use std::ops::Range as Span;

use vortex_core::{
    graphemes::next_grapheme_boundary, line_ending::line_end_char_index, movement::Direction,
    Range, Rope, RopeSlice, Selection, SmallVec, Tendril, Transaction,
};

use super::Context;

/// Moves each selection `count` characters to the left, in one undo step.
pub(super) fn move_selection_left(cx: &mut Context) {
    move_selections_impl(cx, Direction::Backward)
}

/// Moves each selection `count` characters to the right, in one undo step.
pub(super) fn move_selection_right(cx: &mut Context) {
    move_selections_impl(cx, Direction::Forward)
}

fn move_selections_impl(cx: &mut Context, direction: Direction) {
    let count = cx.count();
    let (view, doc) = current!(cx.editor);
    let selection = doc.selection(view.id);
    let text = doc.text().slice(..);
    let several_lines = selection.iter().any(|range| {
        let span = span(text, range);
        text.char_to_line(span.start) != last_line(text, &span)
    });
    let transaction = move_selections(doc.text(), selection, direction, count);
    if let Some(transaction) = transaction {
        doc.apply(&transaction, view.id);
    }
    if several_lines {
        cx.editor
            .set_status("A selection over several lines doesn't move sideways");
    }
}

/// The characters a range moves: a bare cursor's is the one it is on.
fn span(text: RopeSlice, range: &Range) -> Span<usize> {
    let range = range.min_width_1(text);
    range.from()..range.to()
}

/// The line of the last character of `span`.
fn last_line(text: RopeSlice, span: &Span<usize>) -> usize {
    text.char_to_line(span.end.saturating_sub(1).max(span.start))
}

/// The transaction that moves every range of `selection` by `count` characters within its line,
/// `Backward` is left and `Forward` is right, with the selection on the moved text. `None` if
/// nothing moves.
///
/// - A range swaps places with the character (grapheme) next to it, `count` times. Ranges that
///   touch swap with it as one, so the ranges of a line keep their order, and all of them pass the
///   same number of characters.
/// - If the range nearest the end of the line has less room than `count`, all of the line move by
///   that room. A range that holds the line break, or goes over several lines, has none, and
///   nothing on its lines moves.
/// - Only the characters that the ranges pass are edited, as a deletion and an insertion, so the
///   selections of other views follow the text.
fn move_selections(
    doc: &Rope,
    selection: &Selection,
    direction: Direction,
    count: usize,
) -> Option<Transaction> {
    let text = doc.slice(..);
    let spans: Vec<Span<usize>> = selection.iter().map(|range| span(text, range)).collect();

    let mut edits = Vec::new();
    // how far each range goes, in chars
    let mut shifts = vec![0isize; spans.len()];
    let mut first = 0;
    while first < spans.len() {
        // the ranges on the same line, and on the next ones as long as a range goes over to them
        let line = text.char_to_line(spans[first].start);
        let mut line_end = last_line(text, &spans[first]);
        let mut end = first + 1;
        while end < spans.len() && text.char_to_line(spans[end].start) <= line_end {
            line_end = line_end.max(last_line(text, &spans[end]));
            end += 1;
        }
        let on_line = first..end;
        first = end;
        let content = text.line_to_char(line)..line_end_char_index(&text, line);
        if line_end > line || spans[end - 1].end > content.end {
            continue;
        }
        move_on_line(
            text,
            content,
            &spans[on_line.clone()],
            direction,
            count,
            &mut shifts[on_line],
            &mut edits,
        );
    }
    if edits.is_empty() {
        return None;
    }

    let ranges: SmallVec<[Range; 1]> = selection
        .iter()
        .zip(&shifts)
        .map(|(range, &shift)| {
            Range::new(
                range.anchor.saturating_add_signed(shift),
                range.head.saturating_add_signed(shift),
            )
        })
        .collect();
    Some(
        Transaction::change(doc, edits.into_iter())
            .with_selection(Selection::new(ranges, selection.primary_index())),
    )
}

/// Moves the ranges `spans` of a line, whose text without its break is `content`: adds the edits
/// in order, and says how far each range goes.
fn move_on_line(
    text: RopeSlice,
    content: Span<usize>,
    spans: &[Span<usize>],
    direction: Direction,
    count: usize,
    shifts: &mut [isize],
    edits: &mut Vec<(usize, usize, Option<Tendril>)>,
) {
    // the characters that aren't in a range, and how many of them are before each range
    let mut others: Vec<Span<usize>> = Vec::new();
    let mut before = Vec::with_capacity(spans.len());
    let mut pos = content.start;
    for span in spans.iter().chain([&(content.end..content.end)]) {
        while pos < span.start {
            let next = next_grapheme_boundary(text, pos).min(span.start);
            others.push(pos..next);
            pos = next;
        }
        before.push(others.len());
        pos = span.end;
    }
    before.pop();

    let forward = direction == Direction::Forward;
    let room = match forward {
        true => others.len() - before[before.len() - 1],
        false => before[0],
    };
    let count = count.min(room);
    if count == 0 {
        return;
    }
    // the characters each range passes
    let passed = |range: usize| match forward {
        true => before[range]..before[range] + count,
        false => before[range] - count..before[range],
    };
    for (range, shift) in shifts.iter_mut().enumerate() {
        let chars: usize = others[passed(range)].iter().map(|char| char.len()).sum();
        *shift = if forward {
            chars as isize
        } else {
            -(chars as isize)
        };
    }

    // A character goes to the far side of the ranges that pass it: before the first of them going
    // right, after the last going left.
    let mut line_edits: Vec<(usize, usize, String)> = Vec::new();
    for (index, char) in others.iter().enumerate() {
        let mut passing = (0..spans.len()).filter(|&range| passed(range).contains(&index));
        let to = match forward {
            true => passing.next().map(|range| spans[range].start),
            false => passing.next_back().map(|range| spans[range].end),
        };
        if let Some(to) = to {
            line_edits.push((char.start, char.end, String::new()));
            line_edits.push((to, to, text.slice(char.clone()).to_string()));
        }
    }
    line_edits.sort_by_key(|&(from, to, _)| (from, to));
    // the edits that touch are one
    let mut merged: Vec<(usize, usize, String)> = Vec::new();
    for (from, to, inserted) in line_edits {
        match merged.last_mut() {
            Some(last) if from <= last.1 => {
                last.1 = last.1.max(to);
                last.2.push_str(&inserted);
            }
            _ => merged.push((from, to, inserted)),
        }
    }
    edits.extend(merged.into_iter().map(|(from, to, inserted)| {
        let inserted = (!inserted.is_empty()).then(|| Tendril::from(inserted));
        (from, to, inserted)
    }));
}

#[cfg(test)]
mod test {
    use super::*;
    use vortex_core::test;

    use Direction::{Backward as Left, Forward as Right};

    /// The text and selection after moving, or `None` for no change.
    fn moved(input: &str, direction: Direction, count: usize) -> Option<(String, Selection)> {
        let (text, selection) = test::print(input);
        let mut doc = Rope::from(text);
        let transaction = move_selections(&doc, &selection, direction, count)?;
        assert!(transaction.apply(&mut doc));
        let selection = transaction.selection().unwrap().clone();
        Some((doc.to_string(), selection))
    }

    #[track_caller]
    fn check(input: &str, direction: Direction, count: usize, expected: &str) {
        assert_eq!(moved(input, direction, count), Some(test::print(expected)));
    }

    #[track_caller]
    fn check_unchanged(input: &str) {
        for direction in [Left, Right] {
            assert_eq!(moved(input, direction, 1), None);
        }
    }

    #[test]
    fn one_selection() {
        check("a\nxy#[bc|]#de\nf\n", Right, 1, "a\nxyd#[bc|]#e\nf\n");
        check("a\nxy#[|bc]#de\nf\n", Left, 1, "a\nx#[|bc]#yde\nf\n");
        // a cursor moves its character
        check("a#[b|]#cd\n", Right, 1, "ac#[b|]#d\n");
        check("a#[b|]#cd\n", Left, 1, "#[b|]#acd\n");
    }

    #[test]
    fn it_stops_at_the_ends_of_the_line() {
        check("ab\n#[c|]#de\nfg\n", Right, 9, "ab\nde#[c|]#\nfg\n");
        check("ab\ncd#[e|]#\nfg\n", Left, 9, "ab\n#[e|]#cd\nfg\n");
        assert_eq!(moved("ab\ncd#[e|]#\nfg\n", Right, 1), None);
        assert_eq!(moved("ab\n#[c|]#de\nfg\n", Left, 1), None);
        // the last line, without a break
        check("a\n#[b|]#cd", Right, 5, "a\ncd#[b|]#");
        check("a\r\n#[b|]#c\r\nd", Right, 5, "a\r\nc#[b|]#\r\nd");
    }

    #[test]
    fn a_line_break_does_not_move() {
        check_unchanged("ab\ncd#[\n|]#ef\n");
        check_unchanged("ab\n#[cd\n|]#ef\n");
        check_unchanged("ab\nc#[d\ne|]#f\n");
        check_unchanged("#[\n|]#");
        check_unchanged("#[|]#");
        check_unchanged("ab\n#[|]#");
    }

    #[test]
    fn characters_are_graphemes() {
        // a letter with its accent apart, a family, a flag
        let (e, family, flag) = ("e\u{301}", "👨‍👩‍👧", "🇧🇷");
        check(
            &format!("#[a|]#{e}{family}{flag}b\n"),
            Right,
            1,
            &format!("{e}#[a|]#{family}{flag}b\n"),
        );
        check(
            &format!("#[a|]#{e}{family}{flag}b\n"),
            Right,
            3,
            &format!("{e}{family}{flag}#[a|]#b\n"),
        );
        check(
            &format!("ab#[{family}|]#c\n"),
            Left,
            1,
            &format!("a#[{family}|]#bc\n"),
        );
        check(
            &format!("ab#[{e}|]#c\n"),
            Right,
            1,
            &format!("abc#[{e}|]#\n"),
        );
    }

    #[test]
    fn several_selections_on_a_line_keep_their_order() {
        check("#[a|]#x#(b|)#yz\n", Right, 1, "x#[a|]#y#(b|)#z\n");
        // one after the other: they pass the same characters
        check("#[a|]##(b|)#xyz\n", Right, 2, "xy#[a|]##(b|)#z\n");
        check("#[a|]#x#(b|)#yz\n", Right, 2, "xy#[a|]#z#(b|)#\n");
        check("xy#[a|]#z#(b|)#\n", Left, 2, "#[a|]#x#(b|)#yz\n");
        check("xyz#[a|]##(b|)#\n", Left, 1, "xy#[a|]##(b|)#z\n");
        // the last one has no room: none moves
        assert_eq!(moved("#[a|]#xy#(b|)#\n", Right, 1), None);
        // and as far as it can
        check("#[a|]#xy#(b|)#z\n", Right, 9, "x#[a|]#yz#(b|)#\n");
    }

    #[test]
    fn each_line_moves_on_its_own() {
        check(
            "#[a|]#b\ncd#(e|)#\nf#(g|)#h\n",
            Right,
            1,
            "b#[a|]#\ncd#(e|)#\nfh#(g|)#\n",
        );
        // a selection over two lines keeps the others of its lines too
        check(
            "#[a|]#bc#(d\ne|)#fg#(h|)#i\nj#(k|)#l\n",
            Right,
            1,
            "#[a|]#bc#(d\ne|)#fg#(h|)#i\njl#(k|)#\n",
        );
    }
}
