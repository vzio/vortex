//! Where in their files the ends of a relation meet: the lines of a call, an import, a reference.

use super::{EdgeKind, Model, NodeId, Relation};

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
