//! The Codex screen: the repository as a book. Two views of one place:
//!
//! - **The Index** (the default, `index`): the list of what is in the focus, numbered by
//!   weight, and beside it what the cursor is on, as itself (`beside`): the code of a function.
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

use std::path::PathBuf;
use std::time::Instant;

use tui::buffer::Buffer as Surface;
use vortex_codex::model::{Load, Model, Nested, NodeId, NodeKind};
use vortex_codex_layout::{Camera, Direction, Graph, NodeId as GraphId};
use vortex_view::{
    graphics::Rect,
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

mod atlas;
mod available;
mod beside;
mod index;
mod index_paint;
mod marks;
mod search;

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
            Sought::At(at) => model.symbol_on(file, *at),
            // several can have one path (an overload, a `cfg`): the nearest to where it was; and
            // what tree-sitter found beside its type, a server says is in it
            Sought::Path(path, line) => {
                let name = path.rsplit(" > ").next().unwrap_or(path);
                let far = |id: NodeId| {
                    let start = model.node(id).span.map(|span| span.start.0);
                    let same = model.symbol_path(id).as_ref() == Some(path);
                    (!same, start.map_or(u32::MAX, |start| start.abs_diff(*line)))
                };
                let symbols = model.symbols(file).into_iter();
                symbols
                    .filter(|&id| model.node(id).name == name)
                    .min_by_key(|&id| far(id))
            }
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
    /// That symbol was the focus, and is to be it again: the section the cursor was in, and the
    /// symbol as it was known.
    inside: Option<(Option<SectionKind>, NodeId)>,
    /// The page whose list had the cursor's item when it was last drawn.
    listed: Option<NodeId>,
    /// The Index drawn is one of an older map, kept in sight for a moment.
    held: bool,
    back: Vec<Place>,
    /// The canvas's size at the last draw.
    size: (usize, usize),
    /// What was last asked of the task, and for which state (the map's version, the plans
    /// done, the place).
    wants: Option<((u64, u64), Place, Wants)>,
    /// The page of `s`.
    search: search::Search,
    /// The line that a search found where the cursor is.
    line: Option<search::Line>,
    opened: Instant,
    /// What was asked for and isn't there, to say after the frame.
    missing: Option<String>,
    /// The Atlas (`e`), in place of the Index while it is open.
    atlas: atlas::Atlas,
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
    /// The section of the focus the cursor goes to once it has an item (`:codex-browse`).
    want_section: Option<vortex_codex_layout::sections::SectionKind>,
    /// A package asked for and not known yet, and the place shown meanwhile: the package's
    /// node once an answer points into it, if the place is still that one.
    package: Option<(String, Place)>,
    /// The cursor on a Folio document.
    text: Option<TextAt>,
    /// The places left with `l`, `u` and `d`, for `h`.
    trail: Vec<index::lead::Step>,
    /// The cursor's symbol, told again, was in the focus.
    own: bool,
    /// `u` (or `d`, if false), pressed before the symbol that Codex opens on was known.
    leads: Option<bool>,
    /// The function whose calls by name are listed.
    named_open: Option<NodeId>,
    /// The pages of types, fields and variables.
    lives: index::Lives,
    /// The pages of functions.
    does: index::Doings,
    /// What the cursor is on, beside the list, and what stands over it.
    beside: beside::Beside,
    /// The changes that aren't committed, marked in the Index.
    marks: marks::Marks,
    /// The next frame asked for while something moves.
    wake: animate::Wake,
    /// The person just came to the place: what failed about it is asked again.
    arrived: bool,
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
            inside: None,
            listed: None,
            held: false,
            back: Vec::new(),
            size: (80, 24),
            wants: None,
            search: Default::default(),
            line: None,
            opened: animate::now(),
            missing: None,
            atlas: Default::default(),
            index: None,
            scroll: 0,
            digits: String::new(),
            before_digits: None,
            settle: index::Settle::default(),
            want_section: None,
            own: false,
            leads: None,
            package: None,
            text: None,
            trail: Vec::new(),
            named_open: None,
            lives: Default::default(),
            does: Default::default(),
            beside: beside::Beside::default(),
            marks: marks::Marks::default(),
            wake: animate::Wake::default(),
            arrived: true,
        }
    }

    /// Drops what only an open screen needs (its lease: the gathering stops with the last one),
    /// for history to keep it.
    pub fn lighten(&mut self) {
        self.lease = None;
        self.atlas.lighten();
        self.index = None;
        self.wants = None;
        self.wake.cancel();
    }

    /// The frame asked for, if any, for tests: none while nothing moves.
    pub fn frame_wake(&self) -> Option<Instant> {
        self.wake.at()
    }

    /// The focus and the cursor, as paths in the repository (for tests and the statusline).
    pub fn focus_and_cursor(&self, editor: &Editor) -> Option<(String, String)> {
        session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let name = |id: NodeId| match model.symbol_path(id) {
                Some(symbol) => format!("{} > {symbol}", model.path(id).display()),
                None => model.path(id).display().to_string(),
            };
            // (on a row of a life: what it names)
            let cursor = self.row_node(model).unwrap_or(self.place.cursor);
            Some((name(self.place.focus), name(cursor)))
        })
        .flatten()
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
        self.listed = None;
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
                    self.own = true;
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
        let focus = self.place.focus;
        let was_inside = model.node(focus).gone && model.symbol_path(focus).is_some();
        // (the section that it waits for, when it was told again before that had anything)
        let section = self.want_section.or_else(|| self.index_section_kind());
        self.inside = was_inside.then(|| {
            let section = section.map(|kind| match kind {
                SectionKind::Named => SectionKind::Callers,
                kind => kind,
            });
            (section, focus)
        });
        // one of its own symbols, not one that a section of it leads to
        self.own = model.node(self.place.cursor).parent == Some(focus);
        self.cursor_at = [focus, self.place.cursor]
            .into_iter()
            .filter(|&id| model.node(id).gone)
            .find_map(|id| {
                let line = model.node(id).span.map_or(0, |span| span.start.0);
                let path = model.symbol_path(id)?;
                Some((model.file_of(id)?, Sought::Path(path, line)))
            });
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

    /// The name of `id` where it is a field, which the graph has as its type.
    fn field_of(map: &Map, model: &Model, id: NodeId) -> Option<String> {
        let node = model.node(id);
        let field = matches!(node.kind, NodeKind::Member { callable: false })
            && map.to_graph.get(&id) == map.to_graph.get(&node.parent?);
        (field && !node.gone).then(|| node.name.clone())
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
        if self.is_searching() {
            self.search_on(editor);
        }
        if self.is_searching() {
            self.render_search(editor, area, surface);
            return;
        }
        self.size = (width, height);
        let expanded = self.expanded();
        let ready = session::with(editor, |session| {
            session.sync(editor);
            session.poll();
            let model = session.model.as_ref();
            let file = model.and_then(|model| {
                let focus = Self::alive(model, self.place.focus);
                Some(model.path(model.file_of(focus)?))
            });
            let loading = session::loading_server(editor, file.as_deref());
            let header_progress = progress(session, loading);
            let (Some(model), Some(map)) = (session.model.as_mut(), session.map.as_ref()) else {
                return None;
            };
            self.resolve_target(model, map);
            self.settle_in_atlas(map, model);
            let untouched = self.atlas.is_untouched(&self.place);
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
            if let Some((file, sought)) = &self.cursor_at {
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
                    let inside = match drawn || self.cursor_at.is_none() {
                        true => self.inside.take(),
                        false => None,
                    };
                    if let Some(symbol) = symbol.filter(|_| drawn) {
                        self.place.cursor = symbol;
                        self.place.section = 0;
                        if let Some((section, was)) = inside {
                            self.place.focus = symbol;
                            self.want_section = section;
                            match was == file {
                                // (the Index does it, once it is back)
                                _ if expanded => {}
                                // a row led into this file: only that step goes to the symbol
                                true => self.arrive(symbol),
                                false => self.retrace(was, symbol),
                            }
                        } else if std::mem::take(&mut self.own) {
                            // its server says it is in another one: the page is that one's
                            self.listed = None;
                        } else {
                            self.listed = Some(self.place.focus);
                        }
                    }
                }
            }
            if std::mem::take(&mut self.arrived) {
                session.forget_failures_of(&[self.place.focus, self.place.cursor]);
            }
            if untouched {
                self.atlas.settle(&self.place);
            }
            if !expanded {
                let band = self.beside.band_rows(width, height);
                // (the symbol whose page it is is being told again: what was drawn stays until then)
                let held = self.inside.is_some().then(|| self.index.clone()).flatten();
                let info = self.update_index(session, editor, width, height - band)?;
                self.held = held.is_some();
                if held.is_some() {
                    self.index = held;
                }
                let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
                let mut path = map.graph.path(Self::index_id(map, model, self.place.focus));
                if let Some(field) = Self::field_of(map, model, self.place.focus) {
                    path = format!("{path} > {field}");
                }
                // (a package has no file before it)
                let mut header = path.trim_start_matches(" > ").to_string();
                if header.is_empty() {
                    header = map.graph.node(Graph::ROOT).name.clone();
                }
                return Some((header, header_progress, info));
            }
            let (header, info) = self.draw_atlas(session, editor, (width, height))?;
            Some((header, header_progress, info))
        })
        .flatten();
        if self.target.is_none() && self.cursor_at.is_none() {
            if let Some(users) = self.leads.take() {
                self.lead(editor, users);
                vortex_event::request_redraw();
            }
        }
        // one more frame soon while something moves, none otherwise
        match self.atlas.speaks_at() {
            _ if self.animating() => self.wake.next_frame(),
            Some(at) if animate::now() < at => self.wake.frame_at(at),
            _ => self.wake.cancel(),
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
        match expanded {
            true => self.paint_atlas(&theme, area, surface),
            false => {
                self.paint_index(&theme, area, surface);
                self.paint_marks(editor, area, surface);
            }
        }
        let text = theme.get("ui.text");
        let last = area.y + area.height - 1;
        surface.set_stringn(area.x, last, &info, area.width as usize, text);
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

    /// Whether what the keys act on is on the screen: not while a search is about to go to what it
    /// finds.
    pub(super) fn takes_keys(&self) -> bool {
        match self.is_searching() {
            true => !self.is_going(),
            false => self.shown(),
        }
    }

    /// Whether there is an Index (or an Atlas) on the screen.
    pub fn shown(&self) -> bool {
        match self.expanded() {
            true => self.atlas.is_drawn(),
            false => self.index.is_some(),
        }
    }

    /// Moves to a new place, recording the one it leaves.
    fn go(&mut self, place: Place) {
        self.text = None;
        self.line = None;
        self.cursor_at = None;
        self.listed = None;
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
        self.shut_atlas();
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
        if self.is_on_row() {
            return (self.place.cursor, Some(self.place.focus));
        }
        let relation = !self.expanded()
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
            let cursor = self.row_node(model).unwrap_or(self.place.cursor);
            Some(Self::alive(model, cursor))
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
        self.trail.clear();
        self.back.push(self.place);
        self.listed = None;
        self.place = last;
        self.arrived = true;
        true
    }

    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut crate::commands::Context) -> KeyResult {
        if self.is_searching() {
            return self.search_key(key, cx.editor);
        }
        let shift_only = key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT;
        if !shift_only {
            return KeyResult::Ignored;
        }
        if !self.expanded() {
            if let Some(result) = self.index_key(key, cx) {
                return result;
            }
        }
        match key.code {
            KeyCode::Char('V') => return KeyResult::Close,
            KeyCode::Char('e') => {
                match self.expanded() {
                    true => self.leave_atlas(cx.editor),
                    false => self.open_atlas(),
                }
                return KeyResult::Consumed;
            }
            // (`/` searches everywhere else)
            KeyCode::Char('s' | '/') => {
                self.open_search();
                return KeyResult::Consumed;
            }
            KeyCode::Char('a') => {
                self.open_archive(cx.editor);
                return KeyResult::Consumed;
            }
            KeyCode::Char('?') => {
                cx.callback.push(help(self.expanded()).push());
                return KeyResult::Consumed;
            }
            KeyCode::Char(c @ ('f' | 'b' | 'F' | 'U' | 'C' | 'O' | 'I')) => {
                return self.folio_key(c, cx);
            }
            _ if !self.expanded() => return KeyResult::Ignored,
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
            // (nothing is drawn yet: there is no level to leave)
            KeyCode::Esc if !self.shown() => self.leave_atlas(cx.editor),
            KeyCode::Esc => return self.leave_level(cx.editor),
            KeyCode::Enter => return self.enter(cx.editor),
            KeyCode::Char(c @ ('h' | 'j' | 'k' | 'l' | 'H' | 'J' | 'K' | 'L')) => {
                let dir = direction(c).expect("a direction key");
                self.step_on_atlas(dir, c.is_ascii_uppercase());
            }
            KeyCode::Char('+' | '=') => self.zoom(true),
            KeyCode::Char('-') => self.zoom(false),
            KeyCode::Char('t') => self.atlas.tree_lines = !self.atlas.tree_lines,
            KeyCode::Char('c') => self.atlas.tint = !self.atlas.tint,
            _ => return KeyResult::Ignored,
        }
        KeyResult::Consumed
    }

    /// The file or the folder under the cursor, on disk; the file of a symbol. None on what the
    /// repository doesn't hold.
    pub fn path(&self, editor: &Editor) -> Option<PathBuf> {
        if self.text.is_some() && !self.is_on_row() {
            // a Folio document, listed beside the folders and files
            return session::with(editor, |session| {
                let docs = session.folio_docs.clone()?;
                let at = self.document(&docs, session.map.as_ref()?)?;
                Some(docs.entries[at].path.clone())
            })?;
        }
        session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let cursor = self.row_node(model).unwrap_or(self.place.cursor);
            let path = model.path(Self::alive(model, cursor));
            let path = model.root.join(path);
            path.exists().then_some(path)
        })?
    }

    /// `a`: the Archive, its map at the file or the folder of the cursor.
    fn open_archive(&self, editor: &mut Editor) {
        let place = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let cursor = self.row_node(model).unwrap_or(self.place.cursor);
            Some(model.path(Self::alive(model, cursor)))
        });
        let place = place.flatten().unwrap_or_default();
        crate::archive::open_at(editor, self.root.clone(), place);
    }

    /// The right of the statusline: the index number being typed (its missing digits as `_`),
    /// else the focus's level.
    pub fn status(&self, editor: &Editor) -> String {
        if self.is_searching() {
            return "search".to_string();
        }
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
        let view = if self.expanded() { "atlas" } else { "index" };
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
                Some(_) if self.expanded() => format!("{view}, {kind}, zoomed"),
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

/// What is still being read, in words; nothing when all of it is in.
fn progress(session: &session::Session, loading: Option<String>) -> String {
    if session.model.is_none() {
        return "reading the folders".to_string();
    }
    // (what it says until then may leave something out)
    if let Some(server) = loading {
        return format!("{server} is still loading");
    }
    let mut parts = Vec::new();
    let [symbols, calls, callers, imports] = session.progress();
    let open = |(done, total): (usize, usize)| done < total;
    if open(symbols) {
        parts.push("reading what the file defines".to_string());
    }
    if open(calls) || open(callers) {
        parts.push("asking who calls what".to_string());
    }
    if let Some((done, total)) = session.names_read().filter(|&read| open(read)) {
        parts.push(format!("reading the code, {done} of {total} files"));
    }
    if open(imports) {
        let (done, total) = imports;
        parts.push(format!("reading who imports what, {done} of {total} files"));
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
                ("j k", "down, up; also gg ge C-f C-b; Tab: next section"),
                ("0-9", "the item with that number in its section"),
                ("C-d C-u", "the code beside, down and up"),
                ("l h", "into the item, or open a row; fold it, or back"),
                ("z", "in a function: open all, or fold all"),
                ("u d", "who calls, imports, names it; what it does, holds"),
                ("Enter", "the editor there; an entry of a section: go to it"),
                ("space E L", "the item in the file tree; the file's commits"),
                ("Esc", "drop the number; back; out at the top"),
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
                    ("s /", "search names, comments, code and messages"),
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
            assert!(help.text().contains("search names"));
        }
        assert!(!super::help(false).text().contains("nearest card"));
    }
}
