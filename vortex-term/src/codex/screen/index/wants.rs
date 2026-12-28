//! What the Index needs asked of the language servers, for what it shows.

use std::path::PathBuf;

use vortex_codex::model::{Model, NodeId, NodeKind, Relation};
use vortex_codex_layout::NodeId as GraphId;

use super::super::Codex;
use crate::codex::session::{Map, Session, Wants};

/// The most files whose symbols are asked for to tell what the places in them are in.
const FILES: usize = 40;

impl Codex {
    /// The Bibliography's relations of `id` to ask: references of any symbol of the
    /// repository, its definition, the type definition of a field or a constant, the
    /// implementations of a trait or an interface (or of one of its methods).
    fn relations_of(model: &Model, id: NodeId) -> Vec<(NodeId, Relation)> {
        let node = model.node(id);
        let symbol = matches!(node.kind, NodeKind::Type | NodeKind::Member { .. });
        let in_file = model
            .file_of(id)
            .is_some_and(|file| matches!(model.node(file).kind, NodeKind::File { code: true, .. }));
        if !symbol || !in_file || node.gone {
            return Vec::new();
        }
        let interface = node.interface
            || (matches!(node.kind, NodeKind::Member { .. })
                && node
                    .parent
                    .is_some_and(|parent| model.node(parent).interface));
        let mut relations = Vec::new();
        if interface {
            relations.push(Relation::Implementations);
        }
        relations.push(Relation::Definition);
        if matches!(node.kind, NodeKind::Member { callable: false }) {
            relations.push(Relation::TypeDefinition);
        }
        relations.push(Relation::References);
        relations
            .into_iter()
            .map(|relation| (id, relation))
            .collect()
    }

    /// What the Index needs asked, of the page that is open and nothing under the cursor (moving
    /// through a list asks nobody anything): the symbols of its file; of a function its callers
    /// and calls, and the calls that have its name; its relations. And the imports of every file
    /// (their importers weigh), those under the focus first.
    pub(super) fn index_wants(&self, session: &Session, map: &Map, model: &Model) -> Wants {
        let is_code = |id: NodeId| matches!(model.node(id).kind, NodeKind::File { code: true, .. });
        let focus = self.place.focus;
        let file = model.file_of(focus).filter(|&id| is_code(id));
        let mut wants = Wants {
            symbols: file.into_iter().collect(),
            ..Wants::default()
        };
        // (a type that the map doesn't have yet is asked about with the next one)
        let functions = Self::functions_of(map, model, focus).unwrap_or_default();
        // (its life tells who calls and names it)
        let lives = session.tells_life(model, focus);
        let functions = if lives { Vec::new() } else { functions };
        let mut told = functions.clone();
        told.push(focus);
        wants.symbols.extend(model.files_untold(&told, FILES));
        wants.calls = functions.clone();
        wants.callers = functions;
        wants.related = Self::relations_of(model, focus);
        if lives {
            wants
                .related
                .retain(|(_, relation)| *relation != Relation::References);
        }
        // (also where it couldn't be told: the file may be changed meanwhile)
        if session.asks_life(model, focus) {
            wants.related.push((focus, Relation::Life));
        }
        if matches!(model.node(focus).kind, NodeKind::Member { callable: true }) {
            wants.related.push((focus, Relation::Named));
        }
        if session.tells_steps(model, focus) {
            self.step_wants(&mut wants);
        }
        let under = |folder: NodeId| model.root.join(model.path(folder));
        let focus_path = under(focus);
        let mut files: Vec<(bool, PathBuf, NodeId)> = model
            .files()
            .filter(|&id| is_code(id))
            .map(|id| {
                let path = model.root.join(model.path(id));
                (!path.starts_with(&focus_path), path, id)
            })
            .collect();
        files.sort();
        wants.imports = files.into_iter().map(|(_, _, id)| id).collect();
        wants
    }

    /// The function `id`, or the functions of a type (wherever its code stands in the file);
    /// `None` as long as the map doesn't have the type: that isn't a type without any.
    pub(super) fn functions_of(map: &Map, model: &Model, id: NodeId) -> Option<Vec<NodeId>> {
        match model.node(id).kind {
            NodeKind::Member { callable: true } => return Some(vec![id]),
            NodeKind::Type => {}
            _ => return Some(Vec::new()),
        }
        let mut functions = Vec::new();
        let mut stack: Vec<GraphId> = vec![*map.to_graph.get(&id)?];
        while let Some(at) = stack.pop() {
            let Some(&of) = map.to_model.get(&at) else {
                continue;
            };
            match model.node(of).kind {
                _ if model.node(of).gone => {}
                NodeKind::Member { callable: true } => functions.push(of),
                NodeKind::Type => stack.extend(map.graph.node(at).children.iter().rev()),
                _ => {}
            }
        }
        Some(functions)
    }
}
