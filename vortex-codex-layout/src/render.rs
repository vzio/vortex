//! Drawing a level of the map into character cells: the boxes of what the level shows, their
//! names where they fit, and its edges routed around them.
//!
//! - **Characters**: ASCII and the box-drawing and block characters the fork already draws.
//!   Boxes are light lines (the focus heavy); a node too small for a box at this scale is a block,
//!   `█` for the focus, `▓` named, `▒` plain.
//! - **Edges** are routed on the grid (A*: around leaf boxes, across region borders and names
//!   only at a cost, sharing cells with other edges cheaply) and drawn by weight: `─` one,
//!   `━` two to four, `═` five or more, `┄` `╏` when possibly incomplete; an arrow tip at the
//!   end, the count on the way (`3`), `*` when the edge is part of a cycle, `a/b` for a pair in
//!   both directions (drawn once).
//! - **Names** go on a box's top border (on its first row on screen when the top is above it),
//!   or right of a block; most important first, never over another name.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use crate::graph::{EdgeKind, Graph, Kind, NodeId};
use crate::layout::{Layout, Rect};
use crate::zoom::{anchor, divisor, show, Level, Show, Weights};

/// What a cell is, for its style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Class {
    #[default]
    Blank,
    /// A folder's border.
    Region,
    /// A file's or a dependency's box.
    Box,
    /// A type's or member's box.
    Member,
    /// The focus's box or block.
    Focus,
    /// A name.
    Name,
    /// The focus's name.
    FocusName,
    /// An edge.
    Edge,
    /// An arrow tip.
    Arrow,
    /// An edge's count or mark.
    Count,
    /// A note: overflow, an edge leaving the screen.
    Note,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub class: Class,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            class: Class::Blank,
        }
    }
}

/// A grid of cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Cell>,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![Cell::default(); width * height],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> Cell {
        self.cells[y * self.width + x]
    }

    /// The characters, one line per row, trailing spaces trimmed.
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for row in self.cells.chunks(self.width.max(1)) {
            let line: String = row.iter().map(|cell| cell.ch).collect();
            text.push_str(line.trim_end());
            text.push('\n');
        }
        text
    }
}

/// What to draw besides the level.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub width: usize,
    pub height: usize,
    /// At most this many edges, the heaviest; by default a number for the level.
    pub max_edges: Option<usize>,
    /// Draw references too (at the file level).
    pub references: bool,
    /// Moves the view from the anchor by this many cells (the world's edges still bound it).
    pub pan: (i32, i32),
}

impl Options {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            max_edges: None,
            references: false,
            pan: (0, 0),
        }
    }
}

/// What a drawing shows, for a header or a status line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub level: Level,
    pub divisor: i32,
    pub focus: String,
    /// Nodes drawn on the canvas.
    pub nodes: usize,
    /// Nodes the level hides by weight (in the whole map).
    pub hidden: usize,
    pub edges: usize,
    /// Edges the level has but didn't draw (over the cap, or with no route).
    pub more_edges: usize,
    /// Edges possibly incomplete among those drawn.
    pub incomplete_edges: usize,
    /// Members of the focus file with no room in its box.
    pub overflow: u32,
}

impl Summary {
    pub fn header(&self) -> String {
        let mut header = format!(
            "{} (1/{}) around {} | {} nodes, {} hidden | {} edges",
            self.level.label(),
            self.divisor,
            if self.focus.is_empty() {
                "the repository"
            } else {
                &self.focus
            },
            self.nodes,
            self.hidden,
            self.edges
        );
        if self.more_edges > 0 {
            header.push_str(&format!(" (+{} not drawn)", self.more_edges));
        }
        if self.incomplete_edges > 0 {
            header.push_str(&format!(", {} possibly incomplete", self.incomplete_edges));
        }
        if self.overflow > 0 {
            header.push_str(&format!(" | {} members without room", self.overflow));
        }
        header
    }
}

/// A drawn level.
#[derive(Debug, Clone)]
pub struct Drawing {
    pub canvas: Canvas,
    pub summary: Summary,
    /// The world cell at the canvas's top left, at this level's scale.
    pub origin: (i32, i32),
    /// The nodes drawn with their names, in the graph's order.
    pub named: Vec<NodeId>,
    /// The edges drawn: their ends at this level and their label (`3`, or `2/1` both ways).
    pub lines: Vec<(NodeId, NodeId, String)>,
}

const N: u8 = 1;
const E: u8 = 2;
const S: u8 = 4;
const W: u8 = 8;

/// Draws `level` of the map around `focus`.
pub fn render(
    graph: &Graph,
    layout: &Layout,
    focus: NodeId,
    level: Level,
    options: &Options,
) -> Drawing {
    let (width, height) = (options.width.max(1), options.height.max(1));
    let scale = divisor(level, layout, width, height);
    let anchor = anchor(graph, focus, level);
    let mut kinds = level.edge_kinds().to_vec();
    if level == Level::File && options.references {
        kinds.push(EdgeKind::References);
    }
    let weights = Weights::new(graph, anchor, &kinds);
    let shows: Vec<Show> = graph
        .nodes()
        .map(|(id, _)| show(graph, &weights, focus, level, id))
        .collect();

    // the canvas's origin: the anchor in the middle, the world's edges kept on screen
    let world = layout.world().scaled(scale);
    let center = layout
        .rect(anchor)
        .map(|rect| rect.scaled(scale).center())
        .unwrap_or(world.center());
    let center = (center.0 + options.pan.0, center.1 + options.pan.1);
    let clamp = |center: i32, size: usize, low: i32, high: i32| {
        let start = center - size as i32 / 2;
        if high - low <= size as i32 {
            low - (size as i32 - (high - low)) / 2
        } else {
            start.clamp(low, high - size as i32)
        }
    };
    let origin = (
        clamp(center.0, width, world.x, world.right()),
        clamp(center.1, height, world.y, world.bottom()),
    );
    let screen = Rect::new(0, 0, width as i32, height as i32);
    let to_screen = |rect: Rect| {
        let rect = rect.scaled(scale);
        Rect::new(rect.x - origin.0, rect.y - origin.1, rect.w, rect.h)
    };

    let mut painter = Painter::new(width, height);
    let focus_file = graph.file_of(focus);
    let is_focus = |id: NodeId| Some(id) == focus_file || id == focus;

    // the nodes drawn, outermost first
    let mut drawn: Vec<(NodeId, Rect)> = Vec::new();
    let mut hidden = 0;
    for (id, _) in graph.nodes() {
        if shows[id.index()] == Show::Hidden {
            hidden += (graph.node(id).kind != Kind::Repo) as usize;
            continue;
        }
        let Some(rect) = layout.rect(id) else {
            continue;
        };
        let rect = to_screen(rect);
        if rect.intersects(&screen) {
            drawn.push((id, rect));
        }
    }
    drawn.sort_by_key(|&(id, _)| (graph.depth(id), id));
    let has_drawn_child: Vec<bool> = {
        let mut has = vec![false; graph.len()];
        for &(id, _) in &drawn {
            if let Some(parent) = graph.node(id).parent {
                has[parent.index()] = true;
            }
        }
        has
    };
    for &(id, rect) in &drawn {
        let node = graph.node(id);
        let class = if is_focus(id) {
            Class::Focus
        } else {
            match node.kind {
                Kind::Folder | Kind::Repo => Class::Region,
                Kind::Type | Kind::Member => Class::Member,
                _ => Class::Box,
            }
        };
        if rect.w >= 3 && rect.h >= 2 {
            painter.boxed(rect, class, if class == Class::Focus { 2 } else { 1 });
            // edges go around files and members, through folders
            let leaf = !has_drawn_child[id.index()] && node.kind != Kind::Folder;
            painter.obstacle(rect, leaf);
        } else {
            let glyph = match (class, shows[id.index()]) {
                (Class::Focus, _) => '█',
                (_, Show::Named) => '▓',
                _ => '▒',
            };
            painter.block(rect, glyph, class);
            painter.obstacle(rect, node.kind != Kind::Folder);
        }
    }

    // names, most important first
    let mut named: Vec<(NodeId, Rect)> = drawn
        .iter()
        .copied()
        .filter(|&(id, _)| shows[id.index()] == Show::Named)
        .collect();
    named.sort_by(|&(a, ra), &(b, rb)| {
        let key = |id: NodeId, rect: Rect| {
            (
                Reverse(is_focus(id)),
                Reverse((weights.score(graph, id) * 100.0) as i64),
                Reverse(rect.w * rect.h),
                id,
            )
        };
        key(a, ra).cmp(&key(b, rb))
    });
    let mut named_ids: Vec<NodeId> = named.iter().map(|&(id, _)| id).collect();
    named_ids.sort();
    for (id, rect) in named {
        let node = graph.node(id);
        let mut name = node.name.clone();
        if matches!(node.kind, Kind::Folder) {
            name.push('/');
        }
        if node.incomplete {
            name.push('?');
        }
        let class = if is_focus(id) {
            Class::FocusName
        } else {
            Class::Name
        };
        painter.name(rect, &name, class);
        // a member's signature inside its box
        if let (true, Some(detail)) = (node.kind.is_inside_file(), &node.detail) {
            if rect.h >= 3 && rect.w >= 6 {
                let room = (rect.w - 2) as usize;
                let shown: String = detail.chars().take(room).collect();
                painter.text(rect.x + 1, rect.y + 1, &shown, Class::Note);
            }
        }
    }
    if level == Level::File {
        if let (Some(file), Some(rect)) = (focus_file, focus_file.and_then(|f| layout.rect(f))) {
            let overflow = layout.overflow_of(file);
            if overflow > 0 {
                let rect = to_screen(rect);
                let note = format!("+{overflow} more");
                painter.text(
                    rect.right() - 2 - note.len() as i32,
                    rect.bottom() - 1,
                    &note,
                    Class::Note,
                );
            }
        }
    }

    // edges, between the nearest drawn ancestors of their ends
    let rep = |id: NodeId| {
        graph
            .ancestors(id)
            .find(|&node| shows[node.index()] != Show::Hidden)
    };
    let mut aggregated: BTreeMap<(NodeId, NodeId), (u32, bool)> = BTreeMap::new();
    for edge in graph.edges() {
        if !kinds.contains(&edge.kind) {
            continue;
        }
        if level != Level::Repo
            && !graph.contains(anchor, edge.from)
            && !graph.contains(anchor, edge.to)
        {
            continue;
        }
        let (Some(from), Some(to)) = (rep(edge.from), rep(edge.to)) else {
            continue;
        };
        if from == to || graph.contains(from, to) || graph.contains(to, from) {
            continue;
        }
        let entry = aggregated.entry((from, to)).or_insert((0, false));
        entry.0 += edge.count;
        entry.1 |= edge.incomplete;
    }
    let cyclic = cycles(&aggregated);
    // a pair in both directions is drawn once
    let mut lines: Vec<Line> = Vec::new();
    for (&(from, to), &(count, incomplete)) in &aggregated {
        if let Some(&(back, back_incomplete)) = aggregated.get(&(to, from)) {
            if from > to {
                continue;
            }
            lines.push(Line {
                from,
                to,
                count: count + back,
                label: format!("{count}/{back}"),
                both: true,
                incomplete: incomplete || back_incomplete,
                cycle: true,
            });
        } else {
            lines.push(Line {
                from,
                to,
                count,
                label: count.to_string(),
                both: false,
                incomplete,
                cycle: cyclic.contains(&(from, to)),
            });
        }
    }
    lines.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| (a.from, a.to).cmp(&(b.from, b.to)))
    });
    let total = lines.len();
    lines.truncate(options.max_edges.unwrap_or(match level {
        Level::Repo => 10,
        Level::Folder => 12,
        Level::Neighborhood => 16,
        Level::File => 24,
    }));
    let mut edges = 0;
    let mut incomplete_edges = 0;
    let mut drawn_lines = Vec::new();
    for line in &lines {
        let (Some(from), Some(to)) = (layout.rect(line.from), layout.rect(line.to)) else {
            continue;
        };
        let (from, to) = (to_screen(from), to_screen(to));
        if !from.intersects(&screen) && !to.intersects(&screen) {
            continue;
        }
        // route from the end on screen
        let (start, goal, reversed) = if from.intersects(&screen) {
            (from, to, false)
        } else {
            (to, from, true)
        };
        if let Some(path) = painter.route(start, goal) {
            let off_screen = !goal.intersects(&screen);
            painter.draw(&path, start, goal, line, reversed, off_screen);
            if off_screen {
                let other = if reversed { line.from } else { line.to };
                let last = *path.last().unwrap();
                painter.note_near(last, &graph.node(other).name);
            }
            edges += 1;
            incomplete_edges += line.incomplete as usize;
            drawn_lines.push((line.from, line.to, line.label.clone()));
        }
    }

    let summary = Summary {
        level,
        divisor: scale,
        focus: graph.path(focus),
        nodes: drawn.len(),
        hidden,
        edges,
        more_edges: total - edges,
        incomplete_edges,
        overflow: focus_file.map_or(0, |file| layout.overflow_of(file)),
    };
    Drawing {
        canvas: painter.finish(),
        summary,
        origin,
        named: named_ids,
        lines: drawn_lines,
    }
}

/// An edge to draw: its ends at this level and what to write on it.
struct Line {
    from: NodeId,
    to: NodeId,
    count: u32,
    label: String,
    both: bool,
    incomplete: bool,
    cycle: bool,
}

/// The edges that are part of a cycle (Tarjan's strongly connected components).
fn cycles(
    edges: &BTreeMap<(NodeId, NodeId), (u32, bool)>,
) -> std::collections::HashSet<(NodeId, NodeId)> {
    let mut out: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
    for &(from, to) in edges.keys() {
        out.entry(from).or_default().push(to);
        out.entry(to).or_default();
    }
    let nodes: Vec<NodeId> = {
        let mut nodes: Vec<NodeId> = out.keys().copied().collect();
        nodes.sort();
        nodes
    };
    struct State {
        index: HashMap<NodeId, usize>,
        low: HashMap<NodeId, usize>,
        stack: Vec<NodeId>,
        on_stack: std::collections::HashSet<NodeId>,
        next: usize,
        component: HashMap<NodeId, usize>,
        components: usize,
    }
    fn visit(node: NodeId, out: &HashMap<NodeId, Vec<NodeId>>, state: &mut State) {
        state.index.insert(node, state.next);
        state.low.insert(node, state.next);
        state.next += 1;
        state.stack.push(node);
        state.on_stack.insert(node);
        for &next in &out[&node] {
            if !state.index.contains_key(&next) {
                visit(next, out, state);
                let low = state.low[&node].min(state.low[&next]);
                state.low.insert(node, low);
            } else if state.on_stack.contains(&next) {
                let low = state.low[&node].min(state.index[&next]);
                state.low.insert(node, low);
            }
        }
        if state.low[&node] == state.index[&node] {
            while let Some(top) = state.stack.pop() {
                state.on_stack.remove(&top);
                state.component.insert(top, state.components);
                if top == node {
                    break;
                }
            }
            state.components += 1;
        }
    }
    let mut state = State {
        index: HashMap::new(),
        low: HashMap::new(),
        stack: Vec::new(),
        on_stack: Default::default(),
        next: 0,
        component: HashMap::new(),
        components: 0,
    };
    for node in nodes {
        if !state.index.contains_key(&node) {
            visit(node, &out, &mut state);
        }
    }
    edges
        .keys()
        .filter(|(from, to)| state.component[from] == state.component[to])
        .copied()
        .collect()
}

/// The layers of a drawing, merged into cells at the end.
struct Painter {
    width: usize,
    height: usize,
    /// Line directions out of each cell.
    mask: Vec<u8>,
    /// The heaviest line through it: 1 light, 2 heavy, 3 double.
    weight: Vec<u8>,
    /// Lines of edges only, all possibly incomplete.
    dashed: Vec<Option<bool>>,
    class: Vec<Class>,
    /// Names, arrows, counts: over the lines.
    text: Vec<Option<(char, Class)>>,
    /// The cost of routing through each cell; `u16::MAX` can't be crossed.
    cost: Vec<u16>,
}

impl Painter {
    fn new(width: usize, height: usize) -> Self {
        let cells = width * height;
        Self {
            width,
            height,
            mask: vec![0; cells],
            weight: vec![0; cells],
            dashed: vec![None; cells],
            class: vec![Class::Blank; cells],
            text: vec![None; cells],
            cost: vec![2; cells],
        }
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height)
            .then(|| y as usize * self.width + x as usize)
    }

    fn mark(&mut self, x: i32, y: i32, bits: u8, weight: u8, class: Class) {
        if let Some(index) = self.index(x, y) {
            self.mask[index] |= bits;
            self.weight[index] = self.weight[index].max(weight);
            // an edge's cell stays an edge's: the boxes it crosses don't take it back
            if self.class[index] != Class::Edge && class > self.class[index] {
                self.class[index] = class;
            }
        }
    }

    /// A line between two cells in a row or a column.
    fn segment(&mut self, from: (i32, i32), to: (i32, i32), weight: u8, class: Class) {
        let (dx, dy) = ((to.0 - from.0).signum(), (to.1 - from.1).signum());
        let (forward, backward) = match (dx, dy) {
            (1, 0) => (E, W),
            (-1, 0) => (W, E),
            (0, 1) => (S, N),
            (0, -1) => (N, S),
            _ => return,
        };
        let mut at = from;
        while at != to {
            let next = (at.0 + dx, at.1 + dy);
            self.mark(at.0, at.1, forward, weight, class);
            self.mark(next.0, next.1, backward, weight, class);
            at = next;
        }
    }

    fn boxed(&mut self, rect: Rect, class: Class, weight: u8) {
        let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right() - 1, rect.bottom() - 1);
        self.segment((x0, y0), (x1, y0), weight, class);
        self.segment((x0, y1), (x1, y1), weight, class);
        self.segment((x0, y0), (x0, y1), weight, class);
        self.segment((x1, y0), (x1, y1), weight, class);
    }

    fn block(&mut self, rect: Rect, glyph: char, class: Class) {
        for y in rect.y..rect.bottom() {
            for x in rect.x..rect.right() {
                if let Some(index) = self.index(x, y) {
                    self.text[index] = Some((glyph, class));
                }
            }
        }
    }

    /// Routing goes around a leaf (whose inside and border can't be crossed), and crosses a
    /// region's border at a cost.
    fn obstacle(&mut self, rect: Rect, leaf: bool) {
        for y in rect.y..rect.bottom() {
            for x in rect.x..rect.right() {
                let Some(index) = self.index(x, y) else {
                    continue;
                };
                let border =
                    x == rect.x || y == rect.y || x == rect.right() - 1 || y == rect.bottom() - 1;
                if leaf {
                    self.cost[index] = u16::MAX;
                } else if border && self.cost[index] != u16::MAX {
                    self.cost[index] = self.cost[index].saturating_add(10);
                }
            }
        }
    }

    fn free(&self, x: i32, y: i32) -> bool {
        self.index(x, y)
            .is_some_and(|index| self.text[index].is_none())
    }

    fn text(&mut self, x: i32, y: i32, text: &str, class: Class) {
        for (offset, ch) in text.chars().enumerate() {
            if let Some(index) = self.index(x + offset as i32, y) {
                self.text[index] = Some((ch, class));
                if self.cost[index] != u16::MAX {
                    self.cost[index] = self.cost[index].saturating_add(30);
                }
            }
        }
    }

    /// Whether `len` cells from `(x, y)` are on the screen and empty (no name, no line).
    fn empty(&self, x: i32, y: i32, len: i32) -> bool {
        (x..x + len).all(|x| {
            self.index(x, y)
                .is_some_and(|index| self.text[index].is_none() && self.mask[index] == 0)
        })
    }

    /// A node's name: on its top border (or its first row on screen) when it fits; else just
    /// above it or right of it, where nothing is drawn; else cut to the border.
    fn name(&mut self, rect: Rect, name: &str, class: Class) {
        let len = name.chars().count() as i32;
        let boxed = rect.w >= 3 && rect.h >= 2;
        if boxed {
            let y = rect.y.max(0);
            let x = rect.x.max(-1) + 1;
            let room = (rect.right() - 1).min(self.width as i32) - x;
            if room >= len && y < self.height as i32 && (x..x + len).all(|x| self.free(x, y)) {
                self.text(x, y, name, class);
                return;
            }
        }
        // outside: above, right, left
        for (x, y) in [
            (rect.x, rect.y - 1),
            (rect.right() + 1, rect.y),
            (rect.x - len - 1, rect.y),
        ] {
            if self.empty(x - 1, y, len + 2) {
                self.text(x, y, name, class);
                return;
            }
        }
        if boxed {
            let y = rect.y.max(0);
            let x = rect.x.max(-1) + 1;
            let room = (rect.right() - 1).min(self.width as i32) - x;
            if room >= 3 && y < self.height as i32 {
                let shown: String = name.chars().take(room as usize).collect();
                let count = shown.chars().count() as i32;
                if (x..x + count).all(|x| self.free(x, y)) {
                    self.text(x, y, &shown, class);
                }
            }
        }
    }

    /// Writes `text` next to cell `at` (an edge leaving the screen), where it fits.
    fn note_near(&mut self, at: (i32, i32), text: &str) {
        let len = text.chars().count() as i32;
        let candidates = [
            (at.0 - len, at.1 - 1),
            (at.0 + 1, at.1 - 1),
            (at.0 - len, at.1 + 1),
            (at.0 + 1, at.1 + 1),
            (at.0 - len - 1, at.1),
        ];
        for (x, y) in candidates {
            if (x..x + len).all(|x| self.free(x, y) && self.index(x, y).is_some()) {
                self.text(x, y, text, Class::Note);
                return;
            }
        }
    }

    /// The cheapest path of cells from just outside `from` to just outside `to` (or, when `to` is
    /// off the screen, to the screen's edge toward it).
    fn route(&self, from: Rect, to: Rect) -> Option<Vec<(i32, i32)>> {
        let screen = Rect::new(0, 0, self.width as i32, self.height as i32);
        let goals: Vec<(i32, i32)> = if to.intersects(&screen) {
            ring(to)
                .filter(|&(x, y)| self.passable(x, y) && self.free(x, y))
                .collect()
        } else {
            // the cells of the screen's edges facing it, nearest its projection first
            let (cx, cy) = to.center();
            let (w, h) = (self.width as i32, self.height as i32);
            let (px, py) = (cx.clamp(0, w - 1), cy.clamp(0, h - 1));
            let mut edge: Vec<(i32, i32)> = Vec::new();
            if cx < 0 {
                edge.extend((0..h).map(|y| (0, y)));
            }
            if cx >= w {
                edge.extend((0..h).map(|y| (w - 1, y)));
            }
            if cy < 0 {
                edge.extend((0..w).map(|x| (x, 0)));
            }
            if cy >= h {
                edge.extend((0..w).map(|x| (x, h - 1)));
            }
            edge.retain(|&(x, y)| self.passable(x, y) && self.free(x, y));
            edge.sort_by_key(|&(x, y)| ((x - px).abs() + (y - py).abs(), x, y));
            edge.truncate(12);
            edge
        };
        if goals.is_empty() {
            return None;
        }
        let goal_set: std::collections::HashSet<(i32, i32)> = goals.iter().copied().collect();
        let (gx0, gy0, gx1, gy1) = goals.iter().fold(
            (i32::MAX, i32::MAX, i32::MIN, i32::MIN),
            |(a, b, c, d), &(x, y)| (a.min(x), b.min(y), c.max(x), d.max(y)),
        );
        let heuristic = |x: i32, y: i32| {
            let dx = (gx0 - x).max(0).max(x - gx1);
            let dy = (gy0 - y).max(0).max(y - gy1);
            2 * (dx + dy) as u32
        };
        // states: a cell and the direction it was entered in
        let states = self.width * self.height * 4;
        let mut best = vec![u32::MAX; states];
        let mut came = vec![u32::MAX; states];
        let mut heap = BinaryHeap::new();
        let dirs = [(0, -1), (1, 0), (0, 1), (-1, 0)];
        for (x, y) in ring(from) {
            if !self.passable(x, y) {
                continue;
            }
            // leaving the box straight out
            let dir = if y < from.y {
                0
            } else if x >= from.right() {
                1
            } else if y >= from.bottom() {
                2
            } else {
                3
            };
            let state = (self.index(x, y).unwrap() * 4 + dir) as u32;
            let cost = self.cost[self.index(x, y).unwrap()] as u32;
            if cost < best[state as usize] {
                best[state as usize] = cost;
                heap.push(Reverse((cost + heuristic(x, y), cost, state)));
            }
        }
        let mut expanded = 0;
        while let Some(Reverse((_, cost, state))) = heap.pop() {
            if cost > best[state as usize] {
                continue;
            }
            let cell = state as usize / 4;
            let dir = state as usize % 4;
            let (x, y) = ((cell % self.width) as i32, (cell / self.width) as i32);
            if goal_set.contains(&(x, y)) {
                let mut path = vec![(x, y)];
                let mut at = state;
                while came[at as usize] != u32::MAX {
                    at = came[at as usize];
                    let cell = at as usize / 4;
                    path.push(((cell % self.width) as i32, (cell / self.width) as i32));
                }
                path.reverse();
                return Some(path);
            }
            expanded += 1;
            if expanded > 400_000 {
                return None;
            }
            for (next_dir, &(dx, dy)) in dirs.iter().enumerate() {
                if next_dir == (dir + 2) % 4 {
                    continue;
                }
                let (nx, ny) = (x + dx, y + dy);
                if !self.passable(nx, ny) {
                    continue;
                }
                let index = self.index(nx, ny).unwrap();
                let mut step = self.cost[index] as u32;
                if self.mask[index] != 0 && self.class[index] == Class::Edge {
                    // along another edge: cheap, so edges bundle; across it: a little dearer
                    step += 1;
                }
                if next_dir != dir {
                    step += 3;
                }
                let next_state = (index * 4 + next_dir) as u32;
                let next_cost = cost + step;
                if next_cost < best[next_state as usize] {
                    best[next_state as usize] = next_cost;
                    came[next_state as usize] = state;
                    heap.push(Reverse((
                        next_cost + heuristic(nx, ny),
                        next_cost,
                        next_state,
                    )));
                }
            }
        }
        None
    }

    fn passable(&self, x: i32, y: i32) -> bool {
        self.index(x, y)
            .is_some_and(|index| self.cost[index] != u16::MAX)
    }

    /// Draws a routed edge: its line, a tip at the end (both ends for a pair), its count.
    fn draw(
        &mut self,
        path: &[(i32, i32)],
        start: Rect,
        goal: Rect,
        line: &Line,
        reversed: bool,
        off_screen: bool,
    ) {
        let weight = match line.count {
            0 | 1 => 1,
            2..=4 => 2,
            _ => 3,
        };
        for pair in path.windows(2) {
            self.segment(pair[0], pair[1], weight, Class::Edge);
        }
        if let Some(&only) = path.first() {
            self.mark(only.0, only.1, 0, weight, Class::Edge);
        }
        for &(x, y) in path {
            if let Some(index) = self.index(x, y) {
                self.class[index] = Class::Edge;
                let dashed = self.dashed[index].unwrap_or(true) && line.incomplete;
                self.dashed[index] = Some(dashed);
                // later edges route along this one cheaply
                if self.cost[index] != u16::MAX {
                    self.cost[index] = self.cost[index].min(2);
                }
            }
        }
        // join the first cell to its box, tip the last toward its box
        let first = path[0];
        let last = *path.last().unwrap();
        let toward = |cell: (i32, i32), rect: Rect| -> (u8, char) {
            if cell.1 < rect.y {
                (S, 'v')
            } else if cell.1 >= rect.bottom() {
                (N, '^')
            } else if cell.0 < rect.x {
                (E, '>')
            } else {
                (W, '<')
            }
        };
        let (bits, _) = toward(first, start);
        self.mark(first.0, first.1, bits, weight, Class::Edge);
        let tip_end = |cell: (i32, i32), rect: Rect, painter: &mut Self| {
            let (_, tip) = toward(cell, rect);
            if let Some(index) = painter.index(cell.0, cell.1) {
                // a name keeps its cell
                if painter.text[index].is_none() {
                    painter.text[index] = Some((tip, Class::Arrow));
                }
            }
        };
        // the arrow points at `to`: at the goal's end unless the route was reversed
        let outward = |cell: (i32, i32), painter: &mut Self| {
            let tip = if cell.0 == 0 {
                '<'
            } else if cell.0 == painter.width as i32 - 1 {
                '>'
            } else if cell.1 == 0 {
                '^'
            } else {
                'v'
            };
            if let Some(index) = painter.index(cell.0, cell.1) {
                if painter.text[index].is_none() {
                    painter.text[index] = Some((tip, Class::Arrow));
                }
            }
        };
        if !reversed || line.both {
            if off_screen {
                outward(last, self);
            } else {
                tip_end(last, goal, self);
            }
        }
        if reversed || line.both {
            tip_end(first, start, self);
        }
        // the count, on the longest straight run
        let mut label = String::new();
        if line.cycle {
            label.push('*');
        }
        if line.count > 1 || line.both {
            label.push_str(&line.label);
        }
        if !label.is_empty() {
            self.label_on(path, &label);
        }
    }

    fn label_on(&mut self, path: &[(i32, i32)], label: &str) {
        let len = label.chars().count();
        let mut best: Option<(usize, usize)> = None;
        let mut start = 0;
        for end in 1..=path.len() {
            let straight = end < path.len() && path[end].1 == path[start].1;
            if !straight {
                let run = end - start;
                if run >= len + 2 && best.is_none_or(|(_, length)| run > length) {
                    best = Some((start, run));
                }
                start = end;
            }
        }
        if let Some((start, run)) = best {
            let offset = start + (run - len) / 2;
            let cells: Vec<(i32, i32)> = path[offset..offset + len].to_vec();
            if cells.iter().all(|&(x, y)| self.free(x, y)) {
                let x = cells.iter().map(|c| c.0).min().unwrap();
                let y = cells[0].1;
                for (i, ch) in label.chars().enumerate() {
                    if let Some(index) = self.index(x + i as i32, y) {
                        self.text[index] = Some((ch, Class::Count));
                    }
                }
            }
        }
    }

    fn finish(self) -> Canvas {
        let mut canvas = Canvas::new(self.width, self.height);
        for index in 0..self.width * self.height {
            canvas.cells[index] = if let Some((ch, class)) = self.text[index] {
                Cell { ch, class }
            } else if self.mask[index] != 0 {
                Cell {
                    ch: glyph(
                        self.mask[index],
                        self.weight[index],
                        self.dashed[index].unwrap_or(false),
                    ),
                    class: self.class[index],
                }
            } else {
                Cell::default()
            };
        }
        canvas
    }
}

/// The cells just outside a rectangle's sides (not its corners).
fn ring(rect: Rect) -> impl Iterator<Item = (i32, i32)> {
    let top = (rect.x..rect.right()).map(move |x| (x, rect.y - 1));
    let bottom = (rect.x..rect.right()).map(move |x| (x, rect.bottom()));
    let left = (rect.y..rect.bottom()).map(move |y| (rect.x - 1, y));
    let right = (rect.y..rect.bottom()).map(move |y| (rect.right(), y));
    top.chain(bottom).chain(left).chain(right)
}

/// The box-drawing character for lines leaving a cell in the directions of `mask`.
pub fn glyph(mask: u8, weight: u8, dashed: bool) -> char {
    let vertical = mask & (N | S) != 0;
    let horizontal = mask & (E | W) != 0;
    if dashed && (mask == N | S || mask == E | W || mask.count_ones() == 1) {
        return if vertical { '╏' } else { '┄' };
    }
    // the fork draws double corners but not double tees: those are heavy
    let double = weight >= 3;
    let heavy = weight >= 2;
    let pick = |light: char, heavy_ch: char, double_ch: Option<char>| match (double, heavy) {
        (true, _) => double_ch.unwrap_or(heavy_ch),
        (false, true) => heavy_ch,
        _ => light,
    };
    match mask {
        m if m == N | S || (vertical && !horizontal) => pick('│', '┃', Some('║')),
        m if m == E | W || (horizontal && !vertical) => pick('─', '━', Some('═')),
        m if m == E | S => pick('┌', '┏', Some('╔')),
        m if m == S | W => pick('┐', '┓', Some('╗')),
        m if m == N | E => pick('└', '┗', Some('╚')),
        m if m == N | W => pick('┘', '┛', Some('╝')),
        m if m == N | E | S => pick('├', '┣', None),
        m if m == N | S | W => pick('┤', '┫', None),
        m if m == E | S | W => pick('┬', '┳', None),
        m if m == N | E | W => pick('┴', '┻', None),
        _ => pick('┼', '╋', None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_follow_masks_and_weights() {
        assert_eq!(glyph(E | W, 1, false), '─');
        assert_eq!(glyph(E | W, 2, false), '━');
        assert_eq!(glyph(E | W, 3, false), '═');
        assert_eq!(glyph(N | S, 1, true), '╏');
        assert_eq!(glyph(E | S, 3, false), '╔');
        assert_eq!(glyph(N | E | S, 3, false), '┣');
        assert_eq!(glyph(N | E | S | W, 1, false), '┼');
    }

    #[test]
    fn cycles_are_found() {
        let mut edges = BTreeMap::new();
        let (a, b, c, d) = (NodeId(1), NodeId(2), NodeId(3), NodeId(4));
        edges.insert((a, b), (1, false));
        edges.insert((b, c), (1, false));
        edges.insert((c, a), (1, false));
        edges.insert((c, d), (1, false));
        let found = cycles(&edges);
        assert!(found.contains(&(a, b)) && found.contains(&(c, a)));
        assert!(!found.contains(&(c, d)));
    }
}
