//! `s` and `/`: a page that looks for words in the names, the paths, the comments, the code and the
//! messages of the repository, the code of the chosen hit beside it.
//!
//! The search itself is [`vortex_codex::search`]. It runs in the background, one at a time: the next
//! key gives up the one before. What it finds is shown as it comes, and what was found for the text
//! before stays until then, so nothing blinks.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tui::buffer::Buffer as Surface;
use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_codex::search::{self as engine, File, Files, Hit, Hits, How, Query};
use vortex_codex_layout::cards::{cut, title, trim_path};
use vortex_codex_layout::sections::SectionKind;
use vortex_codex_layout::{Kind, NodeId as GraphId};
use vortex_core::syntax::Loader;
use vortex_core::Rope;
use vortex_view::graphics::{Modifier, Rect, Style};
use vortex_view::input::KeyEvent;
use vortex_view::keyboard::{KeyCode, KeyModifiers};
use vortex_view::{Editor, Theme};

use super::beside::{folder, hash, known, text_at, Beside};
use super::{Codex, KeyResult, Place, Sought};
use crate::codex::beside::{Code, Key, Subject};
use crate::codex::session::{self, Session};

/// The widest the list is.
const LIST: usize = 72;
/// How often what is found is drawn, at the most.
const FRAME: Duration = Duration::from_millis(30);
/// How long what was found for the text before stays while nothing is found for this one.
const STAYS: Duration = Duration::from_millis(200);
/// How long `Enter` waits for a better hit than the first.
const WAITS: Duration = Duration::from_millis(500);
/// How many folders and packages are listed.
const PLACES: usize = 5;

/// The files that are looked in, and the node of each.
struct Corpus {
    files: Files,
    nodes: Vec<NodeId>,
    /// The state it is of: the looks at the disk, and the files whose names were read.
    state: (u64, usize),
}

/// A row of the list.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    /// A folder or a package.
    Place {
        node: NodeId,
        name: String,
        /// The folder it is in.
        within: String,
    },
    Hit(Hit),
}

/// A search that runs, or ran.
struct Run {
    query: String,
    corpus: Arc<Corpus>,
    found: Arc<Mutex<Found>>,
    stop: Arc<AtomicBool>,
    started: Instant,
}

struct Found {
    hits: Hits,
    done: bool,
    /// Something came since it was last looked at.
    new: bool,
    drawn: Instant,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The page, as it is left for the next time.
#[derive(Default)]
pub(super) struct Search {
    pub(super) open: bool,
    text: String,
    /// The text is the last search's: what is typed replaces it.
    chosen: bool,
    corpus: Option<Arc<Corpus>>,
    run: Option<Run>,
    /// What is listed, and the files that it is of.
    rows: Vec<Row>,
    of: Option<Arc<Corpus>>,
    found_for: String,
    at: usize,
    /// The person moved the cursor: it stays on its row while more is found.
    moved: bool,
    /// `Enter` was pressed before there was a hit: it goes there once there is.
    goes: bool,
    top: usize,
    /// The rows of the list on the screen.
    height: usize,
    pub(super) beside: Beside,
    list: Rect,
}

/// What a text that was found and gone to is on: the line stays marked while its page is open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Line {
    pub(super) file: NodeId,
    /// The definition it is in, by the line of its name.
    pub(super) name: Option<u32>,
    pub(super) line: u32,
}

impl Corpus {
    fn new(session: &Session, model: &Model, state: (u64, usize)) -> Self {
        let mut nodes = Vec::new();
        let mut files = Vec::new();
        for id in model.files().filter(|&id| !model.node(id).gone) {
            let NodeKind::File { code, .. } = model.node(id).kind else {
                continue;
            };
            let path = model.path(id).to_string_lossy().replace('\\', "/");
            files.push(File {
                path: path.into(),
                names: session.names.get(&id).cloned().unwrap_or_default(),
                code,
                aside: model.stands_aside(id) || session.generated.contains(&id),
            });
            nodes.push(id);
        }
        Self {
            files: Files::new(model.root.clone(), files),
            nodes,
            state,
        }
    }
}

impl Search {
    /// Shows the page, the last text chosen.
    fn show(&mut self) {
        self.open = true;
        self.chosen = !self.text.is_empty();
        // (what it found then may not be there any more)
        self.run = None;
    }

    fn edit(&mut self, edit: impl FnOnce(&mut String)) {
        if std::mem::take(&mut self.chosen) {
            self.text.clear();
        }
        edit(&mut self.text);
        self.goes = false;
        (self.at, self.top, self.moved) = (0, 0, false);
    }

    fn step(&mut self, by: isize) {
        let last = self.rows.len().saturating_sub(1) as isize;
        self.at = (self.at as isize).saturating_add(by).clamp(0, last) as usize;
        self.moved = true;
        (self.chosen, self.goes) = (false, false);
    }

    /// Looks for the text in the files as they are now, if that isn't what was looked for last.
    fn look(&mut self, session: &Session, editor: &Editor) {
        let Some(model) = &session.model else {
            return;
        };
        let state = (session.looks, session.names.len());
        let grown = |of: &Arc<Corpus>| {
            // (while the names are read: a few times, not with every file)
            let all = session
                .names_read()
                .is_none_or(|(done, files)| done >= files);
            of.state.0 != state.0 || state.1 > of.state.1 && (all || state.1 > of.state.1 * 2)
        };
        if self.corpus.as_ref().is_none_or(grown) {
            self.corpus = Some(Arc::new(Corpus::new(session, model, state)));
        }
        let corpus = self.corpus.clone().expect("just made");
        let text = self.text.trim();
        if let Some(run) = &self.run {
            if run.query == text && Arc::ptr_eq(&run.corpus, &corpus) {
                return;
            }
        }
        if text.is_empty() {
            (self.run, self.rows) = (None, Vec::new());
            return;
        }
        let mut open: HashMap<PathBuf, Rope> = HashMap::new();
        for doc in editor.documents().filter(|doc| doc.is_modified()) {
            if let Some(path) = doc.path() {
                open.insert(path.to_path_buf(), doc.text().clone());
            }
        }
        self.run = Some(start(text, corpus, open, editor.syn_loader.load_full()));
    }

    /// Takes what was found since the last frame.
    fn take(&mut self, session: &Session) {
        let Some(run) = &self.run else {
            return;
        };
        let mut found = run.found.lock();
        if !std::mem::take(&mut found.new) {
            let nothing = found.hits.is_empty() && run.started.elapsed() >= STAYS;
            if nothing && !self.is_of(run) {
                self.rows.clear();
            }
            return;
        }
        found.drawn = Instant::now();
        let hits: Vec<Hit> = found.hits.to_vec();
        drop(found);
        let on = self.rows.get(self.at).cloned().filter(|_| self.moved);
        let mut rows: Vec<Row> = Vec::new();
        let places = places(session, &run.query);
        let (exact, others): (Vec<_>, Vec<_>) = places.into_iter().partition(|(whole, _)| *whole);
        let first = hits.partition_point(Hit::is_exact);
        let named = hits.iter().filter(|hit| hit.how == How::Named).count();
        let mut hits = hits.into_iter().map(Row::Hit);
        rows.extend(hits.by_ref().take(first));
        rows.extend(exact.into_iter().map(|(_, row)| row));
        rows.extend(hits.by_ref().take(named.saturating_sub(first)));
        rows.extend(others.into_iter().map(|(_, row)| row));
        rows.extend(hits);
        let same = |row: &Row| match (row, &on) {
            (Row::Hit(one), Some(Row::Hit(on))) => one.file == on.file && one.name == on.name,
            (row, on) => Some(row) == on.as_ref(),
        };
        self.at = rows.iter().position(same).unwrap_or(0);
        self.rows = rows;
        self.of = Some(run.corpus.clone());
        self.found_for = run.query.clone();
    }

    /// Whether what is listed was found by `run`.
    fn is_of(&self, run: &Run) -> bool {
        self.found_for == run.query
    }

    /// What the header says after the text.
    fn note(&self, session: &Session) -> String {
        if self.text.trim().is_empty() {
            return "a name, words of a comment or of code, a path, or an error message".into();
        }
        let done = self.run.as_ref().is_some_and(|run| run.found.lock().done);
        let reading = session.names_read().filter(|(done, files)| done < files);
        let mut note = match (self.rows.len(), done) {
            (_, false) => "looking".to_string(),
            (0, true) => "nothing has these words".to_string(),
            (Hits::MOST.., true) => format!("the first {}", Hits::MOST),
            (rows, true) => rows.to_string(),
        };
        if let Some((read, files)) = reading {
            note.push_str(&format!(", the names of {read} of {files} files"));
        }
        note
    }

    /// Whether the row the cursor is on is what `Enter` means: what is listed is of the text as it
    /// is now, and what is still to come is not likely to be better.
    fn is_settled(&self) -> bool {
        let Some(run) = self.run.as_ref().filter(|run| self.is_of(run)) else {
            return false;
        };
        let exact = matches!(self.rows.first(), Some(Row::Hit(hit)) if hit.is_exact());
        run.query == self.text.trim()
            && !self.rows.is_empty()
            && (self.moved || exact || run.started.elapsed() > WAITS || run.found.lock().done)
    }

    /// Whether the search is over and found nothing.
    fn has_nothing(&self) -> bool {
        let of = |run: &&Run| run.query == self.text.trim();
        let run = self.run.as_ref().filter(of);
        self.rows.is_empty() && run.is_some_and(|run| run.found.lock().done)
    }

    /// The row the cursor is on, with its file's node.
    fn on(&self) -> Option<(&Row, Option<(&Corpus, NodeId)>)> {
        let row = self.rows.get(self.at)?;
        let of = self.of.as_deref()?;
        let file = match row {
            Row::Hit(hit) => Some((of, *of.nodes.get(hit.file)?)),
            Row::Place { .. } => None,
        };
        Some((row, file))
    }
}

/// Looks for `text` in the background, the texts of `open` in place of their files.
fn start(
    text: &str,
    corpus: Arc<Corpus>,
    open: HashMap<PathBuf, Rope>,
    loader: Arc<Loader>,
) -> Run {
    let run = Run {
        query: text.to_string(),
        corpus: corpus.clone(),
        found: Arc::new(Mutex::new(Found {
            hits: Hits::default(),
            done: false,
            new: false,
            drawn: Instant::now() - FRAME,
        })),
        stop: Arc::default(),
        started: Instant::now(),
    };
    tokio::spawn(async {
        tokio::time::sleep(STAYS).await;
        vortex_event::request_redraw();
    });
    let (found, stop, query) = (run.found.clone(), run.stop.clone(), Query::new(text));
    // the threads that look are not the runtime's: the redraw needs its handle
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let tell = |hits: Vec<Hit>| {
            let mut found = found.lock();
            found.hits.add(hits);
            found.new = true;
            if found.drawn.elapsed() >= FRAME {
                found.drawn = Instant::now();
                let _runtime = runtime.enter();
                vortex_event::request_redraw();
            }
        };
        let edited = corpus.files.edited(&loader, open);
        engine::search(&corpus.files, &edited, query, &stop, &tell);
        let mut found = found.lock();
        (found.done, found.new) = (true, true);
        vortex_event::request_redraw();
    });
    run
}

/// The folders and the packages that `query` names, and whether by their whole name.
fn places(session: &Session, query: &str) -> Vec<(bool, Row)> {
    let (Some(map), Some(model)) = (&session.map, &session.model) else {
        return Vec::new();
    };
    let query = query.trim_end_matches('/').to_lowercase();
    // (a package as the code imports it, too)
    let imported = model.package(&query).and_then(|id| map.to_graph.get(&id));
    let nodes = map.graph.nodes().filter(|(id, node)| {
        let place = matches!(node.kind, Kind::Folder | Kind::Dependency);
        place && !map.graph.is_apart(*id)
    });
    let rank = |id: GraphId| {
        let name = map.graph.node(id).name.to_lowercase();
        if name == query || Some(&id) == imported {
            return Some(0);
        }
        name.contains(&query)
            .then(|| if name.starts_with(&query) { 1 } else { 2 })
    };
    let mut found: Vec<_> = nodes.filter_map(|(id, _)| Some((rank(id)?, id))).collect();
    found.sort_by_key(|&(rank, id)| (rank, std::cmp::Reverse(map.graph.total_lines(id)), id));
    found.truncate(PLACES);
    let row = |(rank, id): (u8, GraphId)| {
        let node = *map.to_model.get(&id)?;
        let name = title(&map.graph, id);
        let path = model.path(node);
        let within = match model.node(node).kind {
            NodeKind::Folder => path.parent().map(Path::display),
            _ => None,
        };
        let within = within.map(|path| path.to_string()).unwrap_or_default();
        Some((rank == 0, Row::Place { node, name, within }))
    };
    found.into_iter().filter_map(row).collect()
}

impl Codex {
    /// `s` and `/`: the page, the last search on it chosen.
    pub(super) fn open_search(&mut self) {
        self.search.show();
    }

    pub(in crate::codex) fn is_searching(&self) -> bool {
        self.search.open
    }

    /// Whether `Enter` waits for what the search finds.
    pub(super) fn is_going(&self) -> bool {
        self.search.goes
    }

    /// Text put into the page at once.
    pub fn paste(&mut self, text: &str) -> bool {
        if !self.search.open {
            return false;
        }
        // (a message may have been wrapped by what showed it)
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        self.search.edit(|text| text.push_str(&line));
        true
    }

    /// A key while the page is open. What is typed is the text.
    pub(super) fn search_key(&mut self, key: KeyEvent, editor: &Editor) -> KeyResult {
        let ctrl = key.modifiers == KeyModifiers::CONTROL;
        let plain = key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT;
        let search = &mut self.search;
        match key.code {
            KeyCode::Esc => (search.open, search.goes) = (false, false),
            KeyCode::Enter if plain => match search.is_settled() {
                true => self.go_to_hit(editor),
                false => search.goes = true,
            },
            KeyCode::Down | KeyCode::Tab if plain => search.step(1),
            KeyCode::Up if plain => search.step(-1),
            KeyCode::Char('n') if ctrl => search.step(1),
            KeyCode::Char('p') if ctrl => search.step(-1),
            KeyCode::Backspace if plain => search.edit(|text| {
                text.pop();
            }),
            KeyCode::Char('w') if ctrl => search.edit(|text| {
                let kept = text.trim_end().rfind(' ').map_or(0, |at| at + 1);
                text.truncate(kept);
            }),
            KeyCode::Char(c) if plain => search.edit(|text| text.push(c)),
            _ => return KeyResult::Ignored,
        }
        KeyResult::Consumed
    }

    /// The commands of the keymap that mean something on the page. Returns whether `name` is one.
    pub(super) fn search_command(&mut self, name: &str) -> bool {
        let search = &mut self.search;
        let page = search.height.saturating_sub(1).max(1) as isize;
        match name {
            "page_cursor_half_down" | "half_page_down" => search.beside.page(true),
            "page_cursor_half_up" | "half_page_up" => search.beside.page(false),
            "page_down" | "page_cursor_down" => search.step(page),
            "page_up" | "page_cursor_up" => search.step(-page),
            _ => return false,
        }
        true
    }

    pub(super) fn search_wheel(&mut self, (x, y): (u16, u16), down: bool, by: usize) {
        let search = &mut self.search;
        let area = search.beside.area;
        if (area.x..area.right()).contains(&x) && (area.y..area.bottom()).contains(&y) {
            search.beside.roll(down, by);
        } else {
            search.step(if down { by as isize } else { -(by as isize) });
        }
    }

    /// `Enter`: Codex at what was found; `h` leads back from there.
    fn go_to_hit(&mut self, editor: &Editor) {
        let Some((row, file)) = self.search.on() else {
            return;
        };
        let (mut sought, mut line, mut section) = (None, None, None);
        let (focus, cursor) = match (row, file) {
            (&Row::Place { node, .. }, _) => {
                let into = session::with(editor, |session| {
                    let model = session.model.as_ref()?;
                    Some(
                        model
                            .node(node)
                            .parent
                            .filter(|_| !matches!(model.node(node).kind, NodeKind::Dependency)),
                    )
                });
                match into.flatten().flatten() {
                    Some(parent) => (parent, node),
                    // a package: into it, no level of the Index lists it
                    None => {
                        section = Some(SectionKind::Available);
                        (node, node)
                    }
                }
            }
            (Row::Hit(hit), Some((of, node))) => {
                let name = of.files.name(hit).map(|name| name.at);
                if hit.how != How::Named {
                    line = Some(Line {
                        file: node,
                        name: name.map(|at| at.0),
                        line: hit.line,
                    });
                }
                sought = name.map(|at| (node, Sought::At(at)));
                let parent =
                    session::with(editor, |session| session.model.as_ref()?.node(node).parent);
                match sought {
                    Some(_) => (node, node),
                    None => (parent.flatten().unwrap_or(Model::ROOT), node),
                }
            }
            _ => return,
        };
        (self.search.open, self.search.goes) = (false, false);
        self.follow(Place {
            focus,
            cursor,
            camera: None,
            section: 0,
        });
        self.want_section = section;
        self.cursor_at = sought;
        self.line = line;
    }

    /// Before a frame: looks, takes what was found, and goes where an `Enter` that waited for it
    /// leads.
    pub(super) fn search_on(&mut self, editor: &Editor) {
        session::with(editor, |session| {
            session.sync(editor);
            session.poll();
            self.search.look(session, editor);
            self.search.take(session);
            // (the place to come back to, when nothing was drawn yet)
            if let (Some(model), Some(map)) = (session.model.as_mut(), session.map.as_ref()) {
                self.resolve_target(model, map);
            }
        });
        if self.search.goes && self.search.is_settled() {
            self.search.goes = false;
            self.go_to_hit(editor);
        } else if self.search.has_nothing() {
            self.search.goes = false;
        }
    }

    /// Draws the page in `area`.
    pub(super) fn render_search(&mut self, editor: &Editor, area: Rect, surface: &mut Surface) {
        let theme = &editor.theme;
        let info = session::with(editor, |session| {
            let search = &mut self.search;
            let note = search.note(session);
            search.want(session, editor);
            (note, search.info(session))
        });
        let (note, info) = info.unwrap_or_default();
        self.search.paint(theme, area, &note, &info, surface);
    }

    /// The line that a search found in what `file` defines at `name`, to mark it and to open the
    /// editor there.
    pub(super) fn found_line(&self, file: Option<NodeId>, name: Option<u32>) -> Option<u32> {
        let line = self.line?;
        (Some(line.file) == file && line.name == name).then_some(line.line)
    }
}

impl Search {
    /// Wants the code of the row the cursor is on.
    fn want(&mut self, session: &Session, editor: &Editor) {
        let (Some((row, file)), Some(model)) = (self.on(), &session.model) else {
            return;
        };
        let loader = editor.syn_loader.load_full();
        let (key, subject) = match (row, file) {
            (Row::Hit(hit), Some((of, _))) => {
                let path = model.root.join(of.files.path(hit));
                let file = text_at(editor, session.looks, path);
                let name = of.files.name(hit).map(|name| name.at.0);
                let line = hit.line;
                let marks = match hit.how {
                    How::Named => Vec::new(),
                    _ => vec![line],
                };
                let key = Key {
                    what: format!("{}:{name:?}:{line}", file.path.display()),
                    stamp: hash((file.stamp, theme_of(editor))),
                };
                let whole = name.is_none() && hit.how == How::Named;
                let subject = match whole {
                    true => Subject::File {
                        file,
                        relations: Vec::new(),
                    },
                    false => Subject::Code(Code {
                        file,
                        lines: (name.unwrap_or(line), name.unwrap_or(line)),
                        callable: true,
                        name: name.unwrap_or(line),
                        marks: if name.is_none() { vec![line] } else { marks },
                        members: Vec::new(),
                        place: name.is_none(),
                    }),
                };
                (key, subject)
            }
            (Row::Place { node, name, .. }, _) => {
                let Some(map) = &session.map else {
                    return;
                };
                let at = map.to_graph.get(node).copied();
                let (stamp, subject) = match model.node(*node).kind {
                    NodeKind::Folder => folder(map, model, session.looks, *node),
                    _ => known(map, at),
                };
                let what = format!("place {node:?} {name}");
                (Key { what, stamp }, subject)
            }
            _ => return,
        };
        self.beside.want(key, &loader, subject);
    }

    /// Where the row the cursor is on is, and how it was found.
    fn info(&self, session: &Session) -> String {
        let Some((row, file)) = self.on() else {
            return String::new();
        };
        match (row, file) {
            (Row::Hit(hit), Some((of, _))) => {
                let at = format!("{}:{}", of.files.path(hit), hit.line + 1);
                let within = of.files.name(hit).map(|name| &*name.name);
                match (hit.how, within) {
                    (How::Named, None) => of.files.path(hit).to_string(),
                    (How::Named, Some(name)) => format!("{at}  {name}"),
                    (How::Writes, Some(name)) => format!("{at}  written in {name}"),
                    (How::Says, Some(name)) => format!("{at}  in {name}"),
                    (_, None) => at,
                }
            }
            (Row::Place { node, .. }, _) => {
                let model = session.model.as_ref();
                let path = model.map(|model| model.path(*node).display().to_string());
                path.unwrap_or_default()
            }
            _ => String::new(),
        }
    }

    fn paint(&mut self, theme: &Theme, area: Rect, note: &str, info: &str, surface: &mut Surface) {
        let text = theme.get("ui.text");
        let dim = theme.get("ui.text.inactive");
        let bold = text.patch(Style::default().add_modifier(Modifier::BOLD));
        let cursor = Style {
            bg: theme.codex_cursor().bg,
            ..Default::default()
        };
        let wide = area.width as usize;
        // what is looked for, and how far it is
        let (x, _) = surface.set_stringn(area.x, area.y, "search  ", wide, dim);
        let left = (area.right() - x) as usize;
        let long = self.text.chars().count();
        // (its end stays in sight)
        let shown: String = self
            .text
            .chars()
            .skip((long + 2).saturating_sub(left))
            .collect();
        let style = if self.chosen {
            bold.patch(cursor)
        } else {
            bold
        };
        let (x, _) = surface.set_stringn(x, area.y, &shown, left, style);
        if x < area.right() {
            let block = text.patch(Style::default().add_modifier(Modifier::REVERSED));
            surface.set_stringn(x, area.y, " ", 1, block);
        }
        let room = (area.right() - x).saturating_sub(3) as usize;
        surface.set_stringn(x + 3, area.y, &cut(note, room), room, dim);
        // the list
        let height = area.height.saturating_sub(2);
        let list = (wide * 2 / 5).min(LIST);
        self.list = Rect::new(area.x, area.y + 1, list as u16, height);
        self.height = height as usize;
        let last = self.at.saturating_sub(self.height.saturating_sub(1));
        self.top = self.top.clamp(last, self.at);
        for (y, at) in (self.top..self.rows.len()).take(self.height).enumerate() {
            let y = self.list.y + y as u16;
            if at == self.at {
                surface.set_style(Rect::new(area.x, y, list as u16, 1), cursor);
            }
            let (name, place) = self.label(at);
            let room = list.saturating_sub(2);
            let long = name.chars().count().min(room * 2 / 3);
            surface.set_stringn(area.x + 1, y, &cut(&name, long), long, text);
            let rest = room.saturating_sub(long + 1);
            let place = cut(&trim_path(&place, rest), rest);
            let x = area.x + 1 + (room - place.chars().count()) as u16;
            surface.set_stringn(x, y, &place, rest, dim);
        }
        let x = area.x + list as u16 + 1;
        let beside = Rect::new(x, area.y + 1, area.right() - x, height);
        if !self.rows.is_empty() {
            self.beside.paint(theme, beside, surface);
        }
        surface.set_stringn(area.x, area.bottom() - 1, info, wide, text);
    }

    /// What row `at` says: its name, and where it is.
    fn label(&self, at: usize) -> (String, String) {
        match (&self.rows[at], &self.of) {
            (Row::Place { name, within, .. }, _) => (name.clone(), within.clone()),
            (Row::Hit(hit), Some(of)) => {
                let path = of.files.path(hit);
                let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
                match of.files.name(hit) {
                    Some(name) => (name.name.to_string(), path.to_string()),
                    None => (file.to_string(), folder.to_string()),
                }
            }
            _ => Default::default(),
        }
    }
}

fn theme_of(editor: &Editor) -> String {
    editor.theme.name().to_string()
}
