//! Tests of opening a file as it was at a commit (`>` after the commit, `<` before it) from the
//! lists of changes, the diff, and the line and file histories: the buffer's text, name, place,
//! marks and rules, and what comes back when it closes.
//!
//! The repositories are made in the test, and the test runs again in a process of its own with
//! the repository as its working directory, as the tests of the line history do.

use std::path::Path;

use vortex_view::Editor;

use super::git_log::{git, status, Repo, Session};
use super::line_history::{make_notes, notes, open_file, picker_is_open};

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
    assert!(!picker_is_open(&session), "{:#?}", session.rows());

    // `q` closes it, and the line history comes back
    session.keys("q").await;
    assert!(picker_is_open(&session), "{:#?}", session.rows());
    session.keys("<gt>").await;
    let (name, text, line) = focused(&session.app.editor);
    assert_eq!(name, format!("notes.txt @ {}", short(&work, "HEAD")));
    assert_eq!(text, notes([2, 1, 3, 2, 1, 1]));
    assert_eq!(line, 3);
    assert_eq!(status(&session.app), "");
}
