//! Semantic zoom: a level is a fixed scale of the world and a filter, never a new layout.
//!
//! | Level | Scale | Draws | Edges |
//! | --- | --- | --- | --- |
//! | Repo | the whole world fits (1/32 or less) | top folders, their subfolders; the focus file as a block | imports between the folders drawn |
//! | Folder | 1/16 | every folder; files as blocks where they touch the focus folder | imports of the focus folder |
//! | Neighborhood | 1/4 | folders and files; the focus file's neighbours named | imports of the focus file |
//! | File | 1/1 | everything near; the focus file's types and members | calls (and implements) of its members |
//!
//! Within a level every node is where it is at every focus (moving the focus pans); between
//! levels it is at the same world position, scaled. Nodes are hidden, or drawn without a name,
//! by their [`Weights`]: distance from the focus in the tree, edges to it, size.

use crate::graph::{EdgeKind, Graph, Kind, NodeId};
use crate::layout::Layout;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Repo,
    Folder,
    Neighborhood,
    File,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Repo, Level::Folder, Level::Neighborhood, Level::File];

    pub fn label(self) -> &'static str {
        match self {
            Level::Repo => "repo",
            Level::Folder => "folder",
            Level::Neighborhood => "neighbours",
            Level::File => "file",
        }
    }

    pub fn zoom_in(self) -> Self {
        match self {
            Level::Repo => Level::Folder,
            Level::Folder => Level::Neighborhood,
            Level::Neighborhood | Level::File => Level::File,
        }
    }

    pub fn zoom_out(self) -> Self {
        match self {
            Level::File => Level::Neighborhood,
            Level::Neighborhood => Level::Folder,
            Level::Folder | Level::Repo => Level::Repo,
        }
    }

    /// The edges drawn at this level.
    pub fn edge_kinds(self) -> &'static [EdgeKind] {
        match self {
            Level::File => &[EdgeKind::Calls, EdgeKind::Implements],
            _ => &[EdgeKind::Imports],
        }
    }
}

/// How many world cells one cell of the screen shows at `level`, for a canvas of
/// `width` x `height`: fixed for a repository and a screen size, so a level always looks the same.
pub fn divisor(level: Level, layout: &Layout, width: usize, height: usize) -> i32 {
    match level {
        Level::File => 1,
        Level::Neighborhood => 4,
        Level::Folder => 16,
        Level::Repo => {
            let world = layout.world();
            let fit = (world.w as f64 / width.max(1) as f64)
                .max(world.h as f64 / height.max(1) as f64)
                .ceil() as i32;
            (fit.max(32) as u32).next_power_of_two() as i32
        }
    }
}

/// The node a level centers on and measures distances from: the focus file at the two closest
/// levels, its folder at the folder level, the repository at the top.
pub fn anchor(graph: &Graph, focus: NodeId, level: Level) -> NodeId {
    let file = graph.file_of(focus);
    match level {
        Level::File | Level::Neighborhood => file.unwrap_or(focus),
        Level::Folder => match file {
            Some(file) => graph.node(file).parent.unwrap_or(Graph::ROOT),
            None => focus,
        },
        Level::Repo => Graph::ROOT,
    }
}

/// Each node's weight around an anchor: the edges between it (with all it contains) and the
/// anchor (with all it contains), and its distance from it in the tree.
pub struct Weights {
    strength: Vec<u32>,
    distance: Vec<u16>,
}

impl Weights {
    pub fn new(graph: &Graph, anchor: NodeId, kinds: &[EdgeKind]) -> Self {
        let mut strength = vec![0u32; graph.len()];
        for edge in graph.edges() {
            if !kinds.contains(&edge.kind) {
                continue;
            }
            let (from_in, to_in) = (
                graph.contains(anchor, edge.from),
                graph.contains(anchor, edge.to),
            );
            let other = match (from_in, to_in) {
                (true, false) => edge.to,
                (false, true) => edge.from,
                _ => continue,
            };
            for node in graph.ancestors(other) {
                if graph.contains(node, anchor) {
                    break;
                }
                strength[node.index()] += edge.count;
            }
        }
        // the tree distance: up from the anchor, then down
        let mut distance = vec![u16::MAX; graph.len()];
        let mut previous = None;
        for (up, ancestor) in graph.ancestors(anchor).enumerate() {
            spread(graph, ancestor, previous, up as u16, &mut distance);
            previous = Some(ancestor);
        }
        Self { strength, distance }
    }

    pub fn strength(&self, id: NodeId) -> u32 {
        self.strength[id.index()]
    }

    pub fn distance(&self, id: NodeId) -> u16 {
        self.distance[id.index()]
    }

    /// One number to sort by: edges count most, then nearness, then size.
    pub fn score(&self, graph: &Graph, id: NodeId) -> f64 {
        let strength = (1.0 + self.strength(id) as f64).log2() * 4.0;
        let size = (1.0 + graph.total_lines(id) as f64).log2() * 0.5;
        strength + size - 2.0 * self.distance(id).min(50) as f64
    }
}

/// Distances below `node` (at `at`), skipping the child the walk came up from.
fn spread(graph: &Graph, node: NodeId, skip: Option<NodeId>, at: u16, distance: &mut [u16]) {
    distance[node.index()] = distance[node.index()].min(at);
    for &child in &graph.node(node).children {
        if Some(child) != skip {
            spread(graph, child, None, at + 1, distance);
        }
    }
}

/// How a node is drawn at a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    Hidden,
    /// Its box (or block), no name.
    Plain,
    /// Its box and its name.
    Named,
}

/// The level's filter: whether and how `id` is drawn around `focus`.
pub fn show(graph: &Graph, weights: &Weights, focus: NodeId, level: Level, id: NodeId) -> Show {
    let node = graph.node(id);
    let file = graph.file_of(focus);
    let on_focus_path = graph.contains(id, focus);
    let strength = weights.strength(id);
    let distance = weights.distance(id);
    let depth = graph.depth(id);
    match (level, node.kind) {
        (_, Kind::Repo) => Show::Hidden,
        (_, Kind::Dependency) => Show::Hidden,
        (Level::Repo, Kind::Folder) => match depth {
            1 => Show::Named,
            2 if on_focus_path || strength > 0 => Show::Named,
            2 => Show::Plain,
            _ => Show::Hidden,
        },
        (Level::Repo, Kind::File) if Some(id) == file => Show::Named,
        (Level::Repo, _) => Show::Hidden,
        (Level::Folder, Kind::Folder) => {
            if on_focus_path || distance <= 2 || strength > 0 {
                Show::Named
            } else {
                Show::Plain
            }
        }
        (Level::Folder, Kind::File) => {
            if Some(id) == file {
                Show::Named
            } else if distance <= 1 || strength > 0 {
                Show::Plain
            } else {
                Show::Hidden
            }
        }
        (Level::Folder, _) => Show::Hidden,
        (Level::Neighborhood, Kind::Folder) => Show::Named,
        (Level::Neighborhood, Kind::File) => {
            if Some(id) == file || strength > 0 {
                Show::Named
            } else {
                Show::Plain
            }
        }
        (Level::Neighborhood, _) => Show::Hidden,
        (Level::File, Kind::Folder | Kind::File) => Show::Named,
        (Level::File, Kind::Type | Kind::Member) => {
            if graph.file_of(id) == file {
                Show::Named
            } else {
                Show::Hidden
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::layout;

    #[test]
    fn weights_count_edges_into_the_anchor_and_distance_in_the_tree() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 10);
        let b = graph.file("src/b.rs", 10);
        let c = graph.file("lib/c.rs", 10);
        let f = graph.symbol(a, Kind::Member, "f", 3);
        graph.edge(f, b, EdgeKind::Imports, 2, false);
        graph.edge(c, a, EdgeKind::Imports, 5, false);
        let weights = Weights::new(&graph, a, &[EdgeKind::Imports]);
        assert_eq!(weights.strength(b), 2);
        assert_eq!(weights.strength(c), 5);
        assert_eq!(weights.strength(graph.find("lib").unwrap()), 5);
        // src contains the anchor: edges inside it don't count for it
        assert_eq!(weights.strength(graph.find("src").unwrap()), 0);
        assert_eq!(weights.distance(a), 0);
        assert_eq!(weights.distance(b), 2);
        assert_eq!(weights.distance(c), 4);
        assert!(
            weights.score(&graph, c) > weights.score(&graph, graph.find("lib").unwrap()) - 10.0
        );
    }

    #[test]
    fn levels_scale_down_from_the_file_to_the_repo() {
        let mut graph = Graph::new("demo");
        for index in 0..200 {
            graph.file(&format!("dir{}/file{index}.rs", index % 7), 400);
        }
        let layout = layout(&graph);
        let divisors: Vec<i32> = Level::ALL
            .iter()
            .map(|&level| divisor(level, &layout, 120, 40))
            .collect();
        assert!(
            divisors.windows(2).all(|pair| pair[0] >= pair[1]),
            "{divisors:?}"
        );
        let world = layout.world().scaled(divisors[0]);
        assert!(world.w <= 120 && world.h <= 40, "{world:?}");
    }
}
