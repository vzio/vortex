//! `/` in the diff: the matches on both sides, `n` and `N`, `esc`, and going on in the other
//! files of the list.
//!
//! Each test runs in a process of its own, in a throwaway repository (see [`super::hunks`]).

use std::path::PathBuf;

use super::git_log::{git, on_screen, status, Repo, Session};

fn enter(test: &str) -> Option<PathBuf> {
    Repo::enter_in(module_path!(), test)
}

fn write(path: &str, contents: &str) {
    let cwd = vortex_stdx::env::current_working_dir();
    std::fs::write(cwd.join(path), contents).unwrap();
}

fn commit_all() {
    let cwd = vortex_stdx::env::current_working_dir();
    git(&cwd, "", &["add", "-A"]);
    git(&cwd, "", &["commit", "-q", "-m", "x"]);
}

fn lines(change: impl Fn(usize) -> Option<&'static str>) -> String {
    let line = |n| change(n).map_or(format!("line {n}\n"), |text| format!("{text}\n"));
    (1..=60).map(line).collect()
}

/// `needle` in an old line and in a new one, in one that both sides have, and in another file.
fn files() {
    let same = |n| (n == 50).then_some("a Needle");
    write(
        "a.txt",
        &lines(|n| if n == 3 { Some("old needle") } else { same(n) }),
    );
    write("b.txt", &lines(|_| None));
    write("c.txt", &lines(|_| None));
    commit_all();
    write(
        "a.txt",
        &lines(|n| match n {
            3 => Some("new needle, needle"),
            30 => Some("thirty"),
            n => same(n),
        }),
    );
    write("b.txt", &lines(|n| (n == 7).then_some("seven")));
    write("c.txt", &lines(|n| (n == 9).then_some("the needle")));
}

#[tokio::test(flavor = "multi_thread")]
async fn n_goes_to_the_matches_and_escape_gives_it_back() {
    let Some(_) = enter("n_goes_to_the_matches_and_escape_gives_it_back") else {
        return;
    };
    files();
    let mut session = Session::open_uncommitted(3).await;
    session.open_diff(0).await;
    session.keys("/needle<ret>").await;
    // the old line, twice the new one, and once the line that is on both sides
    assert_eq!(session.footer(), "hunk 1/2 · match 1/4 · file 1/3");
    session.keys("2n").await;
    assert_eq!(session.footer(), "hunk 1/2 · match 3/4 · file 1/3");
    session.keys("n").await;
    assert_eq!(session.footer(), "hunk 2/2 · match 4/4 · file 1/3");
    assert!(on_screen(&session.rows(), "a Needle"));
    session.keys("N").await;
    assert_eq!(session.footer(), "hunk 1/2 · match 3/4 · file 1/3");
    // `]c` still goes to the hunks
    session.keys("]c").await;
    assert!(
        session.footer().starts_with("hunk 2/2"),
        "{}",
        session.footer()
    );
    session.keys("<esc>").await;
    assert_eq!(session.footer(), "hunk 2/2 · file 1/3");
    session.keys("N").await;
    assert_eq!(session.footer(), "hunk 1/2 · file 1/3");

    // with capitals only what has them, and the history is the buffer's
    session.keys("/Needle<ret>").await;
    assert_eq!(session.footer(), "hunk 2/2 · match 1/1 · file 1/3");
    let registers = &session.app.editor.registers;
    let first = registers.first('/', &session.app.editor);
    assert_eq!(first.as_deref(), Some("Needle"));
    // a search that is given up brings back what was
    session.keys("gg/line 1<esc>").await;
    assert_eq!(session.footer(), "hunk 2/2 · match 1/1 · file 1/3");
    session.keys("/(<ret>").await;
    assert!(
        status(&session.app).starts_with("Invalid regex"),
        "{}",
        status(&session.app)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_goes_on_in_the_next_file() {
    let Some(_) = enter("a_search_goes_on_in_the_next_file") else {
        return;
    };
    files();
    let mut session = Session::open_uncommitted(3).await;
    session.open_diff(0).await;
    session.keys("/needle<ret>3nn").await;
    // b.txt has none
    session
        .wait_for_footer("hunk 1/1 · match 1/1 · file 3/3")
        .await;
    assert_eq!(status(&session.app), "Search goes on in c.txt");
    session.keys("n").await;
    session
        .wait_for_footer("hunk 1/2 · match 1/4 · file 1/3")
        .await;
    assert_eq!(status(&session.app), "Search wrapped around to a.txt");
    session.keys("N").await;
    session
        .wait_for_footer("hunk 1/1 · match 1/1 · file 3/3")
        .await;
    // in no other file: around this one
    session.keys("/the needle<ret>n").await;
    session.wait_for_screen("the end", |_| true).await;
    session.keys("/nowhere<ret>").await;
    for _ in 0..100 {
        if status(&session.app) == "No more matches" {
            break;
        }
        session.run_for(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(status(&session.app), "No more matches");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_selection_goes_to_the_matches() {
    let Some(_) = enter("a_selection_goes_to_the_matches") else {
        return;
    };
    files();
    let mut session = Session::open_uncommitted(3).await;
    session.open_diff(0).await;
    session.keys("/thirty<ret>").await;
    session.keys("vn").await;
    assert_eq!(status(&session.app), "No more matches");
    session.keys("<esc>").await;
    assert_eq!(session.footer(), "hunk 2/2 · match 1/1 · file 1/3");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_in_the_files_of_a_commit() {
    let Some(_) = enter("a_search_in_the_files_of_a_commit") else {
        return;
    };
    files();
    commit_all();
    let mut session = Session::open_log().await;
    session.keys("<ret>").await;
    session
        .wait_for_screen("the files", |rows| on_screen(rows, "c.txt"))
        .await;
    session.keys("<ret>").await;
    session.wait_for_footer("hunk 1/2").await;
    session.keys("/the needle<ret>").await;
    session
        .wait_for_footer("hunk 1/1 · match 1/1 · file 3/3")
        .await;
}
