//! The model as the map's input: a graph of the nodes that are not gone and every edge.

use std::collections::{HashMap, HashSet};
use vortex_codex_layout::{Graph, NodeId as GraphId, Unasked};

use super::{EdgeKind, History, Incomplete, Load, Model, Nested, NodeId, NodeKind, Relation};

impl Model {
    /// The map's input: every node that isn't gone, and every edge, with ids mapped.
    pub fn graph(&self) -> (Graph, HashMap<NodeId, GraphId>) {
        let mut graph = Graph::new(&self.node(Self::ROOT).name);
        let mut ids = HashMap::new();
        ids.insert(Self::ROOT, Graph::ROOT);
        let unresolved = self.unresolved();
        self.add_to_graph(Self::ROOT, Graph::ROOT, &unresolved, &mut graph, &mut ids);
        for edge in &self.edges {
            let (Some(&from), Some(&to)) = (ids.get(&edge.from), ids.get(&edge.to)) else {
                continue;
            };
            graph.edge(from, to, edge.kind, edge.count, edge.incomplete.is_some());
            if let Some(&line) = edge.lines.first() {
                graph.at_line(from, to, edge.kind, line);
            }
        }
        self.related_to_graph(&mut graph, &ids);
        for (&from, list) in &self.coupled {
            let Some(&from_id) = ids.get(&from) else {
                continue;
            };
            graph.set_commits(from_id, self.commits.get(&from).copied().unwrap_or(0));
            for &(to, shared) in list {
                if let Some(&to) = ids.get(&to) {
                    graph.edge(from_id, to, EdgeKind::ChangesWith, shared, false);
                }
            }
        }
        self.recent_to_graph(&mut graph, &ids);
        (graph, ids)
    }

    /// How often files and folders changed lately, and when each file last did.
    fn recent_to_graph(&self, graph: &mut Graph, ids: &HashMap<NodeId, GraphId>) {
        for (id, &commits) in &self.recent {
            if let Some(&id) = ids.get(id) {
                graph.set_recent(id, commits);
            }
        }
        for (id, &time) in &self.touched {
            if let Some(&id) = ids.get(id) {
                graph.set_age(id, vortex_stdx::time::format_relative_time(time, 0));
            }
        }
        // what the walk didn't come to is older than it, when there is more: that much is known
        if let History::Done {
            walked, cut: true, ..
        } = self.history
        {
            for file in self.files().filter(|file| !self.touched.contains_key(file)) {
                if let Some(&id) = ids.get(&file) {
                    graph.set_age(id, format!("not in the last {walked} commits"));
                }
            }
        }
    }

    /// The edges of what symbols relate to, bound now (a place to the innermost symbol around
    /// it, or its file while its symbols aren't known): implementations and references into the
    /// symbol, definitions out of it (where they lead elsewhere).
    fn related_to_graph(&self, graph: &mut Graph, ids: &HashMap<NodeId, GraphId>) {
        let mut keys: Vec<&(NodeId, Relation)> = self.related.keys().collect();
        keys.sort();
        for key @ &(symbol, relation) in keys {
            let related = &self.related[key];
            let Some(&symbol_id) = ids.get(&symbol) else {
                continue;
            };
            let bound = related
                .places
                .iter()
                .filter_map(|place| Some((ids.get(&self.bind(place)?).copied()?, place.at.0)))
                .chain(
                    related
                        .outside
                        .iter()
                        .filter_map(|id| Some((ids.get(id).copied()?, 0))),
                );
            for (other, line) in bound {
                if other == symbol_id {
                    continue;
                }
                match relation {
                    Relation::Implementations => {
                        graph.edge(other, symbol_id, EdgeKind::Implements, 1, false)
                    }
                    Relation::References => {
                        graph.edge_at(other, symbol_id, EdgeKind::References, 1, line)
                    }
                    Relation::Life => {}
                    Relation::Named => graph.edge_at(other, symbol_id, EdgeKind::Named, 1, line),
                    Relation::Definition => {
                        graph.edge(symbol_id, other, EdgeKind::Definition, 1, false)
                    }
                    Relation::TypeDefinition => {
                        graph.edge(symbol_id, other, EdgeKind::TypeDefinition, 1, false)
                    }
                }
            }
        }
    }

    /// The languages with a file whose imports are not all resolved.
    fn unresolved(&self) -> HashSet<&str> {
        self.files()
            .filter_map(|file| match &self.node(file).kind {
                NodeKind::File {
                    language: Some(language),
                    code: true,
                } => Some((file, language.as_str())),
                _ => None,
            })
            .filter(|&(file, _)| {
                let resolved = self
                    .state(file)
                    .is_some_and(|state| matches!(state.imports, Load::Ready { .. }));
                self.node(file).sites != Some(0) && !resolved
            })
            .map(|(_, language)| language)
            .collect()
    }

    /// What no server has answered of `id`.
    fn unasked(&self, id: NodeId, unresolved: &HashSet<&str>) -> Unasked {
        match &self.node(id).kind {
            NodeKind::Member { callable: true } => Unasked {
                callers: !self.callers_known(id),
                callees: !self.calls_known(id),
                importers: false,
            },
            NodeKind::File {
                language: Some(language),
                ..
            } => Unasked {
                importers: unresolved.contains(language.as_str()),
                ..Unasked::default()
            },
            _ => Unasked::default(),
        }
    }

    /// Adds the children of `id` under `parent`, the graph's node of `id` (or of the type it is
    /// folded into). Two foldings make a file's map show its code rather than its data:
    ///
    /// - a type's fields (members that are neither callable nor containers) are not nodes: the
    ///   type's detail counts them, and edges to them go to the type;
    /// - a container named after a sibling type as a whole word (`impl Ctx`, `impl Shape for
    ///   Circle`: the last such word) has its members under that type, as the API browser does.
    fn add_to_graph(
        &self,
        id: NodeId,
        parent: GraphId,
        unresolved: &HashSet<&str>,
        graph: &mut Graph,
        ids: &mut HashMap<NodeId, GraphId>,
    ) {
        let children: Vec<NodeId> = self
            .node(id)
            .children
            .iter()
            .copied()
            .filter(|&child| !self.node(child).gone)
            .collect();
        let types: Vec<(NodeId, &str)> = children
            .iter()
            .filter(|&&child| matches!(self.node(child).kind, NodeKind::Type))
            .map(|&child| (child, self.node(child).name.as_str()))
            .collect();
        let folded_into = |child: NodeId| -> Option<NodeId> {
            let node = self.node(child);
            if !matches!(node.kind, NodeKind::Type)
                || types.iter().any(|t| t.0 != child && t.1 == node.name)
            {
                return None;
            }
            node.name
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .find_map(|word| {
                    types
                        .iter()
                        .find(|(other, name)| *other != child && *name == word)
                        .map(|(other, _)| *other)
                })
        };
        let is_field = |child: NodeId| {
            let node = self.node(child);
            matches!(self.node(id).kind, NodeKind::Type)
                && matches!(node.kind, NodeKind::Member { callable: false })
                && node.children.iter().all(|&c| self.node(c).gone)
        };
        let mut fields = 0;
        let mut folded = Vec::new();
        for &child in &children {
            let node = self.node(child);
            if is_field(child) {
                fields += 1;
                ids.insert(child, parent);
                continue;
            }
            if let Some(target) = folded_into(child) {
                folded.push((child, target));
                continue;
            }
            let new = match &node.kind {
                NodeKind::Folder => graph.folder(&self.path(child).to_string_lossy()),
                NodeKind::File { .. } => {
                    graph.file(&self.path(child).to_string_lossy(), node.lines)
                }
                NodeKind::Dependency => graph.dependency(&node.name),
                kind @ (NodeKind::Type | NodeKind::Member { .. }) => {
                    graph.symbol(parent, kind.graph(), &node.name, node.lines)
                }
                NodeKind::Repo => continue,
            };
            match node.incomplete {
                Some(Incomplete::Unresolved { sites }) => graph.set_missing(new, sites),
                other => graph.set_incomplete(new, other.is_some()),
            }
            graph.set_detail(new, node.detail.clone());
            graph.set_branches(new, node.branches);
            graph.set_public(new, node.public);
            graph.set_bytes(new, node.bytes);
            graph.set_tests(new, node.tests);
            graph.set_sites(new, node.sites.unwrap_or(0));
            graph.set_entry(new, node.entry);
            graph.set_callable(
                new,
                matches!(node.kind, NodeKind::Member { callable: true }),
            );
            graph.set_unasked(new, self.unasked(child, unresolved));
            graph.set_unscanned(new, node.nested == Nested::Unscanned);
            graph.set_interface(new, node.interface);
            graph.set_what(new, node.what);
            graph.set_aside(new, node.aside || self.generated.contains(&child));
            ids.insert(child, new);
            self.add_to_graph(child, new, unresolved, graph, ids);
        }
        for (child, target) in folded {
            let Some(&into) = ids.get(&target) else {
                continue;
            };
            ids.insert(child, into);
            self.add_to_graph(child, into, unresolved, graph, ids);
        }
        if fields > 0 && parent != Graph::ROOT {
            let fields = if fields == 1 {
                "1 field".to_string()
            } else {
                format!("{fields} fields")
            };
            let detail = match &graph.node(parent).detail {
                Some(detail) => format!("{detail} ({fields})"),
                None => fields,
            };
            graph.set_detail(parent, Some(detail));
        }
    }
}
