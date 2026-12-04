//! A view of the map drawn into character cells: tree lines, cards and edges.
//!
//! - **Views**: the *focused* view (the default) draws the focus, its children, its parent and
//!   its siblings, all on the canvas, through a [`Lens`]; edges to nodes it doesn't show end at
//!   stubs on the border (`→ vortex-view/ 278`), one per far node. The *expanded* view draws
//!   the whole repository at the camera's scale, as far as the canvas goes (and a canvas beyond
//!   it, for the cursor); its edges to cards off the canvas end at stubs too.
//! - **Characters**: ASCII, the box-drawing and block characters the fork already draws, and
//!   its arrows. Boxes are light (`┌─┐`; a folder's corners rounded `╭╮`), the focus's heavy
//!   (`┏━┓`); a blip is `■`, a block `■` and its line.
//! - **Lines are orthogonal**: every line runs horizontally and vertically, turning on rounded
//!   corners (`╭ ╮ ╰ ╯`) where it is light; heavy and double lines turn on their own corners
//!   (`┏ ┓ ┗ ┛`, `╔ ╗ ╚ ╝`: the box-drawing set has no rounded ones).
//! - **Tree lines** (optional, on by default): light lines, dashed where straight (`╌` `╎`),
//!   from a node to each of its children drawn, routed like edges around cards, under
//!   everything else; the lines of one parent share their trunk.
//! - **Edges** are routed on the grid (A*), never through a card nor along its border: the cells
//!   around a card are kept free except where an edge leaves or enters it, at a right angle. An
//!   edge pays to run in a cell an unrelated edge runs in the same way, so edges take their own
//!   lanes, but edges sharing an end bundle into one trunk; crossings take mixed-weight
//!   junctions (`┿` `╂`), so a heavy edge never merges with a light one. A route much longer
//!   than the way there is dropped (counted as more edges). Weight by count: `─` one, `━` two
//!   to four, `═` five or more; an arrow tip at the end (`>` `<` `^` `v`), the count on the
//!   longest straight run (`3`, or `2/1` for a pair in both directions, drawn once).
//! - **Hues**: each cell says the kind it draws (a folder, a file, code; an import is a file's
//!   line, a call code's, a tree line a folder's) for the screen's colors by kind; and its group
//!   (top folder), for the tints.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::cards::{
    boxed, contents, place, place_stubs, title, Facts, Form, Placement, Scene, Stub, BLIP,
};
use crate::graph::{EdgeKind, Graph, Kind, NodeId};
use crate::layout::{Layout, Point, Rect};
use crate::zoom::{shown, Camera, Lens, Weights};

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
    /// A card's other lines, and a block's after its name.
    Text,
    /// A block's mark and name.
    Block,
    Blip,
    /// A tree line.
    Tree,
    Edge,
    Arrow,
    /// An edge's count, and a stub's.
    Count,
    /// A stub's arrow and name.
    Stub,
}

/// The kind a cell draws, for colors by kind: a card's node's, or a line's meaning (a tree
/// line is a folder's, an import a file's, a call code's).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Hue {
    #[default]
    None,
    /// The repository, folders, packages; tree lines.
    Folder,
    /// Files; imports.
    File,
    /// Types, functions and the like; calls.
    Code,
}

impl Hue {
    pub fn of(kind: Kind) -> Self {
        match kind {
            Kind::Repo | Kind::Folder | Kind::Dependency => Hue::Folder,
            Kind::File => Hue::File,
            Kind::Type | Kind::Member => Hue::Code,
        }
    }

    /// The hue of an edge of a kind.
    pub fn of_edge(kind: EdgeKind) -> Self {
        match kind {
            EdgeKind::Imports => Hue::File,
            _ => Hue::Code,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub class: Class,
    /// The kind of what the cell draws.
    pub hue: Hue,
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
            hue: Hue::None,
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

    fn put(&mut self, x: i32, y: i32, cell: Cell) {
        if let Some(index) = self.at(x, y) {
            self.cells[index] = cell;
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
    /// The expanded view's camera; the focused view's center (the focus) and inner scale.
    pub camera: Camera,
    /// The focused view's lens; `None` for the expanded view.
    pub lens: Option<Lens>,
    pub width: usize,
    pub height: usize,
    /// The node under the cursor: its edges are drawn first.
    pub cursor: Option<NodeId>,
    /// Lines from each node to its children.
    pub tree_lines: bool,
    /// At most this many edges between cards, those of the cursor and the focus first, then the
    /// heaviest (and as many to stubs).
    pub max_edges: usize,
}

impl View {
    /// The expanded view of `focus`'s system: the whole repository, `focus`'s disk fitted to a
    /// canvas of `width` by `height`.
    pub fn expanded(layout: &Layout, focus: NodeId, width: usize, height: usize) -> Self {
        Self {
            focus,
            camera: Camera::fit(layout, focus, width, height),
            lens: None,
            width,
            height,
            cursor: None,
            tree_lines: true,
            max_edges: 12,
        }
    }

    /// The focused view of `focus`: it, its children, its parent and its siblings fitted to a
    /// canvas of `width` by `height`. `zoom` sets the scale of the focus's disk (see
    /// [`Lens::fit`]). A node without a place yet gets the repository's view.
    pub fn focused(
        graph: &Graph,
        layout: &Layout,
        facts: &Facts,
        focus: NodeId,
        width: usize,
        height: usize,
        zoom: Option<f64>,
    ) -> Self {
        let focus = if layout.contains(focus) {
            focus
        } else {
            Graph::ROOT
        };
        let center = layout.point(focus).unwrap_or_default();
        let nodes = shown(graph, layout, focus);
        let children = &graph.node(focus).children;
        let points: Vec<(Point, bool)> = nodes
            .iter()
            .skip(1)
            .filter_map(|&id| Some((layout.point(id)?, children.contains(&id))))
            .collect();
        // room for the focus's card, a box of a few lines, and a cell around it
        let content = contents(graph, facts, focus);
        let (_, w, h) = boxed(&title(graph, focus), &content, content.len().min(3));
        let hole = (w as f64 / 2.0 + 3.0, h as f64 / 2.0 + 1.5);
        let lens = Lens::fit(center, &points, hole, width.max(1), height.max(1), zoom);
        Self {
            focus,
            camera: Camera {
                center,
                scale: lens.inner_scale,
            },
            lens: Some(lens),
            width,
            height,
            cursor: None,
            tree_lines: true,
            max_edges: 12,
        }
    }

    pub fn is_expanded(&self) -> bool {
        self.lens.is_none()
    }

    /// The canvas position of a world point.
    pub fn to_canvas(&self, point: Point) -> (f64, f64) {
        match &self.lens {
            Some(lens) => lens.to_canvas(point),
            None => self.camera.to_canvas(point, self.width, self.height),
        }
    }
}

/// An edge drawn: its ends as drawn (each end's nearest drawn ancestor, or the far node of a
/// stub) and what is written on it.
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
    /// Every card placed, also those just off the canvas (for the cursor to reach), and the
    /// focused view's stubs.
    pub placement: Placement,
    pub edges: Vec<DrawnEdge>,
    /// Edges between drawn nodes left out (over the cap, or without a route).
    pub more_edges: usize,
    /// The stubs drawn (the focused view's are in the placement too).
    pub stubs: Vec<Stub>,
    /// Stubs without room on the border.
    pub stubs_hidden: usize,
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
    let nodes = view.lens.as_ref().map(|_| shown(graph, layout, view.focus));
    let placement = place(&Scene {
        graph,
        layout,
        facts,
        weights: &weights,
        camera: view.camera,
        width: view.width.max(1),
        height: view.height.max(1),
        focus: view.focus,
        focused: view.lens.as_ref().zip(nodes.as_deref()),
    });
    paint(graph, layout, placement, view)
}

/// Paints a placement.
pub fn paint(graph: &Graph, layout: &Layout, placement: Placement, view: &View) -> Drawing {
    let (width, height) = (view.width.max(1), view.height.max(1));
    let mut canvas = Canvas::new(width, height);
    let screen = Rect::new(0, 0, width as i32, height as i32);
    let on_screen = |id: NodeId| {
        placement
            .card(id)
            .is_some_and(|card| card.rect.intersects(&screen))
    };

    // edges between the nearest drawn ancestors of their ends (a stub stands for what is
    // under its far node)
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
        // calls leave and enter a function drawn, never a file or folder they were lifted to
        // (a stub stands for the far end)
        let stub = |id: NodeId| placement.card(id).is_some_and(|c| c.form == Form::Stub);
        let code = |id: NodeId| graph.node(id).kind.is_inside_file();
        if edge.kind == EdgeKind::Calls
            && !((code(from) || stub(from)) && (code(to) || stub(to)) && !(stub(from) && stub(to)))
        {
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
    lines.retain(|line| on_screen(line.from) || on_screen(line.to));
    // the focused view draws the focus's own connections: those of it and its children
    if !view.is_expanded() {
        let own = |id: NodeId| graph.contains(view.focus, id);
        lines.retain(|line| own(line.from) || own(line.to));
    }

    // the stubs: the focused view's are cards; the expanded view's stand for the cards off the
    // canvas its edges go to
    let mut stubs = placement.stubs.clone();
    let mut stubs_hidden = placement.stubs_hidden;
    if view.is_expanded() {
        let mut counts: BTreeMap<NodeId, u32> = BTreeMap::new();
        for line in &lines {
            for (near, far) in [(line.from, line.to), (line.to, line.from)] {
                if on_screen(near) && !on_screen(far) {
                    *counts.entry(far).or_insert(0) += line.count;
                }
            }
        }
        let mut wants: Vec<(NodeId, u32, (f64, f64))> = counts
            .into_iter()
            .filter_map(|(far, count)| {
                let (x, y) = placement.card(far)?.rect.center();
                Some((far, count, (x as f64, y as f64)))
            })
            .collect();
        wants.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let center = (width as f64 / 2.0, height as f64 / 2.0);
        let on_canvas: Vec<_> = placement
            .cards
            .iter()
            .filter(|card| card.rect.intersects(&screen))
            .cloned()
            .collect();
        let (placed, hidden) = place_stubs(graph, &on_canvas, &wants, center, width, height);
        stubs = placed;
        stubs_hidden = hidden;
    }
    let stub_rect: HashMap<NodeId, Rect> = stubs.iter().map(|stub| (stub.far, stub.rect)).collect();
    // where each end of a line is drawn: its card on the canvas, or its stub
    let end_rect = |id: NodeId| -> Option<Rect> {
        let card = placement.card(id)?;
        if card.form != Form::Stub && card.rect.intersects(&screen) {
            Some(card.rect)
        } else {
            stub_rect.get(&id).copied()
        }
    };
    let is_stub = |id: NodeId| {
        stub_rect.contains_key(&id)
            && placement
                .card(id)
                .is_none_or(|card| card.form == Form::Stub || !card.rect.intersects(&screen))
    };
    lines.retain(|line| !(is_stub(line.from) && is_stub(line.to)));

    // the cells cards and stubs take, and those around them: 2 around a box (no line runs
    // there but to leave or enter it), 1 around a block, a blip or a stub (a line may pass)
    let mut taken = vec![false; width * height];
    let mut around = vec![0u8; width * height];
    let rects = placement
        .cards
        .iter()
        .filter(|card| card.form != Form::Stub)
        .map(|card| (card.rect, card.form == Form::Box))
        .chain(stubs.iter().map(|stub| (stub.rect, false)));
    for (rect, boxed) in rects {
        let clip = |rect: Rect| {
            (rect.y.max(0)..rect.bottom().min(height as i32)).flat_map(move |y| {
                (rect.x.max(0)..rect.right().min(width as i32))
                    .map(move |x| y as usize * width + x as usize)
            })
        };
        for index in clip(rect) {
            taken[index] = true;
        }
        for index in clip(rect.grown(1)) {
            around[index] = around[index].max(1 + boxed as u8);
        }
    }

    // the cells lines may take, and the regions they connect
    let open: Vec<bool> = (0..width * height)
        .map(|index| !taken[index] && around[index] < 2)
        .collect();
    let region = regions(&open, width, height);
    let mut scratch = Scratch::new(width * height, TREE_STEPS);

    // tree lines, under everything: routed from each drawn parent to each child, the lines
    // of one parent bundled into a trunk
    let no_tree = vec![[0u8; 4]; width * height];
    let mut tree = Router::new(
        width,
        height,
        &taken,
        &open,
        &around,
        &no_tree,
        region.clone(),
    );
    let mut tree_group = vec![0u16; width * height];
    if view.tree_lines {
        let mut parents: Vec<NodeId> = Vec::new();
        for card in &placement.cards {
            if card.form == Form::Stub || !card.rect.intersects(&screen) {
                continue;
            }
            let Some(parent) = graph.node(card.id).parent else {
                continue;
            };
            let Some(from) = placement.card(parent).filter(|c| c.form != Form::Stub) else {
                continue;
            };
            let bit = match parents.iter().position(|&p| p == parent) {
                Some(index) => index,
                None => {
                    parents.push(parent);
                    parents.len() - 1
                }
            };
            let line = 1u64 << (bit % 64);
            let Some(path) = tree.route(
                &mut scratch,
                &ports(from.rect),
                &ports(card.rect),
                from.rect,
                card.rect,
                line,
                false,
            ) else {
                continue;
            };
            tree.draw(&path, from.rect, card.rect, 1, line, Hue::Folder);
            let group = layout.group(card.id);
            for &(x, y) in &path {
                if let Some(cell) = canvas.at(x, y) {
                    tree_group[cell] = group;
                }
            }
        }
        for (index, arms) in tree.arms.iter().enumerate() {
            if *arms != [0; 4] && !taken[index] {
                // dashed where straight, so a tree line never reads as an edge
                let ch = match glyph(*arms) {
                    '─' => '╌',
                    '│' => '╎',
                    ch => ch,
                };
                canvas.cells[index] = Cell {
                    ch,
                    class: Class::Tree,
                    hue: Hue::Folder,
                    group: tree_group[index],
                    node: None,
                };
            }
        }
    }
    let tree_arms = tree.arms;

    // cards
    for card in &placement.cards {
        if !card.rect.intersects(&screen) || card.form == Form::Stub {
            continue;
        }
        let node = graph.node(card.id);
        let focus = card.id == view.focus;
        let cell = |ch: char, class: Class| Cell {
            ch,
            class,
            hue: Hue::of(node.kind),
            group: layout.group(card.id),
            node: Some(card.id),
        };
        let rect = card.rect;
        match card.form {
            Form::Blip => canvas.put(rect.x, rect.y, cell(BLIP, Class::Blip)),
            Form::Block => {
                // the mark and the name in the node's color, the rest as text
                let named = title(graph, card.id).chars().count() + 2;
                let class = if focus {
                    Class::FocusTitle
                } else {
                    Class::Block
                };
                for (offset, ch) in card.lines[0].chars().enumerate() {
                    let class = if offset < named { class } else { Class::Text };
                    canvas.put(rect.x + offset as i32, rect.y, cell(ch, class));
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
                } else if matches!(node.kind, Kind::Folder | Kind::Repo | Kind::Dependency) {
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
                        canvas.put(x, y, cell(ch, class));
                    }
                }
                for (row, line) in card.lines.iter().enumerate() {
                    let class = if row == 0 { title } else { Class::Text };
                    for (offset, ch) in line.chars().enumerate() {
                        canvas.put(
                            rect.x + 2 + offset as i32,
                            rect.y + 1 + row as i32,
                            cell(ch, class),
                        );
                    }
                }
            }
            Form::Stub => {}
        }
    }

    // which lines are drawn: between cards on the canvas, the cursor's and the focus's first,
    // then the heaviest; as many to stubs
    let touches =
        |line: &Line, id: Option<NodeId>| id.is_some_and(|id| line.from == id || line.to == id);
    lines.sort_by(|a, b| {
        touches(b, view.cursor)
            .cmp(&touches(a, view.cursor))
            .then_with(|| touches(b, Some(view.focus)).cmp(&touches(a, Some(view.focus))))
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| (a.from, a.to, a.kind).cmp(&(b.from, b.to, b.kind)))
    });
    let to_stub = |line: &Line| is_stub(line.from) || is_stub(line.to);
    let mut kept = Vec::new();
    let (mut between, mut stubbed) = (0, 0);
    let total = lines.len();
    let mut stubs_reached: HashSet<NodeId> = HashSet::new();
    for line in lines {
        let ends = end_rect(line.from).is_some() && end_rect(line.to).is_some();
        let room = if to_stub(&line) {
            // one line to each stub (its count says how many edges it stands for): the
            // cursor's, else the heaviest
            let far = if is_stub(line.to) { line.to } else { line.from };
            stubbed += 1;
            stubbed <= view.max_edges && stubs_reached.insert(far)
        } else {
            between += 1;
            between <= view.max_edges
        };
        if ends && room {
            kept.push(line);
        }
    }
    let lines = kept;
    let heaviest = lines.iter().map(|line| line.count).max().unwrap_or(1);
    let mut router = Router::new(width, height, &taken, &open, &around, &tree_arms, region);
    scratch.left = DRAWING_STEPS;
    let mut marks: Vec<(i32, i32, char, Class, Hue)> = Vec::new();
    let mut labelled: HashSet<(i32, i32)> = HashSet::new();
    let mut edges = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let (Some(from), Some(to)) = (end_rect(line.from), end_rect(line.to)) else {
            continue;
        };
        // routed from a card on the canvas (never from a stub)
        let reversed = is_stub(line.from);
        let (start, goal) = if reversed { (to, from) } else { (from, to) };
        let stub = to_stub(line);
        // the lines sharing an end with this one bundle with it
        let friends: u64 = lines
            .iter()
            .enumerate()
            .filter(|(_, other)| {
                other.from == line.from
                    || other.to == line.to
                    || other.from == line.to
                    || other.to == line.from
            })
            .fold(0, |mask, (other, _)| mask | 1u64 << (other % 64));
        let Some(path) = router.route(
            &mut scratch,
            &ports(start),
            &ports(goal),
            start,
            goal,
            friends,
            stub,
        ) else {
            continue;
        };
        let weight = weight_of(line.count, heaviest);
        let hue = Hue::of_edge(line.kind);
        router.draw(&path, start, goal, weight, 1u64 << (index % 64), hue);
        let last = *path.last().unwrap();
        let first = path[0];
        // the arrow tips: at the end the edge goes to, and at both for a pair; never at a
        // stub, whose own arrow points out
        let (tip_at_goal, tip_at_start) = if stub {
            (false, reversed || line.both)
        } else {
            (true, line.both)
        };
        if tip_at_goal {
            marks.push((last.0, last.1, tip(last, goal), Class::Arrow, hue));
        }
        if tip_at_start {
            marks.push((first.0, first.1, tip(first, start), Class::Arrow, hue));
        }
        if !stub {
            if let Some((x, y)) = label_place(&path, line.label.chars().count(), &labelled) {
                for (offset, ch) in line.label.chars().enumerate() {
                    marks.push((x + offset as i32, y, ch, Class::Count, hue));
                    labelled.insert((x + offset as i32, y));
                }
            }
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
            canvas.cells[index] = Cell {
                ch: glyph(*arms),
                class: Class::Edge,
                hue: router.hue[index],
                group: 0,
                node: None,
            };
        }
    }
    for (x, y, ch, class, hue) in marks {
        canvas.put(
            x,
            y,
            Cell {
                ch,
                class,
                hue,
                group: 0,
                node: None,
            },
        );
    }
    // the stubs, over everything
    for stub in &stubs {
        let far = graph.node(stub.far);
        for (offset, ch) in stub.text.chars().enumerate() {
            let class = if offset >= stub.count_at {
                Class::Count
            } else {
                Class::Stub
            };
            canvas.put(
                stub.rect.x + offset as i32,
                stub.rect.y,
                Cell {
                    ch,
                    class,
                    hue: Hue::of(far.kind),
                    group: layout.group(stub.far),
                    node: Some(stub.far),
                },
            );
        }
    }

    Drawing {
        canvas,
        more_edges: total - edges.len(),
        placement,
        edges,
        stubs,
        stubs_hidden,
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

/// The arrow tip at `at`, pointing into `rect`.
fn tip(at: (i32, i32), rect: Rect) -> char {
    match side(rect, at) {
        W => '>',
        E => '<',
        N => 'v',
        _ => '^',
    }
}

/// Where an edge's label goes: centered on the path's longest horizontal run with room for it
/// and a line cell on each side, and not on another label.
fn label_place(
    path: &[(i32, i32)],
    length: usize,
    labelled: &HashSet<(i32, i32)>,
) -> Option<(i32, i32)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    for index in 1..=path.len() {
        let straight = index < path.len()
            && path[index].1 == path[start].1
            && (path[index].0 - path[index - 1].0).abs() == 1;
        if !straight {
            runs.push((start, index - start));
            start = index;
        }
    }
    runs.sort_by_key(|&(start, run)| (Reverse(run), start));
    runs.into_iter()
        .take_while(|&(_, run)| run >= length + 2)
        .find_map(|(start, run)| {
            let a = path[start];
            let b = path[start + run - 1];
            let left = a.0.min(b.0) + (run as i32 - length as i32) / 2;
            let free = (0..length as i32).all(|offset| !labelled.contains(&(left + offset, a.1)));
            free.then_some((left, a.1))
        })
}

/// Labels each 4-connected region of `open` cells with a number from 1 (0 for closed cells).
fn regions(open: &[bool], width: usize, height: usize) -> Vec<u32> {
    let mut region = vec![0u32; open.len()];
    let mut next = 0;
    let mut stack = Vec::new();
    for seed in 0..open.len() {
        if !open[seed] || region[seed] != 0 {
            continue;
        }
        next += 1;
        region[seed] = next;
        stack.push(seed);
        while let Some(index) = stack.pop() {
            let (x, y) = (index % width, index / width);
            let neighbours = [
                (y > 0).then(|| index - width),
                (x + 1 < width).then(|| index + 1),
                (y + 1 < height).then(|| index + width),
                (x > 0).then(|| index - 1),
            ];
            for neighbour in neighbours.into_iter().flatten() {
                if open[neighbour] && region[neighbour] == 0 {
                    region[neighbour] = next;
                    stack.push(neighbour);
                }
            }
        }
    }
    region
}

struct Router<'a> {
    width: usize,
    height: usize,
    taken: &'a [bool],
    /// What a step into each cell costs over a plain one, vertically and horizontally:
    /// around a smaller card (a line may pass, at a price), along or across a tree line
    /// (crossing one is fine, running along it hides it); `CLOSED` where no line goes (a card,
    /// around a box) but to leave or enter it.
    extra: Vec<[u8; 2]>,
    /// The connected region of open cells each open cell is in (0 for the others): a route
    /// between two regions fails at once rather than after searching all of one.
    region: Vec<u32>,
    /// The lines (a bit each) through each cell so far: vertically, horizontally.
    used: Vec<[u64; 2]>,
    /// The arms of the lines through each cell (N E S W), by weight: 1 light, 2 heavy, 3 double.
    arms: Vec<[u8; 4]>,
    /// The hue of the heaviest line through each cell.
    hue: Vec<Hue>,
}

const CLOSED: u8 = u8::MAX;

/// A route's search state, per cell and direction.
#[derive(Clone, Copy)]
struct State {
    cost: u32,
    came: u32,
    /// `2 * round` once reached in the current round, `2 * round + 1` once expanded.
    stamp: u32,
}

/// A route's search, kept between routes (made once a drawing): states are valid where
/// their stamp is the current round's.
struct Scratch {
    states: Vec<State>,
    /// The goal cells (per cell).
    goal: Vec<u32>,
    round: u32,
    /// The states to expand, by estimate.
    queue: Buckets,
    /// The steps the drawing's searches may still take.
    left: usize,
}

impl Scratch {
    fn new(cells: usize, left: usize) -> Scratch {
        Scratch {
            states: vec![
                State {
                    cost: u32::MAX,
                    came: u32::MAX,
                    stamp: 0,
                };
                cells * 4
            ],
            goal: vec![0; cells],
            round: 0,
            queue: Buckets::default(),
            left,
        }
    }
}

/// A priority queue of states by estimate (an integer, never far from the last taken): a
/// bucket per estimate, last in first out within one, which takes the farthest along first
/// on a grid's plateaus.
#[derive(Default)]
struct Buckets {
    /// The states (and their cost when queued) of each estimate.
    buckets: Vec<Vec<(u32, u32)>>,
    /// No bucket below this one holds a state.
    lowest: usize,
    len: usize,
}

impl Buckets {
    fn clear(&mut self) {
        if self.len > 0 {
            for bucket in &mut self.buckets[self.lowest..] {
                bucket.clear();
            }
        }
        self.lowest = self.buckets.len();
        self.len = 0;
    }

    fn push(&mut self, estimate: u32, made: u32, state: u32) {
        let estimate = estimate as usize;
        if estimate >= self.buckets.len() {
            self.buckets.resize_with(estimate + 1, Vec::new);
        }
        self.buckets[estimate].push((state, made));
        self.lowest = self.lowest.min(estimate);
        self.len += 1;
    }

    fn pop(&mut self) -> Option<(u32, u32, u32)> {
        if self.len == 0 {
            return None;
        }
        while self.buckets[self.lowest].is_empty() {
            self.lowest += 1;
        }
        let (state, made) = self.buckets[self.lowest].pop()?;
        self.len -= 1;
        Some((self.lowest as u32, made, state))
    }
}

const STEPS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

/// The steps of a route's search at most, and of all a drawing's: the routes that would take
/// more (the least important ones, routed last) are left out, so a frame takes a few
/// milliseconds whatever the drawing.
const ROUTE_STEPS: usize = 16_000;
const DRAWING_STEPS: usize = 60_000;
const TREE_STEPS: usize = 30_000;
/// How much more the search weighs the way left than the way made, in quarters: twice, so a
/// route is found in a fraction of the steps and costs at most twice the cheapest.
const GREED: u32 = 8;

impl<'a> Router<'a> {
    fn new(
        width: usize,
        height: usize,
        taken: &'a [bool],
        open: &[bool],
        around: &[u8],
        tree: &[[u8; 4]],
        region: Vec<u32>,
    ) -> Router<'a> {
        let extra = (0..width * height)
            .map(|index| {
                if !open[index] {
                    return [CLOSED; 2];
                }
                let near = if around[index] > 0 { 15 } else { 0 };
                let arms = tree[index];
                let crossed = if arms != [0; 4] { 2 } else { 0 };
                let along = |a: u8, b: u8| if a.max(b) > 0 { 8 } else { crossed };
                [
                    near + along(arms[N], arms[S]),
                    near + along(arms[E], arms[W]),
                ]
            })
            .collect();
        Router {
            width,
            height,
            taken,
            extra,
            region,
            used: vec![[0u64; 2]; width * height],
            arms: vec![[0u8; 4]; width * height],
            hue: vec![Hue::None; width * height],
        }
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height)
            .then(|| y as usize * self.width + x as usize)
    }

    /// The cheapest path from one of `starts` to one of `goals`, around cards (but the two
    /// ends' own surroundings), turns and lanes of unrelated lines costing more, lanes of
    /// `friends` (lines sharing an end) less. A `far` end (a stub, on the border) may be
    /// reached by a longer way.
    #[allow(clippy::too_many_arguments)]
    fn route(
        &self,
        scratch: &mut Scratch,
        starts: &[(i32, i32)],
        goals: &[(i32, i32)],
        from: Rect,
        to: Rect,
        friends: u64,
        far: bool,
    ) -> Option<Vec<(i32, i32)>> {
        let (width, height) = (self.width as i32, self.height as i32);
        let usable =
            |x: i32, y: i32| -> bool { self.index(x, y).is_some_and(|index| !self.taken[index]) };
        scratch.round += 1;
        let round = scratch.round;
        let steps_left = scratch.left.min(ROUTE_STEPS);
        let Scratch {
            states,
            goal,
            queue,
            left,
            ..
        } = scratch;
        let (reached, done) = (round * 2, round * 2 + 1);
        queue.clear();
        let is_goal_cell = |goal: &[u32], index: usize| goal[index] == round;
        // the goals' bounds: the way left from a cell is at least the way to them, and a turn
        // for each axis the cell is off them and isn't heading along
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(x, y) in goals {
            if usable(x, y) {
                goal[self.index(x, y).unwrap()] = round;
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
        if x0 > x1 {
            return None;
        }
        // the regions a route may enter its goals from, and leave its start into
        let near = |x: i32, y: i32, out: &mut Vec<u32>| {
            for (dx, dy) in STEPS {
                if let Some(index) = self.index(x + dx, y + dy) {
                    if is_goal_cell(goal, index) {
                        out.push(u32::MAX);
                    } else if self.region[index] > 0 {
                        out.push(self.region[index]);
                    }
                }
            }
        };
        let mut goal_regions = Vec::new();
        for &(x, y) in goals {
            if usable(x, y) {
                near(x, y, &mut goal_regions);
            }
        }
        let reachable = starts.iter().any(|&(x, y)| {
            if !usable(x, y) {
                return false;
            }
            let index = self.index(x, y).unwrap();
            let (dx, dy) = STEPS[side(from, (x, y))];
            is_goal_cell(goal, index)
                || self.index(x + dx, y + dy).is_some_and(|next| {
                    is_goal_cell(goal, next)
                        || (self.region[next] > 0 && goal_regions.contains(&self.region[next]))
                })
        });
        if !reachable {
            return None;
        }
        let heuristic = |x: i32, y: i32, direction: usize| -> u32 {
            let (dx, along_x) = if x < x0 {
                (x0 - x, Some(E))
            } else if x > x1 {
                (x - x1, Some(W))
            } else {
                (0, None)
            };
            let (dy, along_y) = if y < y0 {
                (y0 - y, Some(S))
            } else if y > y1 {
                (y - y1, Some(N))
            } else {
                (0, None)
            };
            let turns = match (along_x, along_y) {
                (None, None) => 0,
                (Some(a), None) | (None, Some(a)) => {
                    if direction == a {
                        0
                    } else if direction == (a + 2) % 4 {
                        2
                    } else {
                        1
                    }
                }
                (Some(a), Some(b)) => 1 + (direction != a && direction != b) as u32,
            };
            (dx + dy) as u32 * 10 + turns * 20
        };
        let is_goal = |index: usize| goal[index] == round;
        let greedy = |h: u32| h * GREED / 4;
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
            let at = &mut states[state];
            if at.stamp != reached || start < at.cost {
                *at = State {
                    cost: start,
                    came: u32::MAX,
                    stamp: reached,
                };
                queue.push(
                    start + greedy(heuristic(x, y, direction)),
                    start,
                    state as u32,
                );
            }
        }
        // a path much longer than the way there is noise: no edge is better (a stub's, to the
        // border, may wander more)
        let direct = ((tx - fx).abs() + (ty - fy).abs()) as u32 * 10;
        let budget = if far {
            direct * 2 + 300
        } else {
            direct * 3 / 2 + 200
        };
        let mut expanded = 0;
        let found = loop {
            let Some((_, made, state)) = queue.pop() else {
                break None;
            };
            let state = state as usize;
            let at = &mut states[state];
            if made != at.cost || at.stamp == done {
                // stale (reached more cheaply since), or done: a state is expanded once, which
                // keeps a greedy search's steps bounded by the grid
                continue;
            }
            at.stamp = done;
            let leaving = at.came == u32::MAX;
            let (index, direction) = (state / 4, state % 4);
            if is_goal(index) {
                break Some(state);
            }
            expanded += 1;
            // this way costs more than the budget already
            let (x, y) = ((index % self.width) as i32, (index / self.width) as i32);
            if expanded > steps_left || made + heuristic(x, y, direction) > budget {
                break None;
            }
            let [here_v, here_h] = self.used[index];
            let strangers_here = (here_v | here_h) & !friends != 0;
            for (next_direction, &(dx, dy)) in STEPS.iter().enumerate() {
                // never back, and the first step goes straight out of the card
                if next_direction == (direction + 2) % 4 || (leaving && next_direction != direction)
                {
                    continue;
                }
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= width || ny >= height {
                    continue;
                }
                let next = ny as usize * self.width + nx as usize;
                let axis = next_direction % 2; // 0 vertical, 1 horizontal
                let extra = self.extra[next][axis];
                if extra == CLOSED && !is_goal(next) {
                    continue;
                }
                let [vertical, horizontal] = self.used[next];
                let (same, across) = if axis == 1 {
                    (horizontal, vertical)
                } else {
                    (vertical, horizontal)
                };
                let strangers = same & !friends;
                // riding a friend's lane bundles with it
                let mut step = if same != 0 && strangers == 0 { 7 } else { 10 };
                if next_direction != direction {
                    step += 20;
                    // turning where an unrelated line runs would read as a junction of the two
                    if strangers_here {
                        step += 60;
                    }
                }
                step += strangers.count_ones() * 60 + across.count_ones() * 5;
                if extra != CLOSED {
                    step += extra as u32;
                }
                let next_state = next * 4 + next_direction;
                let total = made + step;
                let to = &mut states[next_state];
                if to.stamp != done && (to.stamp != reached || total < to.cost) {
                    *to = State {
                        cost: total,
                        came: state as u32,
                        stamp: reached,
                    };
                    queue.push(
                        total + greedy(heuristic(nx, ny, next_direction)),
                        total,
                        next_state as u32,
                    );
                }
            }
        };
        *left = left.saturating_sub(expanded);
        let mut at = found?;
        let cell = |state: usize| {
            let index = state / 4;
            ((index % self.width) as i32, (index / self.width) as i32)
        };
        let mut path = vec![cell(at)];
        while states[at].came != u32::MAX {
            at = states[at].came as usize;
            path.push(cell(at));
        }
        path.reverse();
        Some(path)
    }

    /// Draws `path` (from `from` to `to`) at `weight`: the arms of each cell; `line` is its bit.
    fn draw(&mut self, path: &[(i32, i32)], from: Rect, to: Rect, weight: u8, line: u64, hue: Hue) {
        let set = |router: &mut Self, (x, y): (i32, i32), arm: usize| {
            if let Some(index) = router.index(x, y) {
                let current = &mut router.arms[index][arm];
                if weight >= *current {
                    router.hue[index] = hue;
                }
                *current = (*current).max(weight);
            }
        };
        // the first cell reaches into the card it leaves
        let into = (side(from, path[0]) + 2) % 4;
        set(self, path[0], into);
        // and the last into the card it enters (under its arrow tip, if it has one)
        let last = path[path.len() - 1];
        set(self, last, (side(to, last) + 2) % 4);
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
                    self.used[index][axis] |= line;
                }
            }
        }
    }
}

/// The box-drawing character for a cell whose lines go out in each direction (N E S W) at a
/// weight: 0 none, 1 light, 2 heavy, 3 double. A light line turns on a rounded corner. Light and heavy mix freely (`┿` `╂` `┝`);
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
        (k(0, 1, 1, 0), '╭'),
        (k(0, 2, 1, 0), '┍'),
        (k(0, 1, 2, 0), '┎'),
        (k(0, 2, 2, 0), '┏'),
        (k(0, 0, 1, 1), '╮'),
        (k(0, 0, 1, 2), '┑'),
        (k(0, 0, 2, 1), '┒'),
        (k(0, 0, 2, 2), '┓'),
        (k(1, 1, 0, 0), '╰'),
        (k(1, 2, 0, 0), '┕'),
        (k(2, 1, 0, 0), '┖'),
        (k(2, 2, 0, 0), '┗'),
        (k(1, 0, 0, 1), '╯'),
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
        assert_eq!(glyph([0, 1, 1, 0]), '╭');
        assert_eq!(glyph([1, 0, 0, 1]), '╯');
        // heavy and double lines turn on their own corners
        assert_eq!(glyph([0, 2, 2, 0]), '┏');
        assert_eq!(glyph([3, 0, 0, 3]), '╝');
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
    fn tree_lines_go_around_cards_and_share_a_trunk() {
        let (w, h) = (60, 30);
        let parent = Rect::new(2, 2, 12, 4);
        let wall = Rect::new(20, 0, 6, 12);
        let children = [Rect::new(40, 4, 8, 1), Rect::new(40, 8, 8, 1)];
        let mut taken = vec![false; w * h];
        let mut around = vec![0u8; w * h];
        for (rect, boxed) in [
            (parent, true),
            (wall, true),
            (children[0], false),
            (children[1], false),
        ] {
            for y in rect.y.max(0)..rect.bottom() {
                for x in rect.x.max(0)..rect.right() {
                    taken[y as usize * w + x as usize] = true;
                }
            }
            let grown = rect.grown(1);
            for y in grown.y.max(0)..grown.bottom() {
                for x in grown.x.max(0)..grown.right() {
                    let cell = &mut around[y as usize * w + x as usize];
                    *cell = (*cell).max(1 + boxed as u8);
                }
            }
        }
        let open: Vec<bool> = (0..w * h).map(|i| !taken[i] && around[i] < 2).collect();
        let none = vec![[0u8; 4]; w * h];
        let mut router = Router::new(w, h, &taken, &open, &around, &none, regions(&open, w, h));
        let mut scratch = Scratch::new(w * h, TREE_STEPS);
        let mut paths = Vec::new();
        for child in children {
            let path = router
                .route(
                    &mut scratch,
                    &ports(parent),
                    &ports(child),
                    parent,
                    child,
                    1,
                    false,
                )
                .unwrap();
            router.draw(&path, parent, child, 1, 1, Hue::Folder);
            // around the wall, never through a card nor beside a box
            assert!(
                path.iter()
                    .all(|&(x, y)| !taken[y as usize * w + x as usize]),
                "{path:?}"
            );
            assert!(
                path.iter().all(|&(x, y)| !wall.grown(1).contains(x, y)),
                "{path:?}"
            );
            paths.push(path);
        }
        // the second line rides the first one's trunk most of the way
        let shared = paths[1]
            .iter()
            .filter(|cell| paths[0].contains(cell))
            .count();
        assert!(shared * 2 > paths[1].len(), "{paths:?}");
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
        let view = View::expanded(&world, Graph::ROOT, 100, 30);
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
        let mut view = View::expanded(&world, serde, 100, 30);
        view.cursor = Some(serde);
        let drawing = render(&graph, &world, &facts, &view);
        assert!(drawing.placement.card(serde).is_none());
        assert!(drawing.placement.card(lib).is_some());
        // the next layout places it
        let world = layout(&graph);
        let view = View::expanded(&world, serde, 100, 30);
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
        let view = View::expanded(&world, Graph::ROOT, 100, 30);
        let a = render(&graph, &world, &facts, &view);
        let b = render(&graph, &world, &facts, &view);
        assert_eq!(a.canvas, b.canvas);
    }

    #[test]
    fn two_edges_into_one_far_folder_make_one_stub_with_their_sum() {
        let mut graph = Graph::new("demo");
        let focus = graph.file("src/a.rs", 200);
        graph.file("src/b.rs", 100);
        let x = graph.file("lib/x.rs", 100);
        let y = graph.file("lib/y.rs", 100);
        graph.edge(focus, x, EdgeKind::Imports, 3, false);
        graph.edge(focus, y, EdgeKind::Imports, 4, false);
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let view = View::focused(&graph, &world, &facts, focus, 100, 30, None);
        let drawing = render(&graph, &world, &facts, &view);
        let lib = graph.find("lib").unwrap();
        assert_eq!(drawing.stubs.len(), 1, "{}", drawing.canvas.to_text());
        let stub = &drawing.stubs[0];
        assert_eq!(stub.far, lib);
        assert_eq!(stub.count, 7);
        assert!(stub.text.contains("lib/"), "{}", stub.text);
        assert!(stub.text.ends_with(" 7"), "{}", stub.text);
        assert!(drawing.canvas.to_text().contains(&stub.text));
    }

    #[test]
    fn a_block_reads_mark_name_dash_what_it_is() {
        let mut graph = Graph::new("demo");
        let main = graph.file("src/main.rs", 120);
        let lib = graph.file("src/lib.rs", 900);
        graph.file("src/ui/view.rs", 400);
        graph.edge(main, lib, EdgeKind::Imports, 1, false);
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        // far enough out that the files are blocks, not boxes
        let mut found = false;
        let src = graph.find("src").unwrap();
        'sizes: for focus in [src, Graph::ROOT] {
            for w in (30..=120).step_by(5) {
                let view = View::focused(&graph, &world, &facts, focus, w, w / 3, None);
                let drawing = render(&graph, &world, &facts, &view);
                let text = drawing.canvas.to_text();
                let Some(card) =
                    drawing.placement.cards.iter().find(|card| {
                        card.form == Form::Block && card.lines[0] == "■ lib.rs - 900 loc"
                    })
                else {
                    continue;
                };
                assert!(text.contains("■ lib.rs - 900 loc"), "{text}");
                let cell = drawing
                    .canvas
                    .get(card.rect.x as usize, card.rect.y as usize);
                assert_eq!((cell.ch, cell.class), ('■', Class::Block), "{text}");
                found = true;
                break 'sizes;
            }
        }
        assert!(found, "no size drew lib.rs as a block");
    }

    #[test]
    fn lines_and_cards_carry_the_hue_of_what_they_mean() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 300);
        graph.file("src/b.rs", 300);
        let c = graph.file("src/c.rs", 300);
        let f = graph.symbol(a, Kind::Member, "f", 20);
        let g = graph.symbol(a, Kind::Member, "g", 20);
        graph.set_callable(f, true);
        graph.set_callable(g, true);
        graph.edge(a, c, EdgeKind::Imports, 5, false);
        graph.edge(f, g, EdgeKind::Calls, 5, false);
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let mut view = View::focused(&graph, &world, &facts, a, 160, 60, None);
        view.tree_lines = true;
        let drawing = render(&graph, &world, &facts, &view);
        let kinds: Vec<EdgeKind> = drawing.edges.iter().map(|edge| edge.kind).collect();
        assert!(kinds.contains(&EdgeKind::Imports), "{kinds:?}");
        assert!(kinds.contains(&EdgeKind::Calls), "{kinds:?}");
        let text = drawing.canvas.to_text();
        let hues = |class: Class| -> Vec<Hue> {
            let mut out: Vec<Hue> = drawing
                .canvas
                .cells
                .iter()
                .filter(|cell| cell.class == class)
                .map(|cell| cell.hue)
                .collect();
            out.sort();
            out.dedup();
            out
        };
        assert_eq!(hues(Class::Tree), [Hue::Folder], "{text}");
        let edges = hues(Class::Edge);
        assert!(edges.contains(&Hue::File), "{edges:?}\n{text}");
        assert!(edges.contains(&Hue::Code), "{edges:?}\n{text}");
        assert!(!edges.contains(&Hue::Folder), "{edges:?}\n{text}");
        // a box's border has its node's hue
        let mut borders = Vec::new();
        for card in &drawing.placement.cards {
            if card.form != Form::Box {
                continue;
            }
            let cell = drawing
                .canvas
                .get(card.rect.x as usize, card.rect.y as usize);
            let expected = Hue::of(graph.node(card.id).kind);
            assert_eq!(cell.hue, expected, "{:?}\n{text}", card.lines);
            assert!(matches!(cell.class, Class::Border | Class::FocusBorder));
            borders.push(expected);
        }
        assert!(borders.contains(&Hue::Folder), "{borders:?}\n{text}");
        assert!(borders.contains(&Hue::File), "{borders:?}\n{text}");
        assert!(borders.contains(&Hue::Code), "{borders:?}\n{text}");
    }
}
