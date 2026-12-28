//! The Index on the Codex screen: the path (when there is room), the list of what is in the focus,
//! numbered by weight (`vortex_codex_layout::index` lays them out), and beside the list what the
//! cursor is on, as itself (`super::beside`).
//!
//! - **Place**: the focus is the node whose sections the list has, the cursor one of their
//!   items, in a section. A cursor the focus doesn't list (a search, `V`) makes its parent the
//!   focus; a cursor on the focus (a file whose symbols are on their way) waits there for the
//!   first item.
//! - **Keys**: `j` `k` through the list (across its sections), `Tab` to the next section, `l`
//!   into the cursor's item, `u` and `d` to who uses it and to what it uses, `h` back to where
//!   one came from, else up a level (`lead`). `Enter` on an entry of the Bibliography (an
//!   import, an importer, a caller, a file that changes with it...) goes to that node (it
//!   becomes the cursor among its siblings, recorded for `ga`), on a dependency into the
//!   package, on a reference opens the editor at it, on a part of a package shows its
//!   documentation, on a file or a symbol opens it in the editor, on a folder does what `l`
//!   does; `Esc` up a level and out at the top. Digits type an index number of the cursor's
//!   section: the cursor goes to that item at every digit, `Esc` drops a partial number.
//! - **Settling**: the list's order follows the weights until its facts are in (no job
//!   of the plan left for a file under the focus, and a map made since holds their answers), or
//!   until the user moves in it; then it holds, for the numbers not to shift, until the focus
//!   changes.
//! - **Asked on demand**: the symbols of the focus and of the files its list names places in,
//!   the callers and calls of the focus's functions, the Bibliography's relations of the focus
//!   (implementations, definitions, references), the history once, and every file's imports in
//!   the background (they weigh). Nothing is asked for a row the cursor passes over.
//! - **Folio documents** (see docs/guide/codex/folio-documents.md): read as text when the Index
//!   first draws and again after `session::folio_docs_changed` (a save of one, the disk looked at
//!   again). The repository's level lists them in a Folios section after its own; a file or a
//!   symbol they mention lists them in its Bibliography and says `in 2 folios`. `Enter`
//!   opens one (at its first mention of the focus).

use std::path::Path;
use std::sync::Arc;

use vortex_codex::lsp::Ask;
use vortex_codex::model::{Load, Model, NodeId, NodeKind};
use vortex_codex_layout::index::{self as layout, Index, IndexView};
use vortex_codex_layout::sections::{self, Section, SectionKind, Text};
use vortex_codex_layout::{describe, Graph, Kind, NodeId as GraphId};
use vortex_view::{input::KeyEvent, keyboard::KeyCode, Editor};

use super::super::session::{self, Map, Session};
use super::{available, Codex, KeyResult, Place};
use crate::folios::runs::store::{self, Store};
use crate::folios::scan::Documents;

mod does;
mod enter;
pub(super) mod lead;
mod life;
mod notes;
mod wants;

pub(super) use does::Doings;
pub(super) use life::Lives;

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

impl Codex {
    /// Where the cursor's node is in the focus's sections, if it is.
    fn listed(map: &Map, focus: GraphId, cursor: GraphId) -> bool {
        sections::sections(&map.graph, &map.facts, focus)
            .iter()
            .any(|section| section.items.contains(&cursor))
    }

    /// Inside the session: draws the Index when the view or the map changed, settles the
    /// order, asks the task what the page needs.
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
            && !Self::listed(map, focus, cursor)
        {
            if self.listed == Some(self.place.focus) {
                // the list had it, and an answer took it away: the page stays, the cursor at the
                // beginning of what it was in
                self.want_section = self.index_section_kind().map(|kind| match kind {
                    SectionKind::Named => SectionKind::Callers,
                    kind => kind,
                });
                self.place.cursor = self.place.focus;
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
        // a section the cursor goes to once it has an item (what is drawn can be another page, or
        // one of an older map, whose ids mean something else in this one)
        let page = Self::index_id(map, model, self.place.focus);
        let drawn = self.index.as_ref();
        let drawn = drawn.filter(|(of, view, _)| *of == version && view.focus == page);
        if let (Some(kind), Some((_, _, index))) = (self.want_section, drawn) {
            let first = index.middle().and_then(|column| {
                let at = column
                    .sections
                    .iter()
                    .position(|section| section.kind == kind)?;
                // who calls it, as long as nobody but their names tells
                let named = || {
                    let mut sections = column.sections.iter();
                    let named = sections.position(|section| section.kind == SectionKind::Named);
                    named.filter(|_| kind == SectionKind::Callers)
                };
                let at = match column.sections[at].items.is_empty() {
                    true => named()?,
                    false => at,
                };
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
        let life = self.life_sections(session, editor);
        let does = self.does_section(session, editor, width);
        // laid out again at once when it moved the cursor (onto the first item, when it waited
        // on the focus): the notes are the new cursor's
        let mut hovered = None;
        for _ in 0..2 {
            let cursor = Self::index_id(map, model, self.place.cursor);
            let mut view = IndexView::new(focus, width, height);
            view.cursor = Some((self.place.section, cursor));
            view.scroll = self.scroll;
            view.on_folio = on_folio.clone();
            let mut untold = false;
            if let Some((sections, note, more)) = &life {
                (view.life, view.note) = (Some(sections.clone()), note.clone());
                view.field = Self::field_of(map, model, self.place.focus)
                    .map(|name| (name, Self::field_sections(map, model, self.place.focus)));
                untold = *more && sections.is_empty();
            }
            if let Some((does, note)) = &does {
                (view.does, view.note) = (Some(does.clone()), note.clone());
                untold =
                    does.rows.is_empty() && session.steps_of(model, self.place.focus).is_none();
            }
            // (a page whose function the map doesn't have yet is its parent's meanwhile)
            untold |= does.is_some() && !map.to_graph.contains_key(&self.place.focus);
            // (what a file defines comes first in its list, and often after its imports are known)
            view.waits = cursor == focus
                && (self.want_section.is_some()
                    || untold
                    || Self::defines_later(map, model, self.place, behind));
            view.named = Self::named_row(editor, model, self.place.focus).map(|(title, open)| {
                // (it stands over what the function does)
                let open = (open && does.is_none()) || self.named_open == Some(self.place.focus);
                (focus, title, open)
            });
            // the Folio documents: below the focus, and what they mention
            let texts = folio_texts(&docs, runs, &map.graph, focus);
            if !texts.is_empty() {
                let texts = Section::of_texts(SectionKind::Folios, texts);
                view.texts.push((focus, texts));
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
            // what the empty sections of the focus say
            let id = self.place.focus;
            if let Some(&graph) = map.to_graph.get(&id) {
                for kind in sections::kinds(&map.graph, &map.facts, graph) {
                    let kind = match kind {
                        SectionKind::Callees if does.is_some() => SectionKind::Does,
                        kind => kind,
                    };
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
        self.listed = (self.place.cursor != self.place.focus).then_some(self.place.focus);
        // a package is still waited for where the drawing itself put the cursor: only a key, or
        // another place, ends the wait
        if let Some((_, at)) = &mut self.package {
            *at = self.place;
        }
        // the section waited for has an item now: the cursor goes to it in the next frame
        let arrived = self.want_section.is_some_and(|kind| {
            let column = self.index.as_ref().and_then(|(_, _, index)| index.middle());
            let mut sections = column.into_iter().flat_map(|column| &column.sections);
            sections.any(|section| {
                let by_name = kind == SectionKind::Callers && section.kind == SectionKind::Named;
                (section.kind == kind || by_name) && !section.items.is_empty()
            })
        });
        if arrived {
            vortex_event::request_redraw();
        }
        let info = match self.document(&docs, map) {
            _ if self.is_on_row() => {
                let said = self.row_said(model).or_else(|| self.step_said(model));
                said.unwrap_or_else(|| {
                    let focus = Self::index_id(map, model, self.place.focus);
                    describe(&map.graph, &map.facts, focus)
                })
            }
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

        // what stands beside it, and over the repository's level
        let room = self.index.as_ref().and_then(|(_, _, index)| index.beside);
        if let Some(room) = room.filter(|_| self.inside.is_none()) {
            self.want_beside(session, editor, &docs, room.w.max(2) as usize - 1);
        }
        self.want_band(session, editor);

        // what packages offer, once its section shows
        let index = self.index.as_ref().map(|(_, _, index)| index);
        for id in available::shown(index?, session.map.as_ref()?) {
            session.want_offers(editor, id);
        }
        let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
        // what to ask next, when the page or the map changed (not for each row that the cursor is on)
        if self
            .wants
            .as_ref()
            .is_none_or(|(v, place, _)| *v != asked || place.focus != self.place.focus)
        {
            let wants = self.index_wants(session, map, model);
            let whole = Self::functions_of(map, model, self.place.focus).is_some();
            self.wants = whole.then(|| (asked, self.place, wants.clone()));
            session.want(session::Owner::Index, editor, wants);
        }
        Some(info)
    }

    /// Whether what the focused file defines isn't known yet, or not to this map.
    fn defines_later(map: &Map, model: &Model, place: Place, behind: u64) -> bool {
        let file = place.focus;
        if place.cursor != file
            || !matches!(model.node(file).kind, NodeKind::File { code: true, .. })
        {
            return false;
        }
        match model.state(file).map(|state| &state.symbols) {
            Some(Load::Ready { .. }) if behind > 0 => {
                let mut symbols = model.node(file).children.iter();
                !symbols.any(|id| map.to_graph.contains_key(id))
            }
            Some(Load::Ready { .. }) => false,
            Some(Load::Failed(_)) => false,
            _ => true,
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
        let (_, view, index) = self.index.as_ref()?;
        if view.life.is_some() {
            // (its rows are told in their order)
            return Some(Vec::new());
        }
        let column = index.middle()?;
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

    /// The last Index, for tests.
    pub fn index(&self) -> Option<&Index> {
        self.index.as_ref().map(|(_, _, index)| index)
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
        self.leads = None;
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
                self.out(cx.editor);
                KeyResult::Consumed
            }
            KeyCode::Char(way @ ('u' | 'd')) => {
                self.lead(cx.editor, way == 'u');
                KeyResult::Consumed
            }
            KeyCode::Char('z') => {
                let width = self.index.as_ref().map_or(0, |(_, view, _)| view.width);
                if !self.unfold_all(width) {
                    return None;
                }
                KeyResult::Consumed
            }
            KeyCode::Tab => {
                self.next_section(cx.editor);
                KeyResult::Consumed
            }
            KeyCode::Esc => match self.is_at_top() {
                true => KeyResult::Close,
                false => {
                    self.back(cx.editor);
                    KeyResult::Consumed
                }
            },
            KeyCode::Char('l') => {
                self.down(cx.editor);
                KeyResult::Consumed
            }
            KeyCode::Enter => self.enter_item(cx),
            _ => return None,
        })
    }

    /// The middle column's rows the cursor can be on (its items and its documents) in order,
    /// and the cursor's position among them, as drawn.
    fn column(&self, editor: &Editor) -> Option<(Vec<Row>, Option<usize>)> {
        let (_, _, index) = self.index.as_ref().filter(|_| !self.held)?;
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
        match row {
            Row::Node(section, id) => {
                self.text = None;
                (self.place.section, self.place.cursor) = (section, id);
            }
            Row::Text(section, index) => {
                self.text = Some((self.place.focus, section, index));
                self.place.section = section;
            }
        }
    }

    /// Whether the cursor is on a row of the life of something, or of what a function does.
    pub(super) fn is_on_row(&self) -> bool {
        self.is_on_life() || self.is_on_steps()
    }

    /// What the row under the cursor names, or what it is about, if it is on one.
    pub(super) fn row_node(&self, model: &Model) -> Option<NodeId> {
        self.life_node(model).or_else(|| self.step_node(model))
    }

    /// The document the cursor is on, if it is on one: its index among `docs`.
    pub(super) fn document(&self, docs: &Documents, map: &Map) -> Option<usize> {
        let (focus, _, index) = self.text.filter(|_| !self.is_on_row())?;
        let focus = map.to_graph.get(&focus)?;
        documents_below(docs, &map.graph, *focus)
            .get(index)
            .copied()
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
        let Some((rows, _)) = self.column(editor) else {
            return;
        };
        let section = self.place.section;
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

    /// The mouse's wheel at a cell of the terminal: the code beside, or the list.
    pub fn wheel(&mut self, editor: &Editor, (x, y): (u16, u16), down: bool) {
        let by = editor.config().scroll_lines.unsigned_abs();
        if self.is_searching() {
            return self.search_wheel((x, y), down, by);
        }
        if self.expanded() {
            return;
        }
        let area = self.beside.area;
        if (area.x..area.right()).contains(&x) && (area.y..area.bottom()).contains(&y) {
            self.beside.roll(down, by);
        } else {
            self.step(editor, if down { by as isize } else { -(by as isize) });
        }
    }

    /// The commands of the keymap that mean something in the Index: `gg`, `ge` and the paging
    /// keys. Returns whether `name` is one.
    pub fn command(&mut self, name: &str, editor: &Editor) -> bool {
        if self.is_searching() {
            return self.search_command(name);
        }
        if self.expanded() {
            return false;
        }
        let index = self.index.as_ref();
        // the code beside, while there is one
        if index.is_some_and(|(_, _, index)| index.beside.is_some()) {
            let down = matches!(name, "page_cursor_half_down" | "half_page_down");
            if down || matches!(name, "page_cursor_half_up" | "half_page_up") {
                self.beside.page(down);
                return true;
            }
        }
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
