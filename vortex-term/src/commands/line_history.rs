//! Line history (`Space L`, `:line-history`): the commits that changed the cursor's line or the
//! selected lines, in the commit log's picker; and file history (`%` then `Space L`,
//! `:file-history`), the commits that changed the file (see
//! docs/guide/git/line-and-file-history.md). `%` in the picker switches between the two.
//!
//! The lines are mapped from the buffer to HEAD through the buffer's diff against HEAD (the one
//! the gutter shows); the walk of [`vortex_vcs::line_history`] follows them back from there on a
//! thread of its own, filling the picker as it finds commits, and stops when the picker closes.
//! The file history's walk is the same, without lines. The mode not shown keeps its rows, and
//! its walk waits until it is shown again.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tui::buffer::Buffer as Surface;
use vortex_vcs::line_history::{map_back, normalize, touching, LineCommit, LineEvent};
use vortex_vcs::staging::{line_hunks, LineHunk};
use vortex_vcs::{CommitInfo, DiffProviderRegistry, FileChange};
use vortex_view::{graphics::Rect, Editor};

use super::changes::{self, HunkPreview};
use super::git_log::{self, CommitLog, CommitRange, CommitStyle, LogRow, RowKind};
use crate::compositor::{self, Compositor};
use crate::job::Callback;

/// The lines followed in a commit (or in the buffer, for the uncommitted changes), for a row of
/// the line history.
pub(crate) struct LineRow {
    /// The file, in the commit (absolute).
    pub(crate) path: PathBuf,
    /// The file in the commit's first parent, where it had another path.
    pub(crate) old_path: Option<PathBuf>,
    /// The lines followed, from 0.
    pub(crate) lines: Vec<Range<u32>>,
    /// The commit added (some of) the lines: their history starts there. In the file history,
    /// it added the file.
    pub(crate) added: bool,
    /// In the file history: the commit deleted the file.
    pub(crate) deleted: bool,
    /// The hunks of the commit that touch the lines (in the file history, all of them): where
    /// each is, and its preview.
    hunks: Vec<(String, Arc<HunkPreview>)>,
}

impl LineRow {
    /// What `C-y` yanks: `src/main.rs:12-14`, one place per range of the lines followed; the
    /// file alone in the file history.
    pub(crate) fn places(&self) -> Vec<String> {
        let path = crate::yank_place::shown_path(&self.path, false);
        if self.lines.is_empty() {
            return vec![path];
        }
        self.lines
            .iter()
            .filter(|range| !range.is_empty())
            .map(|range| {
                let lines = crate::yank_place::lines(range.start as usize, range.end as usize - 1);
                format!("{path}:{lines}")
            })
            .collect()
    }

    /// The change of the file from the first parent of `oldest` (`self`) to `newest`.
    fn change(&self, newest: &LineRow) -> FileChange {
        let from = self.old_path.as_ref().unwrap_or(&self.path);
        if *from == newest.path {
            FileChange::Modified {
                path: newest.path.clone(),
            }
        } else {
            FileChange::Renamed {
                from_path: from.clone(),
                to_path: newest.path.clone(),
            }
        }
    }
}

fn relative(path: &Path) -> String {
    vortex_stdx::path::get_relative_path(path)
        .display()
        .to_string()
}

/// The previews of the hunks of the diff from `before` to `after` that touch `lines`, each under
/// its place in `path` and its counts: `src/main.rs:12-14 · +3 -1`.
fn previews(
    path: &Path,
    before: &str,
    after: &str,
    hunks: &[LineHunk],
) -> Vec<(String, Arc<HunkPreview>)> {
    let path = relative(path);
    let (before, after) = (changes::lines(before), changes::lines(after));
    hunks
        .iter()
        .map(|hunk| {
            let mut title = changes::place(&path, &hunk.after);
            let counts =
                changes::line_counts_text(hunk.after.len() as u32, hunk.before.len() as u32);
            if !counts.is_empty() {
                title += &format!(" · {counts}");
            }
            (title, Arc::new(changes::preview(&before, &after, hunk)))
        })
        .collect()
}

/// `src/main.rs:12-14`, `src/main.rs:3,12-14`: the lines (from 0) as one-based ranges.
fn label(path: &Path, lines: &[Range<u32>]) -> String {
    let ranges: Vec<String> = lines
        .iter()
        .map(|range| match range.len() {
            1 => format!("{}", range.start + 1),
            _ => format!("{}-{}", range.start + 1, range.end),
        })
        .collect();
    format!("{}:{}", relative(path), ranges.join(","))
}

/// `1,240`.
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn commits(n: usize) -> String {
    match n {
        1 => "1 commit".to_string(),
        n => format!("{} commits", thousands(n)),
    }
}

/// The progress of a walk of the line history, shared with its thread.
#[derive(Default)]
struct Search {
    /// The commits looked at.
    searched: AtomicUsize,
    /// The commits listed.
    found: AtomicUsize,
    /// The walk ended: it went through all the lines' history, failed or was stopped.
    done: AtomicBool,
    /// The other mode is shown: the walk waits.
    paused: AtomicBool,
    /// The rows pushed into the picker, dividers included.
    pushed: AtomicUsize,
    error: Mutex<Option<String>>,
}

/// The two histories of a buffer, which `%` switches between.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    /// The line history: the commits that changed the lines.
    Lines,
    /// The file history: the commits that changed the file.
    File,
}

impl Mode {
    fn other(self) -> Mode {
        match self {
            Mode::Lines => Mode::File,
            Mode::File => Mode::Lines,
        }
    }

    /// The help's title.
    pub(crate) fn title(self) -> &'static str {
        match self {
            Mode::Lines => "Line history",
            Mode::File => "File history",
        }
    }
}

/// What the histories of a buffer follow, shared by the two modes: read once, when the first
/// opens.
struct Spec {
    /// The file (absolute), the directory its repository is found from, and the directory paths
    /// are shown from.
    path: PathBuf,
    dir: PathBuf,
    cwd: PathBuf,
    trust_full: bool,
    /// The lines of the buffer the line history follows, from 0.
    lines: Vec<Range<u32>>,
    /// The buffer's diff against HEAD: the file in HEAD, the buffer and its hunks.
    base: String,
    buffer: String,
    hunks: Vec<LineHunk>,
    requests: git_log::Requests,
    /// The pickers of the modes that were shown: when the one shown closes, every walk stops
    /// (the hidden one's picker isn't closed itself).
    pickers: Mutex<Vec<crate::ui::picker::ShutdownWatch>>,
}

impl Spec {
    /// Whether the picker was closed: the walks stop.
    fn closed(&self) -> bool {
        self.pickers
            .lock()
            .unwrap()
            .iter()
            .any(|picker| picker.is_shut_down())
    }
}

/// What the line or file history follows and how its search goes, for its picker's prompt row.
pub(crate) struct LineHistory {
    spec: Arc<Spec>,
    mode: Mode,
    /// `src/main.rs:12-14 · lines`, `src/main.rs · file`.
    label: String,
    /// `None` when none of the lines is committed: there is nothing to search.
    search: Option<Arc<Search>>,
    /// The rows before the walk's (the uncommitted changes).
    first: usize,
    /// The other mode's picker, once it was shown: kept with its rows and its walk while this
    /// one is open.
    other: Option<Box<CommitLog>>,
}

impl LineHistory {
    /// `src/main.rs:12-14 · lines · 7 commits`, with the progress while it searches.
    pub(crate) fn status(&self) -> String {
        let Some(search) = &self.search else {
            return format!("{} · these lines aren't committed yet", self.label);
        };
        let found = commits(search.found.load(Ordering::Relaxed));
        if let Some(error) = search.error.lock().unwrap().as_ref() {
            return format!("{} · {found} · stopped: {error}", self.label);
        }
        if search.done.load(Ordering::Relaxed) {
            return format!("{} · {found}", self.label);
        }
        let searched = commits(search.searched.load(Ordering::Relaxed));
        format!("{} · {found} · searching… {searched}", self.label)
    }

    pub(crate) fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether the walk ended (or there is none).
    pub(crate) fn walk_ended(&self) -> bool {
        self.search
            .as_ref()
            .is_none_or(|search| search.done.load(Ordering::Relaxed))
    }

    /// The number of rows the picker was given: the first ones and those the walk pushed.
    pub(crate) fn rows_given(&self) -> usize {
        self.first
            + self
                .search
                .as_ref()
                .map_or(0, |search| search.pushed.load(Ordering::Relaxed))
    }

    /// Lets the walk go on (`false`: makes it wait), as the mode is shown or hidden.
    pub(crate) fn set_shown(&self, shown: bool) {
        if let Some(search) = &self.search {
            search.paused.store(!shown, Ordering::Relaxed);
        }
    }

    /// The other mode's picker: the one shown before, or a new one.
    pub(crate) fn take_other(&mut self, editor: &Editor) -> Box<CommitLog> {
        self.other
            .take()
            .unwrap_or_else(|| Box::new(build(editor, self.spec.clone(), self.mode.other())))
    }

    /// Keeps `other`, the picker of the other mode, while this one is shown.
    pub(crate) fn keep_other(&mut self, other: Box<CommitLog>) {
        self.other = Some(other);
    }
}

/// The walks of line histories running, by file: for the tests to see a walk stop.
#[derive(Clone, Default)]
struct Walks(Arc<Mutex<HashMap<PathBuf, usize>>>);

/// The number of walks of the line history of `file` running (for the tests: closing the picker
/// stops its walk).
pub fn walks_running(editor: &Editor, file: &Path) -> usize {
    let walks = editor.extensions.shared::<Walks>();
    let running = walks.0.lock().unwrap();
    running.get(file).copied().unwrap_or(0)
}

/// Counts a walk in the editor's [`Walks`] while it lives.
struct Running(Walks, PathBuf);

impl Running {
    fn start(walks: Walks, file: &Path) -> Running {
        let mut running = walks.0.lock().unwrap();
        *running.entry(file.to_path_buf()).or_default() += 1;
        drop(running);
        Running(walks, file.to_path_buf())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut running = self.0 .0.lock().unwrap();
        if let Some(count) = running.get_mut(&self.1) {
            *count -= 1;
            if *count == 0 {
                running.remove(&self.1);
            }
        }
    }
}

/// The lines every selection of the current view covers, from 0, normalized.
fn selected_lines(editor: &Editor) -> Vec<Range<u32>> {
    let (view, doc) = vortex_view::current_ref!(editor);
    let text = doc.text().slice(..);
    normalize(
        doc.selection(view.id)
            .iter()
            .map(|range| {
                let (start, end) = range.line_range(text);
                start as u32..end as u32 + 1
            })
            .collect(),
    )
}

/// Whether the selections cover every line of the buffer (`%`): then `Space L` opens the file
/// history.
fn covers_every_line(editor: &Editor, lines: &[Range<u32>]) -> bool {
    let doc = vortex_view::doc!(editor);
    let text = doc.text();
    let mut count = text.len_lines();
    // the empty line after the last line ending isn't a line of the file
    if count > 1 && text.line(count - 1).len_chars() == 0 {
        count -= 1;
    }
    matches!(lines, [all] if all.start == 0 && all.end as usize >= count)
}

/// Opens the line history of the lines of the current buffer every selection covers (the
/// cursor's line in normal mode), or the file history when they cover every line (`%`). Says
/// why in the status line when it can't: a buffer without a file, outside a repository, a file
/// git doesn't track.
pub(crate) fn open(editor: &mut Editor) -> Option<CommitLog> {
    open_in(editor, None)
}

/// Opens the history of the current buffer in `mode`, or as [`open()`] chooses.
pub(crate) fn open_in(editor: &mut Editor, mode: Option<Mode>) -> Option<CommitLog> {
    let spec = read_spec(editor)?;
    let mode = mode.unwrap_or(if covers_every_line(editor, &spec.lines) {
        Mode::File
    } else {
        Mode::Lines
    });
    Some(build(editor, Arc::new(spec), mode))
}

/// Opens the file history of `path`, the file under a screen's cursor, over that screen: read in
/// the background, as the file isn't open.
pub(crate) fn open_place(editor: &mut Editor, jobs: &mut crate::job::Jobs, path: PathBuf) {
    if path.is_dir() {
        let name = relative(&path);
        let name = if name.is_empty() { "this" } else { &name };
        editor.set_error(format!("{name} is a folder: the file history is a file's"));
        return;
    }
    let dir = path.parent().unwrap_or(&path).to_path_buf();
    let trust_full = git_log::trust_full(editor, &dir);
    let providers = editor.diff_providers.clone();
    let read = tokio::task::spawn_blocking(move || {
        let buffer = String::from_utf8_lossy(&std::fs::read(&path)?).into_owned();
        let Some(base) = providers.get_diff_base(&path, trust_full) else {
            anyhow::bail!(no_history(&providers, &path, trust_full));
        };
        let base = String::from_utf8_lossy(&base).into_owned();
        let hunks = line_hunks(&base, &buffer);
        let cwd = shown_from(&providers, &path, trust_full);
        let every_line = 0..changes::lines(&buffer).len() as u32;
        Ok(Spec {
            path,
            dir,
            cwd,
            trust_full,
            lines: vec![every_line],
            base,
            buffer,
            hunks,
            requests: git_log::Requests::default(),
            pickers: Mutex::default(),
        })
    });
    jobs.callback(async move {
        let spec = read.await??;
        let call = move |editor: &mut Editor, compositor: &mut Compositor| {
            let picker = build(editor, Arc::new(spec), Mode::File);
            compositor.push(Box::new(crate::ui::overlay::overlaid(picker)));
        };
        Ok(Callback::EditorCompositor(Box::new(call)))
    });
}

/// Why git has no history of the file at `path`.
fn no_history(providers: &DiffProviderRegistry, path: &Path, trust_full: bool) -> String {
    let name = relative(path);
    let dir = path.parent().unwrap_or(path);
    if providers.repo_state(dir, trust_full).is_err() {
        format!("{name} isn't in a git repository")
    } else if matches!(providers.index_file(path, trust_full), Ok(Some(_))) {
        format!("{name} has no commits yet")
    } else {
        format!("{name} isn't tracked by git")
    }
}

/// Where paths are shown from: the working directory, or the working tree of the file at `path`
/// outside of it.
fn shown_from(providers: &DiffProviderRegistry, path: &Path, trust_full: bool) -> PathBuf {
    let cwd = vortex_stdx::env::current_working_dir();
    if path.starts_with(&cwd) {
        return cwd;
    }
    let dir = path.parent().unwrap_or(path);
    let state = providers.repo_state(dir, trust_full);
    state.map_or(dir.to_path_buf(), |state| state.work_dir)
}

/// What the histories of the current buffer follow, or why there is none (in the status line).
fn read_spec(editor: &mut Editor) -> Option<Spec> {
    let doc = vortex_view::doc!(editor);
    let Some(path) = doc.path().map(Path::to_path_buf) else {
        editor.set_error("The buffer has no file: line history needs one in a git repository");
        return None;
    };
    let dir = path.parent().unwrap_or(&path).to_path_buf();
    let trust_full = git_log::trust_full(editor, &dir);
    let buffer = doc.text().to_string();
    let lines = selected_lines(editor);

    // the buffer's diff against HEAD, the one of the gutter
    let doc = vortex_view::doc!(editor);
    let diff = doc.diff_handle().map(|handle| {
        let diff = handle.load();
        let hunks: Vec<LineHunk> = (0..diff.len())
            .map(|i| {
                let hunk = diff.nth_hunk(i);
                LineHunk {
                    before: hunk.before,
                    after: hunk.after,
                }
            })
            .collect();
        (diff.diff_base().to_string(), hunks)
    });
    let diff = diff.or_else(|| {
        let base = editor.diff_providers.get_diff_base(&path, trust_full)?;
        let base = String::from_utf8_lossy(&base).into_owned();
        let hunks = line_hunks(&base, &buffer);
        Some((base, hunks))
    });
    let Some((base, hunks)) = diff else {
        let why = no_history(&editor.diff_providers, &path, trust_full);
        editor.set_error(why);
        return None;
    };
    let cwd = shown_from(&editor.diff_providers, &path, trust_full);
    Some(Spec {
        path,
        dir,
        cwd,
        trust_full,
        lines,
        base,
        buffer,
        hunks,
        requests: git_log::Requests::default(),
        pickers: Mutex::default(),
    })
}

/// The picker of the history of `spec` in `mode`, with its walk started.
fn build(editor: &Editor, spec: Arc<Spec>, mode: Mode) -> CommitLog {
    let path = &spec.path;
    // the lines in HEAD (none for the file history), the uncommitted changes' row and the label
    let (walk_lines, uncommitted, label, search) = match mode {
        Mode::Lines => {
            let in_head = map_back(&spec.lines, &spec.hunks);
            let touched: Vec<LineHunk> = touching(&spec.hunks, &spec.lines).cloned().collect();
            let uncommitted = (!touched.is_empty()).then(|| LineRow {
                path: path.clone(),
                old_path: None,
                lines: spec.lines.clone(),
                added: false,
                deleted: false,
                hunks: previews(path, &spec.base, &spec.buffer, &touched),
            });
            let search = !in_head.parent.is_empty();
            let label = format!("{} · lines", label(path, &spec.lines));
            (Some(in_head.parent), uncommitted, label, search)
        }
        Mode::File => {
            let uncommitted = (!spec.hunks.is_empty()).then(|| LineRow {
                path: path.clone(),
                old_path: None,
                lines: Vec::new(),
                added: false,
                deleted: false,
                hunks: previews(path, &spec.base, &spec.buffer, &spec.hunks),
            });
            (
                None,
                uncommitted,
                format!("{} · file", relative(path)),
                true,
            )
        }
    };
    let search = search.then(|| Arc::new(Search::default()));
    let history = LineHistory {
        spec: spec.clone(),
        mode,
        label,
        search: search.clone(),
        first: uncommitted.is_some() as usize,
        other: None,
    };
    let source = git_log::Source {
        cwd: spec.cwd.clone(),
        providers: editor.diff_providers.clone(),
        trust_full: spec.trust_full,
        rev: None,
    };
    let open = {
        let cwd = spec.cwd.clone();
        move |cx: &mut compositor::Context, row: &LogRow| match (row.kind(), row.line()) {
            (RowKind::Uncommitted, Some(line)) => open_uncommitted(cx, line),
            (RowKind::Commit(commit), Some(line)) => {
                open_diff(cx, cwd.clone(), CommitRange::single(commit), line, line)
            }
            _ => {}
        }
    };
    let first_rows: Vec<_> = uncommitted
        .map(|row| LogRow::uncommitted(Some(row)))
        .into_iter()
        .collect();
    let first = first_rows.len();
    let log = CommitLog::new(
        editor,
        source,
        Default::default(),
        spec.requests.clone(),
        open,
        first_rows,
        Some(history),
    );
    if let Some(search) = search {
        let walk = Walk {
            path: spec.path.clone(),
            dir: spec.dir.clone(),
            trust_full: spec.trust_full,
            lines: walk_lines,
            first,
        };
        start(editor, &log, walk, search, spec.clone());
    }
    log
}

/// What a walk of the line history follows.
struct Walk {
    /// The file (absolute), and the directory its repository is found from.
    path: PathBuf,
    dir: PathBuf,
    trust_full: bool,
    /// The lines in HEAD; `None` for the file history.
    lines: Option<Vec<Range<u32>>>,
    /// The rows before the commits: the position of the first one.
    first: usize,
}

/// Starts the walk of the line history, filling `log`.
fn start(editor: &Editor, log: &CommitLog, walk: Walk, search: Arc<Search>, spec: Arc<Spec>) {
    let injector = log.injector();
    spec.pickers.lock().unwrap().push(injector.watch());
    let providers = editor.diff_providers.clone();
    let walks = Walks::clone(&editor.extensions.shared());
    let Walk {
        path,
        dir,
        trust_full,
        lines,
        first,
    } = walk;

    // the progress on the prompt row, while nothing else draws
    tokio::spawn({
        let (search, spec) = (search.clone(), spec.clone());
        async move {
            while !search.done.load(Ordering::Relaxed) && !spec.closed() {
                tokio::time::sleep(Duration::from_millis(100)).await;
                vortex_event::request_redraw();
            }
        }
    });

    tokio::task::spawn_blocking(move || {
        let _running = Running::start(walks, &path);
        // a row's position is its index among the rows
        let mut pos = first;
        let on_event = |event: LineEvent<'_>| match event {
            LineEvent::Searched(searched) => {
                search.searched.store(searched, Ordering::Relaxed);
                // the other mode is shown: wait for this one
                while search.paused.load(Ordering::Relaxed) && !spec.closed() {
                    std::thread::sleep(Duration::from_millis(20));
                }
                !spec.closed()
            }
            LineEvent::Divider(divider) => {
                pos += 1;
                search.pushed.fetch_add(1, Ordering::Relaxed);
                injector
                    .push(LogRow::divider(pos - 1, divider.clone()))
                    .is_ok()
            }
            LineEvent::Commit(commit) => {
                let (info, row) = line_row(*commit);
                pos += 1;
                search.pushed.fetch_add(1, Ordering::Relaxed);
                let pushed = injector.push(LogRow::line_commit(pos - 1, info, row));
                search.found.fetch_add(1, Ordering::Relaxed);
                pushed.is_ok()
            }
        };
        let result = match lines {
            Some(lines) => providers.for_each_line_commit(&dir, trust_full, &path, lines, on_event),
            None => providers.for_each_file_commit(&dir, trust_full, &path, on_event),
        };
        if let Err(err) = result {
            log::debug!("line history of {}: {err:#}", path.display());
            *search.error.lock().unwrap() = Some(err.to_string());
        }
        search.done.store(true, Ordering::Relaxed);
        vortex_event::request_redraw();
    });
}

fn line_row(commit: LineCommit<'_>) -> (CommitInfo, LineRow) {
    let hunks = previews(&commit.path, commit.before, commit.after, &commit.hunks);
    let row = LineRow {
        path: commit.path,
        old_path: commit.old_path,
        lines: commit.lines,
        added: commit.added,
        deleted: commit.deleted,
        hunks,
    };
    (commit.info, row)
}

/// The preview of a row of the line history: the hunks of the commit that touch the lines, each
/// under its place and counts.
pub(crate) fn draw_preview(
    row: &LogRow,
    style: &CommitStyle,
    _editor: &Editor,
    area: Rect,
    surface: &mut Surface,
) {
    let Some(line) = row.line() else {
        return;
    };
    let mut y = area.y;
    for (i, (title, preview)) in line.hunks.iter().enumerate() {
        if i > 0 && y < area.bottom() {
            y += 1;
        }
        changes::draw_hunk(surface, area, &mut y, title, Some(preview), &style.preview);
    }
    if line.hunks.is_empty() && y < area.bottom() {
        let note = match &line.old_path {
            // the file history: a rename alone
            Some(old) if line.lines.is_empty() => {
                format!("Renamed from {}, with the same text.", relative(old))
            }
            _ if line.lines.is_empty() => "The same text as before.".to_string(),
            _ => "No hunk of the first parent's diff touches these lines (a merge).".to_string(),
        };
        surface.set_stringn(area.x, y, &note, area.width as usize, style.preview.quiet);
    }
}

/// Enter on a commit or a range of commits of the line history: the diff of the file over
/// `range`, from the first parent of its oldest commit (whose lines are `oldest`) to its newest
/// (`newest`), at the first hunk that touches the lines (of the file history: its first hunk).
pub(crate) fn open_diff(
    cx: &mut compositor::Context,
    cwd: PathBuf,
    range: CommitRange,
    oldest: &LineRow,
    newest: &LineRow,
) {
    let change = oldest.change(newest);
    let lines = newest.lines.clone();
    cx.jobs.callback(async move {
        let call = move |editor: &mut Editor, compositor: &mut Compositor| {
            let commits = (&range.oldest, &range.newest);
            let opened = super::diff_view::open_lines_in_commits(
                editor, compositor, &cwd, commits, &change, &lines,
            );
            if let Err(err) = opened {
                editor.set_error(err.to_string());
            }
        };
        Ok(Callback::EditorCompositor(Box::new(call)))
    });
}

/// Enter on the uncommitted changes of the line history: the diff of the file against HEAD at
/// the first hunk that touches the lines.
fn open_uncommitted(cx: &mut compositor::Context, line: &LineRow) {
    let (path, lines) = (line.path.clone(), line.lines.clone());
    cx.jobs.callback(async move {
        let call = move |editor: &mut Editor, compositor: &mut Compositor| {
            super::diff_view::open_lines_uncommitted(editor, compositor, &path, &lines);
        };
        Ok(Callback::EditorCompositor(Box::new(call)))
    });
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        let path = Path::new("/nowhere/src/main.rs");
        assert!(label(path, &[11..14]).ends_with("main.rs:12-14"));
        assert!(label(path, &[2..3, 11..14]).ends_with("main.rs:3,12-14"));
        assert_eq!(thousands(1240), "1,240");
        assert_eq!(thousands(50000), "50,000");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(commits(1), "1 commit");
        assert_eq!(commits(1240), "1,240 commits");
    }
}
