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

use std::path::{Path, PathBuf};

use tui::buffer::Buffer as Surface;
use vortex_codex::lsp::Ask;
use vortex_codex::model::{Load, Model, NodeId, NodeKind, RelatedState, Relation};
use vortex_codex_layout::folio::{self as layout, Folio, FolioView, Ink, ItemKind, Page};
use vortex_codex_layout::sections::{self, SectionKind};
use vortex_codex_layout::{Direction, EdgeKind, Graph, Kind, NodeId as GraphId};
use vortex_view::{
    graphics::{Modifier, Rect, Style},
    input::KeyEvent,
    keyboard::{KeyCode, KeyModifiers},
    screen::{Placement, Screen, ScreenId, ScreenKind},
    tree::Layout,
    Editor,
};

use super::session::{self, Lease, Map, Owner, Session, Wants};
use crate::ui::keyhelp::KeyHelp;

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
        if state.folio.refresh(&map.graph) {
            state.version += 1;
        }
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
}

/// What the Folio wants asked: for each item, its file's symbols (references bind to them), a
/// file's imports, a function's calls (a type's methods'), a symbol's references (uses), an
/// interface's implementations, the type of a field or a constant (a type's fields'); and what
/// its stories need.
fn wants(map: &Map, model: &Model, state: &FolioState) -> Wants {
    let mut wants = Wants::default();
    fn push<T: PartialEq>(list: &mut Vec<T>, item: T) {
        if !list.contains(&item) {
            list.push(item);
        }
    }
    let symbol_file = |wants: &mut Wants, id: NodeId| {
        if let Some(file) = model.file_of(id).filter(|&file| is_code(model, file)) {
            push(&mut wants.symbols, file);
        }
    };
    for id in state.folio.ids(&map.graph).into_iter().flatten() {
        let Some(&id) = map.to_model.get(&id) else {
            continue;
        };
        let node = model.node(id);
        if node.gone {
            continue;
        }
        symbol_file(&mut wants, id);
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
    for &(symbol, story) in &state.stories {
        symbol_file(&mut wants, symbol);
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

/// What is still coming in for the Folio, for its header: `loading: 2 symbols, 3 calls, users
/// of authenticate`.
fn loading(session: &Session, editor: &Editor) -> String {
    let (Some(state), Some(map), Some(model)) = (&session.folio, &session.map, &session.model)
    else {
        return String::new();
    };
    let wanted = wants(map, model, state);
    let mut parts = Vec::new();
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
    for (count, noun) in [
        (symbols, "symbols"),
        (imports, "imports"),
        (calls, "calls"),
        (related, "relations"),
    ] {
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
        let drawn = session::with(|session| {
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
            let header = format!(
                "Folio  {} cards, {} relations  {loading}",
                state.folio.len(),
                state.folio.links.len()
            );
            let legend = layout::legend(page);
            let cursor_rect = cursor.and_then(|at| drawing.cards.get(at).copied().flatten());
            self.drawing = Some(drawing);
            Some((header, legend, info, cursor_rect, state.folio.is_empty()))
        })
        .flatten();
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
    pub fn status(&self) -> String {
        session::with(|session| {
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
            session::with(|session| {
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
            KeyCode::Char('i') => match self.cursor_node() {
                Some(node) => KeyResult::Index(node),
                None => KeyResult::Consumed,
            },
            KeyCode::Char('d') => {
                remove_cursor();
                KeyResult::Consumed
            }
            KeyCode::Char('D') => {
                clear();
                KeyResult::Consumed
            }
            KeyCode::Char('u') => {
                if let Err(error) = restore() {
                    cx.editor.set_error(error.to_string());
                }
                KeyResult::Consumed
            }
            KeyCode::Char(c @ ('U' | 'C' | 'O' | 'I')) => {
                let story = story_of_key(c).expect("a story key");
                if let Some(node) = self.cursor_node() {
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
    fn cursor_node(&self) -> Option<NodeId> {
        session::with(|session| {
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
        let Some(node) = self.cursor_node() else {
            return KeyResult::Consumed;
        };
        let place = session::with(|session| {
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

/// A mark's style.
fn ink_style(theme: &vortex_view::Theme, ink: Ink) -> Style {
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
        Ink::Line(kind) => line(kind),
        Ink::Arrow(kind) => line(kind).patch(bold),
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
                vec![("Esc", "close the window (the Folio stays)")],
            ),
        ],
    )
}

/// The Folio's screen, if it is open.
fn screen_id(editor: &Editor) -> Option<ScreenId> {
    editor
        .screens
        .iter()
        .find(|screen| screen.kind == ScreenKind::Folio)
        .map(Screen::id)
}

/// The window of a Codex screen shown, if one is.
fn codex_window(editor: &Editor) -> Option<vortex_view::ViewId> {
    editor
        .screens
        .iter()
        .filter(|screen| screen.kind == ScreenKind::Codex)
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
    let root = session::root().unwrap_or_else(|| buffer_root(editor));
    let lease = session::acquire_for(editor, &root, Owner::Folio);
    session::with(|session| {
        session.folio.get_or_insert_with(FolioState::default);
    });
    let id = match screen_id(editor) {
        Some(id) => id,
        None => editor.add_screen(
            Screen::new(ScreenKind::Folio, "folio").with_state(FolioScreen::new(root, lease)),
        ),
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
    let added = session::with(|session| -> anyhow::Result<()> {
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
    session::with(|session| {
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
    let node = session::with(|session| {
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
        None if session::with(|session| session.map.is_none()).unwrap_or(true) => {
            let file = vortex_stdx::path::canonicalize(Path::new(path));
            if !file.is_file() {
                anyhow::bail!("No such file: {path}");
            }
            show(editor, true);
            session::with(|session| {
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
    match screen.kind {
        ScreenKind::Codex => match screen.state::<super::Codex>() {
            Some(codex) => {
                let (cursor, focus) = codex.folio_target();
                From::Codex(cursor, focus)
            }
            None => From::Buffer,
        },
        ScreenKind::Folio => From::Folio(
            screen
                .state::<FolioScreen>()
                .and_then(FolioScreen::cursor_node),
        ),
        _ => From::Buffer,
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
fn remove_cursor() {
    session::with(|session| {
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
pub fn clear() {
    session::with(|session| {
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
pub fn restore() -> anyhow::Result<()> {
    session::with(|session| {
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
pub fn remove(path: Option<&str>) -> anyhow::Result<()> {
    let Some(path) = path else {
        remove_cursor();
        return Ok(());
    };
    let removed = session::with(|session| {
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
            crate::screens::with_state::<super::Codex, _>(editor, screen, |codex, _| {
                codex.go_to(node)
            });
            let top = editor.tree.top_of(view);
            editor.focus(top);
            return Ok(());
        }
    }
    let target = session::with(|session| {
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
