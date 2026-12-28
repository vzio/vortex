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
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub use offers::{Holder, Offer, Offering, Offers, Spot};
pub use vortex_codex_layout::EdgeKind;
use vortex_codex_layout::{Kind as GraphKind, SymbolKind};

use crate::rules::Rules;

mod access;
mod apply;
mod build;
mod graph;
mod lines;
mod offers;
#[cfg(test)]
mod tests;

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
    /// Where its name is.
    pub name_at: Option<(u32, u32)>,
    /// The server's one line about it: a signature, a type.
    pub detail: Option<String>,
    /// A symbol's visibility, when known (see [`Symbol::public`]).
    pub public: Option<bool>,
    /// A function's branches, as tree-sitter counts them.
    pub branches: Option<u32>,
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
    /// The program starts there, as the language's tags query says: a function, or a code file,
    /// counted with its sites.
    pub entry: bool,
    /// A trait or an interface (the server's symbol kind says so): it has implementations, and
    /// so do its methods.
    pub interface: bool,
    /// What a symbol is (a module, a constant...), kept when it becomes a type for its members.
    pub what: SymbolKind,
    /// The settings' patterns name it: it stands aside ([`crate::rules`]).
    pub aside: bool,
    /// How many of a code file's lines are tests, as tree-sitter counts them with its sites; the
    /// last count until it is counted again. A symbol that is a test stands aside.
    pub tests: u32,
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
    /// Tree-sitter saw call sites (or imports) the server resolved to nothing: calls through
    /// trait objects, callbacks, dynamic dispatch, macros.
    Unresolved { sites: u32 },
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
    /// The lines (from 0) of its sites in the file of `from`, sorted: a call's.
    pub lines: Vec<u32>,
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
/// in its file, and where the calls are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub path: PathBuf,
    pub at: (u32, u32),
    pub sites: Vec<(u32, u32)>,
}

/// A symbol of a file, as a server (or the tags query) gives it, with its members.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    /// What it is, as the server's symbol kind or the tags query's capture says (`container`
    /// only tells what has members).
    pub what: SymbolKind,
    pub container: bool,
    pub callable: bool,
    /// A function's branches, when the language's tags query counts them (`@branch`).
    pub branches: Option<u32>,
    pub span: Span,
    /// Its name's position: where to ask the server about it.
    pub name_at: (u32, u32),
    pub detail: Option<String>,
    /// The program starts there, when the language's tags query says (`@entry`).
    pub entry: bool,
    /// Whether it is visible outside its file or module (`pub`, exported, capitalized...), when
    /// the language's tags query says (`@public`).
    pub public: Option<bool>,
    /// A trait or an interface (`SymbolKind::INTERFACE`).
    pub interface: bool,
    /// A test, or a module of tests, when the language's tags query says (`@test`).
    pub test: bool,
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

/// What the Bibliography asks of one symbol at its name, each answered on demand and kept until a
/// file of the repository changes.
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
    /// Calls that have the symbol's name, and that its server doesn't tell of ([`crate::named`]):
    /// only the name says that they may be of it.
    Named,
    /// Its life ([`crate::life`]), of a type, a field or a variable: the screen's session holds it,
    /// and only whether it is told is known here.
    Life,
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
    /// Done, over `walked` commits from HEAD at `head`; `cut` when there may be older ones.
    Done {
        walked: usize,
        head: String,
        cut: bool,
    },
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
    /// The lines of the sites in the file, where the answer tells them (calls).
    pub lines: Vec<u32>,
    pub incomplete: Option<Incomplete>,
}

impl Found {
    /// No edge, only the mark of `sites` unresolved sites on `from` (in the file at `path`).
    pub fn unresolved(from: Option<(u32, u32)>, path: PathBuf, sites: u32) -> Self {
        Self {
            from,
            to: Target::File { path, at: None },
            count: 0,
            lines: Vec::new(),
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
        /// Found after the answer ([`crate::named`]): added to it.
        more: bool,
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
    /// Nothing answered `asked` of the symbol at `path` (`Type > method`): not asked again until
    /// a file changes.
    Unanswered {
        file: PathBuf,
        generation: u64,
        path: String,
        asked: Asked,
        error: String,
    },
}

/// What was asked of one symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Calls,
    Callers,
    Related(Relation),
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
    /// The functions whose calls no server could tell.
    calls_failed: std::collections::HashSet<NodeId>,
    /// Counts the times answers were dropped to be asked again.
    round: u64,
    callers_pending: HashMap<NodeId, Vec<Caller>>,
    /// The used parts of packages, by package, file and name; and where the repository uses
    /// each (a file and an import site, for its docs) or where it is defined.
    parts: HashMap<(NodeId, String, String), NodeId>,
    part_places: HashMap<NodeId, PartPlace>,
    /// What packages offer from outside, as asked ([`offers`]).
    offers: HashMap<NodeId, offers::Held>,
    offered: HashMap<NodeId, Offer>,
    /// What symbols relate to, as asked ([`Update::Related`]).
    related: HashMap<(NodeId, Relation), Related>,
    /// The walk of the history, and what it found: each file's coupled files with the commits
    /// they shared, and each such file's commits in the window.
    history: History,
    coupled: HashMap<NodeId, Vec<(NodeId, u32)>>,
    commits: HashMap<NodeId, u32>,
    /// Each file's and folder's commits in the last 90 days of the history, and when each file
    /// last changed ([`crate::recent`]).
    recent: HashMap<NodeId, u32>,
    touched: HashMap<NodeId, i64>,

    /// Which files and folders stand aside by their paths.
    rules: Arc<Rules>,
    /// The files that git's attributes call generated or vendored: they stand aside.
    generated: std::collections::HashSet<NodeId>,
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
