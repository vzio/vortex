//! What the Index needs asked of the language servers, for what it shows.

use std::collections::HashSet;
use std::path::PathBuf;

use vortex_codex::model::{Model, NodeId, NodeKind, Relation};
use vortex_codex_layout::index::Role;
use vortex_codex_layout::NodeId as GraphId;

use super::super::Codex;
use crate::codex::session::{Map, Wants};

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

    /// What the Index needs asked: the symbols of the focus's file and of the files the columns
    /// show (the middle column's first), the callers and calls of the functions shown (the
    /// focus's, the cursor's, then the middle column's nearest the cursor), and the imports of
    /// the files under the cursor, then under the focus, then the rest (their importers weigh).
    pub(super) fn index_wants(&self, map: &Map, model: &Model) -> Wants {
        let Some((_, _, index)) = &self.index else {
            return Wants::default();
        };
        let to_model = |id: GraphId| map.to_model.get(&id).copied();
        let is_code = |id: NodeId| matches!(model.node(id).kind, NodeKind::File { code: true, .. });
        let cursor = Self::alive(model, self.place.cursor);
        let focus_file = model.file_of(self.place.focus);
        let mut wants = Wants::default();
        let push = |wants: &mut Wants, id: NodeId| {
            // a symbol shown needs its file's symbols (a caller binds to them)
            let file = model.file_of(id).unwrap_or(id);
            if is_code(file) && !wants.symbols.contains(&file) {
                wants.symbols.push(file);
            }
        };
        if let Some(file) = focus_file {
            push(&mut wants, file);
        }
        push(&mut wants, cursor);
        for role in [Role::Middle, Role::Right, Role::Crumbs] {
            if let Some(column) = index.column(role) {
                for (_, id) in column.shown_items() {
                    if let Some(id) = to_model(id) {
                        push(&mut wants, id);
                    }
                }
            }
        }
        // the functions: the focus's (its callers and callees are the middle column), the
        // cursor's (the right column), then the middle column's nearest the cursor
        let functions_of = |id: NodeId| -> Vec<NodeId> {
            let mut out = Vec::new();
            let mut stack = vec![id];
            while let Some(id) = stack.pop() {
                let node = model.node(id);
                if node.gone {
                    continue;
                }
                match node.kind {
                    NodeKind::Member { callable: true } => out.push(id),
                    NodeKind::Type => stack.extend(node.children.iter().rev().copied()),
                    _ => {}
                }
            }
            out
        };
        let mut functions: Vec<NodeId> = Vec::new();
        let mut seen: HashSet<NodeId> = HashSet::new();
        let mut add = |functions: &mut Vec<NodeId>, id: NodeId| {
            functions.extend(functions_of(id).into_iter().filter(|&f| seen.insert(f)));
        };
        // a function's callers and callees are the column; a type's methods come after the ones
        // around the cursor
        let of_focus = functions_of(self.place.focus);
        if of_focus.len() == 1 {
            add(&mut functions, self.place.focus);
        }
        add(&mut functions, cursor);
        if let Some(column) = index.middle() {
            let at = column.marked.unwrap_or(0);
            let mut shown: Vec<(usize, GraphId)> = column
                .shown
                .clone()
                .filter_map(|entry| Some((entry.abs_diff(at), column.item(entry)?.1)))
                .collect();
            shown.sort();
            for (_, id) in shown {
                if let Some(id) = to_model(id) {
                    add(&mut functions, id);
                }
            }
        }
        let at = of_focus.iter().position(|&f| f == cursor).unwrap_or(0);
        let mut rest: Vec<(usize, NodeId)> = of_focus.into_iter().enumerate().collect();
        rest.sort_by_key(|&(i, _)| i.abs_diff(at));
        for (_, function) in rest {
            add(&mut functions, function);
        }
        wants.calls = functions.clone();
        wants.callers = functions;
        // the Bibliography's relations: the focus's (the middle column), the cursor's (the
        // right column)
        for id in [self.place.focus, cursor] {
            for related in Self::relations_of(model, id) {
                if !wants.related.contains(&related) {
                    wants.related.push(related);
                }
            }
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
