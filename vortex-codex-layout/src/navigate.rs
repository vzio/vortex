//! Moving over a drawing: the cursor goes from card to card, and says what is under it.
//!
//! - [`nearest`]: `h` `j` `k` `l`, the nearest card in a direction (within a cone around it,
//!   widened when nothing is there), measured on screen (a row counts as two columns).
//! - [`next_group`]: `H` `J` `K` `L`, the nearest card of another group (a node's group is its
//!   parent's system: its siblings and their parent) in a direction, landing on that group's
//!   parent when it is drawn.
//! - [`describe`]: the info line of a node.

use crate::cards::{count, plural, Facts, Placement};
use crate::graph::{Graph, Kind, NodeId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Down,
    Up,
    Right,
}

impl Direction {
    fn unit(self) -> (f64, f64) {
        match self {
            Direction::Left => (-1.0, 0.0),
            Direction::Right => (1.0, 0.0),
            Direction::Up => (0.0, -1.0),
            Direction::Down => (0.0, 1.0),
        }
    }
}

fn center(placement: &Placement, id: NodeId) -> Option<(f64, f64)> {
    let rect = placement.card(id)?.rect;
    Some((
        rect.x as f64 + rect.w as f64 / 2.0,
        // rows are twice as tall as columns are wide
        (rect.y as f64 + rect.h as f64 / 2.0) * 2.0,
    ))
}

/// The cards in `direction` from `from` that `accept` takes, the nearest first by distance
/// along the direction plus twice the distance across it, in a cone of half-width `spread`.
fn ranked(
    placement: &Placement,
    from: NodeId,
    direction: Direction,
    accept: impl Fn(NodeId) -> bool,
) -> Vec<NodeId> {
    let Some((fx, fy)) = center(placement, from) else {
        return Vec::new();
    };
    let (ux, uy) = direction.unit();
    for spread in [1.0, 3.0] {
        let mut found: Vec<(f64, NodeId)> = placement
            .cards
            .iter()
            .filter(|card| card.id != from && accept(card.id))
            .filter_map(|card| {
                let (cx, cy) = center(placement, card.id)?;
                let (dx, dy) = (cx - fx, cy - fy);
                let along = dx * ux + dy * uy;
                let across = (dx * uy - dy * ux).abs();
                (along > 0.0 && across <= along * spread).then_some((along + 2.0 * across, card.id))
            })
            .collect();
        if !found.is_empty() {
            found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            return found.into_iter().map(|(_, id)| id).collect();
        }
    }
    Vec::new()
}

/// The nearest card in `direction` from `from`.
pub fn nearest(placement: &Placement, from: NodeId, direction: Direction) -> Option<NodeId> {
    ranked(placement, from, direction, |_| true)
        .into_iter()
        .next()
}

/// The group a node is in: its parent's system (the repository's own for the repository).
fn group_of(graph: &Graph, id: NodeId) -> NodeId {
    graph.node(id).parent.unwrap_or(Graph::ROOT)
}

/// The nearest card of another group in `direction`, or that group's parent when it is drawn.
pub fn next_group(
    graph: &Graph,
    placement: &Placement,
    from: NodeId,
    direction: Direction,
) -> Option<NodeId> {
    let own = group_of(graph, from);
    // a parent belongs with its children: moving from it skips them too
    let mine = |id: NodeId| group_of(graph, id) == own || id == own || group_of(graph, id) == from;
    let found = ranked(placement, from, direction, |id| !mine(id))
        .into_iter()
        .next()?;
    let group = group_of(graph, found);
    // land on the group's parent if it is drawn and in that direction too
    if placement.card(group).is_some() && group != own && group != from {
        let ahead = ranked(placement, from, direction, |id| id == group);
        if !ahead.is_empty() {
            return Some(group);
        }
    }
    Some(found)
}

/// The info line of `id`: its name, path, lines of code (or size), its links, and how much it
/// may be missing.
pub fn describe(graph: &Graph, facts: &Facts, id: NodeId) -> String {
    let node = graph.node(id);
    let mut parts = vec![crate::cards::title(graph, id)];
    let path = graph.path(id);
    let path = path.trim_start_matches(" > ");
    if !path.is_empty() && path != node.name {
        parts.push(path.to_string());
    }
    match node.kind {
        Kind::Folder if node.unscanned => {
            parts.push(format!("{}: Enter scans it", crate::cards::NOT_SCANNED))
        }
        Kind::File if node.lines == 0 => parts.push(crate::cards::size(node.bytes)),
        _ => {
            let lines = graph.total_lines(id);
            if lines > 0 {
                parts.push(format!("{} loc", count(lines)));
            }
        }
    }
    if !node.age.is_empty() {
        parts.push(node.age.clone());
    }
    if node.tests > 0 && !facts.standing.is_aside(id) {
        // why it weighs less than its lines
        parts.push(format!("{} loc of tests", count(node.tests as u64)));
    }
    if node.kind == Kind::File {
        // the Bibliography's counts: distinct files, or the import sites until resolved
        match crate::cards::import_links(graph, facts, id) {
            (0, Ok(imports)) if imports > 0 && node.unasked.importers => {
                parts.push(format!("imports {imports} out"))
            }
            (0, Err(sites)) if sites > 0 && node.unasked.importers => {
                parts.push(plural(sites, "import site", "import sites"))
            }
            (importers, Ok(imports)) if imports + importers > 0 => {
                parts.push(format!("imports {importers} in, {imports} out"))
            }
            (importers, Err(sites)) if sites + importers > 0 => parts.push(format!(
                "{}, {}",
                plural(sites, "import site", "import sites"),
                plural(importers, "importer", "importers")
            )),
            _ => {}
        }
    } else {
        let (imports_in, imports_out) = facts.imports(id);
        if imports_in + imports_out > 0 {
            parts.push(format!("imports {imports_in} in, {imports_out} out"));
        }
    }
    if let Some(commits) = facts.standing.hot(graph, id) {
        parts.push(format!("hot: {commits} commits in 90 days"));
    }
    let (callers, callees) = facts.calls(id);
    if node.callable || callers + callees > 0 {
        parts.extend(crate::cards::call_line(graph, facts, id));
    }
    match (&node.offered, &node.detail) {
        (Some(_), _) => parts.extend(crate::index::offered_lines(graph, id)),
        (None, Some(detail)) if node.kind.is_inside_file() => parts.push(detail.clone()),
        _ => {}
    }
    if node.incomplete {
        parts.push(match node.missing {
            0 => "possibly incomplete".to_string(),
            1 => "possibly incomplete (1 site)".to_string(),
            n => format!("possibly incomplete ({n} sites)"),
        });
    }
    parts.join("  ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::{Card, Form};
    use crate::graph::EdgeKind;
    use crate::layout::Rect;
    use std::collections::HashMap;

    fn placement(cards: &[(NodeId, Rect)]) -> Placement {
        let cards: Vec<Card> = cards
            .iter()
            .map(|&(id, rect)| Card {
                id,
                form: Form::Blip,
                rect,
                lines: Vec::new(),
            })
            .collect();
        let by_node: HashMap<NodeId, usize> =
            cards.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
        Placement {
            cards,
            by_node,
            ..Default::default()
        }
    }

    #[test]
    fn the_cursor_goes_to_the_nearest_card_in_a_direction() {
        let at = |x, y| Rect::new(x, y, 1, 1);
        let p = placement(&[
            (NodeId(1), at(10, 10)),
            (NodeId(2), at(20, 10)),
            (NodeId(3), at(14, 4)),
            (NodeId(4), at(2, 11)),
            (NodeId(5), at(30, 30)),
        ]);
        assert_eq!(nearest(&p, NodeId(1), Direction::Right), Some(NodeId(2)));
        assert_eq!(nearest(&p, NodeId(1), Direction::Up), Some(NodeId(3)));
        assert_eq!(nearest(&p, NodeId(1), Direction::Left), Some(NodeId(4)));
        assert_eq!(nearest(&p, NodeId(1), Direction::Down), Some(NodeId(5)));
        assert_eq!(nearest(&p, NodeId(5), Direction::Down), None);
    }

    #[test]
    fn groups_are_skipped_whole() {
        let mut graph = Graph::new("demo");
        let a1 = graph.file("a/1.rs", 10);
        let a2 = graph.file("a/2.rs", 10);
        let b1 = graph.file("b/1.rs", 10);
        let a = graph.find("a").unwrap();
        let b = graph.find("b").unwrap();
        let at = |x, y| Rect::new(x, y, 1, 1);
        let p = placement(&[
            (a1, at(10, 10)),
            (a2, at(14, 10)),
            (a, at(12, 13)),
            (b1, at(30, 10)),
            (b, at(34, 12)),
        ]);
        assert_eq!(nearest(&p, a1, Direction::Right), Some(a2));
        assert_eq!(next_group(&graph, &p, a1, Direction::Right), Some(b));
    }

    #[test]
    fn the_info_line_says_what_is_known() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 120);
        let b = graph.file("src/b.rs", 40);
        let run = graph.symbol(a, Kind::Member, "run", 12);
        graph.set_callable(run, true);
        graph.set_detail(run, Some("fn run()".into()));
        graph.set_missing(run, 3);
        graph.edge(a, b, EdgeKind::Imports, 2, false);
        graph.edge(run, b, EdgeKind::Calls, 1, false);
        let facts = Facts::new(&graph);
        assert_eq!(
            describe(&graph, &facts, a),
            "a.rs  src/a.rs  120 loc  imports 0 in, 1 out  0 callers, 1 callee"
        );
        assert_eq!(
            describe(&graph, &facts, run),
            "run ?  src/a.rs > run  12 loc  imports 0 in, 0 out  0 callers, 1 callee  fn run()  possibly incomplete (3 sites)"
                .replace("imports 0 in, 0 out  ", "")
        );
    }

    #[test]
    fn one_import_site_and_one_importer_are_singular() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 10);
        let b = graph.file("src/b.rs", 10);
        graph.set_sites(b, 1);
        graph.edge(a, b, EdgeKind::Imports, 1, false);
        let facts = Facts::new(&graph);
        assert!(describe(&graph, &facts, b).ends_with("1 import site, 1 importer"));
    }
}
