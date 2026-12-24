//! Tests of `:git-log NAME`, the log of a branch, a tag or a commit, and of its completion. The
//! repository is that of the commit log's tests, with a branch `topic` of two commits on top of
//! `main`; see [`Repo::enter_in`].

use std::path::Path;

use super::git_log::{full_id, git, id, on_screen, status, Repo, Session, UNCOMMITTED};

/// `topic`, with two commits on `main` that are on no other branch, and a tag on the first.
fn make_topic(work: &Path) {
    git(work, "", &["checkout", "-q", "-b", "topic", "main"]);
    for (minute, file, message) in [(30, "t1.txt", "Topic: one"), (31, "t2.txt", "Topic: two")] {
        std::fs::write(work.join(file), format!("{file}\n")).unwrap();
        let date = format!("2024-03-01T12:{minute}:00+00:00");
        git(work, &date, &["add", "-A"]);
        git(work, &date, &["commit", "-q", "-m", message]);
    }
    git(work, "", &["tag", "-a", "-m", "first", "v1", "topic~1"]);
    git(work, "", &["checkout", "-q", "feature"]);
}

/// The rows of the log, as the title of each divider and the summary of each commit.
fn listed(session: &Session) -> Vec<String> {
    session
        .log()
        .iter()
        .map(|row| match row.split_once("Jane Doe") {
            Some((_, summary)) => summary.trim().to_string(),
            None => row.trim_matches(['─', ' ']).to_string(),
        })
        .collect()
}

const TOPIC: [&str; 6] = [
    "topic",
    "Topic: two",
    "Topic: one",
    "origin/main",
    "Fix a crash on empty input",
    "Add the parser",
];

/// Runs `:git-log name` and waits for its log.
async fn open(session: &mut Session, name: &str) {
    session.keys(&format!(":git-log<space>{name}<ret>")).await;
    session
        .wait_for_screen("the log", |rows| {
            on_screen(rows, &format!("log of {name}")) && on_screen(rows, "Initial commit")
        })
        .await;
}

fn info_has(session: &Session, text: &str) -> bool {
    session.frame()[0].contains(text)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_log_of_a_branch() {
    let Some(work) = Repo::enter_in(module_path!(), "the_log_of_a_branch") else {
        return;
    };
    make_topic(&work);
    // a change in the working tree, which is nothing to the log of a branch
    std::fs::write(work.join("m1.txt"), "changed\n").unwrap();
    let mut session = Session::new();
    open(&mut session, "topic").await;

    let rows = listed(&session);
    assert_eq!(&rows[..6], TOPIC);
    assert_eq!(rows[6], "Initial commit");
    assert_eq!(rows.len(), 7);
    let screen = session.rows();
    assert!(!on_screen(&screen, UNCOMMITTED));
    assert!(!on_screen(&screen, "unpushed"));
    assert!(!on_screen(&screen, "upstream"));
    assert!(
        info_has(&session, "log of topic"),
        "{:?}",
        session.frame()[0]
    );
    println!("SCREEN\n{}", session.rows().join("\n"));
    // the newest commit has the cursor
    assert_eq!(session.cursor(), "Topic: two");

    // Enter lists what the commit changed, Esc comes back
    session.keys("<ret>").await;
    session
        .wait_for_screen("the changes", |rows| on_screen(rows, "t2.txt"))
        .await;
    session.keys("<esc>").await;
    session
        .wait_for_screen("the log", |rows| on_screen(rows, "Initial commit"))
        .await;

    // `:git-log` alone is the log of HEAD still
    session.keys("<esc>").await;
    session.keys(":git-log<ret>").await;
    session
        .wait_for_screen("the log of HEAD", |rows| {
            on_screen(rows, UNCOMMITTED) && on_screen(rows, "Initial commit")
        })
        .await;
    assert!(on_screen(&session.rows(), "feature (unpushed)"));
    assert!(!on_screen(&session.rows(), "log of"));
    assert_eq!(session.cursor(), UNCOMMITTED);
}

#[tokio::test(flavor = "multi_thread")]
async fn ranges_start_at_the_first_commit() {
    let Some(work) = Repo::enter_in(module_path!(), "ranges_start_at_the_first_commit") else {
        return;
    };
    make_topic(&work);
    let mut session = Session::new();
    open(&mut session, "topic").await;
    let both = format!("{}..{} (2 commits)", id("Topic: one"), id("Topic: two"));

    // to the end of the section and back
    session.keys("w").await;
    assert_eq!(session.cursor(), "Topic: one");
    assert!(info_has(&session, &both), "{:?}", session.frame()[0]);
    session.keys("<esc>").await;
    assert!(info_has(&session, "log of topic"));
    session.keys("b").await;
    assert_eq!(session.cursor(), "Topic: two");
    assert!(info_has(&session, &both), "{:?}", session.frame()[0]);

    // extend mode from the first commit
    session.keys("<esc>ggvj").await;
    assert_eq!(session.cursor(), "Topic: one");
    assert!(info_has(&session, &format!("[extend] {both}")));

    // the range's changes
    session.keys("<ret>").await;
    session
        .wait_for_screen("the changes", |rows| {
            on_screen(rows, "t1.txt") && on_screen(rows, "t2.txt")
        })
        .await;
    session.keys("<esc>").await;
    session
        .wait_for_screen("the log", |rows| on_screen(rows, "Initial commit"))
        .await;

    // no wrapping around from the first commit, and the whole section
    session.keys("<esc>v<esc>gg<S-up>").await;
    assert_eq!(session.cursor(), "Topic: two");
    session.keys("<A-s>").await;
    assert!(info_has(&session, &both), "{:?}", session.frame()[0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn tags_commits_and_heads_own_branch() {
    let Some(work) = Repo::enter_in(module_path!(), "tags_commits_and_heads_own_branch") else {
        return;
    };
    make_topic(&work);
    let one = full_id("Topic: one");
    let mut session = Session::new();
    for name in ["v1", &one[..10], "topic~1"] {
        open(&mut session, name).await;
        assert_eq!(
            listed(&session)[..3],
            [name, "Topic: one", "origin/main"],
            "{name}"
        );
        session.keys("<esc>").await;
    }
    // the branch HEAD is on, asked for by name
    open(&mut session, "feature").await;
    assert_eq!(listed(&session)[..2], ["feature", "Feature: tests"]);
    assert!(!on_screen(&session.rows(), UNCOMMITTED));
    assert!(!on_screen(&session.rows(), "unpushed"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_of_nothing() {
    let Some(_) = Repo::enter_in(module_path!(), "a_name_of_nothing") else {
        return;
    };
    let mut session = Session::new();
    session.keys(":git-log<space>nothing<ret>").await;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while status(&session.app) != "No branch, tag or commit is called nothing" {
        assert!(
            std::time::Instant::now() < deadline,
            "{:?}",
            status(&session.app)
        );
        session.run_for(std::time::Duration::from_millis(20)).await;
    }
    assert!(!on_screen(&session.rows(), "Initial commit"));
}

#[tokio::test(flavor = "multi_thread")]
async fn branches_and_tags_complete() {
    let Some(work) = Repo::enter_in(module_path!(), "branches_and_tags_complete") else {
        return;
    };
    make_topic(&work);
    let mut session = Session::new();
    session.keys(":git-log<space>").await;
    session
        .wait_for_screen("the completions", |rows| {
            ["topic", "feature", "origin/main", "origin/feature", "v1"]
                .iter()
                .all(|name| on_screen(rows, name))
        })
        .await;
    // accepting one
    session.keys("top<tab><ret>").await;
    session
        .wait_for_screen("the log", |rows| {
            on_screen(rows, "log of topic") && on_screen(rows, "Initial commit")
        })
        .await;
    session.keys("<esc>").await;

    // read again for the next command: a branch made meanwhile is there
    git(&work, "", &["branch", "newer"]);
    session.keys(":git-log<space>").await;
    session
        .wait_for_screen("the new branch", |rows| on_screen(rows, "newer"))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_log_follows_the_branch() {
    let Some(work) = Repo::enter_in(module_path!(), "the_log_follows_the_branch") else {
        return;
    };
    make_topic(&work);
    let mut session = Session::new();
    open(&mut session, "topic").await;
    session.keys("j").await;

    // the branch is moved elsewhere, which is seen when the working tree changes
    git(&work, "", &["update-ref", "refs/heads/topic", "topic~1"]);
    std::fs::write(work.join("m1.txt"), "changed\n").unwrap();
    session
        .wait_for_screen("the log again", |rows| !on_screen(rows, "Topic: two"))
        .await;
    assert_eq!(listed(&session)[..2], ["topic", "Topic: one"]);
    // on the same commit, and still without uncommitted changes
    assert_eq!(session.cursor(), "Topic: one");
    assert!(!on_screen(&session.rows(), UNCOMMITTED));
}
