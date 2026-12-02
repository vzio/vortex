//! List continuation: what `Enter` and `o`/`O` write in a Markdown buffer.
//!
//! The rules, all on the line's *leader* (its indentation, block quote markers and list marker):
//! - an item continues as the next item: the same bullet, the next number (the same one in a list
//!   whose items all share a number), an unchecked task box for a task, the same indentation;
//! - a block quote continues as `> `;
//! - `Enter` on an item or quote line with nothing after its leader ends it: the innermost marker
//!   is removed and the line is left plain;
//! - after a new ordered item, the following items of its list (at its level only) are renumbered;
//! - nothing happens inside code blocks and front matter (see [`plain_newline`]).

use vortex_core::{syntax::Syntax, RopeSlice};
use vortex_stdx::rope::RopeSliceExt;

/// The start of a line, before its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Leader {
    /// The indentation, block quote markers and the spaces after them, as written (ASCII).
    pub lead: String,
    /// How many block quote markers `lead` has.
    pub depth: usize,
    /// The width of the whitespace at the end of `lead` (tabs count 4): an item's level.
    pub indent: usize,
    pub item: Option<Item>,
    /// Where the line's text starts, in chars (the leader is ASCII, so bytes too).
    pub end: usize,
}

/// A list item's marker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    pub marker: Marker,
    /// Where the number is in the line (in chars) for an ordered item.
    pub digits: std::ops::Range<usize>,
    /// The whitespace after the marker, as written; empty when the line ends at the marker.
    pub padding: String,
    /// Whether the item has a task box, `[ ]` or `[x]`.
    pub task: Option<bool>,
    /// Where the task box's mark is in the line (in chars), the ` ` or `x` in `[ ]`, `[x]`.
    pub mark: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Marker {
    Bullet(char),
    Ordered { number: u64, delimiter: char },
}

impl Leader {
    /// Whether the line continues: a list item or a block quote.
    pub fn continues(&self) -> bool {
        self.item.is_some() || self.depth > 0
    }

    /// The leader of the next line: the next item (numbered `number` when ordered), or the same
    /// block quote.
    pub fn next(&self, number: Option<u64>) -> String {
        let mut next = self.lead.clone();
        match &self.item {
            Some(item) => {
                match item.marker {
                    Marker::Bullet(bullet) => next.push(bullet),
                    Marker::Ordered {
                        number: n,
                        delimiter,
                    } => {
                        next.push_str(&number.unwrap_or(n).to_string());
                        next.push(delimiter);
                    }
                }
                next.push_str(if item.padding.is_empty() {
                    " "
                } else {
                    &item.padding
                });
                if item.task.is_some() {
                    next.push_str("[ ] ");
                }
            }
            None if next.ends_with('>') => next.push(' '),
            None => {}
        }
        next
    }

    /// What the line becomes when `Enter` ends it: without its innermost marker (the item's, or
    /// else the last block quote's).
    pub fn ended(&self) -> String {
        if self.item.is_some() {
            return self.lead.clone();
        }
        let Some(last) = self.lead.rfind('>') else {
            return String::new();
        };
        let mut lead = self.lead[..last].trim_end().to_string();
        if lead.ends_with('>') {
            lead.push(' ');
        }
        lead
    }

    fn ordered(&self) -> Option<(u64, char)> {
        match self.item.as_ref()?.marker {
            Marker::Ordered { number, delimiter } => Some((number, delimiter)),
            Marker::Bullet(_) => None,
        }
    }
}

/// The leader of `line` (without its line ending).
pub(crate) fn leader(line: &str) -> Leader {
    let bytes = line.as_bytes();
    let blank = |i: usize| matches!(bytes.get(i), Some(b' ' | b'\t'));
    let mut i = 0;
    let mut depth = 0;
    let mut ws_start = 0;
    while blank(i) {
        i += 1;
    }
    loop {
        let mut j = i;
        while blank(j) {
            j += 1;
        }
        if bytes.get(j) != Some(&b'>') {
            break;
        }
        depth += 1;
        i = j + 1;
        ws_start = i;
    }
    while blank(i) {
        i += 1;
    }
    let indent = line[ws_start..i]
        .chars()
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum();
    let lead_end = i;
    let item = item(line, i).filter(|(item, _)| {
        // `- - -` and `* * *` are rules, not items
        !matches!(item.marker, Marker::Bullet(_)) || !is_rule(&line[lead_end..])
    });
    let end = item.as_ref().map_or(lead_end, |(_, end)| *end);
    Leader {
        lead: line[..lead_end].to_string(),
        depth,
        indent,
        item: item.map(|(item, _)| item),
        end,
    }
}

/// The list marker at `i` in `line`, and where the item's text starts.
fn item(line: &str, i: usize) -> Option<(Item, usize)> {
    let bytes = line.as_bytes();
    let after_marker = |j: usize| matches!(bytes.get(j), None | Some(b' ' | b'\t'));
    let (marker, digits, mut j) = match *bytes.get(i)? {
        bullet @ (b'-' | b'*' | b'+') if after_marker(i + 1) => {
            (Marker::Bullet(bullet as char), i..i, i + 1)
        }
        b'0'..=b'9' => {
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_digit() && j - i < 9 {
                j += 1;
            }
            let delimiter = *bytes.get(j)?;
            if !matches!(delimiter, b'.' | b')') || !after_marker(j + 1) {
                return None;
            }
            let number = line[i..j].parse().ok()?;
            (
                Marker::Ordered {
                    number,
                    delimiter: delimiter as char,
                },
                i..j,
                j + 1,
            )
        }
        _ => return None,
    };
    let padding_start = j;
    while matches!(bytes.get(j), Some(b' ' | b'\t')) {
        j += 1;
    }
    let padding = line[padding_start..j].to_string();
    let mut task = None;
    let mut mark_at = 0;
    if let [b'[', mark @ (b' ' | b'x' | b'X'), b']', ..] = &bytes[j..] {
        if matches!(bytes.get(j + 3), None | Some(b' ' | b'\t')) {
            task = Some(*mark != b' ');
            mark_at = j + 1;
            j += 3;
            while matches!(bytes.get(j), Some(b' ' | b'\t')) {
                j += 1;
            }
        }
    }
    Some((
        Item {
            marker,
            digits,
            padding,
            task,
            mark: mark_at,
        },
        j,
    ))
}

/// Whether `text` is a thematic break (`---`, `* * *`).
fn is_rule(text: &str) -> bool {
    let mut chars = text.chars().filter(|c| !c.is_whitespace());
    let Some(first) = chars.next() else {
        return false;
    };
    let mut count = 1;
    for c in chars {
        if c != first {
            return false;
        }
        count += 1;
    }
    matches!(first, '-' | '*' | '_') && count >= 3
}

/// The text of line `line` without its line ending.
pub(crate) fn line_text(text: RopeSlice, line: usize) -> String {
    let mut line = String::from(text.line(line));
    let len = line.trim_end_matches(['\n', '\r']).len();
    line.truncate(len);
    line
}

/// Whether a new line at line `line` must be a plain one: in a code block or the front matter.
/// Asks the syntax tree, or without one, looks for fences above.
pub(crate) fn plain_newline(syntax: Option<&Syntax>, text: RopeSlice, line: usize) -> bool {
    let Some(syntax) = syntax else {
        return in_fence(text, line);
    };
    let start = text.line_to_char(line);
    let first = text
        .line(line)
        .first_non_whitespace_char()
        .unwrap_or_default();
    let byte = text.char_to_byte(start + first) as u32;
    let mut node = syntax
        .tree()
        .root_node()
        .descendant_for_byte_range(byte, byte);
    while let Some(current) = node {
        if matches!(
            current.kind(),
            "fenced_code_block" | "indented_code_block" | "minus_metadata" | "plus_metadata"
        ) {
            return true;
        }
        node = current.parent();
    }
    false
}

/// Whether line `line` is in a fenced code block or the front matter, by the lines above it.
fn in_fence(text: RopeSlice, line: usize) -> bool {
    let mut fence: Option<(char, usize)> = None;
    let mut front_matter = false;
    for n in 0..=line.min(text.len_lines().saturating_sub(1)) {
        let current = line_text(text, n);
        let trimmed = current.trim_end();
        if n == 0 && (trimmed == "---" || trimmed == "+++") {
            if line == 0 {
                return true;
            }
            front_matter = true;
            continue;
        }
        if front_matter {
            if n == line {
                return true;
            }
            if trimmed == "---" || trimmed == "+++" || trimmed == "..." {
                front_matter = false;
            }
            continue;
        }
        let indented = current.len() - current.trim_start().len();
        let start = current.trim_start();
        let run = |c: char| start.chars().take_while(|&x| x == c).count();
        match fence {
            None if indented < 4 && (run('`') >= 3 || run('~') >= 3) => {
                let c = start.chars().next().unwrap_or('`');
                fence = Some((c, run(c)));
                if n == line {
                    return true;
                }
            }
            Some((c, len)) => {
                if n == line {
                    return true;
                }
                if indented < 4 && run(c) >= len && start[run(c)..].trim().is_empty() {
                    fence = None;
                }
            }
            None => {}
        }
    }
    false
}

/// What `Enter` at `pos` writes in place of `from..to` when line continues a list item or a
/// block quote: a line ending and the next leader (the text after the cursor moves to the new
/// item), or, on a line with nothing after its leader, the line without its innermost marker.
/// `limit` is where the next cursor is: nothing after it is deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Newline {
    pub from: usize,
    pub to: usize,
    pub text: String,
    /// Whether the items after the new one are renumbered.
    pub renumber: bool,
}

pub(crate) fn enter(
    syntax: Option<&Syntax>,
    text: RopeSlice,
    pos: usize,
    line_ending: &str,
    limit: usize,
) -> Option<Newline> {
    let line = text.char_to_line(pos);
    let start = text.line_to_char(line);
    let current = line_text(text, line);
    let of = leader(&current);
    // in the leader, `Enter` is a plain newline: it moves the item down
    if !of.continues() || pos < start + of.end || plain_newline(syntax, text, line) {
        return None;
    }
    let rest = &current[of.end..];
    let end = start + current.chars().count();
    if rest.trim().is_empty() {
        // another cursor later on the line: a plain newline
        if end > limit {
            return None;
        }
        return Some(Newline {
            from: start,
            to: end,
            text: of.ended(),
            renumber: false,
        });
    }
    let before: String = text.slice(start + of.end..pos).into();
    let after: String = text.slice(pos..end).into();
    let from = start + of.end + before.trim_end().chars().count();
    let skipped = after.chars().take_while(|c| c.is_whitespace()).count();
    let to = (pos + skipped).min(limit.max(pos));
    let (number, renumber) = match number_for(text, line, &of, false) {
        Some((number, renumber)) => (Some(number), renumber),
        None => (None, false),
    };
    Some(Newline {
        from,
        to,
        text: format!("{line_ending}{}", of.next(number)),
        renumber,
    })
}

/// The leaders of the `count` lines `o` (or `O`, `above`) opens next to line `line` when it
/// continues a list item or a block quote, and whether the items after them are renumbered.
pub(crate) fn open(
    syntax: Option<&Syntax>,
    text: RopeSlice,
    line: usize,
    above: bool,
    count: usize,
) -> Option<(Vec<String>, bool)> {
    let of = leader(&line_text(text, line));
    if !of.continues() || plain_newline(syntax, text, line) {
        return None;
    }
    Some(match number_for(text, line, &of, above) {
        Some((first, renumber)) => (
            (0..count as u64)
                .map(|i| of.next(Some(if renumber { first + i } else { first })))
                .collect(),
            renumber,
        ),
        None => (vec![of.next(None); count], false),
    })
}

/// The item before or after (`down`) item line `line` in its list, at its level.
fn sibling(text: RopeSlice, line: usize, of: &Leader, down: bool) -> Option<usize> {
    let lines = text.len_lines();
    let mut n = line;
    loop {
        n = if down {
            (n + 1 < lines).then_some(n + 1)?
        } else {
            n.checked_sub(1)?
        };
        let current = line_text(text, n);
        if current.trim().is_empty() {
            continue;
        }
        let other = leader(&current);
        let text_after = current[other.end..].trim();
        if other.depth != of.depth {
            if other.depth < of.depth {
                return None;
            }
            continue;
        }
        match &other.item {
            Some(_) if other.indent == of.indent => {
                let same_list = other
                    .ordered()
                    .zip(of.ordered())
                    .is_some_and(|((_, a), (_, b))| a == b);
                return same_list.then_some(n);
            }
            Some(_) if other.indent > of.indent => continue,
            Some(_) => return None,
            // a blank line of the block quote
            None if text_after.is_empty() => continue,
            // the text of an item above, indented under it
            None if other.indent > of.indent => continue,
            None => return None,
        }
    }
}

/// What a new item after (or, `above`, before) item line `line` is numbered, and whether the
/// items after it are renumbered: not in a list whose items all have the same number.
pub(crate) fn number_for(
    text: RopeSlice,
    line: usize,
    of: &Leader,
    above: bool,
) -> Option<(u64, bool)> {
    let (number, _) = of.ordered()?;
    let same = |other: Option<usize>| {
        other
            .and_then(|other| leader(&line_text(text, other)).ordered())
            .is_some_and(|(n, _)| n == number)
    };
    if same(sibling(text, line, of, false)) || same(sibling(text, line, of, true)) {
        return Some((number, false));
    }
    Some((if above { number } else { number + 1 }, true))
}

/// The changes renumbering the items after each of `lines` (new ordered items) in their lists:
/// each following item at the same level is numbered one more than the item before it, up to the
/// first already right. Sorted, one per line.
pub(crate) fn renumber(text: RopeSlice, lines: &[usize]) -> Vec<(usize, usize, String)> {
    let mut lines = lines.to_vec();
    lines.sort_unstable();
    lines.dedup();
    let mut numbers = std::collections::BTreeMap::<usize, (u64, std::ops::Range<usize>)>::new();
    for line in lines {
        let of = leader(&line_text(text, line));
        let Some((mut previous, _)) = of.ordered() else {
            continue;
        };
        if let Some((number, _)) = numbers.get(&line) {
            previous = *number;
        }
        let mut at = line;
        while let Some(next) = sibling(text, at, &of, true) {
            let other = leader(&line_text(text, next));
            let (Some((written, _)), Some(item)) = (other.ordered(), other.item.as_ref()) else {
                break;
            };
            let number = numbers.get(&next).map_or(written, |(number, _)| *number);
            if number == previous + 1 {
                break;
            }
            previous += 1;
            numbers.insert(next, (previous, item.digits.clone()));
            at = next;
        }
    }
    numbers
        .into_iter()
        .map(|(line, (number, digits))| {
            let start = text.line_to_char(line);
            (start + digits.start, start + digits.end, number.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vortex_core::Rope;

    #[test]
    fn leaders() {
        let item = leader("  - [x] done");
        assert_eq!(item.lead, "  ");
        assert_eq!(item.indent, 2);
        assert_eq!(item.end, 8);
        assert_eq!(item.item.as_ref().unwrap().task, Some(true));
        assert_eq!(item.next(None), "  - [ ] ");

        let ordered = leader("> 12) twelve");
        assert_eq!(ordered.depth, 1);
        assert_eq!(ordered.item.as_ref().unwrap().digits, 2..4);
        assert_eq!(ordered.next(Some(13)), "> 13) ");

        assert_eq!(leader("> > quoted").next(None), "> > ");
        assert_eq!(leader("> > ").ended(), "> ");
        assert_eq!(leader("> ").ended(), "");
        assert_eq!(leader("> - ").ended(), "> ");
        assert_eq!(leader("-   wide").next(None), "-   ");
        assert_eq!(leader("-").next(None), "- ");

        for plain in [
            "- - -",
            "* * *",
            "---",
            "**bold**",
            "-x",
            "1.5 litres",
            "plain",
        ] {
            assert!(!leader(plain).continues(), "{plain}");
        }
    }

    #[test]
    fn renumbering_stops_at_the_level_and_the_list() {
        let text = Rope::from(
            "1. one\n2. new\n2. two\n   1. nested\n   2. nested\n\n3. three\n\n- other\n4. four\n",
        );
        let changes = renumber(text.slice(..), &[1]);
        let rendered: Vec<_> = changes
            .iter()
            .map(|(from, to, number)| (text.char_to_line(*from), *to - *from, number.clone()))
            .collect();
        assert_eq!(rendered, [(2, 1, "3".to_string()), (6, 1, "4".to_string())]);
    }

    #[test]
    fn a_list_of_ones_stays_one() {
        let text = Rope::from("1. a\n1. b\n1. c\n");
        let of = leader("1. b");
        assert_eq!(number_for(text.slice(..), 1, &of, false), Some((1, false)));
        let text = Rope::from("1. a\n2. b\n");
        let of = leader("2. b");
        assert_eq!(number_for(text.slice(..), 1, &of, false), Some((3, true)));
        assert_eq!(number_for(text.slice(..), 1, &of, true), Some((2, true)));
    }

    #[test]
    fn fences_without_a_tree() {
        let text = Rope::from("---\ntitle: x\n---\n- a\n```\n- b\n```\n- c\n");
        let inside: Vec<_> = (0..8).map(|n| in_fence(text.slice(..), n)).collect();
        assert_eq!(inside, [true, true, true, false, true, true, true, false]);
    }
}
