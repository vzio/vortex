//! Applying updates: requests and their generations, resolving imports and calls, edges,
//! symbols and the invalidation of a file.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::{
    Asked, Changed, Edge, EdgeKind, FileState, Found, Incomplete, Load, Model, NodeId, NodeKind,
    Part, PartPlace, Place, Related, Request, Source, Symbol, Target, Update, Why,
};

impl Model {
    /// Marks `request` of `file` as asked for, and gives the generation its answer must carry.
    pub fn ask(&mut self, file: NodeId, request: Request) -> u64 {
        let state = self.files.entry(file).or_default();
        match request {
            Request::Symbols => state.symbols = Load::Loading,
            Request::Imports => state.imports = Load::Loading,
            Request::Calls => state.calls = Load::Loading,
            // asked function by function: nothing per file
            Request::Callers => {}
        }
        state.generation
    }

    /// What no server answered is to be asked again: symbols, imports, calls, callers, relations.
    pub fn forget_failures(&mut self) {
        for state in self.files.values_mut() {
            for load in [&mut state.symbols, &mut state.imports, &mut state.calls] {
                if matches!(load, Load::Failed(_)) {
                    *load = Load::NotAsked;
                }
            }
        }
        self.callers_failed.clear();
        self.calls_failed.clear();
        self.related.retain(|_, related| related.failed.is_none());
        self.round += 1;
    }

    /// What no server answered about `ids` is to be asked again; a file's, or a package's, with
    /// what is in it. Returns whether there was any.
    pub fn forget_failures_of(&mut self, ids: &[NodeId]) -> bool {
        let mut nodes: HashSet<NodeId> = ids.iter().copied().collect();
        for &id in ids {
            let file = self
                .file_of(id)
                .filter(|file| self.files.contains_key(file));
            if let Some(state) = file.and_then(|file| self.files.get(&file)) {
                let loads = [&state.symbols, &state.imports, &state.calls];
                if loads.iter().any(|load| matches!(load, Load::Failed(_))) {
                    nodes.extend(file);
                }
            }
            let mut within = Vec::new();
            // (a folder's files are asked for where they are shown)
            if self.file_of(id).is_some() {
                self.descendants(id, &mut within);
            }
            nodes.extend(within);
        }
        let mut any = false;
        for id in &nodes {
            if let Some(state) = self.files.get_mut(id) {
                for load in [&mut state.symbols, &mut state.imports, &mut state.calls] {
                    if matches!(load, Load::Failed(_)) {
                        *load = Load::NotAsked;
                        any = true;
                    }
                }
            }
            any |= self.callers_failed.remove(id);
            any |= self.calls_failed.remove(id);
            any |= self.forget_failed_offers(*id);
        }
        let asked = self.related.len();
        self.related
            .retain(|(id, _), related| related.failed.is_none() || !nodes.contains(id));
        any |= self.related.len() < asked;
        self.round += u64::from(any);
        any
    }

    /// The symbols of `file` are to be asked again; those it has stay until the answer.
    pub fn forget_symbols(&mut self, file: NodeId) {
        self.set_load(file, Request::Symbols, Load::NotAsked);
    }

    /// What was answered about `files` is to be asked again: their server hadn't loaded the
    /// workspace yet. Answers on their way count for nothing; the symbols they have stay until the
    /// next answer.
    pub fn forget_answers(&mut self, files: &HashSet<NodeId>) {
        let mut nodes = files.clone();
        for &file in files {
            let mut symbols = Vec::new();
            self.descendants(file, &mut symbols);
            nodes.extend(symbols);
            let state = self.files.entry(file).or_default();
            *state = FileState {
                generation: state.generation + 1,
                ..FileState::default()
            };
        }
        self.edge_index = None;
        self.edges.retain(|edge| !nodes.contains(&edge.from));
        for id in &nodes {
            self.nodes[id.index()].incomplete = None;
            self.callers_pending.remove(id);
        }
        let known = [&mut self.calls_known, &mut self.callers_known];
        let failed = [&mut self.calls_failed, &mut self.callers_failed];
        for answered in known.into_iter().chain(failed) {
            answered.retain(|id| !nodes.contains(id));
        }
        self.related.retain(|(id, _), _| !nodes.contains(id));
        self.round += 1;
    }

    fn set_load(&mut self, file: NodeId, request: Request, load: Load) {
        let state = self.files.entry(file).or_default();
        match request {
            Request::Symbols => state.symbols = load,
            Request::Imports => state.imports = load,
            Request::Calls => state.calls = load,
            Request::Callers => {}
        }
    }

    /// An edge an answer found from `file`, as the model's: from the symbol at its position (or
    /// the file), to a file of the repository (or a symbol in it), a package, or a repository
    /// inside this one not scanned yet. Sites the server resolved to nothing mark the node they
    /// leave from instead (`None`).
    fn resolve(
        &mut self,
        file: NodeId,
        found: Found,
        kind: EdgeKind,
        source: Source,
    ) -> Option<Edge> {
        let from = found
            .from
            .and_then(|at| self.symbol_at(file, at))
            .unwrap_or(file);
        let (to, to_symbol, to_at) = match found.to {
            Target::Dependency { name, part } => {
                let package = self.dependency(&name);
                match part {
                    Some(part) => {
                        let site = part.site.map(|at| Place {
                            path: self.root.join(self.path(file)),
                            at,
                        });
                        (self.part(package, &part, site), None, None)
                    }
                    None => (package, None, None),
                }
            }
            Target::File { path, at } => match self.file(&path) {
                Some(file) => match at.and_then(|at| self.symbol_at(file, at)) {
                    Some(symbol) => (symbol, self.symbol_path(symbol), None),
                    // the file's symbols not known yet: bound to the symbol there once they are
                    None => {
                        let unknown = !matches!(
                            self.state(file).map(|state| &state.symbols),
                            Some(Load::Ready { .. })
                        );
                        (file, None, at.filter(|_| unknown))
                    }
                },
                // into another repository not scanned yet: its folder
                None => (self.unscanned_holding(&path)?, None, None),
            },
        };
        // sites the server resolved to nothing say the file (or the function) may have more
        // edges, not that this one is wrong: the mark goes on the node
        let incomplete = match found.incomplete {
            Some(unresolved @ Incomplete::Unresolved { .. }) => {
                self.nodes[from.index()].incomplete = Some(unresolved);
                None
            }
            other => other,
        };
        if from == to || found.count == 0 {
            return None;
        }
        Some(Edge {
            from,
            to,
            kind,
            count: found.count,
            source,
            incomplete,
            to_symbol,
            to_at,
            lines: found.lines,
        })
    }

    /// Adds a call edge, or keeps the larger count of the same one: outgoing and incoming
    /// calls are two answers about the same call sites.
    fn merge_call(&mut self, edge: Edge) {
        let edges = &self.edges;
        let index = self.edge_index.get_or_insert_with(|| {
            let mut index = HashMap::new();
            for (at, other) in edges.iter().enumerate() {
                index
                    .entry((other.from, other.to, other.kind, other.source, other.to_at))
                    .or_insert(at);
            }
            index
        });
        let key = (edge.from, edge.to, edge.kind, edge.source, edge.to_at);
        if let Some(&at) = index.get(&key) {
            let same = &mut self.edges[at];
            same.count = same.count.max(edge.count);
            same.lines.extend(edge.lines);
            same.lines.sort_unstable();
            same.lines.dedup();
            same.incomplete = same.incomplete.or(edge.incomplete);
            return;
        }
        index.insert(key, self.edges.len());
        self.edges.push(edge);
    }

    /// Binds the callers waiting for their files' symbols that have them now: each becomes a
    /// call edge from its function (or its file, for a call outside any function). Returns
    /// whether an edge was added.
    fn bind_callers(&mut self) -> bool {
        let mut added = false;
        let pending = std::mem::take(&mut self.callers_pending);
        let mut functions: Vec<NodeId> = pending.keys().copied().collect();
        functions.sort();
        let mut pending = pending;
        for function in functions {
            let callers = pending.remove(&function).unwrap_or_default();
            if self.node(function).gone {
                continue;
            }
            let to_symbol = self.symbol_path(function);
            let mut waiting = Vec::new();
            let mut found: Vec<(NodeId, Vec<u32>)> = Vec::new();
            for caller in callers {
                // a caller outside the repository is no place of it
                let Some(file) = self.file(&caller.path) else {
                    continue;
                };
                let code = matches!(self.node(file).kind, NodeKind::File { code: true, .. });
                let known = matches!(
                    self.state(file).map(|state| &state.symbols),
                    Some(Load::Ready { .. } | Load::Failed(_))
                );
                if code && !known {
                    waiting.push(caller);
                    continue;
                }
                let from = self.symbol_at(file, caller.at).unwrap_or(file);
                if from == function {
                    continue;
                }
                let lines = caller.sites.iter().map(|&(line, _)| line);
                match found.iter_mut().find(|(id, _)| *id == from) {
                    Some((_, all)) => all.extend(lines),
                    None => found.push((from, lines.collect())),
                }
            }
            for (from, mut lines) in found {
                let count = lines.len().max(1) as u32;
                lines.sort_unstable();
                lines.dedup();
                self.merge_call(Edge {
                    from,
                    to: function,
                    kind: EdgeKind::Calls,
                    count,
                    source: Source::CallHierarchy,
                    incomplete: None,
                    to_symbol: to_symbol.clone(),
                    to_at: None,
                    lines,
                });
                added = true;
            }
            if !waiting.is_empty() {
                self.callers_pending.insert(function, waiting);
            }
        }
        added
    }

    fn current(&self, file: &Path, generation: u64) -> Option<NodeId> {
        let id = self.file(file)?;
        (self.files.get(&id)?.generation == generation).then_some(id)
    }

    /// Applies an answer; one for an older generation of its file changes nothing.
    pub fn apply(&mut self, update: Update) -> Changed {
        match update {
            Update::Symbols {
                file,
                generation,
                symbols,
                took,
            } => {
                let Some(id) = self.current(&file, generation) else {
                    return Changed::Nothing;
                };
                if self.node(id).children.is_empty() {
                    self.drop_symbols(id);
                } else {
                    // told again (by its server, once it is ready): what was found of the ones
                    // it had went with them, and is asked again
                    self.drop_symbols(id);
                    self.edge_index = None;
                    self.edges.retain(|edge| edge.from != id);
                    self.set_load(id, Request::Imports, Load::NotAsked);
                    self.round += 1;
                }
                for symbol in &symbols {
                    self.add_symbol(id, symbol);
                }
                self.set_load(id, Request::Symbols, Load::Ready { took });
                self.bind_symbols(id);
                self.bind_callers();
                Changed::Nodes
            }
            Update::Edges {
                file,
                generation,
                request,
                kind,
                source,
                found,
                took,
            } => {
                let Some(id) = self.current(&file, generation) else {
                    return Changed::Nothing;
                };
                // an edge into a package outside the repository adds its node: the layout
                // must place it
                let nodes = self.nodes.len();
                for found in found {
                    if let Some(edge) = self.resolve(id, found, kind, source) {
                        self.add_edge(edge);
                    }
                }
                self.set_load(id, request, Load::Ready { took });
                if self.nodes.len() > nodes {
                    Changed::Nodes
                } else {
                    Changed::Edges
                }
            }
            Update::Calls {
                file,
                generation,
                function,
                found,
                took,
            } => {
                let Some(id) = self.current(&file, generation) else {
                    return Changed::Nothing;
                };
                let Some(symbol) = self.symbol_at(id, function) else {
                    return Changed::Nothing;
                };
                if !self.calls_known.insert(symbol) {
                    return Changed::Nothing;
                }
                // the same callee found twice in the answer counts its sites once each; an
                // edge incoming calls found already keeps the larger count
                let nodes = self.nodes.len();
                let mut merged: Vec<Edge> = Vec::new();
                for found in found {
                    let Some(edge) =
                        self.resolve(id, found, EdgeKind::Calls, Source::CallHierarchy)
                    else {
                        continue;
                    };
                    match merged.iter_mut().find(|other| {
                        other.from == edge.from && other.to == edge.to && other.to_at == edge.to_at
                    }) {
                        Some(other) => {
                            other.count += edge.count;
                            other.lines.extend(edge.lines);
                        }
                        None => merged.push(edge),
                    }
                }
                for edge in merged {
                    self.merge_call(edge);
                }
                self.set_load(id, Request::Calls, Load::Ready { took });
                // marks of unresolved sites change the map too
                if self.nodes.len() > nodes {
                    Changed::Nodes
                } else {
                    Changed::Edges
                }
            }
            Update::Related {
                file,
                generation,
                symbol,
                relation,
                places,
                outside,
                first,
                done,
                error,
            } => {
                let Some(id) = self.current(&file, generation) else {
                    return Changed::Nothing;
                };
                let Some(symbol) = self.symbol_at(id, symbol) else {
                    return Changed::Nothing;
                };
                let nodes = self.nodes.len();
                let outside: Vec<NodeId> = outside
                    .into_iter()
                    .filter_map(|target| match target {
                        Target::Dependency { name, part } => {
                            let package = self.dependency(&name);
                            Some(match part {
                                Some(part) => self.part(package, &part, None),
                                None => package,
                            })
                        }
                        Target::File { .. } => None,
                    })
                    .collect();
                let related = self.related.entry((symbol, relation)).or_default();
                if first {
                    *related = Related::default();
                }
                related.places.extend(places);
                related.outside.extend(outside);
                related.done |= done || error.is_some();
                related.failed = error;
                if self.nodes.len() > nodes {
                    Changed::Nodes
                } else {
                    Changed::Edges
                }
            }
            Update::Callers {
                file,
                generation,
                function,
                callers,
                more,
                error,
                took: _,
            } => {
                let Some(id) = self.current(&file, generation) else {
                    return Changed::Nothing;
                };
                let Some(symbol) = self.symbol_at(id, function) else {
                    return Changed::Nothing;
                };
                if error.is_some() {
                    self.callers_failed.insert(symbol);
                    return Changed::Nothing;
                }
                if !self.callers_known.insert(symbol) && !more {
                    return Changed::Nothing;
                }
                let pending = self.callers_pending.entry(symbol).or_default();
                pending.extend(callers);
                // that there is none is news too: the map says so only once it is known
                if self.bind_callers() || self.callers_known(symbol) {
                    Changed::Edges
                } else {
                    Changed::Nothing
                }
            }
            Update::Unanswered {
                file,
                generation,
                path,
                asked,
                error,
            } => {
                let Some(id) = self.current(&file, generation) else {
                    return Changed::Nothing;
                };
                let mut symbols = Vec::new();
                self.descendants(id, &mut symbols);
                let Some(symbol) = symbols
                    .into_iter()
                    .find(|&symbol| self.symbol_path(symbol).as_ref() == Some(&path))
                else {
                    return Changed::Nothing;
                };
                match asked {
                    Asked::Calls => {
                        self.calls_failed.insert(symbol);
                    }
                    Asked::Callers => {
                        self.callers_failed.insert(symbol);
                    }
                    Asked::Related(relation) => {
                        let related = self.related.entry((symbol, relation)).or_default();
                        related.done = true;
                        related.failed = Some(error);
                    }
                }
                Changed::Nothing
            }
            Update::Failed {
                file,
                generation,
                request,
                error,
            } => {
                let Some(id) = self.current(&file, generation) else {
                    return Changed::Nothing;
                };
                self.set_load(id, request, Load::Failed(error));
                Changed::Nothing
            }
        }
    }

    /// Adds an edge, or its count to the same one (same ends, kind and source).
    pub fn add_edge(&mut self, edge: Edge) {
        let edges = &self.edges;
        let index = self.edge_index.get_or_insert_with(|| {
            let mut index = HashMap::new();
            for (at, other) in edges.iter().enumerate() {
                index
                    .entry((other.from, other.to, other.kind, other.source, other.to_at))
                    .or_insert(at);
            }
            index
        });
        let key = (edge.from, edge.to, edge.kind, edge.source, edge.to_at);
        if let Some(&at) = index.get(&key) {
            let same = &mut self.edges[at];
            same.count += edge.count;
            same.incomplete = same.incomplete.or(edge.incomplete);
            return;
        }
        index.insert(key, self.edges.len());
        self.edges.push(edge);
    }

    fn dependency(&mut self, name: &str) -> NodeId {
        if let Some(&id) = self.dependencies.get(name) {
            return id;
        }
        let id = self.push(Self::ROOT, NodeKind::Dependency, name, 0);
        self.dependencies.insert(name.to_string(), id);
        id
    }

    /// The node of a used part of `package`, made the first time it is found; `site`, a place in
    /// the repository that uses it, is kept for its docs (the first one found).
    fn part(&mut self, package: NodeId, part: &Part, site: Option<Place>) -> NodeId {
        let key = (package, part.file.clone(), part.name.clone());
        let id = match self.parts.get(&key) {
            Some(&id) => id,
            None => {
                let id = self.push(package, NodeKind::Member { callable: false }, &part.name, 0);
                self.nodes[id.index()].detail = Some(part.file.clone());
                self.parts.insert(key, id);
                id
            }
        };
        let place = self.part_places.entry(id).or_insert_with(|| PartPlace {
            site: None,
            definition: Place {
                path: part.path.clone(),
                at: part.at,
            },
        });
        if place.site.is_none() {
            place.site = site;
        }
        id
    }

    fn add_symbol(&mut self, parent: NodeId, symbol: &Symbol) {
        let kind = if symbol.container && !symbol.children.is_empty() {
            NodeKind::Type
        } else {
            NodeKind::Member {
                callable: symbol.callable,
            }
        };
        // a query that names a function without its body doesn't say how long it is
        let bare = symbol.span.start == symbol.name_at
            && symbol.span.end.0 == symbol.name_at.0
            && symbol.span.end.1.saturating_sub(symbol.name_at.1)
                == symbol.name.encode_utf16().count() as u32;
        let lines = match symbol.callable && bare {
            true => 0,
            false => symbol.span.lines(),
        };
        let id = self.push(parent, kind, &symbol.name, lines);
        self.nodes[id.index()].span = Some(symbol.span);
        self.nodes[id.index()].name_at = Some(symbol.name_at);
        self.nodes[id.index()].branches = symbol.branches;
        self.nodes[id.index()].detail = symbol.detail.clone();
        self.nodes[id.index()].public = symbol.public;
        self.nodes[id.index()].entry = symbol.entry;
        self.nodes[id.index()].interface = symbol.interface;
        self.nodes[id.index()].what = symbol.what;
        self.nodes[id.index()].aside = symbol.test;
        for child in &symbol.children {
            self.add_symbol(id, child);
        }
    }

    /// The innermost symbol of `file` whose span holds `at`.
    pub fn symbol_at(&self, file: NodeId, at: (u32, u32)) -> Option<NodeId> {
        let mut found = None;
        let mut level = &self.node(file).children;
        'down: loop {
            for &child in level {
                let node = self.node(child);
                if node.gone || !node.kind.is_symbol() {
                    continue;
                }
                if node.span.is_some_and(|span| span.contains(at.0, at.1)) {
                    found = Some(child);
                    level = &node.children;
                    continue 'down;
                }
            }
            return found;
        }
    }

    /// The innermost symbol of `file` for a cursor at `at`: [`Model::symbol_at`], or one that
    /// begins further down and that is on its line all the same (the cursor stands in its
    /// indentation, or on what is before its name).
    pub fn symbol_on(&self, file: NodeId, at: (u32, u32)) -> Option<NodeId> {
        let exact = self.symbol_at(file, at);
        let begins = |id: NodeId| self.node(id).span.map(|span| span.start.0);
        let within = |id: &NodeId| {
            let span = self.node(*id).span;
            span.is_some_and(|span| (span.start.0..=span.end.0).contains(&at.0))
        };
        let on_line = self.symbols(file).into_iter().filter(within);
        let on_line = on_line.max_by_key(|&id| (begins(id), std::cmp::Reverse(id)));
        match (exact, on_line) {
            (Some(exact), Some(other)) if begins(other) <= begins(exact) => Some(exact),
            (_, Some(other)) => Some(other),
            (exact, None) => exact,
        }
    }

    pub(super) fn descendants(&self, id: NodeId, out: &mut Vec<NodeId>) {
        for &child in &self.node(id).children {
            out.push(child);
            self.descendants(child, out);
        }
    }

    /// Drops a file's symbols: edges from them go, edges into them point at the file, keeping
    /// their symbol path.
    fn drop_symbols(&mut self, file: NodeId) {
        let mut symbols = Vec::new();
        self.descendants(file, &mut symbols);
        if symbols.is_empty() {
            return;
        }
        let set: std::collections::HashSet<NodeId> = symbols.iter().copied().collect();
        self.edge_index = None;
        self.edges.retain(|edge| !set.contains(&edge.from));
        for edge in &mut self.edges {
            if set.contains(&edge.to) {
                edge.to = file;
            }
        }
        for id in symbols {
            self.nodes[id.index()].gone = true;
        }
        self.nodes[file.index()]
            .children
            .retain(|child| !set.contains(child));
        self.merge_duplicate_edges();
    }

    /// Edges into `file` that remember a symbol point at it again when it is back; those that
    /// remember a place in it (found before its symbols were known) point at the symbol there.
    fn bind_symbols(&mut self, file: NodeId) {
        let mut by_path = HashMap::new();
        let mut symbols = Vec::new();
        self.descendants(file, &mut symbols);
        for id in symbols {
            if let Some(path) = self.symbol_path(id) {
                by_path.insert(path, id);
            }
        }
        let places: Vec<(usize, NodeId, Option<String>)> = self
            .edges
            .iter()
            .enumerate()
            .filter(|(_, edge)| edge.to == file && edge.to_symbol.is_none())
            .filter_map(|(at, edge)| {
                let symbol = self.symbol_at(file, edge.to_at?)?;
                (symbol != edge.from).then(|| (at, symbol, self.symbol_path(symbol)))
            })
            .collect();
        self.edge_index = None;
        let mut placed = false;
        for edge in &mut self.edges {
            if edge.to == file {
                if let Some(symbol) = edge.to_symbol.as_ref().and_then(|path| by_path.get(path)) {
                    edge.to = *symbol;
                }
                placed |= edge.to_at.take().is_some();
            }
        }
        if !placed {
            return;
        }
        for (at, symbol, path) in places {
            let edge = &mut self.edges[at];
            edge.to = symbol;
            edge.to_symbol = path;
        }
        self.merge_duplicate_edges();
    }

    fn merge_duplicate_edges(&mut self) {
        self.edge_index = None;
        let mut merged: Vec<Edge> = Vec::with_capacity(self.edges.len());
        let mut index: HashMap<(NodeId, NodeId, EdgeKind, Option<String>), usize> = HashMap::new();
        for edge in std::mem::take(&mut self.edges) {
            let key = (edge.from, edge.to, edge.kind, edge.to_symbol.clone());
            if let Some(&at) = index.get(&key) {
                merged[at].count += edge.count;
                continue;
            }
            index.insert(key, merged.len());
            merged.push(edge);
        }
        self.edges = merged;
    }

    /// Forgets what is known of `file` after it changed: see the module's docs. Any change may
    /// add or remove a caller of any function: every function's callers are asked again when
    /// shown (the edges they made stay, and answering again only confirms them).
    pub fn invalidate(&mut self, path: &Path, why: Why) {
        // places elsewhere may have moved: what symbols relate to is asked again when shown
        self.related.clear();
        self.callers_known.clear();
        self.callers_failed.clear();
        self.calls_failed.clear();
        self.round += 1;
        self.callers_pending.clear();
        let id = self.file(path);
        match (why, id) {
            (Why::Created { lines, code }, None) => {
                self.add_file(path, None, code, lines);
            }
            (
                Why::Created { lines, .. } | Why::Edited { lines } | Why::Changed { lines },
                Some(id),
            ) => {
                self.drop_symbols(id);
                self.edge_index = None;
                self.edges.retain(|edge| edge.from != id);
                self.nodes[id.index()].incomplete = None;
                self.nodes[id.index()].sites = None;
                if let NodeKind::File { code: true, .. } = self.nodes[id.index()].kind {
                    self.nodes[id.index()].lines = lines;
                }
                let state = self.files.entry(id).or_default();
                *state = FileState {
                    generation: state.generation + 1,
                    ..FileState::default()
                };
            }
            (Why::Deleted, Some(id)) => {
                self.drop_symbols(id);
                self.edge_index = None;
                self.edges.retain(|edge| edge.from != id && edge.to != id);
                self.nodes[id.index()].gone = true;
                if let Some(parent) = self.nodes[id.index()].parent {
                    self.nodes[parent.index()]
                        .children
                        .retain(|&child| child != id);
                }
                self.files.remove(&id);
                self.stamps.remove(&id);
            }
            (_, None) => {}
        }
    }
}
