//! The Index: Codex's way through a repository, as columns (a file tree laid sideways).
//!
//! - **Columns**: the focus column in the middle lists the focus's children (a folder's folders
//!   and files, a file's types and functions, a type's members); the cursor is one of them. To
//!   its left, the parent columns: the focus's parent's children, the focus marked, and further
//!   ancestors while the width allows. To its right, the children column: the cursor's children.
//! - **Order by weight** ([`weight`]): lines of code plus links out (import sites) and in
//!   (importers); folders first, then files, then symbols, each heaviest first (then the
//!   largest on disk, then by name). The focus column may
//!   be given a settled order instead, for its numbers not to shift while facts stream in.
//! - **Tiers**: every item of a column has the same form, the richest that lets the whole column
//!   fit: a *full* card (its name and everything [`cards::contents`] says), a *compact* card (its
//!   name and one line, [`compact_line`]) or a *block* (`■ auth.rs - 124 loc`). Cards of a column
//!   are one stack of frames, each item's top border carrying its number and name, all of one
//!   height.
//! - **Index numbers**: items are numbered in their order from 1, zero-padded to the column's
//!   count (`1`-`4`, `001`-`250`), so `1` is always the heaviest.
//! - **Overflow**: the focus column flows into sub-columns while there is width (the numbers go
//!   on across them); past that, a column scrolls, keeping its marked item shown, with arrows
//!   (`^ 12 more`, `v 30 more`) at the cut edges and the position (`12 / 214`).
//! - **No connections**: no import or call lines, stubs or markers; the cards' counts of imports
//!   and importers stay. Calls are not gathered for the Index, so its symbols' cards don't
//!   count callers.
//!
//! Pure and deterministic, as the rest of the crate: the same graph and view give the same
//! cells.

use std::ops::Range;

use crate::cards::{self, Facts, BLIP, MAX_LINES, NOT_SCANNED};
use crate::graph::{Graph, Kind, NodeId};
use crate::layout::Rect;

/// Cells between columns.
pub const GAP: usize = 1;
/// The focus column's width (each of its sub-columns), at least and at most.
pub const FOCUS_WIDTH: (usize, usize) = (26, 40);
/// The children column's width.
pub const CHILDREN_WIDTH: (usize, usize) = (22, 36);
/// A parent column's width.
pub const PARENT_WIDTH: (usize, usize) = (20, 28);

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
    /// An ancestor's children, the way down marked.
    Parent,
    /// The focus's children, the cursor among them.
    Focus,
    /// The cursor's children.
    Children,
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
    /// The focus: the focus column lists its children.
    pub focus: NodeId,
    /// The cursor, one of the focus's children (else the first is marked).
    pub cursor: Option<NodeId>,
    /// The focus column's settled order; children it doesn't have come after it, by weight.
    pub order: Option<Vec<NodeId>>,
    /// The first item of the focus column shown last time: it moves only as far as the cursor
    /// needs.
    pub scroll: usize,
    pub width: usize,
    pub height: usize,
    /// What a column without items says, by its parent (`symbols loading`).
    pub notes: Vec<(NodeId, String)>,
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
        }
    }
}

/// A column as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub role: Role,
    /// Whose children it lists.
    pub parent: NodeId,
    /// All of them, in order (not only those shown).
    pub items: Vec<NodeId>,
    pub tier: Tier,
    /// The width of its numbers.
    pub digits: usize,
    /// Its left edge and the width of each sub-column.
    pub x: usize,
    pub width: usize,
    pub sub_columns: usize,
    /// The items shown.
    pub shown: Range<usize>,
    /// Where each shown item is, in order (the first is `shown.start`'s).
    pub rects: Vec<Rect>,
    /// The cursor (the focus column), the way down (a parent column).
    pub marked: Option<usize>,
}

impl Column {
    /// The rectangle of item `index`, if shown.
    pub fn rect(&self, index: usize) -> Option<Rect> {
        self.shown
            .contains(&index)
            .then(|| self.rects[index - self.shown.start])
    }

    /// Item `index` (from 0) with its number, as drawn: `007`.
    pub fn number(&self, index: usize) -> String {
        number(index, self.digits)
    }
}

/// The Index of a view: its cells and its columns, left to right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Index {
    pub sheet: Sheet,
    pub columns: Vec<Column>,
}

impl Index {
    pub fn focus_column(&self) -> Option<&Column> {
        self.columns
            .iter()
            .find(|column| column.role == Role::Focus)
    }

    /// The first item of the focus column shown: the view's next `scroll`.
    pub fn scroll(&self) -> usize {
        self.focus_column().map_or(0, |column| column.shown.start)
    }

    /// Where `id` is drawn in the focus column.
    pub fn rect_of(&self, id: NodeId) -> Option<Rect> {
        let column = self.focus_column()?;
        let index = column.items.iter().position(|&item| item == id)?;
        column.rect(index)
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

/// The focus column's items: the settled order, without what is gone, then what it doesn't
/// have yet, by weight.
fn settled(graph: &Graph, facts: &Facts, id: NodeId, order: &[NodeId]) -> Vec<NodeId> {
    let items = items_of(graph, id);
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
            let methods = node
                .children
                .iter()
                .filter(|&&child| graph.node(child).callable)
                .count() as u64;
            if methods > 0 {
                parts.push(plural(methods, "method", "methods"));
            } else if let Some(detail) = &node.detail {
                parts.push(detail.clone());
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
    let methods = node
        .children
        .iter()
        .filter(|&&child| graph.node(child).callable)
        .count() as u64;
    if methods > 0 {
        lines.push(plural(methods, "method", "methods"));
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

/// A column's items, its tier's rows per item and how many sub-columns it may use.
struct Plan {
    tier: Tier,
    /// Content rows under each item's top border (0 for blocks).
    lines: usize,
    sub_columns: usize,
    /// Items per sub-column.
    capacity: usize,
    /// Cut short: a row above and a row below for the arrows and the position.
    cut: bool,
}

/// Rows a stack of `items` cards of `lines` content rows takes (a block is one row, no frame).
fn rows(tier: Tier, lines: usize, items: usize) -> usize {
    match tier {
        Tier::Block => items,
        _ => items * (1 + lines) + 1,
    }
}

/// Items of `lines` content rows that fit in `height` rows.
fn capacity(tier: Tier, lines: usize, height: usize) -> usize {
    match tier {
        Tier::Block => height,
        _ => height.saturating_sub(1) / (1 + lines),
    }
}

/// The richest tier that fits `count` items in `height` rows: cards in one column, blocks in
/// at most `most` sub-columns (they are the overflow); else blocks in all of them, cut short.
fn plan(full_lines: usize, count: usize, height: usize, most: usize) -> Plan {
    let most = most.max(1);
    for (tier, lines) in [
        (Tier::Full, full_lines),
        (Tier::Compact, 1),
        (Tier::Block, 0),
    ] {
        let fits = capacity(tier, lines, height);
        if fits == 0 {
            continue;
        }
        let needed = count.div_ceil(fits).max(1);
        let room = if tier == Tier::Block { most } else { 1 };
        if needed <= room {
            let capacity = count.div_ceil(needed).max(1);
            debug_assert!(rows(tier, lines, capacity) <= height);
            return Plan {
                tier,
                lines,
                sub_columns: needed,
                capacity,
                cut: false,
            };
        }
    }
    Plan {
        tier: Tier::Block,
        lines: 0,
        sub_columns: most,
        capacity: height.saturating_sub(2).max(1),
        cut: true,
    }
}

/// The content rows of a full card in a column: its richest item's, at most [`MAX_LINES`].
fn full_lines(graph: &Graph, facts: &Facts, items: &[NodeId]) -> usize {
    items
        .iter()
        .map(|&id| full_lines_of(graph, facts, id).len())
        .max()
        .unwrap_or(1)
        .clamp(1, MAX_LINES)
}

/// A column before it is placed.
struct Draft {
    role: Role,
    parent: NodeId,
    items: Vec<NodeId>,
    marked: Option<usize>,
    full: usize,
}

/// Draws the Index of `view`.
pub fn index(graph: &Graph, facts: &Facts, view: &IndexView) -> Index {
    let (width, height) = (view.width, view.height);
    let mut sheet = Sheet::new(width, height);
    let focus = view.focus;

    // the focus column, its cursor, the cursor's children
    let items = match &view.order {
        Some(order) => settled(graph, facts, focus, order),
        None => order(graph, facts, focus),
    };
    let marked = view
        .cursor
        .and_then(|cursor| items.iter().position(|&item| item == cursor))
        .or((!items.is_empty()).then_some(0));
    let cursor = marked.map(|index| items[index]);
    let focus_draft = Draft {
        role: Role::Focus,
        parent: focus,
        full: full_lines(graph, facts, &items),
        items,
        marked,
    };
    let children_draft = cursor.map(|cursor| {
        let items = order(graph, facts, cursor);
        Draft {
            role: Role::Children,
            parent: cursor,
            full: full_lines(graph, facts, &items),
            items,
            marked: None,
        }
    });
    // the ancestors' columns, nearest first
    let mut parent_drafts = Vec::new();
    let mut below = focus;
    while let Some(parent) = graph.node(below).parent {
        let items = order(graph, facts, parent);
        let marked = items.iter().position(|&item| item == below);
        parent_drafts.push(Draft {
            role: Role::Parent,
            parent,
            full: full_lines(graph, facts, &items),
            items,
            marked,
        });
        below = parent;
    }

    // the widths: the focus column, the children column, one parent, the focus's sub-columns,
    // more parents, then what is left widens the parents and the children
    let focus_width = (width * 2 / 5)
        .clamp(FOCUS_WIDTH.0, FOCUS_WIDTH.1)
        .min(width);
    let mut rest = width - focus_width;
    let mut children_width = 0;
    if rest >= CHILDREN_WIDTH.0 + GAP {
        children_width = (width * 3 / 10)
            .clamp(CHILDREN_WIDTH.0, CHILDREN_WIDTH.1)
            .min(rest - GAP);
        rest -= children_width + GAP;
    }
    let mut parents = 0;
    if !parent_drafts.is_empty() && rest >= PARENT_WIDTH.0 + GAP {
        parents = 1;
        rest -= PARENT_WIDTH.0 + GAP;
    }
    let most = 1 + rest / (focus_width + GAP);
    let focus_plan = plan(focus_draft.full, focus_draft.items.len(), height, most);
    rest -= (focus_plan.sub_columns - 1) * (focus_width + GAP);
    while parents < parent_drafts.len() && rest >= PARENT_WIDTH.0 + GAP {
        parents += 1;
        rest -= PARENT_WIDTH.0 + GAP;
    }
    let mut parent_width = PARENT_WIDTH.0;
    if let Some(each) = rest.checked_div(parents) {
        let wider = each.min(PARENT_WIDTH.1 - PARENT_WIDTH.0);
        parent_width += wider;
        rest -= wider * parents;
    }
    if children_width > 0 {
        let wider = rest.min(CHILDREN_WIDTH.1.saturating_sub(children_width));
        children_width += wider;
    }

    // left to right: the outermost parent first
    let mut columns = Vec::new();
    let mut x = 0;
    for draft in parent_drafts.into_iter().take(parents).rev() {
        let plan = plan(draft.full, draft.items.len(), height, 1);
        columns.push(place(
            &mut sheet,
            graph,
            facts,
            draft,
            plan,
            x,
            parent_width,
            0,
            view,
        ));
        x += parent_width + GAP;
    }
    let sub_columns = focus_plan.sub_columns;
    columns.push(place(
        &mut sheet,
        graph,
        facts,
        focus_draft,
        focus_plan,
        x,
        focus_width,
        view.scroll,
        view,
    ));
    x += sub_columns * (focus_width + GAP);
    if let (Some(draft), true) = (children_draft, children_width > 0) {
        let plan = plan(draft.full, draft.items.len(), height, 1);
        columns.push(place(
            &mut sheet,
            graph,
            facts,
            draft,
            plan,
            x,
            children_width,
            0,
            view,
        ));
    }
    Index { sheet, columns }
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
    view: &IndexView,
) -> Column {
    let count = draft.items.len();
    let digits = digits(count);
    let total = plan.capacity * plan.sub_columns;
    let step = if plan.sub_columns > 1 {
        plan.capacity
    } else {
        1
    };
    let start = if plan.cut {
        let from = if draft.role == Role::Focus { scroll } else { 0 };
        keep_visible(from, draft.marked, total, step, count)
    } else {
        0
    };
    let shown = start..(start + total).min(count);
    let top = usize::from(plan.cut);
    let mut rects = Vec::new();
    let item_rows = match plan.tier {
        Tier::Block => 1,
        _ => 1 + plan.lines,
    };
    for (sub, chunk) in draft.items[shown.clone()].chunks(plan.capacity).enumerate() {
        let left = x + sub * (width + GAP);
        for (row, &id) in chunk.iter().enumerate() {
            let index = shown.start + sub * plan.capacity + row;
            let y = top + row * item_rows;
            rects.push(Rect::new(
                left as i32,
                y as i32,
                width as i32,
                item_rows as i32,
            ));
            let number = number(index, digits);
            match plan.tier {
                Tier::Block => block(sheet, graph, facts, id, &number, left, y, width),
                tier => {
                    let corners = if row == 0 {
                        ('┌', '┐')
                    } else {
                        ('├', '┤')
                    };
                    header(sheet, graph, id, &number, left, y, width, corners);
                    let lines = match tier {
                        Tier::Full => full_lines_of(graph, facts, id),
                        _ => vec![compact_line(graph, id)],
                    };
                    for line in 0..plan.lines {
                        let text = lines.get(line).map_or("", String::as_str);
                        content(sheet, text, left, y + 1 + line, width);
                    }
                }
            }
        }
        if plan.tier != Tier::Block && !chunk.is_empty() {
            let y = top + chunk.len() * item_rows;
            sheet.put(left, y, '└', Paint::Border);
            for dx in 1..width.saturating_sub(1) {
                sheet.put(left + dx, y, '─', Paint::Border);
            }
            sheet.put(left + width - 1, y, '┘', Paint::Border);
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
        let position = match draft.marked {
            Some(marked) => format!("{} / {count}", marked + 1),
            None => format!("{}-{} / {count}", shown.start + 1, shown.end),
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
    if count == 0 {
        if let Some((_, note)) = view.notes.iter().find(|(id, _)| *id == draft.parent) {
            sheet.text(x, 0, note, width, Paint::Text);
        }
    }
    Column {
        role: draft.role,
        parent: draft.parent,
        items: draft.items,
        tier: plan.tier,
        digits,
        x,
        width,
        sub_columns: plan.sub_columns,
        shown,
        rects,
        marked: draft.marked,
    }
}

fn name_paint(graph: &Graph, id: NodeId) -> Paint {
    match graph.node(id).kind {
        Kind::Repo | Kind::Folder => Paint::Folder,
        _ => Paint::Name,
    }
}

/// A block: `07 ■ auth.rs - 124 loc`.
#[allow(clippy::too_many_arguments)]
fn block(
    sheet: &mut Sheet,
    graph: &Graph,
    facts: &Facts,
    id: NodeId,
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
    write(sheet, number, Paint::Number, &mut at, &mut room);
    write(sheet, " ", Paint::Blank, &mut at, &mut room);
    write(sheet, &BLIP.to_string(), Paint::Mark, &mut at, &mut room);
    write(sheet, " ", Paint::Blank, &mut at, &mut room);
    let line = cards::cut(&cards::block_line(graph, facts, id), room);
    let title = cards::title(graph, id);
    let split = title.chars().count().min(line.chars().count());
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
    let name = cards::cut(&cards::title(graph, id), room.saturating_sub(1));
    let written = sheet.text(at, y, &name, room, name_paint(graph, id));
    if written < room {
        sheet.put(at + written, y, ' ', Paint::Border);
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

    #[test]
    fn numbers_are_padded_to_the_column() {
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
            let column = drawn.focus_column().unwrap();
            assert_eq!(column.items.len(), count);
            assert_eq!(column.tier, tier, "{count} items");
            let heights: Vec<i32> = column.rects.iter().map(|rect| rect.h).collect();
            assert!(
                heights.windows(2).all(|pair| pair[0] == pair[1]),
                "{heights:?}"
            );
            let widths: Vec<i32> = column.rects.iter().map(|rect| rect.w).collect();
            assert!(widths.windows(2).all(|pair| pair[0] == pair[1]));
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
        let names: Vec<String> = order(&graph, &facts, Graph::ROOT)
            .into_iter()
            .map(|id| graph.node(id).name.clone())
            .collect();
        assert_eq!(names, ["app", "lib", "big.rs", "mid.rs", "small.rs"]);
        assert_eq!(order(&graph, &facts, file), vec![heavy, light]);
    }

    #[test]
    fn import_sites_and_importers_weigh_too() {
        let mut graph = Graph::new("demo");
        let a = graph.file("a.rs", 10);
        let b = graph.file("b.rs", 12);
        let c = graph.file("c.rs", 1);
        graph.edge(c, a, crate::graph::EdgeKind::Imports, 1, false);
        let d = graph.file("d.rs", 1);
        graph.edge(d, a, crate::graph::EdgeKind::Imports, 1, false);
        graph.edge(a, d, crate::graph::EdgeKind::Calls, 1, false);
        graph.set_sites(c, 3);
        let facts = Facts::new(&graph);
        // a: 10 lines + 2 importers beats b's 12 lines; c: 1 line + 3 import sites beats d;
        // calls don't weigh
        assert_eq!(order(&graph, &facts, Graph::ROOT), vec![a, b, c, d]);
        assert_eq!(weight(&graph, &facts, a), 12);
        assert_eq!(weight(&graph, &facts, Graph::ROOT), 10 + 12 + 1 + 1 + 3);
    }

    #[test]
    fn columns_are_parents_focus_children() {
        let mut graph = Graph::new("demo");
        graph.file("src/ui/view.rs", 100);
        let file = graph.file("src/ui/editor.rs", 300);
        graph.symbol(file, Kind::Member, "render", 30);
        graph.file("src/main.rs", 50);
        graph.file("docs/a.md", 0);
        let drawn = draw(&graph, "src/ui", 160, 40);
        let roles: Vec<(Role, String)> = drawn
            .columns
            .iter()
            .map(|column| (column.role, graph.path(column.parent)))
            .collect();
        assert_eq!(
            roles,
            [
                (Role::Parent, String::new()),
                (Role::Parent, "src".to_string()),
                (Role::Focus, "src/ui".to_string()),
                (Role::Children, "src/ui/editor.rs".to_string()),
            ]
        );
        // the way down is marked in each parent column
        let marked: Vec<String> = drawn.columns[..2]
            .iter()
            .map(|column| graph.path(column.items[column.marked.unwrap()]))
            .collect();
        assert_eq!(marked, ["src", "src/ui"]);
        // the root has no parent column
        let root = draw(&graph, "", 160, 40);
        assert_eq!(root.columns[0].role, Role::Focus);
        // a file's column is its symbols
        let symbols = draw(&graph, "src/ui/editor.rs", 160, 40);
        let focus = symbols.focus_column().unwrap();
        assert_eq!(graph.node(focus.items[0]).name, "render");
    }

    #[test]
    fn the_focus_column_flows_into_sub_columns_and_numbers_go_on() {
        let graph = files(80);
        let drawn = draw(&graph, "src", 200, 30);
        let column = drawn.focus_column().unwrap();
        assert!(column.sub_columns >= 3, "{}", column.sub_columns);
        assert_eq!(column.shown, 0..80, "all shown, no scrolling");
        let text = drawn.sheet.to_text();
        assert!(text.contains("01 ■ f000.rs"), "{text}");
        assert!(text.contains("80 ■ f079.rs"), "{text}");
        assert!(!text.contains(" more"), "{text}");
        // the second sub-column starts where the first ends
        let last = column.rects.last().unwrap();
        assert_eq!(
            last.x as usize,
            column.x + (column.sub_columns - 1) * (column.width + GAP)
        );
    }

    #[test]
    fn a_column_without_room_scrolls_with_arrows_and_its_position() {
        let graph = files(250);
        let facts = Facts::new(&graph);
        let src = graph.find("src").unwrap();
        let mut view = IndexView::new(src, 70, 24);
        let items = order(&graph, &facts, src);
        view.cursor = Some(items[120]);
        let drawn = index(&graph, &facts, &view);
        let column = drawn.focus_column().unwrap();
        assert_eq!(column.tier, Tier::Block);
        assert!(column.shown.contains(&120));
        assert!(column.rect(120).is_some());
        let text = drawn.sheet.to_text();
        assert!(
            text.contains(&format!("^ {} more", column.shown.start)),
            "{text}"
        );
        assert!(
            text.contains(&format!("v {} more", 250 - column.shown.end)),
            "{text}"
        );
        assert!(text.contains("121 / 250"), "{text}");
        // the cursor further down moves the window only as far as needed
        view.scroll = drawn.scroll();
        view.cursor = Some(items[column.shown.end]);
        let next = index(&graph, &facts, &view);
        assert_eq!(next.scroll(), drawn.scroll() + 1);
    }

    #[test]
    fn keep_visible_moves_as_little_as_it_can() {
        assert_eq!(keep_visible(0, Some(5), 10, 1, 100), 0);
        assert_eq!(keep_visible(0, Some(10), 10, 1, 100), 1);
        assert_eq!(keep_visible(50, Some(10), 10, 1, 100), 10);
        assert_eq!(keep_visible(95, Some(99), 10, 1, 100), 90);
        // a whole sub-column at a time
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
        view.order = Some(held.clone());
        let drawn = index(&graph, &facts, &view);
        let mut expected = held;
        expected.push(new);
        assert_eq!(drawn.focus_column().unwrap().items, expected);
    }

    #[test]
    fn the_index_draws_no_connections() {
        let mut graph = files(6);
        let ids: Vec<NodeId> = graph.nodes().map(|(id, _)| id).collect();
        for pair in ids.windows(2).skip(2) {
            graph.edge(pair[0], pair[1], crate::graph::EdgeKind::Imports, 7, false);
        }
        let with = draw(&graph, "src", 160, 40);
        let text = with.sheet.to_text();
        for glyph in ['━', '┃', '═', '║', '╱', '╲', '╌', '╎', '→', '←', '>', '<']
        {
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
        assert!(text.contains("│ 120 loc"), "{text}");
    }
}
