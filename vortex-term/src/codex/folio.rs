//! The Folio: a screen beside Codex's Index that shows only what was chosen (files, symbols,
//! packages, the used parts of a package) and only the relations among it.
//!
//! - **The model** is the layout crate's [`Folio`]: a plain list of items (by their paths in
//!   the graph, kept across the graph's rebuilds) and the relations found among them, with each
//!   card's slot. Nothing in it is tied to the screen, so that a later Folio can be a Markdown
//!   document with diagram blocks, and its slots stored.
//! - **The state** ([`FolioState`]) lives in the Codex session: made the first time the Folio
//!   opens or something is sent to it, kept until it is cleared or the session ends (another
//!   repository, the editor quits). Nothing is written to disk.
//! - **The screen** ([`FolioScreen`]) is a window of its own: in a split beside Codex, or alone
//!   when Codex isn't open. It holds a lease on the session, so that what the Folio asked goes
//!   on while only the Folio is open. `Esc` or `:q` closes the window; the Folio stays.
//! - **Asked on demand**, only for the items on it: their files' symbols, a file's imports, a
//!   function's calls (a type's methods'), a symbol's references, an interface's
//!   implementations, a field's or a constant's type. Each when a server answers it.
//! - **Stories**: a symbol with its users (the functions or files its references are in), its
//!   callers, its callees or its implementations. They are added as the answers arrive
//!   (references stream in), until the relation is answered and the map holds it.
//! - **Bound to a document**: the window can show a diagram block of a Folio document instead (see
//!   `crate::folios` and docs/guide/codex/folio-documents.md). The block's text is then the one
//!   source of truth: the window's Folio is made from it whenever it changes (a hand edit, an
//!   undo), and what the window does (a send, a story, `d`) is written into it at once, as an edit
//!   of the document. The session's own Folio is set aside meanwhile, and comes back when the block
//!   is let go ([`unbind`]).

pub mod screen;

use std::path::{Path, PathBuf};

use vortex_codex::lsp::Ask;
use vortex_codex::model::{Model, NodeId};
use vortex_codex_layout::block;
use vortex_codex_layout::folio::{self as layout, Folio, Page};
use vortex_codex_layout::{Graph, NodeId as GraphId};
use vortex_view::{DocumentId, Editor};

use super::session::{self, Lease, Owner, Session};

pub use screen::KIND;

mod document;
mod draw;
mod keys;
mod lookup;
mod send;
mod stories;
mod wants;

pub use document::*;
pub use draw::*;
pub use keys::*;
pub use lookup::*;
pub use send::*;
pub use stories::*;
pub use wants::*;

/// The methods of a type whose calls are asked at most, and its fields whose types.
const PER_TYPE: usize = 32;

/// What a symbol brings with it to the Folio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Story {
    /// The functions (or files) its references are in.
    Users,
    Callers,
    Callees,
    Implementations,
}

impl Story {
    pub fn name(self) -> &'static str {
        match self {
            Story::Users => "users",
            Story::Callers => "callers",
            Story::Callees => "callees",
            Story::Implementations => "implementations",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "users" | "references" => Story::Users,
            "callers" => Story::Callers,
            "callees" | "calls" => Story::Callees,
            "implementations" => Story::Implementations,
            _ => return None,
        })
    }

    /// The server request it needs.
    fn ask(self) -> Ask {
        match self {
            Story::Users => Ask::References,
            Story::Callers | Story::Callees => Ask::CallHierarchy,
            Story::Implementations => Ask::Implementation,
        }
    }
}

/// Something sent before Codex had read it: added once the map has it.
#[derive(Debug, Clone)]
struct Pending {
    file: PathBuf,
    /// A place in the file: the symbol there; none for the file.
    at: Option<(u32, u32)>,
    /// A symbol of the file, by its path in it (`Type > method`).
    symbol: Option<String>,
    story: Option<Story>,
}

impl Pending {
    /// Its path as the graph of the repository at `root` names it.
    fn path(&self, root: &Path) -> String {
        let file = self.file.strip_prefix(root).unwrap_or(&self.file);
        let file = file.to_string_lossy();
        match &self.symbol {
            Some(symbol) => format!("{file} > {symbol}"),
            None => file.into_owned(),
        }
    }
}

/// A cleared Folio, which `u` brings back.
#[derive(Debug)]
struct Cleared {
    folio: Folio,
    cursor: Option<String>,
    scroll: (usize, usize),
}

/// The Folio, kept in the Codex session.
#[derive(Debug, Default)]
pub struct FolioState {
    pub folio: Folio,
    /// Counts the changes to the Folio (items, relations, slots, facts): drawings made for an
    /// older one are stale.
    pub version: u64,
    /// The stories still coming in: the symbol and what it brings.
    stories: Vec<(NodeId, Story)>,
    pending: Vec<Pending>,
    /// Why something sent couldn't be added, to say.
    refused: Option<String>,
    /// The card under the cursor, by its path, and the page's scroll: kept when the window
    /// closes, so that it opens again as it was.
    pub cursor: Option<String>,
    pub scroll: (usize, usize),
    /// The map the Folio was last refreshed with.
    refreshed: u64,
    /// The Folio as it was before the last clear (`D`), with its cursor and scroll, for `u`.
    cleared: Option<Cleared>,
    /// The items' nodes in the graph, for the marks in Codex: for the map's version and the
    /// Folio's.
    marks: Option<((u64, u64), Vec<GraphId>)>,
    /// The diagram block the window shows, if it is bound to one.
    pub binding: Option<Binding>,
    /// The session's Folio, set aside while the window is bound.
    unbound: Option<Unbound>,
}

/// The diagram block of a Folio document the window shows. Its text is the truth; this keeps
/// what it said when last read or written.
#[derive(Debug)]
pub struct Binding {
    pub doc: DocumentId,
    /// The document's file and its repository's root.
    pub path: PathBuf,
    pub root: PathBuf,
    /// Which diagram block of the document, from 0.
    pub index: usize,
    /// The block, as last read from the document or written to it.
    pub diagram: block::Diagram,
    /// The lines of the block that weren't read.
    pub problems: usize,
    /// The document's pin is HEAD (or it has none): the relations found today are written with
    /// what the window adds, all of them. Else only those touching what it adds.
    pub live: bool,
    /// The pin's commit, as last read.
    pin: Option<String>,
    /// The document's version when last read or written.
    doc_version: i32,
    /// The Folio's version when it was last made from the block or written to it: a newer one
    /// is a change by the window, to write.
    seen: u64,
    /// The block's text to write into the document, when the window changed it.
    write: Option<String>,
    /// Edits written but not yet an undo step: they become one when the stories are in.
    uncommitted: bool,
    /// The Folio was last made with all of its items' facts in: compared with today.
    pub compared: bool,
}

/// The session's Folio, as it was when the window was bound to a block.
#[derive(Debug)]
struct Unbound {
    folio: Folio,
    cursor: Option<String>,
    scroll: (usize, usize),
    stories: Vec<(NodeId, Story)>,
    pending: Vec<Pending>,
    cleared: Option<Cleared>,
}

impl FolioState {
    /// The items' nodes in the map's graph (those it has), for the marks in the Index and the
    /// Atlas.
    pub fn marks(&mut self, version: u64, graph: &Graph) -> &[GraphId] {
        let key = (version, self.version);
        if self.marks.as_ref().is_none_or(|(at, _)| *at != key) {
            let ids = self.folio.ids(graph).into_iter().flatten().collect();
            self.marks = Some((key, ids));
        }
        &self.marks.as_ref().expect("just made").1
    }

    /// The cursor's item, as an index.
    fn cursor_index(&self) -> Option<usize> {
        self.cursor
            .as_deref()
            .and_then(|path| self.folio.position(path))
            .or_else(|| (!self.folio.is_empty()).then_some(0))
    }

    /// Whether a story is still coming in, and what it is (for the header).
    fn loading_stories(&self, model: &Model) -> Vec<String> {
        self.stories
            .iter()
            .map(|&(symbol, story)| format!("{} of {}", story.name(), model.node(symbol).name))
            .collect()
    }
}

/// The marks of the items on the Folio in `map`'s graph, if there is a Folio (for the Index
/// and the Atlas). With the Folio's version.
pub fn marks(session: &mut Session) -> Option<(u64, Vec<GraphId>)> {
    let version = session.version;
    let (Some(state), Some(map)) = (session.folio.as_mut(), session.map.as_ref()) else {
        return None;
    };
    let ids = state.marks(version, &map.graph).to_vec();
    Some((state.version, ids))
}

/// What a key on the Folio did.
pub enum KeyResult {
    Ignored,
    Consumed,
    /// Close the Folio's window.
    Close,
    /// Open this file at this line in the editor.
    Open(PathBuf, Option<usize>),
    /// Show this node in Codex's Index.
    Index(NodeId),
}

/// The Folio's screen: its window's state. The Folio itself is the session's.
pub struct FolioScreen {
    root: PathBuf,
    lease: Option<Lease>,
    /// The last page: for the Folio's version and the canvas's size.
    page: Option<((u64, usize, usize), Page)>,
    /// The last drawing of the page, cropped to the canvas.
    drawing: Option<layout::FolioDrawing>,
    /// What was last asked, and for which state (the session's epoch, the Folio's version).
    asked: Option<((u64, u64), u64)>,
}

impl FolioScreen {
    pub fn new(root: PathBuf, lease: Lease) -> Self {
        Self {
            root,
            lease: Some(lease),
            page: None,
            drawing: None,
            asked: None,
        }
    }

    /// The last page, for tests.
    pub fn page(&self) -> Option<&Page> {
        self.page.as_ref().map(|(_, page)| page)
    }

    /// The last drawing, for tests.
    pub fn drawing(&self) -> Option<&layout::FolioDrawing> {
        self.drawing.as_ref()
    }

    fn ensure_lease(&mut self, editor: &Editor) {
        if self.lease.is_none() {
            self.lease = Some(session::acquire_for(editor, &self.root, Owner::Folio));
        }
    }
}
