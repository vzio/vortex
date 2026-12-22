//! A side by side diff between the HEAD version of a file (left) and its current contents
//! (right). Changed lines are aligned, with filler rows where one side has no line. In a window
//! narrower than `[editor.diff] stack-below` the sides are stacked instead (unified: the old lines
//! of a hunk above the new ones), and `t` switches the layout by hand.
//!
//! It is a screen (this fork, see `vortex_view::screen`): it covers the window it is opened in,
//! and the lists it is opened from wait, off the compositor, until it closes (`q`, `Esc`), when
//! they come back; `Enter` opens the file in the window instead.
//!
//! The text is read-only, but a diff of the working tree can stage, unstage and revert its hunks
//! (see `commands/hunks.rs`), and the diffs opened from a list of files (the uncommitted changes,
//! a commit, a range) go on to the next file with `n`/`N`.

pub mod screen;

pub use screen::KIND;

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use imara_diff::{Algorithm, Diff, InternedInput};
use tui::buffer::Buffer as Surface;
use vortex_core::syntax::{self, HighlightEvent};
use vortex_core::unicode::width::UnicodeWidthChar;
use vortex_core::{RopeSlice, Selection, Syntax};
use vortex_vcs::staging::{self, HunkState, LineHunk};
use vortex_vcs::FileChange;
use vortex_view::editor::Action;
use vortex_view::graphics::{Color, CursorKind, Modifier, Rect, Style};
use vortex_view::input::{Event, KeyEvent, MouseEventKind};
use vortex_view::keyboard::{KeyCode, KeyModifiers};
use vortex_view::screen::{Placement, Screen};
use vortex_view::{align_view, current, Align, DocumentId, Editor, Theme};

use crate::commands::hunks;
use crate::compositor::{Component, Compositor, Context, EventResult};
use crate::live::Live;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    Equal,
    /// A removed line paired with the added line that replaced it.
    Changed,
    Removed,
    Added,
}

#[derive(Debug, PartialEq, Eq)]
struct Row {
    kind: RowKind,
    left: Option<usize>,
    right: Option<usize>,
    /// Changed byte ranges within the lines of a `Changed` row.
    left_words: Vec<Range<usize>>,
    right_words: Vec<Range<usize>>,
}

impl Row {
    fn new(kind: RowKind, left: Option<usize>, right: Option<usize>) -> Row {
        Row {
            kind,
            left,
            right,
            left_words: Vec::new(),
            right_words: Vec::new(),
        }
    }
}

/// The width of the longest line of both sides, for horizontal scrolling.
fn widest(left: &Side, right: &Side, tab_width: usize) -> usize {
    [left, right]
        .into_iter()
        .flat_map(|side| (0..side.lines.len()).map(move |line| side.line(line)))
        .map(|line| layout(line, tab_width, None, |_, _, _, _, _| true).1)
        .max()
        .unwrap_or(0)
}

/// `path` relative to the working directory, for messages.
fn relative(path: &Path) -> String {
    vortex_stdx::path::get_relative_path(path)
        .display()
        .to_string()
}

/// Splits `text` like imara-diff's line tokenizer does, returning each line without its ending.
fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut start = 0;
    text.split_inclusive('\n')
        .map(|line| {
            let content = line.strip_suffix('\n').unwrap_or(line);
            let content = content.strip_suffix('\r').unwrap_or(content);
            let range = start..start + content.len();
            start += line.len();
            range
        })
        .collect()
}

/// Aligns the lines of `before` and `after`, returning the rows, the first row of each hunk and
/// the lines of each hunk (the hunks the staging functions of `vortex_vcs` work with).
/// The rows of the stacked layout from the side by side `rows` and the start of each hunk
/// among them: unchanged lines once, and each hunk's old lines above its new ones, one side per
/// row. Returns the rows and the start of each hunk among them (the same hunks, in the same
/// order).
fn stack_rows(rows: &[Row], hunks: &[usize]) -> (Vec<Row>, Vec<usize>) {
    let mut stacked = Vec::with_capacity(rows.len() + rows.len() / 4);
    let mut starts = Vec::with_capacity(hunks.len());
    let mut i = 0;
    while i < rows.len() {
        if rows[i].kind == RowKind::Equal {
            stacked.push(Row::new(RowKind::Equal, rows[i].left, rows[i].right));
            i += 1;
            continue;
        }
        let end = rows[i..]
            .iter()
            .position(|row| row.kind == RowKind::Equal)
            .map_or(rows.len(), |len| i + len);
        if hunks.binary_search(&i).is_ok() || starts.is_empty() {
            starts.push(stacked.len());
        }
        for row in &rows[i..end] {
            if let Some(left) = row.left {
                let mut removed = Row::new(RowKind::Removed, Some(left), None);
                removed.left_words = row.left_words.clone();
                stacked.push(removed);
            }
        }
        for row in &rows[i..end] {
            if let Some(right) = row.right {
                let mut added = Row::new(RowKind::Added, None, Some(right));
                added.right_words = row.right_words.clone();
                stacked.push(added);
            }
        }
        i = end;
    }
    starts.truncate(hunks.len());
    (stacked, starts)
}

/// How the two sides are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// The old version on the left, the new one on the right, lines aligned.
    SideBySide,
    /// One column: the unchanged lines once, each hunk's old lines above its new ones.
    Stacked,
}

impl Layout {
    /// The layout for a window `width` columns wide: stacked below `stack_below` (0: never).
    pub fn for_width(width: u16, stack_below: u16) -> Layout {
        if width < stack_below {
            Layout::Stacked
        } else {
            Layout::SideBySide
        }
    }

    fn other(self) -> Layout {
        match self {
            Layout::SideBySide => Layout::Stacked,
            Layout::Stacked => Layout::SideBySide,
        }
    }
}

fn build_rows(before: &str, after: &str) -> (Vec<Row>, Vec<usize>, Vec<LineHunk>) {
    let before_lines = line_ranges(before);
    let after_lines = line_ranges(after);
    let line_hunks = staging::line_hunks(before, after);

    let mut rows = Vec::new();
    let mut hunks = Vec::new();
    let (mut b, mut a) = (0, 0);
    for hunk in &line_hunks {
        let (before_start, before_end) = (hunk.before.start as usize, hunk.before.end as usize);
        let (after_start, after_end) = (hunk.after.start as usize, hunk.after.end as usize);
        while b < before_start && a < after_start {
            rows.push(Row::new(RowKind::Equal, Some(b), Some(a)));
            b += 1;
            a += 1;
        }

        hunks.push(rows.len());
        let removed = before_end - before_start;
        let added = after_end - after_start;
        let paired = removed.min(added);
        for i in 0..paired {
            let (left, right) = (before_start + i, after_start + i);
            let (left_words, right_words) = word_diff(
                &before[before_lines[left].clone()],
                &after[after_lines[right].clone()],
            );
            rows.push(Row {
                kind: RowKind::Changed,
                left: Some(left),
                right: Some(right),
                left_words,
                right_words,
            });
        }
        for line in before_start + paired..before_end {
            rows.push(Row::new(RowKind::Removed, Some(line), None));
        }
        for line in after_start + paired..after_end {
            rows.push(Row::new(RowKind::Added, None, Some(line)));
        }
        b = before_end;
        a = after_end;
    }
    while b < before_lines.len() || a < after_lines.len() {
        let left = (b < before_lines.len()).then_some(b);
        let right = (a < after_lines.len()).then_some(a);
        rows.push(Row::new(RowKind::Equal, left, right));
        b += 1;
        a += 1;
    }
    (rows, hunks, line_hunks)
}

/// Splits a line into words, runs of whitespace and single punctuation characters.
fn word_tokens(line: &str) -> Vec<Range<usize>> {
    #[derive(PartialEq)]
    enum Class {
        Word,
        Space,
        Other,
    }
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            Class::Word
        } else if c.is_whitespace() {
            Class::Space
        } else {
            Class::Other
        }
    };

    let mut tokens: Vec<Range<usize>> = Vec::new();
    let mut previous = None;
    for (i, c) in line.char_indices() {
        let current = class(c);
        let extends = current != Class::Other && previous.as_ref() == Some(&current);
        match tokens.last_mut() {
            Some(last) if extends => last.end = i + c.len_utf8(),
            _ => tokens.push(i..i + c.len_utf8()),
        }
        previous = Some(current);
    }
    tokens
}

/// Returns the changed byte ranges of `left` and `right`, compared word by word.
fn word_diff(left: &str, right: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let left_tokens = word_tokens(left);
    let right_tokens = word_tokens(right);
    let mut input = InternedInput::default();
    input.update_before(left_tokens.iter().map(|range| &left[range.clone()]));
    input.update_after(right_tokens.iter().map(|range| &right[range.clone()]));
    // the histogram heuristic does not work well for short, repetitive tokens
    let mut diff = Diff::compute(Algorithm::Myers, &input);
    diff.postprocess_no_heuristic(&input);

    let mut left_words = Vec::new();
    let mut right_words = Vec::new();
    for hunk in diff.hunks() {
        if !hunk.before.is_empty() {
            left_words.push(
                left_tokens[hunk.before.start as usize].start
                    ..left_tokens[hunk.before.end as usize - 1].end,
            );
        }
        if !hunk.after.is_empty() {
            right_words.push(
                right_tokens[hunk.after.start as usize].start
                    ..right_tokens[hunk.after.end as usize - 1].end,
            );
        }
    }

    let changed: usize = left_words.iter().chain(&right_words).map(Range::len).sum();
    let total = left.len() + right.len();
    if total == 0 || changed as f32 > total as f32 * MAX_WORD_CHANGE_RATIO {
        return (Vec::new(), Vec::new());
    }
    (left_words, right_words)
}

/// Syntax highlights each line of `text`, using the language of `path`.
fn highlight(
    text: &str,
    lines: &[Range<usize>],
    path: &Path,
    loader: &syntax::Loader,
    theme: &Theme,
) -> Vec<Vec<(Range<usize>, Style)>> {
    let mut result = vec![Vec::new(); lines.len()];
    let slice = RopeSlice::from(text);
    let Some(syntax) = loader
        .language_for_filename(path)
        .or_else(|| loader.language_for_shebang(slice))
        .and_then(|language| Syntax::new(slice, language, loader).ok())
    else {
        return result;
    };

    let mut highlighter = syntax.highlighter(slice, loader, ..);
    let mut stack = Vec::new();
    let len = text.len() as u32;
    let mut pos = 0;
    let mut line = 0;
    while pos < len {
        if pos == highlighter.next_event_offset() {
            let (event, highlights) = highlighter.advance();
            if event == HighlightEvent::Refresh {
                stack.clear();
            }
            stack.extend(highlights);
        }
        let start = pos;
        pos = highlighter.next_event_offset().min(len);
        if pos < start {
            log::error!(
                "diff view: highlighter moved backwards in {}",
                path.display()
            );
            break;
        }
        if pos == start || stack.is_empty() {
            continue;
        }

        let style = stack.iter().fold(Style::default(), |acc, highlight| {
            acc.patch(theme.highlight(*highlight))
        });
        let (start, end) = (start as usize, pos as usize);
        while line + 1 < lines.len() && lines[line + 1].start <= start {
            line += 1;
        }
        let mut current = line;
        while current < lines.len() && lines[current].start < end {
            let range = &lines[current];
            let overlap = start.max(range.start)..end.min(range.end);
            if !overlap.is_empty() {
                result[current].push((
                    overlap.start - range.start..overlap.end - range.start,
                    style,
                ));
            }
            current += 1;
        }
    }
    result
}

/// Mixes `color` over `background`, if both are true colors.
pub(crate) fn blend(background: Option<Color>, color: Option<Color>, alpha: f32) -> Option<Color> {
    match (background?, color?) {
        (Color::Rgb(br, bg, bb), Color::Rgb(r, g, b)) => {
            let mix = |back: u8, front: u8| {
                (back as f32 + (front as f32 - back as f32) * alpha).round() as u8
            };
            Some(Color::Rgb(mix(br, r), mix(bg, g), mix(bb, b)))
        }
        _ => None,
    }
}

struct Palette {
    background: Style,
    text: Style,
    line_number: Style,
    filler: Style,
    separator: Style,
    title: Style,
    /// Line, word and sign styles for removed lines (left) and added lines (right).
    minus: ChangeStyle,
    plus: ChangeStyle,
    /// The same, quieter, for the hunks that are staged.
    minus_staged: ChangeStyle,
    plus_staged: ChangeStyle,
    /// The marks on the separator next to staged and partly staged hunks.
    staged: Style,
    partly_staged: Style,
    warning: Style,
}

struct ChangeStyle {
    line: Style,
    word: Style,
    sign: Style,
}

impl ChangeStyle {
    /// `alpha` is how much of the color of the change the background of a line takes.
    fn new(theme: &Theme, scope: &str, background: Option<Color>, alpha: f32) -> ChangeStyle {
        let color = theme.get(scope).fg;
        let sign = Style::default().fg(color.unwrap_or(Color::Reset));
        match (
            blend(background, color, alpha),
            blend(background, color, alpha * 8.0 / 3.0),
        ) {
            (Some(line), Some(word)) => ChangeStyle {
                line: Style::default().bg(line),
                word: Style::default().bg(word),
                sign,
            },
            // without true colors there is nothing to blend: color the text instead
            _ => ChangeStyle {
                line: Style::default(),
                word: sign.add_modifier(Modifier::REVERSED),
                sign,
            },
        }
    }
}

impl Palette {
    fn new(theme: &Theme) -> Palette {
        let background = theme.get("ui.background");
        Palette {
            background,
            text: theme.get("ui.text"),
            line_number: theme.get("ui.linenr"),
            filler: theme.get("ui.virtual.whitespace"),
            separator: theme.get("ui.window"),
            title: theme.get("ui.statusline").add_modifier(Modifier::BOLD),
            minus: ChangeStyle::new(theme, "diff.minus", background.bg, 0.15),
            plus: ChangeStyle::new(theme, "diff.plus", background.bg, 0.15),
            minus_staged: ChangeStyle::new(theme, "diff.minus", background.bg, 0.06),
            plus_staged: ChangeStyle::new(theme, "diff.plus", background.bg, 0.06),
            staged: Style::default()
                .fg(theme.get("diff.plus").fg.unwrap_or(Color::Reset))
                .add_modifier(Modifier::BOLD),
            partly_staged: Style::default()
                .fg(theme.get("diff.delta").fg.unwrap_or(Color::Reset))
                .add_modifier(Modifier::BOLD),
            warning: theme.get("warning"),
        }
    }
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
    /// The commits around the file, for `<` and `>` to open it as it was (this fork, see
    /// [`crate::past`]), with a directory of its repository.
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

    /// `<`, `>`: the file as it was before or after the change, at the current hunk, over the
    /// diff's window; the diff waits, set aside, until it closes.
    fn open_past(&self, side: crate::past::Side, editor: &mut Editor) -> EventResult {
        let Some((source, cwd)) = self.past.clone() else {
            editor.set_error("This diff isn't of a file in git: it has no other versions");
            return EventResult::Consumed(None);
        };
        let place = match self.line_hunks.get(self.current) {
            Some(hunk) => crate::past::Place::Hunk {
                before: hunk.before.start,
                after: hunk.after.start,
            },
            None => crate::past::Place::FirstHunk,
        };
        let view = editor.tree.focus;
        let request = crate::past::Request {
            cwd,
            source,
            side,
            place,
        };
        EventResult::Consumed(Some(Box::new(move |compositor: &mut Compositor, cx| {
            crate::past::open(
                cx.editor,
                compositor,
                request,
                crate::past::From::Diff(view),
            );
        })))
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

    /// The last scroll position, `scroll` and `offset`: the one that shows the end of the diff at
    /// the bottom of the screen.
    fn max_position(&self) -> (usize, usize) {
        let height = self.height.max(1);
        if !self.wrap {
            return (self.rows.len().saturating_sub(height), 0);
        }
        let mut lines = 0;
        for (index, row) in self.rows.iter().enumerate().rev() {
            lines += self.row_height(row);
            if lines > height {
                return (index, lines - height);
            }
        }
        (0, 0)
    }

    /// Sets the scroll position, no further than `max_position`.
    fn set_position(&mut self, scroll: usize, offset: usize) {
        (self.scroll, self.offset) = (scroll, offset).min(self.max_position());
    }

    /// Screen lines taken by `row`: more than one when one of its lines wraps.
    fn row_height(&self, row: &Row) -> usize {
        let (left_width, right_width) = self.text_widths;
        if !self.wrap || left_width == 0 || right_width == 0 {
            return 1;
        }
        let height = |side: &Side, line: Option<usize>, width: usize| {
            line.map_or(1, |line| {
                layout(
                    side.line(line),
                    self.tab_width,
                    Some(width),
                    |_, _, _, _, _| true,
                )
                .0
            })
        };
        height(&self.left, row.left, left_width).max(height(&self.right, row.right, right_width))
    }

    /// The sideways scroll that shows the end of the longest line.
    fn max_hscroll(&self) -> usize {
        let (left_width, right_width) = self.text_widths;
        self.widest.saturating_sub(left_width.min(right_width))
    }

    /// Scrolls by `delta` rows, or by screen lines when lines wrap.
    fn scroll_by(&mut self, delta: isize) {
        if !self.wrap {
            self.scroll_to(self.scroll.saturating_add_signed(delta));
            return;
        }
        let max = self.max_position();
        for _ in 0..delta.unsigned_abs() {
            if delta > 0 {
                if (self.scroll, self.offset) >= max {
                    break;
                }
                if self.offset + 1 < self.row_height(&self.rows[self.scroll]) {
                    self.offset += 1;
                } else {
                    self.scroll += 1;
                    self.offset = 0;
                }
            } else if self.offset > 0 {
                self.offset -= 1;
            } else if self.scroll > 0 {
                self.scroll -= 1;
                self.offset = self.row_height(&self.rows[self.scroll]) - 1;
            } else {
                break;
            }
        }
        self.follow_hunk();
    }

    fn scroll_to(&mut self, scroll: usize) {
        self.set_position(scroll, 0);
        self.follow_hunk();
    }

    /// Keeps the current hunk, unless it went out of view: then the first hunk in view (or the
    /// closest one) becomes the current one.
    fn follow_hunk(&mut self) {
        let in_view = |hunk: usize| hunk >= self.scroll && hunk < self.scroll + self.visible;
        if self
            .hunks
            .get(self.current)
            .is_some_and(|&hunk| in_view(hunk))
        {
            return;
        }
        self.current = match self.hunks.iter().position(|&hunk| hunk >= self.scroll) {
            Some(index) => index,
            None => self.hunks.len().saturating_sub(1),
        };
    }

    /// Makes hunk `index` the current one, and scrolls to it.
    fn go_to_hunk(&mut self, index: usize) {
        self.current = index.min(self.hunks.len().saturating_sub(1));
        if let Some(&hunk) = self.hunks.get(self.current) {
            self.set_position(hunk.saturating_sub(HUNK_CONTEXT), 0);
        }
    }

    /// Makes the hunk at `line` of the right side (from 0) the current one, or the first hunk
    /// after it, or the last hunk.
    pub fn go_to_line(&mut self, line: u32) {
        let index = self
            .line_hunks
            .iter()
            .position(|hunk| hunk.after.end > line || hunk.after.start >= line)
            .unwrap_or(usize::MAX);
        self.go_to_hunk(index);
    }

    /// Makes the first hunk that touches `lines` of the right side (from 0) the current one
    /// (see [`vortex_vcs::line_history::touches`]), or else the hunk at the first of them.
    pub fn go_to_lines(&mut self, lines: &[std::ops::Range<u32>]) {
        // no lines (the file history): the first hunk
        if lines.is_empty() && !self.line_hunks.is_empty() {
            return self.go_to_hunk(0);
        }
        let touching = vortex_vcs::line_history::touching(&self.line_hunks, lines).next();
        match touching.and_then(|hunk| self.line_hunks.iter().position(|h| h == hunk)) {
            Some(index) => self.go_to_hunk(index),
            None => self.go_to_line(lines.first().map_or(0, |lines| lines.start)),
        }
    }

    /// `n`/`N`: the next or previous hunk. Past the last or first one, the first hunk of the next
    /// file of the entry or the last hunk of the previous one, around the ends of the entry.
    fn step_hunk(&mut self, forward: bool, editor: &mut Editor) -> EventResult {
        let last = self.hunks.len().saturating_sub(1);
        let inside = !self.hunks.is_empty()
            && if forward {
                self.current < last
            } else {
                self.current > 0
            };
        if inside {
            self.go_to_hunk(if forward {
                self.current + 1
            } else {
                self.current - 1
            });
            return EventResult::Consumed(None);
        }
        if let Some(result) = self.step_file(forward, editor) {
            return result;
        }
        // no other file with changes: around the ends of this one
        if !self.hunks.is_empty() {
            self.go_to_hunk(if forward { 0 } else { last });
        }
        EventResult::Consumed(None)
    }

    /// Replaces the view with the diff of the next (or previous) file of the entry that has
    /// changes, at its first (or last) hunk. `None` when there is no other such file.
    fn step_file(&mut self, forward: bool, editor: &mut Editor) -> Option<EventResult> {
        let nav = self.nav.as_ref()?;
        let (list, open) = (nav.files.clone(), nav.open.clone());
        let files = list();
        let len = files.len() as isize;
        if len == 0 {
            return None;
        }
        // the files after (or before) the current one, or after the place it had when it is gone
        let current = files
            .iter()
            .position(|(change, _)| change.path() == nav.current.path());
        let (start, count) = match current {
            Some(pos) => (pos as isize + if forward { 1 } else { -1 }, len - 1),
            None => {
                let pos = files
                    .iter()
                    .position(|(change, _)| change.path() > nav.current.path())
                    .unwrap_or(files.len()) as isize;
                (if forward { pos } else { pos - 1 }, len)
            }
        };
        for step in 0..count {
            let raw = if forward { start + step } else { start - step };
            let (change, skip) = &files[raw.rem_euclid(len) as usize];
            if *skip {
                continue;
            }
            let Ok(mut view) = open(editor, change) else {
                continue;
            };
            if !view.has_changes() {
                continue;
            }
            let mut nav = self.nav.take()?;
            nav.current = change.clone();
            let select = nav.select.clone();
            view.nav = Some(nav);
            (view.height, view.visible, view.text_widths) =
                (self.height, self.visible, self.text_widths);
            view.lists = std::mem::take(&mut self.lists);
            (view.forced, view.focused) = (self.forced, self.focused);
            view.set_layout(self.layout);
            view.go_to_hunk(if forward { 0 } else { usize::MAX });
            *self = view;
            // the list it was opened from, under it, follows
            select(&mut self.lists, change);
            return Some(EventResult::Consumed(None));
        }
        None
    }

    /// `y` (this fork): yanks the current hunk's `file:lines`, as `Space :` writes them: the new
    /// side's lines, or the old side's for a hunk that only removes lines.
    fn yank_place(&self, editor: &mut Editor) {
        let Some(hunk) = self.line_hunks.get(self.current) else {
            editor.set_error("No changes");
            return;
        };
        let (side, lines) = if hunk.after.is_empty() {
            (&self.left, &hunk.before)
        } else {
            (&self.right, &hunk.after)
        };
        let Some(path) = side.path.as_deref() else {
            editor.set_error("This buffer has no file");
            return;
        };
        let place = format!(
            "{}:{}",
            crate::yank_place::shown_path(path, false),
            crate::yank_place::lines(lines.start as usize, lines.end as usize - 1)
        );
        crate::yank_place::yank(editor, vec![place]);
    }

    /// Runs a hunk action on the current hunk, or on the whole file, then shows the result.
    fn act(&mut self, op: hunks::Op, whole_file: bool, editor: &mut Editor) {
        let Some(actions) = &self.actions else {
            return;
        };
        if op != hunks::Op::Revert && actions.staging.is_none() {
            editor.set_status("Only the files of a git working tree can be staged");
            return;
        }
        let scope = if whole_file {
            hunks::Scope::File
        } else {
            match self.line_hunks.get(self.current) {
                Some(hunk) => hunks::Scope::Hunk(hunk.clone()),
                None => {
                    editor.set_status("No changes");
                    return;
                }
            }
        };
        match hunks::run(
            editor,
            actions,
            &self.left.text,
            &self.right.text,
            op,
            scope,
        ) {
            Ok(hunks::Outcome::Done(message)) => editor.set_status(message),
            Ok(hunks::Outcome::ConfirmDelete(path)) => {
                editor.set_warning(format!("Delete untracked {}? (y/n)", relative(&path)));
                self.confirm = Some(Confirm::Delete(path));
            }
            Err(err) => editor.set_error(err.to_string()),
        }
        self.reload(editor);
    }

    /// The answer to `confirm`.
    fn answer(&mut self, confirm: Confirm, key: &KeyEvent, editor: &mut Editor) -> EventResult {
        let Confirm::Delete(path) = confirm;
        if key.code != KeyCode::Char('y') || !key.modifiers.is_empty() {
            editor.set_status(format!("Kept {}", relative(&path)));
            return EventResult::Consumed(None);
        }
        match hunks::delete_untracked(editor, &path) {
            // nothing left to show
            Ok(message) => {
                editor.set_status(message);
                // not `close`: the list's own message would hide this one
                self.leave(editor, false)
            }
            Err(err) => {
                editor.set_error(err.to_string());
                EventResult::Consumed(None)
            }
        }
    }

    /// The hunk `row` is part of.
    fn hunk_of_row(&self, row: usize) -> Option<usize> {
        let hunk = self
            .hunks
            .partition_point(|&start| start <= row)
            .checked_sub(1)?;
        (self.rows.get(row)?.kind != RowKind::Equal).then_some(hunk)
    }

    /// The number of the file among the files of the entry `n`/`N` go through, and how many there
    /// are.
    fn file_position(&self) -> Option<(usize, usize)> {
        let nav = self.nav.as_ref()?;
        let files: Vec<_> = (nav.files)()
            .into_iter()
            .filter(|(_, skip)| !skip)
            .collect();
        let index = files
            .iter()
            .position(|(change, _)| change.path() == nav.current.path())?;
        Some((index + 1, files.len()))
    }

    /// Rows of the current hunk.
    fn current_rows(&self) -> Range<usize> {
        let Some(&start) = self.hunks.get(self.current) else {
            return 0..0;
        };
        let len = self.rows[start..]
            .iter()
            .take_while(|row| row.kind != RowKind::Equal)
            .count();
        start..start + len
    }

    /// The current file line of the current hunk, or the closest one below it.
    fn current_right_line(&self) -> Option<usize> {
        self.rows[self.current_rows().start..]
            .iter()
            .find_map(|row| row.right)
            .or_else(|| self.rows.iter().rev().find_map(|row| row.right))
    }

    /// Closes the view (`q`, `Esc`): its window shows what it covered, and the lists it was
    /// opened from come back (see [`FileNav::closed`]).
    fn close(&mut self, editor: &Editor) -> EventResult {
        self.leave(editor, true)
    }

    /// Closes the view, the lists it was opened from back on the compositor; `tell` calls
    /// [`FileNav::closed`].
    fn leave(&mut self, editor: &Editor, tell: bool) -> EventResult {
        let view = editor.tree.focus;
        let lists = std::mem::take(&mut self.lists);
        let closed = self
            .nav
            .as_ref()
            .and_then(|nav| nav.closed.clone())
            .filter(|_| tell);
        EventResult::Consumed(Some(Box::new(move |compositor: &mut Compositor, cx| {
            crate::screens::close(cx.editor, view);
            compositor.put_back(lists);
            if let Some(closed) = closed {
                closed(compositor, cx);
            }
        })))
    }

    /// Closes the view and opens the file in its window at the line of the current hunk; the
    /// lists it was opened from go. `ga` comes back to the diff.
    fn open_file(&mut self, editor: &Editor) -> EventResult {
        let Some(path) = self.path.clone() else {
            return self.close(editor);
        };
        let view = editor.tree.focus;
        let line = self.current_right_line().unwrap_or(0);
        self.lists.clear();
        EventResult::Consumed(Some(Box::new(move |_: &mut Compositor, cx| {
            // the diff is where the file was opened from: it goes in the window's history
            crate::screens::close(cx.editor, view);
            let opened = cx.editor.without_history(|editor| {
                editor.open(&path, Action::Replace)?;
                let (view, doc) = current!(editor);
                let text = doc.text();
                let pos = text.line_to_char(line.min(text.len_lines().saturating_sub(1)));
                doc.set_selection(view.id, Selection::point(pos));
                align_view(doc, view, Align::Center);
                anyhow::Ok(())
            });
            if let Err(err) = opened {
                cx.editor.set_error(format!("{err}"));
            }
        })))
    }

    /// What only an open diff needs, dropped when history keeps it (this fork): the lists it was
    /// opened from, what tied it to them, and its watch of the working tree. Shown again, it
    /// reads its sides again ([`Self::returned`]).
    pub fn lighten(&mut self) {
        self.lists.clear();
        self.live = None;
        if let Some(nav) = &mut self.nav {
            nav.closed = None;
            nav.select = Rc::new(|_, _| {});
        }
    }

    fn handle_key(&mut self, key: &KeyEvent, editor: &mut Editor) -> EventResult {
        let half_page = (self.height / 2).max(1) as isize;
        let page = self.height.max(1) as isize;

        if let Some(confirm) = self.confirm.take() {
            return self.answer(confirm, key, editor);
        }

        if let Some(prefix) = self.pending.take() {
            match (prefix, key.code) {
                ('g', KeyCode::Char('a')) => return history_step(),
                ('g', KeyCode::Char('A')) => return history_picker(),
                (']' | '[', KeyCode::Char('c')) => return self.step_hunk(prefix == ']', editor),
                ('g', KeyCode::Char('g')) => self.scroll_to(0),
                ('g', KeyCode::Char('e')) => self.scroll_to(usize::MAX),
                ('g', KeyCode::Char('h')) => self.hscroll = 0,
                ('g', KeyCode::Char('l')) => self.hscroll = self.max_hscroll(),
                _ => {}
            }
            return EventResult::Consumed(None);
        }

        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => return self.close(editor),
            KeyCode::Char('?') => return EventResult::Consumed(Some(key_help().push())),
            KeyCode::Char('c') if ctrl => return self.close(editor),
            // the window menu, the space menu and the command line are the editor's
            KeyCode::Char('w') if ctrl => return EventResult::Ignored(None),
            KeyCode::Char(':' | ' ') => return EventResult::Ignored(None),
            KeyCode::Enter => return self.open_file(editor),
            KeyCode::Char('>') => return self.open_past(crate::past::Side::After, editor),
            KeyCode::Char('<') => return self.open_past(crate::past::Side::Before, editor),
            KeyCode::Char('t') => {
                let layout = self.layout.other();
                self.forced = Some(layout);
                self.set_layout(layout);
            }
            KeyCode::Char('d') if ctrl => self.scroll_by(half_page),
            KeyCode::Char('u') if ctrl => self.scroll_by(-half_page),
            KeyCode::Char('f') if ctrl => self.scroll_by(page),
            KeyCode::Char('b') if ctrl => self.scroll_by(-page),
            KeyCode::Char('j') | KeyCode::Down => self.scroll_by(1),
            KeyCode::Char('k') | KeyCode::Up => self.scroll_by(-1),
            KeyCode::PageDown => self.scroll_by(page),
            KeyCode::PageUp => self.scroll_by(-page),
            KeyCode::Home => self.scroll_to(0),
            KeyCode::Char('G') | KeyCode::End => self.scroll_to(usize::MAX),
            KeyCode::Char('y') => self.yank_place(editor),
            KeyCode::Char('n') => return self.step_hunk(true, editor),
            KeyCode::Char('N') => return self.step_hunk(false, editor),
            KeyCode::Char('s') => self.act(hunks::Op::Stage, false, editor),
            KeyCode::Char('S') => self.act(hunks::Op::Stage, true, editor),
            KeyCode::Char('u') => self.act(hunks::Op::Unstage, false, editor),
            KeyCode::Char('U') => self.act(hunks::Op::Unstage, true, editor),
            KeyCode::Char('r') => self.act(hunks::Op::Revert, false, editor),
            KeyCode::Char('R') => self.act(hunks::Op::Revert, true, editor),
            KeyCode::Char(c @ (']' | '[' | 'g')) => self.pending = Some(c),
            KeyCode::Char('h') | KeyCode::Left => self.hscroll = self.hscroll.saturating_sub(4),
            KeyCode::Char('l') | KeyCode::Right => {
                self.hscroll = (self.hscroll + 4).min(self.max_hscroll())
            }
            KeyCode::Char('0') => self.hscroll = 0,
            KeyCode::Char('w') => {
                self.wrap = !self.wrap;
                self.hscroll = 0;
                self.scroll_to(self.scroll);
            }
            _ => {}
        }
        EventResult::Consumed(None)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_cell(
        &self,
        surface: &mut Surface,
        area: Rect,
        y: u16,
        skip: usize,
        height: u16,
        side: &Side,
        line: Option<usize>,
        kind: RowKind,
        words: &[Range<usize>],
        is_left: bool,
        is_current: bool,
        staged: bool,
        number_width: usize,
        palette: &Palette,
    ) {
        let Some(line) = line else {
            let filler = "╱".repeat(area.width as usize);
            for y in y..y + height {
                surface.set_stringn(area.x, y, &filler, area.width as usize, palette.filler);
            }
            return;
        };

        let change = match (kind, is_left, staged) {
            (RowKind::Equal, _, _) => None,
            (_, true, false) => Some(&palette.minus),
            (_, false, false) => Some(&palette.plus),
            (_, true, true) => Some(&palette.minus_staged),
            (_, false, true) => Some(&palette.plus_staged),
        };
        let line_style = change.map_or(Style::default(), |change| change.line);
        surface.set_style(Rect::new(area.x, y, area.width, height), line_style);

        let sign = match change {
            None => ' ',
            Some(_) if is_left => '-',
            Some(_) => '+',
        };
        let gutter = format!("{:>number_width$} ", line + 1);
        let sign_x = area.x + gutter.len() as u16;
        // the line number and the sign only on the first screen line of a wrapped line
        if skip == 0 {
            surface.set_stringn(
                area.x,
                y,
                &gutter,
                area.width as usize,
                match change {
                    Some(change) if is_current => change.sign.add_modifier(Modifier::BOLD),
                    _ => palette.line_number,
                }
                .patch(line_style),
            );
            if sign_x < area.right() {
                let sign_style = change.map_or(palette.line_number, |change| change.sign);
                surface.set_stringn(
                    sign_x,
                    y,
                    &sign.to_string(),
                    1,
                    sign_style.patch(line_style),
                );
            }
        }

        let text_x = sign_x + 2;
        if text_x >= area.right() {
            return;
        }
        let text_width = (area.right() - text_x) as usize;
        let base = palette.text.patch(line_style);
        let word_style = change.map_or(Style::default(), |change| change.word);
        let highlights = &side.highlights[line];
        let mut next_highlight = 0;
        let (wrap, hscroll) = match self.wrap {
            true => (Some(text_width), 0),
            false => (None, self.hscroll),
        };
        layout(
            side.line(line),
            self.tab_width,
            wrap,
            |byte, symbol, width, row, col| {
                if row >= skip + height as usize || col >= hscroll + text_width {
                    return false;
                }
                // only draw characters that are fully inside the scrolled window
                if row < skip || col < hscroll || col + width > hscroll + text_width {
                    return true;
                }
                while next_highlight < highlights.len() && highlights[next_highlight].0.end <= byte
                {
                    next_highlight += 1;
                }
                let mut style = base;
                if let Some((range, highlight)) = highlights.get(next_highlight) {
                    if range.contains(&byte) {
                        style = style.patch(*highlight);
                    }
                }
                if words.iter().any(|range| range.contains(&byte)) {
                    style = style.patch(word_style);
                }
                let x = text_x + (col - hscroll) as u16;
                surface.set_stringn(x, y + (row - skip) as u16, symbol, width, style);
                true
            },
        );
    }
}

/// Lays out the characters of `line` on screen, wrapping at `wrap` columns if set, and calls
/// `draw` with the byte offset of each one, what to draw (tabs become spaces), its width and its
/// screen line and column from the start of the line, until it returns `false`. Returns the screen
/// lines taken and the width of the last one.
fn layout(
    line: &str,
    tab_width: usize,
    wrap: Option<usize>,
    mut draw: impl FnMut(usize, &str, usize, usize, usize) -> bool,
) -> (usize, usize) {
    let mut row = 0;
    let mut col = 0;
    let mut buf = [0; 4];
    let mut tab = String::new();
    for (byte, c) in line.char_indices() {
        let width = |col: usize| match c {
            '\t' => tab_width - col % tab_width,
            c => c.width().unwrap_or(0),
        };
        let mut char_width = width(col);
        if char_width == 0 {
            continue;
        }
        if let Some(wrap) = wrap {
            if col > 0 && col + char_width > wrap {
                row += 1;
                col = 0;
                char_width = width(0);
            }
            if c == '\t' {
                char_width = char_width.min(wrap);
            }
        }
        let symbol = if c == '\t' {
            tab.clear();
            tab.extend(std::iter::repeat_n(' ', char_width));
            tab.as_str()
        } else {
            c.encode_utf8(&mut buf)
        };
        if !draw(byte, symbol, char_width, row, col) {
            break;
        }
        col += char_width;
    }
    (row + 1, col)
}

/// Opens the history picker over the diff (this fork): `gA`. Going to a place leaves the
/// diff, as `ga` does.
fn history_picker() -> EventResult {
    EventResult::Consumed(Some(Box::new(
        |compositor: &mut Compositor, cx: &mut Context| {
            crate::history::open_history_picker(compositor, cx.editor, None);
        },
    )))
}

/// Takes a history step from the diff (this fork): `ga` shows what the window held, the diff
/// kept in its history.
fn history_step() -> EventResult {
    EventResult::Consumed(Some(Box::new(
        move |compositor: &mut Compositor, cx: &mut Context| {
            crate::history::step(compositor, cx.editor, 1);
        },
    )))
}

impl DiffView {
    /// Shown again from history (this fork): reads its sides again.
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

/// Opens `diff` over the window for documents (this fork): the lists on the compositor (the
/// pickers it is opened from) wait under it until it closes.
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
    /// last one (this fork: the diff's status row), side by side or stacked by the width.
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

/// The keys of the diff, for the key help overlay (`?`).
fn key_help() -> crate::ui::keyhelp::KeyHelp {
    crate::ui::keyhelp::KeyHelp::new(
        "Diff",
        &[
            (
                "hunks",
                vec![
                    ("n N, ]c [c", "next, previous hunk (or file)"),
                    ("s u r", "stage, unstage, revert the hunk"),
                    ("S U R", "stage, unstage, revert the file"),
                    ("Enter", "open the file at the hunk"),
                    ("< >", "the file as it was before, after"),
                    ("y", "yank the hunk's file:lines"),
                ],
            ),
            (
                "scroll",
                vec![
                    ("j k, C-d C-u, C-f C-b", "scroll"),
                    ("gg ge, G", "top, bottom"),
                    ("h l, 0", "sideways, back to the start"),
                    ("gh gl", "all the way to the start, end"),
                    ("w", "wrap long lines"),
                ],
            ),
            (
                "view",
                vec![
                    ("t", "side by side or stacked"),
                    ("q Esc", "close, back to the list"),
                    ("ga", "close, kept in the window's history"),
                    ("?", "these keys"),
                ],
            ),
        ],
    )
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod test {
    use super::*;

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
