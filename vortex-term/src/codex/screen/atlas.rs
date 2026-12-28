//! The Atlas on the Codex screen: how it opens and closes, its view, its colors, the moves of its
//! cursor and its zoom, and what it needs asked.
//!
//! What it is drawn from is made while it is open and nobody waits for it
//! ([`crate::codex::session::atlas`]): until then the screen says so, and the keys that leave work.

use std::sync::Arc;
use std::time::Instant;

use tui::buffer::Buffer as Surface;
use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_codex_layout::map::render::mark_folio;
use vortex_codex_layout::map::zoom::STEP;
use vortex_codex_layout::sections::SectionKind;
use vortex_codex_layout::{
    describe, has_place, nearest, next_group, render, Camera, Card, Cell, Class, Direction,
    Drawing, Graph, Kind, NodeId as GraphId, View, Weights, World,
};
use vortex_view::graphics::{Modifier, Rect, Style};
use vortex_view::{Editor, Theme};

use super::{live_children, search, Codex, KeyResult, Place, Sought, TextAt};
use crate::codex::animate;
use crate::codex::opening::plain;
use crate::codex::session::{self, atlas::Drawn, Map, Session, Wants};
use crate::dashboard::languages::thousands;

pub(super) struct Atlas {
    open: bool,
    /// The key was pressed since the last frame: that one says where it opens.
    opening: bool,
    /// Held while it is on the screen: what is made for it goes on only as long.
    watcher: Option<Arc<()>>,
    /// The page of the Index that it was opened from, and the place it opened at.
    left: Option<(Left, Place)>,
    /// The place it was last left at.
    last: Option<Place>,
    since: Instant,
    /// What is being done, while there is nothing to draw.
    said: String,
    /// The map that is drawn, for the keys, and its drawing.
    drawn: Option<Arc<Drawn>>,
    drawing: Option<(Key, View, Drawing)>,
    /// The cursor's card in the drawing's graph.
    cursor: GraphId,
    /// Around the focus.
    weights: Option<(u64, GraphId, Weights)>,
    /// The camera gliding to where the keys put it, and the frame of the moment (none at rest: the
    /// drawing drawn is the keys' one).
    motion: animate::Motion,
    frame: Option<(Camera, Drawing)>,
    pub tree_lines: bool,
    /// Colors by top folder.
    pub tint: bool,
}

/// What a drawing was made for: what the session has for the Atlas, and the Folio's version.
type Key = (u64, Option<u64>);

/// A page of the Index as it was left, to come back to: all that says where the cursor is on it and
/// what it still waits for. What is unfolded on it stays with the pages.
struct Left {
    place: Place,
    text: Option<TextAt>,
    line: Option<search::Line>,
    listed: Option<NodeId>,
    cursor_at: Option<(NodeId, Sought)>,
    inside: Option<(Option<SectionKind>, NodeId)>,
    own: bool,
    want_section: Option<SectionKind>,
    leads: Option<bool>,
}

impl Default for Atlas {
    fn default() -> Self {
        Self {
            open: false,
            opening: false,
            watcher: None,
            left: None,
            last: None,
            since: animate::now(),
            said: String::new(),
            drawn: None,
            drawing: None,
            cursor: Graph::ROOT,
            weights: None,
            motion: Default::default(),
            frame: None,
            tree_lines: true,
            tint: true,
        }
    }
}

impl Atlas {
    /// Drops what only an Atlas on the screen needs.
    pub fn lighten(&mut self) {
        self.watcher = None;
        self.drawn = None;
        self.drawing = None;
        self.weights = None;
        self.motion.reset();
        self.frame = None;
    }

    pub fn is_drawn(&self) -> bool {
        self.drawing.is_some()
    }

    /// Whether it is open and still where it was opened.
    pub fn is_untouched(&self, place: &Place) -> bool {
        let same = |at: &Place| (at.focus, at.cursor) == (place.focus, place.cursor);
        self.open && self.left.as_ref().is_some_and(|(_, at)| same(at))
    }

    /// What it was opened at is known as `place`.
    pub fn settle(&mut self, place: &Place) {
        if let Some((_, at)) = &mut self.left {
            *at = *place;
        }
    }

    /// When it says what it is doing, while there is nothing to draw.
    pub fn speaks_at(&self) -> Option<Instant> {
        (self.open && !self.is_drawn()).then(|| self.since + plain::PATIENCE)
    }

    /// The drawing at rest, and its view: what the keys act on.
    fn current(&self) -> Option<(&View, &Drawing)> {
        let (_, view, drawing) = self.drawing.as_ref()?;
        Some((view, drawing))
    }

    fn painted(&self) -> Option<&Drawing> {
        let frame = self.frame.as_ref().map(|(_, drawing)| drawing);
        frame.or_else(|| Some(self.current()?.1))
    }
}

impl Codex {
    /// Whether the Atlas (`e`) shows in place of the Index.
    pub fn expanded(&self) -> bool {
        self.atlas.open
    }

    /// Whether something moves (a frame is due soon), for tests.
    pub fn animating(&self) -> bool {
        self.atlas.frame.is_some()
    }

    /// The scale of the view, for tests.
    pub fn scale(&self) -> Option<f64> {
        self.atlas_rest().map(|camera| camera.scale)
    }

    /// Tree lines, tints (colors by top folder).
    pub fn toggles(&self) -> (bool, bool) {
        (self.atlas.tree_lines, self.atlas.tint)
    }

    /// The last drawing, for tests: its cells and cards.
    pub fn drawing(&self) -> Option<&Drawing> {
        self.atlas.current().map(|(_, drawing)| drawing)
    }

    /// The style of a cell as drawn, for tests.
    pub fn cell_style(&self, theme: &Theme, cell: Cell) -> Style {
        self.style(theme, cell)
    }

    /// The camera the Atlas was last drawn at (the glide's, or the one at rest), for tests.
    pub fn atlas_camera(&self) -> Option<Camera> {
        let frame = self.atlas.frame.as_ref().map(|(camera, _)| *camera);
        frame.or_else(|| self.atlas_rest())
    }

    /// The Atlas's camera at rest, the one the keys work on, for tests.
    pub fn atlas_rest(&self) -> Option<Camera> {
        self.atlas.current().map(|(view, _)| view.camera)
    }

    /// The card under the cursor, if any of it is in sight, for tests.
    pub fn atlas_cursor(&self) -> Option<&Card> {
        let (view, drawing) = self.atlas.current()?;
        let card = drawing.placement.card(self.atlas.cursor)?;
        let sight = (view.width as i32, view.height as i32);
        let rect = card.rect;
        let seen = rect.x < sight.0 && rect.right() > 0 && rect.y < sight.1 && rect.bottom() > 0;
        seen.then_some(card)
    }

    /// The Atlas's drawing as last painted (a frame while it glides), for tests.
    pub fn atlas_painted(&self) -> Option<&Drawing> {
        self.atlas.painted()
    }

    /// `e` in the Index: the Atlas, at what the cursor is on.
    pub(super) fn open_atlas(&mut self) {
        self.atlas.open = true;
        self.atlas.opening = true;
        self.atlas.since = animate::now();
        self.atlas.said.clear();
        // the views ask different things (the Atlas, calls): plan again
        self.wants = None;
    }

    /// Before the first frame of the Atlas: puts the page of the Index aside.
    pub(super) fn settle_in_atlas(&mut self, map: &Map, model: &Model) {
        if !std::mem::take(&mut self.atlas.opening) {
            return;
        }
        let at = self.atlas_place(map, model);
        let left = Left {
            place: self.place,
            text: self.text.take(),
            line: self.line.take(),
            listed: self.listed.take(),
            // (it is waited for here too)
            cursor_at: self.cursor_at.clone(),
            inside: self.inside,
            own: self.own,
            want_section: self.want_section.take(),
            leads: self.leads.take(),
        };
        self.place = at;
        self.atlas.left = Some((left, at));
    }

    /// The nearest to where the cursor is that the Atlas has: what a row names, a package for what it
    /// offers, a type for its field. What isn't in the page's own system has one of its own.
    fn atlas_place(&self, map: &Map, model: &Model) -> Place {
        let placed = |id: NodeId| {
            let mut at = Some(Self::alive(model, id));
            while let Some(id) = at {
                let graph = map.to_graph.get(&id).copied();
                if let Some(graph) = graph.filter(|&graph| has_place(&map.graph, graph)) {
                    return (graph, map.to_model.get(&graph).copied().unwrap_or(id));
                }
                at = model.node(id).parent;
            }
            (Graph::ROOT, Model::ROOT)
        };
        let (system, focus) = placed(self.place.focus);
        let (card, cursor) = placed(self.row_node(model).unwrap_or(self.place.cursor));
        let mut place = Place {
            focus: match map.graph.contains(system, card) {
                true => focus,
                false => cursor,
            },
            cursor,
            section: 0,
            camera: None,
        };
        // as near as it was, where nobody went anywhere since
        let last = self.atlas.last;
        let last = last.filter(|last| (last.focus, last.cursor) == (place.focus, place.cursor));
        place.camera = last.and_then(|last| last.camera);
        place
    }

    /// `e` in the Atlas: the Index, on the page that was left, or, if the cursor went elsewhere, at
    /// where it is.
    pub(super) fn leave_atlas(&mut self, editor: &Editor) {
        if self.atlas.opening {
            self.shut_atlas();
            return;
        }
        let untouched = self.atlas.is_untouched(&self.place);
        let left = self.atlas.left.take();
        self.shut_atlas();
        if let Some((left, _)) = left.filter(|_| untouched) {
            self.place = left.place;
            self.text = left.text;
            self.line = left.line;
            self.listed = left.listed;
            self.cursor_at = left.cursor_at;
            self.inside = left.inside;
            self.own = left.own;
            self.want_section = left.want_section;
            self.leads = left.leads;
            return;
        }
        self.listed = None;
        let (focus, cursor) = (self.place.focus, self.place.cursor);
        let waits = self.want_section.is_some() || self.cursor_at.is_some();
        if focus == cursor || waits {
            return;
        }
        // (the list of what it is in, where the Atlas showed it far from there)
        self.place.section = 0;
        let parent = session::with(editor, |session| {
            session.model.as_ref()?.node(cursor).parent
        });
        self.place.focus = parent.flatten().unwrap_or(focus);
    }

    /// Closes the Atlas, whatever comes in its place.
    pub(super) fn shut_atlas(&mut self) {
        if !self.atlas.open {
            return;
        }
        self.atlas.open = false;
        self.atlas.left = None;
        if !std::mem::take(&mut self.atlas.opening) {
            self.atlas.last = Some(self.place);
            self.place.camera = None;
        }
        self.atlas.lighten();
        self.wake.cancel();
        self.wants = None;
    }

    /// Inside the session: draws the Atlas when the view or what it is drawn from changed, asks the
    /// task what it needs. Returns the header and the info line.
    pub(super) fn draw_atlas(
        &mut self,
        session: &mut Session,
        editor: &Editor,
        (width, height): (usize, usize),
    ) -> Option<(String, String)> {
        let watcher = self.atlas.watcher.get_or_insert_with(Default::default);
        let Some(drawn) = session.atlas(&watcher.clone()) else {
            self.atlas.drawn = None;
            self.atlas.drawing = None;
            let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
            let focus = Self::index_id(map, model, self.place.focus);
            if self.atlas.said.is_empty() {
                let nodes = map.graph.nodes().skip(1);
                let is_card = |kind: Kind| matches!(kind, Kind::Folder | Kind::File);
                let cards = nodes.filter(|(_, node)| is_card(node.kind)).count();
                let cards = thousands(cards as u64);
                self.atlas.said = format!("drawing the map of {cards} files and folders");
            }
            return Some((title(map, focus), String::new()));
        };
        let map = &drawn.map;
        let marks = marks_on(session, map);
        let model = session.model.as_ref()?;
        let changes = session.atlas.changes();
        let view = self.view(&drawn, model, width, height);
        self.atlas.cursor = Self::graph_id(&drawn, model, self.place.cursor);
        let key = (changes, marks.as_ref().map(|(at, _)| *at));
        let weights = &mut self.atlas.weights;
        if (weights.as_ref()).is_none_or(|(of, focus, _)| (*of, *focus) != (changes, view.focus)) {
            let around = drawn.weights.refocused(&map.graph, view.focus);
            *weights = Some((changes, view.focus, around));
        }
        let world = World {
            graph: &map.graph,
            layout: drawn.layout(),
            facts: &map.facts,
            weights: &weights.as_ref().expect("just made").2,
            public: session.atlas.public(),
        };
        let marked = |mut drawing: Drawing| {
            if let Some((_, ids)) = &marks {
                mark_folio(&mut drawing, ids);
            }
            drawing
        };
        let mut unread = Vec::new();
        let same = |(of, old, _): &(Key, View, Drawing)| *of == key && *old == view;
        if !self.atlas.drawing.as_ref().is_some_and(same) {
            let drawing = marked(render(&world, &view, None));
            unread = drawing.unread(&map.graph, world.public);
            self.atlas.drawing = Some((key, view, drawing));
        }
        // the frame of the moment while the camera glides to the view at rest
        let on = editor.config().codex.animations.atlas.is_on();
        let farthest = Camera::fit(drawn.layout(), Graph::ROOT, width, height).scale;
        let frame = self.atlas.motion.frame(
            view.camera,
            on,
            animate::now(),
            animate::ATLAS,
            (width, height),
            farthest,
        );
        self.atlas.frame = frame.map(|(camera, held)| {
            let drawing = render(&world, &View { camera, ..view }, Some(held));
            (camera, marked(drawing))
        });
        let said = (
            title(map, view.focus),
            describe(&map.graph, &map.facts, self.atlas.cursor),
        );
        // what to ask next, when the view or the map changed
        let asked = (changes, session.epoch().1);
        let same =
            |(of, place, _): &((u64, u64), Place, Wants)| *of == asked && *place == self.place;
        self.atlas.drawn = Some(drawn.clone());
        if !self.wants.as_ref().is_some_and(same) {
            let wants = self.wants(&drawn, model);
            self.wants = Some((asked, self.place, wants.clone()));
            session.want(session::Owner::Index, editor, wants);
        }
        session.read_public(editor, &unread);
        Some(said)
    }

    /// The Atlas under its header; until there is one, what is being done, if that takes a while.
    pub(super) fn paint_atlas(&self, theme: &Theme, area: Rect, surface: &mut Surface) {
        let Some(drawing) = self.atlas.painted() else {
            let speaks = self.atlas.speaks_at();
            if speaks.is_some_and(|at| animate::now() >= at) {
                let said = &self.atlas.said;
                let room = (area.width as usize).saturating_sub(said.chars().count());
                let at = (area.x + room as u16 / 2, area.y + area.height / 2);
                let inactive = theme.get("ui.text.inactive");
                surface.set_stringn(at.0, at.1, said, area.width as usize, inactive);
            }
            return;
        };
        let (width, height) = (area.width as usize, area.height as usize - 2);
        let cursor = drawing.placement.card(self.atlas.cursor);
        let cursor = cursor.map(|card| card.rect);
        let selection = theme.codex_cursor();
        let canvas = &drawing.canvas;
        for y in 0..canvas.height.min(height) {
            for x in 0..canvas.width.min(width) {
                let cell = canvas.get(x, y);
                let under_cursor = cursor.is_some_and(|rect| rect.contains(x as i32, y as i32));
                if cell.ch == ' ' && !under_cursor {
                    continue;
                }
                let mut style = self.style(theme, cell);
                if under_cursor {
                    style = style.patch(selection);
                }
                let at = (area.x + x as u16, area.y + 1 + y as u16);
                surface[at].set_char(cell.ch).set_style(style);
            }
        }
    }

    pub(super) fn style(&self, theme: &Theme, cell: Cell) -> Style {
        let tint =
            (self.atlas.tint && cell.group > 0).then(|| theme.codex_tint(cell.group as usize - 1));
        let text = theme.get("ui.text");
        let bold = Style::default().add_modifier(Modifier::BOLD);
        match cell.class {
            Class::Blank => theme.get("ui.background"),
            Class::Border => tint.unwrap_or_else(|| theme.get("ui.text.inactive")),
            Class::Title => tint.unwrap_or(text).patch(bold),
            Class::FocusBorder | Class::FocusTitle => theme.get("markup.heading").patch(bold),
            Class::Text => text,
            Class::Block => tint.unwrap_or(text),
            Class::Blip => tint.unwrap_or_else(|| theme.get("ui.text.inactive")),
            Class::Tree => theme.get("ui.virtual.indent-guide"),
            Class::Folio => theme.codex_folio(),
        }
    }

    /// The view of the current place.
    fn view(&self, drawn: &Drawn, model: &Model, width: usize, height: usize) -> View {
        let focus = Self::graph_id(drawn, model, self.place.focus);
        let mut view = View::fit(drawn.layout(), focus, width, height);
        if let Some(camera) = self.place.camera {
            view.camera = camera;
        }
        view.tree_lines = self.atlas.tree_lines;
        view
    }

    /// The node's card; a node that has none yet (it arrived after the map was made) stands for its
    /// nearest ancestor that has, until the next map places it.
    fn graph_id(drawn: &Drawn, model: &Model, id: NodeId) -> GraphId {
        let mut at = Some(Self::alive(model, id));
        while let Some(id) = at {
            let graph = drawn.map.to_graph.get(&id).copied();
            if let Some(graph) = graph.filter(|&graph| drawn.layout().contains(graph)) {
                return graph;
            }
            at = model.node(id).parent;
        }
        Graph::ROOT
    }

    /// What the view needs asked: the focus's file's symbols and its functions' calls (the ones
    /// drawn nearest the cursor first), the drawn files' symbols, every file's imports nearest
    /// the cursor first.
    fn wants(&self, drawn: &Drawn, model: &Model) -> Wants {
        let Some((view, drawing)) = self.atlas.current() else {
            return Wants::default();
        };
        let (map, layout) = (&drawn.map, drawn.layout());
        let cursor = self.atlas.cursor;
        let at = layout.point(cursor).or_else(|| layout.point(view.focus));
        let at = at.unwrap_or_default();
        // a node without a place yet (it arrived after the layout) comes last
        let distance = |id: GraphId| {
            layout
                .point(id)
                .map_or(f64::INFINITY, |point| point.distance(at))
        };
        let to_model = |id: GraphId| map.to_model.get(&id).copied();
        let is_file = |id: NodeId| matches!(model.node(id).kind, NodeKind::File { .. });
        let focus_file = model.file_of(self.place.focus).or_else(|| {
            let cursor = Self::alive(model, self.place.cursor);
            model.file_of(cursor).filter(|_| is_file(self.place.focus))
        });
        let mut drawn: Vec<(f64, GraphId)> = drawing
            .placement
            .cards
            .iter()
            .map(|card| (distance(card.id), card.id))
            .collect();
        drawn.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut wants = Wants::default();
        wants.symbols.extend(focus_file);
        for &(_, id) in &drawn {
            if let Some(file) = to_model(id).filter(|&id| is_file(id)) {
                if Some(file) != focus_file {
                    wants.symbols.push(file);
                }
            }
        }
        if let Some(file) = focus_file {
            let callable =
                |id: NodeId| matches!(model.node(id).kind, NodeKind::Member { callable: true });
            let ours = |id: NodeId| callable(id) && model.file_of(id) == Some(file);
            // the cursor's function first, even before the map (rebuilt at most every
            // `REBUILD`) draws the symbols that just arrived; then the drawn ones nearest the
            // cursor, then the rest of the file nearest the cursor's line
            let cursor = Self::alive(model, self.place.cursor);
            let mut functions: Vec<NodeId> =
                Some(cursor).filter(|&id| ours(id)).into_iter().collect();
            for id in drawn.iter().filter_map(|&(_, id)| to_model(id)) {
                if ours(id) && !functions.contains(&id) {
                    functions.push(id);
                }
            }
            let line = |id: NodeId| model.node(id).span.map(|span| span.start.0);
            let from = self
                .cursor_at
                .as_ref()
                .map(|(_, sought)| sought.line())
                .or_else(|| line(cursor))
                .unwrap_or(0);
            let mut rest: Vec<NodeId> = model
                .symbols(file)
                .into_iter()
                .filter(|&id| ours(id) && !functions.contains(&id))
                .collect();
            rest.sort_by_key(|&id| line(id).map_or(u32::MAX, |line| line.abs_diff(from)));
            functions.extend(rest);
            wants.calls = functions;
        }
        let mut files: Vec<(f64, NodeId)> = model
            .files()
            .filter(|&id| matches!(model.node(id).kind, NodeKind::File { code: true, .. }))
            .filter_map(|id| Some((distance(*map.to_graph.get(&id)?), id)))
            .collect();
        files.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        wants.imports = files.into_iter().map(|(_, id)| id).collect();
        wants
    }

    /// `h` `j` `k` `l`: to the nearest card that way; `H` `J` `K` `L`: to the next group.
    pub(super) fn step_on_atlas(&mut self, way: Direction, group: bool) {
        let (Some((view, drawing)), Some(drawn)) = (self.atlas.current(), &self.atlas.drawn) else {
            return;
        };
        // from the cursor's card, or the focus's when the cursor has none here
        let cursor = drawing.placement.card(self.atlas.cursor);
        let from = cursor.map_or(view.focus, |card| card.id);
        let to = match group {
            true => next_group(&drawn.map.graph, &drawing.placement, from, way),
            false => nearest(&drawing.placement, from, way),
        };
        if let Some(to) = to {
            self.move_cursor(to);
        }
    }

    /// Moves the cursor to `to`, scrolling the map when its card is at the canvas's edge.
    fn move_cursor(&mut self, to: GraphId) {
        self.cursor_at = None;
        let Some((view, drawing)) = self.atlas.current() else {
            return;
        };
        let (width, height) = (view.width as i32, view.height as i32);
        let mut camera = view.camera;
        if let Some(card) = drawing.placement.card(to) {
            let rect = card.rect;
            let margin = 1;
            let dx = if rect.x < margin {
                rect.x - margin
            } else if rect.right() > width - margin {
                (rect.right() - width + margin).min(rect.x - margin)
            } else {
                0
            };
            let dy = if rect.y < margin {
                rect.y - margin
            } else if rect.bottom() > height - margin {
                (rect.bottom() - height + margin).min(rect.y - margin)
            } else {
                0
            };
            if dx != 0 || dy != 0 {
                camera = camera.panned(dx, dy);
            }
        }
        let moved_camera = camera != view.camera;
        let drawn = self.atlas.drawn.as_ref();
        if let Some(cursor) = drawn.and_then(|drawn| drawn.map.to_model.get(&to).copied()) {
            self.place.cursor = cursor;
            if moved_camera {
                self.place.camera = Some(camera);
            }
        }
    }

    /// `Enter`: one level in on the cursor's node, or the editor on a function or the focused
    /// file.
    pub(super) fn enter(&mut self, editor: &Editor) -> KeyResult {
        let opened = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let cursor = Self::alive(model, self.place.cursor);
            let node = model.node(cursor);
            let path = model.root.join(model.path(cursor));
            let line = node.span.map(|span| span.start.0 as usize);
            Some(match &node.kind {
                NodeKind::Member { .. } => Err((path, line)),
                NodeKind::Type
                    if cursor == self.place.focus || live_children(model, cursor) == 0 =>
                {
                    Err((path, line))
                }
                NodeKind::File { .. } if cursor == self.place.focus => Err((path, None)),
                NodeKind::Dependency => Ok(None),
                _ => Ok(Some(cursor)),
            })
        })
        .flatten();
        match opened {
            Some(Err((path, line))) => KeyResult::Open(path, line),
            Some(Ok(Some(focus))) => {
                self.go(Place {
                    focus,
                    cursor: focus,
                    camera: None,
                    section: 0,
                });
                KeyResult::Consumed
            }
            _ => KeyResult::Consumed,
        }
    }

    /// `Esc`: one level out, or `Close` at the repository.
    pub(super) fn leave_level(&mut self, editor: &Editor) -> KeyResult {
        if self.place.focus == Model::ROOT {
            return KeyResult::Close;
        }
        let parent = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let focus = Self::alive(model, self.place.focus);
            Some((focus, model.node(focus).parent.unwrap_or(Model::ROOT)))
        })
        .flatten();
        match parent {
            Some((child, parent)) => {
                self.go(Place {
                    focus: parent,
                    cursor: child,
                    camera: None,
                    section: 0,
                });
                KeyResult::Consumed
            }
            None => KeyResult::Close,
        }
    }

    /// `+` `-`: the view scaled around the focus, between the closest zoom and the whole
    /// repository.
    pub(super) fn zoom(&mut self, closer: bool) {
        let (Some((view, _)), Some(drawn)) = (self.atlas.current(), &self.atlas.drawn) else {
            return;
        };
        let layout = drawn.layout();
        let farthest = Camera::fit(layout, Graph::ROOT, view.width, view.height).scale;
        let factor = if closer { 1.0 / STEP } else { STEP };
        let mut camera = view.camera.zoomed(factor, farthest);
        if let Some(center) = layout.point(view.focus) {
            camera.center = center;
        }
        self.place.camera = Some(camera);
    }
}

/// The path of `id`; the repository's name for itself.
fn title(map: &Map, id: GraphId) -> String {
    match map.graph.path(id) {
        path if path.is_empty() => map.graph.node(Graph::ROOT).name.clone(),
        path => path,
    }
}

/// The marks of what is on the Folio, in the ids of the map that is drawn, which can be older than
/// the session's.
fn marks_on(session: &mut Session, drawn: &Arc<Map>) -> Option<(u64, Vec<GraphId>)> {
    let (at, ids) = crate::codex::folio::marks(session)?;
    let map = session.map.as_ref()?;
    if Arc::ptr_eq(map, drawn) {
        return Some((at, ids));
    }
    let there = |id: &GraphId| drawn.to_graph.get(map.to_model.get(id)?).copied();
    Some((at, ids.iter().filter_map(there).collect()))
}
