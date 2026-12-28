//! Places for nodes that come after the layout was made, without moving one that has its place.
//!
//! What is new in a folder already placed (a file, or a folder with all it holds) is packed as a
//! layout of its own, then put where its disk overlaps no card's room: along the spiral around
//! its folder, so in the nearest gap that is wide enough. The packing leaves many, between a
//! folder's files and its neighbours'. The disks of the folders around it grow to hold it; their
//! points stay.

use std::collections::HashMap;

use super::{directions, map_order, own_radius, pack, post_order, Layout, Point};
use super::{DIRECTIONS, GAP, SIZE_STEP};
use crate::graph::{Graph, NodeId};

/// The side of a cell of the grid, in world units: about a card's room.
const CELL: f64 = 8.0;

/// The children of a node, with how far each is from it.
type Around = Vec<(NodeId, (f64, f64))>;

/// The rooms of the cards placed, by the cells their centers are in.
struct Rooms {
    cells: HashMap<(i32, i32), Vec<(Point, f64)>>,
    widest: f64,
}

impl Rooms {
    fn new(layout: &Layout) -> Self {
        let mut rooms = Self {
            cells: HashMap::new(),
            widest: 0.0,
        };
        for (&point, &own) in layout.points.iter().zip(&layout.own) {
            rooms.add(point, own);
        }
        rooms
    }

    fn cell(at: f64) -> i32 {
        (at / CELL).floor() as i32
    }

    fn add(&mut self, point: Point, own: f64) {
        let key = (Self::cell(point.x), Self::cell(point.y));
        self.cells.entry(key).or_default().push((point, own));
        self.widest = self.widest.max(own);
    }

    fn free(&self, at: Point, radius: f64) -> bool {
        let reach = radius + self.widest;
        (Self::cell(at.x - reach)..=Self::cell(at.x + reach)).all(|x| {
            (Self::cell(at.y - reach)..=Self::cell(at.y + reach)).all(|y| {
                self.cells
                    .get(&(x, y))
                    .into_iter()
                    .flatten()
                    .all(|&(point, own)| point.distance(at) >= own + radius)
            })
        })
    }
}

impl Layout {
    /// Gives the nodes of `graph` that have no place yet one, and moves no other. `graph` is the
    /// one the layout was made from, with nodes added after the ones it had.
    pub fn extend(&mut self, graph: &Graph) {
        let first = self.points.len();
        if graph.len() <= first {
            return;
        }
        let mut rooms = Rooms::new(self);
        let len = graph.len();
        self.points.resize(len, Point::default());
        self.radius.resize(len, 0.0);
        self.own.resize(len, 0.0);
        self.group.resize(len, 0);
        // where the spiral around each folder has got to
        let mut spirals: HashMap<NodeId, usize> = HashMap::new();
        for at in first..len {
            let id = NodeId(at as u32);
            let parent = graph.node(id).parent.unwrap_or(Graph::ROOT);
            // (one in a new folder comes with it)
            if parent.index() < first {
                let spiral = spirals.entry(parent).or_default();
                self.place_late(graph, id, parent, &mut rooms, spiral);
            }
        }
    }

    fn place_late(
        &mut self,
        graph: &Graph,
        id: NodeId,
        parent: NodeId,
        rooms: &mut Rooms,
        spiral: &mut usize,
    ) {
        // everything in it, around it
        let mut order = Vec::new();
        post_order(graph, id, &mut order);
        let mut offsets: HashMap<NodeId, Around> = HashMap::new();
        for &node in &order {
            let own = own_radius(graph, node);
            let children = map_order(graph, node, &self.radius);
            let sizes: Vec<f64> = children
                .iter()
                .map(|child| self.radius[child.index()])
                .collect();
            let (placed, radius) = pack(own, &sizes);
            self.own[node.index()] = own;
            self.radius[node.index()] = radius;
            offsets.insert(node, children.into_iter().zip(placed).collect());
        }

        // the first gap along the spiral
        let center = self.points[parent.index()];
        let radius = self.radius[id.index()];
        let start = self.own[parent.index()] + radius + GAP;
        let (pitch, step) = (radius.max(1.0), (radius * 0.5).max(0.5));
        let mut index = spiral.saturating_sub(DIRECTIONS);
        let point = loop {
            let rho = start + pitch * index as f64 / DIRECTIONS as f64;
            let (x, y) = directions()[index % DIRECTIONS];
            let point = Point::new(center.x + rho * x, center.y + rho * y);
            if rooms.free(point, radius + GAP) {
                break point;
            }
            index += ((step / rho * DIRECTIONS as f64 / std::f64::consts::TAU) as usize).max(1);
        };
        *spiral = index;

        let group = match parent {
            Graph::ROOT => self.groups().saturating_add(1),
            parent => self.group[parent.index()],
        };
        let mut stack = vec![(id, point)];
        while let Some((node, point)) = stack.pop() {
            self.points[node.index()] = point;
            self.group[node.index()] = group;
            rooms.add(point, self.own[node.index()]);
            for &(child, (x, y)) in offsets.get(&node).into_iter().flatten() {
                stack.push((child, Point::new(point.x + x, point.y + y)));
            }
        }
        for up in graph.ancestors(parent) {
            let needs = self.points[up.index()].distance(point) + radius;
            let holds = &mut self.radius[up.index()];
            *holds = holds.max(needs);
        }
        // in steps, so that the view of the whole repository seldom changes
        while self.world < self.points[0].distance(point) + radius {
            self.world *= SIZE_STEP;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::layout;
    use super::*;
    use crate::graph::Kind;

    #[test]
    fn what_comes_late_moves_nothing_and_covers_nothing() {
        let mut graph = Graph::new("demo");
        for file in 0..600 {
            graph.file(&format!("d{}/e{}/f{file}.rs", file % 7, file % 3), 0);
        }
        let mut world = layout(&graph);
        for round in 0..6 {
            let before = world.clone();
            // in folders there are, in new ones, and at the top
            for file in 0..40 {
                graph.file(&format!("d{}/late{round}-{file}.rs", file % 7), 0);
                graph.file(&format!("d1/new{round}/deep{}/f{file}.rs", file % 4), 0);
            }
            graph.add(Graph::ROOT, Kind::File, "d1");
            world.extend(&graph);
            assert_eq!(world.len(), graph.len());
            assert_eq!(world.points[..before.len()], before.points[..]);
        }
        for a in 0..world.len() {
            for b in a + 1..world.len() {
                let apart = world.points[a].distance(world.points[b]);
                assert!(apart >= world.own[a] + world.own[b], "{a} and {b}");
            }
            assert!(world.points[a].distance(world.points[0]) <= world.world);
        }
    }

    #[test]
    fn nothing_new_changes_nothing() {
        let mut graph = Graph::new("demo");
        graph.file("a/b.rs", 0);
        let mut world = layout(&graph);
        let before = world.clone();
        world.extend(&graph);
        assert_eq!(world, before);
    }
}
