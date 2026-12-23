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
//! (see `commands/hunks.rs`), and the diffs opened from a list of files (the uncommitted changes,
//! a commit, a range) go on to the next file with `n`/`N`.

mod input;
mod render;
mod rows;
pub mod screen;
mod scroll;

use self::{
    render::{highlight, Palette},
    rows::{build_rows, line_ranges, stack_rows, widest, Layout, Row},
};
pub(crate) use render::blend;
pub use screen::KIND;

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tui::buffer::Buffer as Surface;
use vortex_vcs::staging::{self, HunkState, LineHunk};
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
    /// The diff of another file of the entry.
    pub open: OpenFile,
    /// Puts the cursor of the list on a file, when `n`/`N` go to it.
    pub select: SelectFile,
    /// Called once the diff is closed (`q`, `Esc`...) and the list is shown again; not when it
    /// closes itself after deleting its file, whose message stays.
    pub closed: Option<Closed>,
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
    /// File to open with Enter, if it still exists.
    path: Option<PathBuf>,
    tab_width: usize,
    /// Long lines wrap instead of scrolling sideways, like `editor.soft-wrap`.
    wrap: bool,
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
        let (rows, hunks, line_hunks) = build_rows(&left.text, &right.text);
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
            path,
            tab_width,
            wrap: false,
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
        self.actions = Some(actions);
        self.update_states();
        self
    }

    /// Lets `n`/`N` go on to the other files of the entry.
    pub fn with_nav(mut self, nav: FileNav) -> DiffView {
        self.nav = Some(nav);
        self
    }

    /// Whether each hunk is staged, from the index version of the file.
    fn update_states(&mut self) {
        self.states = match self.actions.as_ref().and_then(|a| a.staging.as_ref()) {
            Some(staging) => staging::hunk_states(
                &self.left.text,
                staging.index.as_deref().unwrap_or(""),
                &self.right.text,
                &self.line_hunks,
            ),
            None => Vec::new(),
        };
    }

    /// Rebuilds a live diff if the working tree changed.
    fn refresh(&mut self, editor: &Editor) {
        if self.live.as_mut().is_some_and(Live::changed) {
            self.reload(editor);
        }
    }

    /// Builds the sides again. An error (the file became binary...) keeps the diff as it was.
    fn reload(&mut self, editor: &Editor) {
        let Some(rebuild) = &mut self.rebuild else {
            return;
        };
        match rebuild(editor) {
            Ok(snapshot) => self.replace_sides(snapshot),
            Err(err) => log::debug!("diff view: {err}"),
        }
    }

    /// Shows new versions of both sides. The line at the top of the screen stays there (the same
    /// line number of the right side, or of the left side on a row without a right line), so
    /// does the horizontal scroll, and the current hunk is the one closest to it.
    fn replace_sides(&mut self, snapshot: Snapshot) {
        let Snapshot {
            left,
            right,
            path,
            staging,
        } = snapshot;
        let top = self.rows.get(self.scroll).map(|row| (row.left, row.right));
        let (rows, hunks, line_hunks) = build_rows(&left.text, &right.text);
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
        self.update_states();
        let scroll = top
            .and_then(|(left, right)| match right {
                Some(right) => self.rows.iter().position(|row| row.right == Some(right)),
                None => self.rows.iter().position(|row| row.left == left),
            })
            .unwrap_or(self.scroll);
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

    /// Wraps long lines instead of scrolling them sideways.
    pub fn with_soft_wrap(mut self, wrap: bool) -> DiffView {
        self.wrap = wrap;
        self
    }

    /// Whether the two sides differ at all.
    pub fn has_changes(&self) -> bool {
        !self.hunks.is_empty()
    }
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
            Event::Key(key) => self.handle_key(key, cx.editor),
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
        let body = Rect::new(
            area.x,
            area.y + 1,
            area.width,
            area.height - 1 - footer_height,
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

        let current_rows = self.current_rows();
        let mut y = body.y;
        let mut visible = 0;
        for (i, row) in self.rows[self.scroll..].iter().enumerate() {
            if y >= body.bottom() {
                break;
            }
            let skip = if i == 0 { self.offset } else { 0 };
            let height = (self.row_height(row) - skip).min((body.bottom() - y) as usize) as u16;
            let is_current = current_rows.contains(&(self.scroll + i));
            let state = self
                .hunk_of_row(self.scroll + i)
                .and_then(|hunk| self.states.get(hunk).copied());
            let staged = state == Some(HunkState::Staged);
            let (mark, mark_style) = match state {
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
                        staged,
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
                        staged,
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
                        staged,
                        number_width,
                        &palette,
                    );
                }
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
            0 => "no changes".to_string(),
            hunks => format!("hunk {}/{hunks}", self.current + 1),
        };
        match self.states.get(self.current) {
            Some(HunkState::Staged) => position.push_str(" staged"),
            Some(HunkState::PartlyStaged) => position.push_str(" partly staged"),
            _ => {}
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

    fn kinds(rows: &[Row]) -> Vec<(RowKind, Option<usize>, Option<usize>)> {
        rows.iter()
            .map(|row| (row.kind, row.left, row.right))
            .collect()
    }

    fn positions(line: &str, wrap: Option<usize>) -> Vec<(String, usize, usize)> {
        let mut cells = Vec::new();
        layout(line, 4, wrap, |_, symbol, _, row, col| {
            cells.push((symbol.to_string(), row, col));
            true
        });
        cells
    }

    #[test]
    fn wraps_long_lines() {
        assert_eq!(layout("abcdefg", 4, Some(3), |_, _, _, _, _| true), (3, 1));
        assert_eq!(layout("abcdefg", 4, None, |_, _, _, _, _| true), (1, 7));
        assert_eq!(layout("", 4, Some(3), |_, _, _, _, _| true), (1, 0));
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
            .with_soft_wrap(true);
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
        let (rows, hunks, _) = build_rows(before, after);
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
        let (rows, hunks, _) = build_rows("", "a\nb\n");
        assert_eq!(
            kinds(&rows),
            [
                (RowKind::Added, None, Some(0)),
                (RowKind::Added, None, Some(1))
            ]
        );
        assert_eq!(hunks, [0]);

        let (rows, _, _) = build_rows("a\n", "");
        assert_eq!(kinds(&rows), [(RowKind::Removed, Some(0), None)]);

        let (rows, hunks, _) = build_rows("same\n", "same\n");
        assert_eq!(kinds(&rows), [(RowKind::Equal, Some(0), Some(0))]);
        assert!(hunks.is_empty());
    }

    #[test]
    fn word_diff_skips_completely_different_lines() {
        assert_eq!(word_diff("let a = 1;", "return foo;"), (vec![], vec![]));
        assert_eq!(word_diff("foo(bar)", "foo(baz)"), (vec![4..7], vec![4..7]));
    }
}
