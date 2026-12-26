//! The Index on the Codex screen: three columns, the breadcrumbs, the current level and what is
//! below the cursor, numbered by weight (`vortex_codex_layout::index` lays them out), with the
//! minimap beside them when there is room (`vortex_codex_layout::minimap`).
//!
//! - **Place**: the focus is the node whose sections the middle column lists (the current
//!   level's parent), the cursor one of their items, in a section. A cursor the focus doesn't
//!   list (a search, `V`) makes its parent the focus; a cursor on the focus (a file whose
//!   symbols are on their way) waits there for the first item.
//! - **Keys**: `j` `k` through the middle column (across its sections), `h` up a level, `l` into
//!   the cursor's item (the right column becomes the middle), `Enter` on an entry of the
//!   Bibliography (an import, an importer, a caller, an implementation, a file that changes
//!   with it...) goes to that node (it becomes the cursor among its siblings, recorded for
//!   `ga`), on a dependency into the package, on a reference opens the editor at it, on a part
//!   of a package shows its documentation, on a file or a symbol opens it in the editor, on a
//!   folder does what `l` does; `Esc` up a level and out at the top. Digits type an index number of the cursor's
//!   section: the cursor goes to that item at every digit (a section's numbers have one
//!   width), `Esc` drops a partial number. `m` shows or hides the minimap.
//! - **The minimap** follows the cursor and never takes a key: drawn again, with the columns,
//!   when the map, the size, the cursor or what it shows changed. No debounce: it costs a few
//!   milliseconds at most (`examples/frame.rs`: 5 ms at the root of a repository of 240 000
//!   nodes, where the columns alone take 1 ms).
//! - **Settling**: the middle column's order follows the weights until its facts are in (no job
//!   of the plan left for a file under the focus, and a map made since holds their answers), or
//!   until the user moves in it; then it holds, for the numbers not to shift, until the focus
//!   changes.
//! - **Asked on demand**: the symbols of what the columns show, the callers and calls of the
//!   functions shown (the focus's, the cursor's, then the middle column's nearest the cursor),
//!   the Bibliography's relations of the focus and the cursor (implementations, definitions,
//!   references), the history once, and every file's imports in the
//!   background (they weigh).
//! - **Folio documents** (see docs/guide/codex/folio-documents.md): read as text when the Index
//!   first draws and again after `session::folio_docs_changed` (a save of one, the disk looked at
//!   again). The repository's level lists them in a Folios section after its own; a file or a
//!   symbol they mention lists them in its Bibliography and says `in 2 folios`. The cursor on one
//!   shows its outline in the right column and its first diagram in the minimap's room; `Enter`
//!   opens it (at its first mention of the focus).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use std::collections::HashSet;

use vortex_codex::lsp::Ask;
use vortex_codex::model::{
    History, Incomplete, Load, Model, Node, NodeId, NodeKind, RelatedState, Relation,
};
use vortex_codex_layout::index::{self as layout, Index, IndexView, Role};
use vortex_codex_layout::minimap::{self, Minimap, MinimapView};
use vortex_codex_layout::sections::{self, Section, SectionKind, Text};
use vortex_codex_layout::{describe, Camera, Graph, Kind, NodeId as GraphId};
use vortex_view::{input::KeyEvent, keyboard::KeyCode, Editor};

use super::super::animate;
use super::super::session::{self, Map, Session, Wants};
use super::{available, live_children, Codex, KeyResult, Place};
use crate::folios::runs::store::{self, Store};
use crate::folios::scan::Documents;

/// The settling of the middle column's order.
#[derive(Debug, Clone, Default)]
pub(super) struct Settle {
    /// The focus it is for.
    pub focus: Option<NodeId>,
    /// The order, once it holds (model ids), by section.
    pub order: Option<Vec<Vec<NodeId>>>,
    /// The map version that holds every answer for the focus's files, once none is pending.
    pub wait: Option<u64>,
}

/// A row of the middle column the cursor can be on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    /// An item: its section and its node.
    Node(usize, NodeId),
    /// A Folio document: its section and its index there.
    Text(usize, usize),
}

impl Row {
    fn section(self) -> usize {
        match self {
            Row::Node(section, _) | Row::Text(section, _) => section,
        }
    }
}

/// What the minimap's room shows a document's diagram for: the documents read (by address),
/// the document, the room's width and height.
pub(super) type FolioMapKey = (usize, usize, usize, usize);

/// The Folio documents listed below `id`, by their index among them: all of them at the
/// repository's level, those that mention it below a file or a symbol.
fn documents_below(docs: &Documents, graph: &Graph, id: GraphId) -> Vec<usize> {
    if id == Graph::ROOT {
        return (0..docs.entries.len()).collect();
    }
    if !matches!(graph.node(id).kind, Kind::File | Kind::Type | Kind::Member) {
        return Vec::new();
    }
    docs.mentioning(&graph.path(id)).to_vec()
}

/// Their rows: what each holds at the repository's level, elsewhere the line it first mentions
/// `id` on.
fn folio_texts(docs: &Documents, runs: &Store, graph: &Graph, id: GraphId) -> Vec<Text> {
    let path = graph.path(id);
    documents_below(docs, graph, id)
        .into_iter()
        .map(|at| {
            let entry = &docs.entries[at];
            let beside = match id == Graph::ROOT {
                true => entry.counts(runs),
                false => entry
                    .first_mention(&path)
                    .map(|line| format!("line {}", line + 1))
                    .unwrap_or_default(),
            };
            Text::new(&entry.title, beside)
        })
        .collect()
}

/// What an empty section of a file's imports says when its server resolved only some of them.
fn unresolved(node: &Node) -> Option<String> {
    match node.incomplete {
        Some(Incomplete::Unresolved { sites }) => Some(format!("none, {sites} not resolved")),
        _ => None,
    }
}

/// The minimap last drawn: for the map's version and the view it was made for.
pub(super) struct MinimapCache {
    pub version: u64,
    pub view: MinimapView,
    pub map: Minimap,
}

impl Codex {
    /// What an empty section of `id`'s says: why it has nothing yet (`loading...`, no server
    /// answers it), or `none`.
    pub(super) fn section_note(
        session: &Session,
        editor: &Editor,
        model: &Model,
        id: NodeId,
        kind: SectionKind,
    ) -> Option<String> {
        let node = model.node(id);
        let file = model.file_of(id);
        let path = |file: NodeId| model.root.join(model.path(file));
        let answers =
            |ask: Ask| file.is_some_and(|file| session::answers(editor, &path(file), ask));
        // why nothing answers, and what to do about it
        let no_server = |what: &str| match file {
            Some(file) => session::no_server(editor, session.servers_started, &path(file), what),
            None => format!("no server for {what}"),
        };
        let callable =
            |id: NodeId| matches!(model.node(id).kind, NodeKind::Member { callable: true });
        // a function, or a type's methods
        let functions = || -> Vec<NodeId> {
            if callable(id) {
                return vec![id];
            }
            let mut all = Vec::new();
            let mut stack = node.children.clone();
            while let Some(child) = stack.pop() {
                if model.node(child).gone {
                    continue;
                }
                if callable(child) {
                    all.push(child);
                }
                stack.extend(model.node(child).children.iter().copied());
            }
            all
        };
        let loading = "loading...".to_string();
        // asked again once its server has loaded the workspace
        let early = file.is_some_and(|file| session.early.has(file));
        let no_answer = || match early {
            true => "loading...".to_string(),
            false => "no answer".to_string(),
        };
        Some(match kind {
            SectionKind::Children => match live_children(model, id) {
                0 => "empty folder".to_string(),
                _ => return None,
            },
            SectionKind::Symbols => match model.state(id).map(|state| &state.symbols) {
                Some(Load::Ready { .. }) => return None,
                Some(Load::Failed(error)) => match early {
                    true => loading,
                    false => format!("no symbols: {error}"),
                },
                _ => loading,
            },
            SectionKind::Available => return available::note(session, editor, model, id),
            SectionKind::Members if file.is_none() => {
                return available::note(session, editor, model, id)
            }
            SectionKind::Members
            | SectionKind::Folios
            | SectionKind::Outline
            | SectionKind::NamedIn
            | SectionKind::Seen => return None,
            SectionKind::Imports => {
                if !answers(Ask::Definition) {
                    no_server("imports")
                } else {
                    match model.state(id).map(|state| &state.imports) {
                        Some(Load::Ready { .. }) => return unresolved(node),
                        Some(Load::Failed(_)) => no_answer(),
                        _ => loading,
                    }
                }
            }
            SectionKind::ImportedBy | SectionKind::Used => {
                if !session.weights_in() {
                    loading
                } else if file.is_some() && !answers(Ask::Definition) {
                    // the files that could import it are of its language
                    no_server("imports")
                } else {
                    return None;
                }
            }
            SectionKind::Dependencies => {
                if !answers(Ask::Definition) {
                    no_server("imports")
                } else {
                    match model.state(id).map(|state| &state.imports) {
                        Some(Load::Ready { .. }) => return unresolved(node),
                        Some(Load::Failed(_)) => no_answer(),
                        _ => loading,
                    }
                }
            }
            SectionKind::ChangesWith => match model.history() {
                History::Done { .. } => return None,
                History::NotAsked => loading,
                History::Walking { walked } => {
                    let s = if *walked == 1 { "" } else { "s" };
                    format!("loading... ({walked} commit{s})")
                }
                History::Failed(error) if error == "off" => "off (history-commits = 0)".into(),
                History::Failed(_) => "no git history".to_string(),
            },
            SectionKind::Implementations
            | SectionKind::Definition
            | SectionKind::TypeDefinition
            | SectionKind::References => {
                let relation = relation_of(kind)?;
                if !answers(session::ask_of(relation)) {
                    return Some(no_server(relation_name(relation)));
                }
                match model.related_state(id, relation) {
                    RelatedState::Ready => return None,
                    RelatedState::Failed(_) => no_answer(),
                    RelatedState::NotAsked | RelatedState::Loading { .. } => loading,
                }
            }
            SectionKind::Callers | SectionKind::Callees => {
                if !answers(Ask::CallHierarchy) {
                    return Some(no_server("calls"));
                }
                let functions = functions();
                let known = |function: NodeId| match kind {
                    SectionKind::Callers => model.callers_answered(function),
                    _ => model.calls_answered(function),
                };
                let failed = match kind {
                    SectionKind::Callers => functions.iter().any(|&f| model.callers_failed(f)),
                    _ => functions.iter().any(|&f| model.calls_failed(f)),
                };
                if failed {
                    no_answer()
                } else if functions.iter().all(|&f| known(f)) {
                    return None;
                } else {
                    loading
                }
            }
        })
    }

    /// The Bibliography's relations of `id` to ask: references of any symbol of the
    /// repository, its definition, the type definition of a field or a constant, the
    /// implementations of a trait or an interface (or of one of its methods).
    pub(super) fn relations_of(model: &Model, id: NodeId) -> Vec<(NodeId, Relation)> {
        let node = model.node(id);
        let symbol = matches!(node.kind, NodeKind::Type | NodeKind::Member { .. });
        let in_file = model
            .file_of(id)
            .is_some_and(|file| matches!(model.node(file).kind, NodeKind::File { code: true, .. }));
        if !symbol || !in_file || node.gone {
            return Vec::new();
        }
        let interface = node.interface
            || (matches!(node.kind, NodeKind::Member { .. })
                && node
                    .parent
                    .is_some_and(|parent| model.node(parent).interface));
        let mut relations = Vec::new();
        if interface {
            relations.push(Relation::Implementations);
        }
        relations.push(Relation::Definition);
        if matches!(node.kind, NodeKind::Member { callable: false }) {
            relations.push(Relation::TypeDefinition);
        }
        relations.push(Relation::References);
        relations
            .into_iter()
            .map(|relation| (id, relation))
            .collect()
    }

    /// Where the cursor's node is in the focus's sections, if it is.
    fn listed(map: &Map, focus: GraphId, cursor: GraphId) -> bool {
        sections::sections(&map.graph, &map.facts, focus)
            .iter()
            .any(|section| section.items.contains(&cursor))
    }

    /// Inside the session: draws the Index when the view or the map changed, then the minimap
    /// when the cursor has rested, settles the order, asks the task what the columns need.
    /// Returns the info line.
    pub(super) fn update_index(
        &mut self,
        session: &mut Session,
        editor: &Editor,
        width: usize,
        height: usize,
    ) -> Option<String> {
        if session.folio_docs.is_none() {
            // the documents open in the editor as their buffers say
            let open = |path: &Path| {
                editor
                    .documents()
                    .find(|doc| doc.path().is_some_and(|at| at == path))
                    .map(|doc| doc.text().to_string())
            };
            session.folio_docs = Some(Arc::new(Documents::read(&session.root, &open)));
        }
        // it weighs: the order waits for its last 90 days, but the first map doesn't
        if session.map.is_some() {
            session.want_history();
        }
        let docs = session.folio_docs.clone().unwrap_or_default();
        self.beside.words.read(session);
        if session.map.is_some() {
            self.marks.update(&self.root, session.looks, editor);
        }
        let runs = store::of(editor);
        let version = session.version;
        let asked = session.epoch();
        let behind = session.maps_behind();
        let on_folio = super::super::folio::marks(session)
            .map(|(_, ids)| ids)
            .unwrap_or_default();
        let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
        // the focus lists the cursor, else the cursor's parent is the focus
        let (focus, cursor) = (
            Self::index_id(map, model, self.place.focus),
            Self::index_id(map, model, self.place.cursor),
        );
        if self.place.cursor != self.place.focus
            && self.place.cursor != Model::ROOT
            && focus != cursor
            // (a caller whose file is just being told: its new node comes)
            && !(self.cursor_at.is_some() && matches!(model.node(self.place.focus).kind, NodeKind::Member { .. } | NodeKind::Type))
            && !Self::listed(map, focus, cursor)
        {
            let symbol = matches!(
                model.node(self.place.focus).kind,
                NodeKind::Member { .. } | NodeKind::Type
            );
            if symbol && matches!(model.node(self.place.cursor).kind, NodeKind::File { .. }) {
                // a caller stood for by its file until its symbols came: the list stays
                self.place.cursor = self.place.focus;
                if let Some(kind) = self.section_kind(self.place.section) {
                    self.beside.want = Some((self.place.focus, kind));
                }
            } else {
                self.place.focus = model.node(self.place.cursor).parent.unwrap_or(Model::ROOT);
                self.place.section = 0;
            }
        }
        if self
            .text
            .is_some_and(|(focus, _, _)| focus != self.place.focus)
        {
            self.text = None;
        }
        if self.settle.focus != Some(self.place.focus) {
            self.settle = Settle {
                focus: Some(self.place.focus),
                ..Settle::default()
            };
            self.scroll = 0;
            self.digits.clear();
        }
        // a package asked for, known now: its node, if the place shown meanwhile still is
        if let Some((name, at)) = &self.package {
            if *at != self.place {
                self.package = None;
            } else if let Some(package) = model
                .package(name)
                .filter(|id| map.to_graph.contains_key(id))
            {
                self.place = Place {
                    focus: package,
                    cursor: package,
                    section: 0,
                    camera: None,
                };
                // what it offers, once it is there
                self.want_section = Some(SectionKind::Available);
                self.package = None;
            } else if session.all_imports_answered() {
                self.missing = Some(format!("No import leads to a package called '{name}'"));
                self.package = None;
            }
        }
        // a section the cursor goes to once it has an item
        if let (Some(kind), Some((_, _, index))) = (self.want_section, &self.index) {
            let first = index.middle().and_then(|column| {
                let at = column
                    .sections
                    .iter()
                    .position(|section| section.kind == kind)?;
                let first = *column.sections[at].items.first()?;
                Some((at, *map.to_model.get(&first)?))
            });
            if let Some((section, cursor)) = first {
                self.place.section = section;
                self.place.cursor = cursor;
                self.want_section = None;
                if let Some((_, at)) = &mut self.package {
                    *at = self.place;
                }
            } else if let Some(at) = index
                .middle()
                .and_then(|column| column.sections.iter().position(|s| s.kind == kind))
            {
                // the cursor waits on the focus, in that section
                self.place.section = at;
                if let Some((_, waiting)) = &mut self.package {
                    *waiting = self.place;
                }
            }
        }
        let focus = Self::index_id(map, model, self.place.focus);
        // laid out again at once when it moved the cursor (onto the first item, when it waited
        // on the focus): the notes are the new cursor's
        let mut hovered = None;
        for _ in 0..2 {
            let cursor = Self::index_id(map, model, self.place.cursor);
            let mut view = IndexView::new(focus, width, height);
            view.cursor = Some((self.place.section, cursor));
            view.scroll = self.scroll;
            view.minimap = self.minimap;
            view.code = true;
            view.on_folio = on_folio.clone();
            // the Folio documents: below the focus and the cursor's node, and what they mention
            let mut below = vec![focus];
            if cursor != focus {
                below.push(cursor);
            }
            for id in below {
                let texts = folio_texts(&docs, runs, &map.graph, id);
                if !texts.is_empty() {
                    view.texts
                        .push((id, Section::of_texts(SectionKind::Folios, texts)));
                }
            }
            // no server has said who calls it: where its name is written
            let walked = self.text.is_some_and(|(at, ..)| at == self.place.focus);
            if let Some(hits) = self.beside.cites(session, editor, self.place.focus, walked) {
                let texts = hits
                    .iter()
                    .map(|hit| Text::new(&hit.name, model.path(hit.file).display().to_string()))
                    .collect();
                view.texts
                    .push((focus, Section::of_texts(SectionKind::NamedIn, texts)));
            }
            self.beside.seen(session, &mut self.said, self.place.focus);
            if let Some(hits) = &self.beside.seen {
                let texts = hits.iter().map(|hit| Text::new(&hit.name, "")).collect();
                view.texts
                    .push((focus, Section::of_texts(SectionKind::Seen, texts)));
                // on the first of them, as on the symbols that come (once per visit)
                let fresh = self.beside.first != Some(self.place.focus);
                self.beside.first = Some(self.place.focus);
                if fresh && self.text.is_none() && self.cursor_at.is_none() {
                    if let Some(at) = hits[0].at {
                        self.cursor_at = Some((self.place.focus, super::Sought::At(at)));
                    }
                }
                // the symbol that a search is waiting for
                if let Some((_, super::Sought::At(at))) = &self.cursor_at {
                    if let Some(index) = hits.iter().position(|hit| hit.at == Some(*at)) {
                        self.text = Some((self.place.focus, 0, index));
                        self.place.section = 0;
                    }
                }
            }
            if self.beside.first != Some(self.place.focus) {
                self.beside.first = None;
            }
            view.in_folios = docs
                .by_path
                .iter()
                .filter_map(|(path, at)| Some((map.graph.find(path)?, at.len())))
                .filter(|(id, _)| *id != Graph::ROOT)
                .collect();
            view.in_folios.sort();
            if let Some((_, section, index)) = self.text {
                view.text_cursor = Some((section, index));
                if let Some(&at) = documents_below(&docs, &map.graph, focus).get(index) {
                    view.outline = docs.entries[at]
                        .outline(runs)
                        .into_iter()
                        .map(|(_, line)| Text::new(line, ""))
                        .collect();
                }
            }
            view.order = self.settle.order.as_ref().map(|order| {
                order
                    .iter()
                    .map(|section| {
                        section
                            .iter()
                            .filter_map(|id| map.to_graph.get(id).copied())
                            .collect()
                    })
                    .collect()
            });
            // what the empty sections of the focus and of the cursor's node say
            for id in [self.place.focus, Self::alive(model, self.place.cursor)] {
                let Some(&graph) = map.to_graph.get(&id) else {
                    continue;
                };
                for kind in sections::kinds(&map.graph, &map.facts, graph) {
                    if let Some(note) = Self::section_note(session, editor, model, id, kind) {
                        view.notes.push((graph, kind, note));
                    }
                }
                // the sections no running server can fill are left out
                let file = model.file_of(id).filter(|_| id != Model::ROOT);
                for (kind, ask) in [
                    (SectionKind::Implementations, Ask::Implementation),
                    (SectionKind::References, Ask::References),
                ] {
                    let path = file.map(|file| model.root.join(model.path(file)));
                    if !path.is_some_and(|path| session::answers(editor, &path, ask)) {
                        view.absent.push((graph, kind));
                    }
                }
            }
            if self
                .index
                .as_ref()
                .is_none_or(|(v, old, _)| *v != version || *old != view)
            {
                let index = layout::index(&map.graph, &map.facts, &view);
                self.index = Some((version, view.clone(), index));
            }
            let (_, _, index) = self.index.as_ref()?;
            self.scroll = index.scroll();
            // a document the cursor was on and isn't listed any more: back to the items
            let on_text = index
                .middle()
                .and_then(|column| column.text(column.marked?))
                .is_some();
            if self.text.is_some() && !on_text {
                self.text = None;
                continue;
            }
            if on_text {
                break;
            }
            // the cursor on the item marked
            hovered = index.hovered();
            let Some((section, id)) = hovered else { break };
            let Some(&model_id) = map.to_model.get(&id) else {
                break;
            };
            if cursor == id && self.place.section == section {
                break;
            }
            self.place.cursor = model_id;
            self.place.section = section;
        }
        // a package is still waited for where the drawing itself put the cursor: only a key, or
        // another place, ends the wait
        if let Some((_, at)) = &mut self.package {
            *at = self.place;
        }
        // the section waited for has an item now: the cursor goes to it in the next frame
        let arrived = self.want_section.is_some_and(|kind| {
            let column = self.index.as_ref().and_then(|(_, _, index)| index.middle());
            let mut sections = column.into_iter().flat_map(|column| &column.sections);
            sections.any(|section| section.kind == kind && !section.items.is_empty())
        });
        if arrived {
            vortex_event::request_redraw();
        }
        let info = match self.document(&docs, map) {
            Some(at) => {
                let entry = &docs.entries[at];
                let path = entry.path.strip_prefix(&model.root).unwrap_or(&entry.path);
                format!(
                    "{} · {} · {}",
                    entry.title,
                    path.display(),
                    entry.counts(runs)
                )
            }
            None => hovered
                .map(|(_, cursor)| {
                    let mut said = describe(&map.graph, &map.facts, cursor);
                    let node = map.graph.node(cursor);
                    let path = map.graph.path(cursor);
                    if node.kind == Kind::File && node.lines > 0 {
                        let path = model.root.join(path);
                        if let Some(missing) = super::marks::missing_server(editor, session, &path)
                        {
                            said = format!("{said} · {missing}");
                        }
                    }
                    match docs.mentioning(&map.graph.path(cursor)).len() {
                        0 => said,
                        count => format!("{said} · {}", layout::in_folios(count)),
                    }
                })
                .unwrap_or_default(),
        };

        // the minimap, for the item the cursor is on, or a document's first diagram
        self.update_folio_map(&docs, map);
        self.update_minimap(session, editor, version);
        self.update_beside(session, editor);

        // the order holds once the weights are in (every file's import sites counted, every
        // file's importers known) and the focus's symbols too, and a map has them all
        let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
        let planned = self
            .wants
            .as_ref()
            .is_some_and(|(_, place, _)| place.focus == self.place.focus);
        if self.settle.order.is_none() && planned {
            let under = model.root.join(model.path(self.place.focus));
            if !session.order_in() || session.pending_under(&under) {
                self.settle.wait = None;
            } else {
                let wait = *self.settle.wait.get_or_insert(version + behind);
                if version >= wait {
                    self.settle_with(map);
                }
            }
        }

        // what packages offer, once its section shows
        let index = self.index.as_ref().map(|(_, _, index)| index);
        for id in available::shown(index?, session.map.as_ref()?) {
            session.want_offers(editor, id);
        }
        let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
        // what to ask next, when the place or the map changed
        if self
            .wants
            .as_ref()
            .is_none_or(|(v, place, _)| *v != asked || *place != self.place)
        {
            let wants = self.index_wants(map, model);
            self.wants = Some((asked, self.place, wants.clone()));
            session.want(session::Owner::Index, editor, wants);
        }
        Some(info)
    }

    /// Draws the minimap of the cursor's item into the Index's room for it, when the map, the
    /// room, the item or its notes changed.
    fn update_minimap(&mut self, session: &Session, editor: &Editor, version: u64) {
        let Some((_, index_view, index)) = &self.index else {
            return;
        };
        let (Some(room), Some(map), Some(model)) = (index.minimap, &session.map, &session.model)
        else {
            self.minimap_cache = None;
            self.minimap_motion.reset();
            self.minimap_frame = None;
            self.minimap_fade = None;
            return;
        };
        let hovered = index.hovered().map_or(index_view.focus, |(_, id)| id);
        let mut view = MinimapView {
            hovered,
            level: index_view.focus,
            width: room.w.max(0) as usize,
            height: room.h.max(0) as usize,
            notes: Vec::new(),
        };
        if let (Some((into, out)), Some(&id)) = (
            sections::relations(&map.graph, &map.facts, hovered).map(|(a, b)| (a.kind, b.kind)),
            map.to_model.get(&hovered),
        ) {
            for kind in [into, out] {
                if let Some(note) = Self::section_note(session, editor, model, id, kind) {
                    // the minimap's sides are narrow: why, without what to do (the Index's
                    // section says it)
                    let note = note.lines().next().unwrap_or_default();
                    view.notes.push((kind, format!("{} {note}", kind.noun())));
                }
            }
        }
        let fresh = self
            .minimap_cache
            .as_ref()
            .is_some_and(|cache| cache.version == version && cache.view == view);
        let now = animate::now();
        let on = editor.config().codex.animations.minimap.is_on();
        if !fresh {
            let drawn = minimap::minimap(&map.graph, &map.layout, &map.facts, &view);
            let old = self.minimap_cache.take();
            if let Some(old) = old.filter(|old| old.map.mode != drawn.mode) {
                // another picture, not a camera move: a cross-fade from the one shown (in the
                // room as it is now, if the columns changed its size)
                self.minimap_fade = (on && self.folio_map.is_none()).then(|| {
                    let shown = self.minimap_shown(now).cloned().unwrap_or(old.map);
                    animate::Fade::new(shown, now)
                });
                // structure starts again where it rests
                self.minimap_motion.reset();
            }
            self.minimap_cache = Some(MinimapCache {
                version,
                view: view.clone(),
                map: drawn,
            });
        }
        if !on || self.folio_map.is_some() {
            self.minimap_fade = None;
        }
        if self
            .minimap_fade
            .as_ref()
            .is_some_and(|fade| fade.progress(now) >= 1.0)
        {
            self.minimap_fade = None;
        }
        // the frame of the moment while structure's camera glides to the one at rest
        let rest =
            minimap::camera(&map.graph, &map.layout, &view).filter(|_| self.folio_map.is_none());
        let Some(rest) = rest else {
            self.minimap_motion.reset();
            self.minimap_frame = None;
            return;
        };
        let canvas = (view.width.max(1), view.height.max(1));
        let farthest = Camera::fit(&map.layout, Graph::ROOT, canvas.0, canvas.1).scale;
        self.minimap_frame = self
            .minimap_motion
            .frame(rest, on, now, animate::MINIMAP, canvas, farthest)
            .map(|(camera, held)| {
                let frame = minimap::minimap_at(
                    &map.graph,
                    &map.layout,
                    &map.facts,
                    &view,
                    Some((camera, held)),
                );
                (camera, frame)
            });
    }

    /// The minimap as it is on screen at `now`: the picture fading out while it is the
    /// brighter, else the frame of the moment, else the one at rest.
    fn minimap_shown(&self, now: std::time::Instant) -> Option<&Minimap> {
        if let Some(fade) = self
            .minimap_fade
            .as_ref()
            .filter(|fade| fade.progress(now) < 0.5)
        {
            return Some(&fade.from);
        }
        match &self.minimap_frame {
            Some((_, frame)) => Some(frame),
            None => self.minimap_cache.as_ref().map(|cache| &cache.map),
        }
    }

    /// The middle column's order holds from now on (as drawn). Outside the session.
    fn settle_order(&mut self, editor: &Editor) {
        if self.settle.order.is_some() {
            return;
        }
        let order =
            session::with(editor, |session| self.drawn_order(session.map.as_ref()?)).flatten();
        if order.is_some() {
            self.settle.order = order;
        }
    }

    /// The same, inside the session, with its map.
    fn settle_with(&mut self, map: &Map) {
        if self.settle.order.is_none() {
            self.settle.order = self.drawn_order(map);
        }
    }

    /// The middle column's sections as drawn, in model ids.
    fn drawn_order(&self, map: &Map) -> Option<Vec<Vec<NodeId>>> {
        let column = self.index.as_ref()?.2.middle()?;
        Some(
            column
                .sections
                .iter()
                .map(|section| {
                    section
                        .items
                        .iter()
                        .filter_map(|id| map.to_model.get(id).copied())
                        .collect()
                })
                .collect(),
        )
    }

    /// What the Index needs asked: the symbols of the focus's file and of the files the columns
    /// show (the middle column's first), the callers and calls of the functions shown (the
    /// focus's, the cursor's, then the middle column's nearest the cursor), and the imports of
    /// the files under the cursor, then under the focus, then the rest (their importers weigh).
    fn index_wants(&self, map: &Map, model: &Model) -> Wants {
        let Some((_, _, index)) = &self.index else {
            return Wants::default();
        };
        let to_model = |id: GraphId| map.to_model.get(&id).copied();
        let is_code = |id: NodeId| matches!(model.node(id).kind, NodeKind::File { code: true, .. });
        let cursor = Self::alive(model, self.place.cursor);
        let focus_file = model.file_of(self.place.focus);
        let mut wants = Wants::default();
        let push = |wants: &mut Wants, id: NodeId| {
            // a symbol shown needs its file's symbols (a caller binds to them)
            let file = model.file_of(id).unwrap_or(id);
            if is_code(file) && !wants.symbols.contains(&file) {
                wants.symbols.push(file);
            }
        };
        if let Some(file) = focus_file {
            push(&mut wants, file);
        }
        push(&mut wants, cursor);
        for role in [Role::Middle, Role::Right, Role::Crumbs] {
            if let Some(column) = index.column(role) {
                for (_, id) in column.shown_items() {
                    if let Some(id) = to_model(id) {
                        push(&mut wants, id);
                    }
                }
            }
        }
        // the functions: the focus's (its callers and callees are the middle column), the
        // cursor's (the right column), then the middle column's nearest the cursor
        let functions_of = |id: NodeId| -> Vec<NodeId> {
            let mut out = Vec::new();
            let mut stack = vec![id];
            while let Some(id) = stack.pop() {
                let node = model.node(id);
                if node.gone {
                    continue;
                }
                match node.kind {
                    NodeKind::Member { callable: true } => out.push(id),
                    NodeKind::Type => stack.extend(node.children.iter().rev().copied()),
                    _ => {}
                }
            }
            out
        };
        let mut functions: Vec<NodeId> = Vec::new();
        let mut seen: HashSet<NodeId> = HashSet::new();
        let mut add = |functions: &mut Vec<NodeId>, id: NodeId| {
            functions.extend(functions_of(id).into_iter().filter(|&f| seen.insert(f)));
        };
        // a function's callers and callees are the column; a type's methods come after the ones
        // around the cursor
        let of_focus = functions_of(self.place.focus);
        if of_focus.len() == 1 {
            add(&mut functions, self.place.focus);
        }
        add(&mut functions, cursor);
        if let Some(column) = index.middle() {
            let at = column.marked.unwrap_or(0);
            let mut shown: Vec<(usize, GraphId)> = column
                .shown
                .clone()
                .filter_map(|entry| Some((entry.abs_diff(at), column.item(entry)?.1)))
                .collect();
            shown.sort();
            for (_, id) in shown {
                if let Some(id) = to_model(id) {
                    add(&mut functions, id);
                }
            }
        }
        let at = of_focus.iter().position(|&f| f == cursor).unwrap_or(0);
        let mut rest: Vec<(usize, NodeId)> = of_focus.into_iter().enumerate().collect();
        rest.sort_by_key(|&(i, _)| i.abs_diff(at));
        for (_, function) in rest {
            add(&mut functions, function);
        }
        wants.calls = functions.clone();
        wants.callers = functions;
        // the Bibliography's relations: the focus's (the middle column), the cursor's (the
        // right column)
        for id in [self.place.focus, cursor] {
            for related in Self::relations_of(model, id) {
                if !wants.related.contains(&related) {
                    wants.related.push(related);
                }
            }
        }
        let under = |folder: NodeId| model.root.join(model.path(folder));
        let (cursor_path, focus_path) = (under(cursor), under(self.place.focus));
        let mut files: Vec<(u8, PathBuf, NodeId)> = model
            .files()
            .filter(|&id| is_code(id))
            .map(|id| {
                let path = model.root.join(model.path(id));
                let rank = if path.starts_with(&cursor_path) {
                    0
                } else if path.starts_with(&focus_path) {
                    1
                } else {
                    2
                };
                (rank, path, id)
            })
            .collect();
        files.sort();
        wants.imports = files.into_iter().map(|(_, _, id)| id).collect();
        wants
    }

    /// The last Index, for tests.
    pub fn index(&self) -> Option<&Index> {
        self.index.as_ref().map(|(_, _, index)| index)
    }

    /// The last minimap drawn, for tests.
    pub fn minimap(&self) -> Option<&Minimap> {
        let index = self.index()?;
        index.minimap?;
        self.minimap_cache.as_ref().map(|cache| &cache.map)
    }

    /// Whether the minimap is on (it shows when there is room).
    pub fn minimap_on(&self) -> bool {
        self.minimap
    }

    /// The digits of an index number typed so far.
    pub fn digits(&self) -> &str {
        &self.digits
    }

    /// Whether the middle column's order holds (for tests).
    pub fn order_settled(&self) -> bool {
        self.settle.order.is_some()
    }

    /// A key in the Index; `None` for the keys both views share.
    pub(super) fn index_key(
        &mut self,
        key: KeyEvent,
        cx: &mut crate::commands::Context,
    ) -> Option<KeyResult> {
        if let KeyCode::Char(digit @ '0'..='9') = key.code {
            self.type_digit(cx.editor, digit);
            return Some(KeyResult::Consumed);
        }
        if key.code == KeyCode::Esc && !self.digits.is_empty() {
            self.digits.clear();
            if let Some((place, text)) = self.before_digits.take() {
                (self.place, self.text) = (place, text);
            }
            return Some(KeyResult::Consumed);
        }
        // any other key ends a partial number (the cursor is where it says), and what
        // `:codex-browse` waited for
        self.digits.clear();
        self.want_section = None;
        self.package = None;
        Some(match key.code {
            KeyCode::Char('j') => {
                self.step(cx.editor, 1);
                KeyResult::Consumed
            }
            KeyCode::Char('k') => {
                self.step(cx.editor, -1);
                KeyResult::Consumed
            }
            KeyCode::Char('h') => {
                self.up(cx.editor);
                KeyResult::Consumed
            }
            KeyCode::Esc => match self.place.focus == Model::ROOT {
                true => KeyResult::Close,
                false => {
                    self.up(cx.editor);
                    KeyResult::Consumed
                }
            },
            KeyCode::Char('l') => {
                self.down(cx.editor);
                KeyResult::Consumed
            }
            // who calls the function under the cursor, what it calls: its level, at that section
            KeyCode::Char(key @ ('u' | 'd')) if self.beside.page.is_some() => {
                self.down(cx.editor);
                self.beside.want = Some((
                    self.place.focus,
                    if key == 'u' { SectionKind::Callers } else { SectionKind::Callees },
                ));
                KeyResult::Consumed
            }
            KeyCode::Tab => {
                self.next_section(cx.editor);
                KeyResult::Consumed
            }
            KeyCode::Char('m') => {
                self.minimap = !self.minimap;
                KeyResult::Consumed
            }
            KeyCode::Enter => self.enter_item(cx),
            _ => return None,
        })
    }

    /// The middle column's rows the cursor can be on (its items and its documents) in order,
    /// and the cursor's position among them, as drawn.
    fn column(&self, editor: &Editor) -> Option<(Vec<Row>, Option<usize>)> {
        let (_, _, index) = self.index.as_ref()?;
        let column = index.middle()?;
        session::with(editor, |session| {
            let map = session.map.as_ref()?;
            let mut rows = Vec::new();
            let mut at = None;
            for entry in 0..column.entries.len() {
                let row = match (column.item(entry), column.text(entry)) {
                    (Some((section, id)), _) => {
                        let Some(&model_id) = map.to_model.get(&id) else {
                            continue;
                        };
                        Row::Node(section, model_id)
                    }
                    (None, Some((section, index, _))) => Row::Text(section, index),
                    (None, None) => continue,
                };
                if column.marked == Some(entry) {
                    at = Some(rows.len());
                }
                rows.push(row);
            }
            Some((rows, at))
        })
        .flatten()
    }

    /// Puts the cursor on `row`.
    fn go_row(&mut self, editor: &Editor, row: Row) {
        self.settle_order(editor);
        // the person moved it: it waits for no symbol any more
        self.cursor_at = None;
        self.beside.want = None;
        match row {
            Row::Node(section, id) => {
                self.text = None;
                (self.place.section, self.place.cursor) = (section, id);
            }
            Row::Text(section, index) => {
                self.text = Some((self.place.focus, section, index));
                // it stays on it when the server has told the symbols
                if let Some(at) = self.beside.seen.as_ref().and_then(|hits| hits.get(index)?.at) {
                    self.cursor_at = Some((self.place.focus, super::Sought::At(at)));
                }
                self.place.section = section;
            }
        }
    }

    /// The document the cursor is on, if it is on one: its index among `docs`.
    pub(super) fn document(&self, docs: &Documents, map: &Map) -> Option<usize> {
        let (focus, _, index) = self.text?;
        let focus = map.to_graph.get(&focus)?;
        documents_below(docs, &map.graph, *focus)
            .get(index)
            .copied()
    }

    /// Draws the first diagram of the document under the cursor for the minimap's room, when
    /// it changed; nothing when the cursor isn't on a document with a diagram.
    fn update_folio_map(&mut self, docs: &Arc<Documents>, map: &Map) {
        let room = self.index.as_ref().and_then(|(_, _, index)| index.minimap);
        let wanted = self.document(docs, map).zip(room).and_then(|(at, room)| {
            let diagram = docs.entries[at].diagrams.first()?;
            let key = (
                Arc::as_ptr(docs) as usize,
                at,
                room.w.max(0) as usize,
                room.h.max(0) as usize,
            );
            Some((key, diagram))
        });
        let Some((key, diagram)) = wanted else {
            self.folio_map = None;
            return;
        };
        if self.folio_map.as_ref().is_some_and(|(at, _)| *at == key) {
            return;
        }
        let folio = crate::folios::diagram::folio_of(diagram, None);
        let page = vortex_codex_layout::folio::page(&folio, key.2, key.3);
        self.folio_map = Some((key, page));
    }

    /// The kind of the cursor's section in the Index.
    pub(super) fn index_section_kind(&self) -> Option<SectionKind> {
        self.section_kind(self.place.section)
    }

    /// The kind of section `section` of the middle column.
    fn section_kind(&self, section: usize) -> Option<SectionKind> {
        let column = self.index.as_ref()?.2.middle()?;
        Some(column.sections.get(section)?.kind)
    }

    /// A digit: the cursor on the item with the number typed so far, at once, so that what the
    /// next key acts on is what is shown. The number goes on while a longer one could be meant.
    fn type_digit(&mut self, editor: &Editor, digit: char) {
        let Some((rows, at)) = self.column(editor) else {
            return;
        };
        // (the cursor may stand on a row that nobody chose, in another section)
        let section = at.map_or(self.place.section, |at| rows[at].section());
        let in_section: Vec<Row> = rows
            .into_iter()
            .filter(|row| row.section() == section)
            .collect();
        if in_section.is_empty() {
            return;
        }
        if self.digits.is_empty() {
            self.before_digits = Some((self.place, self.text));
        }
        self.digits.push(digit);
        let number: usize = self.digits.parse().unwrap_or(0);
        if (1..=in_section.len()).contains(&number) {
            self.go_row(editor, in_section[number - 1]);
        }
        let width = layout::digits(in_section.len());
        if self.digits.len() >= width || number * 10 > in_section.len() {
            self.digits.clear();
        }
    }

    /// `j` `k`: the next or previous row of the middle column, across its sections.
    fn step(&mut self, editor: &Editor, by: isize) {
        let Some((rows, Some(at))) = self.column(editor) else {
            return;
        };
        let to = (at as isize + by).clamp(0, rows.len() as isize - 1) as usize;
        self.go_row(editor, rows[to]);
    }

    /// From a place where a name is written to the definition that it is in, among its neighbours.
    fn to_definition(&mut self) -> bool {
        let Some(hit) = self.beside.on.clone().filter(|hit| hit.at.is_some()) else {
            return false;
        };
        self.text = None;
        self.go(Place {
            focus: hit.file,
            cursor: hit.file,
            section: 0,
            camera: None,
        });
        self.cursor_at = hit.at.map(|at| (hit.file, super::Sought::At(at)));
        true
    }

    /// The first row of the next section, after the last one of the first.
    fn next_section(&mut self, editor: &Editor) {
        let Some((rows, Some(at))) = self.column(editor) else {
            return;
        };
        let here = rows[at].section();
        let next = rows[at..].iter().find(|row| row.section() != here);
        self.go_row(editor, *next.unwrap_or(&rows[0]));
    }

    /// The commands of the keymap that mean something in the Index: `gg`, `ge` and the paging
    /// keys. Returns whether `name` is one.
    pub fn command(&mut self, name: &str, editor: &Editor) -> bool {
        if self.expanded {
            return false;
        }
        if self.beside.page.is_some() {
            match name {
                "page_cursor_half_down" | "half_page_down" => {
                    self.beside.roll(true);
                    return true;
                }
                "page_cursor_half_up" | "half_page_up" => {
                    self.beside.roll(false);
                    return true;
                }
                _ => {}
            }
        }
        let index = self.index.as_ref();
        let page = |down| match index.and_then(|(_, _, index)| index.middle()) {
            Some(column) => page_rows(column, down) as isize,
            None => 1,
        };
        let half = |down| (page(down) / 2).max(1);
        let all = u32::MAX as isize;
        self.step(
            editor,
            match name {
                "goto_file_start" => -all,
                "goto_last_line" | "goto_file_end" => all,
                "page_cursor_half_down" | "half_page_down" => half(true),
                "page_cursor_half_up" | "half_page_up" => -half(false),
                "page_down" | "page_cursor_down" => page(true),
                "page_up" | "page_cursor_up" => -page(false),
                _ => return false,
            },
        );
        true
    }

    /// `h`: up a level, the cursor on where it was.
    fn up(&mut self, editor: &Editor) {
        let Some(parent) = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let focus = Self::alive(model, self.place.focus);
            Some((focus, model.node(focus).parent?))
        })
        .flatten() else {
            return;
        };
        let (focus, parent) = parent;
        self.text = None;
        self.go(Place {
            focus: parent,
            cursor: focus,
            section: 0,
            camera: None,
        });
    }

    /// `l`: into the cursor's item, when something is below it (a folder, a code file, a type,
    /// a function).
    fn down(&mut self, editor: &Editor) {
        if self.beside.hit().is_some() {
            if self.beside.seen.is_none() {
                self.to_definition();
            }
            return;
        }
        if self.text.is_some() {
            return;
        }
        let into = session::with(editor, |session| {
            let (model, map) = (session.model.as_ref()?, session.map.as_ref()?);
            let cursor = Self::alive(model, self.place.cursor);
            let node = model.node(cursor);
            let below = map
                .to_graph
                .get(&cursor)
                .is_some_and(|&id| !sections::kinds(&map.graph, &map.facts, id).is_empty());
            let enters = below
                || live_children(model, cursor) > 0
                || matches!(node.kind, NodeKind::File { code: true, .. })
                || node.nested == vortex_codex::model::Nested::Unscanned;
            (enters && cursor != self.place.focus).then_some(cursor)
        })
        .flatten();
        if let Some(cursor) = into {
            self.go(Place {
                focus: cursor,
                cursor,
                section: 0,
                camera: None,
            });
        }
    }

    /// `Enter`: on an entry of the Bibliography, to that node among its siblings (a dependency:
    /// into it); on a reference, the editor at the first reference inside the entry; on a used
    /// part of a package, its documentation; on a file or a symbol, the editor at its line; on
    /// a folder, as `l`.
    fn enter_item(&mut self, cx: &mut crate::commands::Context) -> KeyResult {
        enum Enter {
            Open(PathBuf, Option<usize>),
            Go(Place),
            /// Offered by a package, its source not found.
            Unplaced(String),
            Docs(NodeId),
            Down,
        }
        if let Some((path, line)) = self.beside.hit().cloned() {
            if self.beside.seen.is_none() && self.to_definition() {
                return KeyResult::Consumed;
            }
            return KeyResult::Open(path, Some(line));
        }
        if self.text.is_some() {
            // a Folio document: opened, at its first mention of the focus
            let opened = session::with(cx.editor, |session| {
                let (docs, map, model) = (
                    session.folio_docs.as_ref()?,
                    session.map.as_ref()?,
                    session.model.as_ref()?,
                );
                let entry = &docs.entries[self.document(docs, map)?];
                let line = match self.place.focus == Model::ROOT {
                    true => None,
                    false => entry.first_mention(&map.graph.path(Self::index_id(
                        map,
                        model,
                        self.place.focus,
                    ))),
                };
                Some((entry.path.clone(), line))
            })
            .flatten();
            return match opened {
                Some((path, line)) => KeyResult::Open(path, line),
                None => KeyResult::Consumed,
            };
        }
        let kind = self.section_kind(self.place.section);
        let focus = self.place.focus;
        let entered = session::with(cx.editor, |session| {
            let model = session.model.as_ref()?;
            let cursor = Self::alive(model, self.place.cursor);
            let node = model.node(cursor);
            if cursor == focus {
                return None;
            }
            let into = Place {
                focus: cursor,
                cursor,
                section: 0,
                camera: None,
            };
            match kind {
                Some(SectionKind::References) => {
                    let place = model.reference_in(focus, cursor)?;
                    return Some(Enter::Open(place.path.clone(), Some(place.at.0 as usize)));
                }
                Some(SectionKind::Dependencies) => return Some(Enter::Go(into)),
                Some(SectionKind::Used) => return Some(Enter::Docs(cursor)),
                Some(SectionKind::Available | SectionKind::Members)
                    if model.offered(cursor).is_some() =>
                {
                    return Some(match available::source(model, cursor) {
                        Some(place) => Enter::Open(place.path, Some(place.at.0 as usize)),
                        None => Enter::Unplaced(node.name.clone()),
                    });
                }
                Some(kind) if kind.is_relation() => {
                    if matches!(node.kind, NodeKind::Dependency) {
                        return Some(Enter::Go(into));
                    }
                    let parent = node.parent.unwrap_or(Model::ROOT);
                    return Some(Enter::Go(Place {
                        focus: parent,
                        cursor,
                        section: 0,
                        camera: None,
                    }));
                }
                _ => {}
            }
            let path = model.root.join(model.path(cursor));
            let line = node.span.map(|span| span.start.0 as usize);
            match node.kind {
                NodeKind::File { .. } | NodeKind::Type | NodeKind::Member { .. } => {
                    Some(Enter::Open(path, line))
                }
                _ => Some(Enter::Down),
            }
        })
        .flatten();
        match entered {
            Some(Enter::Open(path, line)) => KeyResult::Open(path, line),
            Some(Enter::Go(place)) => {
                self.go(place);
                KeyResult::Consumed
            }
            Some(Enter::Docs(part)) => {
                self.show_docs(part, cx);
                KeyResult::Consumed
            }
            Some(Enter::Unplaced(name)) => {
                cx.editor
                    .set_error(format!("{name}: its place in the package isn't known"));
                KeyResult::Consumed
            }
            Some(Enter::Down) | None => {
                self.down(cx.editor);
                KeyResult::Consumed
            }
        }
    }

    /// The documentation of the used part `part` of a package, in a popup: the server's hover
    /// at a place of the repository that uses it, else at its definition in the package.
    fn show_docs(&self, part: NodeId, cx: &mut crate::commands::Context) {
        let editor = &*cx.editor;
        let asked = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let place = model.part_place(part)?;
            let place = place
                .site
                .clone()
                .unwrap_or_else(|| place.definition.clone());
            let client = session::client_for(editor, &place.path, Ask::Hover)?;
            Some((place, client))
        })
        .flatten();
        let Some((place, client)) = asked else {
            let message = session::with(editor, |session| {
                let model = session.model.as_ref()?;
                let place = model.part_place(part)?;
                let path = place
                    .site
                    .as_ref()
                    .unwrap_or(&place.definition)
                    .path
                    .clone();
                Some(vortex_codex_layout::index::one_line(&session::no_server(
                    editor,
                    session.servers_started,
                    &path,
                    "documentation",
                )))
            })
            .flatten()
            .unwrap_or_else(|| "no server for documentation".to_string());
            cx.editor.set_error(message);
            return;
        };
        let open = cx
            .editor
            .document_by_path(&place.path)
            .map(|doc| doc.text().to_string());
        let hidden = cx.editor.language_servers.hidden_documents.clone();
        let language = {
            let loader = cx.editor.syn_loader.load();
            vortex_codex::documents::language_id(&loader, &place.path).unwrap_or_default()
        };
        cx.jobs.callback(async move {
            let uri = vortex_lsp::lsp::Url::from_file_path(&place.path)
                .map_err(|_| anyhow::anyhow!("not a file"))?;
            // the editor's buffer is open on the server already; a file is opened for the
            // time of the request
            let _document = match open {
                Some(_) => None,
                None => {
                    let text = tokio::fs::read_to_string(&place.path).await?;
                    Some(vortex_codex::documents::TempDocument::open(
                        &client,
                        &hidden,
                        uri.clone(),
                        language,
                        &text,
                    ))
                }
            };
            let hover = vortex_codex::lsp::hover(&client, &uri, place.at).await?;
            let name = client.name().to_string();
            let call =
                move |editor: &mut Editor, compositor: &mut crate::compositor::Compositor| {
                    let Some(hover) = hover else {
                        editor.set_status("no documentation");
                        return;
                    };
                    use crate::ui::{lsp::hover::Hover, Popup};
                    let contents = Hover::new(vec![(name, hover)], editor.syn_loader.clone());
                    let popup = Popup::new(Hover::ID, contents).auto_close(true);
                    compositor.replace_or_push(Hover::ID, popup);
                };
            Ok(crate::job::Callback::EditorCompositor(Box::new(call)))
        });
    }
}

/// What a relation's request is called in a note (`no server answers implementations`).
fn relation_name(relation: Relation) -> &'static str {
    match relation {
        Relation::Implementations => "implementations",
        Relation::Definition => "definitions",
        Relation::TypeDefinition => "type definitions",
        Relation::References => "references",
    }
}

/// The relation a section of the Bibliography shows.
fn relation_of(kind: SectionKind) -> Option<Relation> {
    Some(match kind {
        SectionKind::Implementations => Relation::Implementations,
        SectionKind::Definition => Relation::Definition,
        SectionKind::TypeDefinition => Relation::TypeDefinition,
        SectionKind::References => Relation::References,
        _ => return None,
    })
}

/// How many of the rows that the cursor goes on a page has from the cursor's: the row it leaves
/// stays in sight, beside the headings and the notes that come into sight with the new one.
fn page_rows(column: &layout::Column, down: bool) -> usize {
    let on = |entry: &usize| column.item(*entry).is_some() || column.text(*entry).is_some();
    let rows: Vec<usize> = (0..column.entries.len()).filter(on).collect();
    let at = column
        .marked
        .and_then(|marked| rows.iter().position(|&row| row == marked));
    let Some(at) = at else {
        return 1;
    };
    let within = |entries: usize| entries < column.shown.len();
    let fitting = if down {
        // up to the row after it, less that
        let ends = rows[at + 1..].iter().skip(1).copied();
        ends.chain([column.entries.len()])
            .take_while(|end| within(end - 1 - rows[at]))
            .count()
    } else {
        let starts = rows[..at].iter().rev().skip(1).map(|row| row + 1);
        starts
            .chain([0])
            .take_while(|start| within(rows[at] - start))
            .count()
    };
    fitting.max(1)
}
