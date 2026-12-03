//! The world: one fixed position for every node, in cells at the closest zoom.
//!
//! - **Folders and files** are placed by their paths and sizes only, never by edges or symbols:
//!   so the same repository always looks the same, a file's box is there before any language
//!   server answered, and streaming edges or symbols in never moves anything.
//! - **A file's size** is its lines of code, quantized (sizes go up in steps of 25 %), so that
//!   editing a few lines doesn't move its neighbours. Data and prose (0 lines) get the smallest box.
//! - **A folder** packs its subfolders, then its files, in name order, into shelves (rows) about
//!   as wide as they are tall on screen, with gutters for edges between them.
//! - **Types and members** are packed inside their file's box (which they never resize), in the
//!   file's order: a type is a box of its members. What doesn't fit is counted
//!   ([`Layout::overflow`]).

use crate::graph::{Graph, Kind, NodeId};

/// A rectangle of cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }

    pub fn contains_rect(&self, other: &Rect) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    /// This rectangle seen at `1 / divisor` scale: the cells it touches.
    pub fn scaled(&self, divisor: i32) -> Rect {
        let x = self.x.div_euclid(divisor);
        let y = self.y.div_euclid(divisor);
        let right = (self.right() + divisor - 1).div_euclid(divisor);
        let bottom = (self.bottom() + divisor - 1).div_euclid(divisor);
        Rect::new(x, y, (right - x).max(1), (bottom - y).max(1))
    }
}

/// Cells of a file's box per line of code (its area).
pub const CELLS_PER_LINE: f64 = 4.0;
/// Each size step is this much bigger than the last.
const SIZE_STEP: f64 = 1.25;
/// Width over height of packed regions: cells are about twice as tall as wide, so this looks
/// a little wider than square.
const ASPECT: f64 = 2.6;
const MIN_FILE_W: i32 = 12;
const MIN_FILE_H: i32 = 3;
const MEMBER_MIN_W: i32 = 8;
const MEMBER_MAX_W: i32 = 26;

/// Where everything is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    rects: Vec<Option<Rect>>,
    /// Members of a file that didn't fit in its box, by file.
    pub overflow: Vec<(NodeId, u32)>,
}

impl Layout {
    /// The node's box in the world, `None` if it has none (a member that didn't fit).
    pub fn rect(&self, id: NodeId) -> Option<Rect> {
        self.rects.get(id.index()).copied().flatten()
    }

    /// The whole world.
    pub fn world(&self) -> Rect {
        self.rect(Graph::ROOT).unwrap_or_default()
    }

    pub fn overflow_of(&self, file: NodeId) -> u32 {
        self.overflow
            .iter()
            .find(|(id, _)| *id == file)
            .map_or(0, |(_, count)| *count)
    }
}

/// Lays the graph out.
pub fn layout(graph: &Graph) -> Layout {
    let mut sizes = vec![(0, 0); graph.len()];
    let mut offsets = vec![(0, 0); graph.len()];
    measure(graph, Graph::ROOT, &mut sizes, &mut offsets);
    let mut layout = Layout {
        rects: vec![None; graph.len()],
        overflow: Vec::new(),
    };
    place(graph, Graph::ROOT, (0, 0), &sizes, &offsets, &mut layout);
    layout
}

/// The size of a file's box: its lines (quantized) as an area, wide enough for its name.
pub fn file_size(name: &str, lines: u32) -> (i32, i32) {
    let area = (lines.max(1) as f64 * CELLS_PER_LINE).max((MIN_FILE_W * MIN_FILE_H) as f64);
    let step = area.log(SIZE_STEP).ceil();
    let area = SIZE_STEP.powf(step);
    let label = name.chars().count() as i32 + 4;
    let w = ((area * ASPECT).sqrt().round() as i32)
        .max(MIN_FILE_W)
        .max(label.min(40));
    let h = ((area / w as f64).ceil() as i32).max(MIN_FILE_H);
    (w, h)
}

/// The children of a folder in map order: subfolders, then files, then dependencies, each by
/// name.
fn map_order(graph: &Graph, id: NodeId) -> Vec<NodeId> {
    let mut children: Vec<NodeId> = graph
        .node(id)
        .children
        .iter()
        .copied()
        .filter(|&child| !graph.node(child).kind.is_inside_file())
        .collect();
    let rank = |kind: Kind| match kind {
        Kind::Folder => 0,
        Kind::File => 1,
        _ => 2,
    };
    children.sort_by(|&a, &b| {
        let (a, b) = (graph.node(a), graph.node(b));
        rank(a.kind)
            .cmp(&rank(b.kind))
            .then_with(|| a.name.cmp(&b.name))
    });
    children
}

/// Packs boxes of `sizes`, in order, into shelves about `target` wide; their offsets and the
/// size of the whole.
fn shelves(sizes: &[(i32, i32)], target: i32, gutter: (i32, i32)) -> (Vec<(i32, i32)>, (i32, i32)) {
    let (mut x, mut y, mut row_h, mut width) = (0, 0, 0, 0);
    let mut offsets = Vec::with_capacity(sizes.len());
    for &(w, h) in sizes {
        if x > 0 && x + w > target {
            x = 0;
            y += row_h + gutter.1;
            row_h = 0;
        }
        offsets.push((x, y));
        width = width.max(x + w);
        x += w + gutter.0;
        row_h = row_h.max(h);
    }
    (offsets, (width, y + row_h))
}

/// The width shelves aim at for boxes of `sizes`: of the widths that end a row after one of
/// the boxes, the one whose packing is closest to [`ASPECT`] without wasting room. Never
/// narrower than the widest box.
fn target_width(sizes: &[(i32, i32)], gutter: (i32, i32)) -> i32 {
    let widest = sizes.iter().map(|&(w, _)| w).max().unwrap_or(0);
    let area: f64 = sizes
        .iter()
        .map(|&(w, h)| ((w + gutter.0) * (h + gutter.1)) as f64)
        .sum();
    let ideal = ((area * ASPECT).sqrt().round() as i32).max(widest);
    // the candidates: the ideal width, and every width a first row could end at
    let mut candidates = vec![ideal];
    let mut x = 0;
    for &(w, _) in sizes {
        x += w;
        if x >= widest {
            candidates.push(x);
        }
        x += gutter.0;
    }
    candidates.sort_unstable();
    candidates.dedup();
    let cost = |target: i32| {
        let (_, (w, h)) = shelves(sizes, target, gutter);
        let (w, h) = (w.max(1) as f64, h.max(1) as f64);
        let aspect = (w / h / ASPECT).ln().abs();
        w * h * (1.0 + 2.0 * aspect)
    };
    candidates
        .into_iter()
        .map(|target| (cost(target), target))
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .map_or(ideal, |(_, target)| target)
}

/// Sizes of folders and files, bottom up, and their children's offsets in them.
fn measure(
    graph: &Graph,
    id: NodeId,
    sizes: &mut [(i32, i32)],
    offsets: &mut [(i32, i32)],
) -> (i32, i32) {
    let node = graph.node(id);
    let size = match node.kind {
        Kind::File => file_size(&node.name, node.lines),
        Kind::Dependency => (node.name.chars().count() as i32 + 4, 3),
        Kind::Type | Kind::Member => (0, 0),
        Kind::Repo | Kind::Folder => {
            let children = map_order(graph, id);
            let child_sizes: Vec<(i32, i32)> = children
                .iter()
                .map(|&child| measure(graph, child, sizes, offsets))
                .collect();
            let has_folders = children
                .iter()
                .any(|&child| graph.node(child).kind == Kind::Folder);
            // wide enough that boxes stay apart, with room for edges, at 1/4
            let gutter = if has_folders { (10, 5) } else { (8, 4) };
            let (child_offsets, (w, h)) =
                shelves(&child_sizes, target_width(&child_sizes, gutter), gutter);
            for (&child, offset) in children.iter().zip(child_offsets) {
                offsets[child.index()] = offset;
            }
            // a border and a cell of padding all round; the name on the top border
            let label = node.name.chars().count() as i32 + 4;
            ((w + 4).max(label), h + 4)
        }
    };
    sizes[id.index()] = size;
    size
}

fn place(
    graph: &Graph,
    id: NodeId,
    at: (i32, i32),
    sizes: &[(i32, i32)],
    offsets: &[(i32, i32)],
    layout: &mut Layout,
) {
    let (w, h) = sizes[id.index()];
    let rect = Rect::new(at.0, at.1, w, h);
    layout.rects[id.index()] = Some(rect);
    let node = graph.node(id);
    match node.kind {
        Kind::Repo | Kind::Folder => {
            for child in map_order(graph, id) {
                let (dx, dy) = offsets[child.index()];
                place(
                    graph,
                    child,
                    (at.0 + 2 + dx, at.1 + 2 + dy),
                    sizes,
                    offsets,
                    layout,
                );
            }
        }
        Kind::File => place_symbols(graph, id, rect, layout),
        _ => {}
    }
}

/// A symbol nested in a type's box: its offset in the box and its size.
type Nested = (NodeId, (i32, i32), (i32, i32));

/// The natural size of a type or member's box, its members' offsets in it (for a type), within
/// `max_w` cells.
fn measure_symbol(graph: &Graph, id: NodeId, max_w: i32, out: &mut Vec<Nested>) -> (i32, i32) {
    let node = graph.node(id);
    let label = node.name.chars().count() as i32 + 2 + node.incomplete as i32;
    let tall = 3 + (node.lines > 40) as i32 + (node.lines > 160) as i32;
    if node.children.is_empty() || max_w < MEMBER_MIN_W + 4 {
        return (label.clamp(MEMBER_MIN_W, MEMBER_MAX_W).min(max_w), tall);
    }
    let mut child_sizes = Vec::new();
    for &child in &node.children {
        let index = out.len();
        out.push((child, (0, 0), (0, 0)));
        let size = measure_symbol(graph, child, max_w - 4, out);
        out[index].2 = size;
        child_sizes.push((index, size));
    }
    let sizes: Vec<(i32, i32)> = child_sizes.iter().map(|&(_, size)| size).collect();
    let gutter = (2, 1);
    let target = target_width(&sizes, gutter).min(max_w - 4);
    let (child_offsets, (w, h)) = shelves(&sizes, target, gutter);
    for (&(index, _), offset) in child_sizes.iter().zip(child_offsets) {
        out[index].1 = offset;
    }
    ((w + 4).max(label.min(max_w)).min(max_w), h + 4)
}

/// Places the types and members of `file` inside its box, in the file's order; what doesn't
/// fit gets no box and is counted.
fn place_symbols(graph: &Graph, file: NodeId, rect: Rect, layout: &mut Layout) {
    let top = &graph.node(file).children;
    if top.is_empty() {
        return;
    }
    let inner = Rect::new(rect.x + 2, rect.y + 2, rect.w - 4, rect.h - 3);
    if inner.w < MEMBER_MIN_W || inner.h < 3 {
        layout.overflow.push((file, count_symbols(graph, file)));
        return;
    }
    // natural sizes, each item with its nested members (offsets relative to the item)
    let mut items = Vec::new();
    for &id in top {
        let mut nested = Vec::new();
        let size = measure_symbol(graph, id, inner.w, &mut nested);
        items.push((id, size, nested));
    }
    let sizes: Vec<(i32, i32)> = items.iter().map(|(_, size, _)| *size).collect();
    let (offsets, _) = shelves(&sizes, inner.w, (3, 1));
    let mut hidden = 0;
    for ((id, (w, h), nested), (dx, dy)) in items.into_iter().zip(offsets) {
        let item = Rect::new(inner.x + dx, inner.y + dy, w, h);
        if !inner.contains_rect(&item) {
            hidden += 1 + count_symbols(graph, id);
            continue;
        }
        layout.rects[id.index()] = Some(item);
        place_nested(graph, id, item, &nested, layout);
    }
    if hidden > 0 {
        layout.overflow.push((file, hidden));
    }
}

/// Places the members of a type, from the offsets [`measure_symbol`] found.
fn place_nested(graph: &Graph, parent: NodeId, rect: Rect, nested: &[Nested], layout: &mut Layout) {
    for &(id, (dx, dy), (w, h)) in nested {
        if graph.node(id).parent != Some(parent) {
            continue;
        }
        let child = Rect::new(rect.x + 2 + dx, rect.y + 2 + dy, w, h);
        if rect.contains_rect(&child) {
            layout.rects[id.index()] = Some(child);
            place_nested(graph, id, child, nested, layout);
        }
    }
}

fn count_symbols(graph: &Graph, id: NodeId) -> u32 {
    graph
        .node(id)
        .children
        .iter()
        .map(|&child| 1 + count_symbols(graph, child))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::EdgeKind;

    fn sample() -> Graph {
        let mut graph = Graph::new("demo");
        for (path, lines) in [
            ("src/main.rs", 120),
            ("src/lib.rs", 800),
            ("src/ui/view.rs", 300),
            ("src/ui/menu.rs", 90),
            ("docs/guide.md", 0),
            ("build.rs", 30),
        ] {
            graph.file(path, lines);
        }
        graph
    }

    #[test]
    fn children_are_inside_their_parents_and_apart() {
        let graph = sample();
        let layout = layout(&graph);
        for (id, node) in graph.nodes() {
            let rect = layout.rect(id).unwrap();
            if let Some(parent) = node.parent {
                assert!(
                    layout.rect(parent).unwrap().contains_rect(&rect),
                    "{}",
                    graph.path(id)
                );
            }
            for &sibling in &node.children {
                for &other in &node.children {
                    if sibling < other {
                        let (a, b) = (layout.rect(sibling).unwrap(), layout.rect(other).unwrap());
                        assert!(
                            !a.intersects(&b),
                            "{} {}",
                            graph.path(sibling),
                            graph.path(other)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_same_graph_gives_the_same_layout_whatever_the_order() {
        let a = sample();
        let mut b = Graph::new("demo");
        for (path, lines) in [
            ("build.rs", 30),
            ("docs/guide.md", 0),
            ("src/ui/menu.rs", 90),
            ("src/ui/view.rs", 300),
            ("src/lib.rs", 800),
            ("src/main.rs", 120),
        ] {
            b.file(path, lines);
        }
        let (la, lb) = (layout(&a), layout(&b));
        for (id, _) in a.nodes() {
            let other = b.find(&a.path(id)).unwrap();
            assert_eq!(la.rect(id), lb.rect(other), "{}", a.path(id));
        }
    }

    #[test]
    fn symbols_and_edges_never_move_files() {
        let plain = sample();
        let mut rich = sample();
        let lib = rich.find("src/lib.rs").unwrap();
        let main = rich.find("src/main.rs").unwrap();
        let ty = rich.symbol(lib, Kind::Type, "Parser", 300);
        for name in ["new", "parse", "next_token", "peek"] {
            rich.symbol(ty, Kind::Member, name, 40);
        }
        let run = rich.symbol(main, Kind::Member, "run", 30);
        rich.edge(run, ty, EdgeKind::Calls, 3, false);
        rich.edge(main, lib, EdgeKind::Imports, 1, false);
        let (a, b) = (layout(&plain), layout(&rich));
        for (id, node) in plain.nodes() {
            assert_eq!(
                a.rect(id),
                b.rect(id),
                "{} ({:?})",
                plain.path(id),
                node.kind
            );
        }
        // and the members are inside their file, the type's inside the type
        let file = b.rect(lib).unwrap();
        let parser = b.rect(ty).unwrap();
        assert!(file.contains_rect(&parser));
        for &member in &rich.node(ty).children {
            assert!(parser.contains_rect(&b.rect(member).unwrap()));
        }
    }

    #[test]
    fn a_few_more_lines_dont_resize_a_file() {
        // most files keep their box when they grow by 1 %
        let same = (100..5000)
            .filter(|&lines| file_size("lib.rs", lines) == file_size("lib.rs", lines + lines / 100))
            .count();
        assert!(same * 100 / 4900 >= 90, "{same}");
        let (w, h) = file_size("lib.rs", 800);
        let (w2, h2) = file_size("lib.rs", 1600);
        assert!(w2 * h2 > w * h);
    }

    #[test]
    fn what_doesnt_fit_is_counted() {
        let mut graph = Graph::new("demo");
        let tiny = graph.file("tiny.rs", 1);
        for index in 0..30 {
            graph.symbol(tiny, Kind::Member, &format!("function_{index}"), 2);
        }
        let layout = layout(&graph);
        assert!(layout.overflow_of(tiny) > 0);
    }
}
