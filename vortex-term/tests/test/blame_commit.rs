//! `Space O`: from a line to the diff of the commit that last changed it.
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

fn commit(message: &str) {
    let cwd = vortex_stdx::env::current_working_dir();
    git(&cwd, "", &["add", "-A"]);
    git(&cwd, "", &["commit", "-q", "-m", message]);
}

fn lines(prefix: &str, count: usize) -> String {
    (1..=count).map(|n| format!("{prefix} {n}\n")).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_commit_of_a_line_is_opened_at_it() {
    let Some(_) = enter("the_commit_of_a_line_is_opened_at_it") else {
        return;
    };
    write("old.txt", &lines("line", 80));
    commit("Add old.txt");
    let cwd = vortex_stdx::env::current_working_dir();
    let changed = lines("line", 80).replace("line 40\n", "forty\n");
    let changed = changed.replace("line 70\n", "seventy\n");
    write("old.txt", &changed);
    commit("Change two lines");
    git(&cwd, "", &["mv", "old.txt", "new.txt"]);
    commit("Move it");
    // a line that isn't committed, above
    write("new.txt", &format!("first\n{changed}"));

    let mut session = Session::new();
    session.keys(":open new.txt<ret>71G<space>O").await;
    session.wait_for_footer("hunk 2/2").await;
    let rows = session.rows();
    assert!(rows[0].contains("old.txt"), "{rows:#?}");
    assert!(on_screen(&rows, "seventy"), "{rows:#?}");
    session.keys("N").await;
    assert_eq!(session.footer(), "hunk 1/2");
    // and back
    session.keys("q").await;
    session
        .wait_for_screen("the file", |rows| on_screen(rows, "71:1"))
        .await;

    // far down in a hunk
    session.keys("66G<space>O").await;
    session.wait_for_footer("hunk 1/1").await;
    assert!(
        on_screen(&session.rows(), "line 65"),
        "{:#?}",
        session.rows()
    );
    session.keys("q").await;

    session.keys("gg<space>O").await;
    for _ in 0..100 {
        if status(&session.app) == "Not committed yet" {
            return;
        }
        session.run_for(std::time::Duration::from_millis(20)).await;
    }
    panic!("{:?}", status(&session.app));
}
