//! The relations among the items of a Folio, found in the graph.

use std::collections::{BTreeMap, HashMap};

use crate::graph::{EdgeKind, Graph, NodeId};

use super::{ItemKind, RelationKind};

/// The relations among `items` (their nodes; `None` for one not in the graph now): for every
/// edge of the graph, the innermost items holding its two ends, when both are on the Folio and
/// differ, as `(from, to, kind, count)` by item index, sorted. One per direction of a pair, the
/// most telling kind; `changes with` only where nothing else joins the pair, once per pair.
pub fn relations(
    graph: &Graph,
    items: &[Option<NodeId>],
) -> Vec<(usize, usize, RelationKind, u32)> {
    let found = found_kinds(graph, items);
    relations_of(&found)
}

/// Every relation among `items`, each kind of each direction of a pair (a call is a reference
/// too: both are there), as `(from, to, kind)` by item index, sorted. What a stored diagram is
/// compared with: a relation it stored is still found when the graph has it among the others.
pub fn all_relations(graph: &Graph, items: &[Option<NodeId>]) -> Vec<(usize, usize, RelationKind)> {
    let mut out = Vec::new();
    for (&(from, to), kinds) in &found_kinds(graph, items) {
        for &kind in kinds.keys() {
            out.push((from, to, kind));
        }
    }
    out
}

/// The kinds of edges between each directed pair of items, with their counts.
fn found_kinds(
    graph: &Graph,
    items: &[Option<NodeId>],
) -> BTreeMap<(usize, usize), BTreeMap<RelationKind, u32>> {
    // each node under an item belongs to the innermost one
    let mut order: Vec<(usize, usize, NodeId)> = items
        .iter()
        .enumerate()
        .filter_map(|(at, id)| Some((graph.depth((*id)?), at, (*id)?)))
        .collect();
    order.sort();
    let mut owner: HashMap<NodeId, usize> = HashMap::new();
    for &(_, at, id) in &order {
        let mut stack = vec![id];
        while let Some(node) = stack.pop() {
            owner.insert(node, at);
            stack.extend(graph.node(node).children.iter().copied());
        }
    }
    let kind_of =
        |at: usize| -> Option<ItemKind> { items[at].and_then(|id| ItemKind::of(graph, id)) };
    let mut found: BTreeMap<(usize, usize), BTreeMap<RelationKind, u32>> = BTreeMap::new();
    for edge in graph.edges() {
        let (Some(&from), Some(&to)) = (owner.get(&edge.from), owner.get(&edge.to)) else {
            continue;
        };
        if from == to {
            continue;
        }
        let (Some(from_kind), Some(to_kind)) = (kind_of(from), kind_of(to)) else {
            continue;
        };
        let kind = match edge.kind {
            EdgeKind::Imports if to_kind.is_symbol() => RelationKind::Uses,
            EdgeKind::Imports => RelationKind::Imports,
            EdgeKind::Calls if from_kind.is_function() && to_kind.is_function() => {
                RelationKind::Calls
            }
            EdgeKind::Calls | EdgeKind::References => RelationKind::Uses,
            // the Folio draws what is known
            EdgeKind::Named => continue,
            EdgeKind::Implements => RelationKind::Implements,
            EdgeKind::TypeDefinition => RelationKind::TypeOf,
            EdgeKind::ChangesWith => RelationKind::ChangesWith,
            EdgeKind::Definition => continue,
        };
        *found
            .entry((from, to))
            .or_default()
            .entry(kind)
            .or_default() += edge.count.max(1);
    }
    found
}

/// One relation per direction of a pair, from [`found_kinds`]: see [`relations`].
fn relations_of(
    found: &BTreeMap<(usize, usize), BTreeMap<RelationKind, u32>>,
) -> Vec<(usize, usize, RelationKind, u32)> {
    let mut out = Vec::new();
    for (&(from, to), kinds) in found {
        let Some((&kind, &count)) = kinds.iter().next() else {
            continue;
        };
        if kind == RelationKind::ChangesWith {
            // only where nothing else joins the pair, and once per pair
            let back = found.get(&(to, from));
            let other = back.is_some_and(|kinds| kinds.keys().any(|kind| kind.directed()));
            let twice = back.is_some_and(|kinds| kinds.contains_key(&kind)) && to < from;
            if other || twice {
                continue;
            }
        }
        out.push((from, to, kind, count));
    }
    out
}
