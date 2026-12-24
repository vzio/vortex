use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use vortex_core::Rope;
use vortex_vcs::{CommitInfo, FileChange};
use vortex_view::{DocumentId, Editor};

use super::hunks::versions::{self, Version};
use crate::compositor::Compositor;
use crate::live::Live;
use crate::ui::diff_view::{
    Actions, Closed, DiffView, FileNav, ListFiles, ReadSides, SelectFile, Side, Snapshot, Staging,
    Target, Wrapping,
};

/// Whether the git configuration of the repository `path` is in can be trusted.
fn trust_full(editor: &Editor, path: &Path) -> bool {
    let workspace = vortex_loader::find_workspace_in(path.parent().unwrap_or(path)).0;
    editor
        .workspace_trust
        .query(&workspace, vortex_loader::workspace_trust::TrustQuery::Git)
        .is_trusted()
}

fn relative(path: &Path) -> String {
    vortex_stdx::path::get_relative_path(path)
        .display()
        .to_string()
}

/// The diff between the HEAD version of a changed file (its old path, for a rename) and its
/// current contents, with the index version for staging (`None` outside of a git working
/// tree), and the tab width to show it with.
fn head_snapshot(editor: &Editor, change: &FileChange) -> anyhow::Result<(Snapshot, usize)> {
    let (base_path, path) = paths_of(change);
    let trust_full = trust_full(editor, &path);
    // once a rename is committed, the new path is the one in HEAD
    let base_path = if base_path != path
        && editor
            .diff_providers
            .get_diff_base(&path, trust_full)
            .is_some()
    {
        path.clone()
    } else {
        base_path
    };
    let base = editor.diff_providers.get_diff_base(&base_path, trust_full);
    let left_title = match &base {
        Some(_) => format!("HEAD: {}", relative(&base_path)),
        None => "HEAD: (new file)".to_string(),
    };
    let in_head = base.is_some();

    // an open buffer may have unsaved changes: show those
    let current = versions::working_tree(editor, &path)?;
    let (right_title, tab_width) = match editor.document_by_path(&path) {
        Some(doc) => {
            let modified = if doc.is_modified() { " [modified]" } else { "" };
            (
                format!("Buffer: {}{modified}", relative(&path)),
                doc.tab_width(),
            )
        }
        None => {
            let deleted = if current.is_some() { "" } else { " (deleted)" };
            (format!("Working tree: {}{deleted}", relative(&path)), 4)
        }
    };
    let base = match base {
        Some(bytes) => Version::decode(bytes, current.as_ref())
            .map(|version| version.text)
            .ok_or_else(|| anyhow::anyhow!("{} is a binary file", relative(&base_path)))?,
        None => String::new(),
    };

    // no index: not a git working tree, nothing to stage
    let staging = match versions::index(editor, change, current.as_ref(), trust_full) {
        Ok(index) => Some(Staging {
            change: change.clone(),
            index: index.version.map(|version| version.text),
            in_head,
        }),
        Err(err) => {
            log::debug!("no index for {}: {err}", path.display());
            None
        }
    };
    let exists = current.is_some();
    let current = current.map(|version| version.text).unwrap_or_default();

    let snapshot = Snapshot {
        left: Side::new(left_title, base, &base_path, editor),
        right: Side::new(right_title, current, &path, editor),
        path: exists.then(|| path.clone()),
        staging,
    };
    Ok((snapshot, tab_width))
}

/// The diff of a changed file of the working tree: HEAD against the working tree (or the buffer,
/// with its unsaved changes). Its hunks can be staged, unstaged and reverted in a git working
/// tree. It may have no changes.
fn head_view(editor: &Editor, change: &FileChange) -> anyhow::Result<DiffView> {
    let (snapshot, tab_width) = head_snapshot(editor, change)?;
    let path = change.path().to_path_buf();
    let staging = snapshot.staging.clone();
    // before is HEAD's version (at the old path of a rename), after the file itself
    let (old_path, _) = paths_of(change);
    let past = crate::past::Source::Uncommitted {
        path: path.clone(),
        old_path,
    };
    let dir = path.parent().unwrap_or(&path).to_path_buf();
    let view = DiffView::new(snapshot.left, snapshot.right, snapshot.path, tab_width)
        .with_soft_wrap(soft_wrap(editor, &path))
        .with_past(past, dir);
    let Some(staging) = staging else {
        return Ok(view);
    };
    let change = change.clone();
    Ok(view
        .with_actions(Actions {
            target: Target::File(path),
            staging: Some(staging),
        })
        .with_rebuild(move |editor| Ok(head_snapshot(editor, &change)?.0)))
}

/// The diff of an uncommitted change, on top of the pickers of the commit log. With `live`, it
/// follows the working tree, and stays open when the file has no changes left.
fn uncommitted_view(
    editor: &Editor,
    change: &FileChange,
    live: Option<Live>,
) -> anyhow::Result<DiffView> {
    let view = head_view(editor, change)?;
    Ok(match live {
        Some(live) => view.with_live(live),
        None => view,
    })
}

/// Opens the diff of an uncommitted change on top of the pickers of the commit log, see
/// [`uncommitted_view`], at the hunk at `line` of its right side (from 0), or at its first hunk.
/// `n`/`N` go through the other files of `files`; `closed` is called when the diff is closed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open_uncommitted(
    editor: &mut Editor,
    compositor: &mut Compositor,
    change: &FileChange,
    line: Option<u32>,
    live: Option<Live>,
    files: ListFiles,
    select: SelectFile,
    closed: Closed,
) {
    let mut view = match uncommitted_view(editor, change, live.clone()) {
        Ok(view) if view.has_changes() => view,
        Ok(_) => return editor.set_status(format!("No changes in {}", relative(change.path()))),
        Err(err) => return editor.set_error(err.to_string()),
    };
    let nav = FileNav {
        files,
        current: change.clone(),
        read: Some(Rc::new(read_uncommitted)),
        open: Rc::new(move |editor, change| uncommitted_view(editor, change, live.clone())),
        select,
        closed: Some(closed),
    };
    if let Some(line) = line {
        view.go_to_line(line);
    }
    crate::ui::diff_view::open(compositor, editor, view.with_nav(nav));
}

/// The HEAD path and the current path to diff for an entry of the changed files picker.
pub(crate) fn paths_of(change: &FileChange) -> (PathBuf, PathBuf) {
    match change {
        FileChange::Renamed { from_path, to_path } => (from_path.clone(), to_path.clone()),
        change => (change.path().to_path_buf(), change.path().to_path_buf()),
    }
}

/// Opens the diff for an entry of the changed files picker, on top of the picker. Opening the
/// file from the diff closes the picker too.
pub(crate) fn open_from_picker(cx: &mut crate::compositor::Context, change: &FileChange) {
    let change = change.clone();
    cx.jobs.callback(async move {
        let call = move |editor: &mut Editor, compositor: &mut Compositor| match head_view(
            editor, &change,
        ) {
            Ok(view) if view.has_changes() => crate::ui::diff_view::open(compositor, editor, view),
            Ok(_) => editor.set_status(format!("No changes in {}", relative(change.path()))),
            Err(err) => editor.set_error(err.to_string()),
        };
        Ok(crate::job::Callback::EditorCompositor(Box::new(call)))
    });
}

/// Opens the diff for the file of the current buffer, or, for a buffer without a file, the diff
/// against its diff base (a `:practice` buffer): over its window, or in a split beside it
/// (`split`).
pub(crate) fn open_current(editor: &mut Editor, compositor: &mut Compositor, split: bool) {
    let doc = vortex_view::doc!(editor);
    let view = match doc.path() {
        Some(path) => head_view(
            editor,
            &FileChange::Modified {
                path: path.to_path_buf(),
            },
        ),
        None => match doc.diff_handle() {
            Some(_) => Ok(buffer_view(editor, doc.id())),
            None => return editor.set_error("The current buffer has no file"),
        },
    };
    match view {
        Ok(view) if view.has_changes() => {
            if split {
                let doc = vortex_view::doc!(editor).id();
                editor.switch(doc, vortex_view::editor::Action::VerticalSplit);
            }
            crate::ui::diff_view::open(compositor, editor, view)
        }
        Ok(_) => editor.set_status(format!("No changes in {}", doc_name(editor))),
        Err(err) => editor.set_error(err.to_string()),
    }
}

fn doc_name(editor: &Editor) -> String {
    let doc = vortex_view::doc!(editor);
    match doc.path() {
        Some(path) => relative(path),
        None => doc.display_name().into_owned(),
    }
}

/// The sides of the diff of a buffer without a file: its diff base against its text.
fn buffer_snapshot(editor: &Editor, doc: DocumentId) -> anyhow::Result<Snapshot> {
    let doc = editor
        .document(doc)
        .ok_or_else(|| anyhow::anyhow!("the buffer is closed"))?;
    let base = doc
        .diff_handle()
        .map(|diff| diff.load().diff_base().to_string())
        .unwrap_or_default();
    let name = doc.display_name();
    let path = Path::new(name.as_ref());
    Ok(Snapshot {
        left: Side::new("Diff base".into(), base, path, editor).without_file(),
        right: Side::new(
            format!("Buffer: {name}"),
            doc.text().to_string(),
            path,
            editor,
        )
        .without_file(),
        path: None,
        staging: None,
    })
}

/// The diff of a buffer without a file against its diff base: its hunks can be reverted.
fn buffer_view(editor: &Editor, doc: DocumentId) -> DiffView {
    let snapshot = buffer_snapshot(editor, doc).expect("the buffer is open");
    let tab_width = editor.document(doc).map_or(4, |doc| doc.tab_width());
    DiffView::new(snapshot.left, snapshot.right, None, tab_width)
        .with_actions(Actions {
            target: Target::Buffer(doc),
            staging: None,
        })
        .with_rebuild(move |editor| buffer_snapshot(editor, doc))
}

/// The diff of `change` in the commits from `oldest` to `newest` (the same commit for one): from
/// the first parent of `oldest` to `newest`. It may have no changes.
fn commit_view(
    editor: &Editor,
    cwd: &Path,
    oldest: &CommitInfo,
    newest: &CommitInfo,
    change: &FileChange,
) -> anyhow::Result<DiffView> {
    let trust_full = editor
        .workspace_trust
        .query(
            &vortex_loader::find_workspace_in(cwd).0,
            vortex_loader::workspace_trust::TrustQuery::Git,
        )
        .is_trusted();
    let read = |id: &str, path: &Path, like: Option<&Version>| -> anyhow::Result<Option<Version>> {
        let bytes = editor
            .diff_providers
            .file_at_commit(cwd, trust_full, id, path)?;
        let version = bytes.map(|bytes| {
            Version::decode(bytes, like)
                .ok_or_else(|| anyhow::anyhow!("{} is a binary file", relative(path)))
        });
        version.transpose()
    };

    let (base_path, path) = paths_of(change);
    let (base_short, short) = (&oldest.short_id, &newest.short_id);
    let current = read(&newest.id, &path, None)?;
    let base = read(&format!("{}^", oldest.id), &base_path, current.as_ref())?;
    let left_title = match &base {
        Some(_) => format!("{base_short}^: {}", relative(&base_path)),
        None => format!("{base_short}^: (new file)"),
    };
    let right_title = match &current {
        Some(_) => format!("{short}: {}", relative(&path)),
        None => format!("{short}: {} (deleted)", relative(&path)),
    };
    let [base, current] =
        [base, current].map(|version| version.map(|version| version.text).unwrap_or_default());
    let tab_width = editor
        .document_by_path(&path)
        .map_or(4, |doc| doc.tab_width());

    let left = Side::new(left_title, base, &base_path, editor);
    let right = Side::new(right_title, current, &path, editor);
    let past = crate::past::Source::Commits {
        oldest: oldest.clone(),
        newest: newest.clone(),
        path: path.clone(),
        old_path: base_path,
    };
    Ok(DiffView::new(
        left,
        right,
        path.exists().then_some(path.clone()),
        tab_width,
    )
    .with_soft_wrap(soft_wrap(editor, &path))
    .with_past(past, cwd.to_path_buf()))
}

/// Opens the diff of `change` in the commits from `oldest` to `newest` on top of the commit
/// pickers, see [`commit_view`], at the hunk at `line` of its right side (from 0), or at its
/// first hunk. `n`/`N` go through the other files of `files`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open_commit(
    editor: &mut Editor,
    compositor: &mut Compositor,
    cwd: &Path,
    oldest: &CommitInfo,
    newest: &CommitInfo,
    change: &FileChange,
    line: Option<u32>,
    files: ListFiles,
    select: SelectFile,
) -> anyhow::Result<()> {
    let mut view = commit_view(editor, cwd, oldest, newest, change)?;
    if !view.has_changes() {
        editor.set_status(format!("No changes in {}", relative(change.path())));
        return Ok(());
    }
    let (cwd, oldest, newest) = (cwd.to_path_buf(), oldest.clone(), newest.clone());
    let read = {
        let (cwd, oldest, newest) = (cwd.clone(), oldest.clone(), newest.clone());
        move |editor: &Editor| read_commits(&cwd, &oldest, &newest, editor)
    };
    let nav = FileNav {
        files,
        current: change.clone(),
        read: Some(Rc::new(read)),
        open: Rc::new(move |editor, change| commit_view(editor, &cwd, &oldest, &newest, change)),
        select,
        closed: None,
    };
    if let Some(line) = line {
        view.go_to_line(line);
    }
    crate::ui::diff_view::open(compositor, editor, view.with_nav(nav));
    Ok(())
}

/// Opens the diff of `change` in the commits from `oldest` to `newest` on top of the line
/// history, at the first hunk that touches `lines` of its right side. `n`/`N` go through the
/// hunks of this file only.
pub(crate) fn open_lines_in_commits(
    editor: &mut Editor,
    compositor: &mut Compositor,
    cwd: &Path,
    (oldest, newest): (&CommitInfo, &CommitInfo),
    change: &FileChange,
    lines: &[std::ops::Range<u32>],
) -> anyhow::Result<()> {
    let mut view = commit_view(editor, cwd, oldest, newest, change)?;
    if !view.has_changes() {
        editor.set_status(format!("No changes in {}", relative(change.path())));
        return Ok(());
    }
    view.go_to_lines(lines);
    crate::ui::diff_view::open(compositor, editor, view);
    Ok(())
}

/// Opens the diff of `change` in `commit` over the window, with `line` of its right side (from 0)
/// on the screen. `n`/`N` go through the hunks of this file only.
pub(crate) fn open_line_in_commit(
    editor: &mut Editor,
    compositor: &mut Compositor,
    cwd: &Path,
    commit: &CommitInfo,
    change: &FileChange,
    line: u32,
) -> anyhow::Result<()> {
    let mut view = commit_view(editor, cwd, commit, commit, change)?;
    let lines = line..line + 1;
    view.go_to_lines(std::slice::from_ref(&lines));
    view.show_right_line(line as usize);
    crate::ui::diff_view::open(compositor, editor, view);
    Ok(())
}

/// Opens the diff of the uncommitted changes of `path` on top of the line history, at the first
/// hunk that touches `lines` of the buffer.
pub(crate) fn open_lines_uncommitted(
    editor: &mut Editor,
    compositor: &mut Compositor,
    path: &Path,
    lines: &[std::ops::Range<u32>],
) {
    let change = FileChange::Modified {
        path: path.to_path_buf(),
    };
    let mut view = match head_view(editor, &change) {
        Ok(view) if view.has_changes() => view,
        Ok(_) => return editor.set_status(format!("No changes in {}", relative(path))),
        Err(err) => return editor.set_error(err.to_string()),
    };
    view.go_to_lines(lines);
    crate::ui::diff_view::open(compositor, editor, view);
}

/// How lines of `path` wrap in the editor: the settings of its buffer when it is open, else
/// `soft-wrap` of its language, else of the editor.
fn soft_wrap(editor: &Editor, path: &Path) -> Wrapping {
    if let Some(doc) = editor.document_by_path(path) {
        // any width wide enough to wrap, and not to limit the others
        let format = doc.text_format(1000, None);
        return Wrapping {
            enable: format.soft_wrap,
            max_wrap: format.max_wrap,
            max_indent_retain: format.max_indent_retain,
            indicator: format.wrap_indicator,
        };
    }
    let loader = editor.syn_loader.load();
    let language = loader.language_for_filename(path);
    let language =
        language.and_then(|language| loader.language(language).config().soft_wrap.as_ref());
    let config = editor.config();
    let of_editor = &config.soft_wrap;
    let default = Wrapping::default();
    Wrapping {
        enable: language
            .and_then(|wrap| wrap.enable)
            .or(of_editor.enable)
            .unwrap_or(default.enable),
        max_wrap: language
            .and_then(|wrap| wrap.max_wrap)
            .or(of_editor.max_wrap)
            .unwrap_or(default.max_wrap),
        max_indent_retain: language
            .and_then(|wrap| wrap.max_indent_retain)
            .or(of_editor.max_indent_retain)
            .unwrap_or(default.max_indent_retain),
        indicator: language
            .and_then(|wrap| wrap.wrap_indicator.clone())
            .or_else(|| of_editor.wrap_indicator.clone())
            .map_or(default.indicator, String::into_boxed_str),
    }
}

/// The text of a file for a search of the diffs: empty for one that isn't there, an error for a
/// binary one.
fn text_of(bytes: Option<Vec<u8>>) -> anyhow::Result<String> {
    match bytes {
        Some(bytes) => Version::decode(bytes, None)
            .map(|version| version.text)
            .ok_or_else(|| anyhow::anyhow!("a binary file")),
        None => Ok(String::new()),
    }
}

/// Reads the sides of the diffs of uncommitted changes in the background (see
/// [`FileNav::read`]): HEAD's version, and the open buffer or the file.
fn read_uncommitted(editor: &Editor) -> ReadSides {
    let providers = editor.diff_providers.clone();
    let buffers: HashMap<PathBuf, (Rope, bool)> = editor
        .documents()
        .filter_map(|doc| {
            let path = doc.path()?;
            let trust_full = trust_full(editor, path);
            Some((path.to_path_buf(), (doc.text().clone(), trust_full)))
        })
        .collect();
    // the files of an entry are of one repository
    let workspace = vortex_stdx::env::current_working_dir().join("x");
    let trusted = trust_full(editor, &workspace);
    Arc::new(move |change| {
        let (base_path, path) = paths_of(change);
        let buffer = buffers.get(&path);
        let trust_full = buffer.map_or(trusted, |(_, trust_full)| *trust_full);
        let base = providers
            .get_diff_base(&base_path, trust_full)
            .or_else(|| providers.get_diff_base(&path, trust_full));
        let work = match buffer {
            Some((text, _)) => text.to_string(),
            None => text_of(std::fs::read(&path).ok())?,
        };
        Ok((text_of(base)?, work))
    })
}

/// The same for the changes of the commits from `oldest` to `newest`.
fn read_commits(
    cwd: &Path,
    oldest: &CommitInfo,
    newest: &CommitInfo,
    editor: &Editor,
) -> ReadSides {
    let providers = editor.diff_providers.clone();
    let trust_full = super::git_log::trust_full(editor, cwd);
    let cwd = cwd.to_path_buf();
    let (oldest, newest) = (format!("{}^", oldest.id), newest.id.clone());
    Arc::new(move |change| {
        let (base_path, path) = paths_of(change);
        let read =
            |id: &str, path: &Path| text_of(providers.file_at_commit(&cwd, trust_full, id, path)?);
        Ok((read(&oldest, &base_path)?, read(&newest, &path)?))
    })
}
