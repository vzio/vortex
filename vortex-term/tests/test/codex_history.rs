//! Codex: what the history says of the files in the Index. What changes often weighs more, a card
//! says when its file last changed, and an order that holds is left alone when the history comes in.

use std::path::{Path, PathBuf};

use vortex_codex::recent::Recent;
use vortex_core::Position;
use vortex_term::codex::session;

use super::codex_facts::Fixture;
use super::codex_index::{column, settled};
use super::codex_minimap::until;
use super::codex_streaming::place_of;

/// Runs git in `root`, a commit made on day `day` of 2020.
fn git(root: &Path, day: u32, args: &[&str]) {
    let date = format!("2020-05-{day:02} 12:00:00 +0000");
    let output = std::process::Command::new("git")
        .current_dir(root)
        .args(args)
        .envs([("GIT_AUTHOR_DATE", &date), ("GIT_COMMITTER_DATE", &date)])
        .envs([("GIT_AUTHOR_NAME", "Test"), ("GIT_COMMITTER_NAME", "Test")])
        .envs([
            ("GIT_AUTHOR_EMAIL", "t@example.com"),
            ("GIT_COMMITTER_EMAIL", "t@example.com"),
        ])
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

/// `src/busy.rs`, of 40 lines and changed in ten commits, and `src/quiet.rs`, of 50.
async fn fixture() -> Fixture {
    let lines = |count: usize| "// a line\n".repeat(count);
    let prepare = |root: &Path| {
        std::fs::remove_dir_all(root.join(".git")).unwrap();
        git(root, 1, &["init", "-q", "-b", "main"]);
        git(root, 1, &["add", "."]);
        git(root, 1, &["commit", "-q", "-m", "first"]);
        for day in 2..12 {
            let text = format!("{}// {day}\n", "// a line\n".repeat(39));
            std::fs::write(root.join("src/busy.rs"), text).unwrap();
            git(root, day, &["commit", "-q", "-am", "again"]);
        }
    };
    let files = [("src/busy.rs", lines(40)), ("src/quiet.rs", lines(50))];
    let files: Vec<(&str, &str)> = files.iter().map(|(path, text)| (*path, &**text)).collect();
    Fixture::start_with(&files, None, "src/quiet.rs", Position::new(0, 0), prepare).await
}

#[tokio::test(flavor = "multi_thread")]
async fn what_changes_often_comes_first_and_says_so() {
    let mut fixture = fixture().await;
    let root = fixture.root.clone();
    let open = format!(":codex {}/src<ret>", root.display());
    fixture.keys(&open).await;
    until(&mut fixture, "the order settled", settled).await;
    // the last 90 days are counted from the last commit, years ago
    assert_eq!(column(&fixture.harness.app), ["busy.rs", "quiet.rs"]);
    until(&mut fixture, "the ages", |app| {
        let rows = super::git_log::screen_rows(app).join("\n");
        rows.contains("40 loc, ") && rows.contains(" years ago")
    })
    .await;
    fixture.keys("1").await;
    let rows = fixture.rows().join("\n");
    assert!(rows.contains("hot: 11 commits in 90 days"), "{rows}");
    fixture.keys("j").await;
    let rows = fixture.rows().join("\n");
    assert!(!rows.contains("hot:"), "{rows}");
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_history_that_comes_late_moves_nothing_once_the_order_holds() {
    let mut fixture = fixture().await;
    let root = fixture.root.clone();
    let open = format!(":codex {}/src<ret>", root.display());
    fixture.keys(&open).await;
    until(&mut fixture, "the order settled", settled).await;
    fixture.keys("j").await;
    let place = place_of(&fixture.harness.app);

    // a history that says the opposite comes in, with a map made from it
    let mut late = Recent::default();
    for _ in 0..40 {
        late.add(&[PathBuf::from("src/quiet.rs")], 0, 0, 2);
    }
    std::fs::write(root.join("src/new.rs"), "// a line\n").unwrap();
    session::with(&fixture.harness.app.editor, |session| {
        session.model.as_mut().unwrap().set_recent(&late, &root);
    });
    session::disk_changed(&fixture.harness.app.editor);
    until(&mut fixture, "the new file", |app| column(app).len() == 3).await;
    assert_eq!(
        column(&fixture.harness.app),
        ["busy.rs", "quiet.rs", "new.rs"]
    );
    assert_eq!(place_of(&fixture.harness.app), place);

    // out and in again: a new order, from what is known by then
    fixture.keys("h").await;
    fixture.keys("l").await;
    until(&mut fixture, "the order from the late history", |app| {
        column(app) == ["quiet.rs", "busy.rs", "new.rs"]
    })
    .await;
    fixture.finish().await;
}
