//! The Codex screen: the repository as a book. Two views of one place:
//!
//! - **The Index** (the default, `index`): Miller columns of the focus's children, numbered by
//!   weight, with its parents on the left and the cursor's children on the right.
//! - **The Atlas** (`e`, the expanded view): the whole repository drawn from the focus,
//!   as below.
//!
//! In the Atlas:
//!
//! - **Focus and cursor**: the focus is the node whose system the view fits (its children
//!   around it); the cursor is the card the info line describes. `h` `j` `k` `l` move the cursor
//!   to the nearest card in a direction without moving the map (it scrolls only when the cursor
//!   reaches its edge); `H` `J` `K` `L` jump to the next group. `Enter` focuses the cursor's node
//!   (re-centred, re-weighed: one level in), or opens the editor on a function, or on the focused
//!   file; `Esc` focuses the parent (one level out) and leaves at the repository; `V` leaves from
//!   anywhere.
//! - **The view**: the Atlas, the whole repository drawn from the focus at the camera's
//!   scale, belonging only (tree lines and cards: no import or call lines, which belong to the
//!   Folio, a later view). It pans when the cursor reaches the edge.
//! - **Zoom**: `+` `-` scale the view around the focus (the world never moves: a zoom is a scale).
//! - **Colors**: by top folder (tints, `c` toggles them, on by default); `t` toggles the tree
//!   lines.
//! - **History**: every focus change is recorded; `ga` swaps with the last place (and with the
//!   window's history when there is none).
//! - Both are kept in model ids, which stay the same for the session (the graph's are made again
//!   as answers arrive).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use tui::buffer::Buffer as Surface;
use vortex_codex::model::{Load, Model, Nested, NodeId, NodeKind};
use vortex_codex_layout::{
    describe, nearest, next_group, zoom::STEP, Camera, Cell, Class, Direction, Drawing, Graph,
    Kind, NodeId as GraphId, View,
};
use vortex_view::{
    graphics::{Modifier, Rect, Style},
    input::KeyEvent,
    keyboard::{KeyCode, KeyModifiers},
    Editor,
};

use super::animate;
use super::opening::plain;
use super::session::{self, Lease, Map, Wants};
use crate::ui::keyhelp::KeyHelp;
use vortex_codex_layout::index::{Index, IndexView};
use vortex_codex_layout::sections::SectionKind;

mod available;
#[path = "screen/design/beside.rs"]
mod beside;
mod find;
mod index;
mod index_paint;
mod marks;
#[path = "screen/design/grown.rs"]
mod grown;
#[path = "screen/design/look.rs"]
mod look;
#[path = "screen/design/list.rs"]
mod list;
#[allow(dead_code)]
#[path = "screen/design/page.rs"]
mod page;
#[allow(dead_code)]
#[path = "screen/design/said.rs"]
mod said;

/// Where Codex opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The whole repository.
    Repo,
    /// A folder or a file: focused.
    Path(PathBuf),
    /// A file at a place in it (`V`): the file focused, the cursor on the symbol there.
    Place { file: PathBuf, at: (u32, u32) },
    /// A file's folder (`Space V`): the closest folder with more than one child, the cursor on
    /// the file.
    Folder(PathBuf),
    /// A file's Bibliography at its Dependencies (`:codex-browse`).
    Dependencies(PathBuf),
    /// A package outside the repository, as a node (`:codex-browse <package>`): its importers
    /// and the parts used. Until an answer points into it, `file`'s Dependencies.
    Package { name: String, file: Option<PathBuf> },
}

/// A focus, its cursor and its camera: a history entry.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    focus: NodeId,
    cursor: NodeId,
    /// The cursor's section among the focus's (the Index's middle column).
    section: usize,
    camera: Option<Camera>,
}

/// A Folio document of the middle column (an entry that isn't a node): the focus it was for, its
/// section and its index there.
type TextAt = (NodeId, usize, usize);

/// What a key did.
pub enum KeyResult {
    Ignored,
    Consumed,
    /// Leave Codex.
    Close,
    /// Leave Codex and open this file at this line.
    Open(PathBuf, Option<usize>),
}

/// How the symbol that the cursor waits for is told, once its file's symbols are known.
#[derive(Debug, Clone)]
enum Sought {
    /// By a line and a column in it.
    At((u32, u32)),
    /// By its path in the file ([`Model::symbol_path`]), and the line it was on.
    Path(String, u32),
}

impl Sought {
    fn line(&self) -> u32 {
        match self {
            Sought::At((line, _)) | Sought::Path(_, line) => *line,
        }
    }

    fn find(&self, model: &Model, file: NodeId) -> Option<NodeId> {
        match self {
            Sought::At(at) => model.symbol_at(file, *at),
            // several can have one path (an overload, a `cfg`): the nearest to where it was
            Sought::Path(path, line) => model
                .symbols(file)
                .into_iter()
                .filter(|&id| model.symbol_path(id).as_ref() == Some(path))
                .min_by_key(|&id| {
                    let start = model.node(id).span.map(|span| span.start.0);
                    start.map_or(u32::MAX, |start| start.abs_diff(*line))
                }),
        }
    }
}

pub struct Codex {
    root: PathBuf,
    /// `None` once history keeps the closed screen: it takes one again when shown.
    lease: Option<Lease>,
    /// Where to open, until the scan is done.
    target: Option<Target>,
    place: Place,
    /// A symbol of the focused file to put the cursor on, once the file's are known.
    cursor_at: Option<(NodeId, Sought)>,
    back: Vec<Place>,
    tree_lines: bool,
    /// Colors by top folder.
    tint: bool,
    /// The last drawing, for the keys: the map's version and the view it was made for.
    drawing: Option<(u64, View, Drawing)>,
    /// The Folio's version the last drawing marked its items for.
    drawn_marks: Option<u64>,
    /// The cursor's card in the last drawing's graph.
    cursor: GraphId,
    /// The canvas's size at the last draw.
    size: (usize, usize),
    /// What was last asked of the task, and for which state (the map's version, the plans
    /// done, the place).
    wants: Option<((u64, u64), Place, Wants)>,
    search: Rc<RefCell<Option<String>>>,
    opened: Instant,
    /// What was asked for and isn't there, to say after the frame.
    missing: Option<String>,
    /// The Atlas (`e`) in place of the Index.
    expanded: bool,
    /// The last Index: the map's version, the view it was made for, the columns.
    index: Option<(u64, IndexView, Index)>,
    /// The focus column's scroll (its first item shown), kept between draws.
    scroll: usize,
    /// The digits of an index number typed so far.
    digits: String,
    /// Where the cursor was before them: `Esc` goes back there.
    before_digits: Option<(Place, Option<TextAt>)>,
    /// The middle column's order, once it holds.
    settle: index::Settle,
    /// The minimap beside the columns, when there is room (`m`).
    minimap: bool,
    /// The last minimap drawn.
    minimap_cache: Option<index::MinimapCache>,
    /// The section of the focus the cursor goes to once it has an item (`:codex-browse`).
    want_section: Option<vortex_codex_layout::sections::SectionKind>,
    /// A package asked for and not known yet, and the place shown meanwhile: the package's
    /// node once an answer points into it, if the place is still that one.
    package: Option<(String, Place)>,
    /// The cursor on a Folio document.
    text: Option<TextAt>,
    /// The first diagram of the document under the cursor, drawn in the minimap's room: for
    /// the documents read, the document and the room's size.
    folio_map: Option<(index::FolioMapKey, vortex_codex_layout::folio::Page)>,
    /// The changes that aren't committed, marked in the Index.
    marks: marks::Marks,
    /// The minimap's camera gliding to the cursor's item, and the frame of the moment (none
    /// at rest: the minimap drawn is the cache's).
    minimap_motion: animate::Motion,
    minimap_frame: Option<(Camera, vortex_codex_layout::minimap::Minimap)>,
    /// The cross-fade between structure and relations: from the picture shown before.
    minimap_fade: Option<animate::Fade<vortex_codex_layout::minimap::Minimap>>,
    /// The Atlas's camera gliding to where the keys put it, and the frame of the moment (none
    /// at rest: the drawing drawn is the keys' one).
    atlas_motion: animate::Motion,
    atlas_frame: Option<(Camera, Drawing)>,
    /// The weights the Atlas's frames are drawn with: for the map's version and the focus.
    atlas_weights: Option<(u64, GraphId, vortex_codex_layout::Weights)>,
    /// The next frame asked for while something moves.
    wake: animate::Wake,
    /// The person just came to the place: what failed about it is asked again.
    arrived: bool,
    /// ROUGH: the code beside the list.
    beside: beside::Beside,
    said: said::Said,
    /// ROUGH: the page of a function or a field.
    grown: grown::Grown,
    list: list::List,
    inks: page::Inks,
}

impl Codex {
    pub fn new(root: PathBuf, lease: Lease, target: Target) -> Self {
        Self {
            root,
            lease: Some(lease),
            target: Some(target),
            place: Place {
                focus: Model::ROOT,
                cursor: Model::ROOT,
                camera: None,
                section: 0,
            },
            cursor_at: None,
            back: Vec::new(),
            tree_lines: true,
            tint: true,
            drawing: None,
            drawn_marks: None,
            cursor: Graph::ROOT,
            size: (80, 24),
            wants: None,
            search: Rc::new(RefCell::new(None)),
            opened: animate::now(),
            missing: None,
            expanded: false,
            index: None,
            scroll: 0,
            digits: String::new(),
            before_digits: None,
            settle: index::Settle::default(),
            minimap: true,
            minimap_cache: None,
            want_section: None,
            package: None,
            text: None,
            folio_map: None,
            marks: marks::Marks::default(),
            minimap_motion: animate::Motion::default(),
            minimap_frame: None,
            minimap_fade: None,
            atlas_motion: animate::Motion::default(),
            atlas_frame: None,
            atlas_weights: None,
            wake: animate::Wake::default(),
            arrived: true,
            beside: Default::default(),
            said: Default::default(),
            grown: Default::default(),
            list: Default::default(),
            inks: Default::default(),
        }
    }

    /// Drops what only an open screen needs (its lease: the gathering stops with the last one),
    /// for history to keep it.
    pub fn lighten(&mut self) {
        self.lease = None;
        self.drawing = None;
        self.index = None;
        self.minimap_cache = None;
        self.folio_map = None;
        self.wants = None;
        self.stop_animations();
    }

    /// Every animation ends where it was going: the next frame is at rest, and none is asked
    /// for.
    fn stop_animations(&mut self) {
        self.minimap_motion.reset();
        self.minimap_frame = None;
        self.minimap_fade = None;
        self.atlas_motion.reset();
        self.atlas_frame = None;
        self.atlas_weights = None;
        self.wake.cancel();
    }

    /// Whether something moves (a frame is due soon), for tests.
    pub fn animating(&self) -> bool {
        self.minimap_frame.is_some() || self.minimap_fade.is_some() || self.atlas_frame.is_some()
    }

    /// The frame asked for, if any, for tests: none while nothing moves.
    pub fn frame_wake(&self) -> Option<Instant> {
        self.wake.at()
    }

    /// The camera the Atlas was last drawn at (the glide's, or the one at rest), for tests.
    pub fn atlas_camera(&self) -> Option<Camera> {
        match &self.atlas_frame {
            Some((camera, _)) => Some(*camera),
            None => self.drawing.as_ref().map(|(_, view, _)| view.camera),
        }
    }

    /// The Atlas's camera at rest, the one the keys work on, for tests.
    pub fn atlas_rest(&self) -> Option<Camera> {
        self.drawing.as_ref().map(|(_, view, _)| view.camera)
    }

    /// The Atlas's drawing as last painted (a frame while it glides), for tests.
    pub fn atlas_painted(&self) -> Option<&Drawing> {
        match &self.atlas_frame {
            Some((_, drawing)) => Some(drawing),
            None => self.drawing(),
        }
    }

    /// The camera the minimap's structure was last drawn at (the glide's, or the one at rest),
    /// for tests; `None` in relations.
    pub fn minimap_camera(&self) -> Option<Camera> {
        match &self.minimap_frame {
            Some((camera, _)) => Some(*camera),
            None => self
                .minimap_cache
                .as_ref()
                .filter(|cache| cache.map.mode == vortex_codex_layout::minimap::Mode::Structure)
                .and_then(|_| self.minimap_motion.camera(animate::now(), animate::MINIMAP)),
        }
    }

    /// The cross-fade under way: the picture fading out and how far along it is, for tests.
    pub fn minimap_fading(&self) -> Option<(&vortex_codex_layout::minimap::Minimap, f64)> {
        self.minimap_fade
            .as_ref()
            .map(|fade| (&fade.from, fade.progress(animate::now())))
    }

    /// The focus and the cursor, as paths in the repository (for tests and the statusline).
    pub fn focus_and_cursor(&self, editor: &Editor) -> Option<(String, String)> {
        session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let name = |id: NodeId| match model.symbol_path(id) {
                Some(symbol) => format!("{} > {symbol}", model.path(id).display()),
                None => model.path(id).display().to_string(),
            };
            Some((name(self.place.focus), name(self.place.cursor)))
        })
        .flatten()
    }

    /// The scale of the view, for tests.
    pub fn scale(&self) -> Option<f64> {
        self.drawing.as_ref().map(|(_, view, _)| view.camera.scale)
    }

    /// Tree lines, tints (colors by top folder).
    pub fn toggles(&self) -> (bool, bool) {
        (self.tree_lines, self.tint)
    }

    /// Whether the Atlas (`e`) shows in place of the Index.
    pub fn expanded(&self) -> bool {
        self.expanded
    }

    /// The last drawing, for tests: its cells and cards.
    pub fn drawing(&self) -> Option<&Drawing> {
        self.drawing.as_ref().map(|(_, _, drawing)| drawing)
    }

    /// The style of a cell as drawn, for tests.
    pub fn cell_style(&self, theme: &vortex_view::Theme, cell: Cell) -> Style {
        self.style(theme, cell)
    }

    /// Takes the lease again if history had lightened it.
    fn ensure_lease(&mut self, editor: &Editor) {
        if self.lease.is_none() {
            self.lease = Some(session::acquire(editor, &self.root));
        }
    }

    /// The opening target, once the model knows the repository.
    fn resolve_target(&mut self, model: &Model, map: &Map) {
        let Some(target) = self.target.take() else {
            return;
        };
        let place = |focus: NodeId, cursor: NodeId| Place {
            focus,
            cursor,
            camera: None,
            section: 0,
        };
        self.place = match target {
            Target::Repo => place(Model::ROOT, Model::ROOT),
            Target::Path(path) => match model.find(&path) {
                Some(id) => place(id, id),
                None => {
                    let path = path.strip_prefix(&model.root).unwrap_or(&path).display();
                    self.missing = Some(format!("Codex leaves out {path}: hidden or ignored"));
                    place(Model::ROOT, Model::ROOT)
                }
            },
            Target::Place { file, at } => match model.file(&file) {
                Some(id) => {
                    self.cursor_at = Some((id, Sought::At(at)));
                    // on a function: into it, at that line
                    self.list.deep = Some((id, at.0 as usize, Some(at.0 as usize)));
                    self.list.column = at.1 as usize;
                    place(id, id)
                }
                None => place(Model::ROOT, Model::ROOT),
            },
            Target::Dependencies(file) => match model.file(&file) {
                Some(id) => {
                    self.want_section = Some(SectionKind::Dependencies);
                    place(id, id)
                }
                None => place(Model::ROOT, Model::ROOT),
            },
            // (a package the map has no card for yet is waited for: it is not a place to show)
            Target::Package { name, file } => match model
                .package(&name)
                .filter(|id| map.to_graph.contains_key(id))
            {
                Some(id) => {
                    // what it offers, once it is there
                    self.want_section = Some(SectionKind::Available);
                    place(id, id)
                }
                None => {
                    let at = match file.as_deref().and_then(|file| model.file(file)) {
                        Some(id) => {
                            self.want_section = Some(SectionKind::Dependencies);
                            place(id, id)
                        }
                        None => place(Model::ROOT, Model::ROOT),
                    };
                    self.package = Some((name, at));
                    at
                }
            },
            Target::Folder(file) => match model.find(&file) {
                Some(id) => {
                    let mut folder = model.node(id).parent.unwrap_or(Model::ROOT);
                    // a folder that only wraps one thing is not a level worth showing
                    while folder != Model::ROOT && live_children(model, folder) < 2 {
                        folder = model.node(folder).parent.unwrap_or(Model::ROOT);
                    }
                    place(folder, id)
                }
                None => place(Model::ROOT, Model::ROOT),
            },
        };
    }

    /// A node that is gone (its file changed) stands for its nearest ancestor still there.
    fn alive(model: &Model, mut id: NodeId) -> NodeId {
        while model.node(id).gone {
            id = model.node(id).parent.unwrap_or(Model::ROOT);
        }
        id
    }

    /// The symbols of a file are new nodes when it changed, or when its server answered after
    /// tree-sitter did: the cursor on one that is gone goes to the one that stands for it.
    fn keep_symbol(&mut self, model: &Model) {
        if self.cursor_at.is_some() {
            return;
        }
        // inside a symbol that is gone, the cursor's item was one of its sections': the symbol
        // itself comes first
        self.cursor_at = [self.place.focus, self.place.cursor]
            .into_iter()
            .filter(|&id| model.node(id).gone)
            .find_map(|id| {
                let line = model.node(id).span.map_or(0, |span| span.start.0);
                let path = model.symbol_path(id)?;
                Some((model.file_of(id)?, Sought::Path(path, line)))
            });
    }

    /// The node's card in the map; a node not in the map yet (it arrived after the map was
    /// made) stands for its nearest ancestor that is, until the next map places it.
    ///
    /// [`Self::index_id`] says the same for the Index, which also lists what has no place on the
    /// map: what packages offer.
    fn graph_id(map: &Map, model: &Model, id: NodeId) -> GraphId {
        let mut at = Some(Self::alive(model, id));
        while let Some(id) = at {
            if let Some(&graph) = map.to_graph.get(&id) {
                if map.layout.contains(graph) {
                    return graph;
                }
            }
            at = model.node(id).parent;
        }
        Graph::ROOT
    }

    /// The node in the graph; for one that isn't in it yet, its nearest ancestor that is.
    fn index_id(map: &Map, model: &Model, id: NodeId) -> GraphId {
        let mut at = Some(Self::alive(model, id));
        while let Some(id) = at {
            if let Some(&graph) = map.to_graph.get(&id) {
                return graph;
            }
            at = model.node(id).parent;
        }
        Graph::ROOT
    }

    pub fn render(&mut self, editor: &mut Editor, area: Rect, surface: &mut Surface) {
        self.ensure_lease(editor);
        session::start_servers(editor);
        let theme = editor.theme.clone();
        let inactive = theme.get("ui.text.inactive");
        if area.height < 4 || area.width < 20 {
            return;
        }
        let (width, height) = (area.width as usize, area.height as usize - 2);
        self.size = (width, height);
        let mut not_found = None;
        let ready = session::with(editor, |session| {
            session.sync(editor);
            session.poll();
            let header_progress = progress(session);
            let (Some(model), Some(map)) = (session.model.as_mut(), session.map.as_ref()) else {
                return None;
            };
            self.resolve_target(model, map);
            self.keep_symbol(model);
            self.place.focus = Self::alive(model, self.place.focus);
            self.place.cursor = Self::alive(model, self.place.cursor);
            // (a package still waited for isn't given up because a node was told again)
            if let Some((_, at)) = &mut self.package {
                at.focus = Self::alive(model, at.focus);
                at.cursor = Self::alive(model, at.cursor);
            }
            // a repository inside this one (a submodule) is scanned when focused
            let focus = self.place.focus;
            if model.node(focus).nested == Nested::Unscanned {
                session.expand(focus, editor);
            }
            let maps_behind = session.maps_behind();
            let (model, map) = (session.model.as_ref()?, session.map.as_ref()?);
            if let Some((file, sought)) = &self.cursor_at.clone() {
                let file = *file;
                if model.file(&model.root.join(model.path(file))) != Some(file) {
                    self.cursor_at = None;
                } else if matches!(
                    model.state(file).map(|state| &state.symbols),
                    Some(Load::Ready { .. } | Load::Failed(_))
                ) {
                    // the map drawn may be older than the answer: without the symbol, the Index
                    // would put the cursor on another section's item
                    let symbol = sought.find(model, file);
                    let drawn = symbol.is_some_and(|symbol| map.to_graph.contains_key(&symbol));
                    if drawn || symbol.is_none() || maps_behind == 0 {
                        self.cursor_at = None;
                    }
                    let kept = matches!(sought, Sought::Path(..))
                        && matches!(model.node(self.place.focus).kind, NodeKind::Member { .. } | NodeKind::Type);
                    if let Some(symbol) = symbol.filter(|_| drawn) {
                        self.place.cursor = symbol;
                        if !kept {
                            self.place.section = 0;
                        }
                    }
                }
            }
            let search = match super::waiting::before_search(editor) {
                true => None,
                false => self.search.borrow_mut().take(),
            };
            if let Some(query) = search {
                not_found = self.search_for(session, &query).err();
            }
            if std::mem::take(&mut self.arrived) {
                session.forget_failures_of(&[self.place.focus, self.place.cursor]);
            }
            if !self.expanded {
                let info = self.update_index(session, editor, width, height)?;
                let wanted = self.wanted(session.model.as_ref()?);
                self.grown.read(session, editor, wanted);
                if self.grown.missed {
                    self.list.deep = None;
                }
                let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
                let mut header = map.graph.path(Self::index_id(map, model, self.place.focus));
                if header.is_empty() {
                    header = map.graph.node(Graph::ROOT).name.clone();
                }
                return Some((header, header_progress, info));
            }
            let version = session.version;
            let asked = session.epoch();
            let marks = super::folio::marks(session);
            let map = session.map.as_ref()?;
            let model = session.model.as_ref()?;
            let view = self.view(map, model, width, height);
            self.cursor = Self::graph_id(map, model, self.place.cursor);
            let marked = marks.as_ref().map(|(at, _)| *at);
            if self.drawn_marks != marked
                || self
                    .drawing
                    .as_ref()
                    .is_none_or(|(v, old, _)| *v != version || *old != view)
            {
                let mut drawing =
                    vortex_codex_layout::render(&map.graph, &map.layout, &map.facts, &view);
                if let Some((_, ids)) = &marks {
                    vortex_codex_layout::render::mark_folio(&mut drawing, ids);
                }
                self.drawing = Some((version, view, drawing));
                self.drawn_marks = marked;
            }
            // the frame of the moment while the camera glides to the view at rest
            let on = editor.config().codex.animations.atlas.is_on();
            let farthest = Camera::fit(&map.layout, Graph::ROOT, width, height).scale;
            let frame = self.atlas_motion.frame(
                view.camera,
                on,
                animate::now(),
                animate::ATLAS,
                (width, height),
                farthest,
            );
            self.atlas_frame = match frame {
                Some((camera, held)) => {
                    if self
                        .atlas_weights
                        .as_ref()
                        .is_none_or(|(v, focus, _)| *v != version || *focus != view.focus)
                    {
                        let weights = vortex_codex_layout::render::weights(
                            &map.graph, &map.facts, view.focus,
                        );
                        self.atlas_weights = Some((version, view.focus, weights));
                    }
                    let weights = &self.atlas_weights.as_ref().expect("just made").2;
                    let mut drawing = vortex_codex_layout::render::render_held(
                        &map.graph,
                        &map.layout,
                        &map.facts,
                        weights,
                        &View { camera, ..view },
                        Some(held),
                    );
                    if let Some((_, ids)) = &marks {
                        vortex_codex_layout::render::mark_folio(&mut drawing, ids);
                    }
                    Some((camera, drawing))
                }
                None => {
                    self.atlas_weights = None;
                    None
                }
            };
            let info = describe(&map.graph, &map.facts, self.cursor);
            let mut header = map.graph.path(view.focus);
            if header.is_empty() {
                header = map.graph.node(Graph::ROOT).name.clone();
            }
            // what to ask next, when the view or the map changed
            if self
                .wants
                .as_ref()
                .is_none_or(|(v, place, _)| *v != asked || *place != self.place)
            {
                let wants = self.wants(map, model);
                self.wants = Some((asked, self.place, wants.clone()));
                session.want(session::Owner::Index, editor, wants);
            }
            Some((header, header_progress, info))
        })
        .flatten();
        if let Some(message) = not_found {
            editor.set_error(message);
        }
        // one more frame soon while something moves, none otherwise
        if self.animating() {
            self.wake.next_frame();
        } else {
            self.wake.cancel();
        }
        if let Some(message) = self.missing.take() {
            editor.set_error(message);
        }
        let Some((header, header_progress, info)) = ready else {
            self.render_loading(editor, area, surface);
            return;
        };
        // (a package that no import has led to yet: it opens when one does)
        let line = match &self.package {
            Some((name, _)) => format!("{header}  looking for {name}: {header_progress}"),
            None => format!("{header}  {header_progress}"),
        };
        surface.set_stringn(area.x, area.y, &line, area.width as usize, inactive);
        let info_line = |surface: &mut Surface| {
            surface.set_stringn(
                area.x,
                area.y + area.height - 1,
                &info,
                area.width as usize,
                theme.get("ui.text"),
            );
        };
        if self.list.finding {
            self.grown.page = None;
        } else if !self.expanded && self.grown.is_on() {
            let x = self.index().and_then(|index| index.middle()).map_or(0, |column| column.x);
            self.update_grown(editor, width, height, x);
        }
        if !self.expanded {
            if self.grown.page.is_some() {
                let crumbs = Rect { width: self.grown.left as u16, ..area };
                self.paint_index(&theme, crumbs, height, surface);
                if let Some(page) = &self.grown.page {
                    page.paint(&theme, area, height, surface);
                }
                info_line(surface);
                return;
            }
            if let Some(page) = &self.list.page {
                page.paint(&theme, area, height, surface);
            }
            if let Some(page) = &self.beside.page {
                page.paint(&theme, area, height, surface);
            }
            info_line(surface);
            return;
        }
        let Some(drawing) = self.atlas_painted() else {
            return;
        };
        let cursor_rect = drawing.placement.card(self.cursor).map(|card| card.rect);
        let selection = theme.codex_cursor();
        let canvas = &drawing.canvas;
        for y in 0..canvas.height.min(height) {
            for x in 0..canvas.width.min(width) {
                let cell = canvas.get(x, y);
                let under_cursor =
                    cursor_rect.is_some_and(|rect| rect.contains(x as i32, y as i32));
                if cell.ch == ' ' && !under_cursor {
                    continue;
                }
                let mut style = self.style(&theme, cell);
                if under_cursor {
                    style = style.patch(Style {
                        bg: selection.bg,
                        ..Default::default()
                    });
                }
                let at = (area.x + x as u16, area.y + 1 + y as u16);
                surface[at].set_char(cell.ch).set_style(style);
            }
        }
        info_line(surface);
    }

    /// What is read so far, while there is nothing to draw of it; nothing at first.
    fn render_loading(&mut self, editor: &Editor, area: Rect, surface: &mut Surface) {
        let theme = &editor.theme;
        session::with(editor, |session| {
            if let Some(error) = &session.failed {
                let error = format!("couldn't read {}: {error}", self.root.display());
                plain::failed(&error, theme, area, surface);
                return;
            }
            let from = self.opened + plain::PATIENCE;
            if animate::now() < from {
                self.wake.frame_at(from);
                return;
            }
            plain::draw(&session.loading(editor), theme, area, surface);
        });
    }

    /// Whether there is an Index (or an Atlas) on the screen: the keys act on it.
    pub fn shown(&self) -> bool {
        match self.expanded {
            true => self.drawing.is_some(),
            false => self.index.is_some(),
        }
    }

    fn style(&self, theme: &vortex_view::Theme, cell: Cell) -> Style {
        let tint = (self.tint && cell.group > 0).then(|| theme.codex_tint(cell.group as usize - 1));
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
    fn view(&self, map: &Map, model: &Model, width: usize, height: usize) -> View {
        let focus = Self::graph_id(map, model, self.place.focus);
        let mut view = View::expanded(&map.layout, focus, width, height);
        if let Some(camera) = self.place.camera {
            view.camera = camera;
        }
        view.tree_lines = self.tree_lines;
        view
    }

    /// What the view needs asked: the focus's file's symbols and its functions' calls (the ones
    /// drawn nearest the cursor first), the drawn files' symbols, every file's imports nearest
    /// the cursor first.
    fn wants(&self, map: &Map, model: &Model) -> Wants {
        let Some((_, view, drawing)) = &self.drawing else {
            return Wants::default();
        };
        let cursor = self.cursor;
        let at = map
            .layout
            .point(cursor)
            .or_else(|| map.layout.point(view.focus))
            .unwrap_or_default();
        // a node without a place yet (it arrived after the layout) comes last
        let distance = |id: GraphId| {
            map.layout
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

    /// Moves to a new place, recording the one it leaves.
    fn go(&mut self, place: Place) {
        self.text = None;
        self.cursor_at = None;
        if place != self.place {
            self.back.push(self.place);
            self.place = place;
            self.arrived = true;
        }
    }

    /// The Index at `node` (a card of the Folio), the cursor on it; recorded for `ga`.
    pub fn go_to(&mut self, editor: &Editor, node: NodeId) {
        let parent = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            Some(model.node(node).parent.unwrap_or(Model::ROOT))
        })
        .flatten()
        .unwrap_or(Model::ROOT);
        self.expanded = false;
        self.go(Place {
            focus: parent,
            cursor: node,
            section: 0,
            camera: None,
        });
    }

    /// What the Folio's commands send from Codex: the cursor's node, and the focus when the
    /// cursor is on an entry of its Bibliography (the other end of the relation).
    pub fn folio_target(&self) -> (NodeId, Option<NodeId>) {
        let relation = !self.expanded
            && self.place.cursor != self.place.focus
            && self
                .index_section_kind()
                .is_some_and(|kind| kind.is_relation());
        (self.place.cursor, relation.then_some(self.place.focus))
    }

    /// The Folio's keys: `f` sends the cursor's item, `b` both ends of the cursor's relation
    /// (an entry of the focus's Bibliography and the focus), `U` `C` `O` `I` a symbol with
    /// its users, callers, callees or implementations, `F` shows the Folio.
    fn folio_key(&mut self, c: char, cx: &mut crate::commands::Context) -> KeyResult {
        use super::folio;
        let cursor = session::with(cx.editor, |session| {
            let model = session.model.as_ref()?;
            Some(Self::alive(model, self.place.cursor))
        })
        .flatten();
        let Some(cursor) = cursor else {
            return KeyResult::Consumed;
        };
        let sent = match c {
            'f' => folio::send(cx.editor, cursor),
            'b' => match self.folio_target().1 {
                Some(focus) => folio::send_both(cx.editor, focus, cursor),
                None => Err(anyhow::anyhow!(
                    "Not a relation: the cursor is on an item, not on an entry of the Bibliography"
                )),
            },
            'F' => {
                folio::show(cx.editor, false);
                Ok(())
            }
            c => match folio::story_of_key(c) {
                Some(story) => folio::send_story(cx.editor, cursor, story),
                None => Ok(()),
            },
        };
        if let Err(error) = sent {
            cx.editor.set_error(error.to_string());
        }
        KeyResult::Consumed
    }

    /// `ga`: swaps with the last place. Returns whether there was one.
    pub fn step_back(&mut self) -> bool {
        let Some(last) = self.back.pop() else {
            return false;
        };
        self.back.push(self.place);
        self.place = last;
        self.arrived = true;
        true
    }

    /// Goes to what `query` names best ([`find`]), the cursor on it. Says why when there is none.
    fn search_for(&mut self, session: &session::Session, query: &str) -> Result<(), String> {
        let Some(map) = &session.map else {
            return Ok(());
        };
        let Some(found) = find::candidates(session, query).into_iter().next() else {
            return Err(find::nothing(session, query));
        };
        let mut sought = None;
        let (focus, cursor) = match found.found {
            find::Found::Node(id) => {
                let Some(&cursor) = map.to_model.get(&id) else {
                    return Ok(());
                };
                let package = map.graph.node(id).kind == Kind::Dependency;
                if package && !self.expanded {
                    // into it, as `Enter` on a dependency: the Index has no level that lists it
                    self.want_section = Some(SectionKind::Available);
                    self.go(Place {
                        focus: cursor,
                        cursor,
                        camera: None,
                        section: 0,
                    });
                    return Ok(());
                }
                // the map's: an `impl` block's methods are under their type there
                let parent = map.graph.node(id).parent.unwrap_or(Graph::ROOT);
                let focus = map.to_model.get(&parent).copied();
                (focus.unwrap_or(Model::ROOT), cursor)
            }
            // its file's symbols are asked for now
            find::Found::Name { file, at } => {
                sought = Some((file, Sought::At(at)));
                (file, file)
            }
        };
        self.go(Place {
            focus,
            cursor,
            camera: None,
            section: 0,
        });
        self.cursor_at = sought;
        Ok(())
    }

    /// The node under the cursor and the drawing it is in, in the graph.
    fn current(&self) -> Option<(&View, &Drawing)> {
        self.drawing
            .as_ref()
            .map(|(_, view, drawing)| (view, drawing))
    }

    /// Moves the cursor to `to`, scrolling the map when its card is at the canvas's edge.
    fn move_cursor(&mut self, editor: &Editor, to: GraphId) {
        self.cursor_at = None;
        let Some((view, drawing)) = self.current() else {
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
        let cursor = session::with(editor, |session| {
            session.map.as_ref()?.to_model.get(&to).copied()
        })
        .flatten();
        if let Some(cursor) = cursor {
            self.place.cursor = cursor;
            if moved_camera {
                self.place.camera = Some(camera);
            }
        }
    }

    /// `Enter`: one level in on the cursor's node, or the editor on a function or the focused
    /// file.
    fn enter(&mut self, editor: &Editor) -> KeyResult {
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
    fn leave_level(&mut self, editor: &Editor) -> KeyResult {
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
    fn zoom(&mut self, editor: &Editor, closer: bool) {
        let Some((view, _)) = self.current() else {
            return;
        };
        let farthest = session::with(editor, |session| {
            let map = session.map.as_ref()?;
            Some(Camera::fit(&map.layout, Graph::ROOT, view.width, view.height).scale)
        })
        .flatten()
        .unwrap_or(f64::MAX);
        let factor = if closer { 1.0 / STEP } else { STEP };
        let center = session::with(editor, |session| {
            let map = session.map.as_ref()?;
            map.layout.point(view.focus)
        })
        .flatten();
        let mut camera = view.camera.zoomed(factor, farthest);
        if let Some(center) = center {
            camera.center = center;
        }
        self.place.camera = Some(camera);
    }

    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut crate::commands::Context) -> KeyResult {
        let shift_only = key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT;
        if !shift_only {
            return KeyResult::Ignored;
        }
        if !self.expanded {
            if let Some(result) = self.find_key(key, cx.editor) {
                return result;
            }
            if let Some(result) = self.grown_key(key) {
                return result;
            }
            if let Some(result) = self.index_key(key, cx) {
                return result;
            }
        }
        match key.code {
            KeyCode::Char('V') => return KeyResult::Close,
            KeyCode::Char('e') => {
                // the Atlas opens from the minimap's view, when one is shown and it may glide
                let shown = self.minimap_camera().filter(|_| {
                    !self.expanded
                        && self.folio_map.is_none()
                        && self.index().is_some_and(|index| index.minimap.is_some())
                });
                self.stop_animations();
                if let Some(camera) = shown {
                    self.atlas_motion.start_from(camera);
                }
                self.expanded = !self.expanded;
                // the views ask different things (the Atlas, calls): plan again
                self.wants = None;
                return KeyResult::Consumed;
            }
            // (`/` searches everywhere else)
            KeyCode::Char('s' | '/') if !self.expanded => {
                self.start_find();
                return KeyResult::Consumed;
            }
            KeyCode::Char('s' | '/') => {
                self.search_prompt(cx);
                return KeyResult::Consumed;
            }
            KeyCode::Char('a') => {
                self.open_archive(cx.editor);
                return KeyResult::Consumed;
            }
            KeyCode::Char('?') => {
                cx.callback.push(help(self.expanded).push());
                return KeyResult::Consumed;
            }
            KeyCode::Char(c @ ('f' | 'b' | 'F' | 'U' | 'C' | 'O' | 'I')) => {
                return self.folio_key(c, cx);
            }
            _ if !self.expanded => return KeyResult::Ignored,
            _ => {}
        }
        let direction = |c: char| match c.to_ascii_lowercase() {
            'h' => Some(Direction::Left),
            'j' => Some(Direction::Down),
            'k' => Some(Direction::Up),
            'l' => Some(Direction::Right),
            _ => None,
        };
        match key.code {
            KeyCode::Esc => return self.leave_level(cx.editor),
            KeyCode::Enter => return self.enter(cx.editor),
            KeyCode::Char(c @ ('h' | 'j' | 'k' | 'l' | 'H' | 'J' | 'K' | 'L')) => {
                let Some((view, drawing)) = self.current() else {
                    return KeyResult::Consumed;
                };
                // from the cursor's card, or the focus's when the cursor has none here
                let from = Some(self.cursor)
                    .filter(|&cursor| drawing.placement.card(cursor).is_some())
                    .unwrap_or(view.focus);
                let dir = direction(c).expect("a direction key");
                let to = if c.is_ascii_uppercase() {
                    session::with(cx.editor, |session| {
                        let map = session.map.as_ref()?;
                        next_group(&map.graph, &drawing.placement, from, dir)
                    })
                    .flatten()
                } else {
                    nearest(&drawing.placement, from, dir)
                };
                if let Some(to) = to {
                    self.move_cursor(cx.editor, to);
                }
            }
            KeyCode::Char('+' | '=') => self.zoom(cx.editor, true),
            KeyCode::Char('-') => self.zoom(cx.editor, false),
            KeyCode::Char('t') => self.tree_lines = !self.tree_lines,
            KeyCode::Char('c') => self.tint = !self.tint,
            _ => return KeyResult::Ignored,
        }
        KeyResult::Consumed
    }

    /// The file or the folder under the cursor, on disk; the file of a symbol. None on what the
    /// repository doesn't hold.
    pub fn path(&self, editor: &Editor) -> Option<PathBuf> {
        if self.text.is_some() {
            // a Folio document, listed beside the folders and files
            return session::with(editor, |session| {
                let docs = session.folio_docs.clone()?;
                let at = self.document(&docs, session.map.as_ref()?)?;
                Some(docs.entries[at].path.clone())
            })?;
        }
        session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let path = model.path(Self::alive(model, self.place.cursor));
            let path = model.root.join(path);
            path.exists().then_some(path)
        })?
    }

    /// `a`: the Archive, its map at the file or the folder of the cursor.
    fn open_archive(&self, editor: &mut Editor) {
        let place = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            Some(model.path(Self::alive(model, self.place.cursor)))
        });
        let place = place.flatten().unwrap_or_default();
        crate::archive::open_at(editor, self.root.clone(), place);
    }

    /// `s`: a prompt for a node's name, completed from the map's names. When none has what is
    /// typed, it says so, or how much is read.
    fn search_prompt(&mut self, cx: &mut crate::commands::Context) {
        let shared = self.search.clone();
        let nothing = std::rc::Rc::new(std::cell::RefCell::new(None));
        let said = nothing.clone();
        let mut prompt = crate::ui::Prompt::new(
            "codex:".into(),
            None,
            move |editor, input: &str| {
                *nothing.borrow_mut() = None;
                if input.trim().is_empty() {
                    return Vec::new();
                }
                let names = session::with(editor, |session| {
                    let names = find::completions(session, input, 20);
                    if names.is_empty() {
                        *nothing.borrow_mut() = Some(find::nothing(session, input));
                    }
                    names
                });
                names
                    .unwrap_or_default()
                    .into_iter()
                    .map(|name| (0.., name.into()))
                    .collect()
            },
            move |_cx, input: &str, event| {
                if event == crate::ui::PromptEvent::Validate && !input.is_empty() {
                    *shared.borrow_mut() = Some(input.to_string());
                }
            },
        );
        prompt.doc_fn = Box::new(move |_| said.borrow().clone().map(Into::into));
        cx.callback.push(Box::new(move |compositor, _| {
            compositor.push(Box::new(prompt))
        }));
    }

    /// The right of the statusline: the index number being typed (its missing digits as `_`),
    /// else the focus's level.
    pub fn status(&self, editor: &Editor) -> String {
        if !self.digits.is_empty() {
            let width = self
                .index()
                .and_then(|index| index.middle())
                .map_or(self.digits.len(), |column| {
                    column.digits(self.place.section)
                });
            let missing = width.saturating_sub(self.digits.len());
            return format!("#{}{}", self.digits, "_".repeat(missing));
        }
        let view = if self.expanded { "atlas" } else { "index" };
        session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let node = model.node(Self::alive(model, self.place.focus));
            let kind = match node.kind {
                NodeKind::Repo => "repository",
                NodeKind::Folder => "folder",
                NodeKind::File { .. } => "file",
                NodeKind::Type => "type",
                NodeKind::Member { callable: true } => "function",
                // (a struct without methods is no container)
                NodeKind::Member { callable: false } => match node.what.label() {
                    "" => "symbol",
                    what => what,
                },
                NodeKind::Dependency => "dependency",
            };
            Some(match self.place.camera {
                Some(_) if self.expanded => format!("{view}, {kind}, zoomed"),
                _ => format!("{view}, {kind}"),
            })
        })
        .flatten()
        .unwrap_or_default()
    }
}

fn live_children(model: &Model, id: NodeId) -> usize {
    model
        .node(id)
        .children
        .iter()
        .filter(|&&child| !model.node(child).gone)
        .count()
}

/// The header's counts of what streams in.
fn progress(session: &session::Session) -> String {
    let [symbols, calls, callers, imports] = session.progress();
    let mut parts = Vec::new();
    for (name, (done, total)) in [
        ("symbols", symbols),
        ("calls", calls),
        ("callers", callers),
        ("imports", imports),
    ] {
        if total > 0 && done < total {
            parts.push(format!("{name} {done}/{total}"));
        }
    }
    if session.model.is_none() {
        parts.push("scanning".into());
    }
    parts.join(", ")
}

/// The keys of Codex, for `?`: those of the view shown (the Atlas when `expanded`), few enough
/// for a terminal of 24 lines.
pub fn help(expanded: bool) -> KeyHelp {
    let view = match expanded {
        false => (
            "the Index",
            vec![
                ("j k", "down, up; also gg ge C-f C-b; 0-9 by number"),
                ("l", "into it: folder, file, function, field"),
                ("h", "back out, one step"),
                ("u d", "on a function: who calls it, what it does"),
                ("Enter", "open it in the editor, at that line"),
                ("C-d C-u", "the code beside the list: down, up"),
                ("Tab", "the next section"),
                ("", "on the page of a function or a field:"),
                ("l", "▸ unfolds it here, a call too; › goes there"),
                ("d", "on a call: to the page of what it calls"),
                ("z", "unfold every step, fold them again"),
                ("Esc", "back; out at the top"),
            ],
        ),
        true => (
            "the Atlas",
            vec![
                ("h j k l", "to the nearest card"),
                ("H J K L", "to the next group"),
                ("Enter", "into the card; on a function, the editor"),
                ("+ -", "closer, farther"),
                ("t", "tree lines on, off"),
                ("c", "tints per top folder on, off"),
                ("Esc", "out one level; out of Codex at the top"),
            ],
        ),
    };
    let other = match expanded {
        false => "the Atlas: the same place on the map",
        true => "the Index: the same place as a list",
    };
    KeyHelp::new(
        "Codex",
        &[
            (
                "find and go",
                vec![
                    ("s", "find words in names, comments and code"),
                    ("ga", "back to the last place"),
                    ("e", other),
                    ("a", "the Archive: the history of the repository"),
                    ("V", "out of Codex"),
                ],
            ),
            view,
            (
                "the Folio",
                vec![
                    ("f", "send the item under the cursor"),
                    ("b", "send an entry of a section with what it relates to"),
                    ("U C O I", "send it with its users, callers, callees or"),
                    ("", "implementations"),
                    ("F", "show the Folio"),
                ],
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_keys_fit_in_a_small_terminal() {
        for expanded in [false, true] {
            let help = super::help(expanded);
            // with the box's borders and margins
            let rows = help.text().lines().count() + 2;
            let columns = help.text().lines().map(|line| line.chars().count());
            assert!(rows <= 24, "{rows}");
            assert!(columns.max().unwrap() + 4 <= 80, "{}", help.text());
            assert!(help.text().contains("find a file or a symbol"));
        }
        assert!(!super::help(false).text().contains("nearest card"));
    }
}
