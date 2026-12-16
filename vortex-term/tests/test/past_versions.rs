//! Tests of opening a file as it was at a commit (`>` after the commit, `<` before it) from the
//! lists of changes, the diff, and the line and file histories: the buffer's text, name, place,
//! marks and rules, and what comes back when it closes.
//!
//! The repositories are made in the test, and the test runs again in a process of its own with
//! the repository as its working directory, as the tests of the line history do.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use vortex_core::diagnostic::Severity;
use vortex_term::application::Application;
use vortex_view::document::Mode;
use vortex_view::Editor;

use super::git_log::{full_id, git, id, on_screen, range, status, Repo, Session};
use super::helpers::{test_config, AppBuilder};
use super::line_history::{make_notes, notes, open_file, wait_until, Builder};

/// The focused buffer: its name and text, and the line of its cursor (from 1).
pub(super) fn focused(editor: &Editor) -> (String, String, usize) {
    let view = editor.tree.get(editor.tree.focus);
    let doc = &editor.documents[&view.doc];
    let text = doc.text().slice(..);
    let line = text.char_to_line(doc.selection(view.id).primary().cursor(text)) + 1;
    (
        doc.display_name().into_owned(),
        doc.text().to_string(),
        line,
    )
}

pub(super) fn short(work: &Path, rev: &str) -> String {
    git(work, "", &["rev-parse", "--short", rev])
        .trim()
        .to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn before_and_after_from_the_line_history() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "before_and_after_from_the_line_history",
        make_notes,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 3);
    session.open_line_history("<space>L").await;
    // the cursor on "Reword alpha again" (HEAD)
    session.keys("<lt>").await;
    let (name, text, line) = focused(&session.app.editor);
    assert_eq!(name, format!("notes.txt @ {}", short(&work, "HEAD~1")));
    assert_eq!(text, notes([2, 1, 2, 2, 1, 1]));
    assert_eq!(line, 3);
    assert!(!picker_shown(&session), "{:#?}", session.rows());

    // `q` closes it, and the line history comes back
    session.keys("q").await;
    assert!(picker_shown(&session), "{:#?}", session.rows());
    session.keys("<gt>").await;
    let (name, text, line) = focused(&session.app.editor);
    assert_eq!(name, format!("notes.txt @ {}", short(&work, "HEAD")));
    assert_eq!(text, notes([2, 1, 3, 2, 1, 1]));
    assert_eq!(line, 3);
    assert_eq!(status(&session.app), "");
}

// -- repositories ---------------------------------------------------------------------------

/// 24 lines of `notes.txt`: `line 01`...
pub(super) fn lines24() -> String {
    (1..=24).map(|n| format!("line {n:02}\n")).collect()
}

/// `lines24` as the commit "Change three places" leaves it: line 3 changed, two lines added
/// after line 10 (so the lines below move down by two), and line 21 changed (it is line 23).
pub(super) fn lines24_changed() -> String {
    let mut text = String::new();
    for n in 1..=24 {
        match n {
            3 | 21 => text += &format!("line {n:02} changed\n"),
            _ => text += &format!("line {n:02}\n"),
        }
        if n == 10 {
            text += "extra a\nextra b\n";
        }
    }
    text
}

/// `notes.txt` in HEAD of [`make_story`].
pub(super) fn head_notes() -> String {
    lines24_changed().replacen("line 01", "line 01 tweaked", 1)
}

/// `notes.txt` with an uncommitted change of its line 5 ([`make_dirty`]).
pub(super) fn edited_notes() -> String {
    head_notes().replacen("line 05", "line 05 edited", 1)
}

/// `Cargo.lock`: ten lines; the second version changes lines 4 and 8.
fn lock(version: u32) -> String {
    (1..=10)
        .map(|n| match (n, version) {
            (4 | 8, 2) => format!("lock {n:02} b\n"),
            _ => format!("lock {n:02} a\n"),
        })
        .collect()
}

const OLD: &str = "first\nsecond\nthird\nfourth\nfifth\nsixth\n";
const NEW: &str = "first\nsecond\nthird\nfourth, renamed\nfifth\nsixth\n";
const CODE: &str = "fn main() {\n    println!(\"hello\");\n}\n";
const CODE2: &str = "fn main() {\n    println!(\"hello, {}\", name());\n}\n";

/// The commits of the tests, oldest first:
/// 1. Add the files: `notes.txt` (24 lines), `other.txt`, `old.txt`, `Cargo.lock`
/// 2. Change three places: `notes.txt` has three hunks, `other.txt` one, `Cargo.lock` is collapsed
/// 3. Rename old to new: `old.txt` -> `new.txt` with a line changed
/// 4. Delete other: `other.txt` is gone
/// 5. Add the code: `extra.rs` is new
/// 6. Greet by name: `extra.rs` changes
/// 7. Add a blob: `blob.bin` is new, with a NUL byte
/// 8. Change the blob: `blob.bin` changes
/// 9. Tweak notes: line 1 of `notes.txt`
pub(super) fn make_story(parent: &Path) -> PathBuf {
    let mut repo = Builder::new(parent);
    repo.commit(
        "Add the files",
        &[
            ("notes.txt", &lines24()),
            ("other.txt", "other v1\n"),
            ("old.txt", OLD),
            ("Cargo.lock", &lock(1)),
        ],
    );
    repo.commit(
        "Change three places",
        &[
            ("notes.txt", &lines24_changed()),
            ("other.txt", "other v2\n"),
            ("Cargo.lock", &lock(2)),
        ],
    );
    std::fs::rename(repo.work.join("old.txt"), repo.work.join("new.txt")).unwrap();
    repo.commit("Rename old to new", &[("new.txt", NEW)]);
    std::fs::remove_file(repo.work.join("other.txt")).unwrap();
    repo.commit("Delete other", &[]);
    repo.commit("Add the code", &[("extra.rs", CODE)]);
    repo.commit("Greet by name", &[("extra.rs", CODE2)]);
    repo.commit("Add a blob", &[("blob.bin", "bin\0ary\n")]);
    repo.commit("Change the blob", &[("blob.bin", "bin\0ary changed\n")]);
    repo.commit("Tweak notes", &[("notes.txt", &head_notes())]);
    repo.work
}

/// [`make_story`] with an uncommitted change of line 5 of `notes.txt`.
pub(super) fn make_dirty(parent: &Path) -> PathBuf {
    let work = make_story(parent);
    std::fs::write(work.join("notes.txt"), edited_notes()).unwrap();
    work
}

/// A merge: `list.txt` has item 2 changed on main and item 8 changed on a side branch.
fn items(two: &str, eight: &str) -> String {
    (1..=10)
        .map(|n| match n {
            2 => format!("item 02{two}\n"),
            8 => format!("item 08{eight}\n"),
            _ => format!("item {n:02}\n"),
        })
        .collect()
}

pub(super) fn make_merge(parent: &Path) -> PathBuf {
    let mut repo = Builder::new(parent);
    repo.commit("Add the items", &[("list.txt", &items("", ""))]);
    git(&repo.work, "", &["checkout", "-q", "-b", "side"]);
    repo.commit("Edit item eight", &[("list.txt", &items("", " side"))]);
    git(&repo.work, "", &["checkout", "-q", "main"]);
    repo.commit("Edit item two", &[("list.txt", &items(" main", ""))]);
    git(
        &repo.work,
        "2024-03-01T12:30:00+00:00",
        &["merge", "-q", "--no-ff", "-m", "Merge the side", "side"],
    );
    repo.work
}

// -- driving the application ----------------------------------------------------------------

/// The short id of the first parent of the commit with this summary.
pub(super) fn parent_of(work: &Path, summary: &str) -> String {
    short(work, &format!("{}^", full_id(summary)))
}

/// The status line: its message and whether it is an error.
pub(super) fn said(app: &Application) -> (String, bool) {
    app.editor
        .get_status()
        .map(|(message, severity)| (message.to_string(), *severity == Severity::Error))
        .unwrap_or_default()
}

/// What the register has, if it has any value.
pub(super) fn register(app: &Application, name: char) -> Vec<String> {
    app.editor
        .registers
        .read(name, &app.editor)
        .map(|values| values.map(|value| value.into_owned()).collect())
        .unwrap_or_default()
}

/// Opens the commit log in a terminal wide enough for the info of the pickers.
pub(super) async fn open_log() -> Session {
    open_log_of("Add the files").await
}

/// [`open_log`] of a repository whose oldest commit is `oldest`. The theme is the application's:
/// a past version of a source file is highlighted, which needs the scopes of the real theme.
pub(super) async fn open_log_of(oldest: &str) -> Session {
    let app = AppBuilder::new()
        .with_config(test_config())
        .build()
        .unwrap();
    let theme = app.editor.theme.clone();
    let mut session = Session::with_app(app);
    session.app.editor.theme = theme;
    session.widen().await;
    session.keys("<space>l").await;
    let oldest = oldest.to_string();
    session
        .wait_for_screen("the log", move |rows| on_screen(rows, &oldest))
        .await;
    session
}

/// Whether a picker is on the screen, wherever it is: the buffer may be beside it.
pub(super) fn picker_shown(session: &Session) -> bool {
    session.rows().iter().any(|row| row.contains('┌'))
}

/// Moves the cursor of the log to the commit `summary`.
pub(super) async fn to_commit(session: &mut Session, summary: &str) {
    for _ in 0..16 {
        if session.cursor() == summary {
            return;
        }
        session.keys("j").await;
    }
    panic!("no commit {summary:?}: {:#?}", session.log());
}

/// Waits for a list of changes on top whose totals start with `info`.
pub(super) async fn wait_for_list(session: &mut Session, info: &str) {
    let info = info.to_string();
    wait_until(
        session,
        "the list of changes",
        Duration::from_secs(20),
        |s| picker_shown(s) && s.info().starts_with(&info),
    )
    .await;
}

/// From the log: the list of the changes of the commit `summary`.
pub(super) async fn open_list(session: &mut Session, summary: &str) {
    to_commit(session, summary).await;
    session.keys("<ret>").await;
    wait_for_list(session, &id(summary)).await;
}

/// Moves the cursor of a list of changes to a row: a hunk (`notes.txt:3`, the end of its text)
/// or a file's divider (`── notes.txt`, the start of its text).
pub(super) async fn to_row(session: &mut Session, text: &str) {
    session.keys("gg").await;
    for _ in 0..16 {
        let row = session.selected_row();
        if row == text || row.ends_with(text) || (text.starts_with("──") && row.starts_with(text))
        {
            return;
        }
        session.keys("j").await;
    }
    panic!("no row {text:?}: {:#?}", session.list());
}

/// Asserts that the focused buffer is the past version `name` with `text`, the cursor on `line`,
/// and that no picker is in front of it.
pub(super) fn assert_open(session: &Session, name: &str, text: &str, line: usize) {
    let (focused_name, focused_text, focused_line) = focused(&session.app.editor);
    assert_eq!(focused_name, name);
    assert_eq!(focused_text, text);
    assert_eq!(focused_line, line, "the cursor of {name}");
    assert!(!picker_shown(session), "{:#?}", session.rows());
    let editor = &session.app.editor;
    let view = editor.tree.get(editor.tree.focus);
    assert!(editor.documents[&view.doc].past().is_some());
}

/// The number of documents whose name is `name`.
pub(super) fn named(editor: &Editor, name: &str) -> usize {
    editor
        .documents()
        .filter(|doc| doc.display_name() == name)
        .count()
}

/// The number of past versions that are open.
pub(super) fn past_versions(editor: &Editor) -> usize {
    editor
        .documents()
        .filter(|doc| doc.past().is_some())
        .count()
}

/// The first line (from 1) of the primary selection of the focused view.
pub(super) fn selection_start(editor: &Editor) -> usize {
    let view = editor.tree.get(editor.tree.focus);
    let doc = &editor.documents[&view.doc];
    let text = doc.text().slice(..);
    text.char_to_line(doc.selection(view.id).primary().from()) + 1
}

/// The hunks a past version marks: (lines of the other side, lines of this buffer).
pub(super) fn marks(editor: &Editor) -> Vec<(Range<u32>, Range<u32>)> {
    let view = editor.tree.get(editor.tree.focus);
    let doc = &editor.documents[&view.doc];
    let diff = doc.past_marks().expect("a past version has marks").load();
    (0..diff.len())
        .map(|i| {
            let hunk = diff.nth_hunk(i);
            (hunk.before, hunk.after)
        })
        .collect()
}

/// The rows of a list as they are, to see that it comes back as it was.
pub(super) fn state(session: &Session) -> (Vec<String>, String, String) {
    (session.list(), session.selected_row(), session.info())
}

// -- the tests ------------------------------------------------------------------------------
#[tokio::test(flavor = "multi_thread")]
async fn after_and_before_from_a_commits_list_of_changes() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "after_and_before_from_a_commits_list_of_changes",
        make_story,
    ) else {
        return;
    };
    let commit = "Change three places";
    let (at, parent) = (id(commit), parent_of(&work, commit));
    let mut session = open_log().await;
    open_list(&mut session, commit).await;
    let list = state(&session);
    assert_eq!(
        list.0,
        [
            "── notes.txt  3 hunks  +4 -2",
            "-+ notes.txt:3",
            "+ notes.txt:11-12",
            "-+ notes.txt:23",
            "── other.txt  1 hunk  +1 -1",
            "-+ other.txt:1",
            "── Cargo.lock  +2 -2",
        ]
    );
    let before_the_keys = focused(&session.app.editor);

    // the first hunk, line 3: the same line in both versions
    to_row(&mut session, "notes.txt:3").await;
    session.keys("<gt>").await;
    assert_open(
        &session,
        &format!("notes.txt @ {at}"),
        &lines24_changed(),
        3,
    );
    assert_eq!(said(&session.app), (String::new(), false));
    // `q` closes it, and the list comes back as it was
    session.keys("q").await;
    assert!(picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(state(&session), state_with_row(&list, "-+ notes.txt:3"));
    assert_eq!(focused(&session.app.editor), before_the_keys);
    assert_eq!(past_versions(&session.app.editor), 0);

    session.keys("<lt>").await;
    assert_open(&session, &format!("notes.txt @ {parent}"), &lines24(), 3);
    session.keys("q").await;

    // the lines that were added: line 11 of the after version, where they were added before
    to_row(&mut session, "notes.txt:11-12").await;
    session.keys("<gt>").await;
    assert_open(
        &session,
        &format!("notes.txt @ {at}"),
        &lines24_changed(),
        11,
    );
    session.keys("q").await;
    session.keys("<lt>").await;
    assert_open(&session, &format!("notes.txt @ {parent}"), &lines24(), 11);
    session.keys("q").await;

    // below them: line 23 is line 21 before
    to_row(&mut session, "notes.txt:23").await;
    session.keys("<gt>").await;
    assert_open(
        &session,
        &format!("notes.txt @ {at}"),
        &lines24_changed(),
        23,
    );
    session.keys("q").await;
    session.keys("<lt>").await;
    assert_open(&session, &format!("notes.txt @ {parent}"), &lines24(), 21);
    session.keys("q").await;

    // another file of the commit
    to_row(&mut session, "other.txt:1").await;
    session.keys("<gt>").await;
    assert_open(&session, &format!("other.txt @ {at}"), "other v2\n", 1);
    session.keys("q").await;
    session.keys("<lt>").await;
    assert_open(&session, &format!("other.txt @ {parent}"), "other v1\n", 1);
    session.keys("q").await;
    assert!(picker_shown(&session));
    assert_eq!(session.list(), list.0);
}

/// `list` with the cursor on `row`.
fn state_with_row(
    list: &(Vec<String>, String, String),
    row: &str,
) -> (Vec<String>, String, String) {
    (list.0.clone(), row.to_string(), list.2.clone())
}

#[tokio::test(flavor = "multi_thread")]
async fn after_and_before_from_the_divider_of_a_lockfile() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "after_and_before_from_the_divider_of_a_lockfile",
        make_story,
    ) else {
        return;
    };
    let commit = "Change three places";
    let (at, parent) = (id(commit), parent_of(&work, commit));
    let mut session = open_log().await;
    open_list(&mut session, commit).await;

    // the divider of a lockfile, which has no hunk rows (the cursor stops on it): at its first
    // changed line
    to_row(&mut session, "── Cargo.lock").await;
    session.keys("<gt>").await;
    assert_open(&session, &format!("Cargo.lock @ {at}"), &lock(2), 4);
    session.keys("q").await;
    assert!(picker_shown(&session));
    assert!(session.selected_row().starts_with("── Cargo.lock"));
    session.keys("<lt>").await;
    assert_open(&session, &format!("Cargo.lock @ {parent}"), &lock(1), 4);
    session.keys("q").await;
    assert!(session.selected_row().starts_with("── Cargo.lock"));
}

#[tokio::test(flavor = "multi_thread")]
async fn after_and_before_from_the_diff_at_the_current_hunk() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "after_and_before_from_the_diff_at_the_current_hunk",
        make_story,
    ) else {
        return;
    };
    let commit = "Change three places";
    let (at, parent) = (id(commit), parent_of(&work, commit));
    let mut session = open_log().await;
    open_list(&mut session, commit).await;
    let list = state(&session);

    // the diff at the second hunk, the lines that were added
    to_row(&mut session, "notes.txt:11-12").await;
    session.keys("<ret>").await;
    session.wait_for_hunk_footer("hunk 2/3").await;
    session.keys("<gt>").await;
    assert_open(
        &session,
        &format!("notes.txt @ {at}"),
        &lines24_changed(),
        11,
    );
    // the diff is aside: nothing of it is on the screen
    assert!(
        !on_screen(&session.rows(), "hunk 2/3"),
        "{:#?}",
        session.rows()
    );
    // `q` brings the diff back, at the same hunk
    session.keys("q").await;
    session.wait_for_hunk_footer("hunk 2/3").await;
    assert_eq!(past_versions(&session.app.editor), 0);

    session.keys("<lt>").await;
    assert_open(&session, &format!("notes.txt @ {parent}"), &lines24(), 11);
    session.keys("q").await;
    session.wait_for_hunk_footer("hunk 2/3").await;

    // the third hunk: the lines of each version where it is
    session.keys("n").await;
    session.wait_for_hunk_footer("hunk 3/3").await;
    session.keys("<gt>").await;
    assert_open(
        &session,
        &format!("notes.txt @ {at}"),
        &lines24_changed(),
        23,
    );
    session.keys("q").await;
    session.wait_for_hunk_footer("hunk 3/3").await;
    session.keys("<lt>").await;
    assert_open(&session, &format!("notes.txt @ {parent}"), &lines24(), 21);
    session.keys("q").await;
    session.wait_for_hunk_footer("hunk 3/3").await;

    // and the diff closes to the list, as it does without them
    session.keys("q").await;
    assert!(picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(session.list(), list.0);
}

#[tokio::test(flavor = "multi_thread")]
async fn after_and_before_from_a_ranges_list_of_changes() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "after_and_before_from_a_ranges_list_of_changes",
        make_story,
    ) else {
        return;
    };
    // from "Tweak notes" down to "Change three places": eight commits
    let (oldest, newest) = ("Change three places", "Tweak notes");
    let parent_of_oldest = parent_of(&work, oldest);
    let newest_id = id(newest);
    let mut session = open_log().await;
    to_commit(&mut session, newest).await;
    session.keys("vjjjjjjj<ret>").await;
    wait_for_list(&mut session, &range(oldest, newest, 8)).await;
    let list = session.list();
    assert!(
        list.iter().any(|row| row.ends_with("notes.txt:23")),
        "{list:#?}"
    );

    // the newest commit's version, and the version before the oldest one
    to_row(&mut session, "notes.txt:23").await;
    session.keys("<gt>").await;
    assert_open(
        &session,
        &format!("notes.txt @ {newest_id}"),
        &head_notes(),
        23,
    );
    session.keys("q").await;
    assert_eq!(session.list(), list);
    session.keys("<lt>").await;
    assert_open(
        &session,
        &format!("notes.txt @ {parent_of_oldest}"),
        &lines24(),
        21,
    );
    session.keys("q").await;
    assert_eq!(session.list(), list);

    // the first line was only changed by the newest commit
    to_row(&mut session, "notes.txt:1").await;
    session.keys("<gt>").await;
    assert_open(
        &session,
        &format!("notes.txt @ {newest_id}"),
        &head_notes(),
        1,
    );
    session.keys("q").await;
    session.keys("<lt>").await;
    assert_open(
        &session,
        &format!("notes.txt @ {parent_of_oldest}"),
        &lines24(),
        1,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn before_a_merge_commit_is_its_first_parents_version() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "before_a_merge_commit_is_its_first_parents_version",
        make_merge,
    ) else {
        return;
    };
    let merge = "Merge the side";
    let mut session = open_log_of("Add the items").await;
    open_list(&mut session, merge).await;
    // what the side brought, compared with the first parent (main)
    assert_eq!(
        session.list(),
        ["── list.txt  1 hunk  +1 -1", "-+ list.txt:8"]
    );
    session.keys("<lt>").await;
    assert_open(
        &session,
        &format!("list.txt @ {}", short(&work, "HEAD^1")),
        &items(" main", ""),
        8,
    );
    // the second parent's version is not what it opens
    assert_ne!(short(&work, "HEAD^1"), short(&work, "HEAD^2"));
    session.keys("q").await;
    session.keys("<gt>").await;
    assert_open(
        &session,
        &format!("list.txt @ {}", short(&work, "HEAD")),
        &items(" main", " side"),
        8,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_uncommitted_list_opens_the_file_itself_after_the_changes() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "the_uncommitted_list_opens_the_file_itself_after_the_changes",
        make_dirty,
    ) else {
        return;
    };
    let mut session = open_log().await;
    session
        .wait_for_screen("the uncommitted changes", |rows| {
            on_screen(rows, "Uncommitted changes") && !on_screen(rows, "(none)")
        })
        .await;
    session.open_uncommitted_files().await;
    to_row(&mut session, "notes.txt:5").await;
    session.keys("<gt>").await;
    // the file itself: the plain name, a path, and no list on top
    assert_open_file(&session, "notes.txt", &edited_notes(), 5);
    assert_eq!(said(&session.app), (String::new(), false));
    // it is editable
    session.keys("A!<esc>").await;
    let (_, text, _) = focused(&session.app.editor);
    assert_eq!(text, edited_notes().replacen("edited", "edited!", 1));
    assert_eq!(past_versions(&session.app.editor), 0);
}

/// Like [`assert_open`], for the file itself: a buffer with a path, not a past version.
pub(super) fn assert_open_file(session: &Session, name: &str, text: &str, line: usize) {
    let (focused_name, focused_text, focused_line) = focused(&session.app.editor);
    assert_eq!(focused_name, name);
    assert_eq!(focused_text, text);
    assert_eq!(focused_line, line);
    assert!(!picker_shown(session), "{:#?}", session.rows());
    let editor = &session.app.editor;
    let view = editor.tree.get(editor.tree.focus);
    let doc = &editor.documents[&view.doc];
    assert!(doc.past().is_none());
    assert!(doc.path().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_uncommitted_list_opens_heads_version_before_the_changes() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "the_uncommitted_list_opens_heads_version_before_the_changes",
        make_dirty,
    ) else {
        return;
    };
    let mut session = open_log().await;
    session
        .wait_for_screen("the uncommitted changes", |rows| {
            on_screen(rows, "Uncommitted changes") && !on_screen(rows, "(none)")
        })
        .await;
    session.open_uncommitted_files().await;
    let list = state(&session);
    to_row(&mut session, "notes.txt:5").await;
    session.keys("<lt>").await;
    assert_open(
        &session,
        &format!("notes.txt @ {}", short(&work, "HEAD")),
        &head_notes(),
        5,
    );
    // what the buffer changed is marked against the file
    wait_until(&mut session, "the marks", Duration::from_secs(20), |s| {
        marks(&s.app.editor).len() == 1
    })
    .await;
    assert_eq!(marks(&session.app.editor)[0].1, 4..5);
    session.keys("q").await;
    assert_eq!(session.list(), list.0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_line_historys_uncommitted_row_opens_the_file_and_heads_version() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "the_line_historys_uncommitted_row_opens_the_file_and_heads_version",
        make_dirty,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 5);
    session.open_line_history("<space>L").await;
    session.keys("<lt>").await;
    assert_open(
        &session,
        &format!("notes.txt @ {}", short(&work, "HEAD")),
        &head_notes(),
        5,
    );
    session.keys("q").await;
    assert!(picker_shown(&session), "{:#?}", session.rows());
    session.keys("<gt>").await;
    assert_open_file(&session, "notes.txt", &edited_notes(), 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn deleted_created_and_first_commit_files_say_why_they_cant_open() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "deleted_created_and_first_commit_files_say_why_they_cant_open",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log().await;
    let before_the_keys = focused(&session.app.editor);

    // a file the commit deleted: only its version before it exists
    let deleted = "Delete other";
    open_list(&mut session, deleted).await;
    let list = state(&session);
    session.keys("<gt>").await;
    assert_eq!(
        said(&session.app),
        (
            format!(
                "other.txt was deleted in {}: only its version before it exists",
                id(deleted)
            ),
            true
        )
    );
    assert!(picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(state(&session), list);
    assert_eq!(focused(&session.app.editor), before_the_keys);
    assert_eq!(past_versions(&session.app.editor), 0);
    session.keys("<lt>").await;
    assert_open(
        &session,
        &format!("other.txt @ {}", parent_of(&work, deleted)),
        "other v2\n",
        1,
    );
    session.keys("q").await;
    session.keys("<esc>").await;

    // a file the commit created: no version before it
    let created = "Add the code";
    session.app.editor.clear_status();
    open_list(&mut session, created).await;
    let list = state(&session);
    session.keys("<lt>").await;
    assert_eq!(
        said(&session.app),
        (
            format!(
                "extra.rs was created in {}: it has no version before it",
                id(created)
            ),
            true
        )
    );
    assert!(picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(state(&session), list);
    assert_eq!(focused(&session.app.editor), before_the_keys);
    session.keys("<gt>").await;
    assert_open(&session, &format!("extra.rs @ {}", id(created)), CODE, 1);
    session.keys("q").await;
    session.keys("<esc>").await;

    // the first commit has no parent
    let first = "Add the files";
    session.app.editor.clear_status();
    open_list(&mut session, first).await;
    let list = state(&session);
    to_row(&mut session, "notes.txt:1-24").await;
    session.keys("<lt>").await;
    assert_eq!(
        said(&session.app),
        (
            format!(
                "{} is the first commit: nothing was there before it",
                id(first)
            ),
            true
        )
    );
    assert!(picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(past_versions(&session.app.editor), 0);
    assert_eq!(focused(&session.app.editor), before_the_keys);
    let _ = list;
    session.keys("<gt>").await;
    assert_open(
        &session,
        &format!("notes.txt @ {}", id(first)),
        &lines24(),
        1,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rename_opens_the_old_path_before_it() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "a_rename_opens_the_old_path_before_it",
        make_story,
    ) else {
        return;
    };
    let commit = "Rename old to new";
    let (at, parent) = (id(commit), parent_of(&work, commit));
    let mut session = open_log().await;
    open_list(&mut session, commit).await;
    session.keys("<lt>").await;
    // the old path in the parent, with the old text, at the line that changed
    assert_open(&session, &format!("old.txt @ {parent}"), OLD, 4);
    session.keys("q").await;
    session.keys("<gt>").await;
    assert_open(&session, &format!("new.txt @ {at}"), NEW, 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn pressing_again_on_the_same_version_reuses_its_buffer() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "pressing_again_on_the_same_version_reuses_its_buffer",
        make_story,
    ) else {
        return;
    };
    let commit = "Change three places";
    let name = format!("notes.txt @ {}", id(commit));
    let mut session = open_log().await;
    open_list(&mut session, commit).await;
    to_row(&mut session, "notes.txt:3").await;
    session.keys("<gt>").await;
    assert_eq!(named(&session.app.editor, &name), 1);
    let first = session
        .app
        .editor
        .tree
        .get(session.app.editor.tree.focus)
        .doc;

    // the list is aside: a new one, over the version, opens it again
    session.keys("<space>l").await;
    session
        .wait_for_screen("the log", |rows| on_screen(rows, "Add the files"))
        .await;
    open_list(&mut session, commit).await;
    to_row(&mut session, "notes.txt:11-12").await;
    session.keys("<gt>").await;
    assert_eq!(named(&session.app.editor, &name), 1);
    assert_eq!(past_versions(&session.app.editor), 1);
    let again = session
        .app
        .editor
        .tree
        .get(session.app.editor.tree.focus)
        .doc;
    assert_eq!(first, again);
    // at the line of the hunk it was pressed on
    assert_open(&session, &name, &lines24_changed(), 11);

    // closing it brings back the lists of the second press, once
    session.keys("q").await;
    assert_eq!(named(&session.app.editor, &name), 0);
    assert!(picker_shown(&session), "{:#?}", session.rows());
    session.keys("<esc><esc>").await;
    assert!(!picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(past_versions(&session.app.editor), 0);
}

/// Opens `notes.txt` of "Change three places" as it was after, from its list.
pub(super) async fn open_after(session: &mut Session, commit: &str) {
    open_list(session, commit).await;
    to_row(session, "notes.txt:3").await;
    session.keys("<gt>").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn every_edit_of_a_past_version_is_refused_and_it_cant_be_written() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "every_edit_of_a_past_version_is_refused_and_it_cant_be_written",
        make_story,
    ) else {
        return;
    };
    let commit = "Change three places";
    let name = format!("notes.txt @ {}", id(commit));
    let refused = (
        format!("{name} is a past version: it can't be edited"),
        true,
    );
    let mut session = open_log().await;
    open_after(&mut session, commit).await;
    assert_open(&session, &name, &lines24_changed(), 3);

    // insert mode: it doesn't stay, and nothing is typed
    session.app.editor.clear_status();
    session.keys("i").await;
    assert_eq!(session.app.editor.mode(), Mode::Normal);
    assert_eq!(said(&session.app), refused);
    assert_eq!(focused(&session.app.editor).1, lines24_changed());

    // deleting, and pasting what was yanked
    session.app.editor.clear_status();
    session.keys("d").await;
    assert_eq!(said(&session.app), refused);
    assert_eq!(focused(&session.app.editor).1, lines24_changed());
    session.keys("xy").await;
    assert_eq!(register(&session.app, '"'), ["line 03 changed\n"]);
    session.app.editor.clear_status();
    session.keys("p").await;
    assert_eq!(said(&session.app), refused);
    assert_eq!(focused(&session.app.editor).1, lines24_changed());

    // a typable command that formats: whatever it says, the text stays
    session.keys(":format<ret>").await;
    assert_eq!(focused(&session.app.editor).1, lines24_changed());

    // typing after `i`
    session.app.editor.clear_status();
    session.keys("ihello").await;
    assert_eq!(session.app.editor.mode(), Mode::Normal);
    assert_eq!(said(&session.app), refused);
    session.keys("<esc>").await;
    assert_eq!(session.app.editor.mode(), Mode::Normal);
    assert_eq!(focused(&session.app.editor).1, lines24_changed());

    // it isn't a file: `:w` and `:w path` write nothing
    // (a typable command's error has the command's name in front of it)
    let unwritable = format!("{name} is a past version: it isn't a file and can't be written");
    let unwritten = |app: &Application| {
        let (message, error) = said(app);
        assert!(error, "{message:?}");
        assert_eq!(message.strip_prefix("'write': "), Some(unwritable.as_str()));
    };
    session.app.editor.clear_status();
    session.keys(":w<ret>").await;
    unwritten(&session.app);
    session.app.editor.clear_status();
    session.keys(":w written.txt<ret>").await;
    unwritten(&session.app);
    assert!(!work.join("written.txt").exists());
    assert_eq!(
        std::fs::read_to_string(work.join("notes.txt")).unwrap(),
        head_notes()
    );
    assert_eq!(focused(&session.app.editor).1, lines24_changed());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_past_version_can_be_selected_searched_and_yanked() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "a_past_version_can_be_selected_searched_and_yanked",
        make_story,
    ) else {
        return;
    };
    let commit = "Change three places";
    let at = id(commit);
    let mut session = open_log().await;
    open_after(&mut session, commit).await;

    // `x` selects the line, `y` yanks it
    session.keys("xy").await;
    assert_eq!(register(&session.app, '"'), ["line 03 changed\n"]);
    // `%` selects everything
    session.keys("%y").await;
    assert_eq!(register(&session.app, '"'), [lines24_changed()]);
    assert_eq!(focused(&session.app.editor).1, lines24_changed());

    // `/` moves the cursor
    session.keys("<esc>gg/line 17<ret>").await;
    assert_eq!(focused(&session.app.editor).2, 19);
    session.keys("y").await;
    assert_eq!(register(&session.app, '"'), ["line 17"]);

    // the place of the cursor says the commit: a line, and a range of lines
    session.keys("<esc>gg2j<space>:").await;
    assert_eq!(register(&session.app, '+'), [format!("notes.txt:3 @ {at}")]);
    assert_eq!(said(&session.app).0, format!("yanked notes.txt:3 @ {at}"));
    session.keys("xx<space>:").await;
    assert_eq!(
        register(&session.app, '+'),
        [format!("notes.txt:3-4 @ {at}")]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_commits_hunks_are_marked_on_both_versions() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "the_commits_hunks_are_marked_on_both_versions",
        make_story,
    ) else {
        return;
    };
    let commit = "Change three places";
    let mut session = open_log().await;
    open_after(&mut session, commit).await;
    wait_until(&mut session, "the marks", Duration::from_secs(20), |s| {
        marks(&s.app.editor).len() == 3
    })
    .await;
    // the lines the commit added or changed are the marked ones (the other side's lines first)
    assert_eq!(
        marks(&session.app.editor),
        [(2..3, 2..3), (10..10, 10..12), (20..21, 22..23)]
    );
    {
        let editor = &session.app.editor;
        let view = editor.tree.get(editor.tree.focus);
        // the gutter of the file's own changes is off
        assert!(editor.documents[&view.doc].diff_handle().is_none());
    }
    // `]g` goes from marked hunk to marked hunk
    session.keys("gg]g").await;
    assert_eq!(selection_start(&session.app.editor), 3);
    session.keys("]g").await;
    assert_eq!(selection_start(&session.app.editor), 11);
    session.keys("]g").await;
    assert_eq!(selection_start(&session.app.editor), 23);
    session.keys("[g").await;
    assert_eq!(selection_start(&session.app.editor), 11);
    session.keys("q").await;

    // before: the roles swap, the lines the commit changed or removed are the marked ones
    session.keys("<lt>").await;
    wait_until(&mut session, "the marks", Duration::from_secs(20), |s| {
        marks(&s.app.editor).len() == 3
    })
    .await;
    assert_eq!(
        marks(&session.app.editor),
        [(2..3, 2..3), (10..12, 10..10), (22..23, 20..21)]
    );
    {
        let editor = &session.app.editor;
        let view = editor.tree.get(editor.tree.focus);
        assert!(editor.documents[&view.doc].diff_handle().is_none());
    }
    session.keys("gg]g").await;
    assert_eq!(selection_start(&session.app.editor), 3);
    session.keys("]g").await;
    assert_eq!(selection_start(&session.app.editor), 11);
    session.keys("]g").await;
    assert_eq!(selection_start(&session.app.editor), 21);
    session.keys("[g").await;
    assert_eq!(selection_start(&session.app.editor), 11);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_past_version_has_no_language_server_and_the_language_of_its_path() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "a_past_version_has_no_language_server_and_the_language_of_its_path",
        make_story,
    ) else {
        return;
    };
    let commit = "Greet by name";
    let mut session = open_log().await;
    open_list(&mut session, commit).await;
    session.keys("<gt>").await;
    assert_open(&session, &format!("extra.rs @ {}", id(commit)), CODE2, 2);
    {
        let editor = &session.app.editor;
        let view = editor.tree.get(editor.tree.focus);
        let doc = &editor.documents[&view.doc];
        assert_eq!(doc.language_name(), Some("rust"));
        assert_eq!(doc.language_servers().count(), 0);
        assert!(doc.path().is_none());
    }
    session.keys("q").await;
    session.keys("<lt>").await;
    assert_open(
        &session,
        &format!("extra.rs @ {}", parent_of(&work, commit)),
        CODE,
        2,
    );
    let editor = &session.app.editor;
    let view = editor.tree.get(editor.tree.focus);
    let doc = &editor.documents[&view.doc];
    assert_eq!(doc.language_name(), Some("rust"));
    assert_eq!(doc.language_servers().count(), 0);
    assert!(doc.path().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_a_past_version_with_commands_brings_back_what_it_hid() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "closing_a_past_version_with_commands_brings_back_what_it_hid",
        make_story,
    ) else {
        return;
    };
    let commit = "Change three places";
    let name = format!("notes.txt @ {}", id(commit));
    let mut session = open_log().await;
    open_list(&mut session, commit).await;
    let list = session.list();
    let before_the_keys = focused(&session.app.editor);
    for close in [":q<ret>", ":q!<ret>", ":bc<ret>"] {
        to_row(&mut session, "notes.txt:11-12").await;
        session.keys("<gt>").await;
        assert_open(&session, &name, &lines24_changed(), 11);
        session.keys(close).await;
        assert!(picker_shown(&session), "{close}: {:#?}", session.rows());
        assert_eq!(session.list(), list, "{close}");
        assert_eq!(session.selected_row(), "+ notes.txt:11-12", "{close}");
        assert_eq!(named(&session.app.editor, &name), 0, "{close}");
        assert_eq!(focused(&session.app.editor), before_the_keys, "{close}");
        assert!(!said(&session.app).1, "{close}: {:?}", said(&session.app));
    }

    // the diff comes back the same way
    to_row(&mut session, "notes.txt:23").await;
    session.keys("<ret>").await;
    session.wait_for_hunk_footer("hunk 3/3").await;
    for close in [":q<ret>", ":q!<ret>", ":bc<ret>"] {
        session.keys("<lt>").await;
        assert_open(
            &session,
            &format!("notes.txt @ {}", parent_of(&_work_of(), commit)),
            &lines24(),
            21,
        );
        session.keys(close).await;
        session.wait_for_hunk_footer("hunk 3/3").await;
        assert_eq!(past_versions(&session.app.editor), 0, "{close}");
    }
    session.keys("q").await;
    assert_eq!(session.list(), list);
}

fn _work_of() -> PathBuf {
    vortex_stdx::env::current_working_dir()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_binary_file_is_not_opened() {
    let Some(work) = Repo::enter_with(module_path!(), "a_binary_file_is_not_opened", make_story)
    else {
        return;
    };
    let mut session = open_log().await;
    let before_the_keys = focused(&session.app.editor);

    // changed: both versions have the NUL byte
    let changed = "Change the blob";
    open_list(&mut session, changed).await;
    let list = state(&session);
    for key in ["<gt>", "<lt>"] {
        session.app.editor.clear_status();
        session.keys(key).await;
        assert_eq!(
            said(&session.app),
            ("blob.bin is a binary file".to_string(), true),
            "{key}"
        );
        assert!(picker_shown(&session), "{:#?}", session.rows());
        assert_eq!(state(&session), list);
        assert_eq!(focused(&session.app.editor), before_the_keys);
        assert_eq!(past_versions(&session.app.editor), 0);
    }
    session.keys("<esc>").await;

    // created: its version after is binary
    let created = "Add a blob";
    session.app.editor.clear_status();
    open_list(&mut session, created).await;
    session.keys("<gt>").await;
    assert_eq!(
        said(&session.app),
        ("blob.bin is a binary file".to_string(), true)
    );
    assert!(picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(past_versions(&session.app.editor), 0);
    let _ = work;
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_after_a_refused_edit_changes_nothing() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "undo_after_a_refused_edit_changes_nothing",
        make_story,
    ) else {
        return;
    };
    let commit = "Change three places";
    let mut session = open_log().await;
    open_after(&mut session, commit).await;
    session.keys("d").await;
    assert_eq!(focused(&session.app.editor).1, lines24_changed());
    session.keys("u").await;
    assert_eq!(focused(&session.app.editor).1, lines24_changed());
    session.keys("U").await;
    assert_eq!(focused(&session.app.editor).1, lines24_changed());
}

#[tokio::test(flavor = "multi_thread")]
async fn two_refused_edits_in_a_row_are_both_refused() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "two_refused_edits_in_a_row_are_both_refused",
        make_story,
    ) else {
        return;
    };
    let commit = "Change three places";
    let name = format!("notes.txt @ {}", id(commit));
    let mut session = open_log().await;
    open_after(&mut session, commit).await;
    // `o` opens a line: refused, and the insert mode it starts doesn't stay
    session.keys("o").await;
    assert_eq!(session.app.editor.mode(), Mode::Normal);
    session.app.editor.clear_status();
    session.keys("d").await;
    assert_eq!(
        said(&session.app),
        (
            format!("{name} is a past version: it can't be edited"),
            true
        )
    );
    assert_eq!(focused(&session.app.editor).1, lines24_changed());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_edit_leaves_the_past_version_unmodified() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "a_refused_edit_leaves_the_past_version_unmodified",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log().await;
    open_after(&mut session, "Change three places").await;
    session.keys("d").await;
    let editor = &session.app.editor;
    let view = editor.tree.get(editor.tree.focus);
    assert!(!editor.documents[&view.doc].is_modified());
}
