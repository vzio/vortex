//! Zoom is a camera over the fixed world, never a new layout: a center and a scale. The view of
//! a node (its *system*: it and everything around it) fits its disk on the screen, never closer
//! than the closest zoom, where cards have the room the layout made for them. Zooming in or out
//! scales around the same center; what is drawn at a scale is decided by the forms
//! ([`crate::cards`]), by weight and room.
//!
//! [`Weights`] say how much each node matters around a focus: its links to the focus, its links
//! in and out, its size, and its distance from the focus in the tree.

use std::sync::Arc;

use crate::graph::{EdgeKind, Graph, NodeId};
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

/// Each node's weight around a focus.
#[derive(Clone)]
pub struct Weights {
    /// What doesn't depend on the focus.
    shared: Arc<Shared>,
    /// Links between the node (with all under it) and the focus (with all under it); empty when
    /// links with the focus don't count ([`Weights::around`]).
    strength: Vec<u32>,
    focus: NodeId,
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            shared: Arc::default(),
            strength: Vec::new(),
            focus: Graph::ROOT,
        }
    }
}

impl std::fmt::Debug for Weights {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Weights")
            .field("nodes", &self.shared.parent.len())
            .field("focus", &self.focus)
            .finish()
    }
}

/// The weights that don't depend on the focus.
#[derive(Default)]
struct Shared {
    /// Links in and out of the node (with all under it), whatever the other end.
    degree: Vec<u32>,
    /// Lines of code of it and all under it.
    lines: Vec<u64>,
    /// Each node's parent and depth, for the walks up the tree.
    parent: Vec<Option<NodeId>>,
    depth: Vec<u16>,
    /// The kinds of links that weigh.
    kinds: Vec<EdgeKind>,
}

impl Weights {
    pub fn new(graph: &Graph, focus: NodeId, kinds: &[EdgeKind]) -> Self {
        Self::shared(graph, kinds).refocused(graph, focus)
    }

    /// The weights around the root, without links with a focus: the part a map computes once
    /// for all its foci ([`Weights::refocused`], [`Weights::around`]).
    pub fn shared(graph: &Graph, kinds: &[EdgeKind]) -> Self {
        let len = graph.len();
        let mut parent = vec![None; len];
        let mut depth = vec![0u16; len];
        // children come after their parent in the graph's order
        for (id, node) in graph.nodes() {
            parent[id.index()] = node.parent;
            if let Some(up) = node.parent {
                depth[id.index()] = depth[up.index()].saturating_add(1);
            }
        }
        // each end's ancestors up to (not including) the nearest common one
        let mut degree = vec![0u32; len];
        for edge in graph.edges() {
            if !kinds.contains(&edge.kind) {
                continue;
            }
            up_to_common(&parent, &depth, edge.from, edge.to, |_, node| {
                degree[node.index()] = degree[node.index()].saturating_add(edge.count);
            });
        }
        let mut lines = vec![0u64; len];
        for (id, _) in graph.nodes().collect::<Vec<_>>().into_iter().rev() {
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
            shared: Arc::new(Shared {
                degree,
                lines,
                parent,
                depth,
                kinds: kinds.to_vec(),
            }),
            strength: Vec::new(),
            focus: Graph::ROOT,
        }
    }

    /// The weights around the root of a graph without links or lines of code: by the size of each
    /// node, given by its index, a folder's being all that is in it (absent or not).
    pub fn by_size(graph: &Graph, sizes: &[u64]) -> Self {
        let len = graph.len();
        let mut shared = Shared {
            degree: vec![0; len],
            lines: (0..len)
                .map(|at| sizes.get(at).copied().unwrap_or(0))
                .collect(),
            parent: vec![None; len],
            depth: vec![0; len],
            kinds: Vec::new(),
        };
        for (id, node) in graph.nodes() {
            shared.parent[id.index()] = node.parent;
            if let Some(up) = node.parent {
                shared.depth[id.index()] = shared.depth[up.index()].saturating_add(1);
            }
        }
        // children come after their parent
        for at in (1..len).rev() {
            if let Some(parent) = shared.parent[at] {
                shared.lines[parent.index()] += shared.lines[at];
            }
        }
        Self {
            shared: Arc::new(shared),
            strength: Vec::new(),
            focus: Graph::ROOT,
        }
    }

    /// The same weights around another focus, links with it counted: one pass over the links,
    /// walking up the tree only from the ones that cross the focus.
    pub fn refocused(&self, graph: &Graph, focus: NodeId) -> Self {
        let shared = &self.shared;
        let (parent, depth) = (&shared.parent, &shared.depth);
        let mut strength = vec![0u32; parent.len()];
        for edge in graph.edges() {
            if !shared.kinds.contains(&edge.kind) {
                continue;
            }
            let other = match (self.inside(focus, edge.from), self.inside(focus, edge.to)) {
                (true, false) => edge.to,
                (false, true) => edge.from,
                _ => continue,
            };
            // the other end's ancestors up to the one that holds the focus
            up_to_common(parent, depth, other, focus, |first, node| {
                if first {
                    strength[node.index()] = strength[node.index()].saturating_add(edge.count);
                }
            });
        }
        Self {
            shared: self.shared.clone(),
            strength,
            focus,
        }
    }

    /// The same weights around another focus, without links with it (nothing to count: the
    /// minimap's tree).
    pub fn around(&self, focus: NodeId) -> Self {
        Self {
            shared: self.shared.clone(),
            strength: Vec::new(),
            focus,
        }
    }

    /// Walks up from `a` and from `b` to their nearest common ancestor (not included), calling
    /// `visit` with each node on the way and whether it is on `a`'s side.
    pub(crate) fn up_to_common(&self, a: NodeId, b: NodeId, visit: impl FnMut(bool, NodeId)) {
        up_to_common(&self.shared.parent, &self.shared.depth, a, b, visit);
    }

    /// Whether `id` is `ancestor` or under it.
    fn inside(&self, ancestor: NodeId, mut id: NodeId) -> bool {
        let Shared { parent, depth, .. } = &*self.shared;
        while depth[id.index()] > depth[ancestor.index()] {
            match parent[id.index()] {
                Some(up) => id = up,
                None => return false,
            }
        }
        id == ancestor
    }

    pub fn strength(&self, id: NodeId) -> u32 {
        self.strength.get(id.index()).copied().unwrap_or(0)
    }

    pub fn degree(&self, id: NodeId) -> u32 {
        self.shared.degree.get(id.index()).copied().unwrap_or(0)
    }

    /// Its distance from the focus in the tree: up to the nearest common ancestor, then down.
    pub fn distance(&self, id: NodeId) -> u16 {
        let len = self.shared.parent.len();
        if id.index() >= len || self.focus.index() >= len {
            return 0;
        }
        let mut steps = 0u16;
        up_to_common(
            &self.shared.parent,
            &self.shared.depth,
            id,
            self.focus,
            |_, _| steps = steps.saturating_add(1),
        );
        steps
    }

    pub fn lines(&self, id: NodeId) -> u64 {
        self.shared.lines.get(id.index()).copied().unwrap_or(0)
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

/// Walks up from `a` and from `b` to their nearest common ancestor (not included), calling
/// `visit` with each node on the way and whether it is on `a`'s side.
fn up_to_common(
    parent: &[Option<NodeId>],
    depth: &[u16],
    mut a: NodeId,
    mut b: NodeId,
    mut visit: impl FnMut(bool, NodeId),
) {
    while a != b {
        let (da, db) = (depth[a.index()], depth[b.index()]);
        if da >= db {
            visit(true, a);
            let Some(up) = parent[a.index()] else { return };
            a = up;
        }
        if db >= da && a != b {
            visit(false, b);
            let Some(up) = parent[b.index()] else { return };
            b = up;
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
