//! Tests of the file history (`%` then `Space L`, `:file-history`): the commits that changed the
//! file, and `%` in the picker, which switches between it and the line history.
//!
//! The repositories are made in the test, and the test runs again in a process of its own with
//! the repository as its working directory, as the tests of the line history do.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use vortex_term::commands::line_history::walks_running;
use vortex_view::Editor;

use super::git_log::{git, id, on_screen, prompt, range, status, Repo, Session, UNCOMMITTED};
use super::line_history::{
    big, info, listed, make_hunks, make_notes, notes, open_file, picker_is_open, wait_until,
    walk_ended, Builder,
};

// -- repositories ---------------------------------------------------------------------------

/// A scratch line (at the end) that one commit adds and the next removes: no line of today's file
/// has them in its history.
fn make_gone(parent: &Path) -> PathBuf {
    let mut repo = Builder::new(parent);
    let plain = notes([1; 6]);
    let with_scratch = { format!("{plain}scratch\n") };
    repo.commit("Add the notes", &[("notes.txt", &plain)]);
    repo.commit("Add a scratch line", &[("notes.txt", &with_scratch)]);
    repo.commit("Drop the scratch line", &[("notes.txt", &plain)]);
    repo.commit("Reword alpha", &[("notes.txt", &notes([1, 1, 2, 1, 1, 1]))]);
    repo.work
}

/// `notes.txt` renamed to `journal.txt` between two edits.
fn make_renamed(parent: &Path) -> PathBuf {
    let mut repo = Builder::new(parent);
    repo.commit("Add the notes", &[("notes.txt", &notes([1; 6]))]);
    repo.commit("Fix beta", &[("notes.txt", &notes([1, 1, 1, 2, 1, 1]))]);
    std::fs::rename(repo.work.join("notes.txt"), repo.work.join("journal.txt")).unwrap();
    repo.commit("Rename the notes", &[]);
    repo.commit(
        "Reword alpha",
        &[("journal.txt", &notes([1, 1, 2, 2, 1, 1]))],
    );
    repo.work
}

/// A file that is deleted, and added again.
fn make_readded(parent: &Path) -> PathBuf {
    let mut repo = Builder::new(parent);
    repo.commit(
        "Add the notes",
        &[("notes.txt", &notes([1; 6])), ("other.txt", "other v1\n")],
    );
    repo.commit("Reword alpha", &[("notes.txt", &notes([1, 1, 2, 1, 1, 1]))]);
    std::fs::remove_file(repo.work.join("notes.txt")).unwrap();
    repo.commit("Delete the notes", &[]);
    repo.commit("Update other", &[("other.txt", "other v2\n")]);
    repo.commit("Bring the notes back", &[("notes.txt", &notes([3; 6]))]);
    repo.work
}

fn merge(repo: &mut Builder, branch: &str, summary: &str) {
    repo.minute += 1;
    let date = format!("2024-03-01T12:{:02}:00+00:00", repo.minute);
    git(
        &repo.work,
        &date,
        &["merge", "-q", "--no-ff", "-m", summary, branch],
    );
}

/// Two merges into `main`: the first brings a branch that is the only one that changed
/// `notes.txt` (the merge's file is the branch's), the second one brings a change of another
/// line than the one `main` changed (the merge's file is neither parent's).
fn make_merges(parent: &Path) -> PathBuf {
    let mut repo = Builder::new(parent);
    repo.commit(
        "Add the notes",
        &[("notes.txt", &notes([1; 6])), ("other.txt", "other v1\n")],
    );
    git(&repo.work, "", &["checkout", "-q", "-b", "side-one"]);
    repo.commit(
        "Side one: reword alpha",
        &[("notes.txt", &notes([1, 1, 2, 1, 1, 1]))],
    );
    git(&repo.work, "", &["checkout", "-q", "main"]);
    repo.commit("Main: update other", &[("other.txt", "other v2\n")]);
    merge(&mut repo, "side-one", "Merge side one");

    git(&repo.work, "", &["checkout", "-q", "-b", "side-two"]);
    repo.commit(
        "Side two: fix delta",
        &[("notes.txt", &notes([1, 1, 2, 1, 1, 2]))],
    );
    git(&repo.work, "", &["checkout", "-q", "main"]);
    repo.commit(
        "Main: reword title",
        &[("notes.txt", &notes([2, 1, 2, 1, 1, 1]))],
    );
    merge(&mut repo, "side-two", "Merge side two");
    repo.commit(
        "Main: reword gamma",
        &[("notes.txt", &notes([2, 1, 2, 1, 2, 2]))],
    );
    repo.work
}

// -- helpers --------------------------------------------------------------------------------

/// The rows listed, without ` (added)` and ` (deleted)`.
fn plain(session: &Session) -> Vec<String> {
    listed(session)
        .into_iter()
        .map(|row| {
            row.trim_end_matches(" (added)")
                .trim_end_matches(" (deleted)")
                .to_string()
        })
        .collect()
}

/// What `git log` lists for `path`, newest first.
fn git_summaries(work: &Path, args: &[&str]) -> Vec<String> {
    let mut all = vec!["log", "--format=%s"];
    all.extend_from_slice(args);
    git(work, "", &all).lines().map(str::to_string).collect()
}

/// The focused buffer: its name and text, and the line of its cursor (from 1).
fn focused(editor: &Editor) -> (String, String, usize) {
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

fn short(work: &Path, rev: &str) -> String {
    git(work, "", &["rev-parse", "--short", rev])
        .trim()
        .to_string()
}

/// Opens the file history of `file` at the line `line`, with `%<space>L`.
async fn file_history(work: &Path, file: &str, line: usize) -> Session {
    let mut session = open_file(&work.join(file), line);
    session.open_line_history("%<space>L").await;
    session
}

/// Waits for the walk of the history shown to end, after a `%`.
async fn wait_for_walk(session: &mut Session) {
    wait_until(session, "the walk", Duration::from_secs(20), walk_ended).await;
}

/// The summary of the commit under the cursor (the list has the preview beside it).
fn cursor(session: &Session) -> String {
    let log = session.log();
    let row = log
        .iter()
        .map(|row| row.split("││").next().unwrap())
        .find(|row| row.starts_with(" > "))
        .unwrap_or_else(|| panic!("no cursor: {log:#?}"));
    if row.contains(UNCOMMITTED) {
        return UNCOMMITTED.to_string();
    }
    let (_, summary) = row.split_once("Jane Doe").unwrap();
    summary.trim().trim_end_matches(" (added)").to_string()
}

/// The keys of the `?` help, closed after.
async fn help_rows(session: &mut Session) -> Vec<String> {
    session.keys("?").await;
    let rows = session.rows();
    session.keys("j").await;
    rows
}

// -- which history opens --------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn the_cursors_line_opens_the_line_history_and_select_all_the_file_history() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "the_cursors_line_opens_the_line_history_and_select_all_the_file_history",
        make_notes,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 3);
    session.open_line_history("<space>L").await;
    assert_eq!(listed(&session).len(), 3, "{:#?}", session.log());
    let line_info = info(&session);
    assert!(
        line_info.contains("notes.txt:3 · lines · 3 commits"),
        "{line_info:?}"
    );
    session.keys("<esc>").await;
    assert!(!picker_is_open(&session));

    // `%` selects every line: the file
    session.open_line_history("%<space>L").await;
    assert_eq!(
        listed(&session),
        [
            "Reword alpha again",
            "Fix beta",
            "Reword alpha",
            "Rename the title",
            "Add the notes (added)"
        ],
        "{:#?}",
        session.log()
    );
    let file_info = info(&session);
    assert!(
        file_info.contains("notes.txt · file · 5 commits"),
        "{file_info:?}"
    );
    assert_eq!(status(&session.app), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn any_selection_that_covers_every_line_opens_the_file_history() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "any_selection_that_covers_every_line_opens_the_file_history",
        make_notes,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 1);
    // all six lines, taken a line at a time
    session.open_line_history("xxxxxx<space>L").await;
    let file_info = info(&session);
    assert!(
        file_info.contains("notes.txt · file · 5 commits"),
        "{file_info:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_selection_of_some_lines_opens_the_line_history() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "a_selection_of_some_lines_opens_the_line_history",
        make_notes,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 1);
    // lines 1 to 5 of 6
    session.open_line_history("xxxxx<space>L").await;
    let line_info = info(&session);
    assert!(
        line_info.contains("notes.txt:1-5 · lines · "),
        "{line_info:?}"
    );
    assert!(!line_info.contains("· file ·"), "{line_info:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_typable_commands_follow_the_same_rule() {
    // (one application per test: the commands typed in a second one do nothing)
    let Some(work) = Repo::enter_with(
        module_path!(),
        "the_typable_commands_follow_the_same_rule",
        make_notes,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 3);
    // `:file-history` is the file's history with the cursor on a line
    session.open_line_history(":file-history<ret>").await;
    let file_info = info(&session);
    assert!(
        file_info.contains("notes.txt · file · 5 commits"),
        "{file_info:?}"
    );
    assert_eq!(listed(&session).len(), 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn line_history_command_with_everything_selected_opens_the_file_history() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "line_history_command_with_everything_selected_opens_the_file_history",
        make_notes,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 3);
    session.open_line_history("%:line-history<ret>").await;
    let file_info = info(&session);
    assert!(
        file_info.contains("notes.txt · file · 5 commits"),
        "{file_info:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn line_history_command_on_a_line_opens_the_line_history() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "line_history_command_on_a_line_opens_the_line_history",
        make_notes,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 3);
    session.open_line_history(":line-history<ret>").await;
    let line_info = info(&session);
    assert!(
        line_info.contains("notes.txt:3 · lines · 3 commits"),
        "{line_info:?}"
    );
}

// -- what the file history lists ------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn the_file_history_lists_commits_whose_changes_are_gone_today() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "the_file_history_lists_commits_whose_changes_are_gone_today",
        make_gone,
    ) else {
        return;
    };
    let mut session = file_history(&work, "notes.txt", 1).await;
    let expected = git_summaries(&work, &["--", "notes.txt"]);
    assert_eq!(expected.len(), 4, "{expected:?}");
    assert_eq!(plain(&session), expected, "{:#?}", session.log());
    let file_info = info(&session);
    assert!(
        file_info.contains("notes.txt · file · 4 commits"),
        "{file_info:?}"
    );

    // the line history of all the lines has the commits that touch a line that is still there
    session.keys("%").await;
    wait_for_walk(&mut session).await;
    let lines = plain(&session);
    assert_eq!(
        lines,
        ["Reword alpha", "Add the notes"],
        "{:#?}",
        session.log()
    );
    let line_info = info(&session);
    assert!(
        line_info.contains("notes.txt:1-6 · lines · 2 commits"),
        "{line_info:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_commit_that_created_the_file_is_marked_added() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "the_commit_that_created_the_file_is_marked_added",
        make_notes,
    ) else {
        return;
    };
    let session = file_history(&work, "notes.txt", 1).await;
    let rows = listed(&session);
    assert_eq!(rows.len(), 5, "{rows:?}");
    assert_eq!(rows[4], "Add the notes (added)", "{rows:?}");
    assert_eq!(
        rows.iter().filter(|row| row.contains("(added)")).count(),
        1,
        "{rows:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_deleted_and_added_again_shows_both_marks() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "a_file_deleted_and_added_again_shows_both_marks",
        make_readded,
    ) else {
        return;
    };
    let session = file_history(&work, "notes.txt", 1).await;
    let rows = listed(&session);
    assert_eq!(
        rows,
        [
            "Bring the notes back (added)",
            "Delete the notes (deleted)",
            "Reword alpha",
            "Add the notes (added)"
        ],
        "{:#?}",
        session.log()
    );
    let expected = git_summaries(&work, &["--", "notes.txt"]);
    assert_eq!(plain(&session), expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_history_goes_on_under_the_old_path_after_a_rename() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "the_history_goes_on_under_the_old_path_after_a_rename",
        make_renamed,
    ) else {
        return;
    };
    let session = file_history(&work, "journal.txt", 1).await;
    let expected = git_summaries(&work, &["--follow", "--", "journal.txt"]);
    assert_eq!(expected.len(), 4, "{expected:?}");
    assert_eq!(plain(&session), expected, "{:#?}", session.log());
    assert!(
        plain(&session).contains(&"Rename the notes".to_string()),
        "{:#?}",
        session.log()
    );
    let rows = listed(&session);
    assert_eq!(rows[3], "Add the notes (added)", "{rows:?}");
    let file_info = info(&session);
    assert!(
        file_info.contains("journal.txt · file · 4 commits"),
        "{file_info:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_is_listed_only_when_its_file_differs_from_every_parent() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "a_merge_is_listed_only_when_its_file_differs_from_every_parent",
        make_merges,
    ) else {
        return;
    };
    let session = file_history(&work, "notes.txt", 1).await;
    let expected = git_summaries(&work, &["--", "notes.txt"]);
    // (the test is no test when git lists the merge that keeps a side, or not the other)
    assert!(
        expected.contains(&"Merge side two".to_string()),
        "{expected:?}"
    );
    assert!(
        !expected.contains(&"Merge side one".to_string()),
        "{expected:?}"
    );
    assert_eq!(plain(&session), expected, "{:#?}", session.log());
    let rows = plain(&session);
    assert!(rows.contains(&"Side one: reword alpha".to_string()));
    assert!(rows.contains(&"Side two: fix delta".to_string()));
    // not the commits of the other file
    assert!(!rows.contains(&"Main: update other".to_string()));
}

// -- the uncommitted row --------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_anywhere_in_the_file_makes_the_uncommitted_row() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "an_edit_anywhere_in_the_file_makes_the_uncommitted_row",
        make_notes,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 3);
    // an unsaved edit of line 6, far from the cursor
    session.keys("3jA!<esc>gg").await;
    session.wait_for_hunks(1).await;
    session.open_line_history("%<space>L").await;
    assert_eq!(
        listed(&session),
        [
            UNCOMMITTED,
            "Reword alpha again",
            "Fix beta",
            "Reword alpha",
            "Rename the title",
            "Add the notes (added)"
        ],
        "{:#?}",
        session.log()
    );
    let file_info = info(&session);
    assert!(
        file_info.contains("notes.txt · file · 5 commits"),
        "{file_info:?}"
    );
    assert_eq!(cursor(&session), UNCOMMITTED);
}

// -- Enter, `>`, `<`, `q`, C-y --------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn enter_opens_the_diff_at_the_first_hunk_of_the_commit() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "enter_opens_the_diff_at_the_first_hunk_of_the_commit",
        make_hunks,
    ) else {
        return;
    };
    let mut session = file_history(&work, "notes.txt", 12).await;
    assert_eq!(
        listed(&session),
        ["Change three places", "Add the long file (added)"]
    );
    session.keys("<ret>").await;
    session.wait_for_hunk_footer("hunk 1/3").await;
    let (left, right) = (
        format!("{}^: notes.txt", id("Change three places")),
        format!("{}: notes.txt", id("Change three places")),
    );
    let rows = session.rows();
    assert!(on_screen(&rows, &left), "{rows:#?}");
    assert!(on_screen(&rows, &right), "{rows:#?}");
    assert!(on_screen(&rows, "line 03 changed"), "{rows:#?}");

    session.keys("q").await;
    assert_eq!(
        listed(&session),
        ["Change three places", "Add the long file (added)"],
        "{:#?}",
        session.rows()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn before_and_after_open_the_file_at_the_commit() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "before_and_after_open_the_file_at_the_commit",
        make_notes,
    ) else {
        return;
    };
    let mut session = file_history(&work, "notes.txt", 1).await;
    // the cursor is on "Reword alpha again", which changed line 3
    session.keys("<gt>").await;
    let (name, text, line) = focused(&session.app.editor);
    assert_eq!(name, format!("notes.txt @ {}", short(&work, "HEAD")));
    assert_eq!(text, notes([2, 1, 3, 2, 1, 1]));
    assert_eq!(line, 3, "the first hunk of the commit");
    assert!(!picker_is_open(&session), "{:#?}", session.rows());

    // `q` closes it and the file history is back, with its cursor
    session.keys("q").await;
    assert!(picker_is_open(&session), "{:#?}", session.rows());
    assert_eq!(cursor(&session), "Reword alpha again");

    session.keys("<lt>").await;
    let (name, text, line) = focused(&session.app.editor);
    assert_eq!(name, format!("notes.txt @ {}", short(&work, "HEAD~1")));
    assert_eq!(text, notes([2, 1, 2, 2, 1, 1]));
    assert_eq!(line, 3);
    assert_eq!(status(&session.app), "");
    session.keys("q").await;
    assert!(picker_is_open(&session), "{:#?}", session.rows());
}

#[tokio::test(flavor = "multi_thread")]
async fn ctrl_y_yanks_the_path_of_the_file() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "ctrl_y_yanks_the_path_of_the_file",
        make_notes,
    ) else {
        return;
    };
    let mut session = file_history(&work, "notes.txt", 1).await;
    session.app.editor.clear_status();
    session.keys("<C-y>").await;
    let values: Vec<String> = session
        .app
        .editor
        .registers
        .read('+', &session.app.editor)
        .expect("the clipboard register has a value")
        .map(|value| value.into_owned())
        .collect();
    assert_eq!(values, ["notes.txt"]);
    assert!(picker_is_open(&session), "the picker stays open");
}

// -- `%` in the picker ----------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn percent_switches_between_the_two_histories_and_the_help_says_so() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "percent_switches_between_the_two_histories_and_the_help_says_so",
        make_notes,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 3);
    session.open_line_history("<space>L").await;
    assert_eq!(listed(&session).len(), 3);
    let rows = help_rows(&mut session).await;
    assert!(on_screen(&rows, "Line history"), "{rows:#?}");
    assert!(
        rows.iter()
            .any(|row| row.contains('%') && row.contains("the file history")),
        "{rows:#?}"
    );

    session.keys("%").await;
    wait_for_walk(&mut session).await;
    assert_eq!(listed(&session).len(), 5, "{:#?}", session.log());
    let file_info = info(&session);
    assert!(
        file_info.contains("notes.txt · file · 5 commits"),
        "{file_info:?}"
    );
    let rows = help_rows(&mut session).await;
    assert!(on_screen(&rows, "File history"), "{rows:#?}");
    assert!(
        rows.iter()
            .any(|row| row.contains('%') && row.contains("the line history")),
        "{rows:#?}"
    );

    // from the file history: the line history of all the lines
    session.keys("%").await;
    let line_info = info(&session);
    assert!(
        line_info.contains("notes.txt:3 · lines · 3 commits"),
        "back to the line history that was open: {line_info:?}"
    );
    assert_eq!(status(&session.app), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn from_a_file_history_opened_by_select_all_percent_gives_all_the_lines() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "from_a_file_history_opened_by_select_all_percent_gives_all_the_lines",
        make_notes,
    ) else {
        return;
    };
    let mut session = file_history(&work, "notes.txt", 1).await;
    session.keys("%").await;
    wait_for_walk(&mut session).await;
    let line_info = info(&session);
    assert!(
        line_info.contains("notes.txt:1-6 · lines · 5 commits"),
        "{line_info:?}"
    );
    assert_eq!(listed(&session).len(), 5, "{:#?}", session.log());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_commit_under_the_cursor_stays_under_it() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "the_commit_under_the_cursor_stays_under_it",
        make_notes,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 3);
    session.open_line_history("<space>L").await;
    session.keys("j").await;
    assert_eq!(cursor(&session), "Reword alpha");

    session.keys("%").await;
    wait_for_walk(&mut session).await;
    wait_until(
        &mut session,
        "the cursor on the commit",
        Duration::from_secs(10),
        |s| s.log().iter().any(|row| row.starts_with(" > ")),
    )
    .await;
    assert_eq!(cursor(&session), "Reword alpha");

    session.keys("%").await;
    assert_eq!(cursor(&session), "Reword alpha");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_commit_the_other_list_lacks_sends_the_cursor_to_the_top() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "a_commit_the_other_list_lacks_sends_the_cursor_to_the_top",
        make_gone,
    ) else {
        return;
    };
    let mut session = file_history(&work, "notes.txt", 1).await;
    // "Add a scratch line": no line of today's file has it in its history
    session.keys("j").await;
    assert_eq!(cursor(&session), "Drop the scratch line");
    session.keys("j").await;
    assert_eq!(cursor(&session), "Add a scratch line");

    session.keys("%").await;
    wait_for_walk(&mut session).await;
    assert_eq!(plain(&session), ["Reword alpha", "Add the notes"]);
    assert_eq!(cursor(&session), "Reword alpha", "{:#?}", session.log());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_query_stays_through_the_switch() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "the_query_stays_through_the_switch",
        make_notes,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 3);
    session.open_line_history("<space>L").await;
    // (back to normal mode with the query, where `%` is a key)
    session.keys("sthe<esc>").await;
    assert_eq!(plain(&session), ["Add the notes"], "{:#?}", session.log());

    session.keys("%").await;
    wait_for_walk(&mut session).await;
    assert_eq!(
        plain(&session),
        ["Rename the title", "Add the notes"],
        "{:#?}",
        session.log()
    );
    let query = prompt(&session);
    assert!(query.contains("the"), "{query:?}");

    session.keys("%").await;
    assert_eq!(plain(&session), ["Add the notes"], "{:#?}", session.log());
    let query = prompt(&session);
    assert!(query.contains("the"), "{query:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_range_stays_when_both_ends_are_in_the_other_list() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "a_range_stays_when_both_ends_are_in_the_other_list",
        make_notes,
    ) else {
        return;
    };
    let mut session = open_file(&work.join("notes.txt"), 3);
    session.open_line_history("<space>L").await;
    // "Reword alpha again" and "Reword alpha"
    session.keys("vj").await;
    let expected = format!(
        "[extend] {}",
        range("Reword alpha", "Reword alpha again", 2)
    );
    assert_eq!(info(&session), expected);

    session.keys("%").await;
    wait_for_walk(&mut session).await;
    // the same ends: in the file history, "Fix beta" is between them
    let expected = format!(
        "[extend] {}",
        range("Reword alpha", "Reword alpha again", 3)
    );
    wait_until(&mut session, "the range", Duration::from_secs(10), |s| {
        info(s) == expected
    })
    .await;
    assert_eq!(cursor(&session), "Reword alpha");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_range_collapses_to_the_cursor_when_an_end_is_missing() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "a_range_collapses_to_the_cursor_when_an_end_is_missing",
        make_gone,
    ) else {
        return;
    };
    let mut session = file_history(&work, "notes.txt", 1).await;
    // "Reword alpha" down to "Drop the scratch line", which the line history lacks
    session.keys("vj").await;
    assert!(
        info(&session).starts_with("[extend] "),
        "{}",
        info(&session)
    );

    session.keys("%").await;
    wait_for_walk(&mut session).await;
    assert_eq!(plain(&session), ["Reword alpha", "Add the notes"]);
    // no range: the history says what it follows
    let line_info = info(&session);
    assert!(
        line_info.contains("notes.txt:1-6 · lines · 2 commits"),
        "{line_info:?}"
    );
    // the cursor was on a commit the line history lacks: the top
    assert_eq!(cursor(&session), "Reword alpha");
}

#[tokio::test(flavor = "multi_thread")]
async fn each_history_keeps_its_rows_and_its_walk_across_switches() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "each_history_keeps_its_rows_and_its_walk_across_switches",
        make_notes,
    ) else {
        return;
    };
    let path = work.join("notes.txt");
    let mut session = open_file(&path, 3);
    session.open_line_history("<space>L").await;
    let lines = listed(&session);
    assert_eq!(lines.len(), 3);

    session.keys("%").await;
    wait_for_walk(&mut session).await;
    let file = listed(&session);
    assert_eq!(file.len(), 5);
    assert!(walks_running(&session.app.editor, &path) <= 2);

    // back: the rows are there when the key has been handled, and no walk starts
    session.keys("%").await;
    assert_eq!(listed(&session), lines);
    assert!(walks_running(&session.app.editor, &path) <= 2);
    session.keys("%").await;
    assert_eq!(listed(&session), file);
    session.keys("%").await;
    assert_eq!(listed(&session), lines);
    wait_until(
        &mut session,
        "the walks to end",
        Duration::from_secs(5),
        |s| walks_running(&s.app.editor, &path) == 0,
    )
    .await;
    session.keys("q").await;
    assert!(!picker_is_open(&session));
}

// -- big repositories -----------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn both_walks_run_and_closing_the_picker_stops_them_all() {
    let repo = big(20_000, 50);
    let mut session = open_file(&repo.tracked, 1);
    session.widen().await;
    session.keys("%").await;
    session.send("<space>L");

    wait_until(
        &mut session,
        "the file history's walk",
        Duration::from_secs(20),
        |s| walks_running(&s.app.editor, &repo.tracked) >= 1,
    )
    .await;
    let searching = info(&session);
    assert!(searching.contains("· file ·"), "{searching:?}");
    assert!(
        searching.contains("searching…") || !walk_ended(&session),
        "{searching:?}"
    );

    // the line history of all the lines: a walk of its own, the first one waits
    session.send("%");
    wait_until(&mut session, "both walks", Duration::from_secs(20), |s| {
        walks_running(&s.app.editor, &repo.tracked) == 2
    })
    .await;
    assert!(info(&session).contains("· lines ·"), "{:?}", info(&session));

    let closed = Instant::now();
    session.send("q");
    wait_until(
        &mut session,
        "the walks to stop",
        Duration::from_secs(1),
        |s| walks_running(&s.app.editor, &repo.tracked) == 0,
    )
    .await;
    eprintln!("walks stopped {:?} after q", closed.elapsed());
    assert!(!picker_is_open(&session), "{:#?}", session.rows());
}

/// The walk is over: the picker says nothing about running.
#[tokio::test(flavor = "multi_thread")]
async fn a_history_that_was_read_no_longer_says_running() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "a_history_that_was_read_no_longer_says_running",
        make_notes,
    ) else {
        return;
    };
    let running = |session: &Session| on_screen(&session.rows(), "(running)");
    let mut session = file_history(&work, "notes.txt", 3).await;
    wait_until(
        &mut session,
        "the file history to say that it ran",
        Duration::from_secs(5),
        |session| !running(session),
    )
    .await;
    session.keys("<esc>").await;
    // the history of some lines
    session.open_line_history("3gg<space>L").await;
    wait_until(
        &mut session,
        "the line history to say that it ran",
        Duration::from_secs(5),
        |session| !running(session),
    )
    .await;
}
