//! Zoom is a camera over the fixed world, never a new layout: a center and a scale. The view of
//! a node (its *system*: it and everything around it) fits its disk on the screen, never closer
//! than the closest zoom, where cards have the room the layout made for them. Zooming in or out
//! scales around the same center; what is drawn at a scale is decided by the forms
//! ([`crate::cards`]), by weight and room.
//!
//! The focused view looks through a [`Lens`]: the focus, its children, its parent and its
//! siblings only, fitted on the screen. The focus's disk is drawn at one scale and the rest
//! around it at a farther one, in the same directions from the focus as in the world, so the
//! picture keeps its shape from one focus to the next.
//!
//! [`Weights`] say how much each node matters around a focus: its links to the focus, its links
//! in and out, its size, and its distance from the focus in the tree.

use crate::graph::{EdgeKind, Graph, NodeId};
use crate::layout::Layout as World;
use crate::layout::{Layout, Point, COLUMNS_PER_UNIT};

/// Where the view looks: the world point at the canvas's center, and how many world units a
/// unit of the screen (3 columns, 1 row) shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub center: Point,
    /// 1 at the closest zoom, more further out.
    pub scale: f64,
}

/// The closest zoom: cards have the room the layout made for them.
pub const CLOSEST: f64 = 1.0;

/// How much `+` and `-` zoom.
pub const STEP: f64 = 2.0;

impl Camera {
    /// The view of `id`'s system: centered on it, its disk fitting a canvas of `width` by
    /// `height`, never closer than [`CLOSEST`]. A node without a place yet gets the
    /// repository's view.
    pub fn fit(layout: &Layout, id: NodeId, width: usize, height: usize) -> Self {
        let id = if layout.contains(id) { id } else { Graph::ROOT };
        Self {
            center: layout.point(id).unwrap_or_default(),
            scale: fit_scale(layout.fit_radius(id), width, height),
        }
    }

    /// The canvas position (column, row; fractional) of a world point.
    pub fn to_canvas(&self, point: Point, width: usize, height: usize) -> (f64, f64) {
        (
            (point.x - self.center.x) * COLUMNS_PER_UNIT / self.scale + width as f64 / 2.0,
            (point.y - self.center.y) / self.scale + height as f64 / 2.0,
        )
    }

    /// The cell of a world point.
    pub fn cell(&self, point: Point, width: usize, height: usize) -> (i32, i32) {
        let (x, y) = self.to_canvas(point, width, height);
        (x.floor() as i32, y.floor() as i32)
    }

    /// The world point at the center of a cell.
    pub fn to_world(&self, column: i32, row: i32, width: usize, height: usize) -> Point {
        Point::new(
            self.center.x
                + (column as f64 + 0.5 - width as f64 / 2.0) * self.scale / COLUMNS_PER_UNIT,
            self.center.y + (row as f64 + 0.5 - height as f64 / 2.0) * self.scale,
        )
    }

    /// The camera moved by `columns` and `rows`.
    pub fn panned(&self, columns: i32, rows: i32) -> Self {
        Self {
            center: Point::new(
                self.center.x + columns as f64 * self.scale / COLUMNS_PER_UNIT,
                self.center.y + rows as f64 * self.scale,
            ),
            scale: self.scale,
        }
    }

    /// The camera zoomed in (`factor` < 1) or out around the same center, between the closest
    /// zoom and `farthest`.
    pub fn zoomed(&self, factor: f64, farthest: f64) -> Self {
        Self {
            center: self.center,
            scale: (self.scale * factor).clamp(CLOSEST, farthest.max(CLOSEST)),
        }
    }

    /// A length of the world in columns.
    pub fn columns(&self, length: f64) -> f64 {
        length * COLUMNS_PER_UNIT / self.scale
    }
}

/// The scale at which a disk of `radius` fits a canvas of `width` by `height`.
pub fn fit_scale(radius: f64, width: usize, height: usize) -> f64 {
    let half_w = (width as f64 / 2.0 - 1.0).max(1.0);
    let half_h = (height as f64 / 2.0 - 0.5).max(1.0);
    (radius * COLUMNS_PER_UNIT / half_w)
        .max(radius / half_h)
        .max(CLOSEST)
}

/// The nodes of the focused view of `focus`: it, its children, its parent and its siblings
/// (those with a place), the focus first. Packages outside the repository (the repository's
/// dependencies) are shown only around one of them: elsewhere the edges to them end at stubs.
pub fn shown(graph: &Graph, layout: &World, focus: NodeId) -> Vec<NodeId> {
    let mut out = vec![focus];
    let node = graph.node(focus);
    out.extend(node.children.iter().copied());
    if let Some(parent) = node.parent {
        out.push(parent);
        out.extend(
            graph
                .node(parent)
                .children
                .iter()
                .copied()
                .filter(|&sibling| sibling != focus),
        );
    }
    let around_package = graph.node(focus).kind == crate::graph::Kind::Dependency;
    out.retain(|&id| {
        layout.contains(id)
            && (around_package || graph.node(id).kind != crate::graph::Kind::Dependency)
    });
    out
}

/// Columns kept free at each side of the canvas for the cards around the points fitted, and
/// rows at the top and bottom.
const MARGIN: (f64, f64) = (9.0, 2.0);
/// How much of the screen's half the focus's disk takes by default when there is something
/// around it.
const INNER_SHARE: f64 = 0.55;

/// The focused view's projection: the focus's card at the center of a hole that keeps room
/// for it, its disk (its children) around the hole at the inner scale, and everything farther
/// (its parent and its siblings) at the outer scale, each point in the same direction from the
/// focus as in the world. Distances along a direction keep their order, so a node's place
/// among its neighbours is the world's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lens {
    /// The focus's point.
    pub center: Point,
    /// The hole's half width and half height, in rows (a column is a third of a row).
    pub hole: (f64, f64),
    /// The radius of the focus's disk in the world: its farthest child.
    pub inner: f64,
    /// World units per row inside the disk (as a camera's scale).
    pub inner_scale: f64,
    /// World units per row beyond it, never less than `inner_scale`.
    pub outer_scale: f64,
    /// The canvas position of the focus.
    pub shift: (f64, f64),
}

impl Lens {
    /// The lens of a focused view on a canvas of `width` by `height`. `points` are the shown
    /// nodes' points but the focus's, `hole` the focus card's half width (columns) and half
    /// height (rows). `zoom` sets the inner scale (from `+` and `-`); it is kept between the
    /// closest that still fits the disk and the farthest that fits everything at one scale.
    pub fn fit(
        center: Point,
        points: &[(Point, bool)],
        hole: (f64, f64),
        width: usize,
        height: usize,
        zoom: Option<f64>,
    ) -> Self {
        // the room for points, in rows from the canvas's center
        let half_w = ((width as f64 / 2.0 - MARGIN.0) / COLUMNS_PER_UNIT).max(1.0);
        let half_h = (height as f64 / 2.0 - MARGIN.1).max(1.0);
        let hole = (hole.0 / COLUMNS_PER_UNIT, hole.1);
        let inner = points
            .iter()
            .filter(|(_, child)| *child)
            .map(|(point, _)| point.distance(center))
            .fold(0.0, f64::max);
        let context = points.iter().any(|(_, child)| !*child);
        let mut lens = Self {
            center,
            hole,
            inner,
            inner_scale: CLOSEST,
            outer_scale: CLOSEST,
            shift: (width as f64 / 2.0, height as f64 / 2.0),
        };
        let fits = |lens: &Lens, children_only: bool| {
            let (mut min_x, mut min_y) = (-hole.0, -hole.1);
            let (mut max_x, mut max_y) = (hole.0, hole.1);
            for &(point, child) in points {
                if children_only && !child {
                    continue;
                }
                let (x, y) = lens.offset(point);
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
            max_x - min_x <= 2.0 * half_w && max_y - min_y <= 2.0 * half_h
        };
        // the smallest scale in [low, high) at which `set` makes the lens fit
        let smallest = |lens: &mut Lens, low: f64, set: &dyn Fn(&mut Lens, f64), only: bool| {
            set(lens, low);
            if fits(lens, only) {
                return low;
            }
            let mut high = low * 2.0;
            for _ in 0..64 {
                set(lens, high);
                if fits(lens, only) {
                    break;
                }
                high *= 2.0;
            }
            let mut low = low;
            for _ in 0..40 {
                let middle = (low + high) / 2.0;
                set(lens, middle);
                if fits(lens, only) {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            set(lens, high);
            high
        };
        let both = |lens: &mut Lens, scale: f64| {
            lens.inner_scale = scale;
            lens.outer_scale = scale;
        };
        // the closest scale at which the disk fits, and at which everything fits at one scale
        let nearest = smallest(&mut lens, CLOSEST, &both, true);
        let linear = smallest(&mut lens, nearest, &both, false);
        let share = if context { INNER_SHARE } else { 1.0 };
        let room = (half_w.min(half_h) * share - hole.0.min(hole.1)).max(2.0);
        let default = (inner / room).max(nearest);
        let inner_scale = zoom.unwrap_or(default).clamp(nearest, linear.max(nearest));
        lens.inner_scale = inner_scale;
        let outer = |lens: &mut Lens, scale: f64| lens.outer_scale = scale;
        smallest(&mut lens, inner_scale, &outer, false);
        // the drawing centered: the box around everything in the middle of the canvas
        let (mut min_x, mut min_y) = (-hole.0, -hole.1);
        let (mut max_x, mut max_y) = (hole.0, hole.1);
        for &(point, _) in points {
            let (x, y) = lens.offset(point);
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        lens.shift = (
            width as f64 / 2.0 - (min_x + max_x) / 2.0 * COLUMNS_PER_UNIT,
            height as f64 / 2.0 - (min_y + max_y) / 2.0,
        );
        lens
    }

    /// A point's offset from the focus on screen, in rows (x too).
    fn offset(&self, point: Point) -> (f64, f64) {
        let (dx, dy) = (point.x - self.center.x, point.y - self.center.y);
        let distance = (dx * dx + dy * dy).sqrt();
        if distance == 0.0 {
            return (0.0, 0.0);
        }
        let (ux, uy) = (dx / distance, dy / distance);
        // where the hole's edge is in this direction
        let edge_x = if ux != 0.0 {
            self.hole.0 / ux.abs()
        } else {
            f64::INFINITY
        };
        let edge_y = if uy != 0.0 {
            self.hole.1 / uy.abs()
        } else {
            f64::INFINITY
        };
        let along = if distance <= self.inner {
            distance / self.inner_scale
        } else {
            self.inner / self.inner_scale + (distance - self.inner) / self.outer_scale
        };
        let r = edge_x.min(edge_y) + along;
        (ux * r, uy * r)
    }

    /// The canvas position (column, row; fractional) of a world point.
    pub fn to_canvas(&self, point: Point) -> (f64, f64) {
        let (x, y) = self.offset(point);
        (self.shift.0 + x * COLUMNS_PER_UNIT, self.shift.1 + y)
    }
}

/// Each node's weight around a focus.
pub struct Weights {
    /// Links between the node (with all under it) and the focus (with all under it).
    strength: Vec<u32>,
    /// Links in and out of the node (with all under it), whatever the other end.
    degree: Vec<u32>,
    /// Its distance from the focus in the tree.
    distance: Vec<u16>,
    /// Lines of code of it and all under it.
    lines: Vec<u64>,
}

impl Weights {
    pub fn new(graph: &Graph, focus: NodeId, kinds: &[EdgeKind]) -> Self {
        let len = graph.len();
        let mut strength = vec![0u32; len];
        let mut degree = vec![0u32; len];
        // ancestors of each end up to (not including) the nearest common one
        for edge in graph.edges() {
            if !kinds.contains(&edge.kind) {
                continue;
            }
            for (end, other) in [(edge.from, edge.to), (edge.to, edge.from)] {
                for node in graph.ancestors(end) {
                    if graph.contains(node, other) {
                        break;
                    }
                    degree[node.index()] = degree[node.index()].saturating_add(edge.count);
                }
            }
            let (from_in, to_in) = (
                graph.contains(focus, edge.from),
                graph.contains(focus, edge.to),
            );
            let other = match (from_in, to_in) {
                (true, false) => edge.to,
                (false, true) => edge.from,
                _ => continue,
            };
            for node in graph.ancestors(other) {
                if graph.contains(node, focus) {
                    break;
                }
                strength[node.index()] = strength[node.index()].saturating_add(edge.count);
            }
        }
        // the tree distance: up from the focus, then down
        let mut distance = vec![u16::MAX; len];
        let mut previous = None;
        for (up, ancestor) in graph.ancestors(focus).enumerate() {
            spread(graph, ancestor, previous, up as u16, &mut distance);
            previous = Some(ancestor);
        }
        let mut lines = vec![0u64; len];
        for (id, _) in graph.nodes().collect::<Vec<_>>().into_iter().rev() {
            // children come after their parent in the graph's order
            let node = graph.node(id);
            let own = match node.kind {
                crate::graph::Kind::File | crate::graph::Kind::Dependency => node.lines as u64,
                _ => 0,
            };
            lines[id.index()] += own;
            if let Some(parent) = node.parent {
                if !node.kind.is_inside_file() {
                    lines[parent.index()] += lines[id.index()];
                }
            }
        }
        for (id, node) in graph.nodes() {
            if node.kind.is_inside_file() {
                lines[id.index()] = node.lines as u64;
            }
        }
        Self {
            strength,
            degree,
            distance,
            lines,
        }
    }

    pub fn strength(&self, id: NodeId) -> u32 {
        self.strength[id.index()]
    }

    pub fn degree(&self, id: NodeId) -> u32 {
        self.degree[id.index()]
    }

    pub fn distance(&self, id: NodeId) -> u16 {
        self.distance[id.index()]
    }

    pub fn lines(&self, id: NodeId) -> u64 {
        self.lines[id.index()]
    }

    /// One number to sort by: links with the focus count most, then nearness, then links in
    /// and out (a hub), then size. Never a name.
    pub fn score(&self, id: NodeId) -> f64 {
        let strength = (1.0 + self.strength(id) as f64).log2() * 3.0;
        let degree = (1.0 + self.degree(id) as f64).log2() * 1.5;
        let size = (1.0 + self.lines(id) as f64).log2() * 0.75;
        strength + degree + size - 2.0 * self.distance(id).min(50) as f64
    }
}

/// Distances below `node` (at `at`), skipping the child the walk came up from.
fn spread(graph: &Graph, node: NodeId, skip: Option<NodeId>, at: u16, distance: &mut [u16]) {
    let mut stack = vec![(node, skip, at)];
    while let Some((node, skip, at)) = stack.pop() {
        distance[node.index()] = distance[node.index()].min(at);
        for &child in &graph.node(node).children {
            if Some(child) != skip {
                stack.push((child, None, at.saturating_add(1)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::layout;

    #[test]
    fn weights_count_links_and_distance() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 10);
        let b = graph.file("src/b.rs", 10);
        let c = graph.file("lib/c.rs", 30);
        graph.edge(a, b, EdgeKind::Imports, 2, false);
        graph.edge(c, a, EdgeKind::Imports, 5, false);
        let weights = Weights::new(&graph, a, &[EdgeKind::Imports]);
        assert_eq!(weights.strength(b), 2);
        assert_eq!(weights.strength(c), 5);
        assert_eq!(weights.strength(graph.find("lib").unwrap()), 5);
        assert_eq!(weights.strength(graph.find("src").unwrap()), 0);
        assert_eq!(weights.degree(a), 7);
        // the edge inside src doesn't leave it
        assert_eq!(weights.degree(graph.find("src").unwrap()), 5);
        assert_eq!(weights.distance(a), 0);
        assert_eq!(weights.distance(b), 2);
        assert_eq!(weights.distance(c), 4);
        assert_eq!(weights.lines(Graph::ROOT), 50);
    }

    #[test]
    fn a_fitted_system_is_on_screen_and_never_closer_than_the_closest_zoom() {
        let mut graph = Graph::new("demo");
        for index in 0..200 {
            graph.file(&format!("dir{}/file{index}.rs", index % 7), 400);
        }
        let world = layout(&graph);
        let camera = Camera::fit(&world, Graph::ROOT, 120, 40);
        let (x, y) = camera.to_canvas(
            Point::new(world.fit_radius(Graph::ROOT), world.fit_radius(Graph::ROOT)),
            120,
            40,
        );
        assert!(x <= 120.0 && y <= 40.0, "{x} {y}");
        let file = graph.find("dir0/file0.rs").unwrap();
        assert!(Camera::fit(&world, file, 400, 200).scale >= CLOSEST);
        let zoomed = camera.zoomed(1.0 / STEP, camera.scale);
        assert_eq!(zoomed.scale, (camera.scale / STEP).max(CLOSEST));
        assert_eq!(camera.zoomed(STEP, camera.scale).scale, camera.scale);
        // a cell and back
        let point = camera.to_world(10, 7, 120, 40);
        assert_eq!(camera.cell(point, 120, 40), (10, 7));
    }
}
