//! A file as it was at a commit (this fork, see `FORK.md`, "A file as it was"): `>` opens the
//! version a commit (or the newest commit of a range) left, `<` the version before it (its first
//! parent's, or the oldest commit's first parent for a range), from the lists of changes, the
//! diff of a commit and the line and file histories.
//!
//! The version opens as a read-only buffer without a file (see
//! [`vortex_view::Document::past_version`]), named `src/main.rs @ a1b2c3d` after the commit whose
//! version it is, with the commit's hunks marked against the other side as watch mode marks its
//! changes. The lists (or the diff) it was opened from wait, set aside: they come back when it
//! is closed while you look at it (`q`, `:q`, `:q!`, `:bc`), and are dropped when it leaves
//! every window or closes any other way ([`before_frame`]). It can't be edited, and insert mode is
//! refused on it ([`refuses_insert`]). Nothing is read before the key is pressed, nothing is
//! written.

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use vortex_core::{Rope, Selection};
use vortex_vcs::line_history::map_back;
use vortex_vcs::staging::{line_hunks, LineHunk};
use vortex_vcs::{CommitInfo, Version};
use vortex_view::document::Mode;
use vortex_view::editor::Action;
use vortex_view::screen::{Closed, Placement, Screen};
use vortex_view::{align_view, Align, Document, DocumentId, Editor, Past, ViewId};

use crate::compositor::{Component, Compositor};
use crate::events::{BeforeCommand, BeforeFrame};

/// The two versions around a commit: what it left, and what was there before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// `>`: the file once the commit landed.
    After,
    /// `<`: the file before the commit (its first parent's version).
    Before,
}

/// The key of each side, in the lists, the diff and the histories.
pub const AFTER_KEY: char = '>';
pub const BEFORE_KEY: char = '<';

/// Which file, around which commits.
#[derive(Clone)]
#[allow(clippy::large_enum_variant)] // built once per key press
pub enum Source {
    /// A commit, or the commits from `oldest` to `newest`: after is `newest`'s version of `path`,
    /// before is the version of `old_path` in the first parent of `oldest`, as the range's diff
    /// shows them.
    Commits {
        oldest: CommitInfo,
        newest: CommitInfo,
        path: PathBuf,
        old_path: PathBuf,
    },
    /// The uncommitted changes of `path`: after is the file itself (its buffer), before is
    /// `old_path` in HEAD.
    Uncommitted { path: PathBuf, old_path: PathBuf },
}

/// Where the version opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// At a line of the after version (from 0): a hunk of a list, mapped to the before version.
    After(u32),
    /// At a hunk whose lines start at `before` and `after` in the two versions (the diff's).
    Hunk { before: u32, after: u32 },
    /// At lines of the after version (the line history's), mapped to the before version.
    Lines(Vec<Range<u32>>),
    /// At the commit's first hunk.
    FirstHunk,
}

/// A version to open.
#[derive(Clone)]
pub struct Request {
    /// A directory in the repository.
    pub cwd: PathBuf,
    pub source: Source,
    pub side: Side,
    pub place: Place,
}

/// What a past version set aside when it opened, to come back when it is closed while focused.
pub enum Back {
    /// The lists (pickers) it was opened from.
    Lists(Vec<Box<dyn Component>>),
    /// The diff it was opened from, as it was (with the lists under it).
    Diff(Box<Screen>),
}

/// A past version that is open, and what comes back when it is closed while focused.
pub struct Aside {
    pub doc: DocumentId,
    pub back: Back,
}

/// Where the key was pressed.
pub enum From {
    /// A list (a picker on the compositor): the overlays are set aside.
    Lists,
    /// The diff in the window `view`: it is set aside as it is.
    Diff(ViewId),
}

fn relative(path: &Path) -> String {
    vortex_stdx::path::get_relative_path(path)
        .display()
        .to_string()
}

/// The text of a version, or why it can't be shown.
fn text(data: Vec<u8>, path: &Path) -> anyhow::Result<String> {
    if data.iter().take(8000).any(|&byte| byte == 0) {
        anyhow::bail!("{} is a binary file", relative(path));
    }
    String::from_utf8(data).map_err(|_| anyhow::anyhow!("{} is a binary file", relative(path)))
}

/// A version that was read: its commit and text, and the other side's text (`None` when the
/// other side has no such file: all of it is the commit's).
struct Read {
    id: String,
    short_id: String,
    path: PathBuf,
    text: String,
    other: Option<String>,
}

/// The text of `path` in the buffer open on it, else on disk.
fn current_text(editor: &Editor, path: &Path) -> Option<String> {
    match editor.document_by_path(path) {
        Some(doc) => Some(doc.text().to_string()),
        None => std::fs::read(path)
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned()),
    }
}

fn too_large(path: &Path, at: &str, size: u64) -> anyhow::Error {
    anyhow::anyhow!(
        "{} at {at} is too large to open ({} MiB)",
        relative(path),
        size.div_ceil(1024 * 1024)
    )
}

/// Reads the version `request` asks for, and the other side.
fn read(editor: &Editor, request: &Request) -> anyhow::Result<Read> {
    let trust_full = crate::commands::git_log::trust_full(editor, &request.cwd);
    let providers = &editor.diff_providers;
    let cwd = request.cwd.as_path();
    let version = |id: &str, parent: bool, path: &Path| {
        providers
            .version_at(cwd, trust_full, id, parent, path)
            .map_err(|err| anyhow::anyhow!("can't read {} from git: {err}", relative(path)))
    };
    // the other side's text, `None` where it has no such file (or it can't be read: the marks
    // are a help, not the point)
    let other = |version: anyhow::Result<Version>, path: &Path| match version {
        Ok(Version::File { data, .. }) => text(data, path).ok(),
        _ => None,
    };
    match (&request.source, request.side) {
        (
            Source::Commits {
                oldest,
                newest,
                path,
                old_path,
            },
            Side::After,
        ) => {
            let (id, short_id, data) = match version(&newest.id, false, path)? {
                Version::File { id, short_id, data } => (id, short_id, data),
                Version::Missing => anyhow::bail!(
                    "{} was deleted in {}: only its version before it exists",
                    relative(path),
                    newest.short_id
                ),
                Version::NoParent => unreachable!("not asked for a parent"),
                Version::TooLarge(size) => return Err(too_large(path, &newest.short_id, size)),
            };
            let text = text(data, path)?;
            let other = other(version(&oldest.id, true, old_path), old_path);
            Ok(Read {
                id,
                short_id,
                path: path.clone(),
                text,
                other,
            })
        }
        (
            Source::Commits {
                oldest,
                newest,
                path,
                old_path,
            },
            Side::Before,
        ) => {
            let at = format!("{}^", oldest.short_id);
            let (id, short_id, data) = match version(&oldest.id, true, old_path)? {
                Version::File { id, short_id, data } => (id, short_id, data),
                Version::NoParent => anyhow::bail!(
                    "{} is the first commit: nothing was there before it",
                    oldest.short_id
                ),
                Version::Missing => anyhow::bail!(
                    "{} was created in {}: it has no version before it",
                    relative(old_path),
                    oldest.short_id
                ),
                Version::TooLarge(size) => return Err(too_large(old_path, &at, size)),
            };
            let text = text(data, old_path)?;
            let other = other(version(&newest.id, false, path), path);
            Ok(Read {
                id,
                short_id,
                path: old_path.clone(),
                text,
                other,
            })
        }
        (Source::Uncommitted { path, old_path }, _) => {
            let (id, short_id, data) = match version("HEAD", false, old_path)? {
                Version::File { id, short_id, data } => (id, short_id, data),
                Version::Missing | Version::NoParent => anyhow::bail!(
                    "{} isn't committed yet: it has no version before its changes",
                    relative(old_path)
                ),
                Version::TooLarge(size) => return Err(too_large(old_path, "HEAD", size)),
            };
            let text = text(data, old_path)?;
            Ok(Read {
                id,
                short_id,
                path: old_path.clone(),
                text,
                other: current_text(editor, path),
            })
        }
    }
}

/// The line of the before version that line `line` of the after version comes from, by the
/// hunks from before to after: the start of the hunk it is in (or where the hunk removed
/// lines), else shifted by the lines the hunks above it added and removed.
fn to_before(line: u32, hunks: &[LineHunk]) -> u32 {
    let mut shift: i64 = 0;
    for hunk in hunks {
        if hunk.after.is_empty() && line == hunk.after.start {
            return hunk.before.start;
        }
        if line < hunk.after.start {
            break;
        }
        if line < hunk.after.end {
            let into = line - hunk.after.start;
            return hunk.before.start + into.min(hunk.before.len().saturating_sub(1) as u32);
        }
        shift = hunk.before.end as i64 - hunk.after.end as i64;
    }
    (line as i64 + shift).max(0) as u32
}

/// The line `place` opens at in the version on `side`, by the hunks from the before version to
/// the after version.
fn line_of(place: &Place, side: Side, hunks: &[LineHunk]) -> u32 {
    match (place, side) {
        (Place::After(line), Side::After) => *line,
        (Place::After(line), Side::Before) => to_before(*line, hunks),
        (Place::Hunk { after, .. }, Side::After) => *after,
        (Place::Hunk { before, .. }, Side::Before) => *before,
        (Place::Lines(lines), Side::After) => lines.first().map_or(0, |lines| lines.start),
        (Place::Lines(lines), Side::Before) => {
            let mapped = map_back(lines, hunks);
            match mapped.parent.first() {
                Some(lines) => lines.start,
                // added by the commit: where they were added
                None => to_before(lines.first().map_or(0, |lines| lines.start), hunks),
            }
        }
        (Place::FirstHunk, Side::After) => hunks.first().map_or(0, |hunk| hunk.after.start),
        (Place::FirstHunk, Side::Before) => hunks.first().map_or(0, |hunk| hunk.before.start),
    }
}

/// The past version of `past.path` at `past.commit`, if it is open.
fn find(editor: &Editor, path: &Path, commit: &str) -> Option<DocumentId> {
    editor
        .documents()
        .find(|doc| {
            doc.past()
                .is_some_and(|past| past.path == path && past.commit == commit)
        })
        .map(|doc| doc.id())
}

/// Opens the version `request` asks for over the window for documents, at its place, setting
/// aside what it was opened from (`from`) until it closes. Says why in the status line when it
/// can't: then nothing opens and nothing is set aside.
pub fn open(editor: &mut Editor, compositor: &mut Compositor, request: Request, from: From) {
    // the uncommitted changes' after is the file itself, as Enter in the diff opens it
    if let (Source::Uncommitted { path, .. }, Side::After) = (&request.source, request.side) {
        return open_current(editor, compositor, path, &request.place, from);
    }
    let read = match read(editor, &request) {
        Ok(read) => read,
        Err(err) => return editor.set_error(err.to_string()),
    };
    // the hunks from the before version to the after version
    let (before, after) = match request.side {
        Side::After => (read.other.as_deref().unwrap_or(""), read.text.as_str()),
        Side::Before => (read.text.as_str(), read.other.as_deref().unwrap_or("")),
    };
    let hunks = line_hunks(before, after);
    let line = line_of(&request.place, request.side, &hunks);

    let back = match from {
        From::Lists => Back::Lists(compositor.take_overlays()),
        From::Diff(view) => {
            let Some(screen) = take_screen(editor, view) else {
                return;
            };
            Back::Diff(Box::new(screen))
        }
    };
    let doc = match find(editor, &read.path, &read.id) {
        Some(doc) => {
            editor.switch(doc, Action::Replace);
            doc
        }
        None => {
            let name = format!("{} @ {}", relative(&read.path), read.short_id);
            let past = Past {
                path: read.path.clone(),
                commit: read.id.clone(),
                short_id: read.short_id.clone(),
                name,
            };
            let doc = Document::past_version(
                Rope::from(read.text.as_str()),
                past,
                read.other.as_deref().map(Rope::from),
                editor.config.clone(),
                editor.syn_loader.clone(),
            );
            editor.new_file_from_document(Action::Replace, doc)
        }
    };
    // a second press: what the first one set aside is stale, what this one did comes back
    let open = editor.extensions.get_or_default::<Open>();
    open.aside.retain(|aside| aside.doc != doc);
    open.aside.push(Aside { doc, back });
    go_to_line(editor, line);
}

/// Opens the version `request` asks for from a list (a picker), once the key's handling is done.
pub fn request(cx: &mut crate::compositor::Context, request: Request) {
    cx.jobs.callback(async move {
        let call = move |editor: &mut Editor, compositor: &mut Compositor| {
            open(editor, compositor, request, From::Lists)
        };
        Ok(crate::job::Callback::EditorCompositor(Box::new(call)))
    });
}

/// Takes the diff of window `view` off the screen as it is (with its lists, unlike closing it,
/// which history lightens): its window shows what it covered.
fn take_screen(editor: &mut Editor, view: ViewId) -> Option<Screen> {
    match editor.close_screen_window(view) {
        Closed::Uncovered(_, screen) => Some(screen),
        Closed::Gone => None,
    }
}

/// Puts the cursor of the focused view on `line` (the nearest line when there is no such line),
/// in the middle of the window.
fn go_to_line(editor: &mut Editor, line: u32) {
    let (view, doc) = vortex_view::current!(editor);
    let text = doc.text();
    let last = text.len_lines().saturating_sub(1);
    // the last line of a text that ends with a line break is empty: not a line of the file
    let last = if last > 0 && text.line(last).len_chars() == 0 {
        last - 1
    } else {
        last
    };
    let pos = text.line_to_char((line as usize).min(last));
    doc.set_selection(view.id, Selection::point(pos));
    align_view(doc, view, Align::Center);
}

/// The uncommitted changes' after: the file itself, at its place, as Enter in their diff opens
/// it; the lists close.
fn open_current(
    editor: &mut Editor,
    compositor: &mut Compositor,
    path: &Path,
    place: &Place,
    from: From,
) {
    match from {
        From::Lists => drop(compositor.take_overlays()),
        From::Diff(view) => crate::screens::close(editor, view),
    }
    if let Err(err) = editor.open(path, Action::Replace) {
        return editor.set_error(format!("unable to open \"{}\": {err}", relative(path)));
    }
    let line = match place {
        Place::FirstHunk => {
            let doc = vortex_view::doc!(editor);
            doc.diff_handle()
                .map(|diff| diff.load())
                .filter(|diff| !diff.is_empty())
                .map_or(0, |diff| diff.nth_hunk(0).after.start)
        }
        place => line_of(place, Side::After, &[]),
    };
    go_to_line(editor, line);
}

/// Whether the focused window shows a past version.
pub fn focused(editor: &Editor) -> Option<DocumentId> {
    let view = editor.tree.try_get(editor.tree.focus)?;
    let doc = editor.document(view.doc)?;
    doc.past().is_some().then(|| doc.id())
}

/// `q`, `:q`, `:q!` and `:bc` on the focused past version: it closes, and what it set aside
/// comes back ([`before_frame`]).
pub fn close(editor: &mut Editor, doc: DocumentId) {
    let open = editor.extensions.get_or_default::<Open>();
    open.closed.push(doc);
    // never modified: closing can't fail on unsaved changes
    let _ = editor.close_document(doc, true);
}

/// The message of an edit, or insert mode, refused on the past version `name`.
fn uneditable(name: &str) -> String {
    format!("{name} is a past version: it can't be edited")
}

/// Whether the focused buffer is a past version, which refuses insert mode: then the status line
/// says why. Every command that enters insert mode asks this first, before it changes anything
/// (see `commands::enter_insert_mode`).
pub fn refuses_insert(editor: &mut Editor) -> bool {
    let Some(doc) = focused(editor) else {
        return false;
    };
    let name = editor
        .document(doc)
        .map(|doc| doc.display_name().into_owned());
    editor.set_error(uneditable(&name.unwrap_or_default()));
    true
}

/// Kept in the editor from the first past version opened until none is left.
#[derive(Default)]
struct Open {
    aside: Vec<Aside>,
    /// The ones closed on purpose while focused (`q`, `:q`, `:q!`, `:bc`), since the last frame.
    closed: Vec<DocumentId>,
}

/// Whether a past version is open, or closed since the last frame.
pub(crate) fn any(editor: &Editor) -> bool {
    editor.extensions.has::<Open>()
}

pub(crate) fn is_focused(editor: &Editor) -> bool {
    any(editor) && focused(editor).is_some()
}

/// `q` closes a past version, as it closes the diff it can come from.
pub(crate) fn before_command(event: &mut BeforeCommand) {
    if event.name == "replay_macro" && event.editor.mode() == Mode::Normal {
        if let Some(doc) = focused(event.editor) {
            close(event.editor, doc);
            event.taken = true;
        }
    }
}

/// Before each frame:
/// - what a past version closed on purpose while focused set aside comes back ([`close`]);
/// - what one that closed any other way, or that no window shows any more (another buffer took
///   its window, its window closed), set aside is dropped: its lists' walks stop, as when a
///   picker closes. Left like that, it was left for good: closing it later brings nothing back;
/// - an edit tried on one is refused with a message.
pub(crate) fn before_frame(event: &mut BeforeFrame) {
    let (compositor, editor) = (&mut *event.compositor, &mut *event.editor);
    let Some(mut open) = editor.extensions.remove::<Open>() else {
        return;
    };
    let closed = std::mem::take(&mut open.closed);
    if !open.aside.is_empty() {
        let shown: HashSet<DocumentId> = editor.tree.all_views().map(|view| view.doc).collect();
        for aside in std::mem::take(&mut open.aside) {
            if editor.document(aside.doc).is_none() {
                if closed.contains(&aside.doc) {
                    bring_back(compositor, editor, aside.back);
                }
                continue;
            }
            if shown.contains(&aside.doc) {
                open.aside.push(aside);
            }
        }
    }
    // past versions whose lists were dropped refuse edits too
    let mut refused = None;
    let mut any = false;
    for doc in editor.documents_mut().filter(|doc| doc.past().is_some()) {
        any = true;
        if doc.take_refused_edit() {
            refused = Some(doc.display_name().into_owned());
        }
    }
    if any {
        editor.extensions.insert(open);
    }
    if let Some(name) = refused {
        editor.set_error(uneditable(&name));
    }
    // insert mode is refused on a past version before it starts; should another way into it
    // appear (none is known), it ends the usual way
    if focused(editor).is_some() && editor.mode() == Mode::Insert {
        editor.enter_normal_mode();
    }
}

/// What a past version set aside, back where it was.
fn bring_back(compositor: &mut Compositor, editor: &mut Editor, back: Back) {
    match back {
        Back::Lists(lists) => compositor.put_back(lists),
        Back::Diff(screen) => {
            let id = editor.add_screen(*screen);
            editor.open_screen(id, Placement::Cover);
        }
    }
}

/// The message of `:w` on a past version.
pub fn unwritable(editor: &Editor) -> Option<String> {
    let view = editor.tree.try_get(editor.tree.focus)?;
    let past = editor.document(view.doc)?.past()?;
    Some(format!(
        "{} is a past version: it isn't a file and can't be written",
        past.name
    ))
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_the_after_version_map_to_the_before_version() {
        // before: a b c d e f      after: a B c x d f
        let hunks = line_hunks("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nx\nd\nf\n");
        assert_eq!(to_before(0, &hunks), 0);
        // in a change: its start
        assert_eq!(to_before(1, &hunks), 1);
        assert_eq!(to_before(2, &hunks), 2);
        // added: where it was added
        assert_eq!(to_before(3, &hunks), 3);
        assert_eq!(to_before(4, &hunks), 3);
        // where lines were removed (e): the removed lines, as a list's row of a removal
        assert_eq!(to_before(5, &hunks), 4);
        // below everything: shifted
        let hunks2 = line_hunks("a\nb\nc\n", "a\nx\ny\nb\nc\n");
        assert_eq!(to_before(4, &hunks2), 2);
        assert_eq!(
            line_of(&Place::FirstHunk, Side::Before, &hunks),
            hunks[0].before.start
        );
        assert_eq!(
            line_of(
                &Place::Hunk {
                    before: 7,
                    after: 9
                },
                Side::Before,
                &hunks
            ),
            7
        );
        assert_eq!(line_of(&Place::Lines(vec![4..5]), Side::Before, &hunks), 3);
        assert_eq!(line_of(&Place::Lines(vec![4..5]), Side::After, &hunks), 4);
    }
}
