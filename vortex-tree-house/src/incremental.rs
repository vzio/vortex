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

use tree_sitter::{InputEdit, Node, Tree, TreeCursor};

use crate::Range;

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
        let edited = rest.0.first().is_some_and(|edit| {
            // text inserted right after it isn't in it, but tree-sitter takes it for a part of
            // the nodes that end there, until they are parsed again
            let inserted = edit.start_byte == edit.old_end_byte;
            edit.start_byte < range.end || inserted && edit.start_byte == range.end
        });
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

    pub fn is_all(&self) -> bool {
        matches!(&self.0[..], [range] if *range == (0..u32::MAX))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Range> {
        self.0.iter()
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
    /// text. With `whole`, a capture that is partly in a region ends up in it as a whole.
    pub fn settle<K: Ord>(
        &mut self,
        edits: Edits,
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

/// Where the nodes of `new` are not those of `old`, the tree before with the edits applied to it:
/// a node of `new` outside these ranges was there, its text and all it holds unchanged.
pub(crate) fn changed_ranges(old: &Tree, new: &Tree, edits: Edits) -> Regions {
    /// Past so many nodes, the parser didn't reuse much: the whole layer is quicker.
    const NODES: usize = 100_000;
    let mut regions = Regions::of_edits(edits);
    let mut nodes = 0;
    // the nodes in the same place in both that differ inside
    let mut pairs = vec![(old.root_node(), new.root_node())];
    while let Some((old, new)) = pairs.pop() {
        if !alike(&old, &new) {
            regions.add(pad(&old.byte_range()));
            regions.add(pad(&new.byte_range()));
            continue;
        }
        let (mut old, mut new) = (Children::of(&old), Children::of(&new));
        loop {
            nodes += 1;
            if nodes > NODES {
                return Regions::all();
            }
            match (old.node(), new.node()) {
                (None, None) => break,
                (Some(a), Some(b)) if alike(&a, &b) => {
                    if old.field() != new.field() {
                        regions.add(pad(&b.byte_range()));
                    }
                    // the parser takes nodes over as they are where nothing changed
                    if a.id() != b.id() {
                        pairs.push((a, b));
                    }
                    old.advance();
                    new.advance();
                }
                (a, b) => {
                    // the one that ends first changed, the other may be found further on
                    let end = |node: &Option<Node>| node.as_ref().map_or(u32::MAX, Node::end_byte);
                    let (old_end, new_end) = (end(&a), end(&b));
                    if let Some(a) = a.filter(|_| old_end <= new_end) {
                        regions.add(pad(&a.byte_range()));
                        old.advance();
                    }
                    if let Some(b) = b.filter(|_| new_end <= old_end) {
                        regions.add(pad(&b.byte_range()));
                        new.advance();
                    }
                }
            }
        }
    }
    regions
}

/// The children of a node, one after another.
struct Children<'tree> {
    cursor: TreeCursor<'tree>,
    more: bool,
}

impl<'tree> Children<'tree> {
    fn of(node: &Node<'tree>) -> Self {
        let mut cursor = node.walk();
        let more = cursor.goto_first_child();
        Self { cursor, more }
    }

    fn node(&self) -> Option<Node<'tree>> {
        self.more.then(|| self.cursor.node())
    }

    fn field(&self) -> Option<&'tree str> {
        self.cursor.field_name()
    }

    fn advance(&mut self) {
        self.more = self.cursor.goto_next_sibling();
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
