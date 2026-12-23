//! What an edit changes in a layer, so that an update looks at that and not at the whole file.
//!
//! A layer keeps what its queries found (its injections, its locals), sorted by position. After an
//! edit, a match can only have come, gone or changed if the node it is rooted at has: the nodes
//! that are not in the tree as it was. [`changed_ranges`] finds where those are, and a query
//! cursor limited to these ranges gives exactly the matches whose root (or, for a pattern with
//! several roots, their parent) intersects them. Everything else stays, moved by the edit.
//!
//! A match may capture nodes far from what changed in it. [`Regions::settle`] therefore asks the
//! old tree and the new one for the matches around the change, and widens the ranges over the
//! captures that differ, until nothing outside them does.
//!
//! All of this is about the nodes a tree shows. The hidden ones around them say what supertype a
//! node is of, so a query that asks for that ([`uses_supertypes`]) runs over the whole layer.
//!
//! And all of it needs the queries to find what there is. In a broken text one may have too many
//! matches under way and give some up ([`Cursor`]): the layer is then looked at as a whole after
//! the next edit, until none does.

use std::cell::Cell;
use std::cmp::Reverse;
use std::ops::{Deref, DerefMut};

use ropey::RopeSlice;
use tree_sitter::{InactiveQueryCursor, InputEdit, Node, Query, QueryCursor, Tree, TreeCursor};

use crate::rope_input::RopeInput;
use crate::{Range, TREE_SITTER_MATCH_LIMIT};

/// The matches of a query rooted in a range. It follows [`TREE_SITTER_MATCH_LIMIT`] of them at
/// once and gives up on others: `gave_up` says so when the cursor is dropped.
pub(crate) struct Cursor<'a, 'tree, 'b> {
    cursor: Option<QueryCursor<'a, 'tree, RopeInput<'a>>>,
    gave_up: &'b Cell<bool>,
}

impl<'a, 'tree, 'b> Cursor<'a, 'tree, 'b> {
    pub fn new(
        query: &'a Query,
        node: &Node<'tree>,
        within: Range,
        source: RopeSlice<'a>,
        gave_up: &'b Cell<bool>,
    ) -> Self {
        let cursor = InactiveQueryCursor::new(within, TREE_SITTER_MATCH_LIMIT);
        Self {
            cursor: Some(cursor.execute_query(query, node, RopeInput::new(source))),
            gave_up,
        }
    }
}

impl<'a, 'tree> Deref for Cursor<'a, 'tree, '_> {
    type Target = QueryCursor<'a, 'tree, RopeInput<'a>>;

    fn deref(&self) -> &Self::Target {
        self.cursor.as_ref().unwrap()
    }
}

impl DerefMut for Cursor<'_, '_, '_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.cursor.as_mut().unwrap()
    }
}

impl Drop for Cursor<'_, '_, '_> {
    fn drop(&mut self) {
        let cursor = self.cursor.take().unwrap();
        if cursor.reuse().did_exceed_match_limit() {
            self.gave_up.set(true);
        }
    }
}

/// The positions of a text before an edit, and after.
///
/// The edits are sorted, don't overlap, and are all in the positions of the text before.
#[derive(Clone, Copy)]
pub(crate) struct Edits<'a>(pub &'a [InputEdit]);

impl Edits<'_> {
    /// Where a range starting at `pos` starts now: after what was inserted right before it.
    pub fn map_start(&self, pos: u32) -> u32 {
        let mut offset = 0;
        for edit in self.0 {
            if edit.old_end_byte > pos {
                if edit.start_byte < pos {
                    return (edit.new_end_byte as i32 + offset) as u32;
                }
                break;
            }
            offset += edit.offset();
        }
        (pos as i32 + offset) as u32
    }

    /// Where a range ending at `pos` ends now: before what was inserted right after it.
    pub fn map_end(&self, pos: u32) -> u32 {
        let mut offset = 0;
        for edit in self.0 {
            if edit.start_byte >= pos {
                break;
            }
            if edit.old_end_byte > pos {
                return (edit.start_byte as i32 + offset) as u32;
            }
            offset += edit.offset();
        }
        (pos as i32 + offset) as u32
    }

    /// The range as it was, of a range of the new text: with all of an edit it touches.
    fn unmap(&self, range: &Range) -> Range {
        let mut offset = 0;
        let mut start = None;
        let mut end = None;
        for edit in self.0 {
            let new_start = (edit.start_byte as i32 + offset) as u32;
            let new_end = (edit.new_end_byte as i32 + offset) as u32;
            if start.is_none() && range.start <= new_end {
                start = Some(if range.start < new_start {
                    (range.start as i32 - offset) as u32
                } else {
                    edit.start_byte
                });
            }
            if end.is_none() && range.end < new_end {
                end = Some(if range.end < new_start {
                    (range.end as i32 - offset) as u32
                } else {
                    edit.old_end_byte
                });
            }
            offset += edit.offset();
        }
        let shift = |pos: u32| match pos {
            u32::MAX => u32::MAX,
            pos => (pos as i32 - offset) as u32,
        };
        start.unwrap_or_else(|| shift(range.start))..end.unwrap_or_else(|| shift(range.end))
    }
}

/// Maps a sorted series of ranges through the edits, in one pass.
pub(crate) struct Mapper<'a> {
    edits: &'a [InputEdit],
    /// The edits that end before the last range asked about, and by how much they moved it.
    passed: usize,
    offset: i32,
}

/// A range after the edits.
pub(crate) struct Mapped {
    pub range: Range,
    /// It has to be parsed again: some of its text was edited.
    pub edited: bool,
}

impl<'a> Mapper<'a> {
    pub fn new(edits: Edits<'a>) -> Self {
        Self {
            edits: edits.0,
            passed: 0,
            offset: 0,
        }
    }

    /// `range`, which starts no earlier than the one before, as it is now.
    pub fn map(&mut self, range: &Range) -> Mapped {
        while let Some(edit) = self.edits.get(self.passed) {
            if edit.old_end_byte > range.start {
                break;
            }
            self.offset += edit.offset();
            self.passed += 1;
        }
        let shift = |pos: u32| match pos {
            u32::MAX => u32::MAX,
            pos => (pos as i32 + self.offset) as u32,
        };
        let rest = Edits(&self.edits[self.passed..]);
        // what is edited right after it isn't in it, but tree-sitter applies the edit to the nodes
        // that end there too, and their places are wrong until they are parsed again
        let edited = (rest.0.first()).is_some_and(|edit| edit.start_byte <= range.end);
        if !edited {
            return Mapped {
                range: shift(range.start)..shift(range.end),
                edited,
            };
        }
        let end = match range.end {
            u32::MAX => u32::MAX,
            end => shift(rest.map_end(end)),
        };
        let start = shift(rest.map_start(range.start));
        Mapped {
            range: start..end.max(start),
            edited,
        }
    }
}

/// Whether a query has a pattern like `(pattern/variable)`: a variable where it is a pattern.
///
/// `(pattern)` alone asks for the supertype too. Where Vortex's queries do that, what is around the
/// node says which one it is of, and that is a change of the tree.
pub(crate) fn uses_supertypes(query: &str) -> bool {
    let mut chars = query.chars();
    while let Some(char) = chars.next() {
        match char {
            '/' => return true,
            // comments and strings may have slashes of their own
            ';' => drop(chars.by_ref().find(|char| *char == '\n')),
            '"' => loop {
                match chars.next() {
                    Some('\\') => drop(chars.next()),
                    Some('"') | None => break,
                    Some(_) => (),
                }
            },
            _ => (),
        }
    }
    false
}

/// Past so many ranges, going to each from the root costs more than what is between them.
const MANY: usize = 100;

/// Sorted ranges of the new text, none touching another: where a layer's matches are looked up
/// again.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Regions(Vec<Range>);

/// A capture found around a change, in the positions of the new text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Found<K> {
    pub start: u32,
    pub end: u32,
    /// What it is, but for its place.
    pub what: K,
}

impl<K> Found<K> {
    pub fn range(&self) -> Range {
        self.start..self.end
    }
}

impl Regions {
    /// The whole layer.
    pub fn all() -> Self {
        Self(std::iter::once(0..u32::MAX).collect())
    }

    /// The whole layer if anything in it changed, for a query that asks for supertypes.
    pub fn for_supertypes(&self) -> Self {
        match self.is_empty() {
            true => Self::default(),
            false => Self::all(),
        }
    }

    pub fn is_all(&self) -> bool {
        matches!(&self.0[..], [range] if *range == (0..u32::MAX))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Range> {
        self.0.iter()
    }

    /// Whether they are so much of a layer that the queries take less time once over all of it than
    /// three times over them: in the old tree, in the new one, and for what they find now.
    fn are_much_of(&self, tree: &Tree) -> bool {
        let len = match self.0.len() > MANY {
            true => self.hull().len(),
            false => self.0.iter().map(Range::len).sum(),
        };
        len * 3 > tree.root_node().byte_range().len()
    }

    /// From the first to the last.
    fn hull(&self) -> Range {
        let end = self.0.last().map_or(0, |last| last.end);
        self.0.first().map_or(0, |first| first.start)..end
    }

    /// The new text of the edits, and a byte on each side: what is next to an edit may depend on it.
    pub fn of_edits(edits: Edits) -> Self {
        let mut regions = Self::default();
        let mut offset = 0;
        for edit in edits.0 {
            let start = (edit.start_byte as i32 + offset) as u32;
            let end = (edit.new_end_byte as i32 + offset) as u32;
            regions.add(start.saturating_sub(1)..end + 1);
            offset += edit.offset();
        }
        regions
    }

    /// Adds `range`, joined with the ranges it touches. Whether anything was added.
    pub fn add(&mut self, range: Range) -> bool {
        let from = self.0.partition_point(|region| region.end < range.start);
        let to = self.0.partition_point(|region| region.start <= range.end);
        if from == to {
            self.0.insert(from, range);
            return true;
        }
        if to - from == 1 && self.holds(&range) {
            return false;
        }
        let joined = self.0[from].start.min(range.start)..self.0[to - 1].end.max(range.end);
        self.0.splice(from..to, [joined]);
        true
    }

    /// Drops the regions with nothing in `range`.
    pub fn keep_within(&mut self, range: &Range) {
        self.0
            .retain(|region| region.start < range.end && range.start < region.end);
    }

    /// Whether all of `range` is in one of the regions.
    fn holds(&self, range: &Range) -> bool {
        let next = self.0.partition_point(|region| region.end < range.end);
        self.0
            .get(next)
            .is_some_and(|region| region.start <= range.start)
    }

    /// Whether some of `range` is in a region.
    pub fn touch(&self, range: &Range) -> bool {
        let next = self.0.partition_point(|region| region.end <= range.start);
        self.0
            .get(next)
            .is_some_and(|region| region.start < range.end)
    }

    /// Widens the regions until no capture of a match around them differs outside them between
    /// the text as it was and as it is. `before` finds the captures of the matches rooted in a
    /// range of the old text, `after` in a range of the new one, both in the positions of the new
    /// text. With `whole`, a capture that is partly in a region ends up in it as a whole. `tree`
    /// is the layer's new one.
    pub fn settle<K: Ord>(
        &mut self,
        edits: Edits,
        tree: &Tree,
        whole: bool,
        mut before: impl FnMut(Range) -> Vec<Found<K>>,
        mut after: impl FnMut(Range) -> Vec<Found<K>>,
    ) {
        /// Wider and wider: the whole layer is quicker.
        const TRIES: usize = 8;
        for _ in 0..TRIES {
            if self.is_all() {
                return;
            }
            if self.are_much_of(tree) {
                break;
            }
            let mut old = Vec::new();
            let mut new = Vec::new();
            for region in &self.0 {
                old.append(&mut before(edits.unmap(region)));
                new.append(&mut after(region.clone()));
            }
            // a match around two regions is found from both
            for found in [&mut old, &mut new] {
                found.sort_unstable();
                found.dedup();
            }
            let mut grew = false;
            each_of_two(&old, &new, |found, in_both| {
                let range = found.range();
                if !in_both || (whole && self.touch(&range)) {
                    grew |= self.add(range);
                }
            });
            if !grew {
                return;
            }
        }
        *self = Self::all();
    }
}

/// Goes through two sorted lists together, saying of each item whether it is in both.
fn each_of_two<T: Ord>(a: &[T], b: &[T], mut each: impl FnMut(&T, bool)) {
    let (mut a, mut b) = (a.iter().peekable(), b.iter().peekable());
    loop {
        let (item, both) = match (a.peek(), b.peek()) {
            (None, None) => return,
            (Some(_), None) => (a.next(), false),
            (None, Some(_)) => (b.next(), false),
            (Some(x), Some(y)) => match x.cmp(y) {
                std::cmp::Ordering::Less => (a.next(), false),
                std::cmp::Ordering::Greater => (b.next(), false),
                std::cmp::Ordering::Equal => {
                    b.next();
                    (a.next(), true)
                }
            },
        };
        each(item.unwrap(), both);
    }
}

/// Where the nodes of `new` are not those of `old`, the tree before with the edits applied to it.
///
/// The parser takes the nodes it reads again over as they were. In a file with an error they may
/// have other parents from one key to the next, up to the root, so the trees are walked together
/// and a node is found again at any depth. A node that came or went is in the ranges with the byte
/// it starts at, which is enough for the matches rooted at it, and what it holds is looked into.
pub(crate) fn changed_ranges(old: &Tree, new: &Tree, edits: Edits) -> Regions {
    let mut regions = Regions::of_edits(edits);
    let (mut before, mut after) = (Walk::of(old), Walk::of(new));
    while !regions.are_much_of(new) {
        let old_first = match (before.node(), after.node()) {
            (Some(a), Some(b)) if alike(&a, &b) => {
                if before.field() != after.field() {
                    regions.add(pad(&b.byte_range()));
                }
                if a.id() == b.id() {
                    before.skip();
                    after.skip();
                } else {
                    before.step();
                    after.step();
                }
                continue;
            }
            // the one that is over before the other starts is nowhere in the other tree; else the
            // one that starts first, or is longer, may hold the other
            (Some(a), Some(b)) => {
                let (a, b) = (a.byte_range(), b.byte_range());
                if a.end <= b.start || b.end <= a.start {
                    a.end <= b.start
                } else {
                    (a.start, Reverse(a.end)) <= (b.start, Reverse(b.end))
                }
            }
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => {
                if regions.0.len() > MANY {
                    regions.add(regions.hull());
                }
                return regions;
            }
        };
        let walk = if old_first { &mut before } else { &mut after };
        let node = walk.node().unwrap().byte_range();
        let range = match walk.step() {
            true => node.start..node.start,
            false => node,
        };
        regions.add(pad(&range));
    }
    Regions::all()
}

/// The nodes of a tree in the order of the text, a node before what it holds.
struct Walk<'tree> {
    cursor: TreeCursor<'tree>,
    over: bool,
}

impl<'tree> Walk<'tree> {
    fn of(tree: &'tree Tree) -> Self {
        Self {
            cursor: tree.root_node().walk(),
            over: false,
        }
    }

    fn node(&self) -> Option<Node<'tree>> {
        (!self.over).then(|| self.cursor.node())
    }

    fn field(&self) -> Option<&'tree str> {
        self.cursor.field_name()
    }

    /// To what the node holds, or else past it. Whether it holds something.
    fn step(&mut self) -> bool {
        let holds = self.cursor.goto_first_child();
        if !holds {
            self.skip();
        }
        holds
    }

    /// Past the node and all it holds.
    fn skip(&mut self) {
        while !self.cursor.goto_next_sibling() {
            if !self.cursor.goto_parent() {
                self.over = true;
                return;
            }
        }
    }
}

/// Whether two nodes are the same but for what they hold.
fn alike(old: &Node, new: &Node) -> bool {
    old.kind_id() == new.kind_id()
        && old.byte_range() == new.byte_range()
        && old.is_missing() == new.is_missing()
        && old.is_extra() == new.is_extra()
}

fn pad(range: &Range) -> Range {
    range.start.saturating_sub(1)..range.end.saturating_add(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supertypes_are_seen_outside_comments_and_strings() {
        assert!(uses_supertypes("(call) @a ; one\n(pattern/variable) @b"));
        assert!(uses_supertypes(r#"((a) @a (#eq? @a "\\"))(b/c)"#));
        assert!(!uses_supertypes("; a pattern (paren/typed)\n(call) @a"));
        assert!(!uses_supertypes(r#"((a) @a (#match? @a "^\"//;"))"#));
    }
}
