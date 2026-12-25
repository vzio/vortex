//! A side by side diff between the HEAD version of a file (left) and its current contents
//! (right). Changed lines are aligned, with filler rows where one side has no line. In a window
//! narrower than `[editor.diff] stack-below` the sides are stacked instead (unified: the old lines
//! of a hunk above the new ones), and `t` switches the layout by hand.
//!
//! It is a screen (see `vortex_view::screen`): it covers the window it is opened in, and the lists
//! it is opened from wait, off the compositor, until it closes (`q`, `Esc`), when they come back;
//! `Enter` opens the file in the window instead.
//!
//! The text is read-only, but a diff of the working tree can stage, unstage and revert its hunks
//! and the lines selected with `v` (see `commands/hunks.rs`), and the diffs opened from a list of files (the uncommitted changes,
//! a commit, a range) go on to the next file with `n`/`N`.

mod input;
mod render;
mod rows;
pub mod screen;
mod scroll;
mod search;
mod select;

use self::{
    render::{highlight, Palette},
    rows::{build_rows, line_ranges, stack_rows, widest, Layout, Row},
    search::Search,
    select::Selection,
};
pub(crate) use render::blend;
pub use screen::KIND;
pub use search::ReadSides;

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tui::buffer::Buffer as Surface;
use vortex_vcs::staging::{changed_endings, Change, Ending, HunkState, LineHunk, Lines};
use vortex_vcs::FileChange;
use vortex_view::graphics::{CursorKind, Rect, Style};
use vortex_view::input::{Event, MouseEventKind};
use vortex_view::screen::{Placement, Screen};
use vortex_view::{DocumentId, Editor};

use crate::compositor::{Component, Compositor, Context, EventResult};
use crate::live::Live;
use crate::ui::glide::Glide;

pub const ID: &str = "git-diff-view";

/// Unchanged lines kept visible above a hunk when jumping to it.
const HUNK_CONTEXT: usize = 3;

/// Word highlights are dropped when more than this fraction of a line pair changed: at that
/// point the whole line is different and highlighting every word is just noise.
const MAX_WORD_CHANGE_RATIO: f32 = 0.6;

/// One version of the file.
pub struct Side {
    title: String,
    /// The file this side is a version of, for `y`; `None` for a buffer without a file.
    path: Option<PathBuf>,
    text: String,
    /// Byte range of each line, without the line ending.
    lines: Vec<Range<usize>>,
    /// Syntax highlights of each line, as byte ranges relative to the start of the line.
    highlights: Vec<Vec<(Range<usize>, Style)>>,
}

impl Side {
    /// The side of a buffer without a file: `y` has no place to yank.
    pub fn without_file(mut self) -> Side {
        self.path = None;
        self
    }

    pub fn new(title: String, text: String, path: &Path, editor: &Editor) -> Side {
        let lines = line_ranges(&text);
        let highlights = highlight(
            &text,
            &lines,
            path,
            &editor.syn_loader.load(),
            &editor.theme,
        );
        Side {
            title,
            path: Some(path.to_owned()),
            text,
            lines,
            highlights,
        }
    }

    fn line(&self, line: usize) -> &str {
        &self.text[self.lines[line].clone()]
    }
}

/// `path` relative to the working directory, for messages.
fn relative(path: &Path) -> String {
    vortex_stdx::path::get_relative_path(path)
        .display()
        .to_string()
}

/// Both sides of a diff, built again after a change (see [`DiffView::with_rebuild`]).
pub struct Snapshot {
    pub left: Side,
    pub right: Side,
    /// The file Enter opens, if it exists.
    pub path: Option<PathBuf>,
    /// The index side of the file, for a diff that can stage.
    pub staging: Option<Staging>,
}

/// Builds the sides of the diff again, after the working tree changed or a hunk action.
pub type Rebuild = Box<dyn FnMut(&Editor) -> anyhow::Result<Snapshot>>;

/// What the hunk actions of a diff act on: the right side is the working tree (or a buffer).
pub struct Actions {
    pub target: Target,
    /// For a file of a git working tree, what staging needs. Without it there is no staging, and
    /// reverting goes back to the left side.
    pub staging: Option<Staging>,
}

/// What the right side of a diff that can be edited shows.
pub enum Target {
    /// A file of the working tree, or its buffer when it is open.
    File(PathBuf),
    /// A buffer without a file, diffed against its diff base (the `:practice` buffers).
    Buffer(DocumentId),
}

/// The git side of an uncommitted file.
#[derive(Clone)]
pub struct Staging {
    pub change: FileChange,
    /// Its version in the index, `None` when it isn't in the index (untracked).
    pub index: Option<String>,
    /// Whether HEAD has it (at its old path, for a rename).
    pub in_head: bool,
}

/// The files of an entry, see [`FileNav::files`].
pub type ListFiles = Rc<dyn Fn() -> Vec<(FileChange, bool)>>;
/// Builds the diff of another file of the entry, see [`FileNav::open`].
pub type OpenFile = Rc<dyn Fn(&mut Editor, &FileChange) -> anyhow::Result<DiffView>>;
/// Puts the cursor of the list on a file, see [`FileNav::select`]: the list is among the layers
/// set aside under the diff (see [`crate::compositor::find_layer`]).
pub type SelectFile = Rc<dyn Fn(&mut [Box<dyn Component>], &FileChange)>;
/// Tells the list the diff was closed, see [`FileNav::closed`].
pub type Closed = Rc<dyn Fn(&mut Compositor, &mut Context)>;

/// The other files of the entry a diff was opened from (the uncommitted changes, a commit or a
/// range), for `n`/`N` to go on to the next or previous file's hunks.
pub struct FileNav {
    /// The files of the entry in the order of its list, each with whether `n`/`N` skip it
    /// (lockfiles). Called when needed: the uncommitted changes follow the working tree.
    pub files: ListFiles,
    /// The file shown.
    pub current: FileChange,
    /// For the search to read the other files in the background; `None`: it stays in this one.
    /// Called when a search leaves the file, with what the open buffers have then.
    #[allow(clippy::type_complexity)]
    pub read: Option<Rc<dyn Fn(&Editor) -> ReadSides>>,
    /// The diff of another file of the entry.
    pub open: OpenFile,
    /// Puts the cursor of the list on a file, when `n`/`N` go to it.
    pub select: SelectFile,
    /// Called once the diff is closed (`q`, `Esc`...) and the list is shown again; not when it
    /// closes itself after deleting its file, whose message stays.
    pub closed: Option<Closed>,
}

/// How long lines wrap, as `editor.soft-wrap` says.
#[derive(Clone)]
pub struct Wrapping {
    pub enable: bool,
    pub max_wrap: u16,
    pub max_indent_retain: u16,
    pub indicator: Box<str>,
}

impl Default for Wrapping {
    fn default() -> Self {
        Self {
            enable: false,
            max_wrap: 20,
            max_indent_retain: 40,
            indicator: "↪ ".into(),
        }
    }
}

/// A question the next key answers.
enum Confirm {
    /// Deleting an untracked file: git can't bring it back.
    Delete(PathBuf),
}

pub struct DiffView {
    left: Side,
    right: Side,
    rows: Vec<Row>,
    hunks: Vec<usize>,
    /// The lines of each hunk, in the same order as `hunks`.
    line_hunks: Vec<LineHunk>,
    /// Whether each hunk is staged, for a diff that can stage; empty otherwise.
    states: Vec<HunkState>,
    /// The changed lines that the index has, `None` when it has others or can't be read.
    staged: Option<Lines>,
    /// The lines `v` selects.
    selection: Option<Selection>,
    /// What `/` looks for, until `esc`.
    search: Option<Search>,
    /// How many times a search looked in the other files.
    looks: usize,
    /// The digits typed before a key.
    count: Option<usize>,
    /// The line endings of both sides, when they changed.
    endings: Option<(Ending, Ending)>,
    /// File to open with Enter, if it still exists.
    path: Option<PathBuf>,
    tab_width: usize,
    /// Long lines wrap instead of scrolling sideways, like `editor.soft-wrap`.
    wrap: bool,
    wrapping: Wrapping,
    /// Columns of text on each side, from the last render.
    text_widths: (usize, usize),
    /// Width of the longest line of both sides.
    widest: usize,
    scroll: usize,
    /// Screen lines of the row at `scroll` scrolled out above the screen, when lines wrap. Lets a
    /// line taller than the screen be read whole.
    offset: usize,
    /// How the drawing catches up with a page scroll, from another `scroll` and `offset`.
    glide: Glide<(usize, usize)>,
    hscroll: usize,
    /// Screen lines of the diff, from the last render.
    height: usize,
    /// Rows of the diff that fit on screen, from the last render. Fewer than `height` when lines
    /// wrap.
    visible: usize,
    /// First key of a two key sequence (`]c` / `[c`, `gg`, `gh`...).
    pending: Option<char>,
    /// Index of the current hunk in `hunks`. Tracked explicitly because several hunks can map
    /// to the same scroll position (near the top or bottom, or when everything fits on screen).
    current: usize,
    /// Builds the sides again, after a hunk action or when `live` sees the working tree change.
    rebuild: Option<Rebuild>,
    live: Option<Live>,
    /// The layout shown: `rows` and `hunks` are its; `other` holds the other layout's.
    layout: Layout,
    other: (Vec<Row>, Vec<usize>),
    /// The layout `t` chose; `None`: the window's width chooses.
    forced: Option<Layout>,
    /// The lists it was opened from (pickers), set aside off the compositor until it closes.
    lists: Vec<Box<dyn Component>>,
    /// Whether its window has the focus, for the status row.
    focused: bool,
    /// Stage, unstage and revert.
    actions: Option<Actions>,
    /// The other files of the entry, for `n`/`N`.
    nav: Option<FileNav>,
    confirm: Option<Confirm>,
    /// The commits around the file, for `<` and `>` to open it as it was (see [`crate::past`]),
    /// with a directory of its repository.
    past: Option<(crate::past::Source, PathBuf)>,
}

impl DiffView {
    pub fn new(left: Side, right: Side, path: Option<PathBuf>, tab_width: usize) -> DiffView {
        let line_hunks = hunks_of(&left, &right, None);
        let (rows, hunks) = build_rows(&left.text, &right.text, &line_hunks);
        let endings = changed_endings(&left.text, &right.text);
        let other = stack_rows(&rows, &hunks);
        let scroll = hunks
            .first()
            .map_or(0, |hunk| hunk.saturating_sub(HUNK_CONTEXT));
        let tab_width = tab_width.max(1);
        let widest = widest(&left, &right, tab_width);
        DiffView {
            left,
            right,
            rows,
            hunks,
            line_hunks,
            states: Vec::new(),
            staged: None,
            selection: None,
            search: None,
            looks: 0,
            count: None,
            endings,
            path,
            tab_width,
            wrap: false,
            wrapping: Wrapping::default(),
            text_widths: (0, 0),
            widest,
            scroll,
            offset: 0,
            glide: Glide::default(),
            hscroll: 0,
            height: 0,
            visible: 0,
            pending: None,
            current: 0,
            rebuild: None,
            live: None,
            layout: Layout::SideBySide,
            other,
            forced: None,
            lists: Vec::new(),
            focused: true,
            actions: None,
            nav: None,
            confirm: None,
            past: None,
        }
    }

    /// Lets `<` and `>` open the file as it was before and after the change (see
    /// [`crate::past`]): around the commits `source` says, in the repository of `cwd`.
    pub fn with_past(mut self, source: crate::past::Source, cwd: PathBuf) -> DiffView {
        self.past = Some((source, cwd));
        self
    }

    /// Builds the sides again with `rebuild` after a hunk action.
    pub fn with_rebuild(
        mut self,
        rebuild: impl FnMut(&Editor) -> anyhow::Result<Snapshot> + 'static,
    ) -> DiffView {
        self.rebuild = Some(Box::new(rebuild));
        self
    }

    /// Builds the sides again whenever `live` sees the working tree change, keeping the lines on
    /// screen where they were. A diff that has no changes left stays open, empty. Needs
    /// [`DiffView::with_rebuild`].
    pub fn with_live(mut self, live: Live) -> DiffView {
        self.live = Some(live);
        self
    }

    /// Enables the hunk actions: revert, and stage and unstage with `actions.staging`.
    pub fn with_actions(mut self, actions: Actions) -> DiffView {
        // as the index says which line endings are part of the change
        let index = actions.staging.as_ref().and_then(|s| s.index.as_deref());
        let line_hunks = hunks_of(&self.left, &self.right, index);
        if line_hunks != self.line_hunks {
            let (rows, hunks) = build_rows(&self.left.text, &self.right.text, &line_hunks);
            self.other = stack_rows(&rows, &hunks);
            (self.rows, self.hunks, self.line_hunks) = (rows, hunks, line_hunks);
        }
        self.actions = Some(actions);
        self.update_states(None);
        self
    }

    /// Lets `n`/`N` go on to the other files of the entry.
    pub fn with_nav(mut self, nav: FileNav) -> DiffView {
        self.nav = Some(nav);
        self
    }

    /// Rebuilds a live diff if the working tree changed.
    fn refresh(&mut self, editor: &Editor) {
        if self.live.as_mut().is_some_and(Live::changed) {
            self.reload(editor);
        }
    }

    /// Builds the sides again. An error (the file became binary...) keeps the diff as it was.
    fn reload(&mut self, editor: &Editor) {
        self.reload_with(None, editor);
    }

    /// [`Self::reload`] after a hunk action, which left the `staged` lines in the index.
    fn reload_with(&mut self, staged: Option<Lines>, editor: &Editor) {
        let Some(rebuild) = &mut self.rebuild else {
            return;
        };
        match rebuild(editor) {
            Ok(snapshot) => self.replace_sides(snapshot, staged),
            Err(err) => log::debug!("diff view: {err}"),
        }
    }

    /// Shows new versions of both sides. The line at the top of the screen stays there (the same
    /// line number of the right side, or of the left side on a row without a right line), so
    /// does the horizontal scroll, and the current hunk is the one closest to it.
    fn replace_sides(&mut self, snapshot: Snapshot, staged: Option<Lines>) {
        let Snapshot {
            left,
            right,
            path,
            staging,
        } = snapshot;
        let top = self.rows.get(self.scroll).map(|row| (row.left, row.right));
        let index = match &staging {
            Some(staging) => staging.index.as_deref(),
            None => None,
        };
        let line_hunks = hunks_of(&left, &right, index);
        let (rows, hunks) = build_rows(&left.text, &right.text, &line_hunks);
        // the same lines: they stay selected
        if (&left.text, &right.text) != (&self.left.text, &self.right.text) {
            self.selection = None;
        }
        self.endings = changed_endings(&left.text, &right.text);
        let stacked = stack_rows(&rows, &hunks);
        let (rows, hunks, other) = match self.layout {
            Layout::SideBySide => (rows, hunks, stacked),
            Layout::Stacked => (stacked.0, stacked.1, (rows, hunks)),
        };
        self.other = other;
        self.widest = widest(&left, &right, self.tab_width);
        (
            self.left,
            self.right,
            self.rows,
            self.hunks,
            self.line_hunks,
            self.path,
        ) = (left, right, rows, hunks, line_hunks, path);
        if let Some(actions) = &mut self.actions {
            if staging.is_some() {
                actions.staging = staging;
            }
        }
        self.update_states(staged);
        let scroll = top
            .and_then(|(left, right)| match right {
                Some(right) => self.rows.iter().position(|row| row.right == Some(right)),
                None => self.rows.iter().position(|row| row.left == left),
            })
            .unwrap_or(self.scroll);
        self.search_again();
        self.set_position(scroll, self.offset);
        self.current = self.current.min(self.hunks.len().saturating_sub(1));
        self.follow_hunk();
    }

    /// Shows the sides in `layout`, keeping the line at the top of the screen and the current
    /// hunk.
    fn set_layout(&mut self, layout: Layout) {
        if layout == self.layout {
            return;
        }
        let top = self.rows.get(self.scroll).map(|row| (row.left, row.right));
        let (rows, hunks) = std::mem::take(&mut self.other);
        self.other = (
            std::mem::replace(&mut self.rows, rows),
            std::mem::replace(&mut self.hunks, hunks),
        );
        self.layout = layout;
        self.selection = None;
        self.search_again();
        let scroll = top
            .and_then(|(left, right)| match right {
                Some(right) => self.rows.iter().position(|row| row.right == Some(right)),
                None => self.rows.iter().position(|row| row.left == left),
            })
            .unwrap_or(0);
        self.offset = 0;
        self.hscroll = 0;
        self.scroll = scroll;
        self.set_position(scroll, 0);
    }

    /// The layout shown.
    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// Whether its window has the focus (its status row says so).
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Wraps long lines instead of scrolling them sideways, when `wrapping` is on.
    pub fn with_soft_wrap(mut self, wrapping: Wrapping) -> DiffView {
        self.wrap = wrapping.enable;
        self.wrapping = wrapping;
        self
    }

    /// Whether the two sides differ at all.
    pub fn has_changes(&self) -> bool {
        !self.hunks.is_empty() || self.endings.is_some()
    }
}

/// The hunks of two sides, with the `index` version of a diff that can stage.
fn hunks_of(left: &Side, right: &Side, index: Option<&str>) -> Vec<LineHunk> {
    let index = index.unwrap_or(&left.text);
    Change::new(&left.text, index, &right.text).hunks().to_vec()
}

impl DiffView {
    /// Shown again from history: reads its sides again.
    pub fn returned(&mut self, editor: &Editor) {
        self.reload(editor);
    }

    /// Its name as a screen: the buffer picker, history.
    fn name(&self) -> String {
        match &self.path {
            Some(path) => format!("diff {}", relative(path)),
            None => format!("diff {}", self.right.title),
        }
    }
}

/// Opens `diff` over the window for documents: the lists on the compositor (the pickers it is
/// opened from) wait under it until it closes.
pub fn open(compositor: &mut Compositor, editor: &mut Editor, mut diff: DiffView) {
    diff.lists = compositor.take_overlays();
    let screen = editor.add_screen(Screen::new(KIND, diff.name()).with_state(diff));
    editor.open_screen(screen, Placement::Cover);
}

/// The layout a diff's window shows, by its width and the configuration.
fn layout_for(diff: &DiffView, editor: &Editor, width: u16) -> Layout {
    diff.forced
        .unwrap_or_else(|| Layout::for_width(width, editor.config().diff.stack_below))
}

impl Component for DiffView {
    fn handle_event(&mut self, event: &Event, cx: &mut Context) -> EventResult {
        match event {
            Event::Key(key) => self.handle_key(key, cx),
            Event::Mouse(mouse) => {
                match mouse.kind {
                    MouseEventKind::ScrollDown => self.scroll_by(3),
                    MouseEventKind::ScrollUp => self.scroll_by(-3),
                    _ => {}
                }
                EventResult::Consumed(None)
            }
            Event::Paste(_) => EventResult::Consumed(None),
            Event::Resize(..) | Event::IdleTimeout | Event::FocusGained | Event::FocusLost => {
                EventResult::Ignored(None)
            }
        }
    }

    /// Draws the diff in its window's `area`: the titles on the first row, the status on the
    /// last one (the diff's status row), side by side or stacked by the width.
    fn render(&mut self, area: Rect, surface: &mut Surface, cx: &mut Context) {
        self.refresh(cx.editor);
        let layout = layout_for(self, cx.editor, area.width);
        self.set_layout(layout);
        let palette = Palette::new(&cx.editor.theme);
        surface.clear_with(area, palette.background);
        if area.height < 3 || area.width < 10 {
            return;
        }

        let footer_height = 1;
        // the titles, and what is said of the whole file
        let header_height = 1 + u16::from(self.endings.is_some() && area.height > 3);
        let body = Rect::new(
            area.x,
            area.y + header_height,
            area.width,
            area.height - header_height - footer_height,
        );
        let number_width = self
            .left
            .lines
            .len()
            .max(self.right.lines.len())
            .max(1)
            .to_string()
            .len();
        // the gutter: line number, a space, the sign and a space
        let text_width = |area: Rect| (area.width as usize).saturating_sub(number_width + 3);

        // stacked: one column, the staged mark in the first one
        let (left_area, right_area, separator_x) = match self.layout {
            Layout::SideBySide => {
                let half = (area.width - 1) / 2;
                let left_area = Rect::new(area.x, body.y, half, body.height);
                let separator_x = area.x + half;
                let right_area =
                    Rect::new(separator_x + 1, body.y, area.width - half - 1, body.height);
                (left_area, right_area, separator_x)
            }
            Layout::Stacked => {
                let column = Rect::new(area.x + 1, body.y, area.width - 1, body.height);
                (column, column, area.x)
            }
        };
        self.text_widths = (text_width(left_area), text_width(right_area));
        self.height = body.height as usize;
        // the widths may have changed, and the row heights with them
        self.set_position(self.scroll, self.offset);
        let first_height = self
            .rows
            .get(self.scroll)
            .map_or(1, |row| self.row_height(row));
        self.offset = self.offset.min(first_height - 1);
        // drawn from where a glide is, and back where it is after
        let rest = (self.scroll, self.offset);
        let mut glide = std::mem::take(&mut self.glide);
        let shown = glide.frame(rest, |rows| {
            let (scroll, offset, _) = self.stepped(rest, -rows);
            (scroll, offset)
        });
        self.glide = glide;
        (self.scroll, self.offset) = shown.unwrap_or(rest);
        self.hscroll = self.hscroll.min(self.max_hscroll());

        // header with the title of each side
        surface.set_style(Rect::new(area.x, area.y, area.width, 1), palette.title);
        match self.layout {
            Layout::SideBySide => {
                surface.set_stringn(
                    area.x + 1,
                    area.y,
                    &self.left.title,
                    left_area.width.saturating_sub(1) as usize,
                    palette.title,
                );
                surface.set_stringn(
                    right_area.x + 1,
                    area.y,
                    &self.right.title,
                    right_area.width.saturating_sub(1) as usize,
                    palette.title,
                );
            }
            Layout::Stacked => {
                let titles = format!("{} → {}", self.left.title, self.right.title);
                surface.set_stringn(
                    area.x + 1,
                    area.y,
                    &titles,
                    area.width.saturating_sub(1) as usize,
                    palette.title,
                );
            }
        }

        if let (Some((from, to)), 2) = (self.endings, header_height) {
            let note = format!("line endings changed: {from} -> {to}");
            let width = area.width.saturating_sub(1) as usize;
            surface.set_stringn(area.x + 1, area.y + 1, &note, width, palette.note);
        }

        let current_rows = self.current_rows();
        let selected = self.selection.map(|selection| selection.rows());
        let mut y = body.y;
        let mut visible = 0;
        for (i, row) in self.rows[self.scroll..].iter().enumerate() {
            if y >= body.bottom() {
                break;
            }
            let skip = if i == 0 { self.offset } else { 0 };
            let height = (self.row_height(row) - skip).min((body.bottom() - y) as usize) as u16;
            let is_current = current_rows.contains(&(self.scroll + i));
            let staged = self.staged_of(self.scroll + i, row);
            let (mark, mark_style) = match staged.mark {
                Some(HunkState::Staged) => ("┃", palette.staged),
                Some(HunkState::PartlyStaged) => ("╏", palette.partly_staged),
                _ if self.layout == Layout::Stacked => (" ", palette.separator),
                _ => ("│", palette.separator),
            };
            for y in y..y + height {
                surface.set_stringn(separator_x, y, mark, 1, mark_style);
            }
            match self.layout {
                Layout::SideBySide => {
                    self.render_cell(
                        surface,
                        left_area,
                        y,
                        skip,
                        height,
                        &self.left,
                        row.left,
                        row.kind,
                        &row.left_words,
                        true,
                        is_current,
                        staged.left,
                        number_width,
                        &palette,
                    );
                    self.render_cell(
                        surface,
                        right_area,
                        y,
                        skip,
                        height,
                        &self.right,
                        row.right,
                        row.kind,
                        &row.right_words,
                        false,
                        is_current,
                        staged.right,
                        number_width,
                        &palette,
                    );
                }
                Layout::Stacked => {
                    // one side per row: the old line of a removed one, else the new line
                    let (side, line, words, is_left) = match row.right {
                        Some(right) => (&self.right, Some(right), &row.right_words, false),
                        None => (&self.left, row.left, &row.left_words, true),
                    };
                    self.render_cell(
                        surface,
                        left_area,
                        y,
                        skip,
                        height,
                        side,
                        line,
                        row.kind,
                        words,
                        is_left,
                        is_current,
                        if is_left { staged.left } else { staged.right },
                        number_width,
                        &palette,
                    );
                }
            }
            if selected
                .as_ref()
                .is_some_and(|rows| rows.contains(&(self.scroll + i)))
            {
                let end = self.selection.is_some_and(|s| s.end == self.scroll + i);
                let style = if end {
                    palette.selected_end
                } else {
                    palette.selected
                };
                surface.set_style(Rect::new(area.x, y, area.width, height), style);
            }
            y += height;
            visible += 1;
        }
        self.visible = visible.max(1);
        (self.scroll, self.offset) = rest;
        if self.layout == Layout::SideBySide {
            for y in y..body.bottom() {
                surface.set_stringn(separator_x, y, "│", 1, palette.separator);
            }
        }

        // the status row: the position, or a question waiting for its answer
        let footer_y = area.bottom() - footer_height;
        let theme = &cx.editor.theme;
        let base = if self.focused {
            theme.get("ui.statusline")
        } else {
            theme.get("ui.statusline.inactive")
        };
        surface.set_style(Rect::new(area.x, footer_y, area.width, footer_height), base);
        let badge = if self.focused {
            theme.get_or("ui.statusline.normal", "ui.statusline")
        } else {
            base
        };
        let (x, _) = surface.set_stringn(area.x, footer_y, " DIFF ", area.width as usize, badge);
        let mut position = match self.hunks.len() {
            0 if self.endings.is_some() => "line endings".to_string(),
            0 => "no changes".to_string(),
            hunks => format!("hunk {}/{hunks}", self.current + 1),
        };
        match self.states.get(self.current) {
            Some(HunkState::Staged) => position.push_str(" staged"),
            Some(HunkState::PartlyStaged) => position.push_str(" partly staged"),
            _ => {}
        }
        if let Some(lines) = self.selected_lines() {
            let (added, removed) = lines.count();
            position.push_str(&format!(" · selected +{added} -{removed}"));
        }
        if let Some(search) = self.search_position() {
            position.push_str(&format!(" · {search}"));
        }
        if let Some((file, files)) = self.file_position() {
            position.push_str(&format!(" · file {file}/{files}"));
        }
        if self.layout == Layout::Stacked {
            position.push_str(" · stacked");
        }
        let (line, style) = match &self.confirm {
            Some(Confirm::Delete(path)) => (
                format!(" Delete untracked {}? (y/n)", relative(path)),
                base.patch(palette.warning),
            ),
            None => (format!(" {position}"), base),
        };
        surface.set_stringn(
            x,
            footer_y,
            &line,
            area.right().saturating_sub(x) as usize,
            style,
        );
    }

    fn cursor(&self, _area: Rect, _editor: &Editor) -> (Option<vortex_core::Position>, CursorKind) {
        (None, CursorKind::Hidden)
    }

    fn id(&self) -> Option<&'static str> {
        Some(ID)
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod test {
    use super::*;
    use crate::ui::diff_view::{
        render::layout,
        rows::{word_diff, RowKind},
    };
    use vortex_core::doc_formatter::TextFormat;
    use vortex_view::graphics::Color;

    /// The WCAG contrast ratio of two true colors.
    fn contrast(a: Color, b: Color) -> f64 {
        let luminance = |color: Color| {
            let Color::Rgb(r, g, b) = color else {
                panic!("expected a true color, found {color:?}")
            };
            let linear = |c: u8| {
                let c = c as f64 / 255.0;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// An added line gets a band of its own, staged or not, in every built-in theme: not the
    /// background, not a removed line's, and its text reads on it. In the mono theme, whose
    /// additions are white, this band is what tells them from untouched near-white code.
    #[test]
    fn an_added_line_has_a_band_its_text_reads_on() {
        let loader = vortex_view::theme::Loader::new(&[]);
        for &name in vortex_view::theme::VORTEX_THEMES {
            let theme = loader.load(name).unwrap();
            let palette = Palette::new(&theme);
            let background = palette.background.bg.unwrap();
            let text = palette.text.fg.unwrap();
            for (plus, minus) in [
                (&palette.plus, &palette.minus),
                (&palette.plus_staged, &palette.minus_staged),
            ] {
                let band = plus.line.bg.expect("an added line has a band");
                assert_ne!(band, background, "{name}");
                assert_ne!(Some(band), minus.line.bg, "{name}");
                let ratio = contrast(text, band);
                assert!(ratio >= 4.5, "{name}: text on an added line {ratio:.2}");
            }
        }
    }

    fn rows_of(before: &str, after: &str) -> (Vec<Row>, Vec<usize>) {
        build_rows(
            before,
            after,
            &vortex_vcs::staging::line_hunks(before, after),
        )
    }

    fn kinds(rows: &[Row]) -> Vec<(RowKind, Option<usize>, Option<usize>)> {
        rows.iter()
            .map(|row| (row.kind, row.left, row.right))
            .collect()
    }

    fn format(wrap: Option<usize>) -> TextFormat {
        TextFormat {
            soft_wrap: wrap.is_some(),
            tab_width: 4,
            viewport_width: wrap.unwrap_or(0) as u16,
            wrap_indicator: "↪ ".into(),
            ..TextFormat::default()
        }
    }

    fn positions(line: &str, wrap: Option<usize>) -> Vec<(String, usize, usize)> {
        let mut cells = Vec::new();
        layout(line, &format(wrap), |_, symbol, _, row, col| {
            cells.push((symbol.to_string(), row, col));
            true
        });
        cells
    }

    #[test]
    fn wraps_long_lines() {
        assert_eq!(
            layout("abcdefg", &format(Some(3)), |_, _, _, _, _| true),
            (3, 1)
        );
        assert_eq!(
            layout("abcdefg", &format(None), |_, _, _, _, _| true),
            (1, 7)
        );
        assert_eq!(layout("", &format(Some(3)), |_, _, _, _, _| true), (1, 0));
        // A wide character that doesn't fit goes to the next line whole.
        assert_eq!(
            positions("ab日", Some(3)),
            [("a".into(), 0, 0), ("b".into(), 0, 1), ("日".into(), 1, 0)]
        );
        // Tabs reach the next tab stop, and start over after a wrap.
        assert_eq!(
            positions("a\tb\t", Some(5)),
            [
                ("a".into(), 0, 0),
                ("   ".into(), 0, 1),
                ("b".into(), 0, 4),
                ("    ".into(), 1, 0)
            ]
        );
    }

    #[test]
    fn long_lines_break_between_words() {
        let line = "  let some = value_of(other);";
        let mut screen = vec![String::new(); 3];
        let format = format(Some(16));
        let (rows, _) = layout(line, &format, |byte, symbol, _, row, col| {
            // the indentation that is kept is left blank
            while screen[row].chars().count() < col {
                screen[row].push(' ');
            }
            assert_eq!(byte.is_none(), row > 0 && col < 4, "{symbol:?} {col}");
            screen[row] += symbol;
            true
        });
        assert_eq!(rows, 3, "{screen:?}");
        assert_eq!(screen, ["  let some = ", "  ↪ value_of(", "  ↪ other);"]);
    }

    #[test]
    fn wrapped_rows_take_several_lines() {
        let editor_less_side = |text: &str| Side {
            title: String::new(),
            path: None,
            lines: line_ranges(text),
            highlights: vec![Vec::new(); line_ranges(text).len()],
            text: text.to_string(),
        };
        let before = "short\nshort\nshort\n";
        let after = "short\na much longer line\nshort\n";
        let mut view = DiffView::new(editor_less_side(before), editor_less_side(after), None, 4)
            .with_soft_wrap(Wrapping {
                enable: true,
                ..Wrapping::default()
            });
        view.text_widths = (6, 6);
        view.height = 3;
        let heights: Vec<usize> = view.rows.iter().map(|row| view.row_height(row)).collect();
        // The changed line is paired with the one it replaced.
        assert_eq!(heights, [1, 3, 1]);
        // The last 3 lines: the last 2 of row 1, and row 2.
        assert_eq!(view.max_position(), (1, 1));
        // Scrolling goes through the lines of a wrapped row, and stops at the end.
        view.scroll_to(0);
        view.scroll_by(1);
        assert_eq!((view.scroll, view.offset), (1, 0));
        view.scroll_by(5);
        assert_eq!((view.scroll, view.offset), (1, 1));
        view.scroll_by(-1);
        assert_eq!((view.scroll, view.offset), (1, 0));
        view.scroll_by(-1);
        assert_eq!((view.scroll, view.offset), (0, 0));
        view.scroll_to(usize::MAX);
        assert_eq!((view.scroll, view.offset), (1, 1));
        view.wrap = false;
        assert_eq!(view.max_position(), (0, 0));
        assert_eq!(view.max_hscroll(), "a much longer line".len() - 6);
    }

    #[test]
    fn splits_lines_like_imara() {
        assert_eq!(line_ranges("a\nbc\r\nd"), [0..1, 2..4, 6..7]);
        assert_eq!(line_ranges("a\n"), [0..1]);
        assert!(line_ranges("").is_empty());
    }

    #[test]
    fn aligns_rows() {
        use RowKind::*;
        let before = "fn main() {\n    let x = 1;\n    println!(x);\n}\n";
        let after = "fn main() {\n    let x = 2;\n    let y = 3;\n    println!(x);\n}\n";
        let (rows, hunks) = rows_of(before, after);
        assert_eq!(
            kinds(&rows),
            [
                (Equal, Some(0), Some(0)),
                (Changed, Some(1), Some(1)),
                (Added, None, Some(2)),
                (Equal, Some(2), Some(3)),
                (Equal, Some(3), Some(4)),
            ]
        );
        assert_eq!(hunks, [1]);
        // only the number changed
        assert_eq!(rows[1].left_words, [12..13]);
        assert_eq!(rows[1].right_words, [12..13]);
    }

    #[test]
    fn handles_new_and_deleted_files() {
        let (rows, hunks) = rows_of("", "a\nb\n");
        assert_eq!(
            kinds(&rows),
            [
                (RowKind::Added, None, Some(0)),
                (RowKind::Added, None, Some(1))
            ]
        );
        assert_eq!(hunks, [0]);

        let (rows, _) = rows_of("a\n", "");
        assert_eq!(kinds(&rows), [(RowKind::Removed, Some(0), None)]);

        let (rows, hunks) = rows_of("same\n", "same\n");
        assert_eq!(kinds(&rows), [(RowKind::Equal, Some(0), Some(0))]);
        assert!(hunks.is_empty());
    }

    #[test]
    fn word_diff_skips_completely_different_lines() {
        assert_eq!(word_diff("let a = 1;", "return foo;"), (vec![], vec![]));
        assert_eq!(word_diff("foo(bar)", "foo(baz)"), (vec![4..7], vec![4..7]));
    }
}
