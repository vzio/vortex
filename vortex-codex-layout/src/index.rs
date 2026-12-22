//! The Index: Codex's way through a repository, in three columns, with room for the minimap.
//!
//! - **Left, the breadcrumbs**: every ancestor of the current level, the repository at the top
//!   down to the current level's parent (the focus, marked), one line each with its whole name.
//! - **Middle, the current level**: what is below the focus ([`sections::sections`]): a
//!   folder's folders and files; a file's symbols, then its imports and importers; a function's
//!   callers and callees; a type's members, callers and callees. The cursor is one of them.
//! - **Right, what is below the cursor's item**: the same sections for it.
//! - **Sections**: each but a folder's children has a heading (`Imports (3)`); each is numbered
//!   on its own; an empty one says why (`loading...`, given by the screen) or `none`.
//! - **Order by weight** ([`weight`]): lines of code plus links out (import sites) and in
//!   (importers); folders first, then files, then symbols, each heaviest first (then the
//!   largest on disk, then by name). The middle column may be given a settled order instead,
//!   for its numbers not to shift while facts stream in.
//! - **Tiers**: every item of a column has the same form, the richest that lets the whole column
//!   fit: a *full* card (its name and everything [`cards::contents`] says), a *compact* card (its
//!   name and one line, [`compact_line`]) or a *block* (`■ auth.rs - 124 loc`). An entry of a
//!   relation (an import, a caller) says where it lives instead (`■ login() - .../auth/login.rs`,
//!   trimmed to what the column shows: [`sections::trimmed`]).
//! - **Index numbers**: a section's items are numbered in their order from 1, zero-padded to
//!   its count (`1`-`4`, `001`-`250`), so `1` is always the heaviest.
//! - **Widths**: each column takes the width its text needs, between a least and a most; the
//!   minimap takes the rest when that is at least [`MINIMAP_MIN`] columns (and the view wants
//!   it), after a separator. The middle column flows into sub-columns while there is width
//!   (taken from the minimap down to its least); past that, it scrolls, keeping the cursor
//!   shown, with arrows (`^ 12 more`, `v 30 more`) and the position (`12 / 214`).
//! - **No connections** in the columns: the minimap draws them ([`crate::minimap`]).
//!
//! Pure and deterministic, as the rest of the crate: the same graph and view give the same
//! cells.

use std::ops::Range;

use crate::graph::NodeId;
use crate::layout::Rect;
use crate::sections::{Section, SectionKind, Text};

mod draw;
mod items;
mod plan;
#[cfg(test)]
mod tests;

pub use draw::*;
pub use items::*;
pub use plan::*;

/// Cells between columns.
pub const GAP: usize = 1;
/// The breadcrumbs' width, at least and at most.
pub const CRUMBS_WIDTH: (usize, usize) = (14, 32);
/// The middle column's width (each of its sub-columns).
pub const MIDDLE_WIDTH: (usize, usize) = (26, 40);
/// The right column's width.
pub const RIGHT_WIDTH: (usize, usize) = (22, 36);
/// The least width the minimap is drawn in: narrower, it wouldn't show a shape.
pub const MINIMAP_MIN: usize = 40;

/// The form every item of a column takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// A card with all it says.
    Full,
    /// A card with its name and one line.
    Compact,
    /// One line: `■ auth.rs - 124 loc`.
    Block,
}

/// Which column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The ancestors, the focus marked.
    Crumbs,
    /// The current level: what is below the focus, the cursor among it.
    Middle,
    /// What is below the cursor's item.
    Right,
}

/// What a cell draws, for the screen's colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Paint {
    #[default]
    Blank,
    /// A card's frame.
    Border,
    /// An index number.
    Number,
    /// The name of a folder (or a repository).
    Folder,
    /// The name of a file or a symbol.
    Name,
    /// A block's square.
    Mark,
    /// What a card or a block says of its node.
    Text,
    /// The arrows and the position of a column cut short.
    Marker,
    /// A section's heading.
    Heading,
    /// The line between the columns and the minimap.
    Separator,
    /// The name and square of an item that is on the Folio.
    Folio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glyph {
    pub ch: char,
    pub paint: Paint,
}

impl Default for Glyph {
    fn default() -> Self {
        Self {
            ch: ' ',
            paint: Paint::Blank,
        }
    }
}

/// The Index's cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub width: usize,
    pub height: usize,
    cells: Vec<Glyph>,
}

impl Sheet {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![Glyph::default(); width * height],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> Glyph {
        self.cells[y * self.width + x]
    }

    fn put(&mut self, x: usize, y: usize, ch: char, paint: Paint) {
        if x < self.width && y < self.height {
            self.cells[y * self.width + x] = Glyph { ch, paint };
        }
    }

    /// Writes `text` from `x`, at most `width` cells; returns the cells written.
    fn text(&mut self, x: usize, y: usize, text: &str, width: usize, paint: Paint) -> usize {
        let mut written = 0;
        for ch in text.chars().take(width) {
            self.put(x + written, y, ch, paint);
            written += 1;
        }
        written
    }

    /// The cells as text, one line per row, trailing blanks cut.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for y in 0..self.height {
            let line: String = (0..self.width).map(|x| self.get(x, y).ch).collect();
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }
}

/// What to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexView {
    /// The focus: the current level is what is below it.
    pub focus: NodeId,
    /// The cursor: a section of the middle column and one of its items (else the first item is
    /// marked).
    pub cursor: Option<(usize, NodeId)>,
    /// The middle column's settled order, by section; items a section doesn't have come after
    /// it, by weight.
    pub order: Option<Vec<Vec<NodeId>>>,
    /// The first entry of the middle column shown last time: it moves only as far as the cursor
    /// needs.
    pub scroll: usize,
    pub width: usize,
    pub height: usize,
    /// What an empty section says, by its node and kind (`loading...`); `none` otherwise. A
    /// note of several lines says why on its first and what to do on the next ones: on one
    /// line each where cards have room, else on one line ([`one_line`]).
    pub notes: Vec<(NodeId, SectionKind, String)>,
    /// Leave room for the minimap when there is enough.
    pub minimap: bool,
    /// The sections no language server can fill, by node: left out (no server, no
    /// References).
    pub absent: Vec<(NodeId, SectionKind)>,
    /// The nodes on the Folio: their rows are marked (their name and square in
    /// [`Paint::Folio`]).
    pub on_folio: Vec<NodeId>,
    /// Sections of entries that aren't nodes, by the node they are below, after its own: the
    /// repository's Folio documents, those that mention a file or a symbol.
    pub texts: Vec<(NodeId, Section)>,
    /// The cursor on a text: entry `1` of section `0` of the middle column (then `cursor` is
    /// left alone).
    pub text_cursor: Option<(usize, usize)>,
    /// What is below the text under the cursor, in the right column: a document's outline.
    pub outline: Vec<Text>,
    /// The nodes Folio documents mention, with how many do: `in 2 folios` after their name.
    pub in_folios: Vec<(NodeId, usize)>,
}

impl IndexView {
    pub fn new(focus: NodeId, width: usize, height: usize) -> Self {
        Self {
            focus,
            cursor: None,
            order: None,
            scroll: 0,
            width,
            height,
            notes: Vec::new(),
            minimap: false,
            absent: Vec::new(),
            on_folio: Vec::new(),
            texts: Vec::new(),
            text_cursor: None,
            outline: Vec::new(),
            in_folios: Vec::new(),
        }
    }
}

/// A row (or a card) of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// Section `0`'s heading.
    Heading(usize),
    /// Item `1` of section `0`.
    Item(usize, usize),
    /// Section `0` is empty: what it says instead.
    Note(usize),
}

/// A column as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub role: Role,
    /// Whose sections it lists (the breadcrumbs: the focus).
    pub parent: NodeId,
    /// All of them, in order (not only those shown).
    pub sections: Vec<Section>,
    /// Its rows: headings, items and notes, in order.
    pub entries: Vec<Entry>,
    /// What it says when it has no sections (a field), or above them (a data file's size).
    pub note: Option<String>,
    pub tier: Tier,
    /// Its left edge and the width of each sub-column.
    pub x: usize,
    pub width: usize,
    pub sub_columns: usize,
    /// The entries shown.
    pub shown: Range<usize>,
    /// Where each shown entry is, in order (the first is `shown.start`'s).
    pub rects: Vec<Rect>,
    /// The cursor's entry (the middle column), the focus's (the breadcrumbs).
    pub marked: Option<usize>,
}

impl Column {
    /// The rectangle of entry `entry`, if shown.
    pub fn rect(&self, entry: usize) -> Option<Rect> {
        self.shown
            .contains(&entry)
            .then(|| self.rects[entry - self.shown.start])
    }

    /// The section and node of entry `entry`, if an item.
    pub fn item(&self, entry: usize) -> Option<(usize, NodeId)> {
        match self.entries.get(entry)? {
            Entry::Item(section, index) => {
                Some((*section, *self.sections[*section].items.get(*index)?))
            }
            _ => None,
        }
    }

    /// The text of entry `entry`, if an entry that isn't a node: its section and index.
    pub fn text(&self, entry: usize) -> Option<(usize, usize, &Text)> {
        match self.entries.get(entry)? {
            Entry::Item(section, index) => {
                Some((*section, *index, self.sections[*section].text(*index)?))
            }
            _ => None,
        }
    }

    /// The entry of `id` in section `section`.
    pub fn entry_of(&self, section: usize, id: NodeId) -> Option<usize> {
        self.entries.iter().position(|entry| {
            matches!(entry, Entry::Item(s, i) if *s == section && self.sections[*s].items.get(*i) == Some(&id))
        })
    }

    /// The marked item: the cursor's section and node.
    pub fn marked_item(&self) -> Option<(usize, NodeId)> {
        self.item(self.marked?)
    }

    /// The width of section `section`'s numbers.
    pub fn digits(&self, section: usize) -> usize {
        digits(self.sections.get(section).map_or(0, Section::len))
    }

    /// Item `index` (from 0) of section `section` with its number, as drawn: `007`.
    pub fn number(&self, section: usize, index: usize) -> String {
        number(index, self.digits(section))
    }

    /// Every item, in order, with its section.
    pub fn items(&self) -> impl Iterator<Item = (usize, NodeId)> + '_ {
        self.sections
            .iter()
            .enumerate()
            .flat_map(|(at, section)| section.items.iter().map(move |&id| (at, id)))
    }

    /// The items shown.
    pub fn shown_items(&self) -> impl Iterator<Item = (usize, NodeId)> + '_ {
        self.shown.clone().filter_map(|entry| self.item(entry))
    }
}

/// The Index of a view: its cells, its columns left to right, and the minimap's room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Index {
    pub sheet: Sheet,
    pub columns: Vec<Column>,
    /// Where the minimap goes (right of the separator), when there is room and the view wants
    /// it.
    pub minimap: Option<Rect>,
}

impl Index {
    pub fn column(&self, role: Role) -> Option<&Column> {
        self.columns.iter().find(|column| column.role == role)
    }

    /// The current level's column.
    pub fn middle(&self) -> Option<&Column> {
        self.column(Role::Middle)
    }

    /// The first entry of the middle column shown: the view's next `scroll`.
    pub fn scroll(&self) -> usize {
        self.middle().map_or(0, |column| column.shown.start)
    }

    /// The cursor's item: its section and node.
    pub fn hovered(&self) -> Option<(usize, NodeId)> {
        self.middle()?.marked_item()
    }

    /// Where `id` is drawn in the middle column (its first entry).
    pub fn rect_of(&self, id: NodeId) -> Option<Rect> {
        let column = self.middle()?;
        let entry = (0..column.entries.len()).find(|&e| column.item(e).map(|i| i.1) == Some(id))?;
        column.rect(entry)
    }
}

/// The digits of `n`'s numbers: 1 for up to 9 items, 3 for 250.
pub fn digits(n: usize) -> usize {
    n.max(1).to_string().len()
}

/// Item `index` (from 0) numbered from 1, zero-padded to `digits`.
pub fn number(index: usize, digits: usize) -> String {
    format!("{:0digits$}", index + 1)
}
