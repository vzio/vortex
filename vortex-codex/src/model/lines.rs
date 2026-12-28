//! Where in their files the ends of a relation meet: the lines of a call, an import, a reference.

use std::path::PathBuf;

use super::{EdgeKind, Load, Model, NodeId, Relation};

impl Model {
    /// Whether `id` is `of` or something in it.
    fn is_in(&self, id: NodeId, of: NodeId) -> bool {
        let mut at = Some(id);
        while let Some(id) = at {
            if id == of {
                return true;
            }
            at = self.node(id).parent;
        }
        false
    }

    /// The lines (from 0, sorted) in the file of `from` where it, or something in it, calls or
    /// imports `to`, or something in that.
    pub fn sites_of(&self, from: NodeId, to: NodeId, kind: EdgeKind) -> Vec<u32> {
        let edges = self.edges.iter().filter(|edge| {
            edge.kind == kind && self.is_in(edge.to, to) && self.is_in(edge.from, from)
        });
        let mut lines: Vec<u32> = edges.flat_map(|edge| edge.lines.iter().copied()).collect();
        lines.sort_unstable();
        lines.dedup();
        lines
    }

    /// The files and the lines (from 0) of the calls of the function `id` that are known.
    pub fn calls_told(&self, id: NodeId) -> Vec<(PathBuf, u32)> {
        let edges = self.edges.iter();
        let edges = edges.filter(|edge| edge.kind == EdgeKind::Calls && edge.to == id);
        let bound = edges.filter_map(|edge| {
            let path = self.root.join(self.path(self.file_of(edge.from)?));
            Some(edge.lines.iter().map(move |&line| (path.clone(), line)))
        });
        // those that wait for the symbols of their files
        let waiting = self.callers_pending.get(&id).into_iter().flatten();
        let waiting = waiting.flat_map(|caller| {
            let sites = caller.sites.iter();
            sites.map(|&(line, _)| (caller.path.clone(), line))
        });
        bound.flatten().chain(waiting).collect()
    }

    /// The lines (from 0, sorted) of the places in `node` that `relation` of `symbol` found: the
    /// ones its entry stands for.
    pub fn places_in(&self, symbol: NodeId, relation: Relation, node: NodeId) -> Vec<u32> {
        let related = self.related.get(&(symbol, relation));
        let places = related.into_iter().flat_map(|related| &related.places);
        let mut lines: Vec<u32> = places
            .filter(|place| self.bind(place) == Some(node))
            .map(|place| place.at.0)
            .collect();
        lines.sort_unstable();
        lines.dedup();
        lines
    }

    /// The files (at most `most`) whose symbols aren't known, that calls from and to `ids` or places
    /// of their relations are in: until they are, only the file can be told, and not what in it.
    pub fn files_untold(&self, ids: &[NodeId], most: usize) -> Vec<NodeId> {
        let untold = |file: &NodeId| {
            let state = self.files.get(file);
            state.is_some_and(|state| matches!(state.symbols, Load::NotAsked | Load::Loading))
        };
        let calls = self.edges.iter().filter(|edge| {
            edge.kind == EdgeKind::Calls && edge.to_at.is_some() && ids.contains(&edge.from)
        });
        let related = self.related.iter().filter(|((id, _), _)| ids.contains(id));
        let places = related.flat_map(|(_, related)| &related.places);
        let mut files: Vec<NodeId> = calls
            .map(|edge| edge.to)
            .chain(places.filter_map(|place| self.file(&place.path)))
            .filter(untold)
            .collect();
        files.sort();
        files.dedup();
        files.truncate(most);
        files
    }

    /// The functions (or the files) that are known to call `id`, but itself.
    pub fn callers_of(&self, id: NodeId) -> Vec<NodeId> {
        let edges = self.edges.iter();
        let edges = edges.filter(|edge| edge.kind == EdgeKind::Calls && edge.to == id);
        let mut callers: Vec<NodeId> = edges.map(|edge| edge.from).collect();
        callers.sort();
        callers.dedup();
        callers.retain(|&caller| caller != id && !self.node(caller).gone);
        callers
    }

    /// Whether something is known to call `id`.
    pub fn is_called(&self, id: NodeId) -> bool {
        let mut edges = self.edges.iter();
        edges.any(|edge| edge.kind == EdgeKind::Calls && edge.to == id)
    }

    /// Every place that `relation` of `symbol` found.
    pub fn places(&self, symbol: NodeId, relation: Relation) -> &[super::Place] {
        let related = self.related.get(&(symbol, relation));
        related.map_or(&[], |related| &related.places)
    }
}
