//! What Codex knows of a repository: nodes and edges, filled lazily, streamed in, and kept for
//! the session (in memory only), each file's part invalidated on its own.
//!
//! - **Nodes at once**: [`crate::scan`] gives the repository, its folders and files with their
//!   lines of code in one walk, no server involved: the map's layout needs nothing else.
//! - **The rest streams in** as [`Update`]s: a file's symbols (its types and members), its
//!   imports resolved to files, its functions' calls. Each is asked for when the map first
//!   needs it (a level draws it), answered on a task, and applied when it arrives.
//! - **Generations**: every invalidation of a file counts one more; an answer asked for an
//!   older generation is dropped (it describes text that is gone).
//! - **Invalidation per file** ([`Model::invalidate`]): an edit or a change on disk drops the
//!   file's symbols and the edges that leave it, re-counts its lines, and re-points the edges
//!   into its symbols at the file itself, keeping their symbol path to bind them again once
//!   its symbols are back. A deleted file goes with its edges; a new file is added.
//! - **Facts only**: an edge says where it came from ([`Source`]) and whether it may be missing
//!   some ([`Incomplete`]), so the map can say so rather than look complete.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use vortex_codex_layout::EdgeKind;
use vortex_codex_layout::{Graph, Kind as GraphKind, NodeId as GraphId, SymbolKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(u32);

impl NodeId {
    fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
    Repo,
    Folder,
    /// A file; `code` when its language's tags query names functions or methods (so data and
    /// prose don't count as lines of code).
    File {
        language: Option<String>,
        code: bool,
    },
    /// A container of members: struct, class, trait, interface, enum, impl block, module.
    Type,
    /// A function, method, field, constant.
    Member {
        callable: bool,
    },
    /// A package outside the repository that files import.
    Dependency,
}

impl NodeKind {
    fn graph(&self) -> GraphKind {
        match self {
            NodeKind::Repo => GraphKind::Repo,
            NodeKind::Folder => GraphKind::Folder,
            NodeKind::File { .. } => GraphKind::File,
            NodeKind::Type => GraphKind::Type,
            NodeKind::Member { .. } => GraphKind::Member,
            NodeKind::Dependency => GraphKind::Dependency,
        }
    }

    fn is_symbol(&self) -> bool {
        matches!(self, NodeKind::Type | NodeKind::Member { .. })
    }
}

/// A place in a file: zero-based lines and columns in the server's encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: (u32, u32),
    pub end: (u32, u32),
}

impl Span {
    pub fn lines(&self) -> u32 {
        self.end.0.saturating_sub(self.start.0) + 1
    }

    pub fn contains(&self, line: u32, column: u32) -> bool {
        (line, column) >= self.start && (line, column) <= self.end
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub kind: NodeKind,
    pub name: String,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    /// Lines of code: a file's from disk (0 for data and prose), a symbol's from its range.
    pub lines: u32,
    /// Where a symbol is in its file.
    pub span: Option<Span>,
    /// The server's one line about it: a signature, a type.
    pub detail: Option<String>,
    /// A symbol's visibility, when known (see [`Symbol::public`]).
    pub public: Option<bool>,
    /// A file's size on disk (what a file without lines of code shows).
    pub bytes: u64,
    pub incomplete: Option<Incomplete>,
    /// Removed (deleted file, dropped symbols): ids are never reused.
    pub gone: bool,
    /// A folder holding another repository, and whether its contents are scanned yet.
    pub nested: Nested,
    /// A code file's import sites, as tree-sitter counts them (its imports query's `@import`
    /// captures): its links out before, and without, a language server; `None` until counted
    /// (and again once the file changes).
    pub sites: Option<u32>,
    /// A trait or an interface (the server's symbol kind says so): it has implementations, and
    /// so do its methods.
    pub interface: bool,
    /// What a symbol is (a module, a constant...), kept when it becomes a type for its members.
    pub what: SymbolKind,
}

/// Whether a folder holds another repository (a submodule, or a repository cloned inside this
/// one: it has a `.git` of its own). Its files are that repository's, often a great many, so
/// they are scanned only when Codex focuses the folder (or opens on a path inside it), never
/// asked about before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Nested {
    /// A plain folder.
    #[default]
    No,
    /// Another repository, its contents not scanned yet.
    Unscanned,
    /// Another repository, scanned.
    Scanned,
}

/// Why what a node or an edge says may be missing something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Incomplete {
    /// The server doesn't answer this request at all.
    NotSupported,
    /// Tree-sitter saw call sites (or imports) the server resolved to nothing: calls through
    /// trait objects, callbacks, dynamic dispatch, macros.
    Unresolved { sites: u32 },
    /// The server said its answer was cut short, or Codex capped it.
    Capped,
    /// The request failed (timeout, error).
    Failed,
}

/// Who said an edge exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    /// `textDocument/definition` on an import found by the tags query.
    Definition,
    /// `callHierarchy/outgoingCalls` and `callHierarchy/incomingCalls`.
    CallHierarchy,
    /// `textDocument/references`.
    References,
    /// `typeHierarchy/supertypes` or `subtypes`.
    TypeHierarchy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub from: NodeId,
    pub to: NodeId,
    pub kind: EdgeKind,
    /// Its weight: call sites, imported names, references.
    pub count: u32,
    pub source: Source,
    pub incomplete: Option<Incomplete>,
    /// When the edge leads to a symbol: its path in its file (`Type > method`), so that it can
    /// be bound again after the file's symbols were dropped and reloaded.
    pub to_symbol: Option<String>,
    /// When the edge leads to a place in a file whose symbols weren't known: the place, so that
    /// it is bound to the symbol there once they are.
    pub to_at: Option<(u32, u32)>,
}

/// What makes two edges the same edge: their counts add up. Edges into different places of a
/// file whose symbols aren't known yet stay apart, as they may lead to different symbols.
type EdgeKey = (NodeId, NodeId, EdgeKind, Source, Option<(u32, u32)>);

/// What of a file has been asked for and answered.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Load {
    #[default]
    NotAsked,
    Loading,
    Ready {
        took: Duration,
    },
    Failed(String),
}

/// A file's loads, per kind of data.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileState {
    pub generation: u64,
    pub symbols: Load,
    pub imports: Load,
    pub calls: Load,
}

/// What can be asked of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Symbols,
    Imports,
    Calls,
    /// The callers of one function (asked function by function: [`Update::Callers`]).
    Callers,
}

/// A function that calls another, as `callHierarchy/incomingCalls` gives it: where its name is
/// in its file, and how many call sites.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub path: PathBuf,
    pub at: (u32, u32),
    pub count: u32,
}

/// A symbol of a file, as a server (or the tags query) gives it, with its members.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    /// What it is, as the server's symbol kind or the tags query's capture says (`container`
    /// only tells what has members).
    pub what: SymbolKind,
    pub container: bool,
    pub callable: bool,
    pub span: Span,
    /// Its name's position: where to ask the server about it.
    pub name_at: (u32, u32),
    pub detail: Option<String>,
    /// Whether it is visible outside its file or module (`pub`, exported, capitalized...), when
    /// the language's tags query says (`@public`).
    pub public: Option<bool>,
    /// A trait or an interface (`SymbolKind::INTERFACE`).
    pub interface: bool,
    pub children: Vec<Symbol>,
}

/// Where an edge from a file leads, before it is a node: a file of the repository (and maybe
/// a symbol in it), or a package outside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    File {
        path: PathBuf,
        /// The position the server pointed at, to find the symbol once the file's symbols are
        /// known.
        at: Option<(u32, u32)>,
    },
    /// A package outside the repository, and the part of it the location is in (what the import
    /// site names, or the word at the location).
    Dependency { name: String, part: Option<Part> },
}

/// A part of a package outside the repository that the repository uses (a type, a function, a
/// module): a node under the package, named by what the repository calls it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    /// Its file, inside the package's folder (`src/de/mod.rs`): with the name, what tells two
    /// parts apart.
    pub file: String,
    /// Where it is defined, on disk.
    pub path: PathBuf,
    pub at: (u32, u32),
    /// Where the file that found it uses it (an import site), to ask for its docs there.
    pub site: Option<(u32, u32)>,
}

/// What the Bibliography asks of one symbol at its name (this fork), each answered on demand
/// and kept until a file of the repository changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Relation {
    /// `textDocument/implementation`: what implements a trait or an interface (or a method of
    /// one).
    Implementations,
    /// `textDocument/definition` at the symbol's own name: shown where it leads elsewhere (a
    /// re-export).
    Definition,
    /// `textDocument/typeDefinition`: the type of a field, a variable, a constant.
    TypeDefinition,
    /// `textDocument/references`, streamed.
    References,
}

/// A place an answer points at.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Place {
    pub path: PathBuf,
    pub at: (u32, u32),
}

/// One symbol's answer to one [`Relation`]: the places in the repository, the parts of packages
/// outside it (definitions only), and whether it is all in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Related {
    places: Vec<Place>,
    outside: Vec<NodeId>,
    done: bool,
    failed: Option<String>,
}

/// Where a [`Relation`] of a symbol is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelatedState {
    NotAsked,
    /// Asked; `count` places in so far (references stream in).
    Loading {
        count: usize,
    },
    Ready,
    Failed(String),
}

/// The walk of the history for change coupling (see [`crate::coupling`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum History {
    #[default]
    NotAsked,
    /// Under way: how many commits so far.
    Walking { walked: usize },
    /// Done, over `walked` commits from HEAD at `head`.
    Done { walked: usize, head: String },
    /// No history (no repository, no git support).
    Failed(String),
}

/// An edge from a file (or a symbol of it, by position) as an answer gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The position in the file the edge leaves from (a call's function, an import), or `None`
    /// for the file itself.
    pub from: Option<(u32, u32)>,
    pub to: Target,
    /// The sites counted; 0 for no edge, only the `incomplete` mark on `from` (sites the server
    /// resolved to nothing, when nothing else was found to carry the mark).
    pub count: u32,
    pub incomplete: Option<Incomplete>,
}

impl Found {
    /// No edge, only the mark of `sites` unresolved sites on `from` (in the file at `path`).
    pub fn unresolved(from: Option<(u32, u32)>, path: PathBuf, sites: u32) -> Self {
        Self {
            from,
            to: Target::File { path, at: None },
            count: 0,
            incomplete: Some(Incomplete::Unresolved { sites }),
        }
    }
}

/// An answer, streamed to the model.
#[derive(Debug, Clone)]
pub enum Update {
    Symbols {
        file: PathBuf,
        generation: u64,
        symbols: Vec<Symbol>,
        took: Duration,
    },
    Edges {
        file: PathBuf,
        generation: u64,
        request: Request,
        kind: EdgeKind,
        source: Source,
        found: Vec<Found>,
        took: Duration,
    },
    Failed {
        file: PathBuf,
        generation: u64,
        request: Request,
        error: String,
    },
    /// What one symbol of a file relates to ([`Relation`]), at its name: places in the
    /// repository (bound to the innermost symbol around them when their file's symbols are
    /// known, else to the file) and parts of packages outside it. References stream in: each
    /// batch is an update, `done` on the last. `error` when the server failed to answer.
    Related {
        file: PathBuf,
        generation: u64,
        /// Where the symbol's name is.
        symbol: (u32, u32),
        relation: Relation,
        places: Vec<Place>,
        outside: Vec<Target>,
        /// The first batch of an answer: what an earlier, dropped answer left goes.
        first: bool,
        done: bool,
        error: Option<String>,
    },
    /// The callers of one function of a file (asked on demand: the function under the cursor
    /// and the ones shown, nearest first): kept until each caller's file has its symbols, then
    /// bound to the calling function as call edges; the function's callers are then known
    /// (asked again only after a file of the repository changed). `error` when the server
    /// failed to answer.
    Callers {
        file: PathBuf,
        generation: u64,
        /// Where the function's name is.
        function: (u32, u32),
        callers: Vec<Caller>,
        error: Option<String>,
        took: Duration,
    },
    /// The calls of one function of a file (Codex asks for them function by function, the
    /// ones on screen first): applied like [`Update::Edges`], and the function's calls are then
    /// known (never asked again until its file changes).
    Calls {
        file: PathBuf,
        generation: u64,
        /// Where the function's name is.
        function: (u32, u32),
        found: Vec<Found>,
        took: Duration,
    },
}

/// What an [`Update`] changed: the layout only cares about nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Changed {
    Nothing,
    Nodes,
    Edges,
}

/// Why a file is invalidated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Its buffer changed (not saved yet): `lines` is its new count.
    Edited {
        lines: u32,
    },
    /// Changed on disk.
    Changed {
        lines: u32,
    },
    Created {
        lines: u32,
        code: bool,
    },
    Deleted,
}

#[derive(Debug, Clone)]
pub struct Model {
    pub root: PathBuf,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    /// Each edge by its ends, kind and source, for [`Model::add_edge`]; made again when
    /// `edges` changed otherwise (`None`).
    edge_index: Option<HashMap<EdgeKey, usize>>,
    /// Folders and files by path relative to the root; dependencies by name.
    by_path: HashMap<PathBuf, NodeId>,
    dependencies: HashMap<String, NodeId>,
    files: HashMap<NodeId, FileState>,
    /// Each file's modification time and size when it was last read, to tell what changed on
    /// disk since (see [`crate::scan::changes`]).
    stamps: HashMap<NodeId, Stamp>,
    /// The functions whose calls are known (see [`Update::Calls`]).
    calls_known: std::collections::HashSet<NodeId>,
    /// The functions whose callers are known (see [`Update::Callers`]), whose servers failed to
    /// answer, and the callers of each waiting for their files' symbols.
    callers_known: std::collections::HashSet<NodeId>,
    callers_failed: std::collections::HashSet<NodeId>,
    callers_pending: HashMap<NodeId, Vec<Caller>>,
    /// The used parts of packages, by package, file and name; and where the repository uses
    /// each (a file and an import site, for its docs) or where it is defined.
    parts: HashMap<(NodeId, String, String), NodeId>,
    part_places: HashMap<NodeId, PartPlace>,
    /// What symbols relate to, as asked ([`Update::Related`]).
    related: HashMap<(NodeId, Relation), Related>,
    /// The walk of the history, and what it found: each file's coupled files with the commits
    /// they shared, and each such file's commits in the window.
    history: History,
    coupled: HashMap<NodeId, Vec<(NodeId, u32)>>,
    commits: HashMap<NodeId, u32>,
}

/// Where to ask for the docs of a used part of a package: a site in a file of the repository
/// that uses it, and where it is defined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartPlace {
    pub site: Option<Place>,
    pub definition: Place,
}

/// A file's modification time and size on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub modified: Option<std::time::SystemTime>,
    pub bytes: u64,
}

impl Model {
    pub fn new(root: PathBuf) -> Self {
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self {
            root,
            nodes: vec![Node {
                kind: NodeKind::Repo,
                name,
                parent: None,
                children: Vec::new(),
                lines: 0,
                span: None,
                detail: None,
                public: None,
                bytes: 0,
                incomplete: None,
                gone: false,
                nested: Nested::No,
                sites: None,
                interface: false,
                what: SymbolKind::Unknown,
            }],
            edges: Vec::new(),
            edge_index: None,
            by_path: HashMap::new(),
            dependencies: HashMap::new(),
            files: HashMap::new(),
            stamps: HashMap::new(),
            calls_known: Default::default(),
            callers_known: Default::default(),
            callers_failed: Default::default(),
            callers_pending: HashMap::new(),
            parts: HashMap::new(),
            part_places: HashMap::new(),
            related: HashMap::new(),
            history: History::NotAsked,
            coupled: HashMap::new(),
            commits: HashMap::new(),
        }
    }

    pub const ROOT: NodeId = NodeId(0);

    fn push(&mut self, parent: NodeId, kind: NodeKind, name: &str, lines: u32) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(Node {
            kind,
            name: name.to_string(),
            parent: Some(parent),
            children: Vec::new(),
            lines,
            span: None,
            detail: None,
            public: None,
            bytes: 0,
            incomplete: None,
            gone: false,
            nested: Nested::No,
            sites: None,
            interface: false,
            what: SymbolKind::Unknown,
        });
        self.nodes[parent.index()].children.push(id);
        id
    }

    fn relative<'a>(&self, path: &'a Path) -> &'a Path {
        path.strip_prefix(&self.root).unwrap_or(path)
    }

    fn folder(&mut self, path: &Path) -> NodeId {
        if path.as_os_str().is_empty() {
            return Self::ROOT;
        }
        if let Some(&id) = self.by_path.get(path) {
            return id;
        }
        let parent = self.folder(path.parent().unwrap_or(Path::new("")));
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let id = self.push(parent, NodeKind::Folder, &name, 0);
        self.by_path.insert(path.to_path_buf(), id);
        id
    }

    /// Adds a file (a path under the root, or relative to it) with its lines of code.
    pub fn add_file(
        &mut self,
        path: &Path,
        language: Option<String>,
        code: bool,
        lines: u32,
    ) -> NodeId {
        let path = self.relative(path).to_path_buf();
        if let Some(&id) = self.by_path.get(&path) {
            if !self.nodes[id.index()].gone {
                return id;
            }
        }
        let parent = self.folder(path.parent().unwrap_or(Path::new("")));
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let id = self.push(
            parent,
            NodeKind::File { language, code },
            &name,
            if code { lines } else { 0 },
        );
        self.by_path.insert(path, id);
        self.files.insert(id, FileState::default());
        id
    }

    /// Adds a folder holding another repository (a path under the root, or relative to it),
    /// its contents not scanned.
    pub fn add_nested(&mut self, path: &Path) -> NodeId {
        let path = self.relative(path).to_path_buf();
        let id = self.folder(&path);
        if self.nodes[id.index()].nested == Nested::No && self.nodes[id.index()].children.is_empty()
        {
            self.nodes[id.index()].nested = Nested::Unscanned;
        }
        id
    }

    /// Marks a nested repository's contents scanned.
    pub fn set_scanned(&mut self, id: NodeId) {
        if self.nodes[id.index()].nested == Nested::Unscanned {
            self.nodes[id.index()].nested = Nested::Scanned;
        }
    }

    /// The nested repositories whose contents are scanned, as paths on disk (a walk of the
    /// disk goes into these, and stops at the others).
    pub fn scanned_nested(&self) -> std::collections::HashSet<PathBuf> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.nested == Nested::Scanned && !node.gone)
            .map(|(index, _)| self.root.join(self.path(NodeId(index as u32))))
            .collect()
    }

    /// The unscanned nested repository holding `path` (under the root, or relative to it), if
    /// any: what to scan for Codex to show it.
    pub fn unscanned_holding(&self, path: &Path) -> Option<NodeId> {
        let relative = self.relative(path);
        relative.ancestors().find_map(|folder| {
            let &id = self.by_path.get(folder)?;
            (self.nodes[id.index()].nested == Nested::Unscanned).then_some(id)
        })
    }

    /// Records a file's stamp (its size shows on the map for files without lines of code).
    pub fn set_stamp(&mut self, file: NodeId, stamp: Stamp) {
        self.nodes[file.index()].bytes = stamp.bytes;
        self.stamps.insert(file, stamp);
    }

    /// Records a code file's import sites (see [`Node::sites`]).
    pub fn set_sites(&mut self, file: NodeId, sites: u32) {
        self.nodes[file.index()].sites = Some(sites);
    }

    /// The code files whose import sites are not counted yet, as paths on disk.
    pub fn uncounted(&self) -> Vec<PathBuf> {
        self.files()
            .filter(|&id| {
                let node = &self.nodes[id.index()];
                matches!(node.kind, NodeKind::File { code: true, .. }) && node.sites.is_none()
            })
            .map(|id| self.root.join(self.path(id)))
            .collect()
    }

    pub fn stamp(&self, file: NodeId) -> Option<Stamp> {
        self.stamps.get(&file).copied()
    }

    /// Whether the calls of the function `id` are known.
    pub fn calls_known(&self, id: NodeId) -> bool {
        self.calls_known.contains(&id)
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

    /// The package outside the repository named `name`, once an answer pointed into it.
    pub fn package(&self, name: &str) -> Option<NodeId> {
        self.dependencies.get(name).copied()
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
            let mut counts: Vec<(NodeId, u32)> = Vec::new();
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
                match counts.iter_mut().find(|(id, _)| *id == from) {
                    Some((_, count)) => *count += caller.count,
                    None => counts.push((from, caller.count)),
                }
            }
            for (from, count) in counts {
                self.merge_call(Edge {
                    from,
                    to: function,
                    kind: EdgeKind::Calls,
                    count,
                    source: Source::CallHierarchy,
                    incomplete: None,
                    to_symbol: to_symbol.clone(),
                    to_at: None,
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
                self.drop_symbols(id);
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
                        Some(other) => other.count += edge.count,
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
                if !self.callers_known.insert(symbol) {
                    return Changed::Nothing;
                }
                self.callers_pending.insert(symbol, callers);
                if self.bind_callers() {
                    Changed::Edges
                } else {
                    Changed::Nothing
                }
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
        let id = self.push(parent, kind, &symbol.name, symbol.span.lines());
        self.nodes[id.index()].span = Some(symbol.span);
        self.nodes[id.index()].detail = symbol.detail.clone();
        self.nodes[id.index()].public = symbol.public;
        self.nodes[id.index()].interface = symbol.interface;
        self.nodes[id.index()].what = symbol.what;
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

    fn descendants(&self, id: NodeId, out: &mut Vec<NodeId>) {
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

    /// The map's input: every node that isn't gone, and every edge, with ids mapped.
    pub fn graph(&self) -> (Graph, HashMap<NodeId, GraphId>) {
        let mut graph = Graph::new(&self.node(Self::ROOT).name);
        let mut ids = HashMap::new();
        ids.insert(Self::ROOT, Graph::ROOT);
        self.add_to_graph(Self::ROOT, Graph::ROOT, &mut graph, &mut ids);
        for edge in &self.edges {
            let (Some(&from), Some(&to)) = (ids.get(&edge.from), ids.get(&edge.to)) else {
                continue;
            };
            graph.edge(from, to, edge.kind, edge.count, edge.incomplete.is_some());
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
        (graph, ids)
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
            graph.set_public(new, node.public);
            graph.set_bytes(new, node.bytes);
            graph.set_sites(new, node.sites.unwrap_or(0));
            graph.set_callable(
                new,
                matches!(node.kind, NodeKind::Member { callable: true }),
            );
            graph.set_unscanned(new, node.nested == Nested::Unscanned);
            graph.set_interface(new, node.interface);
            graph.set_what(new, node.what);
            ids.insert(child, new);
            self.add_to_graph(child, new, graph, ids);
        }
        for (child, target) in folded {
            let Some(&into) = ids.get(&target) else {
                continue;
            };
            ids.insert(child, into);
            self.add_to_graph(child, into, graph, ids);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: u32, end: u32) -> Span {
        Span {
            start: (start, 0),
            end: (end, 0),
        }
    }

    fn member(name: &str, start: u32, end: u32) -> Symbol {
        Symbol {
            name: name.to_string(),
            what: SymbolKind::Function,
            container: false,
            callable: true,
            span: span(start, end),
            name_at: (start, 3),
            detail: None,
            public: None,
            interface: false,
            children: Vec::new(),
        }
    }

    fn model() -> Model {
        let mut model = Model::new(PathBuf::from("/repo"));
        model.add_file(Path::new("/repo/src/a.rs"), Some("rust".into()), true, 100);
        model.add_file(Path::new("src/b.rs"), Some("rust".into()), true, 50);
        model.add_file(Path::new("README.md"), Some("markdown".into()), false, 80);
        model
    }

    fn symbols(model: &mut Model, path: &str, symbols: Vec<Symbol>) {
        let id = model.file(Path::new(path)).unwrap();
        let generation = model.ask(id, Request::Symbols);
        model.apply(Update::Symbols {
            file: PathBuf::from(path),
            generation,
            symbols,
            took: Duration::ZERO,
        });
    }

    fn calls(model: &mut Model, from: &str, at: u32, to: &str, to_at: u32, count: u32) -> Changed {
        let id = model.file(Path::new(from)).unwrap();
        let generation = model.state(id).unwrap().generation;
        model.apply(Update::Edges {
            file: PathBuf::from(from),
            generation,
            request: Request::Calls,
            kind: EdgeKind::Calls,
            source: Source::CallHierarchy,
            found: vec![Found {
                from: Some((at, 4)),
                to: Target::File {
                    path: PathBuf::from(to),
                    at: Some((to_at, 4)),
                },
                count,
                incomplete: None,
            }],
            took: Duration::ZERO,
        })
    }

    #[test]
    fn prose_has_no_lines_of_code() {
        let model = model();
        assert_eq!(
            model
                .node(model.file(Path::new("README.md")).unwrap())
                .lines,
            0
        );
        assert_eq!(
            model.node(model.file(Path::new("src/a.rs")).unwrap()).lines,
            100
        );
    }

    #[test]
    fn calls_bind_to_the_symbols_at_their_positions_and_add_up() {
        let mut model = model();
        symbols(
            &mut model,
            "src/a.rs",
            vec![member("run", 1, 10), member("stop", 12, 20)],
        );
        symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
        calls(&mut model, "src/a.rs", 3, "src/b.rs", 2, 2);
        calls(&mut model, "src/a.rs", 4, "src/b.rs", 1, 1);
        let edges: Vec<&Edge> = model.edges().collect();
        assert_eq!(edges.len(), 1);
        assert_eq!(model.node(edges[0].from).name, "run");
        assert_eq!(model.node(edges[0].to).name, "go");
        assert_eq!(edges[0].count, 3);
        assert_eq!(edges[0].to_symbol.as_deref(), Some("go"));
    }

    #[test]
    fn calls_into_a_file_without_symbols_bind_to_the_symbol_once_they_arrive() {
        let mut model = model();
        symbols(&mut model, "src/a.rs", vec![member("run", 1, 10)]);
        calls(&mut model, "src/a.rs", 3, "src/b.rs", 2, 1);
        calls(&mut model, "src/a.rs", 4, "src/b.rs", 8, 1);
        let b = model.file(Path::new("src/b.rs")).unwrap();
        assert!(model.edges().all(|edge| edge.to == b));
        symbols(
            &mut model,
            "src/b.rs",
            vec![member("go", 0, 5), member("stop", 6, 12)],
        );
        let mut targets: Vec<(&str, Option<&str>)> = model
            .edges()
            .map(|edge| (model.node(edge.to).name.as_str(), edge.to_symbol.as_deref()))
            .collect();
        targets.sort();
        assert_eq!(targets, [("go", Some("go")), ("stop", Some("stop"))]);
        assert!(model.edges().all(|edge| edge.to_at.is_none()));
    }

    #[test]
    fn an_edit_drops_what_leaves_the_file_and_rebinds_what_enters_it() {
        let mut model = model();
        symbols(&mut model, "src/a.rs", vec![member("run", 1, 10)]);
        symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
        calls(&mut model, "src/a.rs", 3, "src/b.rs", 2, 2);
        calls(&mut model, "src/b.rs", 1, "src/a.rs", 2, 1);
        let b = model.file(Path::new("src/b.rs")).unwrap();
        let old_generation = model.state(b).unwrap().generation;

        model.invalidate(Path::new("src/b.rs"), Why::Edited { lines: 52 });
        // b's own call is gone; a's call into b points at the file, its symbol remembered
        let edges: Vec<&Edge> = model.edges().collect();
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].to, b);
        assert_eq!(model.node(b).lines, 52);
        assert_eq!(model.state(b).unwrap().symbols, Load::NotAsked);

        // an answer about the old text changes nothing
        let late = model.apply(Update::Symbols {
            file: PathBuf::from("src/b.rs"),
            generation: old_generation,
            symbols: vec![member("stale", 0, 9)],
            took: Duration::ZERO,
        });
        assert_eq!(late, Changed::Nothing);

        // the symbols come back (moved): the call into `go` binds again
        symbols(
            &mut model,
            "src/b.rs",
            vec![member("helper", 0, 2), member("go", 4, 9)],
        );
        let edge = model.edges().next().unwrap();
        assert_eq!(model.node(edge.to).name, "go");
    }

    #[test]
    fn a_deleted_file_takes_its_edges() {
        let mut model = model();
        symbols(&mut model, "src/a.rs", vec![member("run", 1, 10)]);
        symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
        calls(&mut model, "src/a.rs", 3, "src/b.rs", 2, 2);
        model.invalidate(Path::new("src/b.rs"), Why::Deleted);
        assert_eq!(model.edges().count(), 0);
        assert!(model.file(Path::new("src/b.rs")).is_none());
        let (graph, _) = model.graph();
        assert!(graph.find("src/b.rs").is_none());
        assert!(graph.find("src/a.rs > run").is_some());
    }

    #[test]
    fn the_graph_carries_details_and_incompleteness() {
        let mut model = model();
        let mut run = member("run", 1, 10);
        run.detail = Some("fn run()".into());
        symbols(&mut model, "src/a.rs", vec![run]);
        let id = model.file(Path::new("src/a.rs")).unwrap();
        let generation = model.state(id).unwrap().generation;
        let imports = || Update::Edges {
            file: PathBuf::from("src/a.rs"),
            generation,
            request: Request::Imports,
            kind: EdgeKind::Imports,
            source: Source::Definition,
            found: vec![Found {
                from: None,
                to: Target::Dependency {
                    name: "serde".into(),
                    part: None,
                },
                count: 2,
                incomplete: Some(Incomplete::Unresolved { sites: 1 }),
            }],
            took: Duration::ZERO,
        };
        // the edge's dependency is a new node: the layout must place it
        assert_eq!(model.apply(imports()), Changed::Nodes);
        assert_eq!(model.apply(imports()), Changed::Edges);
        let (graph, _) = model.graph();
        let run = graph.find("src/a.rs > run").unwrap();
        assert_eq!(graph.node(run).detail.as_deref(), Some("fn run()"));
        assert_eq!(graph.edges().len(), 1);
        assert_eq!(graph.edges()[0].count, 4);
        // an unresolved site marks the file that has it, not the edges it does have
        assert!(!graph.edges()[0].incomplete);
        assert!(graph.node(graph.find("src/a.rs").unwrap()).incomplete);
        // an edit clears it, with the file's edges
        model.invalidate(Path::new("src/a.rs"), Why::Edited { lines: 90 });
        let (graph, _) = model.graph();
        assert!(!graph.node(graph.find("src/a.rs").unwrap()).incomplete);
    }

    #[test]
    fn calls_apply_once_and_unresolved_sites_mark_without_an_edge() {
        let mut model = model();
        symbols(
            &mut model,
            "src/a.rs",
            vec![member("twice", 1, 4), member("helper", 6, 6)],
        );
        let id = model.file(Path::new("src/a.rs")).unwrap();
        let generation = model.state(id).unwrap().generation;
        let twice = model.symbol_at(id, (1, 3)).unwrap();
        let calls = || Update::Calls {
            file: PathBuf::from("src/a.rs"),
            generation,
            function: (1, 3),
            found: vec![Found::unresolved(
                Some((1, 3)),
                PathBuf::from("src/a.rs"),
                2,
            )],
            took: Duration::ZERO,
        };
        assert_eq!(model.apply(calls()), Changed::Edges);
        assert!(model.calls_known(twice));
        assert_eq!(
            model.node(twice).incomplete,
            Some(Incomplete::Unresolved { sites: 2 })
        );
        assert_eq!(model.edges().count(), 0);
        // asked twice (two plans racing), applied once
        assert_eq!(model.apply(calls()), Changed::Nothing);
    }

    fn callers(model: &mut Model, file: &str, function: (u32, u32), from: Vec<Caller>) -> Changed {
        let id = model.file(Path::new(file)).unwrap();
        let generation = model.state(id).unwrap().generation;
        model.apply(Update::Callers {
            file: PathBuf::from(file),
            generation,
            function,
            callers: from,
            error: None,
            took: Duration::ZERO,
        })
    }

    #[test]
    fn callers_wait_for_their_files_symbols_and_bind_to_their_functions() {
        let mut model = model();
        symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
        let b = model.file(Path::new("src/b.rs")).unwrap();
        let go = model.symbol_at(b, (0, 3)).unwrap();
        let caller = Caller {
            path: PathBuf::from("/repo/src/a.rs"),
            at: (1, 3),
            count: 2,
        };
        // outside the repository: no place of it
        let outside = Caller {
            path: PathBuf::from("/elsewhere/lib.rs"),
            at: (0, 0),
            count: 1,
        };
        assert_eq!(
            callers(&mut model, "src/b.rs", (0, 3), vec![caller, outside]),
            Changed::Nothing
        );
        // answered, but a.rs's symbols aren't known yet: waiting for them
        assert!(model.callers_answered(go));
        assert!(!model.callers_known(go));
        assert_eq!(
            model.callers_waiting(),
            vec![model.file(Path::new("src/a.rs")).unwrap()]
        );
        symbols(&mut model, "src/a.rs", vec![member("run", 1, 10)]);
        assert!(model.callers_known(go));
        let edges: Vec<&Edge> = model.edges().collect();
        assert_eq!(edges.len(), 1);
        assert_eq!(
            (model.node(edges[0].from).name.as_str(), edges[0].to),
            ("run", go)
        );
        assert_eq!(edges[0].count, 2);
        // outgoing calls found the same sites: the count stays
        let a = model.file(Path::new("src/a.rs")).unwrap();
        let generation = model.state(a).unwrap().generation;
        model.apply(Update::Calls {
            file: PathBuf::from("src/a.rs"),
            generation,
            function: (1, 3),
            found: vec![Found {
                from: Some((1, 3)),
                to: Target::File {
                    path: PathBuf::from("src/b.rs"),
                    at: Some((0, 3)),
                },
                count: 2,
                incomplete: None,
            }],
            took: Duration::ZERO,
        });
        assert_eq!(
            model.edges().map(|edge| edge.count).collect::<Vec<_>>(),
            [2]
        );
        // any change asks every function's callers again
        model.invalidate(Path::new("README.md"), Why::Changed { lines: 0 });
        assert!(!model.callers_known(go) && !model.callers_answered(go));
    }

    #[test]
    fn a_failed_answer_of_callers_is_remembered_until_a_change() {
        let mut model = model();
        symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
        let b = model.file(Path::new("src/b.rs")).unwrap();
        let go = model.symbol_at(b, (0, 3)).unwrap();
        let generation = model.state(b).unwrap().generation;
        model.apply(Update::Callers {
            file: PathBuf::from("src/b.rs"),
            generation,
            function: (0, 3),
            callers: Vec::new(),
            error: Some("timeout".into()),
            took: Duration::ZERO,
        });
        assert!(model.callers_failed(go) && model.callers_answered(go));
        assert!(!model.callers_known(go));
        model.invalidate(Path::new("src/a.rs"), Why::Edited { lines: 3 });
        assert!(!model.callers_failed(go));
    }

    #[test]
    fn the_graph_counts_fields_and_puts_impl_blocks_under_their_type() {
        let mut model = model();
        let field = |name: &str, line: u32| Symbol {
            callable: false,
            ..member(name, line, line)
        };
        let container = |name: &str, start: u32, end: u32, children: Vec<Symbol>| Symbol {
            container: true,
            callable: false,
            children,
            ..member(name, start, end)
        };
        symbols(
            &mut model,
            "src/a.rs",
            vec![
                container("Shape", 1, 3, vec![field("x", 2), field("y", 3)]),
                container("Circle", 4, 5, vec![field("r", 5)]),
                container("impl Shape", 6, 9, vec![member("area", 7, 9)]),
                container(
                    "impl From<Shape> for Circle",
                    10,
                    12,
                    vec![member("from", 11, 12)],
                ),
            ],
        );
        let (graph, ids) = model.graph();
        let shape = graph.find("src/a.rs > Shape").unwrap();
        assert_eq!(graph.node(shape).detail.as_deref(), Some("2 fields"));
        assert!(graph.find("src/a.rs > Shape > area").is_some());
        assert!(graph.find("src/a.rs > Circle > from").is_some());
        assert!(graph.find("src/a.rs > Shape > x").is_none());
        assert!(graph.find("src/a.rs > impl Shape").is_none());
        // an edge to a field or an impl block goes to the type
        let file = model.file(Path::new("src/a.rs")).unwrap();
        let x = model.symbol_at(file, (2, 3)).unwrap();
        assert_eq!(ids[&x], shape);
    }

    #[test]
    fn a_symbol_keeps_what_it_is_when_it_becomes_a_type_for_its_members() {
        let mut model = model();
        let with = |what: SymbolKind, symbol: Symbol| Symbol { what, ..symbol };
        let module = Symbol {
            container: true,
            callable: false,
            children: vec![member("one", 2, 3), member("two", 4, 5)],
            ..member("cycles", 1, 6)
        };
        let constant = Symbol {
            callable: false,
            detail: Some("usize".into()),
            ..member("MAX", 7, 7)
        };
        symbols(
            &mut model,
            "src/a.rs",
            vec![
                with(SymbolKind::Module, module),
                with(SymbolKind::Constant, constant),
            ],
        );
        let (graph, _) = model.graph();
        let cycles = graph.find("src/a.rs > cycles").unwrap();
        assert_eq!(graph.node(cycles).kind, vortex_codex_layout::Kind::Type);
        assert_eq!(graph.node(cycles).what, SymbolKind::Module);
        let max = graph.find("src/a.rs > MAX").unwrap();
        assert_eq!(graph.node(max).what, SymbolKind::Constant);
        assert_eq!(graph.node(max).detail.as_deref(), Some("usize"));
    }

    fn related(
        model: &mut Model,
        file: &str,
        symbol: (u32, u32),
        relation: Relation,
        places: Vec<(&str, (u32, u32))>,
        first: bool,
        done: bool,
    ) -> Changed {
        let id = model.file(Path::new(file)).unwrap();
        let generation = model.state(id).unwrap().generation;
        model.apply(Update::Related {
            file: PathBuf::from(file),
            generation,
            symbol,
            relation,
            places: places
                .into_iter()
                .map(|(path, at)| Place {
                    path: PathBuf::from(path),
                    at,
                })
                .collect(),
            outside: Vec::new(),
            first,
            done,
            error: None,
        })
    }

    #[test]
    fn references_stream_in_bind_to_their_symbols_and_go_with_a_change() {
        let mut model = model();
        symbols(&mut model, "src/a.rs", vec![member("run", 0, 9)]);
        symbols(
            &mut model,
            "src/b.rs",
            vec![member("main", 0, 9), member("help", 10, 19)],
        );
        let (a, b) = (
            model.file(Path::new("src/a.rs")).unwrap(),
            model.file(Path::new("src/b.rs")).unwrap(),
        );
        let run = model.symbol_at(a, (0, 3)).unwrap();
        let main = model.symbol_at(b, (0, 3)).unwrap();
        model.ask_related(run, Relation::References);
        assert_eq!(
            model.related_state(run, Relation::References),
            RelatedState::Loading { count: 0 }
        );
        // two batches, then the end
        let first = vec![("/repo/src/b.rs", (4, 8)), ("/repo/src/b.rs", (2, 8))];
        related(
            &mut model,
            "src/a.rs",
            (0, 3),
            Relation::References,
            first,
            true,
            false,
        );
        let second = vec![("/repo/src/b.rs", (12, 1)), ("/repo/README.md", (1, 0))];
        related(
            &mut model,
            "src/a.rs",
            (0, 3),
            Relation::References,
            second,
            false,
            false,
        );
        assert_eq!(
            model.related_state(run, Relation::References),
            RelatedState::Loading { count: 4 }
        );
        related(
            &mut model,
            "src/a.rs",
            (0, 3),
            Relation::References,
            vec![],
            false,
            true,
        );
        assert_eq!(
            model.related_state(run, Relation::References),
            RelatedState::Ready
        );
        // the first reference inside main, to open the editor there
        assert_eq!(model.reference_in(run, main).unwrap().at, (2, 8));
        // in the graph: an edge from each symbol (or file) holding references, at its first line
        let (graph, ids) = model.graph();
        let edges: Vec<(String, u32, Option<u32>)> = graph
            .edges()
            .iter()
            .filter(|edge| edge.kind == EdgeKind::References && edge.to == ids[&run])
            .map(|edge| (graph.path(edge.from), edge.count, edge.line))
            .collect();
        assert_eq!(edges.len(), 3, "{edges:?}");
        assert!(
            edges.contains(&("src/b.rs > main".to_string(), 2, Some(2))),
            "{edges:?}"
        );
        assert!(
            edges.contains(&("README.md".to_string(), 1, Some(1))),
            "{edges:?}"
        );
        // a dropped answer is asked again; the next answer's first batch starts afresh
        model.drop_related(run, Relation::References);
        assert_eq!(
            model.related_state(run, Relation::References),
            RelatedState::Ready
        );
        model.invalidate(Path::new("src/b.rs"), Why::Edited { lines: 3 });
        assert_eq!(
            model.related_state(run, Relation::References),
            RelatedState::NotAsked
        );
        model.ask_related(run, Relation::References);
        let again = vec![("/repo/src/b.rs", (12, 1))];
        related(
            &mut model,
            "src/a.rs",
            (0, 3),
            Relation::References,
            again,
            false,
            false,
        );
        model.drop_related(run, Relation::References);
        assert_eq!(
            model.related_state(run, Relation::References),
            RelatedState::NotAsked
        );
        let fresh = vec![("/repo/src/b.rs", (12, 1))];
        related(
            &mut model,
            "src/a.rs",
            (0, 3),
            Relation::References,
            fresh,
            true,
            true,
        );
        assert_eq!(
            model.related_state(run, Relation::References),
            RelatedState::Ready
        );
    }

    #[test]
    fn coupled_files_become_edges_with_their_commits() {
        let mut model = model();
        let mut counter = crate::coupling::Counter::default();
        for _ in 0..4 {
            counter.add(&[PathBuf::from("src/a.rs"), PathBuf::from("src/b.rs")]);
        }
        counter.add(&[PathBuf::from("src/a.rs"), PathBuf::from("gone.rs")]);
        model.set_coupling(&counter.coupling(), Path::new("/repo"));
        model.set_history(History::Done {
            walked: 5,
            head: "abc".into(),
        });
        let (graph, ids) = model.graph();
        let a = ids[&model.file(Path::new("src/a.rs")).unwrap()];
        let b = ids[&model.file(Path::new("src/b.rs")).unwrap()];
        let coupled: Vec<(NodeId, u32)> = Vec::new();
        let _ = coupled;
        let edge = graph
            .edges()
            .iter()
            .find(|edge| edge.kind == EdgeKind::ChangesWith && edge.from == a)
            .unwrap();
        assert_eq!((edge.to, edge.count), (b, 4));
        assert_eq!(graph.node(a).commits, 5);
        // a file not in the model is left out
        assert_eq!(
            graph
                .edges()
                .iter()
                .filter(|edge| edge.kind == EdgeKind::ChangesWith)
                .count(),
            2
        );
    }

    #[test]
    fn a_definition_outside_the_repository_is_a_used_part_of_its_package() {
        let mut model = model();
        let field = Symbol {
            callable: false,
            ..member("config", 0, 1)
        };
        symbols(&mut model, "src/a.rs", vec![field]);
        let a = model.file(Path::new("src/a.rs")).unwrap();
        let config = model.symbol_at(a, (0, 3)).unwrap();
        let generation = model.state(a).unwrap().generation;
        model.apply(Update::Related {
            file: PathBuf::from("src/a.rs"),
            generation,
            symbol: (0, 3),
            relation: Relation::TypeDefinition,
            places: Vec::new(),
            outside: vec![Target::Dependency {
                name: "serde".into(),
                part: Some(Part {
                    name: "Value".into(),
                    file: "src/value.rs".into(),
                    path: PathBuf::from("/cargo/serde/src/value.rs"),
                    at: (10, 4),
                    site: None,
                }),
            }],
            first: true,
            done: true,
            error: None,
        });
        assert_eq!(model.packages(), ["serde"]);
        let serde = model.package("serde").unwrap();
        let (graph, ids) = model.graph();
        let part = graph.find(" > serde > Value");
        let edge = graph
            .edges()
            .iter()
            .find(|edge| edge.kind == EdgeKind::TypeDefinition)
            .unwrap();
        assert_eq!(edge.from, ids[&config]);
        assert_eq!(Some(edge.to), part, "{}", graph.path(edge.to));
        assert_eq!(graph.node(edge.to).parent, Some(ids[&serde]));
        // its docs are asked at its definition, there being no site in the repository
        let part = model.node(serde).children[0];
        let place = model.part_place(part).unwrap();
        assert!(place.site.is_none());
        assert_eq!(place.definition.at, (10, 4));
    }
}
