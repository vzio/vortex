//! The Index: Codex's way through a repository, a list of rows with room beside it for what the
//! cursor is on.
//!
//! - **The path**, on the left when the screen is wide enough: every ancestor of the current level,
//!   the repository at the top down to the level itself (the focus, marked).
//! - **The list**, what is below the focus ([`crate::sections::sections`]): a folder's folders and
//!   files; a file's symbols, then its imports and importers; a function's callers and callees; a
//!   type's members, callers and callees. The cursor is one of them.
//! - **A row**: the name, then at the right one fact, dim (its lines of code; for an entry of a
//!   relation, where it lives), and at the edge its number.
//! - **Sections**: each but a folder's children has a heading (`Imports 3`), and an empty line
//!   before it; an empty one is its heading and why (`Callers  loading...`, given by the screen), or
//!   isn't there when that says nothing ([`SectionKind::says_none`]).
//! - **Order by weight** ([`weight`]): lines of code plus links out (import sites) and in
//!   (importers); folders first, then files, then symbols, each heaviest first (then the
//!   largest on disk, then by name), then constants of one line, and last what stands aside
//!   ([`crate::standing`]). The list may be given a settled order instead, for its numbers not to
//!   shift while facts stream in.
//! - **Numbers**: a section's items are numbered in their order from 1, so `1` is always the
//!   heaviest.
//! - **Widths** ([`columns`]): the path, the list and the room beside. When the list is longer than
//!   the screen it scrolls, keeping the cursor shown, and its last row says how many more there are
//!   and the position (`v 30 more`, `12 / 214`).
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

/// The path's width, where it has room.
pub const PATH_WIDTH: usize = 16;
/// The least screen width with the path beside the list.
pub const PATH_FROM: usize = 100;
/// The list's width, at least and at most.
pub const LIST_WIDTH: (usize, usize) = (28, 56);
/// The width of a list of code, at most.
const CODE_LIST_WIDTH: usize = 72;
/// The code beside a list of sentences keeps this width, from this width of the screen on.
pub const CODE_WIDTH: usize = 60;
pub const WIDE_FROM: usize = 120;
/// The widths of a list of code, on a screen that is too narrow for the one above, in percent.
const CODE_LIST: usize = 58;
/// The least width of the screen with the path beside a list of code and the code.
pub const CODE_PATH_FROM: usize = 136;
/// The least room for what the cursor is on: with less, the list has the whole width.
pub const BESIDE_LEAST: usize = 32;

/// Which column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The ancestors, the focus marked.
    Crumbs,
    /// The current level: what is below the focus, the cursor among it.
    Middle,
}

/// What a cell draws, for the screen's colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Paint {
    #[default]
    Blank,
    /// An index number.
    Number,
    /// The name of a folder (or a repository).
    Folder,
    /// The name of a file or a symbol.
    Name,
    /// What a row says of its node after its name.
    Text,
    /// How many more rows there are, and the position, in a list cut short.
    Marker,
    /// A section's heading.
    Heading,
    /// The name of an item that stands aside ([`crate::standing`]).
    Aside,
    /// The name of an item that is on the Folio.
    Folio,
    /// What decides in a line of code: `if`, `for`.
    Word,
    /// A way out of a function: `return`.
    Exit,
    /// The name of something that a page can be opened of.
    Link,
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

/// What a function does, and how its callers are said.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Does {
    /// The heading of its callers: `Called at 7 places`.
    pub called: String,
    /// They are one closed row, that says so much more.
    pub closed: Option<String>,
    /// When each caller gets here.
    pub ways: Vec<(NodeId, String)>,
    pub rows: Vec<Text>,
}

/// What a list holds: it says how much room it gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    Names,
    /// What is done with something, in a few words each.
    Sentences,
    /// Lines of code.
    Code,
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
    /// What an empty section says, by its node and kind (`loading...`). A note of several lines says
    /// why on its first and what to do on the next ones: a row has the first.
    pub notes: Vec<(NodeId, SectionKind, String)>,
    /// The sections no language server can fill, by node: left out (no server, no
    /// References).
    pub absent: Vec<(NodeId, SectionKind)>,
    /// The nodes on the Folio: their rows are marked (their name in [`Paint::Folio`]).
    pub on_folio: Vec<NodeId>,
    /// What the row says of the calls that only have the name of a function
    /// ([`SectionKind::Named`]), and whether they are listed under it: the row alone is a [`Text`].
    pub named: Option<(NodeId, String, bool)>,
    /// The cursor waits for the first item of its section: until there is one, it is on none.
    pub waits: bool,
    /// Sections of entries that aren't nodes, by the node they are below, after its own: the
    /// repository's Folio documents, those that mention a file or a symbol.
    pub texts: Vec<(NodeId, Section)>,
    /// The life of the focus, in sections of texts: before its own, some of which it stands for.
    pub life: Option<Vec<Section>>,
    /// The list is that of a field of the focus: its name, and its sections but its life. (The
    /// graph has no node for one.)
    pub field: Option<(String, Vec<Section>)>,
    /// What the focus, a function, does, in the place of its callees.
    pub does: Option<Does>,
    /// What is said over the list: that a server is still being asked, that there is none.
    pub note: Option<String>,
    /// The cursor on a text: entry `1` of section `0` of the middle column (then `cursor` is
    /// left alone).
    pub text_cursor: Option<(usize, usize)>,
    /// The nodes Folio documents mention, with how many do: `in 2 folios` after their name.
    pub in_folios: Vec<(NodeId, usize)>,
}

impl IndexView {
    /// What its list holds.
    pub fn holds(&self) -> Holds {
        match (&self.does, &self.life) {
            (Some(_), _) => Holds::Code,
            (None, Some(_)) => Holds::Sentences,
            (None, None) => Holds::Names,
        }
    }

    pub fn new(focus: NodeId, width: usize, height: usize) -> Self {
        Self {
            focus,
            cursor: None,
            order: None,
            scroll: 0,
            width,
            height,
            notes: Vec::new(),
            absent: Vec::new(),
            on_folio: Vec::new(),
            named: None,
            waits: false,
            texts: Vec::new(),
            life: None,
            field: None,
            does: None,
            note: None,
            text_cursor: None,
            in_folios: Vec::new(),
        }
    }
}

/// A row of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// Nothing, before a section's heading.
    Blank,
    /// Section `0`'s heading; of an empty one, with what it says instead.
    Heading(usize),
    /// Item `1` of section `0`.
    Item(usize, usize),
    /// Section `0` is empty and has no heading: what it says instead.
    Note(usize),
    /// Line `1` of what the empty section `0` says, under its first one: what to do about it.
    More(usize, usize),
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
    pub x: usize,
    pub width: usize,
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

    /// The marked item: the cursor's section and node.
    pub fn marked_item(&self) -> Option<(usize, NodeId)> {
        self.item(self.marked?)
    }

    /// The width of section `section`'s numbers.
    pub fn digits(&self, section: usize) -> usize {
        digits(self.sections.get(section).map_or(0, Section::len))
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

/// The Index of a view: its cells, its columns left to right, and the room beside them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Index {
    pub sheet: Sheet,
    pub columns: Vec<Column>,
    /// The room for what the cursor is on, when there is enough.
    pub beside: Option<Rect>,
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
}

/// The digits of `n`'s numbers: 1 for up to 9 items, 3 for 250.
pub fn digits(n: usize) -> usize {
    n.max(1).to_string().len()
}

/// The widths of the path (0: none), the list and the room beside (0: none) on a screen `width`
/// wide.
pub fn columns(width: usize, holds: Holds) -> (usize, usize, usize) {
    let path_from = match holds {
        Holds::Code => CODE_PATH_FROM,
        _ => PATH_FROM,
    };
    let path = if width >= path_from { PATH_WIDTH } else { 0 };
    let list = match holds {
        Holds::Names => width * 3 / 10,
        _ if width >= WIDE_FROM => width - path - CODE_WIDTH,
        Holds::Sentences => width * 45 / 100,
        Holds::Code => width * CODE_LIST / 100,
    };
    let (least, most) = LIST_WIDTH;
    let most = match holds {
        Holds::Code => CODE_LIST_WIDTH,
        _ => most,
    };
    let list = list.clamp(least, most);
    match width.checked_sub(path + list) {
        Some(beside) if beside >= BESIDE_LEAST => (path, list, beside),
        _ => (0, width, 0),
    }
}

/// How wide the rows of a list of code are, without their signs, on a screen `width` wide.
pub fn code_room(width: usize) -> usize {
    let (_, list, _) = columns(width, Holds::Code);
    // (the sign and a cell before them, their numbers after them)
    list.saturating_sub(2 + 3)
}
