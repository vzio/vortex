//! The lives of types, fields and variables ([`vortex_codex::life`]) that were told, and what their
//! telling needs of the session.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use vortex_codex::model::{Model, NodeId, NodeKind};

use super::Session;
use crate::codex::gather::life::Told;

/// How many are kept.
const KEPT: usize = 64;

/// Whose life it is: the symbol's file, and its path in it. A symbol told again, by its server after
/// tree-sitter, is another node, and the same thing.
pub type Of = (NodeId, String);

/// The names that more than one type has, and of how many files' names they were counted.
#[derive(Default)]
pub(super) struct Twins(Option<(usize, Arc<HashSet<Box<str>>>)>);

impl Session {
    /// What is told of `id`, so far.
    pub fn life(&self, of: &Of) -> Option<&Told> {
        let mut lives = self.lives.iter().rev();
        lives.find(|(known, _)| known == of).map(|(_, told)| told)
    }

    /// Whether the life of `id`, a type, a field or a variable, is told: its language says what is
    /// done with it, and its declaration could be read.
    pub fn tells_life(&self, model: &Model, id: NodeId) -> bool {
        let told = || {
            let of = (model.file_of(id)?, model.symbol_path(id)?);
            self.life(&of)
        };
        self.asks_life(model, id) && !told().is_some_and(|told| told.is_unread)
    }

    /// Whether the life of `id` is asked for.
    pub fn asks_life(&self, model: &Model, id: NodeId) -> bool {
        let node = model.node(id);
        let is_one = matches!(
            node.kind,
            NodeKind::Type | NodeKind::Member { callable: false }
        );
        let file = model.file_of(id).filter(|_| is_one && !node.gone);
        let Some(file) = file else {
            return false;
        };
        let Some(loader) = &self.loader else {
            return false;
        };
        let language = loader.language_for_filename(&model.path(file));
        language.is_some_and(|language| loader.lives_query(language).is_some())
    }

    pub(super) fn told(&mut self, file: &Path, generation: u64, at: (u32, u32), mut told: Told) {
        let model = self.model.as_ref();
        let Some(id) = model.and_then(|model| {
            let file = model.file(file)?;
            let state = model.state(file)?;
            let current = state.generation == generation;
            let id = model.symbol_at(file, at).filter(|_| current)?;
            Some((file, model.symbol_path(id)?))
        }) else {
            return;
        };
        let known = self.lives.iter().position(|(of, _)| *of == id);
        if let Some(known) = known.map(|at| self.lives.remove(at).1) {
            // (told again: the whole one stays until this one is whole)
            if told.asking.is_some() && known.is_whole {
                told = Told {
                    asking: told.asking,
                    ..known
                };
            }
        }
        if self.lives.len() >= KEPT {
            self.lives.remove(0);
        }
        self.lives.push((id, told));
    }

    /// The names that more than one type has, counted again when more was read.
    pub(super) fn twins(&mut self) -> Arc<HashSet<Box<str>>> {
        let read = self.names.len();
        if let Some((of, twins)) = &self.twins.0 {
            if *of == read {
                return twins.clone();
            }
        }
        let (mut once, mut twins) = (HashSet::new(), HashSet::new());
        for name in self.names.values().flat_map(|names| names.iter()) {
            if name.what.has_members() && !name.test && !once.insert(&name.name) {
                twins.insert(name.name.clone());
            }
        }
        let twins = Arc::new(twins);
        self.twins.0 = Some((read, twins.clone()));
        twins
    }
}
