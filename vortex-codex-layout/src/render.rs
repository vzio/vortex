//! A view of the map drawn into character cells: tree lines, cards and edges.
//!
//! - **Characters**: ASCII and the box-drawing and block characters the fork already draws.
//!   Boxes are light (`┌─┐`; a folder's corners rounded `╭╮`), the focus's heavy (`┏━┓`); a
//!   block is its line of text; a blip is `▄`.
//! - **Tree lines** (optional): faint dashed lines (`╌` `╎` `╱` `╲`) from a node to each of its
//!   children drawn, under everything else.
//! - **Edges** are routed on the grid (A*), never through a card nor along its border: the cells
//!   around a card are kept free except where an edge leaves or enters it, at a right angle. An
//!   edge pays to run in a cell another edge runs in the same way, so edges take their own lanes,
//!   and crossings take mixed-weight junctions (`┿` `╂`), so a heavy edge never merges with a
//!   light one. Weight by count: `─` one, `━` two to four, `═` five or more; an arrow tip at the
//!   end (`>` `<` `^` `v`), the count on the longest straight run (`3`, or `2/1` for a pair in
//!   both directions, drawn once), and the far end's name where an edge leaves the canvas.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashSet};

use crate::cards::{place, Facts, Form, Placement, Scene, BLIP};
use crate::graph::{EdgeKind, Graph, Kind, NodeId};
use crate::layout::{Layout, Rect};
use crate::zoom::{Camera, Weights};

/// What a cell is, for its style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Class {
    #[default]
    Blank,
    /// A card's border.
    Border,
    /// The focus's border.
    FocusBorder,
    /// A card's name.
    Title,
    /// The focus's name (in its box, or its block).
    FocusTitle,
    /// A card's other lines.
    Text,
    /// A block's line.
    Block,
    Blip,
    /// A tree line.
    Tree,
    Edge,
    Arrow,
    /// An edge's count.
    Count,
    /// The far end's name of an edge leaving the canvas.
    Note,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub class: Class,
    /// The group (top folder) of what the cell draws, for tints; 0 for none.
    pub group: u16,
    /// The node whose card the cell is part of.
    pub node: Option<NodeId>,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            class: Class::Blank,
            group: 0,
            node: None,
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

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height)
            .then(|| y as usize * self.width + x as usize)
    }

    fn put(&mut self, x: i32, y: i32, ch: char, class: Class, group: u16, node: Option<NodeId>) {
        if let Some(index) = self.at(x, y) {
            self.cells[index] = Cell {
                ch,
                class,
                group,
                node,
            };
        }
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

/// What to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub focus: NodeId,
    pub camera: Camera,
    pub width: usize,
    pub height: usize,
    /// The node under the cursor: its edges are drawn first.
    pub cursor: Option<NodeId>,
    /// Faint lines from each node to its children.
    pub tree_lines: bool,
    /// At most this many edges, those of the cursor and the focus first, then the heaviest.
    pub max_edges: usize,
}

impl View {
    /// A view of `focus`'s system, fitted to a canvas of `width` by `height`.
    pub fn fit(layout: &Layout, focus: NodeId, width: usize, height: usize) -> Self {
        Self {
            focus,
            camera: Camera::fit(layout, focus, width, height),
            width,
            height,
            cursor: None,
            tree_lines: true,
            max_edges: 12,
        }
    }
}

/// An edge drawn: its ends as drawn (each end's nearest drawn ancestor) and what is written on
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnEdge {
    pub from: NodeId,
    pub to: NodeId,
    pub kind: EdgeKind,
    pub count: u32,
    pub label: String,
}

/// A drawn view.
#[derive(Debug, Clone)]
pub struct Drawing {
    pub canvas: Canvas,
    /// Every card placed, also those just off the canvas (for the cursor to reach).
    pub placement: Placement,
    pub edges: Vec<DrawnEdge>,
    /// Edges between drawn nodes left out (over the cap, or without a route).
    pub more_edges: usize,
}

/// The kinds of edges a view draws: imports always, calls between functions drawn.
pub const KINDS: [EdgeKind; 2] = [EdgeKind::Imports, EdgeKind::Calls];

const N: usize = 0;
const E: usize = 1;
const S: usize = 2;
const W: usize = 3;

/// Draws `view`.
pub fn render(graph: &Graph, layout: &Layout, facts: &Facts, view: &View) -> Drawing {
    let weights = Weights::new(graph, view.focus, &KINDS);
    let placement = place(&Scene {
        graph,
        layout,
        facts,
        weights: &weights,
        camera: view.camera,
        width: view.width.max(1),
        height: view.height.max(1),
        focus: view.focus,
    });
    paint(graph, layout, placement, view)
}

/// Paints a placement.
pub fn paint(graph: &Graph, layout: &Layout, placement: Placement, view: &View) -> Drawing {
    let (width, height) = (view.width.max(1), view.height.max(1));
    let mut canvas = Canvas::new(width, height);
    let screen = Rect::new(0, 0, width as i32, height as i32);
    // the cells cards take, and those around them
    let mut taken = vec![false; width * height];
    let mut around = vec![false; width * height];
    for card in &placement.cards {
        for (rect, cells) in [(card.rect, &mut taken), (card.rect.grown(1), &mut around)] {
            for y in rect.y.max(0)..rect.bottom().min(height as i32) {
                for x in rect.x.max(0)..rect.right().min(width as i32) {
                    cells[y as usize * width + x as usize] = true;
                }
            }
        }
    }

    // tree lines, under everything
    let mut tree = vec![false; width * height];
    if view.tree_lines {
        for card in &placement.cards {
            let Some(parent) = graph.node(card.id).parent else {
                continue;
            };
            let Some(from) = placement.card(parent) else {
                continue;
            };
            let group = layout.group(card.id);
            for (x, y, ch) in line_cells(from.rect.center(), card.rect.center()) {
                let Some(index) = canvas.at(x, y) else {
                    continue;
                };
                if taken[index] || canvas.cells[index].class != Class::Blank {
                    continue;
                }
                canvas.put(x, y, ch, Class::Tree, group, None);
                tree[index] = true;
            }
        }
    }

    // cards
    for card in &placement.cards {
        if !card.rect.intersects(&screen) {
            continue;
        }
        let node = graph.node(card.id);
        let focus = card.id == view.focus;
        let group = layout.group(card.id);
        let id = Some(card.id);
        let rect = card.rect;
        match card.form {
            Form::Blip => canvas.put(rect.x, rect.y, BLIP, Class::Blip, group, id),
            Form::Block => {
                let class = if focus {
                    Class::FocusTitle
                } else {
                    Class::Block
                };
                for (offset, ch) in card.lines[0].chars().enumerate() {
                    canvas.put(rect.x + offset as i32, rect.y, ch, class, group, id);
                }
            }
            Form::Box => {
                let (border, title) = if focus {
                    (Class::FocusBorder, Class::FocusTitle)
                } else {
                    (Class::Border, Class::Title)
                };
                let [h, v, tl, tr, bl, br] = if focus {
                    ['━', '┃', '┏', '┓', '┗', '┛']
                } else if matches!(node.kind, Kind::Folder | Kind::Repo) {
                    ['─', '│', '╭', '╮', '╰', '╯']
                } else {
                    ['─', '│', '┌', '┐', '└', '┘']
                };
                for y in rect.y..rect.bottom() {
                    for x in rect.x..rect.right() {
                        let top = y == rect.y;
                        let bottom = y == rect.bottom() - 1;
                        let left = x == rect.x;
                        let right = x == rect.right() - 1;
                        let ch = match (top, bottom, left, right) {
                            (true, _, true, _) => tl,
                            (true, _, _, true) => tr,
                            (_, true, true, _) => bl,
                            (_, true, _, true) => br,
                            (true, _, _, _) | (_, true, _, _) => h,
                            (_, _, true, _) | (_, _, _, true) => v,
                            _ => ' ',
                        };
                        let class = if ch == ' ' { Class::Text } else { border };
                        canvas.put(x, y, ch, class, group, id);
                    }
                }
                for (row, line) in card.lines.iter().enumerate() {
                    let class = if row == 0 { title } else { Class::Text };
                    for (offset, ch) in line.chars().enumerate() {
                        canvas.put(
                            rect.x + 2 + offset as i32,
                            rect.y + 1 + row as i32,
                            ch,
                            class,
                            group,
                            id,
                        );
                    }
                }
            }
        }
    }

    // edges between the nearest drawn ancestors of their ends
    let mut aggregated: BTreeMap<(NodeId, NodeId, EdgeKind), u32> = BTreeMap::new();
    for edge in graph.edges() {
        if !KINDS.contains(&edge.kind) {
            continue;
        }
        let (Some(from), Some(to)) = (
            placement.drawn_ancestor(graph, edge.from),
            placement.drawn_ancestor(graph, edge.to),
        ) else {
            continue;
        };
        if from == to || graph.contains(from, to) || graph.contains(to, from) {
            continue;
        }
        // calls leave a function drawn, never a file or folder they were lifted to
        if edge.kind == EdgeKind::Calls && !graph.node(from).kind.is_inside_file() {
            continue;
        }
        *aggregated.entry((from, to, edge.kind)).or_insert(0) += edge.count;
    }
    struct Line {
        from: NodeId,
        to: NodeId,
        kind: EdgeKind,
        count: u32,
        label: String,
        both: bool,
    }
    let mut lines: Vec<Line> = Vec::new();
    for (&(from, to, kind), &count) in &aggregated {
        if let Some(&back) = aggregated.get(&(to, from, kind)) {
            if from > to {
                continue;
            }
            lines.push(Line {
                from,
                to,
                kind,
                count: count + back,
                label: format!("{count}/{back}"),
                both: true,
            });
        } else {
            lines.push(Line {
                from,
                to,
                kind,
                count,
                label: count.to_string(),
                both: false,
            });
        }
    }
    let on_screen = |id: NodeId| {
        placement
            .card(id)
            .is_some_and(|card| card.rect.intersects(&screen))
    };
    lines.retain(|line| on_screen(line.from) || on_screen(line.to));
    let touches =
        |line: &Line, id: Option<NodeId>| id.is_some_and(|id| line.from == id || line.to == id);
    lines.sort_by(|a, b| {
        touches(b, view.cursor)
            .cmp(&touches(a, view.cursor))
            .then_with(|| touches(b, Some(view.focus)).cmp(&touches(a, Some(view.focus))))
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| (a.from, a.to, a.kind).cmp(&(b.from, b.to, b.kind)))
    });
    // edges between two cards on the canvas before those leaving it (but the cursor's)
    lines.sort_by_key(|line| {
        Reverse((
            touches(line, view.cursor),
            on_screen(line.from) && on_screen(line.to),
        ))
    });
    let total = lines.len();
    lines.truncate(view.max_edges);
    let heaviest = lines.iter().map(|line| line.count).max().unwrap_or(1);

    let mut router = Router {
        width,
        height,
        around: &around,
        taken: &taken,
        tree: &tree,
        used: vec![[0u8; 2]; width * height],
        arms: vec![[0u8; 4]; width * height],
    };
    let mut marks: Vec<(i32, i32, char, Class)> = Vec::new();
    let mut notes: Vec<(i32, i32, String)> = Vec::new();
    let mut edges = Vec::new();
    for line in &lines {
        let (Some(from), Some(to)) = (placement.card(line.from), placement.card(line.to)) else {
            continue;
        };
        let (start, goal, reversed) = if from.rect.intersects(&screen) {
            (from.rect, to.rect, false)
        } else {
            (to.rect, from.rect, true)
        };
        let off = !goal.intersects(&screen);
        let goals: Vec<(i32, i32)> = if off {
            exits(start, goal, width as i32, height as i32)
        } else {
            ports(goal)
        };
        let Some(path) = router.route(&ports(start), &goals, start, goal) else {
            continue;
        };
        let weight = weight_of(line.count, heaviest);
        router.draw(&path, start, weight);
        let last = *path.last().unwrap();
        let first = path[0];
        // the arrow tips: at the end the edge goes to, and at both for a pair
        let tip_at_goal = !reversed || line.both;
        let tip_at_start = reversed || line.both;
        if tip_at_goal {
            marks.push((last.0, last.1, tip(last, goal, off), Class::Arrow));
        }
        if tip_at_start && !(off && path.len() == 1) {
            marks.push((first.0, first.1, tip(first, start, false), Class::Arrow));
        }
        if let Some((x, y)) = label_place(&path, line.label.chars().count()) {
            for (offset, ch) in line.label.chars().enumerate() {
                marks.push((x + offset as i32, y, ch, Class::Count));
            }
        }
        if off {
            let other = if reversed { line.from } else { line.to };
            notes.push((last.0, last.1, graph.node(other).name.clone()));
        }
        edges.push(DrawnEdge {
            from: line.from,
            to: line.to,
            kind: line.kind,
            count: line.count,
            label: line.label.clone(),
        });
    }
    for (index, arms) in router.arms.iter().enumerate() {
        if *arms != [0; 4] {
            let (x, y) = ((index % width) as i32, (index / width) as i32);
            canvas.put(x, y, glyph(*arms), Class::Edge, 0, None);
        }
    }
    for (x, y, ch, class) in marks {
        canvas.put(x, y, ch, class, 0, None);
    }
    for (x, y, name) in notes {
        // inside the canvas, from the border inwards, on free cells
        let length = name.chars().count() as i32;
        let start = if x >= width as i32 - 1 {
            x - length
        } else {
            x + 1
        };
        let row = if y <= 0 {
            y + 1
        } else if y >= height as i32 - 1 {
            y - 1
        } else {
            y
        };
        let free = (0..length).all(|offset| {
            canvas
                .at(start + offset, row)
                .is_some_and(|index| canvas.cells[index].class == Class::Blank || tree[index])
        });
        if free {
            for (offset, ch) in name.chars().enumerate() {
                canvas.put(start + offset as i32, row, ch, Class::Note, 0, None);
            }
        }
    }
    Drawing {
        canvas,
        more_edges: total - edges.len(),
        placement,
        edges,
    }
}

/// An edge's weight (1 `─`, 2 `━`, 3 `═`) by its count: one, two to four, five or more; where
/// counts run higher (the imports between folders), relative to the heaviest drawn: under a
/// tenth light, under a third heavy.
pub fn weight_of(count: u32, heaviest: u32) -> u8 {
    let light = (heaviest / 10).max(2);
    let heavy = (heaviest / 3).max(5);
    if count < light {
        1
    } else if count < heavy {
        2
    } else {
        3
    }
}

/// The cells of a tree line from `a` to `b` (Bresenham), with the glyph of each step.
fn line_cells(a: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32, char)> {
    let (dx, dy) = ((b.0 - a.0).abs(), -(b.1 - a.1).abs());
    let (sx, sy) = (
        if a.0 < b.0 { 1 } else { -1 },
        if a.1 < b.1 { 1 } else { -1 },
    );
    let mut err = dx + dy;
    let (mut x, mut y) = a;
    let mut out = Vec::new();
    loop {
        if (x, y) == b {
            break;
        }
        let e2 = 2 * err;
        let (mut step_x, mut step_y) = (0, 0);
        if e2 >= dy {
            err += dy;
            x += sx;
            step_x = sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
            step_y = sy;
        }
        let ch = match (step_x, step_y) {
            (_, 0) => '╌',
            (0, _) => '╎',
            (sx, sy) if sx == sy => '╲',
            _ => '╱',
        };
        out.push((x, y, ch));
    }
    out
}

/// The cells around `rect` where an edge may leave or enter it: its sides' neighbours, not the
/// corners'.
fn ports(rect: Rect) -> Vec<(i32, i32)> {
    // a box's sides between its corners (an edge beside a corner would read as its border
    // going on); every cell of a block's or a blip's sides
    let inset = (rect.w > 2 && rect.h > 2) as i32;
    let mut out = Vec::new();
    for x in rect.x + inset..rect.right() - inset {
        out.push((x, rect.y - 1));
        out.push((x, rect.bottom()));
    }
    for y in rect.y + inset..rect.bottom() - inset {
        out.push((rect.x - 1, y));
        out.push((rect.right(), y));
    }
    out
}

/// The side of `rect` a port is on, as the direction out of it.
fn side(rect: Rect, (x, y): (i32, i32)) -> usize {
    if x < rect.x {
        W
    } else if x >= rect.right() {
        E
    } else if y < rect.y {
        N
    } else {
        S
    }
}

/// The cells of the canvas's border where an edge from `from` to `to` (off the canvas) leaves.
fn exits(from: Rect, to: Rect, width: i32, height: i32) -> Vec<(i32, i32)> {
    let (ax, ay) = from.center();
    let (bx, by) = to.center();
    // the first cell out of the canvas along the straight line, and its neighbours
    let steps = (bx - ax).abs().max((by - ay).abs()).max(1);
    let mut exit = (ax, ay);
    for step in 0..=steps {
        let x = ax + (bx - ax) * step / steps;
        let y = ay + (by - ay) * step / steps;
        if x < 0 || y < 0 || x >= width || y >= height {
            break;
        }
        exit = (x, y);
    }
    let mut out = Vec::new();
    for offset in -3..=3 {
        for (x, y) in [(exit.0 + offset, exit.1), (exit.0, exit.1 + offset)] {
            let border = x == 0 || y == 0 || x == width - 1 || y == height - 1;
            if border && x >= 0 && y >= 0 && x < width && y < height {
                out.push((x, y));
            }
        }
    }
    out
}

/// The arrow tip at `at`, pointing into `rect` (or out of the canvas when `off`).
fn tip(at: (i32, i32), rect: Rect, off: bool) -> char {
    let (x, y) = at;
    if off {
        let (cx, cy) = rect.center();
        let (dx, dy) = (cx - x, cy - y);
        return if dx.abs() >= dy.abs() * 3 {
            if dx > 0 {
                '>'
            } else {
                '<'
            }
        } else if dy > 0 {
            'v'
        } else {
            '^'
        };
    }
    if x < rect.x {
        '>'
    } else if x >= rect.right() {
        '<'
    } else if y < rect.y {
        'v'
    } else {
        '^'
    }
}

/// Where an edge's label goes: centered on the path's longest horizontal run with room for it
/// and a line cell on each side.
fn label_place(path: &[(i32, i32)], length: usize) -> Option<(i32, i32)> {
    let mut best: Option<(usize, usize)> = None;
    let mut start = 0;
    for index in 1..=path.len() {
        let straight = index < path.len()
            && path[index].1 == path[start].1
            && (path[index].0 - path[index - 1].0).abs() == 1;
        if !straight {
            let run = index - start;
            if best.is_none_or(|(_, len)| run > len) {
                best = Some((start, run));
            }
            start = index;
        }
    }
    let (start, run) = best?;
    if run < length + 2 {
        return None;
    }
    let a = path[start];
    let b = path[start + run - 1];
    let left = a.0.min(b.0);
    Some((left + (run as i32 - length as i32) / 2, a.1))
}

struct Router<'a> {
    width: usize,
    height: usize,
    /// The cells of cards and those around them: no edge goes through them but its own ends.
    around: &'a [bool],
    taken: &'a [bool],
    tree: &'a [bool],
    /// Edges through each cell so far: horizontally, vertically.
    used: Vec<[u8; 2]>,
    /// The arms of the lines through each cell (N E S W), by weight: 1 light, 2 heavy, 3 double.
    arms: Vec<[u8; 4]>,
}

const STEPS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

impl Router<'_> {
    fn index(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height)
            .then(|| y as usize * self.width + x as usize)
    }

    /// The cheapest path from one of `starts` to one of `goals`, around cards (but the two
    /// ends' own surroundings), turns and shared lanes costing more.
    fn route(
        &self,
        starts: &[(i32, i32)],
        goals: &[(i32, i32)],
        from: Rect,
        to: Rect,
    ) -> Option<Vec<(i32, i32)>> {
        // a cell a path goes through: free of cards and of what is around them (the ends
        // too: an edge leaves and enters at a right angle, never along a border); the goals
        // are around the card the edge goes to
        let free = |x: i32, y: i32| -> bool {
            self.index(x, y)
                .is_some_and(|index| !self.taken[index] && !self.around[index])
        };
        let usable =
            |x: i32, y: i32| -> bool { self.index(x, y).is_some_and(|index| !self.taken[index]) };
        let goal_set: HashSet<(i32, i32)> = goals
            .iter()
            .copied()
            .filter(|&(x, y)| usable(x, y))
            .collect();
        if goal_set.is_empty() {
            return None;
        }
        let (gx, gy) = {
            let sum = goal_set.iter().fold((0i64, 0i64), |acc, &(x, y)| {
                (acc.0 + x as i64, acc.1 + y as i64)
            });
            let n = goal_set.len() as i64;
            ((sum.0 / n) as i32, (sum.1 / n) as i32)
        };
        let heuristic = |x: i32, y: i32| ((x - gx).abs() + (y - gy).abs()) as u32 * 10;
        let states = self.width * self.height * 4;
        let mut cost = vec![u32::MAX; states];
        let mut came: Vec<u32> = vec![u32::MAX; states];
        let mut heap = BinaryHeap::new();
        let (tx, ty) = to.center();
        let (fx, fy) = from.center();
        // the side facing the other end first
        let facing = if (tx - fx).abs() >= (ty - fy).abs() * 3 {
            if tx > fx {
                E
            } else {
                W
            }
        } else if ty > fy {
            S
        } else {
            N
        };
        for &(x, y) in starts {
            if !usable(x, y) {
                continue;
            }
            let index = self.index(x, y).unwrap();
            // the first step leaves the card at a right angle
            let direction = side(from, (x, y));
            let state = index * 4 + direction;
            let start = if direction == facing { 0 } else { 30 };
            if start < cost[state] {
                cost[state] = start;
                heap.push((Reverse(start + heuristic(x, y)), state as u32));
            }
        }
        // a path much longer than the way there is noise: no edge is better
        let budget = heuristic(fx, fy) * 2 + 200;
        let mut expanded = 0;
        while let Some((_, state)) = heap.pop() {
            let state = state as usize;
            let (index, direction) = (state / 4, state % 4);
            let (x, y) = ((index % self.width) as i32, (index / self.width) as i32);
            if goal_set.contains(&(x, y)) {
                let mut path = vec![(x, y)];
                let mut at = state;
                while came[at] != u32::MAX {
                    at = came[at] as usize;
                    let index = at / 4;
                    path.push(((index % self.width) as i32, (index / self.width) as i32));
                }
                path.reverse();
                return Some(path);
            }
            expanded += 1;
            if expanded > 60_000 || cost[state] > budget {
                return None;
            }
            for (next_direction, (dx, dy)) in STEPS.iter().enumerate() {
                if next_direction == (direction + 2) % 4 {
                    continue;
                }
                let (nx, ny) = (x + dx, y + dy);
                // the first step goes straight out of the card
                if came[state] == u32::MAX && next_direction != direction {
                    continue;
                }
                if !free(nx, ny) && !goal_set.contains(&(nx, ny)) {
                    continue;
                }
                let next = self.index(nx, ny).unwrap();
                let axis = next_direction % 2; // 0 vertical, 1 horizontal
                let [vertical, horizontal] = self.used[next];
                let (same, across) = if axis == 1 {
                    (horizontal, vertical)
                } else {
                    (vertical, horizontal)
                };
                let turn = next_direction != direction;
                let mut step = 10;
                if turn {
                    step += 20;
                    // turning where another edge runs would read as a junction of the two
                    if self.used[index] != [0, 0] {
                        step += 60;
                    }
                }
                step += same as u32 * 60 + across as u32 * 5;
                if self.tree[next] {
                    step += 2;
                }
                let next_state = next * 4 + next_direction;
                let total = cost[state] + step;
                if total < cost[next_state] {
                    cost[next_state] = total;
                    came[next_state] = state as u32;
                    heap.push((Reverse(total + heuristic(nx, ny)), next_state as u32));
                }
            }
        }
        None
    }

    /// Draws `path` (leaving `from`) at `weight`: the arms of each cell.
    fn draw(&mut self, path: &[(i32, i32)], from: Rect, weight: u8) {
        let set = |router: &mut Self, (x, y): (i32, i32), arm: usize| {
            if let Some(index) = router.index(x, y) {
                let current = &mut router.arms[index][arm];
                *current = (*current).max(weight);
            }
        };
        // the first cell reaches into the card it leaves
        let (x0, y0) = path[0];
        let into = if x0 < from.x {
            E
        } else if x0 >= from.right() {
            W
        } else if y0 < from.y {
            S
        } else {
            N
        };
        set(self, path[0], into);
        for pair in path.windows(2) {
            let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
            let arm = match (bx - ax, by - ay) {
                (1, _) => E,
                (-1, _) => W,
                (_, 1) => S,
                _ => N,
            };
            set(self, pair[0], arm);
            set(self, pair[1], (arm + 2) % 4);
        }
        for pair in path.windows(2) {
            let axis = if pair[0].1 == pair[1].1 { 1 } else { 0 };
            for &(x, y) in pair {
                if let Some(index) = self.index(x, y) {
                    self.used[index][axis] = self.used[index][axis].saturating_add(1);
                }
            }
        }
    }
}

/// The box-drawing character for a cell whose lines go out in each direction (N E S W) at a
/// weight: 0 none, 1 light, 2 heavy, 3 double. Light and heavy mix freely (`┿` `╂` `┝`);
/// double mixes with light only, so a heavy arm next to a double one is drawn double.
pub fn glyph(arms: [u8; 4]) -> char {
    let mut arms = arms;
    if arms.contains(&3) {
        for arm in &mut arms {
            if *arm == 2 {
                *arm = 3;
            }
        }
        return double_glyph(arms);
    }
    let [n, e, s, w] = arms;
    let key = n * 27 + e * 9 + s * 3 + w;
    LIGHT_HEAVY
        .iter()
        .find(|(k, _)| *k == key)
        .map_or('┼', |(_, ch)| *ch)
}

/// Light and heavy box-drawing characters by `n·27 + e·9 + s·3 + w` (0 none, 1 light, 2 heavy).
const LIGHT_HEAVY: [(u8, char); 80] = {
    const fn k(n: u8, e: u8, s: u8, w: u8) -> u8 {
        n * 27 + e * 9 + s * 3 + w
    }
    [
        (k(0, 1, 0, 1), '─'),
        (k(0, 2, 0, 2), '━'),
        (k(1, 0, 1, 0), '│'),
        (k(2, 0, 2, 0), '┃'),
        (k(0, 1, 1, 0), '┌'),
        (k(0, 2, 1, 0), '┍'),
        (k(0, 1, 2, 0), '┎'),
        (k(0, 2, 2, 0), '┏'),
        (k(0, 0, 1, 1), '┐'),
        (k(0, 0, 1, 2), '┑'),
        (k(0, 0, 2, 1), '┒'),
        (k(0, 0, 2, 2), '┓'),
        (k(1, 1, 0, 0), '└'),
        (k(1, 2, 0, 0), '┕'),
        (k(2, 1, 0, 0), '┖'),
        (k(2, 2, 0, 0), '┗'),
        (k(1, 0, 0, 1), '┘'),
        (k(1, 0, 0, 2), '┙'),
        (k(2, 0, 0, 1), '┚'),
        (k(2, 0, 0, 2), '┛'),
        (k(1, 1, 1, 0), '├'),
        (k(1, 2, 1, 0), '┝'),
        (k(2, 1, 1, 0), '┞'),
        (k(1, 1, 2, 0), '┟'),
        (k(2, 1, 2, 0), '┠'),
        (k(2, 2, 1, 0), '┡'),
        (k(1, 2, 2, 0), '┢'),
        (k(2, 2, 2, 0), '┣'),
        (k(1, 0, 1, 1), '┤'),
        (k(1, 0, 1, 2), '┥'),
        (k(2, 0, 1, 1), '┦'),
        (k(1, 0, 2, 1), '┧'),
        (k(2, 0, 2, 1), '┨'),
        (k(2, 0, 1, 2), '┩'),
        (k(1, 0, 2, 2), '┪'),
        (k(2, 0, 2, 2), '┫'),
        (k(0, 1, 1, 1), '┬'),
        (k(0, 1, 1, 2), '┭'),
        (k(0, 2, 1, 1), '┮'),
        (k(0, 2, 1, 2), '┯'),
        (k(0, 1, 2, 1), '┰'),
        (k(0, 1, 2, 2), '┱'),
        (k(0, 2, 2, 1), '┲'),
        (k(0, 2, 2, 2), '┳'),
        (k(1, 1, 0, 1), '┴'),
        (k(1, 1, 0, 2), '┵'),
        (k(1, 2, 0, 1), '┶'),
        (k(1, 2, 0, 2), '┷'),
        (k(2, 1, 0, 1), '┸'),
        (k(2, 1, 0, 2), '┹'),
        (k(2, 2, 0, 1), '┺'),
        (k(2, 2, 0, 2), '┻'),
        (k(1, 1, 1, 1), '┼'),
        (k(1, 1, 1, 2), '┽'),
        (k(1, 2, 1, 1), '┾'),
        (k(1, 2, 1, 2), '┿'),
        (k(2, 1, 1, 1), '╀'),
        (k(1, 1, 2, 1), '╁'),
        (k(2, 1, 2, 1), '╂'),
        (k(2, 1, 1, 2), '╃'),
        (k(2, 2, 1, 1), '╄'),
        (k(1, 1, 2, 2), '╅'),
        (k(1, 2, 2, 1), '╆'),
        (k(2, 2, 1, 2), '╇'),
        (k(1, 2, 2, 2), '╈'),
        (k(2, 1, 2, 2), '╉'),
        (k(2, 2, 2, 1), '╊'),
        (k(2, 2, 2, 2), '╋'),
        (k(0, 0, 0, 1), '╴'),
        (k(1, 0, 0, 0), '╵'),
        (k(0, 1, 0, 0), '╶'),
        (k(0, 0, 1, 0), '╷'),
        (k(0, 0, 0, 2), '╸'),
        (k(2, 0, 0, 0), '╹'),
        (k(0, 2, 0, 0), '╺'),
        (k(0, 0, 2, 0), '╻'),
        (k(0, 2, 0, 1), '╼'),
        (k(1, 0, 2, 0), '╽'),
        (k(0, 1, 0, 2), '╾'),
        (k(2, 0, 1, 0), '╿'),
    ]
};

/// Double and light lines: each axis is drawn at its heavier arm (there are no glyphs that mix
/// double and light on one axis).
fn double_glyph(arms: [u8; 4]) -> char {
    let [n, e, s, w] = arms;
    let vertical = n.max(s);
    let horizontal = e.max(w);
    let dv = vertical == 3;
    let dh = horizontal == 3;
    let (n, e, s, w) = (n > 0, e > 0, s > 0, w > 0);
    match (n, e, s, w) {
        (true, true, true, true) => match (dv, dh) {
            (true, true) => '╬',
            (true, false) => '╫',
            _ => '╪',
        },
        (false, true, true, true) => match (dv, dh) {
            (true, true) => '╦',
            (true, false) => '╥',
            _ => '╤',
        },
        (true, true, false, true) => match (dv, dh) {
            (true, true) => '╩',
            (true, false) => '╨',
            _ => '╧',
        },
        (true, true, true, false) => match (dv, dh) {
            (true, true) => '╠',
            (true, false) => '╟',
            _ => '╞',
        },
        (true, false, true, true) => match (dv, dh) {
            (true, true) => '╣',
            (true, false) => '╢',
            _ => '╡',
        },
        (false, true, true, false) => match (dv, dh) {
            (true, true) => '╔',
            (true, false) => '╓',
            _ => '╒',
        },
        (false, false, true, true) => match (dv, dh) {
            (true, true) => '╗',
            (true, false) => '╖',
            _ => '╕',
        },
        (true, true, false, false) => match (dv, dh) {
            (true, true) => '╚',
            (true, false) => '╙',
            _ => '╘',
        },
        (true, false, false, true) => match (dv, dh) {
            (true, true) => '╝',
            (true, false) => '╜',
            _ => '╛',
        },
        (_, false, _, false) => '║',
        _ => '═',
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::layout;

    #[test]
    fn glyphs_mix_weights() {
        assert_eq!(glyph([0, 1, 0, 1]), '─');
        assert_eq!(glyph([0, 2, 0, 2]), '━');
        assert_eq!(glyph([0, 3, 0, 3]), '═');
        // a heavy edge crossing a light one keeps its weight
        assert_eq!(glyph([1, 2, 1, 2]), '┿');
        assert_eq!(glyph([2, 1, 2, 1]), '╂');
        assert_eq!(glyph([1, 3, 1, 3]), '╪');
        assert_eq!(glyph([3, 0, 3, 2]), '╣');
        assert_eq!(glyph([0, 1, 1, 0]), '┌');
        assert_eq!(glyph([1, 1, 1, 1]), '┼');
        // every light and heavy mix has its glyph
        for n in 0..3u8 {
            for e in 0..3u8 {
                for s in 0..3u8 {
                    for w in 0..3u8 {
                        if [n, e, s, w] != [0; 4] {
                            let key = n * 27 + e * 9 + s * 3 + w;
                            assert!(LIGHT_HEAVY.iter().any(|(k, _)| *k == key), "{n}{e}{s}{w}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_tree_line_goes_from_one_end_to_the_other() {
        let cells = line_cells((0, 0), (6, 3));
        assert_eq!(cells.last().map(|c| (c.0, c.1)), Some((6, 3)));
        assert!(cells.iter().any(|c| c.2 == '╲'));
        assert!(line_cells((0, 0), (5, 0)).iter().all(|c| c.2 == '╌'));
        assert!(line_cells((0, 0), (0, 4)).iter().all(|c| c.2 == '╎'));
    }

    fn graph() -> Graph {
        let mut graph = Graph::new("demo");
        let main = graph.file("src/main.rs", 120);
        let lib = graph.file("src/lib.rs", 900);
        let view = graph.file("src/ui/view.rs", 400);
        graph.file("README.md", 0);
        graph.edge(main, lib, EdgeKind::Imports, 3, false);
        graph.edge(view, lib, EdgeKind::Imports, 1, false);
        graph.edge(lib, view, EdgeKind::Imports, 2, false);
        graph
    }

    #[test]
    fn edges_never_run_along_a_card() {
        let graph = graph();
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let view = View::fit(&world, Graph::ROOT, 100, 30);
        let drawing = render(&graph, &world, &facts, &view);
        assert!(!drawing.edges.is_empty(), "{}", drawing.canvas.to_text());
        let canvas = &drawing.canvas;
        for card in &drawing.placement.cards {
            if card.form != Form::Box {
                continue;
            }
            // the cells along each side: an edge there is an arrow tip or a line leaving at a
            // right angle, never one running beside the border
            let r = card.rect;
            for x in r.x..r.right() {
                for y in [r.y - 1, r.bottom()] {
                    if let Some(index) = canvas.at(x, y) {
                        let ch = canvas.cells[index].ch;
                        assert!(
                            !matches!(ch, '─' | '━' | '═'),
                            "an edge runs along {:?}:\n{}",
                            card.lines,
                            canvas.to_text()
                        );
                    }
                }
            }
        }
        // the pair both ways is one line
        assert!(drawing.edges.iter().any(|edge| edge.label.contains('/')));
    }

    #[test]
    fn a_node_the_layout_never_placed_is_skipped_until_it_is() {
        // a dependency an answer revealed after the layout was made (the crash of `V`: calls
        // into `std` while the focused file's functions were asked)
        let mut graph = graph();
        let world = layout(&graph);
        let lib = graph.find("src/lib.rs").unwrap();
        let serde = graph.dependency("serde");
        graph.edge(lib, serde, EdgeKind::Imports, 1, false);
        assert!(!world.contains(serde));
        let facts = Facts::new(&graph);
        let mut view = View::fit(&world, serde, 100, 30);
        view.cursor = Some(serde);
        let drawing = render(&graph, &world, &facts, &view);
        assert!(drawing.placement.card(serde).is_none());
        assert!(drawing.placement.card(lib).is_some());
        // the next layout places it
        let world = layout(&graph);
        let view = View::fit(&world, serde, 100, 30);
        let drawing = render(&graph, &world, &facts, &view);
        assert!(world.contains(serde));
        assert!(
            drawing.placement.card(serde).is_some(),
            "{}",
            drawing.canvas.to_text()
        );
    }

    #[test]
    fn the_same_view_draws_the_same_cells() {
        let graph = graph();
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let view = View::fit(&world, Graph::ROOT, 100, 30);
        let a = render(&graph, &world, &facts, &view);
        let b = render(&graph, &world, &facts, &view);
        assert_eq!(a.canvas, b.canvas);
    }
}
