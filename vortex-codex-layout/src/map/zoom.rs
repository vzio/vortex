//! Zoom is a camera over the fixed world, never a new layout: a center and a scale. The view of
//! a node (its *system*: it and everything around it) fits its disk on the screen, never closer
//! than the closest zoom, where cards have the room the layout made for them. Zooming in or out
//! scales around the same center; what is drawn at a scale is decided by the forms
//! ([`crate::map::cards`]), by weight and room.
//!
//! [`Weights`] say how much each node matters around a focus: its size, and its distance from the
//! focus in the tree.

use std::sync::Arc;

use crate::graph::{Ancestry, Graph, NodeId};
use crate::map::layout::{Layout, Point, COLUMNS_PER_UNIT};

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
#[derive(Debug, Clone)]
pub struct Weights {
    /// What doesn't depend on the focus.
    shared: Arc<Shared>,
    focus: NodeId,
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            shared: Arc::default(),
            focus: Graph::ROOT,
        }
    }
}

#[derive(Debug, Default)]
struct Shared {
    /// The size of the node with all under it.
    size: Vec<u64>,
    tree: Ancestry,
}

impl Weights {
    /// The weights around the root: by the size of each node, given by its index, a folder's being
    /// all that is in it (absent or not).
    pub fn by_size(graph: &Graph, sizes: &[u64]) -> Self {
        let tree = Ancestry::new(graph);
        let mut size: Vec<u64> = (0..tree.len())
            .map(|at| sizes.get(at).copied().unwrap_or(0))
            .collect();
        // children come after their parent
        for at in (1..size.len()).rev() {
            if let Some(parent) = tree.parent(NodeId(at as u32)) {
                size[parent.index()] += size[at];
            }
        }
        Self {
            shared: Arc::new(Shared { size, tree }),
            focus: Graph::ROOT,
        }
    }

    /// The same weights around another focus.
    pub fn refocused(&self, focus: NodeId) -> Self {
        Self {
            shared: self.shared.clone(),
            focus,
        }
    }

    /// Its distance from the focus in the tree: up to the nearest common ancestor, then down.
    pub fn distance(&self, id: NodeId) -> u16 {
        let len = self.shared.tree.len();
        if id.index() >= len || self.focus.index() >= len {
            return 0;
        }
        let mut steps = 0u16;
        let tree = &self.shared.tree;
        tree.up_to_common(id, self.focus, |_, _| steps = steps.saturating_add(1));
        steps
    }

    /// One number to sort by: size, and nearness. Never a name.
    pub fn score(&self, id: NodeId) -> f64 {
        let size = self.shared.size.get(id.index()).copied().unwrap_or(0);
        (1.0 + size as f64).log2() * 0.75 - 2.0 * self.distance(id).min(50) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::layout::layout;

    #[test]
    fn weights_count_size_and_distance() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 0);
        let b = graph.file("src/b.rs", 0);
        let c = graph.file("lib/c.rs", 0);
        let mut sizes = vec![0; graph.len()];
        for (file, size) in [(a, 10), (b, 10), (c, 30)] {
            sizes[file.index()] = size;
        }
        let weights = Weights::by_size(&graph, &sizes).refocused(a);
        assert_eq!(weights.distance(a), 0);
        assert_eq!(weights.distance(b), 2);
        assert_eq!(weights.distance(c), 4);
        assert_eq!(weights.shared.size[Graph::ROOT.index()], 50);
        assert!(weights.score(b) > weights.score(c));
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
