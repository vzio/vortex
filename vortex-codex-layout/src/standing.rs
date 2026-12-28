//! How much each node weighs, and which nodes stand aside: counted once per graph, for the
//! Index's order, its cards and its colours.
//!
//! - **The weight** of a file or a symbol is its own ([`own`]) and its importers. A folder's is its
//!   files' own weights and the importers from outside it.
//! - **What changes often** weighs more, up to twice its own weight ([`OFTEN`]).
//! - **Aside** is what the repository holds and isn't about: it weighs nothing, comes last and is
//!   drawn faded. The graph says it of a node ([`Node::aside`]); everything in one stands aside
//!   too, and so does a folder with nothing else in it.

use crate::graph::{Graph, Kind, Node, NodeId};

#[derive(Debug, Clone, Default)]
pub struct Standing {
    weights: Vec<u64>,
    aside: Vec<bool>,
    lines: Vec<u64>,
    /// The weights without the history.
    still: Vec<u64>,
}

/// How many times its own weight an entry point weighs: one with logic comes out on top, a thin
/// one stays modest.
const ENTRY: u64 = 5;

/// What a file or a symbol weighs by itself, without its importers.
/// Tests don't weigh: only the lines that aren't.
fn own(node: &Node) -> u64 {
    let code = node.lines.saturating_sub(node.tests) as u64;
    let sites = node.sites as u64;
    (code + sites) * if node.entry { ENTRY } else { 1 }
}

/// The commits in 90 days that double a file's own weight: more don't make it heavier.
const OFTEN: u64 = 30;
/// The fewest that are worth saying.
const HOT: u32 = 5;

/// `own` for a file that `recent` commits changed.
fn heated(own: u64, recent: u32) -> u64 {
    own * (OFTEN + OFTEN.min(recent as u64)) / OFTEN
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
        let mut still = vec![0; len];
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
                still[at] = places().map(|child| still[child]).sum();
                let holds_only_aside = places().next().is_some() && places().all(|c| aside[c]);
                aside[at] |= id != Graph::ROOT && holds_only_aside;
            } else {
                lines[at] = node.lines as u64;
                if !aside[at] {
                    still[at] = own(node);
                    weights[at] = heated(still[at], node.recent);
                }
            }
        }
        // a folder's importers are the ones from outside it, not the sum of its files'
        for (at, weight) in weights.iter_mut().enumerate() {
            if !aside[at] {
                let importers = importers.get(at).copied().unwrap_or(0) as u64;
                *weight += importers;
                still[at] += importers;
            }
        }
        Self {
            weights,
            aside,
            lines,
            still,
        }
    }

    pub fn weight(&self, id: NodeId) -> u64 {
        self.weights.get(id.index()).copied().unwrap_or(0)
    }

    /// The commits in 90 days that made `id` pass one of its siblings, which its weight alone
    /// wouldn't have.
    pub fn hot(&self, graph: &Graph, id: NodeId) -> Option<u32> {
        let node = graph.node(id);
        let siblings = &graph.node(node.parent?).children;
        let passed = |&other: &NodeId| {
            graph.node(other).kind == node.kind
                && !self.is_aside(other)
                && self.still[other.index()] > self.still[id.index()]
                && self.weight(other) < self.weight(id)
        };
        (node.recent >= HOT && siblings.iter().any(passed)).then_some(node.recent)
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
    fn an_entry_point_with_logic_comes_out_on_top_and_a_thin_one_stays_modest() {
        let mut graph = Graph::new("repo");
        let logic = graph.file("main.rs", 200);
        let thin = graph.file("bin/run.rs", 12);
        for entry in [logic, thin] {
            graph.set_entry(entry, true);
        }
        let big = graph.file("big.rs", 900);
        let standing = Facts::new(&graph).standing;
        assert!(standing.weight(logic) > standing.weight(big));
        assert_eq!(standing.weight(thin), 60);
    }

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

    #[test]
    fn what_changes_often_weighs_up_to_twice_as_much() {
        let mut graph = Graph::new("repo");
        let file = |graph: &mut Graph, name: &str, recent: u32| {
            let id = graph.file(name, 100);
            graph.set_recent(id, recent);
            id
        };
        let rest = file(&mut graph, "a.rs", 0);
        let some = file(&mut graph, "b.rs", 15);
        let often = file(&mut graph, "c.rs", 30);
        let always = file(&mut graph, "d.rs", 900);
        let bigger = graph.file("e.rs", 140);
        let standing = Facts::new(&graph).standing;
        assert_eq!(standing.weight(rest), 100);
        assert_eq!(standing.weight(some), 150);
        assert_eq!(standing.weight(often), 200);
        assert_eq!(standing.weight(always), 200);
        // it is said of what passed another file by it
        assert_eq!(standing.hot(&graph, some), Some(15));
        assert_eq!(standing.hot(&graph, rest), None);
        assert_eq!(standing.hot(&graph, bigger), None);
    }

    #[test]
    fn a_file_passed_by_a_few_commits_is_not_called_hot() {
        let mut graph = Graph::new("repo");
        let often = graph.file("a.rs", 100);
        graph.set_recent(often, 4);
        graph.file("b.rs", 105);
        let standing = Facts::new(&graph).standing;
        assert_eq!(standing.weight(often), 113);
        assert_eq!(standing.hot(&graph, often), None);
    }
}
