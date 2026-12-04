//! The Index on the Codex screen (this fork): columns of the focus's children, numbered by weight
//! (`vortex_codex_layout::index` lays them out).
//!
//! - **Place**: the focus is the focus column's parent, the cursor one of its items; a cursor
//!   elsewhere makes its parent the focus, a cursor on the focus (a file whose symbols are on
//!   their way) waits there for the first item.
//! - **Keys**: `h` up a level, `l` into the cursor's item, `j` `k` through the focus column,
//!   `Enter` opens a file or a symbol in the editor (on a folder, `l`), `Esc` up a level and out
//!   at the top. Digits type an index number: the cursor goes to that item on the last digit
//!   (the column's numbers have one width), `Esc` drops a partial number.
//! - **Settling**: the focus column's order follows the weights until its facts are in (no job
//!   of the plan left for a file under the focus, and a map made since holds their answers), or
//!   until the user moves in it; then it holds, for the numbers not to shift, until the focus
//!   changes.

use std::path::PathBuf;

use tui::buffer::Buffer as Surface;
use vortex_codex::model::{Load, Model, NodeId, NodeKind};
use vortex_codex_layout::index::{self as layout, Index, IndexView, Paint, Role};
use vortex_codex_layout::{describe, Graph, NodeId as GraphId};
use vortex_view::{
    graphics::{Rect, Style},
    input::KeyEvent,
    keyboard::KeyCode,
    Editor,
};

use super::super::session::{self, Map, Session, Wants};
use super::{live_children, Codex, KeyResult, Place};

/// The settling of the focus column's order.
#[derive(Debug, Clone, Default)]
pub(super) struct Settle {
    /// The focus it is for.
    pub focus: Option<NodeId>,
    /// The order, once it holds (model ids).
    pub order: Option<Vec<NodeId>>,
    /// The map version that holds every answer for the focus's files, once none is pending.
    pub wait: Option<u64>,
}

impl Codex {
    /// The focus column's parent for the cursor: its parent, unless it is the focus itself.
    fn index_focus(model: &Model, place: Place) -> NodeId {
        if place.cursor == place.focus || place.cursor == Model::ROOT {
            return place.focus;
        }
        model.node(place.cursor).parent.unwrap_or(Model::ROOT)
    }

    /// What an empty column says: a code file whose symbols are on their way, or none.
    fn note(model: &Model, id: NodeId) -> Option<String> {
        let node = model.node(id);
        if live_children(model, id) > 0 {
            return None;
        }
        Some(match &node.kind {
            NodeKind::File { code: true, .. } => match model.state(id).map(|state| &state.symbols)
            {
                Some(Load::Ready { .. }) => "no symbols".to_string(),
                Some(Load::Failed(error)) => format!("no symbols: {error}"),
                _ => "symbols loading".to_string(),
            },
            NodeKind::Folder | NodeKind::Repo => "empty folder".to_string(),
            _ => return None,
        })
    }

    /// Inside the session: draws the Index when the view or the map changed, settles the
    /// order, asks the task what the columns need. Returns the info line.
    pub(super) fn update_index(
        &mut self,
        session: &mut Session,
        editor: &Editor,
        width: usize,
        height: usize,
    ) -> Option<String> {
        let version = session.version;
        let asked = (version, session.planned);
        let behind = session.maps_behind();
        let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
        self.place.focus = Self::index_focus(model, self.place);
        if self.settle.focus != Some(self.place.focus) {
            self.settle = Settle {
                focus: Some(self.place.focus),
                ..Settle::default()
            };
            self.scroll = 0;
            self.digits.clear();
        }
        let focus = Self::graph_id(map, model, self.place.focus);
        let mut view = IndexView::new(focus, width, height);
        view.cursor = Some(Self::graph_id(map, model, self.place.cursor));
        view.scroll = self.scroll;
        view.order = self.settle.order.as_ref().map(|order| {
            order
                .iter()
                .filter_map(|id| map.to_graph.get(id).copied())
                .collect()
        });
        for id in [self.place.focus, self.place.cursor] {
            if let (Some(note), Some(&graph)) = (Self::note(model, id), map.to_graph.get(&id)) {
                view.notes.push((graph, note));
            }
        }
        if self
            .index
            .as_ref()
            .is_none_or(|(v, old, _)| *v != version || *old != view)
        {
            let index = layout::index(&map.graph, &map.facts, &view);
            self.index = Some((version, view, index));
        }
        let (_, _, index) = self.index.as_ref()?;
        self.scroll = index.scroll();
        // the cursor on the item marked (the first, when it waited on the focus)
        let marked = index
            .focus_column()
            .and_then(|column| Some(column.items[column.marked?]));
        if let Some(cursor) = marked.and_then(|id| map.to_model.get(&id).copied()) {
            if Self::graph_id(map, model, self.place.cursor) != marked.unwrap_or(Graph::ROOT) {
                self.place.cursor = cursor;
            }
        }
        let info = marked
            .map(|cursor| describe(&map.graph, &map.facts, cursor))
            .unwrap_or_default();

        // the order holds once the focus's facts are in
        let planned = self
            .wants
            .as_ref()
            .is_some_and(|(_, place, _)| place.focus == self.place.focus);
        if self.settle.order.is_none() && planned {
            let under = model.root.join(model.path(self.place.focus));
            if session.pending_under(&under) {
                self.settle.wait = None;
            } else {
                let wait = *self.settle.wait.get_or_insert(version + behind);
                if version >= wait {
                    self.settle_with(map);
                }
            }
        }

        // what to ask next, when the place or the map changed
        let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
        if self
            .wants
            .as_ref()
            .is_none_or(|(v, place, _)| *v != asked || *place != self.place)
        {
            let wants = self.index_wants(map, model);
            self.wants = Some((asked, self.place, wants.clone()));
            let model = session.model.as_mut()?;
            let plan = session::plan(editor, model, &wants);
            session.send_plan(plan);
        }
        Some(info)
    }

    /// The focus column's order holds from now on (as drawn). Outside the session.
    fn settle_order(&mut self) {
        if self.settle.order.is_some() {
            return;
        }
        let order = session::with(|session| self.drawn_order(session.map.as_ref()?)).flatten();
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

    /// The focus column's items as drawn, in model ids.
    fn drawn_order(&self, map: &Map) -> Option<Vec<NodeId>> {
        let column = self.index.as_ref()?.2.focus_column()?;
        Some(
            column
                .items
                .iter()
                .filter_map(|id| map.to_model.get(id).copied())
                .collect(),
        )
    }

    /// What the Index needs asked: the symbols of the focus's file and of the files in the
    /// columns (the focus column's first), the calls of the focus file's functions (the
    /// cursor's first, then in the column's order), and the imports of the files under the
    /// cursor, then under the focus (for its order to settle soon), then the rest.
    fn index_wants(&self, map: &Map, model: &Model) -> Wants {
        let Some((_, _, index)) = &self.index else {
            return Wants::default();
        };
        let to_model = |id: GraphId| map.to_model.get(&id).copied();
        let is_code = |id: NodeId| matches!(model.node(id).kind, NodeKind::File { code: true, .. });
        let cursor = Self::alive(model, self.place.cursor);
        let focus_file = model.file_of(self.place.focus);
        let mut wants = Wants::default();
        let mut push = |wants: &mut Wants, id: NodeId| {
            if is_code(id) && !wants.symbols.contains(&id) {
                wants.symbols.push(id);
            }
        };
        if let Some(file) = focus_file {
            push(&mut wants, file);
        }
        push(&mut wants, cursor);
        let by_role = |role: Role| index.columns.iter().filter(move |c| c.role == role);
        for role in [Role::Focus, Role::Children, Role::Parent] {
            for column in by_role(role) {
                for &id in &column.items[column.shown.clone()] {
                    if let Some(id) = to_model(id) {
                        push(&mut wants, id);
                    }
                }
            }
        }
        if let Some(file) = focus_file {
            let callable =
                |id: NodeId| matches!(model.node(id).kind, NodeKind::Member { callable: true });
            let ours = |id: NodeId| callable(id) && model.file_of(id) == Some(file);
            let mut functions: Vec<NodeId> =
                Some(cursor).filter(|&id| ours(id)).into_iter().collect();
            for column in by_role(Role::Focus).chain(by_role(Role::Children)) {
                for id in column.items.iter().filter_map(|&id| to_model(id)) {
                    if ours(id) && !functions.contains(&id) {
                        functions.push(id);
                    }
                }
            }
            for id in model.symbols(file) {
                if ours(id) && !functions.contains(&id) {
                    functions.push(id);
                }
            }
            wants.calls = Some((file, functions));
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

    /// Draws the last Index into `area` (below the header row).
    pub(super) fn paint_index(
        &self,
        theme: &vortex_view::Theme,
        area: Rect,
        height: usize,
        surface: &mut Surface,
    ) {
        let Some((_, _, index)) = &self.index else {
            return;
        };
        let cursor = theme.codex_cursor();
        let way = theme.get("ui.cursorline");
        // the cursor's item, and the way down in the parent columns
        let mut marks = Vec::new();
        for column in &index.columns {
            let Some(rect) = column.marked.and_then(|marked| column.rect(marked)) else {
                continue;
            };
            let bg = match column.role {
                Role::Focus => cursor.bg,
                Role::Parent => way.bg,
                Role::Children => continue,
            };
            marks.push((rect, bg));
        }
        let sheet = &index.sheet;
        for y in 0..sheet.height.min(height) {
            for x in 0..sheet.width.min(area.width as usize) {
                let glyph = sheet.get(x, y);
                let bg = marks
                    .iter()
                    .find(|(rect, _)| rect.contains(x as i32, y as i32))
                    .and_then(|(_, bg)| *bg);
                if glyph.ch == ' ' && bg.is_none() {
                    continue;
                }
                let mut style = Self::paint_style(theme, glyph.paint);
                if bg.is_some() {
                    style = style.patch(Style {
                        bg,
                        ..Default::default()
                    });
                }
                let at = (area.x + x as u16, area.y + 1 + y as u16);
                surface[at].set_char(glyph.ch).set_style(style);
            }
        }
    }

    fn paint_style(theme: &vortex_view::Theme, paint: Paint) -> Style {
        match paint {
            Paint::Blank => theme.get("ui.background"),
            Paint::Border | Paint::Mark | Paint::Marker => theme.get("ui.text.inactive"),
            Paint::Number => theme.get("ui.linenr"),
            Paint::Folder => theme.get("ui.text.directory"),
            Paint::Name => theme.get("ui.text"),
            Paint::Text => theme.get("ui.text.inactive"),
        }
    }

    /// The style of a cell of the Index, for tests.
    pub fn index_cell_style(&self, theme: &vortex_view::Theme, paint: Paint) -> Style {
        Self::paint_style(theme, paint)
    }

    /// The last Index, for tests.
    pub fn index(&self) -> Option<&Index> {
        self.index.as_ref().map(|(_, _, index)| index)
    }

    /// The digits of an index number typed so far.
    pub fn digits(&self) -> &str {
        &self.digits
    }

    /// Whether the focus column's order holds (for tests).
    pub fn order_settled(&self) -> bool {
        self.settle.order.is_some()
    }

    /// A key in the Index; `None` for the keys both views share.
    pub(super) fn index_key(&mut self, key: KeyEvent) -> Option<KeyResult> {
        if let KeyCode::Char(digit @ '0'..='9') = key.code {
            self.type_digit(digit);
            return Some(KeyResult::Consumed);
        }
        if key.code == KeyCode::Esc && !self.digits.is_empty() {
            self.digits.clear();
            return Some(KeyResult::Consumed);
        }
        // any other key drops a partial number
        self.digits.clear();
        Some(match key.code {
            KeyCode::Char('j') => {
                self.step(1);
                KeyResult::Consumed
            }
            KeyCode::Char('k') => {
                self.step(-1);
                KeyResult::Consumed
            }
            KeyCode::Char('h') => {
                self.up();
                KeyResult::Consumed
            }
            KeyCode::Esc => match self.place.focus == Model::ROOT {
                true => KeyResult::Close,
                false => {
                    self.up();
                    KeyResult::Consumed
                }
            },
            KeyCode::Char('l') => {
                self.down();
                KeyResult::Consumed
            }
            KeyCode::Enter => self.open_or_down(),
            _ => return None,
        })
    }

    /// The focus column's items and the cursor's position in it, as drawn.
    fn column(&self) -> Option<(Vec<NodeId>, Option<usize>)> {
        let (_, _, index) = self.index.as_ref()?;
        let column = index.focus_column()?;
        session::with(|session| {
            let map = session.map.as_ref()?;
            let items: Vec<NodeId> = column
                .items
                .iter()
                .filter_map(|id| map.to_model.get(id).copied())
                .collect();
            Some((items, column.marked))
        })
        .flatten()
    }

    fn type_digit(&mut self, digit: char) {
        let Some((items, _)) = self.column() else {
            return;
        };
        self.digits.push(digit);
        if self.digits.len() < layout::digits(items.len()) {
            return;
        }
        let number: usize = self.digits.parse().unwrap_or(0);
        self.digits.clear();
        if (1..=items.len()).contains(&number) {
            self.settle_order();
            self.place.cursor = items[number - 1];
        }
    }

    /// `j` `k`: the next or previous item of the focus column.
    fn step(&mut self, by: isize) {
        let Some((items, Some(at))) = self.column() else {
            return;
        };
        let to = (at as isize + by).clamp(0, items.len() as isize - 1) as usize;
        self.settle_order();
        self.place.cursor = items[to];
    }

    /// `h`: up a level, the cursor on where it was.
    fn up(&mut self) {
        let Some(parent) = session::with(|session| {
            let model = session.model.as_ref()?;
            let focus = Self::alive(model, self.place.focus);
            Some((focus, model.node(focus).parent?))
        })
        .flatten() else {
            return;
        };
        let (focus, parent) = parent;
        self.go(Place {
            focus: parent,
            cursor: focus,
            camera: None,
        });
    }

    /// `l`: into the cursor's item, when it has items or a code file's symbols may come.
    fn down(&mut self) {
        let into = session::with(|session| {
            let model = session.model.as_ref()?;
            let cursor = Self::alive(model, self.place.cursor);
            let node = model.node(cursor);
            let enters = live_children(model, cursor) > 0
                || matches!(node.kind, NodeKind::File { code: true, .. })
                || node.nested == vortex_codex::model::Nested::Unscanned;
            (enters && cursor != self.place.focus).then_some(cursor)
        })
        .flatten();
        if let Some(cursor) = into {
            self.go(Place {
                focus: cursor,
                cursor,
                camera: None,
            });
        }
    }

    /// `Enter`: a file or a symbol in the editor, at its line; a folder, as `l`.
    fn open_or_down(&mut self) -> KeyResult {
        let opened = session::with(|session| {
            let model = session.model.as_ref()?;
            let cursor = Self::alive(model, self.place.cursor);
            let node = model.node(cursor);
            let path = model.root.join(model.path(cursor));
            let line = node.span.map(|span| span.start.0 as usize);
            match node.kind {
                NodeKind::File { .. } | NodeKind::Type | NodeKind::Member { .. } => {
                    Some((path, line))
                }
                _ => None,
            }
        })
        .flatten();
        match opened {
            Some((path, line)) => KeyResult::Open(path, line),
            None => {
                self.down();
                KeyResult::Consumed
            }
        }
    }
}
