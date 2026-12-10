//! Import cycles (this fork): the strongly connected components of the files' import graph.
//! Two files are in a cycle together, directly or through others, when each reaches the other
//! by imports: then they are in the same component of more than one file.

use crate::graph::{EdgeKind, Graph, Kind, NodeId};

/// Each node's component, `NONE` for a node in no cycle (a component of one file, or not a
/// file).
#[derive(Debug, Clone, Default)]
pub struct Cycles {
    component: Vec<u32>,
}

const NONE: u32 = u32::MAX;

impl Cycles {
    /// The cycles of `graph`'s resolved imports between its files (an import of something in a
    /// file counts as an import of the file).
    pub fn new(graph: &Graph) -> Self {
        let len = graph.len();
        let file_of = |id: NodeId| {
            graph
                .file_of(id)
                .filter(|&file| graph.node(file).kind == Kind::File)
        };
        let mut next: Vec<Vec<u32>> = vec![Vec::new(); len];
        for edge in graph.edges() {
            if edge.kind != EdgeKind::Imports {
                continue;
            }
            if let (Some(from), Some(to)) = (file_of(edge.from), file_of(edge.to)) {
                if from != to {
                    next[from.index()].push(to.0);
                }
            }
        }
        Self {
            component: components(&next),
        }
    }

    /// Whether `a` and `b` (two files) are in an import cycle together.
    pub fn together(&self, a: NodeId, b: NodeId) -> bool {
        let of = |id: NodeId| self.component.get(id.index()).copied().unwrap_or(NONE);
        a != b && of(a) != NONE && of(a) == of(b)
    }
}

/// Tarjan's strongly connected components, without recursion: each node's component, `NONE` for
/// the components of a single node.
fn components(next: &[Vec<u32>]) -> Vec<u32> {
    let len = next.len();
    let mut index = vec![NONE; len];
    let mut low = vec![0u32; len];
    let mut on_stack = vec![false; len];
    let mut stack: Vec<u32> = Vec::new();
    let mut component = vec![NONE; len];
    let mut counter = 0u32;
    let mut components = 0u32;
    for start in 0..len {
        if index[start] != NONE || next[start].is_empty() {
            continue;
        }
        // (node, how many of its successors were visited)
        let mut work: Vec<(u32, usize)> = vec![(start as u32, 0)];
        index[start] = counter;
        low[start] = counter;
        counter += 1;
        stack.push(start as u32);
        on_stack[start] = true;
        while let Some(&(node, at)) = work.last() {
            let n = node as usize;
            if let Some(&to) = next[n].get(at) {
                if let Some(top) = work.last_mut() {
                    top.1 += 1;
                }
                let t = to as usize;
                if index[t] == NONE {
                    index[t] = counter;
                    low[t] = counter;
                    counter += 1;
                    stack.push(to);
                    on_stack[t] = true;
                    work.push((to, 0));
                } else if on_stack[t] {
                    low[n] = low[n].min(index[t]);
                }
                continue;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                let p = parent as usize;
                low[p] = low[p].min(low[n]);
            }
            if low[n] == index[n] {
                let mut members = Vec::new();
                while let Some(member) = stack.pop() {
                    on_stack[member as usize] = false;
                    members.push(member);
                    if member == node {
                        break;
                    }
                }
                if members.len() > 1 {
                    for member in members {
                        component[member as usize] = components;
                    }
                    components += 1;
                }
            }
        }
    }
    component
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_in_a_loop_of_imports_are_together() {
        let mut graph = Graph::new("repo");
        let a = graph.file("a.rs", 10);
        let b = graph.file("b.rs", 10);
        let c = graph.file("c.rs", 10);
        let d = graph.file("d.rs", 10);
        let e = graph.file("e.rs", 10);
        // a -> b -> c -> a (through others), d -> a (not in it), d <-> e (directly)
        let f = graph.symbol(c, Kind::Member, "f", 3);
        graph.edge(a, b, EdgeKind::Imports, 1, false);
        graph.edge(b, f, EdgeKind::Imports, 1, false);
        graph.edge(c, a, EdgeKind::Imports, 1, false);
        graph.edge(d, a, EdgeKind::Imports, 1, false);
        graph.edge(d, e, EdgeKind::Imports, 1, false);
        graph.edge(e, d, EdgeKind::Imports, 1, false);
        // calls are no imports
        graph.edge(a, d, EdgeKind::Calls, 1, false);
        let cycles = Cycles::new(&graph);
        assert!(cycles.together(a, c));
        assert!(cycles.together(b, a));
        assert!(cycles.together(d, e));
        assert!(!cycles.together(d, a));
        assert!(!cycles.together(a, a));
        assert!(!cycles.together(a, e));
    }
}
