//! Finding a node by its name, for `s`.

use vortex_codex_layout::{Graph, NodeId as GraphId};

/// The nodes matching `query` (lowercase), best first.
pub(super) fn ranked(graph: &Graph, query: &str) -> Vec<GraphId> {
    let mut found: Vec<(u8, std::cmp::Reverse<u64>, usize, GraphId)> = graph
        .nodes()
        // what packages offer is known only where it was looked at
        .filter(|(id, _)| !graph.is_apart(*id))
        .filter_map(|(id, node)| {
            let name = node.name.to_lowercase();
            // `render` is exactly `render.rs` too
            let stem = name
                .rsplit_once('.')
                .map_or(name.as_str(), |(stem, _)| stem);
            let rank = if name == query || stem == query {
                0
            } else if name.starts_with(query) {
                1
            } else if name.contains(query) {
                2
            } else {
                return None;
            };
            Some((
                rank,
                std::cmp::Reverse(graph.total_lines(id)),
                graph.path(id).len(),
                id,
            ))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, _, _, id)| id).collect()
}

/// The best node for `query`.
pub(super) fn find(graph: &Graph, query: &str) -> Option<GraphId> {
    ranked(graph, &query.to_lowercase()).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_found_exact_first_then_by_start_then_inside() {
        let mut graph = Graph::new("demo");
        graph.file("src/render.rs", 100);
        graph.file("src/renderer.rs", 300);
        graph.file("src/prerender.rs", 900);
        let names = |query: &str| -> Vec<String> {
            ranked(&graph, query)
                .into_iter()
                .map(|id| graph.node(id).name.clone())
                .collect()
        };
        assert_eq!(
            names("render"),
            vec!["render.rs", "renderer.rs", "prerender.rs"]
        );
        assert_eq!(names("render.rs"), vec!["render.rs", "prerender.rs"]);
        assert_eq!(find(&graph, "PRERENDER"), graph.find("src/prerender.rs"));
    }
}
