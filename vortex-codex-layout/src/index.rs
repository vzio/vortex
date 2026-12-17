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

use crate::cards::{self, Facts, BLIP, MAX_LINES, NOT_SCANNED};
use crate::graph::{Graph, Kind, NodeId};
use crate::layout::Rect;
use crate::sections::{self, Section, SectionKind, Text};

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

/// A node's weight: its lines of code plus its links out and in, with everything under it.
/// Links out are its import sites as tree-sitter counts them (known at once); links in are its
/// importers from outside it, as the language servers resolve the repository's imports (they
/// arrive in the background, and the order settles once they have).
pub fn weight(graph: &Graph, facts: &Facts, id: NodeId) -> u64 {
    let (importers, _) = facts.imports(id);
    graph.total_lines(id) + graph.total_sites(id) + importers as u64
}

/// Folders, then files, then symbols.
fn kind_rank(kind: Kind) -> u8 {
    match kind {
        Kind::Repo | Kind::Folder => 0,
        Kind::File => 1,
        Kind::Type | Kind::Member => 2,
        Kind::Dependency => 3,
    }
}

/// The children the Index lists of `id`: packages outside the repository are not places.
pub fn items_of(graph: &Graph, id: NodeId) -> Vec<NodeId> {
    graph
        .node(id)
        .children
        .iter()
        .copied()
        .filter(|&child| graph.node(child).kind != Kind::Dependency)
        .collect()
}

/// `ids` in the Index's order: folders, files, then symbols, each heaviest first, then the
/// largest on disk, then by name.
pub fn sort(graph: &Graph, facts: &Facts, ids: &mut [NodeId]) {
    use std::cmp::Reverse;
    type Key<'a> = (u8, Reverse<u64>, Reverse<u64>, &'a str, NodeId);
    let mut keyed: Vec<Key> = ids
        .iter()
        .map(|&id| {
            let node = graph.node(id);
            (
                kind_rank(node.kind),
                Reverse(weight(graph, facts, id)),
                Reverse(node.bytes),
                node.name.as_str(),
                id,
            )
        })
        .collect();
    keyed.sort();
    for (slot, key) in ids.iter_mut().zip(keyed) {
        *slot = key.4;
    }
}

/// The children of `id` in the Index's order.
pub fn order(graph: &Graph, facts: &Facts, id: NodeId) -> Vec<NodeId> {
    let mut items = items_of(graph, id);
    sort(graph, facts, &mut items);
    items
}

/// A section's items in a settled order: the order, without what is gone, then what it doesn't
/// have yet, by weight.
fn settled(graph: &Graph, facts: &Facts, items: Vec<NodeId>, order: &[NodeId]) -> Vec<NodeId> {
    let mut out: Vec<NodeId> = order
        .iter()
        .copied()
        .filter(|item| items.contains(item))
        .collect();
    let mut new: Vec<NodeId> = items
        .into_iter()
        .filter(|item| !out.contains(item))
        .collect();
    sort(graph, facts, &mut new);
    out.extend(new);
    out
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", cards::count(n), if n == 1 { one } else { many })
}

/// A compact card's one line: the most useful facts of a node. A folder: its folders, files
/// and lines of code; a code file: its lines of code, functions and types; a data file: its
/// size; a type: its methods and lines; a function: its lines and signature.
pub fn compact_line(graph: &Graph, id: NodeId) -> String {
    let node = graph.node(id);
    let mut parts = Vec::new();
    let loc = |n: u64| format!("{} loc", cards::count(n));
    match node.kind {
        Kind::Folder if node.unscanned => parts.push(NOT_SCANNED.to_string()),
        Kind::Repo | Kind::Folder => {
            let count = |kind: Kind| {
                node.children
                    .iter()
                    .filter(|&&child| graph.node(child).kind == kind)
                    .count() as u64
            };
            let (folders, files) = (count(Kind::Folder), count(Kind::File));
            if folders > 0 {
                parts.push(plural(folders, "folder", "folders"));
            }
            if files > 0 || folders == 0 {
                parts.push(plural(files, "file", "files"));
            }
            let lines = graph.total_lines(id);
            if lines > 0 {
                parts.push(loc(lines));
            }
        }
        Kind::File if node.lines > 0 => {
            parts.push(loc(node.lines as u64));
            let mut all = Vec::new();
            symbols(graph, id, &mut all);
            let functions = all.iter().filter(|&&s| graph.node(s).callable).count() as u64;
            let types = all
                .iter()
                .filter(|&&s| graph.node(s).kind == Kind::Type)
                .count() as u64;
            if functions > 0 {
                parts.push(plural(functions, "function", "functions"));
            }
            if types > 0 {
                parts.push(plural(types, "type", "types"));
            }
        }
        Kind::File => parts.push(cards::size(node.bytes)),
        Kind::Type => {
            if let Some(holds) = cards::holds(graph, id) {
                parts.push(holds);
            } else if let Some(detail) = &node.detail {
                parts.push(detail.clone());
            } else if !node.what.label().is_empty() {
                parts.push(node.what.label().to_string());
            }
            if node.lines > 1 {
                parts.push(loc(node.lines as u64));
            }
        }
        Kind::Member => {
            parts.push(loc(node.lines as u64));
            if let Some(detail) = &node.detail {
                parts.push(detail.clone());
            }
        }
        Kind::Dependency => parts.push("package".to_string()),
    }
    parts.join(", ")
}

/// A full card's lines: what [`cards::contents`] says, but of a symbol only what the Index
/// knows (its signature, methods and lines: calls are not gathered for it).
pub fn full_lines_of(graph: &Graph, facts: &Facts, id: NodeId) -> Vec<String> {
    let node = graph.node(id);
    if !node.kind.is_inside_file() {
        return cards::contents(graph, facts, id);
    }
    let mut lines = Vec::new();
    if let Some(detail) = &node.detail {
        lines.push(detail.clone());
    }
    match cards::holds(graph, id) {
        Some(holds) => lines.push(holds),
        None if node.detail.is_none() && !node.what.label().is_empty() => {
            lines.push(node.what.label().to_string())
        }
        None => {}
    }
    if node.lines > 0 {
        lines.push(format!("{} loc", cards::count(node.lines as u64)));
    }
    lines
}

/// The symbols of a file (or a type), depth first.
fn symbols(graph: &Graph, id: NodeId, out: &mut Vec<NodeId>) {
    for &child in &graph.node(id).children {
        if graph.node(child).kind.is_inside_file() {
            out.push(child);
            symbols(graph, child, out);
        }
    }
}

/// The first item to show so that `marked` is shown, moving `scroll` as little as possible, in
/// steps of `step` items (a whole sub-column when there are several), never past the end.
pub fn keep_visible(
    scroll: usize,
    marked: Option<usize>,
    capacity: usize,
    step: usize,
    count: usize,
) -> usize {
    let (capacity, step) = (capacity.max(1), step.max(1));
    if count <= capacity {
        return 0;
    }
    let last = (count - capacity).div_ceil(step) * step;
    let mut scroll = (scroll / step * step).min(last);
    if let Some(marked) = marked {
        if marked < scroll {
            scroll = marked / step * step;
        } else if marked >= scroll + capacity {
            scroll = (marked + 1 - capacity).div_ceil(step) * step;
        }
    }
    scroll.min(last)
}

/// A column's tier, its entries' rows and how many sub-columns it may use.
struct Plan {
    tier: Tier,
    /// Rows each entry takes (an item's top border and its content rows; a closing border
    /// after a section's last card is counted apart).
    rows: Vec<usize>,
    sub_columns: usize,
    /// Entries per sub-column.
    capacity: usize,
    /// Cut short: a row above and a row below for the arrows and the position.
    cut: bool,
}

/// A column before it is placed.
struct Draft {
    role: Role,
    parent: NodeId,
    sections: Vec<Section>,
    entries: Vec<Entry>,
    marked: Option<usize>,
    /// Content rows of each entry's full card (items only).
    full: Vec<usize>,
    /// Where each entry of a relation lives (`.../auth/login.rs`), empty for the others.
    places: Vec<String>,
    /// What each entry says after its place (`7 of 12 commits`), mostly empty.
    labels: Vec<String>,
    /// What each section says when empty.
    notes: Vec<String>,
    /// What each section with entries says after its heading (`loading...`).
    more: Vec<Option<String>>,
    note: Option<String>,
}

/// A section's heading as drawn: `Imports (3)`, or the heading alone while it is empty; what
/// it says while it still loads after it (`References (12) loading...`).
fn heading_text(section: &Section, more: Option<&str>) -> String {
    let heading = section.kind.heading().unwrap_or_default();
    let heading = match section.len() {
        0 => heading.to_string(),
        _ => format!("{heading} ({})", section.count()),
    };
    match more {
        Some(more) if !section.is_empty() => format!("{heading} {more}"),
        _ => heading,
    }
}

/// An entry's place and label together: `src/, (cycle dependency)` reads `src/ (cycle
/// dependency)`, `.../auth/login.rs, line 42`.
fn joined(place: &str, label: &str) -> String {
    match (place.is_empty(), label.is_empty()) {
        (_, true) => place.to_string(),
        (true, false) => label.to_string(),
        (false, false) if label.starts_with('(') => format!("{place} {label}"),
        (false, false) => format!("{place}, {label}"),
    }
}

/// [`joined`] in `room` characters: the place cut at a folder to leave the label whole.
fn joined_cut(place: &str, label: &str, room: usize) -> String {
    let full = joined(place, label);
    if full.chars().count() <= room || place.is_empty() {
        return cards::cut(&full, room);
    }
    let rest = full.chars().count() - place.chars().count();
    if rest >= room {
        return cards::cut(&full, room);
    }
    joined(&cards::trim_path(place, room - rest), label)
}

/// A note of several lines on one: its first line (why), `: `, the next ones (what to do).
pub fn one_line(note: &str) -> String {
    let mut lines = note.lines();
    let first = lines.next().unwrap_or("");
    let rest: Vec<&str> = lines.collect();
    if rest.is_empty() {
        first.to_string()
    } else {
        format!("{first}: {}", rest.join(" "))
    }
}

/// The entries of `sections`: each one's heading (if it has one), then its items, or a note
/// when it has none.
fn entries_of(sections: &[Section]) -> Vec<Entry> {
    let mut entries = Vec::new();
    for (at, section) in sections.iter().enumerate() {
        if section.kind.heading().is_some() {
            entries.push(Entry::Heading(at));
        }
        if section.is_empty() {
            entries.push(Entry::Note(at));
        }
        entries.extend((0..section.len()).map(|index| Entry::Item(at, index)));
    }
    entries
}

/// The column of what is below `id`: its sections (in `order` where given), the notes of the
/// empty ones, where each relation's entry lives, and its items' full cards' rows.
fn draft(
    graph: &Graph,
    facts: &Facts,
    view: &IndexView,
    role: Role,
    id: NodeId,
    order: Option<&[Vec<NodeId>]>,
) -> Draft {
    let mut sections = sections::sections(graph, facts, id);
    sections.retain(|section| !view.absent.contains(&(id, section.kind)));
    if let Some(order) = order {
        for (section, held) in sections.iter_mut().zip(order) {
            section.items = settled(graph, facts, std::mem::take(&mut section.items), held);
        }
    }
    sections.extend(
        view.texts
            .iter()
            .filter(|(node, _)| *node == id)
            .map(|(_, section)| section.clone()),
    );
    if !view.in_folios.is_empty() {
        // what Folio documents mention says so after its name, where nothing else is said
        for section in sections.iter_mut().filter(|s| !s.kind.is_relation()) {
            for &item in &section.items {
                let Some((_, count)) = view.in_folios.iter().find(|(node, _)| *node == item) else {
                    continue;
                };
                section
                    .labels
                    .entry(item)
                    .or_insert_with(|| in_folios(*count));
            }
        }
    }
    text_draft(graph, facts, view, role, id, sections)
}

/// `in 2 folios`.
pub fn in_folios(count: usize) -> String {
    match count {
        1 => "in 1 folio".to_string(),
        n => format!("in {n} folios"),
    }
}

/// The column of `sections`, below `id`.
fn text_draft(
    graph: &Graph,
    facts: &Facts,
    view: &IndexView,
    role: Role,
    id: NodeId,
    sections: Vec<Section>,
) -> Draft {
    let entries = entries_of(&sections);
    let note_of = |section: &Section| {
        view.notes
            .iter()
            .find(|(node, kind, _)| *node == id && *kind == section.kind)
            .map(|(_, _, note)| note.clone())
    };
    let notes = sections
        .iter()
        .map(|section| note_of(section).unwrap_or_else(|| "none".to_string()))
        .collect();
    let more = sections
        .iter()
        .map(|section| note_of(section).map(|note| one_line(&note)))
        .collect();
    // the places of the relations' entries in the repository (not packages), trimmed together
    // with the node itself
    let in_repository = |node: NodeId| graph.file_of(node).is_some();
    let related: Vec<NodeId> = std::iter::once(id)
        .chain(
            sections
                .iter()
                .filter(|section| section.kind.is_relation())
                .flat_map(|section| section.items.iter().copied())
                .filter(|&node| in_repository(node)),
        )
        .collect();
    let trimmed = if related.len() > 1 {
        sections::trimmed(graph, &related)
    } else {
        Vec::new()
    };
    let mut place_of = std::collections::HashMap::new();
    for (&node, path) in related.iter().zip(&trimmed).skip(1) {
        let place = if graph.node(node).kind == Kind::File {
            // a file's folder: its name is already said
            path.rsplit_once('/')
                .map_or(String::new(), |(folder, _)| format!("{folder}/"))
        } else {
            path.clone()
        };
        place_of.insert(node, place);
    }
    let mut full = Vec::with_capacity(entries.len());
    let mut places = Vec::with_capacity(entries.len());
    let mut labels = Vec::with_capacity(entries.len());
    for entry in &entries {
        let Entry::Item(section, index) = *entry else {
            full.push(0);
            places.push(String::new());
            labels.push(String::new());
            continue;
        };
        let Some(&item) = sections[section].items.get(index) else {
            // a text: its title, then its line
            full.push(1);
            places.push(String::new());
            labels.push(String::new());
            continue;
        };
        let place = if sections[section].kind.is_relation() {
            place_of.get(&item).cloned().unwrap_or_default()
        } else {
            String::new()
        };
        let label = sections[section]
            .label(item)
            .unwrap_or_default()
            .to_string();
        let said = !place.is_empty() || !label.is_empty();
        let lines = full_lines_of(graph, facts, item).len() + usize::from(said);
        full.push(lines.clamp(1, MAX_LINES));
        places.push(place);
        labels.push(label);
    }
    // a data or prose file says what it is above the files that change with it
    let data_file = graph.node(id).kind == Kind::File
        && !sections
            .iter()
            .any(|section| section.kind == SectionKind::Symbols);
    let note = (sections.is_empty() || data_file).then(|| sections::nothing_below(graph, id));
    Draft {
        role,
        parent: id,
        sections,
        entries,
        marked: None,
        full,
        places,
        labels,
        notes,
        more,
        note,
    }
}

/// The rows of each entry in `tier`, and the rows of the whole column.
fn rows(draft: &Draft, tier: Tier) -> (Vec<usize>, usize) {
    let rows: Vec<usize> = draft
        .entries
        .iter()
        .enumerate()
        .map(|(at, entry)| match (entry, tier) {
            (Entry::Item(..), Tier::Full) => 1 + draft.full[at],
            (Entry::Item(..), Tier::Compact) => 2,
            (Entry::Note(section), Tier::Full | Tier::Compact) => {
                draft.notes[*section].lines().count().max(1)
            }
            _ => 1,
        })
        .collect();
    let closings = match tier {
        Tier::Block => 0,
        _ => draft
            .sections
            .iter()
            .filter(|section| !section.is_empty())
            .count(),
    };
    let total = rows.iter().sum::<usize>() + closings + usize::from(draft.note.is_some());
    (rows, total)
}

/// The richest tier whose cards fit the column in `height` rows; else blocks.
fn tier_of(draft: &Draft, height: usize) -> Tier {
    [Tier::Full, Tier::Compact]
        .into_iter()
        .find(|&tier| rows(draft, tier).1 <= height)
        .unwrap_or(Tier::Block)
}

/// The plan of a column in `tier`: cards in one column; blocks in at most `most` sub-columns
/// (they are the overflow), else in all of them, cut short.
fn plan(draft: &Draft, tier: Tier, height: usize, most: usize) -> Plan {
    let (rows, _) = rows(draft, tier);
    let (count, most) = (draft.entries.len(), most.max(1));
    if tier != Tier::Block {
        return Plan {
            tier,
            rows,
            sub_columns: 1,
            capacity: count.max(1),
            cut: false,
        };
    }
    let needed = count.div_ceil(height.max(1)).max(1);
    if needed <= most {
        return Plan {
            tier,
            rows,
            sub_columns: needed,
            capacity: count.div_ceil(needed).max(1),
            cut: false,
        };
    }
    Plan {
        tier,
        rows,
        sub_columns: most,
        capacity: height.saturating_sub(2).max(1),
        cut: true,
    }
}

/// The line of an item as a block: where a relation's entry lives and its label, else what
/// says most of it.
fn block_text(graph: &Graph, facts: &Facts, id: NodeId, place: &str, label: &str) -> String {
    if place.is_empty() && label.is_empty() {
        cards::block_line(graph, facts, id)
    } else {
        format!("{} - {}", cards::title(graph, id), joined(place, label))
    }
}

/// A compact card's line: where a relation's entry lives and its label, else
/// [`compact_line`].
fn compact_text(graph: &Graph, id: NodeId, place: &str, label: &str) -> String {
    if place.is_empty() && label.is_empty() {
        compact_line(graph, id)
    } else {
        joined(place, label)
    }
}

/// A full card's lines: where a relation's entry lives (and its label) first.
fn full_text(graph: &Graph, facts: &Facts, id: NodeId, place: &str, label: &str) -> Vec<String> {
    let mut lines = Vec::new();
    if !place.is_empty() || !label.is_empty() {
        lines.push(joined(place, label));
    }
    lines.extend(full_lines_of(graph, facts, id));
    lines
}

/// The width a column's text needs in `tier`.
fn need(graph: &Graph, facts: &Facts, draft: &Draft, tier: Tier) -> usize {
    let length = |text: &str| text.chars().count();
    let mut widest = draft.note.as_deref().map_or(0, length);
    for (at, entry) in draft.entries.iter().enumerate() {
        let width = match *entry {
            Entry::Heading(section) => length(&heading_text(
                &draft.sections[section],
                draft.more[section].as_deref(),
            )),
            Entry::Note(section) => match tier {
                Tier::Block => 2 + length(&one_line(&draft.notes[section])),
                _ => 2 + draft.notes[section].lines().map(length).max().unwrap_or(0),
            },
            Entry::Item(section, index) if draft.sections[section].text(index).is_some() => {
                let text = draft.sections[section].text(index).expect("a text");
                let digits = digits(draft.sections[section].len());
                match tier {
                    Tier::Block => digits + 3 + length(&text_block(text)),
                    _ => (digits + 5 + length(&text.title)).max(4 + length(&text.line)),
                }
            }
            Entry::Item(section, index) => {
                let id = draft.sections[section].items[index];
                let digits = digits(draft.sections[section].len());
                let (place, label) = (&draft.places[at], &draft.labels[at]);
                match tier {
                    Tier::Block => digits + 3 + length(&block_text(graph, facts, id, place, label)),
                    Tier::Compact => (digits + 5 + length(&cards::title(graph, id)))
                        .max(4 + length(&compact_text(graph, id, place, label))),
                    Tier::Full => full_text(graph, facts, id, place, label)
                        .iter()
                        .take(draft.full[at])
                        .map(|line| 4 + length(line))
                        .fold(digits + 5 + length(&cards::title(graph, id)), usize::max),
                }
            }
        };
        widest = widest.max(width);
    }
    widest
}

/// The breadcrumbs: the repository down to `focus`, each one line with its whole name.
fn crumbs_draft(graph: &Graph, focus: NodeId) -> Draft {
    let mut chain: Vec<NodeId> = graph.ancestors(focus).collect();
    chain.reverse();
    let entries = (0..chain.len())
        .map(|index| Entry::Item(0, index))
        .collect();
    let count = chain.len();
    Draft {
        role: Role::Crumbs,
        parent: focus,
        sections: vec![Section::new(SectionKind::Children, chain)],
        entries,
        marked: count.checked_sub(1),
        full: vec![0; count],
        places: vec![String::new(); count],
        labels: vec![String::new(); count],
        notes: vec![String::new()],
        more: vec![None],
        note: None,
    }
}

/// The breadcrumbs' width: the longest name with its mark.
fn crumbs_need(graph: &Graph, draft: &Draft) -> usize {
    draft.sections[0]
        .items
        .iter()
        .map(|&id| 2 + cards::title(graph, id).chars().count())
        .max()
        .unwrap_or(0)
}

/// The widths of the breadcrumbs, the middle and the right column on a screen `width` wide:
/// each its need, narrowed to its least when they don't fit (the right column first, then the
/// breadcrumbs, then the middle), then left out (the right column, then the breadcrumbs).
fn fit(
    width: usize,
    crumbs: usize,
    middle: usize,
    right: Option<usize>,
) -> (Option<usize>, usize, Option<usize>) {
    let total = |crumbs: Option<usize>, middle: usize, right: Option<usize>| {
        crumbs.map_or(0, |c| c + GAP) + middle + right.map_or(0, |r| r + GAP)
    };
    let (mut crumbs, mut middle, mut right) = (Some(crumbs), middle, right);
    let mut over = total(crumbs, middle, right).saturating_sub(width);
    let narrow = |value: &mut usize, least: usize, over: &mut usize| {
        let by = value.saturating_sub(least).min(*over);
        *value -= by;
        *over -= by;
    };
    if let Some(right) = right.as_mut() {
        narrow(right, RIGHT_WIDTH.0, &mut over);
    }
    if let Some(crumbs) = crumbs.as_mut() {
        narrow(crumbs, CRUMBS_WIDTH.0, &mut over);
    }
    narrow(&mut middle, MIDDLE_WIDTH.0, &mut over);
    if total(crumbs, middle, right) > width {
        right = None;
    }
    if total(crumbs, middle, right) > width {
        crumbs = None;
    }
    (crumbs, middle.min(width), right)
}

/// Draws the Index of `view`.
pub fn index(graph: &Graph, facts: &Facts, view: &IndexView) -> Index {
    let (width, height) = (view.width, view.height);
    let mut sheet = Sheet::new(width, height);

    // the current level, its cursor, what is below the cursor
    let mut middle = draft(
        graph,
        facts,
        view,
        Role::Middle,
        view.focus,
        view.order.as_deref(),
    );
    let at = |section: usize, id: NodeId| {
        middle.entries.iter().position(|entry| {
            matches!(entry, Entry::Item(s, i) if *s == section && middle.sections[*s].items.get(*i) == Some(&id))
        })
    };
    let on_text = view
        .text_cursor
        .filter(|&(section, index)| {
            middle
                .sections
                .get(section)
                .is_some_and(|s| s.text(index).is_some())
        })
        .and_then(|(section, index)| {
            middle
                .entries
                .iter()
                .position(|entry| *entry == Entry::Item(section, index))
        });
    middle.marked = on_text.or_else(|| {
        view.cursor
            .and_then(|(section, id)| {
                // the cursor's node in its section, else anywhere (it moved between sections)
                at(section, id)
                    .or_else(|| (0..middle.sections.len()).find_map(|section| at(section, id)))
            })
            .or_else(|| {
                // the cursor's section's first item (the cursor waits on the focus), else the first
                let section = view.cursor.map_or(0, |(section, _)| section);
                let first_in = |wanted: Option<usize>| {
                    middle.entries.iter().position(|entry| match entry {
                        Entry::Item(section, _) => wanted.is_none_or(|wanted| *section == wanted),
                        _ => false,
                    })
                };
                first_in(Some(section)).or_else(|| first_in(None))
            })
    });
    let cursor = middle.marked.and_then(|entry| match middle.entries[entry] {
        Entry::Item(section, index) => middle.sections[section].items.get(index).copied(),
        _ => None,
    });
    let right = match cursor {
        Some(cursor) => Some(draft(graph, facts, view, Role::Right, cursor, None)),
        // a text: what is below it
        None if on_text.is_some() && !view.outline.is_empty() => {
            let outline = Section::of_texts(SectionKind::Outline, view.outline.clone());
            Some(text_draft(
                graph,
                facts,
                view,
                Role::Right,
                view.focus,
                vec![outline],
            ))
        }
        None => None,
    };
    let crumbs = crumbs_draft(graph, view.focus);

    // the widths: each column its need; the minimap the rest when it is enough, less what the
    // middle column's sub-columns take of it
    let middle_tier = tier_of(&middle, height);
    let right_tier = right.as_ref().map(|right| tier_of(right, height));
    let clamp = |need: usize, (least, most): (usize, usize)| need.clamp(least, most);
    let (crumbs_width, mut middle_width, mut right_width) = fit(
        width,
        clamp(crumbs_need(graph, &crumbs), CRUMBS_WIDTH),
        clamp(need(graph, facts, &middle, middle_tier), MIDDLE_WIDTH),
        right
            .as_ref()
            .zip(right_tier)
            .map(|(right, tier)| clamp(need(graph, facts, right, tier), RIGHT_WIDTH)),
    );
    let used =
        crumbs_width.map_or(0, |c| c + GAP) + middle_width + right_width.map_or(0, |r| r + GAP);
    let mut rest = width.saturating_sub(used);
    let minimap = view.minimap && rest >= MINIMAP_MIN + GAP;
    let reserve = if minimap { MINIMAP_MIN + GAP } else { 0 };
    let most = 1 + (rest - reserve) / (middle_width + GAP);
    let middle_plan = plan(&middle, middle_tier, height, most);
    rest -= (middle_plan.sub_columns - 1) * (middle_width + GAP);
    if !minimap {
        // without the minimap, what is left widens the columns
        if middle_plan.sub_columns == 1 {
            let wider = rest.min(MIDDLE_WIDTH.1.saturating_sub(middle_width));
            middle_width += wider;
            rest -= wider;
        }
        if let Some(right_width) = right_width.as_mut() {
            let wider = rest.min(RIGHT_WIDTH.1.saturating_sub(*right_width));
            *right_width += wider;
        }
    }

    let mut columns = Vec::new();
    let mut x = 0;
    if let Some(crumbs_width) = crumbs_width {
        columns.push(place_crumbs(&mut sheet, graph, crumbs, crumbs_width));
        x += crumbs_width + GAP;
    }
    let sub_columns = middle_plan.sub_columns;
    columns.push(place(
        &mut sheet,
        graph,
        facts,
        middle,
        middle_plan,
        x,
        middle_width,
        view.scroll,
    ));
    x += sub_columns * (middle_width + GAP) - GAP;
    if let (Some(right), Some(tier), Some(right_width)) = (right, right_tier, right_width) {
        let plan = plan(&right, tier, height, 1);
        columns.push(place(
            &mut sheet,
            graph,
            facts,
            right,
            plan,
            x + GAP,
            right_width,
            0,
        ));
        x += GAP + right_width;
    }
    let minimap = minimap.then(|| {
        // the separator, then the minimap to the right edge
        let separator = x + GAP;
        for y in 0..height {
            sheet.put(separator, y, '│', Paint::Separator);
        }
        let left = separator + 1;
        Rect::new(
            left as i32,
            0,
            width.saturating_sub(left) as i32,
            height as i32,
        )
    });
    mark_folio(&mut sheet, &columns, &view.on_folio);
    Index {
        sheet,
        columns,
        minimap,
    }
}

/// The rows of the items on the Folio: their names and squares in [`Paint::Folio`].
fn mark_folio(sheet: &mut Sheet, columns: &[Column], on_folio: &[NodeId]) {
    if on_folio.is_empty() {
        return;
    }
    for column in columns {
        for entry in column.shown.clone() {
            let (Some((_, id)), Some(rect)) = (column.item(entry), column.rect(entry)) else {
                continue;
            };
            if !on_folio.contains(&id) {
                continue;
            }
            for y in rect.y.max(0)..rect.bottom() {
                for x in rect.x.max(0)..rect.right() {
                    let (x, y) = (x as usize, y as usize);
                    if x >= sheet.width || y >= sheet.height {
                        continue;
                    }
                    let glyph = sheet.get(x, y);
                    if matches!(glyph.paint, Paint::Name | Paint::Folder | Paint::Mark) {
                        sheet.put(x, y, glyph.ch, Paint::Folio);
                    }
                }
            }
        }
    }
}

/// Places and draws the breadcrumbs: one line each, the root first; when they are more than
/// the rows, the root, `...`, then the nearest.
fn place_crumbs(sheet: &mut Sheet, graph: &Graph, draft: Draft, width: usize) -> Column {
    let height = sheet.height;
    let chain = &draft.sections[0].items;
    let count = chain.len();
    let start = if count > height && height >= 3 {
        count - (height - 2)
    } else {
        0
    };
    let mut y = 0;
    if start > 0 {
        crumb(sheet, graph, chain[0], y, width);
        sheet.text(0, 1, "...", width, Paint::Marker);
        y = 2;
    }
    let mut rects = Vec::new();
    for &id in &chain[start..count.min(start + height)] {
        crumb(sheet, graph, id, y, width);
        rects.push(Rect::new(0, y as i32, width as i32, 1));
        y += 1;
    }
    let shown = start..(start + rects.len());
    Column {
        role: draft.role,
        parent: draft.parent,
        sections: draft.sections,
        entries: draft.entries,
        note: None,
        tier: Tier::Block,
        x: 0,
        width,
        sub_columns: 1,
        shown,
        rects,
        marked: draft.marked,
    }
}

/// A breadcrumb: `■ name/`, the whole name while it fits.
fn crumb(sheet: &mut Sheet, graph: &Graph, id: NodeId, y: usize, width: usize) {
    sheet.put(0, y, BLIP, Paint::Mark);
    let name = cards::cut(&cards::title(graph, id), width.saturating_sub(2));
    sheet.text(2, y, &name, width.saturating_sub(2), name_paint(graph, id));
}

/// Places and draws a column.
#[allow(clippy::too_many_arguments)]
fn place(
    sheet: &mut Sheet,
    graph: &Graph,
    facts: &Facts,
    draft: Draft,
    plan: Plan,
    x: usize,
    width: usize,
    scroll: usize,
) -> Column {
    let count = draft.entries.len();
    let total = plan.capacity * plan.sub_columns;
    let step = if plan.sub_columns > 1 {
        plan.capacity
    } else {
        1
    };
    let start = if plan.cut {
        let from = if draft.role == Role::Middle {
            scroll
        } else {
            0
        };
        keep_visible(from, draft.marked, total, step, count)
    } else {
        0
    };
    let shown = start..(start + total).min(count);
    let top = usize::from(plan.cut);
    let mut rects = Vec::new();
    let mut y_note = 0;
    if let Some(note) = &draft.note {
        sheet.text(x, 0, note, width, Paint::Text);
        y_note = 1;
    }
    for (sub, chunk) in draft.entries[shown.clone()]
        .chunks(plan.capacity)
        .enumerate()
    {
        let left = x + sub * (width + GAP);
        let mut y = top + y_note;
        for (row, entry) in chunk.iter().enumerate() {
            let at = shown.start + sub * plan.capacity + row;
            let rows = plan.rows[at];
            rects.push(Rect::new(left as i32, y as i32, width as i32, rows as i32));
            match *entry {
                Entry::Heading(section) => {
                    let text =
                        heading_text(&draft.sections[section], draft.more[section].as_deref());
                    sheet.text(left, y, &text, width, Paint::Heading);
                }
                Entry::Note(section) => {
                    let note = &draft.notes[section];
                    let lines = match plan.tier {
                        Tier::Block => vec![one_line(note)],
                        _ => note.lines().map(str::to_string).collect(),
                    };
                    for (line, text) in lines.iter().take(rows.max(1)).enumerate() {
                        sheet.text(
                            left + 2,
                            y + line,
                            text,
                            width.saturating_sub(2),
                            Paint::Text,
                        );
                    }
                }
                Entry::Item(section, index) if draft.sections[section].text(index).is_some() => {
                    let text = draft.sections[section].text(index).expect("a text");
                    let count = draft.sections[section].len();
                    let number = number(index, digits(count));
                    match plan.tier {
                        Tier::Block => text_row(sheet, text, &number, left, y, width),
                        _ => {
                            let corners = if index == 0 {
                                ('┌', '┐')
                            } else {
                                ('├', '┤')
                            };
                            text_header(sheet, &text.title, &number, left, y, width, corners);
                            if rows > 1 {
                                content(sheet, &text.line, left, y + 1, width);
                            }
                            if index + 1 == count {
                                bottom(sheet, left, y + rows, width);
                                y += 1;
                            }
                        }
                    }
                }
                Entry::Item(section, index) => {
                    let id = draft.sections[section].items[index];
                    let number = number(index, digits(draft.sections[section].len()));
                    let (place, label) = (&draft.places[at], &draft.labels[at]);
                    match plan.tier {
                        Tier::Block => {
                            let line = block_text(graph, facts, id, place, label);
                            let said = (place.as_str(), label.as_str());
                            block(sheet, graph, id, &line, said, &number, left, y, width);
                        }
                        tier => {
                            let corners = if index == 0 {
                                ('┌', '┐')
                            } else {
                                ('├', '┤')
                            };
                            header(sheet, graph, id, &number, left, y, width, corners);
                            let lines = match tier {
                                Tier::Full => full_text(graph, facts, id, place, label),
                                _ => vec![compact_text(graph, id, place, label)],
                            };
                            for line in 0..rows - 1 {
                                let text = lines.get(line).map_or("", String::as_str);
                                if line == 0 && !(place.is_empty() && label.is_empty()) {
                                    // where it lives: cut at a folder
                                    let room = width.saturating_sub(4);
                                    let text = joined_cut(place, label, room);
                                    content(sheet, &text, left, y + 1 + line, width);
                                } else {
                                    content(sheet, text, left, y + 1 + line, width);
                                }
                            }
                            // the section's last card closes its stack
                            if index + 1 == draft.sections[section].len() {
                                bottom(sheet, left, y + rows, width);
                                y += 1;
                            }
                        }
                    }
                }
            }
            y += rows;
        }
    }
    if plan.cut {
        // the arrows at the cut edges, the position at the bottom right
        let last = x + (plan.sub_columns - 1) * (width + GAP);
        let bottom = sheet.height.saturating_sub(1);
        if shown.start > 0 {
            sheet.text(
                x,
                0,
                &format!("^ {} more", shown.start),
                width,
                Paint::Marker,
            );
        }
        if shown.end < count {
            let more = format!("v {} more", count - shown.end);
            sheet.text(last, bottom, &more, width, Paint::Marker);
        }
        // the cursor's number in its section, else the entries shown
        let position = match draft.marked.map(|marked| draft.entries[marked]) {
            Some(Entry::Item(section, index)) => {
                format!("{} / {}", index + 1, draft.sections[section].len())
            }
            _ => format!("{}-{} / {count}", shown.start + 1, shown.end),
        };
        let length = position.chars().count();
        if length < width {
            sheet.text(
                last + width - length,
                bottom,
                &position,
                width,
                Paint::Marker,
            );
        }
    }
    Column {
        role: draft.role,
        parent: draft.parent,
        sections: draft.sections,
        entries: draft.entries,
        note: draft.note,
        tier: plan.tier,
        x,
        width,
        sub_columns: plan.sub_columns,
        shown,
        rects,
        marked: draft.marked,
    }
}

/// A stack's bottom border: `└──────┘`.
fn bottom(sheet: &mut Sheet, x: usize, y: usize, width: usize) {
    if width < 2 {
        return;
    }
    sheet.put(x, y, '└', Paint::Border);
    for dx in 1..width - 1 {
        sheet.put(x + dx, y, '─', Paint::Border);
    }
    sheet.put(x + width - 1, y, '┘', Paint::Border);
}

fn name_paint(graph: &Graph, id: NodeId) -> Paint {
    match graph.node(id).kind {
        Kind::Repo | Kind::Folder => Paint::Folder,
        _ => Paint::Name,
    }
}

/// A block: `07 ■ auth.rs - 124 loc`; a relation's entry says where it lives instead, cut
/// from its start when it doesn't fit (the end tells it apart): `■ login() - ~auth/login.rs`.
#[allow(clippy::too_many_arguments)]
fn block(
    sheet: &mut Sheet,
    graph: &Graph,
    id: NodeId,
    line: &str,
    (place, label): (&str, &str),
    number: &str,
    x: usize,
    y: usize,
    width: usize,
) {
    let mut at = x;
    let mut room = width;
    let write = |sheet: &mut Sheet, text: &str, paint: Paint, at: &mut usize, room: &mut usize| {
        let written = sheet.text(*at, y, text, *room, paint);
        *at += written;
        *room -= written;
    };
    if !number.is_empty() {
        write(sheet, number, Paint::Number, &mut at, &mut room);
        write(sheet, " ", Paint::Blank, &mut at, &mut room);
    }
    write(sheet, &BLIP.to_string(), Paint::Mark, &mut at, &mut room);
    write(sheet, " ", Paint::Blank, &mut at, &mut room);
    let title = cards::title(graph, id);
    let title_length = title.chars().count();
    let said = !(place.is_empty() && label.is_empty());
    let line = if said && line.chars().count() > room && title_length + 4 < room {
        let keep = room - title_length - 3;
        format!("{title} - {}", joined_cut(place, label, keep))
    } else {
        cards::cut(line, room)
    };
    let split = title_length.min(line.chars().count());
    let name: String = line.chars().take(split).collect();
    let what: String = line.chars().skip(split).collect();
    write(sheet, &name, name_paint(graph, id), &mut at, &mut room);
    write(sheet, &what, Paint::Text, &mut at, &mut room);
}

/// A card's top border, with its number and name: `┌ 07 auth.rs ─────┐`.
#[allow(clippy::too_many_arguments)]
fn header(
    sheet: &mut Sheet,
    graph: &Graph,
    id: NodeId,
    number: &str,
    x: usize,
    y: usize,
    width: usize,
    corners: (char, char),
) {
    let title = cards::title(graph, id);
    let paint = name_paint(graph, id);
    titled(sheet, (&title, paint), number, x, y, width, corners);
}

/// The top border of a text's card: `┌ 1 Auth flow ─────┐`.
fn text_header(
    sheet: &mut Sheet,
    title: &str,
    number: &str,
    x: usize,
    y: usize,
    width: usize,
    corners: (char, char),
) {
    titled(sheet, (title, Paint::Name), number, x, y, width, corners);
}

/// A top border with a number and a title.
fn titled(
    sheet: &mut Sheet,
    (title, paint): (&str, Paint),
    number: &str,
    x: usize,
    y: usize,
    width: usize,
    (left, right): (char, char),
) {
    if width < 2 {
        return;
    }
    let inner = width - 2;
    sheet.put(x, y, left, Paint::Border);
    sheet.put(x + width - 1, y, right, Paint::Border);
    for dx in 1..=inner {
        sheet.put(x + dx, y, '─', Paint::Border);
    }
    let mut at = x + 1;
    let mut room = inner;
    for (text, paint) in [
        (" ", Paint::Border),
        (number, Paint::Number),
        (" ", Paint::Border),
    ] {
        let written = sheet.text(at, y, text, room, paint);
        at += written;
        room -= written;
    }
    // the name, then a blank before the rest of the border
    let name = cards::cut(title, room.saturating_sub(1));
    let written = sheet.text(at, y, &name, room, paint);
    if written < room {
        sheet.put(at + written, y, ' ', Paint::Border);
    }
}

/// A text as a block: `1 ■ Auth flow - 2 diagrams · 3 snippets`.
fn text_block(text: &Text) -> String {
    match text.line.is_empty() {
        true => text.title.clone(),
        false => format!("{} - {}", text.title, text.line),
    }
}

/// Draws a text as a block.
fn text_row(sheet: &mut Sheet, text: &Text, number: &str, x: usize, y: usize, width: usize) {
    let mut at = x;
    let mut room = width;
    for (part, paint) in [
        (number, Paint::Number),
        (if number.is_empty() { "" } else { " " }, Paint::Blank),
        (&BLIP.to_string() as &str, Paint::Mark),
        (" ", Paint::Blank),
        (cards::cut(&text.title, room).as_str(), Paint::Name),
    ] {
        let written = sheet.text(at, y, part, room, paint);
        at += written;
        room -= written;
    }
    if !text.line.is_empty() && room > 3 {
        let rest = cards::cut(&format!(" - {}", text.line), room);
        sheet.text(at, y, &rest, room, Paint::Text);
    }
}

/// A card's content row: `│ 124 loc, 3 functions   │`.
fn content(sheet: &mut Sheet, text: &str, x: usize, y: usize, width: usize) {
    if width < 2 {
        return;
    }
    sheet.put(x, y, '│', Paint::Border);
    sheet.put(x + width - 1, y, '│', Paint::Border);
    let room = width.saturating_sub(4);
    sheet.text(x + 2, y, &cards::cut(text, room), room, Paint::Text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::EdgeKind;

    /// A repository with `src/` holding `count` files, the first the heaviest.
    fn files(count: usize) -> Graph {
        let mut graph = Graph::new("demo");
        for i in 0..count {
            let file = graph.file(&format!("src/f{i:03}.rs"), (count - i) as u32 * 10);
            for name in ["open", "read", "close"] {
                let function = graph.symbol(file, Kind::Member, name, 3);
                graph.set_callable(function, true);
                graph.set_public(function, Some(true));
            }
        }
        graph.file("README.md", 0);
        graph
    }

    fn draw(graph: &Graph, focus: &str, width: usize, height: usize) -> Index {
        let facts = Facts::new(graph);
        let focus = graph.find(focus).unwrap_or(Graph::ROOT);
        index(graph, &facts, &IndexView::new(focus, width, height))
    }

    fn names(graph: &Graph, ids: &[NodeId]) -> Vec<String> {
        ids.iter().map(|&id| graph.node(id).name.clone()).collect()
    }

    #[test]
    fn texts_follow_a_nodes_sections_and_take_the_cursor_with_their_outline() {
        let graph = files(3);
        let facts = Facts::new(&graph);
        let mut view = IndexView::new(Graph::ROOT, 100, 30);
        let documents = vec![
            Text::new("Auth flow", "2 diagrams · 1 snippet"),
            Text::new("Notes", "text only"),
        ];
        view.texts.push((
            Graph::ROOT,
            Section::of_texts(SectionKind::Folios, documents),
        ));
        let src = graph.find("src").unwrap();
        view.in_folios.push((src, 2));
        let drawn = index(&graph, &facts, &view);
        let middle = drawn.middle().unwrap();
        let kinds: Vec<SectionKind> = middle.sections.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [SectionKind::Children, SectionKind::Folios]);
        assert_eq!(middle.sections[0].label(src), Some("in 2 folios"));
        let text = drawn.sheet.to_text();
        assert!(text.contains("Folios (2)"), "{text}");
        assert!(text.contains("Auth flow"), "{text}");
        // the cursor on the second document: no node under it, its outline on the right
        view.text_cursor = Some((1, 1));
        view.outline = vec![Text::new("# Notes", "")];
        let drawn = index(&graph, &facts, &view);
        let middle = drawn.middle().unwrap();
        let (section, at, marked) = middle.text(middle.marked.unwrap()).unwrap();
        assert_eq!((section, at, marked.title.as_str()), (1, 1, "Notes"));
        assert_eq!(drawn.hovered(), None);
        let right = drawn.column(Role::Right).unwrap();
        assert_eq!(right.sections[0].kind, SectionKind::Outline);
        assert!(drawn.sheet.to_text().contains("# Notes"));
    }

    #[test]
    fn the_items_on_the_folio_are_marked() {
        let graph = files(4);
        let facts = Facts::new(&graph);
        let src = graph.find("src").unwrap();
        let marked = graph.find("src/f001.rs").unwrap();
        let mut view = IndexView::new(src, 160, 44);
        let plain = index(&graph, &facts, &view);
        let all = |sheet: &Sheet| -> Vec<(usize, usize)> {
            (0..sheet.height)
                .flat_map(|y| (0..sheet.width).map(move |x| (x, y)))
                .filter(|&(x, y)| sheet.get(x, y).paint == Paint::Folio)
                .collect()
        };
        assert!(all(&plain.sheet).is_empty());
        view.on_folio = vec![marked];
        let drawn = index(&graph, &facts, &view);
        let column = drawn.middle().unwrap();
        let entry = column
            .shown
            .clone()
            .find(|&e| column.item(e).map(|(_, id)| id) == Some(marked))
            .unwrap();
        let rect = column.rect(entry).unwrap();
        let folio = all(&drawn.sheet);
        assert!(!folio.is_empty());
        // only the marked row, and the same characters as without the mark
        for &(x, y) in &folio {
            assert!(
                rect.contains(x as i32, y as i32),
                "{x},{y} outside {rect:?}"
            );
            assert_eq!(drawn.sheet.get(x, y).ch, plain.sheet.get(x, y).ch);
        }
    }

    #[test]
    fn numbers_are_padded_to_the_section() {
        assert_eq!((digits(4), number(0, digits(4))), (1, "1".to_string()));
        assert_eq!(number(6, digits(250)), "007");
        assert_eq!(number(249, digits(250)), "250");
        assert_eq!(number(9, digits(10)), "10");
    }

    #[test]
    fn the_tier_is_the_richest_that_fits_and_one_per_column() {
        for (count, tier) in [(4, Tier::Full), (12, Tier::Compact), (250, Tier::Block)] {
            let graph = files(count);
            let drawn = draw(&graph, "src", 160, 44);
            let column = drawn.middle().unwrap();
            assert_eq!(column.sections[0].items.len(), count);
            assert_eq!(column.tier, tier, "{count} items");
            let heights: Vec<i32> = column.rects.iter().map(|rect| rect.h).collect();
            assert!(
                heights.windows(2).all(|pair| pair[0] == pair[1]),
                "{heights:?}"
            );
        }
    }

    #[test]
    fn order_is_folders_files_symbols_each_heaviest_first() {
        let mut graph = Graph::new("demo");
        graph.file("small.rs", 5);
        graph.file("big.rs", 500);
        graph.file("lib/a.rs", 1);
        graph.file("app/a.rs", 900);
        let file = graph.file("mid.rs", 50);
        let light = graph.symbol(file, Kind::Member, "light", 2);
        let heavy = graph.symbol(file, Kind::Type, "Heavy", 40);
        let facts = Facts::new(&graph);
        assert_eq!(
            names(&graph, &order(&graph, &facts, Graph::ROOT)),
            ["app", "lib", "big.rs", "mid.rs", "small.rs"]
        );
        assert_eq!(order(&graph, &facts, file), vec![heavy, light]);
    }

    #[test]
    fn import_sites_and_importers_weigh_too() {
        let mut graph = Graph::new("demo");
        let a = graph.file("a.rs", 10);
        let b = graph.file("b.rs", 12);
        let c = graph.file("c.rs", 1);
        graph.edge(c, a, EdgeKind::Imports, 1, false);
        let d = graph.file("d.rs", 1);
        graph.edge(d, a, EdgeKind::Imports, 1, false);
        graph.edge(a, d, EdgeKind::Calls, 1, false);
        graph.set_sites(c, 3);
        let facts = Facts::new(&graph);
        // a: 10 lines + 2 importers beats b's 12 lines; c: 1 line + 3 import sites beats d;
        // calls don't weigh
        assert_eq!(order(&graph, &facts, Graph::ROOT), vec![a, b, c, d]);
        assert_eq!(weight(&graph, &facts, a), 12);
    }

    #[test]
    fn three_columns_the_breadcrumbs_the_current_level_and_below_the_cursor() {
        let mut graph = Graph::new("demo");
        graph.file("src/ui/widgets/view.rs", 100);
        let file = graph.file("src/ui/widgets/editor_component.rs", 300);
        graph.symbol(file, Kind::Member, "render", 30);
        graph.file("src/main.rs", 50);
        let drawn = draw(&graph, "src/ui/widgets", 200, 40);
        let roles: Vec<(Role, String)> = drawn
            .columns
            .iter()
            .map(|column| (column.role, graph.path(column.parent)))
            .collect();
        assert_eq!(
            roles,
            [
                (Role::Crumbs, "src/ui/widgets".to_string()),
                (Role::Middle, "src/ui/widgets".to_string()),
                (
                    Role::Right,
                    "src/ui/widgets/editor_component.rs".to_string()
                ),
            ]
        );
        // every ancestor, the root first, the focus marked, whole names
        let crumbs = drawn.column(Role::Crumbs).unwrap();
        assert_eq!(
            names(&graph, &crumbs.sections[0].items),
            ["demo", "src", "ui", "widgets"]
        );
        assert_eq!(crumbs.marked, Some(3));
        let text = drawn.sheet.to_text();
        for line in ["■ demo", "■ src/", "■ ui/", "■ widgets/"] {
            assert!(text.contains(line), "{line}\n{text}");
        }
        // a file's right column: its symbols, then imports, importers, dependencies and the
        // files changing with it, each with a heading
        let right = drawn.column(Role::Right).unwrap();
        let kinds: Vec<SectionKind> = right.sections.iter().map(|section| section.kind).collect();
        assert_eq!(
            kinds,
            [
                SectionKind::Symbols,
                SectionKind::Imports,
                SectionKind::ImportedBy,
                SectionKind::Dependencies,
                SectionKind::ChangesWith,
            ]
        );
        assert!(text.contains("Symbols (1)"), "{text}");
        assert!(text.contains("Imported by"), "{text}");
        assert!(text.contains("none"), "{text}");
        // exactly three columns, however deep
        assert_eq!(drawn.columns.len(), 3);
    }

    #[test]
    fn the_breadcrumbs_keep_whole_names_however_deep() {
        let mut graph = Graph::new("demo");
        let deep = "a_long_folder_name/second_level/third/fourth/fifth/sixth/seventh";
        graph.file(&format!("{deep}/leaf.rs"), 10);
        let drawn = draw(&graph, deep, 200, 40);
        let crumbs = drawn.column(Role::Crumbs).unwrap();
        assert_eq!(crumbs.sections[0].items.len(), 8);
        let text = drawn.sheet.to_text();
        assert!(text.contains("■ a_long_folder_name/"), "{text}");
        assert!(text.contains("■ seventh/"), "{text}");
        // on a short screen: the root, then the nearest
        let short = draw(&graph, deep, 200, 5);
        let text = short.sheet.to_text();
        assert!(text.contains("■ demo"), "{text}");
        assert!(text.contains("..."), "{text}");
        assert!(text.contains("■ seventh/"), "{text}");
    }

    #[test]
    fn a_function_lists_its_callers_and_callees_numbered_each() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/auth/login.rs", 100);
        let b = graph.file("src/main.rs", 100);
        let check = graph.symbol(a, Kind::Member, "check", 10);
        let hash = graph.symbol(a, Kind::Member, "hash", 10);
        let run = graph.symbol(b, Kind::Member, "run", 10);
        let serve = graph.symbol(b, Kind::Member, "serve", 30);
        for id in [check, hash, run, serve] {
            graph.set_callable(id, true);
        }
        graph.edge(run, check, EdgeKind::Calls, 1, false);
        graph.edge(serve, check, EdgeKind::Calls, 1, false);
        graph.edge(check, hash, EdgeKind::Calls, 1, false);
        let facts = Facts::new(&graph);
        // the cursor on check, in the file's symbols: the right column is its calls
        let mut view = IndexView::new(a, 200, 40);
        view.cursor = Some((0, check));
        let drawn = index(&graph, &facts, &view);
        let right = drawn.column(Role::Right).unwrap();
        assert_eq!(right.sections[0].kind, SectionKind::Callers);
        assert_eq!(names(&graph, &right.sections[0].items), ["serve", "run"]);
        assert_eq!(names(&graph, &right.sections[1].items), ["hash"]);
        // into check: the middle column is its callers and callees, each numbered from 1
        let mut view = IndexView::new(check, 200, 40);
        view.cursor = Some((1, hash));
        let drawn = index(&graph, &facts, &view);
        let middle = drawn.middle().unwrap();
        assert_eq!(middle.marked_item(), Some((1, hash)));
        assert_eq!(middle.number(1, 0), "1");
        let text = drawn.sheet.to_text();
        assert!(text.contains("Callers (2)"), "{text}");
        assert!(text.contains("Callees (1)"), "{text}");
        // a relation's entry says where it lives
        assert!(text.contains(".../src/main.rs"), "{text}");
    }

    #[test]
    fn the_minimap_takes_the_rest_when_it_is_enough() {
        let graph = files(4);
        let facts = Facts::new(&graph);
        let src = graph.find("src").unwrap();
        let mut view = IndexView::new(src, 200, 40);
        view.minimap = true;
        let wide = index(&graph, &facts, &view);
        let room = wide.minimap.expect("room for the minimap");
        assert!(room.w as usize >= MINIMAP_MIN);
        assert_eq!(room.right() as usize, 200);
        // the separator just before it
        let separator = wide.sheet.get(room.x as usize - 1, 0);
        assert_eq!((separator.ch, separator.paint), ('│', Paint::Separator));
        // too narrow: no minimap
        view.width = 90;
        assert!(index(&graph, &facts, &view).minimap.is_none());
        // not wanted: none
        view.width = 200;
        view.minimap = false;
        assert!(index(&graph, &facts, &view).minimap.is_none());
    }

    #[test]
    fn the_middle_column_flows_into_sub_columns_and_numbers_go_on() {
        let graph = files(80);
        let drawn = draw(&graph, "src", 200, 30);
        let column = drawn.middle().unwrap();
        assert!(column.sub_columns >= 3, "{}", column.sub_columns);
        assert_eq!(column.shown, 0..80, "all shown, no scrolling");
        let text = drawn.sheet.to_text();
        assert!(text.contains("01 ■ f000.rs"), "{text}");
        assert!(text.contains("80 ■ f079.rs"), "{text}");
        assert!(!text.contains(" more"), "{text}");
    }

    #[test]
    fn a_column_without_room_scrolls_with_arrows_and_its_position() {
        let graph = files(250);
        let facts = Facts::new(&graph);
        let src = graph.find("src").unwrap();
        // one sub-column of blocks
        let mut view = IndexView::new(src, 70, 24);
        let items = order(&graph, &facts, src);
        view.cursor = Some((0, items[120]));
        let drawn = index(&graph, &facts, &view);
        let column = drawn.middle().unwrap();
        assert_eq!(column.tier, Tier::Block);
        assert!(column.shown.contains(&120));
        let text = drawn.sheet.to_text();
        assert!(
            text.contains(&format!("^ {} more", column.shown.start)),
            "{text}"
        );
        assert!(text.contains("121 / 250"), "{text}");
        // the cursor further down moves the window only as far as needed
        view.scroll = drawn.scroll();
        view.cursor = Some((0, items[column.shown.end]));
        let next = index(&graph, &facts, &view);
        assert_eq!(next.scroll(), drawn.scroll() + 1);
    }

    #[test]
    fn keep_visible_moves_as_little_as_it_can() {
        assert_eq!(keep_visible(0, Some(5), 10, 1, 100), 0);
        assert_eq!(keep_visible(0, Some(10), 10, 1, 100), 1);
        assert_eq!(keep_visible(50, Some(10), 10, 1, 100), 10);
        assert_eq!(keep_visible(95, Some(99), 10, 1, 100), 90);
        assert_eq!(keep_visible(0, Some(30), 30, 10, 100), 10);
        assert_eq!(keep_visible(0, None, 30, 10, 20), 0);
    }

    #[test]
    fn a_settled_order_holds_and_takes_new_items_last() {
        let mut graph = files(3);
        let facts = Facts::new(&graph);
        let src = graph.find("src").unwrap();
        let mut held = order(&graph, &facts, src);
        held.reverse();
        let new = graph.file("src/zzz.rs", 1000);
        let facts = Facts::new(&graph);
        let mut view = IndexView::new(src, 120, 40);
        view.order = Some(vec![held.clone()]);
        let drawn = index(&graph, &facts, &view);
        let mut expected = held;
        expected.push(new);
        assert_eq!(drawn.middle().unwrap().sections[0].items, expected);
    }

    #[test]
    fn the_columns_draw_no_connections() {
        let mut graph = files(6);
        let ids: Vec<NodeId> = graph.nodes().map(|(id, _)| id).collect();
        for pair in ids.windows(2).skip(2) {
            graph.edge(pair[0], pair[1], EdgeKind::Imports, 7, false);
        }
        let text = draw(&graph, "src", 160, 40).sheet.to_text();
        for glyph in ['━', '┃', '═', '║', '╱', '╲', '╌', '╎', '→', '←', '<'] {
            assert!(!text.contains(glyph), "{glyph} in\n{text}");
        }
    }

    #[test]
    fn full_and_compact_cards_carry_their_number_and_name_on_their_border() {
        let graph = files(4);
        let text = draw(&graph, "src", 120, 40).sheet.to_text();
        assert!(text.contains("┌ 1 f000.rs ─"), "{text}");
        assert!(text.contains("├ 2 f001.rs ─"), "{text}");
        assert!(text.contains("│ 40 loc"), "{text}");
        let graph = files(12);
        let text = draw(&graph, "src", 120, 40).sheet.to_text();
        assert!(text.contains("┌ 01 f000.rs ─"), "{text}");
    }

    #[test]
    fn a_reference_keeps_whole_segments_and_its_label_in_a_narrow_card() {
        let place = ".../server/http/api.rs";
        let label = "2 times";
        assert_eq!(
            joined_cut(place, label, 40),
            ".../server/http/api.rs, 2 times"
        );
        assert_eq!(joined_cut(place, label, 26), ".../http/api.rs, 2 times");
        assert_eq!(joined_cut(place, label, 19), ".../api.rs, 2 times");
        // no room for `.../`: the name alone, never `.../api.~`
        assert_eq!(joined_cut(place, label, 18), "api.rs, 2 times");
        // from the name alone and the label up, a name is never cut
        for room in 15..40 {
            let text = joined_cut(place, label, room);
            assert!(text.chars().count() <= room, "{text}");
            assert!(!text.contains("api.~"), "{text}");
            assert!(text.ends_with(label), "{room}: {text}");
        }
    }
}
