//! The items of a level: their weight and order, and the text of a card.

use crate::cards::{self, Facts, NOT_SCANNED};
use crate::graph::{Graph, Kind, NodeId};

/// A node's weight, with everything under it ([`crate::standing`]). Links out are import sites as
/// tree-sitter counts them; links in are importers, as the language servers resolve the
/// repository's imports: they arrive in the background, and the order settles once they have.
pub fn weight(facts: &Facts, id: NodeId) -> u64 {
    facts.standing.weight(id)
}

/// Folders, then files, then symbols.
fn kind_rank(kind: Kind) -> u8 {
    match kind {
        Kind::Repo | Kind::Folder => 0,
        Kind::File => 1,
        Kind::Type | Kind::Member => 2,
        Kind::Dependency => 3,
    }
}

/// The children the Index lists of `id`: packages outside the repository are not places.
pub fn items_of(graph: &Graph, id: NodeId) -> Vec<NodeId> {
    graph
        .node(id)
        .children
        .iter()
        .copied()
        .filter(|&child| graph.node(child).kind != Kind::Dependency)
        .collect()
}

/// A constant, a variable or a macro of one line: whatever uses it, it is no logic, and a file of
/// them would begin with fifty.
fn is_small(graph: &Graph, id: NodeId) -> bool {
    let node = graph.node(id);
    node.kind == Kind::Member && !node.callable && node.lines <= 1 && !node.what.is_field()
}

/// `ids` in the Index's order: folders, files, then symbols, each heaviest first, then the
/// largest on disk, then by name; then the constants of one line. What stands aside comes after
/// everything else, the longest first.
pub fn sort(graph: &Graph, facts: &Facts, ids: &mut [NodeId]) {
    use std::cmp::Reverse;
    type Key<'a> = (bool, u8, bool, Reverse<[u64; 3]>, &'a str, NodeId);
    let standing = &facts.standing;
    let mut keyed: Vec<Key> = ids
        .iter()
        .map(|&id| {
            let node = graph.node(id);
            let aside = standing.is_aside(id);
            let lines = if aside { standing.lines(id) } else { 0 };
            (
                aside,
                kind_rank(node.kind),
                is_small(graph, id),
                Reverse([weight(facts, id), lines, node.bytes]),
                node.name.as_str(),
                id,
            )
        })
        .collect();
    keyed.sort();
    for (slot, key) in ids.iter_mut().zip(keyed) {
        *slot = key.5;
    }
}

/// The children of `id` in the Index's order.
pub fn order(graph: &Graph, facts: &Facts, id: NodeId) -> Vec<NodeId> {
    let mut items = items_of(graph, id);
    sort(graph, facts, &mut items);
    items
}

/// A section's items in a settled order: the order, without what is gone, then what it doesn't
/// have yet, by weight.
pub(super) fn settled(
    graph: &Graph,
    facts: &Facts,
    items: Vec<NodeId>,
    order: &[NodeId],
) -> Vec<NodeId> {
    let mut out: Vec<NodeId> = order
        .iter()
        .copied()
        .filter(|item| items.contains(item))
        .collect();
    let mut new: Vec<NodeId> = items
        .into_iter()
        .filter(|item| !out.contains(item))
        .collect();
    sort(graph, facts, &mut new);
    out.extend(new);
    out
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", cards::count(n), if n == 1 { one } else { many })
}

/// What the card of a file or a function says where the program starts.
const ENTRY: &str = "entry point";

/// A compact card's one line: the most useful facts of a node. A folder: its folders, files
/// and lines of code; a code file: its lines of code, functions and types; a data file: its
/// size; a type: its methods and lines; a function: its lines and signature.
pub fn compact_line(graph: &Graph, id: NodeId) -> String {
    let node = graph.node(id);
    let mut parts = Vec::new();
    let loc = |n: u64| format!("{} loc", cards::count(n));
    if node.entry {
        parts.push(ENTRY.to_string());
    }
    match node.kind {
        Kind::Folder if node.unscanned => parts.push(NOT_SCANNED.to_string()),
        Kind::Repo | Kind::Folder => {
            let count = |kind: Kind| {
                node.children
                    .iter()
                    .filter(|&&child| graph.node(child).kind == kind)
                    .count() as u64
            };
            let (folders, files) = (count(Kind::Folder), count(Kind::File));
            if folders > 0 {
                parts.push(plural(folders, "folder", "folders"));
            }
            if files > 0 || folders == 0 {
                parts.push(plural(files, "file", "files"));
            }
            let lines = graph.total_lines(id);
            if lines > 0 {
                parts.push(loc(lines));
            }
        }
        Kind::File if node.lines > 0 => {
            parts.push(loc(node.lines as u64));
            let mut all = Vec::new();
            symbols(graph, id, &mut all);
            let functions = all.iter().filter(|&&s| graph.node(s).callable).count() as u64;
            let types = all
                .iter()
                .filter(|&&s| graph.node(s).kind == Kind::Type)
                .count() as u64;
            if functions > 0 {
                parts.push(plural(functions, "function", "functions"));
            }
            if types > 0 {
                parts.push(plural(types, "type", "types"));
            }
        }
        Kind::File => parts.push(cards::size(node.bytes)),
        Kind::Type => {
            if let Some(holds) = cards::holds(graph, id) {
                parts.push(holds);
            } else if let Some(detail) = &node.detail {
                parts.push(detail.clone());
            } else if !node.what.label().is_empty() {
                parts.push(node.what.label().to_string());
            }
            if node.lines > 1 {
                parts.push(loc(node.lines as u64));
            }
        }
        Kind::Member => {
            parts.push(cards::length(graph, id));
            if let Some(detail) = &node.detail {
                parts.push(detail.clone());
            }
        }
        Kind::Dependency => parts.push("package".to_string()),
    }
    if !node.age.is_empty() {
        parts.push(node.age.clone());
    }
    parts.join(", ")
}

/// A full card's lines: what [`cards::contents`] says, but of a symbol only what the Index
/// knows (its signature, methods and lines: calls are not gathered for it).
pub fn full_lines_of(graph: &Graph, facts: &Facts, id: NodeId) -> Vec<String> {
    let node = graph.node(id);
    let mut lines = Vec::new();
    if node.entry {
        lines.push(ENTRY.to_string());
    }
    if !node.kind.is_inside_file() {
        let mut contents = cards::contents(graph, facts, id);
        // a file's age beside its lines or its size
        if let Some(first) = contents.first_mut().filter(|_| !node.age.is_empty()) {
            *first += &format!(", {}", node.age);
        }
        lines.extend(contents);
        return lines;
    }
    if let Some(detail) = &node.detail {
        lines.push(detail.clone());
    }
    match cards::holds(graph, id) {
        Some(holds) => lines.push(holds),
        None if node.detail.is_none() && !node.what.label().is_empty() => {
            lines.push(node.what.label().to_string())
        }
        None => {}
    }
    if node.lines > 0 {
        lines.push(cards::length(graph, id));
    }
    lines
}

/// What a package says of something it offers: its signature (or what it is), then the first line
/// of its documentation.
pub fn offered_lines(graph: &Graph, id: NodeId) -> Vec<String> {
    let Some(offered) = &graph.node(id).offered else {
        return Vec::new();
    };
    let what = Some(offered.what.label()).filter(|what| !what.is_empty());
    let first = offered.signature.as_deref().or(what);
    let lines = [first, offered.doc.as_deref()];
    lines.into_iter().flatten().map(str::to_string).collect()
}

/// The symbols of a file (or a type), depth first.
fn symbols(graph: &Graph, id: NodeId, out: &mut Vec<NodeId>) {
    for &child in &graph.node(id).children {
        if graph.node(child).kind.is_inside_file() {
            out.push(child);
            symbols(graph, child, out);
        }
    }
}
