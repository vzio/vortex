//! The world: one fixed point per node, from the hierarchy alone.
//!
//! Every node (the repository, a folder, a file, a type, a function) is
//! a point of its own, never drawn inside another. Each node's children are placed around it on a
//! spiral, largest first, as close to it as they fit without overlapping, and each child's
//! children around that child, and so on: a folder's files cluster around it like a star system,
//! a file's functions around the file.
//!
//! - **From the hierarchy alone**: positions come from names, nesting and sizes (lines of code,
//!   rounded to steps of 1.25x), never from edges, which stream in. The same tree gives the same
//!   points every time, and nothing moves while edges arrive or between zoom levels (zoom only
//!   scales the world).
//! - **Room kept for symbols**: a file's disk is sized by its lines of code, before its symbols
//!   are known; when they arrive they are packed inside it (shrunk to fit if they need more), so
//!   loading symbols never moves a file, a folder or another file's symbols.
//! - **Sequential packing**: a child's place depends only on the children placed before it, so
//!   dependencies, packages outside the repository that imports reveal as they stream in, go
//!   last and never move what the scan placed.
//! - **Deterministic**: only `+ - * /` and `sqrt` on `f64` (no `sin`, `cos` or `ln`, whose
//!   last bits may differ between platforms): directions come from a table built by repeated
//!   rotation.
//!
//! - **Nodes that come late** ([`Layout::extend`]) take the gaps between the ones placed: the
//!   Archive starts to draw a history before all of its paths are known, and moves none.
//!
//! World units: one unit is [`COLUMNS_PER_UNIT`] columns wide and one row tall, about square on
//! screen for a terminal font, and about the shape of a card, so systems come out round on a
//! screen and wide screens hold wide systems.

use std::cmp::Reverse;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::LazyLock;

use crate::graph::{Graph, Kind, NodeId};

mod late;

/// Columns per world unit (a unit is one row tall).
pub const COLUMNS_PER_UNIT: f64 = 3.0;

/// The area (square units) a file keeps for its symbols per line of code: a function's card at
/// the closest zoom is about 30 columns by 3 rows, for about 20 lines.
const UNITS_PER_LINE: f64 = 6.0;
/// A file's disk grows in steps of this factor, so that an edit adding a few lines doesn't move
/// anything.
const SIZE_STEP: f64 = 1.25;
/// The room between two neighbours' disks.
const GAP: f64 = 0.6;
/// The directions of the spiral: half a degree apart.
const DIRECTIONS: usize = 720;

/// A point of the world.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Point) -> f64 {
        ((self.x - other.x) * (self.x - other.x) + (self.y - other.y) * (self.y - other.y)).sqrt()
    }
}

/// Every node's place in the world.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    points: Vec<Point>,
    /// The disk holding the node and everything under it.
    radius: Vec<f64>,
    /// The node's own room at its point: its card at the closest zoom.
    own: Vec<f64>,
    /// 1 + the index of the node's top folder (or top file) among the repository's children,
    /// in their order on the map; 0 for the repository and dependencies.
    group: Vec<u16>,
    /// The repository's disk without the dependencies (which stream in at its rim).
    world: f64,
}

impl Layout {
    /// Whether `id` has a place: a node that arrived after the layout was made has none until
    /// the next one (it is neither drawn nor a cursor target until then).
    pub fn contains(&self, id: NodeId) -> bool {
        self.radius
            .get(id.index())
            .is_some_and(|radius| !radius.is_nan())
    }

    /// The same places for another graph of `len` nodes: `was` says what each of them was in this
    /// one. A node that wasn't in it has no place.
    pub fn carried(&self, len: usize, was: impl Fn(NodeId) -> Option<NodeId>) -> Self {
        let mut carried = Self {
            points: vec![Point::default(); len],
            radius: vec![f64::NAN; len],
            own: vec![0.0; len],
            group: vec![0; len],
            world: self.world,
        };
        for at in 0..len {
            let was = was(NodeId(at as u32)).filter(|&was| self.contains(was));
            let Some(was) = was.map(NodeId::index) else {
                continue;
            };
            carried.points[at] = self.points[was];
            carried.radius[at] = self.radius[was];
            carried.own[at] = self.own[was];
            carried.group[at] = self.group[was];
        }
        carried
    }

    /// The first `len` nodes' places alone.
    fn truncate(&mut self, len: usize) {
        self.points.truncate(len);
        self.radius.truncate(len);
        self.own.truncate(len);
        self.group.truncate(len);
    }

    /// The node's point, if it has a place.
    pub fn point(&self, id: NodeId) -> Option<Point> {
        self.contains(id).then(|| self.points[id.index()])
    }

    /// The radius of the disk holding the node and everything under it, if it has a place.
    pub fn radius(&self, id: NodeId) -> Option<f64> {
        self.contains(id).then(|| self.radius[id.index()])
    }

    /// The node's own room, if it has a place.
    pub fn own(&self, id: NodeId) -> Option<f64> {
        self.contains(id).then(|| self.own[id.index()])
    }

    /// The node's group (0 for none, or no place).
    pub fn group(&self, id: NodeId) -> u16 {
        self.group.get(id.index()).copied().unwrap_or(0)
    }

    /// The groups (top folders), for tints: 1 to this number.
    pub fn groups(&self) -> u16 {
        self.group.iter().copied().max().unwrap_or(0)
    }

    /// The radius a view of `id` fits on screen: its disk; the repository's without the
    /// dependencies, so that the view doesn't zoom out as they stream in. The repository's for
    /// a node without a place yet.
    pub fn fit_radius(&self, id: NodeId) -> f64 {
        match self.radius(id) {
            Some(radius) if id != Graph::ROOT => radius,
            _ => self.world,
        }
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}

/// The unit directions of the spiral, `DIRECTIONS` of them counterclockwise from east, built by
/// repeated rotation (deterministic on every platform).
fn directions() -> &'static [(f64, f64)] {
    static TABLE: LazyLock<Vec<(f64, f64)>> = LazyLock::new(|| {
        // cos and sin of half a degree
        const COS: f64 = 0.999_961_923_064_171_3;
        const SIN: f64 = 0.008_726_535_498_373_935;
        let mut table = Vec::with_capacity(DIRECTIONS);
        let (mut x, mut y) = (1.0f64, 0.0f64);
        for index in 0..DIRECTIONS {
            // the quarter turns exactly
            match index {
                0 => (x, y) = (1.0, 0.0),
                180 => (x, y) = (0.0, 1.0),
                360 => (x, y) = (-1.0, 0.0),
                540 => (x, y) = (0.0, -1.0),
                _ => {}
            }
            table.push((x, y));
            (x, y) = (x * COS - y * SIN, x * SIN + y * COS);
        }
        table
    });
    &TABLE
}

/// The card a node gets at the closest zoom, in columns and rows: what its own room is made for.
fn nominal_card(graph: &Graph, id: NodeId) -> (f64, f64) {
    let node = graph.node(id);
    let label = node.name.chars().count() as f64;
    let detail = node
        .detail
        .as_ref()
        .map_or(0.0, |detail| detail.chars().count() as f64);
    match node.kind {
        Kind::Repo => ((label + 6.0).clamp(20.0, 36.0), 6.0),
        Kind::Folder => ((label + 8.0).clamp(14.0, 30.0), 5.0),
        Kind::File if node.lines > 0 => ((label + 8.0).clamp(14.0, 30.0), 5.0),
        Kind::File => ((label + 10.0).clamp(14.0, 30.0), 3.0),
        Kind::Type => ((label.max(detail) + 4.0).clamp(12.0, 34.0), 4.0),
        Kind::Member => ((label.max(detail) + 4.0).clamp(10.0, 34.0), 3.0),
        Kind::Dependency => ((label + 6.0).clamp(10.0, 24.0), 3.0),
    }
}

/// A node's own room: the half diagonal of its card, in units.
fn own_radius(graph: &Graph, id: NodeId) -> f64 {
    let (columns, rows) = nominal_card(graph, id);
    let (half_w, half_h) = (columns / 2.0 / COLUMNS_PER_UNIT, rows / 2.0);
    (half_w * half_w + half_h * half_h).sqrt() + GAP
}

/// The disk a file keeps (for itself and its symbols): room for its lines of code, rounded up
/// to a step of [`SIZE_STEP`].
fn file_radius(own: f64, lines: u32) -> f64 {
    if lines == 0 {
        return own;
    }
    let area = UNITS_PER_LINE * lines as f64;
    // the disk's area over pi, without pi's last digits mattering: 1/pi
    let needed = (own * own + area * std::f64::consts::FRAC_1_PI).sqrt();
    let mut step = 1.0;
    while step < needed {
        step *= SIZE_STEP;
    }
    step.max(own)
}

/// Says which layout `graph` gives: two graphs of the same shape give the same one. Links, commits
/// and the few lines that an edit adds don't change it.
pub fn shape(graph: &Graph) -> u64 {
    let mut hasher = DefaultHasher::new();
    for (id, node) in graph.nodes().take(placed(graph)) {
        (node.parent, node.kind, &node.name).hash(&mut hasher);
        let own = own_radius(graph, id);
        own.to_bits().hash(&mut hasher);
        if node.kind == Kind::File {
            file_radius(own, node.lines).to_bits().hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// Whether a layout has a place for `id`: what packages offer is listed, not drawn.
pub fn has_place(graph: &Graph, id: NodeId) -> bool {
    let node = graph.node(id);
    let parent = node.parent.filter(|_| node.offered.is_some());
    parent.is_none_or(|parent| graph.node(parent).children.contains(&id))
}

/// How many of the nodes have a place: what packages offer comes after all the others.
fn placed(graph: &Graph) -> usize {
    let mut nodes = graph.nodes();
    let first = nodes.find(|&(id, _)| !has_place(graph, id));
    first.map_or(graph.len(), |(id, _)| id.index())
}

/// Lays out the world of `graph`.
pub fn layout(graph: &Graph) -> Layout {
    layout_while(graph, &|| true).expect("it goes on to the end")
}

/// [`layout`], given up as soon as `goes_on` says no.
pub fn layout_while(graph: &Graph, goes_on: &dyn Fn() -> bool) -> Option<Layout> {
    let len = graph.len();
    let mut own = vec![0.0; len];
    let mut radius = vec![0.0; len];
    // each node's children's offsets from it, unrotated, in the order they were placed
    let mut offsets: Vec<Vec<(NodeId, f64, f64)>> = vec![Vec::new(); len];
    let mut order = Vec::with_capacity(len);
    post_order(graph, Graph::ROOT, &mut order);
    let mut world = 0.0;
    for &id in &order {
        if !goes_on() {
            return None;
        }
        let node = graph.node(id);
        own[id.index()] = own_radius(graph, id);
        let children = map_order(graph, id, &radius);
        let sizes: Vec<f64> = children
            .iter()
            .map(|&child| radius[child.index()])
            .collect();
        let (placed, packed) = pack(own[id.index()], &sizes);
        let mut offset: Vec<(NodeId, f64, f64)> = children
            .iter()
            .zip(&placed)
            .map(|(&child, &(x, y))| (child, x, y))
            .collect();
        radius[id.index()] = match node.kind {
            Kind::File => {
                let keep = file_radius(own[id.index()], node.lines);
                if packed > keep {
                    // more symbols than the lines of code made room for: they shrink to fit,
                    // the file keeps its place
                    shrink(graph, keep / packed, &mut offset, &mut offsets, &mut radius);
                }
                keep
            }
            _ => packed,
        };
        if id == Graph::ROOT {
            world = offset
                .iter()
                .filter(|(child, _, _)| graph.node(*child).kind != Kind::Dependency)
                .map(|&(child, x, y)| (x * x + y * y).sqrt() + radius[child.index()])
                .fold(own[id.index()], f64::max);
        }
        offsets[id.index()] = offset;
    }

    // absolute points, each system turned to face away from its parent
    let mut points = vec![Point::default(); len];
    let mut group = vec![0u16; len];
    let mut stack = vec![(Graph::ROOT, (1.0, 0.0))];
    while let Some((id, (ux, uy))) = stack.pop() {
        let at = points[id.index()];
        for (index, &(child, x, y)) in offsets[id.index()].iter().enumerate() {
            let (dx, dy) = (x * ux - y * uy, x * uy + y * ux);
            let point = Point::new(at.x + dx, at.y + dy);
            points[child.index()] = point;
            group[child.index()] = if id == Graph::ROOT {
                if graph.node(child).kind == Kind::Dependency {
                    0
                } else {
                    (index + 1).min(u16::MAX as usize) as u16
                }
            } else {
                group[id.index()]
            };
            let length = (dx * dx + dy * dy).sqrt();
            let facing = if length > 0.0 {
                (dx / length, dy / length)
            } else {
                (ux, uy)
            };
            stack.push((child, facing));
        }
    }
    let mut layout = Layout {
        points,
        radius,
        own,
        group,
        world,
    };
    layout.truncate(placed(graph));
    Some(layout)
}

/// Every node under `id`, children before their parent.
fn post_order(graph: &Graph, id: NodeId, out: &mut Vec<NodeId>) {
    // iterative: deep trees don't grow the stack
    let mut stack = vec![(id, false)];
    while let Some((node, expanded)) = stack.pop() {
        if expanded {
            out.push(node);
            continue;
        }
        stack.push((node, true));
        for &child in graph.node(node).children.iter().rev() {
            stack.push((child, false));
        }
    }
}

/// The order a node's children take on its spiral: the largest first (so the heaviest hug
/// their parent and the packing stays round), the name breaking ties; types and members in
/// their file's order; dependencies last, by name, so that they never move the rest.
fn map_order(graph: &Graph, id: NodeId, radius: &[f64]) -> Vec<NodeId> {
    let children = &graph.node(id).children;
    let (mut dependencies, mut rest): (Vec<NodeId>, Vec<NodeId>) = children
        .iter()
        .copied()
        .partition(|&child| graph.node(child).kind == Kind::Dependency);
    let inside_file = graph.node(id).kind.is_inside_file() || graph.node(id).kind == Kind::File;
    if !inside_file {
        rest.sort_by(|&a, &b| {
            // radii are rounded steps: compare them as such
            let key = |id: NodeId| Reverse((radius[id.index()] * 1024.0) as i64);
            key(a)
                .cmp(&key(b))
                .then_with(|| graph.node(a).name.cmp(&graph.node(b).name))
                .then(a.cmp(&b))
        });
    }
    dependencies.sort_by(|&a, &b| graph.node(a).name.cmp(&graph.node(b).name));
    rest.extend(dependencies);
    rest
}

/// Shrinks the offsets of everything inside `file` by `factor`.
fn shrink(
    graph: &Graph,
    factor: f64,
    offset: &mut [(NodeId, f64, f64)],
    offsets: &mut [Vec<(NodeId, f64, f64)>],
    radius: &mut [f64],
) {
    for entry in offset.iter_mut() {
        entry.1 *= factor;
        entry.2 *= factor;
    }
    let mut inner = Vec::new();
    for &(child, _, _) in offset.iter() {
        post_order(graph, child, &mut inner);
    }
    for id in inner {
        radius[id.index()] *= factor;
        for entry in offsets[id.index()].iter_mut() {
            entry.1 *= factor;
            entry.2 *= factor;
        }
    }
}

/// Places disks of radii `sizes` around a center whose own room is `own`, each on a spiral
/// out from the center at the first point where it overlaps nothing placed before it. Gives
/// their offsets and the radius of the disk holding them all.
pub fn pack(own: f64, sizes: &[f64]) -> (Vec<(f64, f64)>, f64) {
    let table = directions();
    let mut placed: Vec<(f64, f64, f64)> = Vec::with_capacity(sizes.len());
    let mut grid = Grid::new(sizes);
    let mut out = Vec::with_capacity(sizes.len());
    let mut extent = own;
    // where the spiral search of the previous child ended: the next starts one turn before it
    // (sizes are non-increasing, so smaller gaps before that are rarely worth searching)
    let mut resume = 0usize;
    for &r in sizes {
        let start_radius = own + r + GAP;
        let pitch = r.max(1.0);
        let step = (r * 0.5).max(0.5);
        let mut index = resume.saturating_sub(DIRECTIONS);
        let found = loop {
            let turns = index as f64 / DIRECTIONS as f64;
            let rho = start_radius + pitch * turns;
            let (dx, dy) = table[index % DIRECTIONS];
            let (x, y) = (rho * dx, rho * dy);
            if !grid.overlaps(&placed, x, y, r + GAP) {
                break (x, y, index);
            }
            // about `step` along the spiral
            let advance = ((step / rho) * (DIRECTIONS as f64 / std::f64::consts::TAU)) as usize;
            index += advance.max(1);
        };
        let (x, y, index) = found;
        resume = index;
        grid.insert(placed.len(), x, y, r + GAP);
        placed.push((x, y, r));
        out.push((x, y));
        extent = extent.max((x * x + y * y).sqrt() + r);
    }
    (out, extent)
}

/// A spatial hash of placed disks, for [`pack`], in levels by size: a disk is filed under the
/// cells it covers in the level whose cells are at least its diameter (each level's cells four
/// times the last's). Sizes among one parent's children can differ a thousandfold (a huge
/// `vendor/` next to a few small files and a dependency): one cell size for all would file a
/// big disk in millions of cells, or check every small one at each step.
struct Grid {
    levels: Vec<Level>,
}

struct Level {
    /// The side of a cell, at least the diameter of every disk filed here.
    cell: f64,
    cells: HashMap<(i64, i64), Vec<usize>>,
    /// The disks filed here, for a query that would visit more cells than there are disks.
    members: Vec<usize>,
}

impl Level {
    fn key(&self, x: f64, y: f64) -> (i64, i64) {
        (
            (x / self.cell).floor() as i64,
            (y / self.cell).floor() as i64,
        )
    }
}

impl Grid {
    fn new(sizes: &[f64]) -> Self {
        // the finest cells fit the smallest disk; each level holds disks up to four times
        // bigger than the one before
        let smallest = sizes.iter().copied().fold(f64::INFINITY, f64::min);
        let largest = sizes.iter().copied().fold(0.0, f64::max);
        let mut cell = if smallest.is_finite() {
            (2.0 * (smallest + GAP)).max(1.0)
        } else {
            1.0
        };
        let mut levels = Vec::new();
        loop {
            levels.push(Level {
                cell,
                cells: HashMap::new(),
                members: Vec::new(),
            });
            if cell >= 2.0 * (largest + GAP) {
                break;
            }
            cell *= 4.0;
        }
        Self { levels }
    }

    /// Files disk `index`, whose reach from `(x, y)` is `r`.
    fn insert(&mut self, index: usize, x: f64, y: f64, r: f64) {
        let level = self
            .levels
            .iter()
            .position(|level| 2.0 * r <= level.cell)
            .unwrap_or(self.levels.len() - 1);
        let level = &mut self.levels[level];
        // under every cell the disk covers: at most four, its diameter being at most a cell
        let (x0, y0) = level.key(x - r, y - r);
        let (x1, y1) = level.key(x + r, y + r);
        for cx in x0..=x1 {
            for cy in y0..=y1 {
                level.cells.entry((cx, cy)).or_default().push(index);
            }
        }
        level.members.push(index);
    }

    fn overlaps(&self, placed: &[(f64, f64, f64)], x: f64, y: f64, r: f64) -> bool {
        let hits = |index: usize| {
            let (px, py, pr) = placed[index];
            let reach = pr + r;
            (px - x) * (px - x) + (py - y) * (py - y) < reach * reach
        };
        for level in &self.levels {
            if level.members.is_empty() {
                continue;
            }
            // a disk overlapping the query's is filed under a cell the query covers
            let (x0, y0) = level.key(x - r, y - r);
            let (x1, y1) = level.key(x + r, y + r);
            let visits = (x1 - x0 + 1).saturating_mul(y1 - y0 + 1);
            if visits as usize > level.members.len() {
                if level.members.iter().any(|&index| hits(index)) {
                    return true;
                }
                continue;
            }
            for cx in x0..=x1 {
                for cy in y0..=y1 {
                    let Some(indices) = level.cells.get(&(cx, cy)) else {
                        continue;
                    };
                    if indices.iter().any(|&index| hits(index)) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> Graph {
        let mut graph = Graph::new("demo");
        for (path, lines) in [
            ("src/main.rs", 120),
            ("src/lib.rs", 900),
            ("src/ui/view.rs", 400),
            ("src/ui/text.rs", 60),
            ("docs/guide.md", 0),
            ("Cargo.toml", 0),
        ] {
            graph.file(path, lines);
        }
        graph
    }

    #[test]
    fn directions_are_unit_vectors() {
        for &(x, y) in directions() {
            assert!((x * x + y * y - 1.0).abs() < 1e-9);
        }
        assert_eq!(directions()[180], (0.0, 1.0));
    }

    #[test]
    fn packed_disks_never_overlap() {
        let sizes = [9.0, 4.0, 4.0, 3.0, 2.0, 2.0, 1.0, 1.0, 1.0, 0.5];
        let (placed, extent) = pack(3.0, &sizes);
        for (a, &(ax, ay)) in placed.iter().enumerate() {
            let center = (ax * ax + ay * ay).sqrt();
            assert!(center >= 3.0 + sizes[a], "inside the center's room");
            assert!(center + sizes[a] <= extent + 1e-9);
            for (b, &(bx, by)) in placed.iter().enumerate().skip(a + 1) {
                let d = ((ax - bx).powi(2) + (ay - by).powi(2)).sqrt();
                assert!(d >= sizes[a] + sizes[b], "{a} and {b} overlap");
            }
        }
    }

    #[test]
    fn a_huge_disk_among_small_ones_is_filed_under_few_cells() {
        // a huge `vendor/` next to small files and a dependency: one cell size for all filed
        // the huge disk under millions of cells (20 s on the editor's thread)
        let mut sizes = vec![5000.0, 40.0];
        sizes.extend([1.0; 6]);
        let mut grid = Grid::new(&sizes);
        let (placed, _) = pack(2.0, &sizes);
        let mut disks = Vec::new();
        for (index, (&(x, y), &r)) in placed.iter().zip(&sizes).enumerate() {
            grid.insert(index, x, y, r + GAP);
            disks.push((x, y, r));
        }
        let filed: usize = grid
            .levels
            .iter()
            .flat_map(|level| level.cells.values())
            .map(Vec::len)
            .sum();
        assert!(filed <= 4 * sizes.len(), "{filed} cells");
        // and it still sees every overlap
        for &(x, y, r) in &disks {
            assert!(grid.overlaps(&disks, x, y, r));
        }
        assert!(!grid.overlaps(&disks, 1e6, 1e6, 1.0));
    }

    #[test]
    fn the_same_tree_gives_the_same_world() {
        let graph = demo();
        assert_eq!(layout(&graph), layout(&graph));
        // and so does the same tree built in another order
        let mut other = Graph::new("demo");
        for (path, lines) in [
            ("Cargo.toml", 0),
            ("src/ui/text.rs", 60),
            ("docs/guide.md", 0),
            ("src/lib.rs", 900),
            ("src/ui/view.rs", 400),
            ("src/main.rs", 120),
        ] {
            other.file(path, lines);
        }
        let (a, b) = (layout(&graph), layout(&other));
        for path in [
            "src/main.rs",
            "src/ui/view.rs",
            "docs/guide.md",
            "Cargo.toml",
        ] {
            let (ia, ib) = (graph.find(path).unwrap(), other.find(path).unwrap());
            assert_eq!(a.point(ia).unwrap(), b.point(ib).unwrap(), "{path}");
        }
    }

    #[test]
    fn children_sit_around_their_parent_within_its_disk() {
        let graph = demo();
        let world = layout(&graph);
        for (id, node) in graph.nodes() {
            let Some(parent) = node.parent else {
                continue;
            };
            let d = world
                .point(id)
                .unwrap()
                .distance(world.point(parent).unwrap());
            assert!(
                d >= world.own(parent).unwrap(),
                "{} is in its parent's room",
                node.name
            );
            assert!(
                d + world.radius(id).unwrap() <= world.radius(parent).unwrap() + 1e-6,
                "{} is out of its parent's disk",
                node.name
            );
        }
    }

    #[test]
    fn symbols_and_dependencies_move_nothing_else() {
        let mut graph = demo();
        let before = layout(&graph);
        let lib = graph.find("src/lib.rs").unwrap();
        let ty = graph.symbol(lib, Kind::Type, "Engine", 200);
        for index in 0..40 {
            graph.symbol(ty, Kind::Member, &format!("method{index}"), 5);
        }
        graph.dependency("serde");
        let after = layout(&graph);
        for (id, node) in graph.nodes() {
            if node.kind.is_inside_file() || node.kind == Kind::Dependency {
                continue;
            }
            assert_eq!(
                before.point(id).unwrap(),
                after.point(id).unwrap(),
                "{} moved",
                node.name
            );
        }
        assert_eq!(
            before.fit_radius(Graph::ROOT),
            after.fit_radius(Graph::ROOT)
        );
        // the symbols stay in their file's disk
        for (id, node) in graph.nodes() {
            if node.kind.is_inside_file() {
                let d = after.point(id).unwrap().distance(after.point(lib).unwrap());
                assert!(
                    d <= after.radius(lib).unwrap() + 1e-6,
                    "{} left its file",
                    node.name
                );
            }
        }
    }

    #[test]
    fn a_few_lines_more_move_nothing() {
        let graph = demo();
        let mut edited = demo();
        edited.file("src/lib.rs", 905);
        assert_eq!(layout(&graph), layout(&edited));
    }

    #[test]
    fn the_shape_changes_when_the_places_do() {
        let graph = demo();
        let mut other = demo();
        let (main, lib) = (
            other.find("src/main.rs").unwrap(),
            other.find("src/lib.rs").unwrap(),
        );
        other.edge(main, lib, crate::graph::EdgeKind::Imports, 3, false);
        other.set_recent(lib, 12);
        other.file("src/lib.rs", 905);
        assert_eq!(shape(&graph), shape(&other));
        assert_eq!(layout(&graph), layout(&other));
        let longer = {
            let mut graph = demo();
            graph.file("src/main.rs", 1200);
            graph
        };
        assert_ne!(shape(&graph), shape(&longer));
        assert_ne!(layout(&graph), layout(&longer));
        other.symbol(lib, Kind::Type, "Engine", 200);
        assert_ne!(shape(&graph), shape(&other));
    }

    #[test]
    fn a_layout_is_carried_to_a_graph_with_more_and_less_in_it() {
        let graph = demo();
        let world = layout(&graph);
        let mut next = Graph::new("demo");
        for path in ["new.rs", "src/ui/view.rs", "src/main.rs"] {
            next.file(path, 100);
        }
        let carried = world.carried(next.len(), |id| graph.find(&next.path(id)));
        for path in ["src/ui/view.rs", "src/main.rs", "src"] {
            let (was, now) = (graph.find(path).unwrap(), next.find(path).unwrap());
            assert_eq!(world.point(was), carried.point(now), "{path}");
        }
        let new = next.find("new.rs").unwrap();
        assert!(!carried.contains(new));
        assert_eq!((carried.point(new), carried.radius(new)), (None, None));
        assert_eq!(
            carried.fit_radius(Graph::ROOT),
            world.fit_radius(Graph::ROOT)
        );
    }

    #[test]
    fn what_packages_offer_has_no_place_and_moves_nothing() {
        let mut graph = demo();
        let serde = graph.dependency("serde");
        let (world, before) = (layout(&graph), shape(&graph));
        let offered = crate::Offered::default();
        let item = graph.offer(serde, None, Kind::Type, "Serialize", offered);
        assert_eq!((layout(&graph), shape(&graph)), (world, before));
        assert!(!layout(&graph).contains(item));
    }

    #[test]
    fn a_layout_nobody_waits_for_is_given_up() {
        let asked = std::cell::Cell::new(0);
        let goes_on = || {
            asked.set(asked.get() + 1);
            asked.get() < 4
        };
        assert_eq!(layout_while(&demo(), &goes_on), None);
        assert_eq!(asked.get(), 4);
    }

    #[test]
    fn groups_follow_the_top_folders() {
        let graph = demo();
        let world = layout(&graph);
        let src = graph.find("src").unwrap();
        let view = graph.find("src/ui/view.rs").unwrap();
        assert_eq!(world.group(src), world.group(view));
        assert_ne!(world.group(src), world.group(graph.find("docs").unwrap()));
        assert_eq!(world.group(Graph::ROOT), 0);
    }
}
