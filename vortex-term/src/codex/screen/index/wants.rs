//! What the Index needs asked of the language servers, for what it shows.

use std::path::PathBuf;

use vortex_codex::model::{Model, NodeId, NodeKind, Relation};

use super::super::Codex;
use crate::codex::session::Wants;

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
    /// (their importers weigh), those under the cursor first, then those under the focus.
    pub(super) fn index_wants(&self, model: &Model) -> Wants {
        let is_code = |id: NodeId| matches!(model.node(id).kind, NodeKind::File { code: true, .. });
        let cursor = Self::alive(model, self.place.cursor);
        let focus = self.place.focus;
        let mut wants = Wants::default();
        wants.symbols = model
            .file_of(focus)
            .filter(|&id| is_code(id))
            .into_iter()
            .collect();
        // the function, or a type's
        let mut functions = Vec::new();
        let mut stack = vec![focus];
        while let Some(id) = stack.pop() {
            let node = model.node(id);
            match node.kind {
                _ if node.gone => {}
                NodeKind::Member { callable: true } => functions.push(id),
                NodeKind::Type => stack.extend(node.children.iter().rev().copied()),
                _ => {}
            }
        }
        wants.calls = functions.clone();
        wants.callers = functions;
        wants.related = Self::relations_of(model, focus);
        if matches!(model.node(focus).kind, NodeKind::Member { callable: true }) {
            wants.related.push((focus, Relation::Named));
        }
        let under = |folder: NodeId| model.root.join(model.path(folder));
        let (cursor_path, focus_path) = (under(cursor), under(self.place.focus));
        let mut files: Vec<(u8, PathBuf, NodeId)> = model
            .files()
            .filter(|&id| is_code(id))
            .map(|id| {
                let path = model.root.join(model.path(id));
                let rank = if path.starts_with(&cursor_path) {
                    0
                } else if path.starts_with(&focus_path) {
                    1
                } else {
                    2
                };
                (rank, path, id)
            })
            .collect();
        files.sort();
        wants.imports = files.into_iter().map(|(_, _, id)| id).collect();
        wants
    }
}
