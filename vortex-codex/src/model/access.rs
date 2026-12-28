//! What the model answers: what is known of a node, lookups by path, and the small setters.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::{
    Edge, EdgeKey, FileState, History, Load, Model, Node, NodeId, NodeKind, PartPlace, Place,
    Related, RelatedState, Relation, Stamp,
};

impl Model {
    /// Whether the calls of the function `id` are known.
    pub fn calls_known(&self, id: NodeId) -> bool {
        self.calls_known.contains(&id)
    }

    /// Whether asking the calls of `id` failed (until a file changes).
    pub fn calls_failed(&self, id: NodeId) -> bool {
        self.calls_failed.contains(&id)
    }

    /// Whether the calls of `id` were asked, and answered or not.
    pub fn calls_answered(&self, id: NodeId) -> bool {
        self.calls_known(id) || self.calls_failed(id)
    }

    /// Counts the times answers were dropped to be asked again: what was asked in an earlier round
    /// may be asked once more.
    pub fn round(&self) -> u64 {
        self.round
    }

    /// Whether the callers of the function `id` are known: answered, and each caller bound to
    /// its function (its file's symbols known).
    pub fn callers_known(&self, id: NodeId) -> bool {
        self.callers_known.contains(&id) && !self.callers_pending.contains_key(&id)
    }

    /// Whether asking the callers of `id` failed (until a file changes).
    pub fn callers_failed(&self, id: NodeId) -> bool {
        self.callers_failed.contains(&id)
    }

    /// Whether the callers of `id` were answered (some may wait for their files' symbols).
    pub fn callers_answered(&self, id: NodeId) -> bool {
        self.callers_known.contains(&id) || self.callers_failed.contains(&id)
    }

    /// The files whose symbols answered callers wait for, to be bound to their functions.
    pub fn callers_waiting(&self) -> Vec<NodeId> {
        let mut files: Vec<NodeId> = self
            .callers_pending
            .values()
            .flatten()
            .filter_map(|caller| self.file(&caller.path))
            .collect();
        files.sort();
        files.dedup();
        files
    }

    /// Where the answer of `relation` for the symbol `id` is.
    pub fn related_state(&self, id: NodeId, relation: Relation) -> RelatedState {
        match self.related.get(&(id, relation)) {
            None => RelatedState::NotAsked,
            Some(Related {
                failed: Some(error),
                ..
            }) => RelatedState::Failed(error.clone()),
            Some(related) if related.done => RelatedState::Ready,
            Some(related) => RelatedState::Loading {
                count: related.places.len() + related.outside.len(),
            },
        }
    }

    /// Marks `relation` of the symbol `id` asked for.
    pub fn ask_related(&mut self, id: NodeId, relation: Relation) {
        self.related.entry((id, relation)).or_default();
    }

    /// Forgets `relation` of `id` when it was asked and not all answered (its request was
    /// dropped): it is asked again when shown.
    pub fn drop_related(&mut self, id: NodeId, relation: Relation) {
        if self
            .related
            .get(&(id, relation))
            .is_some_and(|related| !related.done)
        {
            self.related.remove(&(id, relation));
        }
    }

    /// The node a place in the repository is in: the innermost symbol around it when its file's
    /// symbols are known, else the file.
    pub fn bind(&self, place: &Place) -> Option<NodeId> {
        let file = self.file(&place.path)?;
        Some(self.symbol_at(file, place.at).unwrap_or(file))
    }

    /// What `relation` leads to from the symbol `id`, each once, without itself.
    pub fn related_to(&self, id: NodeId, relation: Relation) -> Vec<NodeId> {
        let Some(related) = self.related.get(&(id, relation)) else {
            return Vec::new();
        };
        let places = related.places.iter().filter_map(|place| self.bind(place));
        let mut nodes = Vec::new();
        for node in places.chain(related.outside.iter().copied()) {
            if node != id && !nodes.contains(&node) {
                nodes.push(node);
            }
        }
        nodes
    }

    /// The first reference to `target` inside `node` (the node a References entry stands for),
    /// to open the editor there.
    pub fn reference_in(&self, target: NodeId, node: NodeId) -> Option<&Place> {
        self.related
            .get(&(target, Relation::References))?
            .places
            .iter()
            .filter(|place| self.bind(place) == Some(node))
            .min_by_key(|place| place.at)
    }

    /// The package outside the repository called `name`: its whole name, else the one that `name`
    /// says without the version, or as an import does (`host.org/some/package`).
    pub fn package(&self, name: &str) -> Option<NodeId> {
        if let Some(&id) = self.dependencies.get(name) {
            return Some(id);
        }
        let named = |package: &str| {
            let plain = without_version(package);
            let begins = |whole: &str, part: &str| {
                let rest = whole.strip_prefix(part);
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            };
            let ends = name.strip_suffix(plain);
            begins(plain, name) || ends.is_some_and(|before| before.ends_with('/'))
        };
        let mut found = self.dependencies.iter().filter(|(name, _)| named(name));
        // several (versions of one): the name doesn't say which
        let (_, &id) = found.next()?;
        found.next().is_none().then_some(id)
    }

    /// The names of the packages outside the repository known so far, sorted.
    pub fn packages(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.dependencies.keys().map(String::as_str).collect();
        names.sort_unstable();
        names
    }

    /// Where to ask for the docs of the used part `part` of a package.
    pub fn part_place(&self, part: NodeId) -> Option<&PartPlace> {
        self.part_places.get(&part)
    }

    /// The walk of the history for change coupling.
    pub fn history(&self) -> &History {
        &self.history
    }

    pub fn set_history(&mut self, history: History) {
        self.history = history;
    }

    /// The result of the walk of the history, its paths relative to `workdir` (the repository's
    /// working tree): files outside the model's root, or gone, are left out.
    pub fn set_coupling(&mut self, coupling: &crate::coupling::Coupling, workdir: &Path) {
        let mut coupled = HashMap::new();
        let mut commits = HashMap::new();
        let id = |path: &Path| self.file(&workdir.join(path));
        for (path, list) in &coupling.coupled {
            let Some(from) = id(path) else {
                continue;
            };
            let to: Vec<(NodeId, u32)> = list
                .iter()
                .filter_map(|(path, shared)| Some((id(path)?, *shared)))
                .collect();
            if to.is_empty() {
                continue;
            }
            coupled.insert(from, to);
            if let Some(&count) = coupling.commits.get(path) {
                commits.insert(from, count);
            }
        }
        self.coupled = coupled;
        self.commits = commits;
    }

    /// What the walk of the history counted, its paths relative to `workdir`.
    pub fn set_recent(&mut self, recent: &crate::recent::Recent, workdir: &Path) {
        fn known<T: Copy>(
            model: &Model,
            counts: &HashMap<PathBuf, T>,
            workdir: &Path,
        ) -> HashMap<NodeId, T> {
            let counts = counts.iter();
            counts
                .filter_map(|(path, &count)| Some((model.find(&workdir.join(path))?, count)))
                .collect()
        }
        self.recent = known(self, &recent.commits, workdir);
        self.touched = known(self, &recent.touched, workdir);
    }

    /// The symbols of a file, depth first, in their order in the file.
    pub fn symbols(&self, file: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        self.descendants(file, &mut out);
        out.retain(|&id| !self.node(id).gone);
        out
    }

    /// Forgets what was asked and not answered (the task that would answer is gone): it is
    /// asked again next time. What was answered stays.
    pub fn reset_loading(&mut self) {
        self.related.retain(|_, related| related.done);
        self.reset_offers();
        for state in self.files.values_mut() {
            for load in [&mut state.symbols, &mut state.imports, &mut state.calls] {
                if *load == Load::Loading {
                    *load = Load::NotAsked;
                }
            }
        }
    }

    /// Roughly the bytes the model holds, for the record of what Codex costs.
    pub fn memory(&self) -> usize {
        use std::mem::size_of;
        let nodes: usize = self
            .nodes
            .iter()
            .map(|node| {
                size_of::<Node>()
                    + node.name.capacity()
                    + node.children.capacity() * size_of::<NodeId>()
                    + node.detail.as_ref().map_or(0, String::capacity)
            })
            .sum();
        let edges: usize = self
            .edges
            .iter()
            .map(|edge| size_of::<Edge>() + edge.to_symbol.as_ref().map_or(0, String::capacity))
            .sum();
        let paths: usize = self
            .by_path
            .keys()
            .map(|path| path.as_os_str().len() + size_of::<PathBuf>() + size_of::<NodeId>())
            .sum();
        let edge_index = self
            .edge_index
            .as_ref()
            .map_or(0, |index| index.capacity() * size_of::<(EdgeKey, usize)>());
        nodes
            + edges
            + edge_index
            + paths
            + self.files.len() * (size_of::<NodeId>() + size_of::<FileState>())
            + self.stamps.len() * (size_of::<NodeId>() + size_of::<Stamp>())
    }

    /// The folder or file at `path` (under the root, or relative to it); the root for the
    /// root itself.
    pub fn find(&self, path: &Path) -> Option<NodeId> {
        let relative = self.relative(path);
        if relative.as_os_str().is_empty() {
            return Some(Self::ROOT);
        }
        self.by_path
            .get(relative)
            .copied()
            .filter(|&id| !self.nodes[id.index()].gone)
    }

    pub fn file(&self, path: &Path) -> Option<NodeId> {
        self.by_path
            .get(self.relative(path))
            .copied()
            .filter(|&id| !self.nodes[id.index()].gone)
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }

    pub fn state(&self, file: NodeId) -> Option<&FileState> {
        self.files.get(&file)
    }

    /// The path of a file or folder, relative to the root.
    pub fn path(&self, id: NodeId) -> PathBuf {
        let mut parts = Vec::new();
        let mut at = Some(id);
        while let Some(node) = at {
            if node == Self::ROOT {
                break;
            }
            let n = self.node(node);
            if !n.kind.is_symbol() {
                parts.push(n.name.clone());
            }
            at = n.parent;
        }
        parts.reverse();
        parts.iter().collect()
    }

    /// A symbol's path in its file (`Type > method`).
    pub fn symbol_path(&self, id: NodeId) -> Option<String> {
        let mut names = Vec::new();
        let mut at = id;
        while self.node(at).kind.is_symbol() {
            names.push(self.node(at).name.clone());
            at = self.node(at).parent?;
        }
        if names.is_empty() {
            return None;
        }
        names.reverse();
        Some(names.join(" > "))
    }

    pub fn file_of(&self, id: NodeId) -> Option<NodeId> {
        let mut at = Some(id);
        while let Some(node) = at {
            if matches!(self.node(node).kind, NodeKind::File { .. }) {
                return Some(node);
            }
            at = self.node(node).parent;
        }
        None
    }

    pub fn edges(&self) -> impl Iterator<Item = &Edge> {
        self.edges.iter()
    }

    pub fn files(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| matches!(node.kind, NodeKind::File { .. }) && !node.gone)
            .map(|(index, _)| NodeId(index as u32))
    }
}

/// A package's name without the version of its folder: `some/package@v1.2`, `package-0.3.1`.
fn without_version(name: &str) -> &str {
    let at = |separator: char| {
        let (before, version) = name.rsplit_once(separator)?;
        let digit = version.trim_start_matches('v').chars().next()?;
        (!before.is_empty() && digit.is_ascii_digit()).then_some(before)
    };
    at('@').or_else(|| at('-')).unwrap_or(name)
}
