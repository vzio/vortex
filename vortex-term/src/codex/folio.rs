//! The Folio (this fork): a screen beside Codex's Index that shows only what was chosen (files,
//! symbols, packages, the used parts of a package) and only the relations among it.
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
//! - **Bound to a document**: the window can show a diagram block of a Folio document instead
//!   (see `crate::folios` and FORK.md, "Folio documents"). The block's text is then the one
//!   source of truth: the window's Folio is made from it whenever it changes (a hand edit, an
//!   undo), and what the window does (a send, a story, `d`) is written into it at once, as an
//!   edit of the document. The session's own Folio is set aside meanwhile, and comes back when
//!   the block is let go ([`unbind`]).

pub mod screen;

use std::path::{Path, PathBuf};

use tui::buffer::Buffer as Surface;
use vortex_codex::lsp::Ask;
use vortex_codex::model::{Load, Model, NodeId, NodeKind, RelatedState, Relation};
use vortex_codex_layout::block;
use vortex_codex_layout::folio::{self as layout, Folio, FolioView, Ink, ItemKind, Page};
use vortex_codex_layout::sections::{self, SectionKind};
use vortex_codex_layout::{Direction, EdgeKind, Graph, Kind, NodeId as GraphId};
use vortex_view::{
    graphics::{Modifier, Rect, Style},
    input::KeyEvent,
    keyboard::{KeyCode, KeyModifiers},
    screen::{Placement, Screen, ScreenId},
    tree::Layout,
    DocumentId, Editor,
};

use super::session::{self, Lease, Map, Owner, Session, Wants};
use crate::ui::keyhelp::KeyHelp;

pub use screen::KIND;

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

/// Something sent before the model knew the repository (the very first send, from a buffer):
/// added once the map has it.
#[derive(Debug, Clone)]
struct Pending {
    file: PathBuf,
    /// A place in the file: the symbol there; none for the file.
    at: Option<(u32, u32)>,
    story: Option<Story>,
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

/// A function's functions: itself, or a type's methods (at most `most`).
fn functions_of(model: &Model, id: NodeId, most: usize) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack = vec![id];
    while let Some(id) = stack.pop() {
        let node = model.node(id);
        if node.gone || out.len() >= most {
            continue;
        }
        match node.kind {
            NodeKind::Member { callable: true } => out.push(id),
            NodeKind::Type => stack.extend(node.children.iter().rev().copied()),
            _ => {}
        }
    }
    out
}

/// Whether `id` is an interface (a trait), or a method of one.
fn is_interface(model: &Model, id: NodeId) -> bool {
    let node = model.node(id);
    node.interface
        || (matches!(node.kind, NodeKind::Member { .. })
            && node
                .parent
                .is_some_and(|parent| model.node(parent).interface))
}

fn is_code(model: &Model, file: NodeId) -> bool {
    matches!(model.node(file).kind, NodeKind::File { code: true, .. })
}

fn symbols_ready(model: &Model, file: NodeId) -> bool {
    matches!(
        model.state(file).map(|state| &state.symbols),
        Some(Load::Ready { .. } | Load::Failed(_))
    )
}

/// Whether a story may take the file `id` (an entry bound to a file, not to a symbol of it):
/// a file whose symbols aren't known yet waits for them (its entries bind to its functions once
/// they are), and so does one whose symbols the map doesn't hold yet (`behind`).
fn file_entry(map: &Map, model: &Model, behind: u64, id: GraphId) -> bool {
    let Some(&file) = map.to_model.get(&id) else {
        return false;
    };
    !is_code(model, file) || (symbols_ready(model, file) && behind == 0)
}

/// The node a user of a symbol stands for: the function its reference is in, else its file
/// (see [`file_entry`]). `None` for what is outside the repository.
fn user_of(map: &Map, model: &Model, behind: u64, mut id: GraphId) -> Option<GraphId> {
    let graph = &map.graph;
    loop {
        let node = graph.node(id);
        match node.kind {
            Kind::Member if node.callable => return Some(id),
            Kind::File => return file_entry(map, model, behind, id).then_some(id),
            Kind::Repo | Kind::Folder | Kind::Dependency => return None,
            Kind::Type | Kind::Member => id = node.parent?,
        }
    }
}

/// The section a story takes its entries from (users: the references, grouped).
fn story_section(story: Story) -> Option<SectionKind> {
    match story {
        Story::Callers => Some(SectionKind::Callers),
        Story::Callees => Some(SectionKind::Callees),
        Story::Implementations => Some(SectionKind::Implementations),
        Story::Users => None,
    }
}

/// The items a story brings so far (the symbol first), in the graph.
fn story_items(
    map: &Map,
    model: &Model,
    behind: u64,
    symbol: NodeId,
    story: Story,
) -> Vec<GraphId> {
    let Some(&id) = map.to_graph.get(&symbol) else {
        return Vec::new();
    };
    let (graph, facts) = (&map.graph, &map.facts);
    let mut items = vec![id];
    let mut push = |item: GraphId| {
        if !items.contains(&item) {
            items.push(item);
        }
    };
    match story_section(story) {
        Some(kind) => {
            for item in sections::section(graph, facts, id, kind).items {
                if graph.node(item).kind != Kind::File || file_entry(map, model, behind, item) {
                    push(item);
                }
            }
        }
        None => {
            let mut users: Vec<GraphId> = facts
                .edges_in(graph, id, EdgeKind::References)
                .filter_map(|edge| user_of(map, model, behind, edge.from))
                .filter(|&user| user != id && !graph.contains(id, user))
                .collect();
            users.sort_unstable();
            users.dedup();
            for user in users {
                push(user);
            }
        }
    }
    items
}

/// The files whose symbols a story waits for: entries bound to a file whose symbols aren't
/// known (they bind to its functions once they are).
fn story_waiting(map: &Map, model: &Model, symbol: NodeId, story: Story) -> Vec<NodeId> {
    let Some(&id) = map.to_graph.get(&symbol) else {
        return Vec::new();
    };
    let (graph, facts) = (&map.graph, &map.facts);
    let entries: Vec<GraphId> = match story_section(story) {
        Some(kind) => sections::section(graph, facts, id, kind).items,
        None => facts
            .edges_in(graph, id, EdgeKind::References)
            .map(|edge| edge.from)
            .collect(),
    };
    let mut files: Vec<NodeId> = entries
        .into_iter()
        .filter(|&entry| graph.node(entry).kind == Kind::File)
        .filter_map(|entry| map.to_model.get(&entry).copied())
        .filter(|&file| is_code(model, file) && !symbols_ready(model, file))
        .collect();
    files.sort_unstable();
    files.dedup();
    files
}

/// Whether a server answers `ask` for the file of `id`.
fn answers(editor: &Editor, model: &Model, id: NodeId, ask: Ask) -> bool {
    model
        .file_of(id)
        .is_some_and(|file| session::answers(editor, &model.root.join(model.path(file)), ask))
}

/// Whether the story is all in: its relation answered (or no server answers it), the symbols of
/// its entries' files known, and a map made since holding it.
fn story_done(
    map: &Map,
    model: &Model,
    editor: &Editor,
    behind: u64,
    symbol: NodeId,
    story: Story,
) -> bool {
    if model.node(symbol).gone || !answers(editor, model, symbol, story.ask()) {
        return true;
    }
    let answered = match story {
        Story::Callers => functions_of(model, symbol, usize::MAX)
            .iter()
            .all(|&f| model.callers_known(f) || model.callers_failed(f)),
        Story::Callees => {
            let failed = model.file_of(symbol).is_some_and(|file| {
                matches!(
                    model.state(file).map(|state| &state.calls),
                    Some(Load::Failed(_))
                )
            });
            failed
                || functions_of(model, symbol, usize::MAX)
                    .iter()
                    .all(|&f| model.calls_known(f))
        }
        Story::Implementations => matches!(
            model.related_state(symbol, Relation::Implementations),
            RelatedState::Ready | RelatedState::Failed(_)
        ),
        Story::Users => matches!(
            model.related_state(symbol, Relation::References),
            RelatedState::Ready | RelatedState::Failed(_)
        ),
    };
    answered && behind == 0 && story_waiting(map, model, symbol, story).is_empty()
}

/// Inside the session: what was sent before the map was there, the relations and facts after
/// the map was made again, and what the stories brought since.
pub fn advance(session: &mut Session, editor: &Editor) {
    let behind = session.maps_behind();
    let version = session.version;
    let Session {
        folio, map, model, ..
    } = session;
    if let Some(state) = folio.as_mut().filter(|state| state.binding.is_some()) {
        // what the window did since, written first; then a hand edit of the block, read
        let graph = map.as_ref().map(|map| &map.graph);
        prepare_write(state, graph);
        match read_block(state, editor) {
            None => unbind_state(state),
            Some(true) => rebuild(state, graph, false),
            Some(false) => {}
        }
    }
    let (Some(state), Some(map), Some(model)) = (folio.as_mut(), map.as_ref(), model.as_ref())
    else {
        return;
    };
    for pending in std::mem::take(&mut state.pending) {
        let Some(file) = model.file(&pending.file) else {
            continue;
        };
        // a place waits for its file's symbols
        if pending.at.is_some() && !symbols_ready(model, file) {
            state.pending.push(pending);
            continue;
        }
        let node = pending
            .at
            .and_then(|at| model.symbol_at(file, at))
            .unwrap_or(file);
        let Some(&id) = map.to_graph.get(&node) else {
            state.pending.push(pending);
            continue;
        };
        if state.folio.add(&map.graph, id) {
            state.version += 1;
        }
        state.cursor = Some(map.graph.path(id));
        if let Some(story) = pending.story {
            if !state.stories.contains(&(node, story)) {
                state.stories.push((node, story));
            }
        }
    }
    if state.refreshed != version {
        state.refreshed = version;
        if state.binding.is_some() {
            // the block drawn with today's facts, compared once they are all in
            let complete = behind == 0 && facts_in(map, model, editor, &state.folio);
            rebuild(state, Some(&map.graph), complete);
        } else if state.folio.refresh(&map.graph) {
            state.version += 1;
        }
    } else if state
        .binding
        .as_ref()
        .is_some_and(|binding| !binding.compared && binding.seen == state.version)
        && behind == 0
        && facts_in(map, model, editor, &state.folio)
    {
        // the facts the comparison waits for came in
        rebuild(state, Some(&map.graph), true);
    }
    let mut ended = Vec::new();
    for &(symbol, story) in &state.stories {
        let items = story_items(map, model, behind, symbol, story);
        if state.folio.add_all(&map.graph, &items) > 0 {
            state.version += 1;
        }
        if story_done(map, model, editor, behind, symbol, story) {
            ended.push((symbol, story));
        }
    }
    state.stories.retain(|story| !ended.contains(story));
    if state.binding.is_some() {
        prepare_write(state, Some(&map.graph));
    }
}

/// What the Folio wants asked: for each item, its file's symbols (references bind to them), a
/// file's imports, a function's calls (a type's methods'), a symbol's references (uses), an
/// interface's implementations, the type of a field or a constant (a type's fields'); and what
/// its stories need.
fn wants(map: &Map, model: &Model, state: &FolioState) -> Wants {
    let mut wants = Wants::default();
    item_wants(map, model, &state.folio, &mut wants);
    for &(symbol, story) in &state.stories {
        symbol_file(model, &mut wants, symbol);
        match story {
            Story::Callers => {
                for function in functions_of(model, symbol, usize::MAX) {
                    push(&mut wants.callers, function);
                }
            }
            Story::Callees => {
                for function in functions_of(model, symbol, usize::MAX) {
                    push(&mut wants.calls, function);
                }
            }
            Story::Implementations => push(&mut wants.related, (symbol, Relation::Implementations)),
            Story::Users => push(&mut wants.related, (symbol, Relation::References)),
        }
        for file in story_waiting(map, model, symbol, story) {
            push(&mut wants.symbols, file);
        }
    }
    // what was sent from a buffer, with a place in its file: the file's symbols
    for pending in &state.pending {
        if let Some(file) = model
            .file(&pending.file)
            .filter(|&file| is_code(model, file))
        {
            push(&mut wants.symbols, file);
        }
    }
    wants
}

fn push<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// The file of `id`, for its symbols, if it is code.
fn symbol_file(model: &Model, wants: &mut Wants, id: NodeId) {
    if let Some(file) = model.file_of(id).filter(|&file| is_code(model, file)) {
        push(&mut wants.symbols, file);
    }
}

/// What the items of `folio` want asked (see [`wants`]).
fn item_wants(map: &Map, model: &Model, folio: &Folio, wants: &mut Wants) {
    for id in folio.ids(&map.graph).into_iter().flatten() {
        let Some(&id) = map.to_model.get(&id) else {
            continue;
        };
        let node = model.node(id);
        if node.gone {
            continue;
        }
        symbol_file(model, wants, id);
        let in_code = model.file_of(id).is_some_and(|file| is_code(model, file));
        match node.kind {
            NodeKind::File { code: true, .. } => push(&mut wants.imports, id),
            NodeKind::Member { callable: true } if in_code => push(&mut wants.calls, id),
            NodeKind::Member { callable: false } if in_code => {
                push(&mut wants.related, (id, Relation::TypeDefinition))
            }
            NodeKind::Type if in_code => {
                for function in functions_of(model, id, PER_TYPE) {
                    push(&mut wants.calls, function);
                }
                let fields = node
                    .children
                    .iter()
                    .filter(|&&child| {
                        let child = model.node(child);
                        !child.gone && matches!(child.kind, NodeKind::Member { callable: false })
                    })
                    .take(PER_TYPE);
                for &field in fields {
                    push(&mut wants.related, (field, Relation::TypeDefinition));
                }
            }
            _ => {}
        }
        if in_code && matches!(node.kind, NodeKind::Type | NodeKind::Member { .. }) {
            if is_interface(model, id) {
                push(&mut wants.related, (id, Relation::Implementations));
            }
            push(&mut wants.related, (id, Relation::References));
        }
    }
}

/// What is still coming in for the Folio, for its header: `loading: 2 symbols, 3 calls, users
/// of authenticate`.
fn loading(session: &Session, editor: &Editor) -> String {
    let (Some(state), Some(map), Some(model)) = (&session.folio, &session.map, &session.model)
    else {
        return String::new();
    };
    let wanted = wants(map, model, state);
    let mut parts = Vec::new();
    for (count, noun) in waiting(model, editor, &wanted) {
        if count > 0 {
            parts.push(format!("{count} {noun}"));
        }
    }
    parts.extend(state.loading_stories(model));
    if !state.pending.is_empty() {
        parts.push(format!("{} to add", state.pending.len()));
    }
    match parts.is_empty() {
        true => String::new(),
        false => format!("loading: {}", parts.join(", ")),
    }
}

/// Whether the facts of every item of `folio` are in: each asked and answered, or no server
/// answers it. A diagram block is compared with today's facts only then.
pub fn facts_in(map: &Map, model: &Model, editor: &Editor, folio: &Folio) -> bool {
    let mut wanted = Wants::default();
    item_wants(map, model, folio, &mut wanted);
    waiting(model, editor, &wanted)
        .iter()
        .all(|&(count, _)| count == 0)
}

/// How many of what `wanted` asks are still to come in, by kind.
fn waiting(model: &Model, editor: &Editor, wanted: &Wants) -> [(usize, &'static str); 4] {
    let path = |file: NodeId| model.root.join(model.path(file));
    let symbols = wanted
        .symbols
        .iter()
        .filter(|&&file| !symbols_ready(model, file))
        .count();
    let imports = wanted
        .imports
        .iter()
        .filter(|&&file| {
            session::answers(editor, &path(file), Ask::Definition)
                && !matches!(
                    model.state(file).map(|state| &state.imports),
                    Some(Load::Ready { .. } | Load::Failed(_))
                )
        })
        .count();
    let calls = wanted
        .calls
        .iter()
        .chain(&wanted.callers)
        .filter(|&&function| {
            answers(editor, model, function, Ask::CallHierarchy)
                && !(model.calls_known(function) || model.callers_answered(function))
        })
        .count();
    let related = wanted
        .related
        .iter()
        .filter(|&&(symbol, relation)| {
            answers(editor, model, symbol, session::ask_of(relation))
                && matches!(
                    model.related_state(symbol, relation),
                    RelatedState::NotAsked | RelatedState::Loading { .. }
                )
        })
        .count();
    [
        (symbols, "symbols"),
        (imports, "imports"),
        (calls, "calls"),
        (related, "relations"),
    ]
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

    pub fn render(&mut self, editor: &mut Editor, area: Rect, surface: &mut Surface) {
        self.ensure_lease(editor);
        session::start_servers(editor);
        let theme = editor.theme.clone();
        let inactive = theme.get("ui.text.inactive");
        if area.height < 5 || area.width < 20 {
            return;
        }
        let (width, height) = (area.width as usize, area.height as usize - 3);
        let drawn = session::with(editor, |session| {
            session.sync(editor);
            session.poll();
            session.model.as_ref()?;
            session.folio.get_or_insert_with(FolioState::default);
            advance(session, editor);
            let epoch = session.epoch();
            let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
            let state = session.folio.as_ref()?;
            let key = (epoch, state.version);
            if self.asked != Some(key) {
                self.asked = Some(key);
                let wanted = wants(map, model, state);
                session.want(Owner::Folio, editor, wanted);
            }
            let loading = loading(session, editor);
            let state = session.folio.as_mut()?;
            let page_key = (state.version, width, height);
            if self.page.as_ref().is_none_or(|(at, _)| *at != page_key) {
                self.page = Some((page_key, layout::page(&state.folio, width, height)));
            }
            let (_, page) = self.page.as_ref()?;
            let cursor = state.cursor_index();
            let drawing = layout::view(
                page,
                &FolioView {
                    width,
                    height,
                    cursor,
                    scroll: state.scroll,
                },
            );
            state.scroll = drawing.scroll;
            let info = match cursor {
                Some(at) => layout::describe(&state.folio, at),
                None => String::new(),
            };
            let title = match &state.binding {
                Some(binding) => bound_title(binding),
                None => "Folio".to_string(),
            };
            let header = format!(
                "{title}  {} cards, {} relations  {loading}",
                state.folio.len(),
                state.folio.links.len()
            );
            let legend = layout::legend(page);
            let cursor_rect = cursor.and_then(|at| drawing.cards.get(at).copied().flatten());
            self.drawing = Some(drawing);
            Some((header, legend, info, cursor_rect, state.folio.is_empty()))
        })
        .flatten();
        // what the window did, written into its document's block
        flush(editor);
        let Some((header, legend, info, cursor_rect, empty)) = drawn else {
            let text = format!("scanning {}", self.root.display());
            surface.set_stringn(area.x, area.y, &text, area.width as usize, inactive);
            return;
        };
        surface.set_stringn(area.x, area.y, &header, width, inactive);
        if empty {
            surface.set_stringn(
                area.x + 2,
                area.y + 2,
                "Nothing on the Folio yet: send files and symbols from Codex.",
                width.saturating_sub(2),
                inactive,
            );
        }
        if let Some(drawing) = &self.drawing {
            let selection = theme.codex_cursor();
            let sheet = &drawing.sheet;
            for y in 0..sheet.height.min(height) {
                for x in 0..sheet.width.min(width) {
                    let mark = sheet.get(x, y);
                    let under_cursor =
                        cursor_rect.is_some_and(|rect| rect.contains(x as i32, y as i32));
                    if mark.ch == ' ' && !under_cursor {
                        continue;
                    }
                    let mut style = ink_style(&theme, mark.ink);
                    if under_cursor {
                        style = style.patch(Style {
                            bg: selection.bg,
                            ..Default::default()
                        });
                    }
                    let at = (area.x + x as u16, area.y + 1 + y as u16);
                    surface[at].set_char(mark.ch).set_style(style);
                }
            }
        }
        let bottom = area.y + area.height;
        surface.set_stringn(area.x, bottom - 2, &legend, width, inactive);
        surface.set_stringn(area.x, bottom - 1, &info, width, theme.get("ui.text"));
    }

    /// The right of the statusline: how many cards.
    pub fn status(&self, editor: &Editor) -> String {
        session::with(editor, |session| {
            let state = session.folio.as_ref()?;
            Some(match state.folio.len() {
                1 => "1 card".to_string(),
                n => format!("{n} cards"),
            })
        })
        .flatten()
        .unwrap_or_default()
    }

    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut crate::commands::Context) -> KeyResult {
        let shift_only = key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT;
        if !shift_only {
            return KeyResult::Ignored;
        }
        let direction = match key.code {
            KeyCode::Char('h') => Some(Direction::Left),
            KeyCode::Char('j') => Some(Direction::Down),
            KeyCode::Char('k') => Some(Direction::Up),
            KeyCode::Char('l') => Some(Direction::Right),
            _ => None,
        };
        if let Some(direction) = direction {
            let page = self.page.as_ref().map(|(_, page)| page);
            session::with(cx.editor, |session| {
                let state = session.folio.as_mut()?;
                let from = state.cursor_index()?;
                let to = layout::nearest(page?, from, direction)?;
                state.cursor = Some(state.folio.items.get(to)?.path.clone());
                Some(())
            });
            return KeyResult::Consumed;
        }
        match key.code {
            KeyCode::Esc => KeyResult::Close,
            KeyCode::Char('?') => {
                cx.callback.push(help().push());
                KeyResult::Consumed
            }
            KeyCode::Enter => self.open_item(cx.editor),
            KeyCode::Char('i') => match self.cursor_node(cx.editor) {
                Some(node) => KeyResult::Index(node),
                None => KeyResult::Consumed,
            },
            KeyCode::Char('d') => {
                remove_cursor(cx.editor);
                KeyResult::Consumed
            }
            KeyCode::Char('D') => {
                clear(cx.editor);
                KeyResult::Consumed
            }
            KeyCode::Char('x') => {
                if let Err(error) = unbind(cx.editor) {
                    cx.editor.set_error(error.to_string());
                }
                KeyResult::Consumed
            }
            KeyCode::Char('u') => {
                if let Err(error) = restore(cx.editor) {
                    cx.editor.set_error(error.to_string());
                }
                KeyResult::Consumed
            }
            KeyCode::Char(c @ ('U' | 'C' | 'O' | 'I')) => {
                let story = story_of_key(c).expect("a story key");
                if let Some(node) = self.cursor_node(cx.editor) {
                    if let Err(error) = send_story(cx.editor, node, story) {
                        cx.editor.set_error(error.to_string());
                    }
                }
                KeyResult::Consumed
            }
            _ => KeyResult::Ignored,
        }
    }

    /// The model's node of the card under the cursor.
    fn cursor_node(&self, editor: &Editor) -> Option<NodeId> {
        session::with(editor, |session| {
            let (state, map) = (session.folio.as_ref()?, session.map.as_ref()?);
            let item = state.folio.items.get(state.cursor_index()?)?;
            let id = map.graph.find(&item.path)?;
            map.to_model.get(&id).copied()
        })
        .flatten()
    }

    /// `Enter`: the card's file in the editor, at its line (a part of a package: its
    /// definition).
    fn open_item(&self, editor: &mut Editor) -> KeyResult {
        let Some(node) = self.cursor_node(editor) else {
            return KeyResult::Consumed;
        };
        let place = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let item = model.node(node);
            match item.kind {
                NodeKind::Dependency => None,
                _ if model.file_of(node).is_none() => {
                    let place = model.part_place(node)?;
                    Some((
                        place.definition.path.clone(),
                        Some(place.definition.at.0 as usize),
                    ))
                }
                _ => Some((
                    model.root.join(model.path(node)),
                    item.span.map(|span| span.start.0 as usize),
                )),
            }
        })
        .flatten();
        match place {
            Some((path, line)) => KeyResult::Open(path, line),
            None => {
                editor.set_error("A package outside the repository has no file to open");
                KeyResult::Consumed
            }
        }
    }
}

/// The story a key sends, in Codex and on the Folio.
pub fn story_of_key(c: char) -> Option<Story> {
    Some(match c {
        'U' => Story::Users,
        'C' => Story::Callers,
        'O' => Story::Callees,
        'I' => Story::Implementations,
        _ => return None,
    })
}

/// A mark's style (the Folio window's, and a diagram block's in render mode).
pub fn ink_style(theme: &vortex_view::Theme, ink: Ink) -> Style {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let inactive = theme.get("ui.text.inactive");
    let line = |kind: layout::RelationKind| match kind {
        layout::RelationKind::Uses | layout::RelationKind::ChangesWith => inactive,
        _ => theme.codex_relation(),
    };
    match ink {
        Ink::Blank => theme.get("ui.background"),
        Ink::Border | Ink::Marker => inactive,
        Ink::Name => theme.get("ui.text").patch(bold),
        Ink::Kind => theme.get("type"),
        Ink::Text => theme.get("ui.text"),
        Ink::Absent => inactive.patch(Style::default().add_modifier(Modifier::DIM)),
        Ink::Line(kind, origin) => origin_style(theme, origin, line(kind)),
        Ink::Arrow(kind, origin) => origin_style(theme, origin, line(kind)).patch(bold),
        Ink::Label(origin) => origin_style(theme, origin, inactive),
    }
}

/// A relation's style by where it comes from: a server's in its kind's style, yours, new and gone
/// ones in their own (see FORK.md, "Folio documents"); gone ones dimmed too.
fn origin_style(theme: &vortex_view::Theme, origin: layout::Origin, found: Style) -> Style {
    match origin {
        layout::Origin::Found => found,
        layout::Origin::Mine => theme.codex_mark("mine"),
        layout::Origin::New => theme.codex_mark("new"),
        layout::Origin::Gone => theme
            .codex_mark("gone")
            .patch(Style::default().add_modifier(Modifier::DIM)),
    }
}

/// The keys of the Folio, for `?`.
pub fn help() -> KeyHelp {
    KeyHelp::new(
        "Folio",
        &[
            (
                "cards",
                vec![
                    ("h j k l", "the cursor to the nearest card that way"),
                    ("Enter", "the card's file in the editor, at its line"),
                    ("i", "the card in Codex's Index (ga there goes back)"),
                    ("d", "take the card off the Folio"),
                    ("D", "clear the Folio"),
                    ("u", "bring back the Folio as it was before the last clear"),
                ],
            ),
            (
                "a symbol's story",
                vec![
                    ("U", "bring its users (the functions its references are in)"),
                    ("C", "bring its callers"),
                    ("O", "bring its callees"),
                    ("I", "bring its implementations"),
                ],
            ),
            (
                "window",
                vec![
                    ("Esc", "close the window (the Folio stays)"),
                    (
                        "x",
                        "let a document's diagram go: the session's Folio comes back",
                    ),
                ],
            ),
        ],
    )
}

/// The Folio's screen, if it is open.
fn screen_id(editor: &Editor) -> Option<ScreenId> {
    editor
        .screens
        .iter()
        .find(|screen| screen.kind == KIND)
        .map(Screen::id)
}

/// The window of a Codex screen shown, if one is.
fn codex_window(editor: &Editor) -> Option<vortex_view::ViewId> {
    editor
        .screens
        .iter()
        .filter(|screen| screen.kind == super::KIND)
        .find_map(|screen| editor.view_of(screen.id()))
}

/// The repository of the buffer (the current directory's without one).
fn buffer_root(editor: &Editor) -> PathBuf {
    let buffer = editor
        .tree
        .try_get(editor.tree.focus)
        .and_then(|view| editor.document(view.doc))
        .and_then(|doc| doc.path().map(Path::to_path_buf));
    super::root_of(buffer.as_deref())
}

/// Shows the Folio: in a split beside Codex when Codex is shown, else in its own window. With
/// `aside`, the focus stays where it is (a send from Codex). The Folio is made the first time.
pub fn show(editor: &mut Editor, aside: bool) -> ScreenId {
    if let Some(id) = screen_id(editor) {
        if editor.view_of(id).is_some() {
            if !aside {
                editor.show_screen(id);
            }
            return id;
        }
    }
    let root = session::root(editor).unwrap_or_else(|| buffer_root(editor));
    let lease = session::acquire_for(editor, &root, Owner::Folio);
    session::with(editor, |session| {
        session.folio.get_or_insert_with(FolioState::default);
    });
    let id = match screen_id(editor) {
        Some(id) => id,
        None => {
            editor.add_screen(Screen::new(KIND, "folio").with_state(FolioScreen::new(root, lease)))
        }
    };
    let placement = Placement::Split(Layout::Vertical);
    let from = editor.tree.focus;
    match codex_window(editor) {
        Some(codex) => {
            // beside Codex: split its window
            let top = editor.tree.top_of(codex);
            editor.tree.focus = top;
            let window = editor.open_screen_aside(id, placement);
            if aside {
                editor.tree.focus = from;
            } else {
                editor.focus(window);
            }
        }
        None if aside => {
            editor.open_screen_aside(id, placement);
        }
        None => {
            editor.open_screen(id, placement);
        }
    }
    id
}

/// Adds the nodes `ids` of the model, the first under the cursor; `story` on the first.
fn add(editor: &mut Editor, ids: &[NodeId], story: Option<Story>) -> anyhow::Result<()> {
    let added = session::with(editor, |session| -> anyhow::Result<()> {
        let Session {
            folio, map, model, ..
        } = session;
        let (Some(map), Some(model)) = (map.as_ref(), model.as_ref()) else {
            anyhow::bail!("Codex is still scanning the repository");
        };
        let mut graph_ids = Vec::new();
        for &id in ids {
            let Some(&graph_id) = map.to_graph.get(&id) else {
                anyhow::bail!("{} isn't in Codex's map yet", model.node(id).name);
            };
            if ItemKind::of(&map.graph, graph_id).is_none() {
                anyhow::bail!("Folios hold files, symbols and packages, not folders");
            }
            graph_ids.push(graph_id);
        }
        if let Some(story) = story {
            let symbol = ids[0];
            if !matches!(
                model.node(symbol).kind,
                NodeKind::Type | NodeKind::Member { .. }
            ) || model.file_of(symbol).is_none()
            {
                anyhow::bail!("Only a symbol of the repository has {}", story.name());
            }
            if !answers(editor, model, symbol, story.ask()) {
                anyhow::bail!("No language server answers {} here", story.name());
            }
        }
        let state = folio.get_or_insert_with(FolioState::default);
        if state.folio.add_all(&map.graph, &graph_ids) > 0 {
            state.version += 1;
        }
        state.cursor = graph_ids.first().map(|&id| map.graph.path(id));
        if let Some(story) = story {
            if !state.stories.contains(&(ids[0], story)) {
                state.stories.push((ids[0], story));
            }
        }
        Ok(())
    });
    match added {
        Some(result) => result?,
        None => anyhow::bail!("Codex hasn't opened in this editor"),
    }
    Ok(())
}

/// Sends the node `id` (a file, a symbol, a package or a part of one) to the Folio, which
/// shows beside Codex.
pub fn send(editor: &mut Editor, id: NodeId) -> anyhow::Result<()> {
    add(editor, &[id], None)?;
    show(editor, true);
    Ok(())
}

/// Sends both ends of a relation: the relation is drawn between them.
pub fn send_both(editor: &mut Editor, one: NodeId, other: NodeId) -> anyhow::Result<()> {
    add(editor, &[other, one], None)?;
    show(editor, true);
    Ok(())
}

/// Sends a symbol with its story: its users, callers, callees or implementations, as they
/// arrive.
pub fn send_story(editor: &mut Editor, symbol: NodeId, story: Story) -> anyhow::Result<()> {
    add(editor, &[symbol], Some(story))?;
    show(editor, true);
    Ok(())
}

/// Sends the buffer's file, or the symbol at its cursor (`symbol`), with a story maybe. Before
/// Codex knows the repository, it is added once it does.
pub fn send_buffer(editor: &mut Editor, symbol: bool, story: Option<Story>) -> anyhow::Result<()> {
    let (view, doc) = current_ref!(editor);
    let Some(path) = doc.path().map(Path::to_path_buf) else {
        anyhow::bail!("The buffer has no file");
    };
    let text = doc.text().slice(..);
    let cursor = doc.selection(view.id).primary().cursor(text);
    let line = text.char_to_line(cursor);
    let at = (line as u32, (cursor - text.line_to_char(line)) as u32);
    let at = (symbol || story.is_some()).then_some(at);
    let path = vortex_stdx::path::canonicalize(&path);
    show(editor, true);
    session::with(editor, |session| {
        let state = session.folio.get_or_insert_with(FolioState::default);
        state.pending.push(Pending {
            file: path,
            at,
            story,
        });
        state.version += 1;
    });
    Ok(())
}

/// Sends what a path names: a file of the repository, or a symbol by its path in Codex
/// (`src/auth.rs > Session > open`).
pub fn send_path(editor: &mut Editor, path: &str) -> anyhow::Result<()> {
    let node = session::with(editor, |session| {
        let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
        if let Some(id) = map.graph.find(path) {
            return map.to_model.get(&id).copied();
        }
        let absolute = vortex_stdx::path::canonicalize(Path::new(path));
        model.find(&absolute)
    })
    .flatten();
    match node {
        Some(node) => send(editor, node),
        // before Codex knows the repository: a file, added once it does
        None if session::with(editor, |session| session.map.is_none()).unwrap_or(true) => {
            let file = vortex_stdx::path::canonicalize(Path::new(path));
            if !file.is_file() {
                anyhow::bail!("No such file: {path}");
            }
            show(editor, true);
            session::with(editor, |session| {
                let state = session.folio.get_or_insert_with(FolioState::default);
                state.pending.push(Pending {
                    file,
                    at: None,
                    story: None,
                });
                state.version += 1;
            });
            Ok(())
        }
        None => anyhow::bail!("Nothing in Codex is at {path}"),
    }
}

/// Where the commands find what to send: Codex's cursor (and the other end of its relation)
/// when Codex is focused, the Folio's card when the Folio is.
enum From {
    Codex(NodeId, Option<NodeId>),
    Folio(Option<NodeId>),
    Buffer,
}

fn from(editor: &Editor) -> From {
    let Some(screen) = editor.focused_screen() else {
        return From::Buffer;
    };
    if let Some(codex) = screen.state::<super::Codex>() {
        let (cursor, focus) = codex.folio_target();
        From::Codex(cursor, focus)
    } else if screen.kind == KIND {
        let folio = screen.state::<FolioScreen>();
        From::Folio(folio.and_then(|folio| folio.cursor_node(editor)))
    } else {
        From::Buffer
    }
}

/// `:folio-add [path]`: the path's file or symbol; without one, Codex's cursor's item, or the
/// buffer's symbol under the cursor (its file outside any symbol).
pub fn command_add(editor: &mut Editor, path: Option<&str>) -> anyhow::Result<()> {
    if let Some(path) = path {
        return send_path(editor, path);
    }
    match from(editor) {
        From::Codex(cursor, _) => send(editor, cursor),
        From::Folio(_) => anyhow::bail!("Name what to add: it is on the Folio already"),
        From::Buffer => send_buffer(editor, true, None),
    }
}

/// `:folio-both`: Codex's cursor's entry of the Bibliography and the node it is an entry of.
pub fn command_both(editor: &mut Editor) -> anyhow::Result<()> {
    match from(editor) {
        From::Codex(cursor, Some(focus)) => send_both(editor, focus, cursor),
        _ => anyhow::bail!("Not a relation: put Codex's cursor on an entry of the Bibliography"),
    }
}

/// `:folio-story <users|callers|callees|implementations>`: Codex's cursor's symbol, the
/// Folio's card, or the buffer's symbol under the cursor, with its story.
pub fn command_story(editor: &mut Editor, name: &str) -> anyhow::Result<()> {
    let Some(story) = Story::parse(name) else {
        anyhow::bail!("Not a story: {name} (users, callers, callees or implementations)");
    };
    match from(editor) {
        From::Codex(cursor, _) => send_story(editor, cursor, story),
        From::Folio(Some(card)) => send_story(editor, card, story),
        From::Folio(None) => anyhow::bail!("Nothing on the Folio"),
        From::Buffer => send_buffer(editor, true, Some(story)),
    }
}

/// `d`: takes the cursor's card off; the cursor goes to the next one.
fn remove_cursor(editor: &Editor) {
    session::with(editor, |session| {
        let state = session.folio.as_mut()?;
        let at = state.cursor_index()?;
        let path = state.folio.items.get(at)?.path.clone();
        state.folio.remove(&path);
        state.version += 1;
        let next = at.min(state.folio.len().saturating_sub(1));
        state.cursor = state.folio.items.get(next).map(|item| item.path.clone());
        Some(())
    });
}

/// `D`, `:folio-clear`: nothing on the Folio, nothing coming in. What it held is kept for `u`
/// (clearing an empty Folio keeps the one cleared before).
pub fn clear(editor: &Editor) {
    session::with(editor, |session| {
        if let Some(state) = session.folio.as_mut() {
            if !state.folio.is_empty() {
                state.cleared = Some(Cleared {
                    folio: std::mem::take(&mut state.folio),
                    cursor: state.cursor.take(),
                    scroll: state.scroll,
                });
            }
            state.folio.clear();
            state.stories.clear();
            state.pending.clear();
            state.cursor = None;
            state.scroll = (0, 0);
            state.version += 1;
        }
    });
}

/// `u`, `:folio-restore`: the Folio as it was before the last clear, cards, places, cursor and
/// scroll. What is on it now, if anything, takes the cleared one's place, so `u` again comes back
/// to it; the stories that were still coming in when it was cleared don't start again.
pub fn restore(editor: &Editor) -> anyhow::Result<()> {
    session::with(editor, |session| {
        let state = session.folio.as_mut()?;
        let cleared = state.cleared.take()?;
        let now = Cleared {
            folio: std::mem::replace(&mut state.folio, cleared.folio),
            cursor: std::mem::replace(&mut state.cursor, cleared.cursor),
            scroll: std::mem::replace(&mut state.scroll, cleared.scroll),
        };
        state.cleared = (!now.folio.is_empty()).then_some(now);
        state.stories.clear();
        state.pending.clear();
        state.version += 1;
        Some(())
    })
    .flatten()
    .ok_or_else(|| anyhow::anyhow!("No cleared Folio to bring back"))
}

/// `:folio-remove`: the Folio's cursor's card, or the card of `path`.
pub fn remove(editor: &Editor, path: Option<&str>) -> anyhow::Result<()> {
    let Some(path) = path else {
        remove_cursor(editor);
        return Ok(());
    };
    let removed = session::with(editor, |session| {
        let state = session.folio.as_mut()?;
        let found = state
            .folio
            .items
            .iter()
            .find(|item| item.path == path || item.path.ends_with(path))?
            .path
            .clone();
        state.folio.remove(&found);
        state.version += 1;
        Some(())
    })
    .flatten();
    removed.ok_or_else(|| anyhow::anyhow!("No card on the Folio is {path}"))
}

/// `Enter` on a card: the file in the window Codex covers (Codex closes, kept in its history
/// for `ga`), else in the window for documents.
pub fn open_item(editor: &mut Editor, path: &Path, line: Option<usize>) {
    match codex_window(editor) {
        Some(view) if editor.tree.under(view).is_some() => {
            editor.focus(view);
            crate::screens::close(editor, view);
        }
        _ => {
            if let Some(view) = editor.document_view() {
                editor.focus(view);
            }
        }
    }
    super::open_file(editor, path, line);
}

/// `i` on a card: Codex's Index at the card's node, the cursor on it (recorded for `ga`);
/// Codex opens if it isn't.
pub fn show_in_index(editor: &mut Editor, node: NodeId) -> anyhow::Result<()> {
    if let Some(view) = codex_window(editor) {
        let screen = editor.tree.screen_view(view).map(|view| view.screen);
        if let Some(screen) = screen {
            crate::screens::with_state::<super::Codex, _>(editor, screen, |codex, editor| {
                codex.go_to(editor, node)
            });
            let top = editor.tree.top_of(view);
            editor.focus(top);
            return Ok(());
        }
    }
    let target = session::with(editor, |session| {
        let model = session.model.as_ref()?;
        let item = model.node(node);
        let path = model.root.join(model.path(node));
        Some(match item.kind {
            NodeKind::Dependency => super::Target::Package {
                name: item.name.clone(),
                file: None,
            },
            NodeKind::Type | NodeKind::Member { .. } if model.file_of(node).is_some() => {
                let file = model.root.join(model.path(model.file_of(node)?));
                super::Target::Place {
                    file,
                    at: item.span.map_or((0, 0), |span| span.start),
                }
            }
            _ => super::Target::Path(path),
        })
    })
    .flatten();
    let Some(target) = target else {
        anyhow::bail!("Codex doesn't know this card now");
    };
    // over the window for documents, not over the Folio
    if let Some(view) = editor.document_view() {
        editor.focus(view);
    }
    super::open(editor, target)
}

// The window bound to a diagram block of a Folio document.

/// Reads the bound block again when its document changed. `Some(true)` when the block differs
/// from what was last read or written (a hand edit, an undo): the window's Folio is made from it
/// again. `None` when it is gone (the document closed, or it has fewer blocks now).
fn read_block(state: &mut FolioState, editor: &Editor) -> Option<bool> {
    let binding = state.binding.as_mut()?;
    let document = editor.document(binding.doc)?;
    // a write waiting goes in first; what it wrote is what is read then
    if document.version() == binding.doc_version || binding.write.is_some() {
        return Some(false);
    }
    binding.doc_version = document.version();
    let text = document.text().to_string();
    let parsed = crate::folios::doc::parse(&text);
    let found = parsed.diagrams.get(binding.index)?;
    let pin = parsed.pin.as_ref().map(|pin| pin.commit.clone());
    if pin != binding.pin {
        binding.live = live(editor, &binding.root, pin.as_deref());
        binding.pin = pin;
    }
    let (diagram, problems) = block::parse(&found.text);
    binding.problems = problems.len();
    if diagram == binding.diagram {
        return Some(false);
    }
    binding.diagram = diagram;
    Some(true)
}

/// Whether a document pinned at `pin` describes the code as it is: no pin, or HEAD's commit.
fn live(editor: &Editor, root: &Path, pin: Option<&str>) -> bool {
    match pin {
        None => true,
        Some(pin) => crate::folios::pin::Git::of(editor, root).head.as_deref() == Some(pin),
    }
}

/// The window's Folio made from the bound block, with the graph's facts if there are any, and
/// compared with them when `complete`.
fn rebuild(state: &mut FolioState, graph: Option<&Graph>, complete: bool) {
    let Some(binding) = state.binding.as_mut() else {
        return;
    };
    // a document never saved (no pin) is compared with nothing
    let complete = complete && binding.pin.is_some();
    let today = graph.map(|graph| crate::folios::diagram::Today { graph, complete });
    state.folio = crate::folios::diagram::folio_of(&binding.diagram, today);
    binding.compared = complete && graph.is_some();
    state.version += 1;
    binding.seen = state.version;
}

/// What the window did to its Folio since it was last made or written (a send, a story's
/// arrivals, `d`, `D`, `u`), as the block's new text, to write ([`flush`]). The relations it
/// takes: with a live document, all those found today; else those touching what was added.
fn prepare_write(state: &mut FolioState, graph: Option<&Graph>) {
    let Some(binding) = state.binding.as_mut() else {
        return;
    };
    if binding.seen == state.version {
        return;
    }
    binding.seen = state.version;
    let take = if binding.live {
        crate::folios::diagram::Take::All
    } else {
        let had: std::collections::HashSet<&str> = binding
            .diagram
            .items
            .iter()
            .map(|item| item.path.as_str())
            .collect();
        crate::folios::diagram::Take::Touching(
            state
                .folio
                .items
                .iter()
                .filter(|item| !had.contains(item.path.as_str()))
                .map(|item| item.path.clone())
                .collect(),
        )
    };
    let merged = crate::folios::diagram::merged(&binding.diagram, &state.folio, graph, &take);
    if merged == binding.diagram {
        return;
    }
    binding.write = Some(block::write(&merged));
    binding.diagram = merged;
    // drawn as the block now says: what it took is found, not new
    let complete = binding.compared;
    rebuild(state, graph, complete);
}

/// Writes what the window did into the bound block, as an edit of its document: one undo step,
/// once the stories coming in are in. Each frame the Folio draws, and before it is bound again.
pub fn flush(editor: &mut Editor) {
    let work = session::with(editor, |session| {
        let state = session.folio.as_mut()?;
        let busy = !state.stories.is_empty() || !state.pending.is_empty();
        let binding = state.binding.as_mut()?;
        let body = binding.write.take();
        if body.is_none() && !(binding.uncommitted && !busy) {
            return None;
        }
        Some((binding.doc, binding.index, body, !busy))
    })
    .flatten();
    let Some((doc, index, body, commit)) = work else {
        return;
    };
    let Some(text) = editor.document(doc).map(|doc| doc.text().clone()) else {
        return;
    };
    let new =
        body.and_then(|body| crate::folios::doc::set_diagram(&text.to_string(), index, &body));
    let view = editor.get_synced_view_id(doc);
    let document = vortex_view::doc_mut!(editor, &doc);
    if let Some(new) = new {
        let transaction = vortex_core::diff::compare_ropes(&text, &vortex_core::Rope::from(new));
        document.apply(&transaction, view);
    }
    if commit {
        let view = vortex_view::view_mut!(editor, view);
        let document = vortex_view::doc_mut!(editor, &doc);
        document.append_changes_to_history(view);
    }
    let version = editor.document(doc).map(|doc| doc.version());
    session::with(editor, |session| {
        let binding = session.folio.as_mut()?.binding.as_mut()?;
        binding.doc_version = version?;
        binding.uncommitted = !commit;
        Some(())
    });
    vortex_event::request_redraw();
}

/// The session's Folio back, as it was before the window was bound.
fn unbind_state(state: &mut FolioState) {
    if state.binding.take().is_none() {
        return;
    }
    if let Some(unbound) = state.unbound.take() {
        state.folio = unbound.folio;
        state.cursor = unbound.cursor;
        state.scroll = unbound.scroll;
        state.stories = unbound.stories;
        state.pending = unbound.pending;
        state.cleared = unbound.cleared;
    }
    state.version += 1;
}

/// Shows diagram block `index` of Folio document `doc` in the Folio window, bound to it: the
/// session's Folio is set aside until it is let go. Codex's session opens on the document's
/// repository, as the window needs it for the items' facts.
pub fn bind(editor: &mut Editor, doc: DocumentId, index: usize) -> anyhow::Result<()> {
    let Some(document) = editor.document(doc) else {
        anyhow::bail!("The document isn't open");
    };
    let Some(path) = document.path().map(Path::to_path_buf) else {
        anyhow::bail!("The buffer has no file");
    };
    let Some(root) = crate::folios::pin::root_of(&path) else {
        anyhow::bail!("Not a Folio document: they are in .vortex/folios/");
    };
    let version = document.version();
    let parsed = crate::folios::doc::parse(&document.text().to_string());
    let Some(found) = parsed.diagrams.get(index) else {
        anyhow::bail!("No diagram block here");
    };
    let (diagram, problems) = block::parse(&found.text);
    let pin = parsed.pin.as_ref().map(|pin| pin.commit.clone());
    let live = live(editor, &root, pin.as_deref());
    if session::root(editor).is_some_and(|at| at != root) && session::in_use(editor) {
        anyhow::bail!("Codex is open on another repository: close it first");
    }
    flush(editor);
    // the repository's session, before the window opens on it
    let lease = session::acquire_for(editor, &root, Owner::Folio);
    show(editor, true);
    drop(lease);
    session::with(editor, |session| {
        let graph = session.map.as_ref().map(|map| &map.graph);
        let state = session.folio.get_or_insert_with(FolioState::default);
        if state.binding.is_none() {
            state.unbound = Some(Unbound {
                folio: std::mem::take(&mut state.folio),
                cursor: state.cursor.take(),
                scroll: std::mem::take(&mut state.scroll),
                stories: std::mem::take(&mut state.stories),
                pending: std::mem::take(&mut state.pending),
                cleared: state.cleared.take(),
            });
        }
        state.stories.clear();
        state.pending.clear();
        state.cleared = None;
        state.cursor = None;
        state.scroll = (0, 0);
        state.binding = Some(Binding {
            doc,
            path,
            root,
            index,
            diagram,
            problems: problems.len(),
            live,
            pin,
            doc_version: version,
            seen: 0,
            write: None,
            uncommitted: false,
            compared: false,
        });
        rebuild(state, graph, false);
    });
    Ok(())
}

/// `:folio-unbind`, `x` on the window: lets the block go; the session's Folio comes back.
pub fn unbind(editor: &mut Editor) -> anyhow::Result<()> {
    flush(editor);
    let unbound = session::with(editor, |session| {
        let state = session.folio.as_mut()?;
        state.binding.as_ref()?;
        unbind_state(state);
        Some(())
    })
    .flatten();
    unbound.ok_or_else(|| anyhow::anyhow!("The Folio isn't showing a document's diagram"))
}

/// The bound block, for the header: `auth-flow.md · diagram 2`, and how many of its lines
/// weren't read.
fn bound_title(binding: &Binding) -> String {
    let name = binding
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut title = format!("{name} · diagram {}", binding.index + 1);
    match binding.problems {
        0 => {}
        1 => title.push_str(" · 1 line not read"),
        n => title.push_str(&format!(" · {n} lines not read")),
    }
    title
}
