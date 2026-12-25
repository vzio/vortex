//! `p` in the changes of a merge: compared with its other parent. See
//! [`Repo`](super::git_log::Repo) for the repository.

use super::git_log::{git, id, on_screen, status, Repo, Session};

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_is_compared_with_its_other_parent() {
    let Some(_) = Repo::enter_in(module_path!(), "a_merge_is_compared_with_its_other_parent")
    else {
        return;
    };
    let merge = id("Merge main into feature");
    let mut session = Session::open_log().await;
    session.keys("<down><ret>").await;
    let first = format!("vs parent 1/2 {}", id("WIP: more feature"));
    let second = format!("vs parent 2/2 {}", id("Fix a crash on empty input"));
    session
        .wait_for_screen("the changes", |rows| {
            on_screen(rows, &first) && on_screen(rows, "m3.txt")
        })
        .await;

    session.keys("p").await;
    session
        .wait_for_screen("the other parent", |rows| on_screen(rows, &second))
        .await;
    let rows = session.rows();
    for file in ["f1.txt", "f2.txt", "f3.txt"] {
        assert!(on_screen(&rows, file), "{rows:#?}");
    }
    assert!(!on_screen(&rows, "m3.txt"), "{rows:#?}");

    // the diff is against it too, in every file, and the message is still the merge's
    session.keys("<ret>").await;
    let title = format!("{merge}^2: (new file)");
    session
        .wait_for_screen("the diff", |rows| {
            on_screen(rows, &title) && on_screen(rows, "f1.txt")
        })
        .await;
    session.keys("n").await;
    session
        .wait_for_screen("the next file", |rows| {
            on_screen(rows, &title) && on_screen(rows, &format!("{merge}: f2.txt"))
        })
        .await;
    session.keys("m").await;
    session
        .wait_for_screen("the message", |rows| on_screen(rows, "Parents"))
        .await;
    session.keys("<esc><esc>").await;
    session
        .wait_for_screen("the list", |rows| on_screen(rows, &second))
        .await;

    session.keys("p").await;
    session
        .wait_for_screen("the first parent", |rows| {
            on_screen(rows, &first) && on_screen(rows, "m3.txt")
        })
        .await;

    // any other commit has no other parent
    session.keys("<esc><down><ret>").await;
    session
        .wait_for_screen("a commit", |rows| on_screen(rows, "f3.txt"))
        .await;
    assert!(!on_screen(&session.rows(), "vs parent"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_parent_without_differences_is_passed_over() {
    let Some(work) = Repo::enter_in(
        module_path!(),
        "a_parent_without_differences_is_passed_over",
    ) else {
        return;
    };
    // a merge that has all of its second parent, and nothing else
    git(&work, "", &["checkout", "-q", "main"]);
    git(
        &work,
        "",
        &["merge", "-q", "--no-ff", "-m", "Take it", "feature"],
    );
    let mut session = Session::open_log().await;
    session.keys("<ret>").await;
    session
        .wait_for_screen("the changes", |rows| on_screen(rows, "vs parent 1/2"))
        .await;
    session.keys("p").await;
    for _ in 0..200 {
        if status(&session.app).ends_with("changes no files against its other parents") {
            assert!(on_screen(&session.rows(), "vs parent 1/2"));
            return;
        }
        session.run_for(std::time::Duration::from_millis(20)).await;
    }
    panic!("{:?}", status(&session.app));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_that_is_its_first_parent_opens_against_the_next() {
    let Some(work) = Repo::enter_in(
        module_path!(),
        "a_merge_that_is_its_first_parent_opens_against_the_next",
    ) else {
        return;
    };
    git(&work, "", &["checkout", "-q", "main"]);
    let args = ["merge", "-q", "--no-ff", "-s", "ours", "-m", "Not it"];
    git(&work, "", &[&args[..], &["feature"]].concat());
    let mut session = Session::open_log().await;
    session.keys("<ret>").await;
    session
        .wait_for_screen("the changes", |rows| {
            on_screen(rows, "vs parent 2/2") && on_screen(rows, "f1.txt")
        })
        .await;
}
