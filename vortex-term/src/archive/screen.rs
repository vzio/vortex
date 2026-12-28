//! The Archive's state: the commit it is on, and what it shows of what was read so far.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use tui::buffer::Buffer as Surface;
use vortex_codex::archive::{Age, Did, History};
use vortex_codex_layout::{Layout, NodeId};
use vortex_view::graphics::Rect;
use vortex_view::Editor;

use super::play::Play;
use super::session::{self, Lease, Past, Stage};
use super::{graph, map::Map};
use crate::codex::animate::{self, Wake};
use crate::commands::git_log::Requests;

/// The rows kept in sight around the cursor.
const MARGIN: u32 = 3;

pub enum Mode {
    /// It will play, once the first commits are read.
    Opening,
    Playing(Play),
    Walking,
}

pub struct Archive {
    root: PathBuf,
    /// `None` once history keeps the closed screen: it takes one again when shown.
    lease: Option<Lease>,
    /// Which reading of the history `at` and the map are of.
    generation: u64,
    pub(super) mode: Mode,
    /// The commit of the cursor, or of the play.
    pub(super) at: Option<Age>,
    /// Its id, to find it again in a history that is read again.
    id: Option<[u8; 20]>,
    /// The first row of the graph in sight, and how many are.
    top: u32,
    pub(super) rows: u32,
    pub(super) map: Map,
    /// The keys are the map's.
    pub(super) on_map: bool,
    /// The path to open the map at, until it is known.
    place: Option<PathBuf>,
    /// What the prompt was given, for the next draw, and what is searched for.
    pub(super) asked: Rc<RefCell<Option<String>>>,
    pub(super) query: Option<String>,
    pub(super) requests: Requests,
    wake: Wake,
}

impl Archive {
    pub fn new(root: PathBuf, lease: Lease, place: PathBuf) -> Self {
        let map = Map::new(&root.file_name().unwrap_or_default().to_string_lossy());
        Self {
            root,
            lease: Some(lease),
            generation: 0,
            mode: Mode::Opening,
            at: None,
            id: None,
            top: 0,
            rows: 0,
            map,
            on_map: false,
            place: Some(place).filter(|place| !place.as_os_str().is_empty()),
            asked: Rc::default(),
            query: None,
            requests: Requests::of_screen(),
            wake: Wake::default(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Drops what only an open screen needs, for history to keep it. It comes back on its commit,
    /// without playing.
    pub fn lighten(&mut self) {
        self.lease = None;
        self.mode = Mode::Walking;
        self.map.stop();
        self.requests = Requests::of_screen();
        self.wake.cancel();
    }

    /// `Enter` while it plays: to HEAD, now.
    pub(super) fn skip(&mut self) {
        self.mode = Mode::Walking;
        self.at = None;
        self.id = None;
        self.map.stop();
    }

    /// Goes to a commit.
    pub(super) fn go(&mut self, to: Age) {
        if self.at != Some(to) {
            self.at = Some(to);
            // the list of changes asked for was another commit's
            self.requests = Requests::of_screen();
        }
    }

    pub fn status(&self) -> String {
        match self.mode {
            Mode::Walking if self.on_map => "archive, map",
            Mode::Walking => "archive, graph",
            _ => "archive, playing",
        }
        .to_string()
    }

    /// Follows what was read and the clock.
    fn update(&mut self, session: &mut session::Session, animated: bool, now: Instant) {
        session.poll();
        if self.generation != session.generation {
            self.generation = session.generation;
            let (tree_lines, tint) = (self.map.tree_lines, self.map.tint);
            self.map = Map::new(&self.root.file_name().unwrap_or_default().to_string_lossy());
            (self.map.tree_lines, self.map.tint) = (tree_lines, tint);
            self.at = None;
            if !matches!(self.mode, Mode::Walking) {
                self.mode = Mode::Opening;
            }
        }
        let past = &session.past;
        let Some(newest) = past.newest() else {
            return;
        };
        self.map.follow(past);
        if let Some(place) = &self.place {
            let node = find(&past.history, place);
            if let Some(node) = node {
                self.map.go_to(node);
            }
            if node.is_some() || past.stage == Stage::Done {
                self.place = None;
            }
        }
        if matches!(self.mode, Mode::Opening) {
            if !animated {
                self.mode = Mode::Walking;
            } else if past.is_read(0) {
                self.mode = Mode::Playing(Play::new(newest + 1, now, |age| share(past, age)));
                self.at = Some(0);
                self.show(past, 0, 0..1, true, now);
            }
        }
        if let Mode::Playing(play) = &mut self.mode {
            let reached = play.advance(now, past.history.read(), |age| share(past, age));
            let (at, over) = (play.at(), play.is_over());
            self.at = Some(at);
            // the map is the branch of HEAD's: one that a merge brings in comes with the merge
            let shown = reached.clone().rev().find(|&age| past.commits.on_main(age));
            if let Some(to) = shown {
                self.show(past, to, reached, !over, now);
            }
            if over {
                self.mode = Mode::Walking;
            }
        }
        if matches!(self.mode, Mode::Walking) {
            let at = self.at.unwrap_or_else(|| {
                let there = self.id.and_then(|id| past.commits.find(&id));
                there.unwrap_or(newest)
            });
            self.at = Some(at);
            if past.is_read(at) && self.map.at() != Some(at) {
                let first = self.map.at().is_none();
                self.map.go(past, at);
                self.map
                    .light(past, std::iter::once(at), false, animated, now);
                if first {
                    self.map.steady();
                }
            }
        }
        self.id = self.at.map(|at| *past.commits.id(at));
    }

    /// The map at `to`, with what `reached` changed on the branch of HEAD.
    fn show(
        &mut self,
        past: &Past,
        to: Age,
        reached: std::ops::Range<Age>,
        passing: bool,
        now: Instant,
    ) {
        self.map.go(past, to);
        let main = reached.filter(|&age| past.commits.on_main(age));
        self.map.light(past, main, passing, true, now);
    }

    pub fn render(&mut self, editor: &mut Editor, area: Rect, surface: &mut Surface) {
        if self.lease.is_none() {
            self.lease = Some(session::acquire(editor, &self.root));
        }
        let asked = self.asked.borrow_mut().take();
        if let Some(query) = asked {
            self.query = Some(query);
            self.next_match(editor, true);
        }
        if area.height < 4 || area.width < 10 {
            self.wake.cancel();
            return;
        }
        let animated = editor.config().codex.animations.archive.is_on();
        let now = animate::now();
        let root = self.root.clone();
        session::with(editor, &root, |session| {
            self.update(session, animated, now);
            self.draw(editor, &session.past, area, now, animated, surface);
        });
        // one more frame soon while something moves, none otherwise
        let playing = matches!(&self.mode, Mode::Playing(play) if !play.is_waiting());
        if playing || self.map.is_moving(now) {
            self.wake.next_frame();
        } else {
            self.wake.cancel();
        }
    }

    fn draw(
        &mut self,
        editor: &Editor,
        past: &Past,
        area: Rect,
        now: Instant,
        animated: bool,
        surface: &mut Surface,
    ) {
        let theme = &editor.theme;
        let (text, dim) = (theme.get("ui.text"), theme.get("ui.text.inactive"));
        let width = area.width as usize;
        let header = self.header(past);
        surface.set_stringn(area.x, area.y, &header, width, dim);
        if matches!(self.mode, Mode::Playing(_)) {
            let hint = "Enter skips to the end";
            let x = area.right().saturating_sub(hint.len() as u16);
            if area.x as usize + header.chars().count() + 2 <= x as usize {
                surface.set_string(x, area.y, hint, text);
            }
        }
        let body = Rect::new(area.x, area.y + 1, area.width, area.height - 2);
        let Some(at) = self.at else {
            return;
        };

        let pane = graph::width(area.width);
        self.rows = u32::from(body.height);
        let row = past.commits.turned(at);
        self.top = match self.mode {
            // the commit it plays is the newest there is
            Mode::Playing(_) => row,
            _ => {
                let margin = MARGIN.min((self.rows - 1) / 2);
                let last = (past.commits.len() as u32).saturating_sub(self.rows);
                self.top
                    .min(row.saturating_sub(margin))
                    .max((row + margin + 1).saturating_sub(self.rows))
                    .min(last)
            }
        };
        let map = match pane {
            0 => body,
            _ => {
                let area = Rect::new(body.x, body.y, pane, body.height);
                let focused = !self.on_map;
                graph::draw(past, self.top, Some(at), focused, theme, area, surface);
                let line = theme.get("ui.window");
                for y in body.y..body.bottom() {
                    surface[(body.x + pane, y)].set_char('│').set_style(line);
                }
                Rect::new(
                    body.x + pane + 1,
                    body.y,
                    body.width - pane - 1,
                    body.height,
                )
            }
        };
        let read = past.is_read(at);
        if read {
            let size = (map.width as usize, map.height as usize);
            self.map.draw(size, animated, now);
            self.map.paint(theme, map, self.on_map, now, surface);
        }

        let line = match self.on_map && read {
            true => self.map.describe(),
            false => info(past, at, width),
        };
        surface.set_stringn(area.x, area.bottom() - 1, &line, width, text);
    }

    fn header(&self, past: &Past) -> String {
        let name = self.root.file_name().unwrap_or_default().to_string_lossy();
        let mut parts = vec![name.into_owned()];
        let commits = past.commits.len();
        let plural = if commits == 1 { "" } else { "s" };
        parts.push(match (&past.stage, &self.mode) {
            (Stage::Failed(why), _) => format!("the history can't be read: {why}"),
            (Stage::Start, _) => "reading the commits".to_string(),
            (Stage::Finding(count), _) => format!("reading the commits: {count}"),
            (Stage::Done, _) if commits == 0 => "no commits yet".to_string(),
            (_, Mode::Playing(play)) => {
                format!("commit {} of {commits}", play.at() + 1)
            }
            (Stage::Reading, _) => {
                format!(
                    "reading what changed: {} of {commits} commits",
                    past.history.read()
                )
            }
            (Stage::Done, _) => format!("{commits} commit{plural}"),
        });
        if past.cut && commits > 0 {
            let start = past.commits.date(0);
            parts.push(format!("shallow clone: the history starts at {start}"));
        }
        parts.join("  ")
    }

    // For the tests.

    /// The commit it is on, 0 the first one.
    pub fn at(&self) -> Option<Age> {
        self.at
    }

    pub fn is_playing(&self) -> bool {
        !matches!(self.mode, Mode::Walking)
    }

    /// The keys are the map's.
    pub fn is_on_map(&self) -> bool {
        self.on_map
    }

    /// The commit the map shows.
    pub fn shown(&self) -> Option<Age> {
        self.map.at()
    }

    /// The files on the map, and what is lit.
    pub fn files(&self) -> Vec<NodeId> {
        self.map.files()
    }

    pub fn lit(&self) -> Vec<(NodeId, Did)> {
        self.map.lit()
    }

    pub fn layout(&self) -> Option<&Layout> {
        self.map.layout().map(|layout| &**layout)
    }

    /// The frame asked for, if any: none while nothing moves.
    pub fn frame_wake(&self) -> Option<Instant> {
        self.wake.at()
    }

    /// The name of the node of the map's cursor.
    pub fn map_cursor(&self) -> String {
        self.map.node(self.map.cursor()).name.clone()
    }
}

/// How much of the repository a commit changes, from 0 to 1.
fn share(past: &Past, age: Age) -> f64 {
    if !past.is_read(age) {
        return 0.0;
    }
    let changed = past.history.changes(age).len() as f64;
    let paths = past.history.nodes.len() as f64;
    let share = changed / (paths + 16.0);
    if share < 0.02 {
        0.0
    } else {
        share
    }
}

/// The node at `path`.
fn find(history: &History, path: &Path) -> Option<NodeId> {
    let path = path.to_str()?;
    let name = path.rsplit('/').next()?;
    (1..)
        .zip(&history.nodes)
        .filter(|(_, node)| &*node.name == name)
        .map(|(id, _)| NodeId(id))
        .find(|&id| history.path(id) == path)
}

/// `a1b2c3d  2026-12-01  Ana  subject  3 files (+1 ~1 -1)`, the subject cut to leave room for
/// the count.
fn info(past: &Past, at: Age, width: usize) -> String {
    let commits = &past.commits;
    let (hash, date, author) = (past.short_hex(at), commits.date(at), commits.author(at));
    let start = format!("{hash}  {date}  {author}  ");
    let mut count = String::new();
    if past.is_read(at) {
        let changes = past.history.changes(at);
        let of = |did: Did| changes.iter().filter(|change| change.did() == did).count();
        let signs: Vec<_> = [(Did::Added, '+'), (Did::Changed, '~'), (Did::Deleted, '-')]
            .into_iter()
            .map(|(did, sign)| (sign, of(did)))
            .filter(|&(_, count)| count > 0)
            .map(|(sign, count)| format!("{sign}{count}"))
            .collect();
        count = match changes.len() {
            0 => "no files".to_string(),
            1 => format!("1 file ({})", signs.join(" ")),
            files => format!("{files} files ({})", signs.join(" ")),
        };
    }
    let room = width.saturating_sub(start.chars().count() + count.len() + 2);
    let mut subject = commits.summary(at).to_string();
    if subject.chars().count() > room {
        subject = subject.chars().take(room.saturating_sub(1)).collect();
        subject.push('…');
    }
    format!("{start}{subject}  {count}")
}
