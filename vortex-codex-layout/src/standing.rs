//! How much each node weighs, and which nodes stand aside: counted once per graph, for the
//! Index's order, its cards and its colours.
//!
//! - **The weight** of a file or a symbol is its own ([`own`]) and its importers. A folder's is its
//!   files' own weights and the importers from outside it.
//! - **Aside** is what the repository holds and isn't about: it weighs nothing, comes last and is
//!   drawn faded. The graph says it of a node ([`Node::aside`]); everything in one stands aside
//!   too, and so does a folder with nothing else in it.

use crate::graph::{Graph, Kind, Node, NodeId};

#[derive(Debug, Clone, Default)]
pub struct Standing {
    weights: Vec<u64>,
    aside: Vec<bool>,
    lines: Vec<u64>,
}

/// What a file or a symbol weighs by itself, without its importers.
/// Tests don't weigh: only the lines that aren't.
fn own(node: &Node) -> u64 {
    let code = node.lines.saturating_sub(node.tests) as u64;
    let sites = node.sites as u64;
    code + sites
}

impl Standing {
    /// `importers` has the importers of each node, from outside it.
    pub fn new(graph: &Graph, importers: &[u32]) -> Self {
        let len = graph.len();
        let mut aside = vec![false; len];
        // a parent comes before its children in the graph: down first, then up
        for (id, node) in graph.nodes() {
            let inherited = node.parent.is_some_and(|parent| aside[parent.index()]);
            aside[id.index()] = node.aside || inherited;
        }
        let mut weights = vec![0; len];
        let mut lines = vec![0; len];
        let nodes: Vec<(NodeId, &Node)> = graph.nodes().collect();
        for &(id, node) in nodes.iter().rev() {
            let at = id.index();
            let places = || {
                let place =
                    |id: &&NodeId| matches!(graph.node(**id).kind, Kind::Folder | Kind::File);
                node.children.iter().filter(place).map(|id| id.index())
            };
            if matches!(node.kind, Kind::Repo | Kind::Folder) {
                weights[at] = places().map(|child| weights[child]).sum();
                lines[at] = places().map(|child| lines[child]).sum();
                let holds_only_aside = places().next().is_some() && places().all(|c| aside[c]);
                aside[at] |= id != Graph::ROOT && holds_only_aside;
            } else {
                lines[at] = node.lines as u64;
                if !aside[at] {
                    weights[at] = own(node);
                }
            }
        }
        // a folder's importers are the ones from outside it, not the sum of its files'
        for (at, weight) in weights.iter_mut().enumerate() {
            if !aside[at] {
                *weight += importers.get(at).copied().unwrap_or(0) as u64;
            }
        }
        Self {
            weights,
            aside,
            lines,
        }
    }

    pub fn weight(&self, id: NodeId) -> u64 {
        self.weights.get(id.index()).copied().unwrap_or(0)
    }

    /// Whether `id` stands aside: last among its siblings, and faded.
    pub fn is_aside(&self, id: NodeId) -> bool {
        self.aside.get(id.index()).copied().unwrap_or(false)
    }

    /// The lines of code of `id` and everything under it: the order of what weighs nothing.
    pub fn lines(&self, id: NodeId) -> u64 {
        self.lines.get(id.index()).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::Facts;
    use crate::graph::EdgeKind;

    #[test]
    fn a_folder_weighs_its_files_and_its_importers_from_outside() {
        let mut graph = Graph::new("repo");
        let a = graph.file("src/a.rs", 10);
        let b = graph.file("src/b.rs", 20);
        let main = graph.file("main.rs", 5);
        graph.set_sites(main, 2);
        graph.edge(main, a, EdgeKind::Imports, 1, false);
        graph.edge(b, a, EdgeKind::Imports, 1, false);
        let standing = Facts::new(&graph).standing;
        let src = graph.find("src").unwrap();
        assert_eq!(standing.weight(a), 12);
        assert_eq!(
            standing.weight(src),
            31,
            "the import inside it isn't counted"
        );
        assert_eq!(standing.weight(main), 7);
        assert_eq!(standing.weight(Graph::ROOT), 37);
    }

    #[test]
    fn a_file_with_tests_weighs_its_code() {
        let mut graph = Graph::new("repo");
        let tested = graph.file("a.rs", 300);
        graph.set_tests(tested, 260);
        let code = graph.file("b.rs", 100);
        let standing = Facts::new(&graph).standing;
        assert_eq!(standing.weight(tested), 40);
        assert_eq!(standing.weight(code), 100);
        assert_eq!(standing.lines(tested), 300);
        assert!(!standing.is_aside(tested));
    }

    #[test]
    fn what_stands_aside_weighs_nothing_with_all_it_holds() {
        let mut graph = Graph::new("repo");
        let kept = graph.file("src/a.rs", 10);
        let other = graph.file("out/deep/big.rs", 900);
        let symbol = graph.symbol(other, Kind::Member, "f", 3);
        graph.set_aside(other, true);
        graph.edge(kept, other, EdgeKind::Imports, 1, false);
        let standing = Facts::new(&graph).standing;
        for id in [other, symbol] {
            assert!(standing.is_aside(id));
            assert_eq!(standing.weight(id), 0);
        }
        // a folder with nothing else in it stands aside too; the repository never does
        let out = graph.find("out").unwrap();
        assert!(standing.is_aside(out) && !standing.is_aside(Graph::ROOT));
        assert_eq!(standing.weight(out), 0);
        assert_eq!(standing.lines(out), 900);
        assert_eq!(standing.weight(Graph::ROOT), 10);
    }
}
