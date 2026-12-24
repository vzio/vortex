//! Lines selected with `v` in the diff of a file: staged, unstaged and reverted.
//!
//! Each test runs in a process of its own, in a throwaway repository (see [`super::hunks`]).

use std::path::PathBuf;

use super::git_log::{git, on_screen, status, Repo, Session};

fn enter(test: &str) -> Option<PathBuf> {
    Repo::enter_in(module_path!(), test)
}

fn cwd() -> PathBuf {
    vortex_stdx::env::current_working_dir()
}

fn write(path: &str, contents: impl AsRef<[u8]>) {
    std::fs::write(cwd().join(path), contents).unwrap();
}

fn read(path: &str) -> String {
    std::fs::read_to_string(cwd().join(path)).unwrap()
}

fn run(args: &[&str]) -> String {
    git(&cwd(), "", args)
}

fn commit_all() {
    run(&["add", "-A"]);
    run(&["commit", "-q", "-m", "x"]);
}

/// The file in the index.
fn index(path: &str) -> String {
    run(&["show", &format!(":{path}")])
}

/// The entry of the file in the index.
fn entry(path: &str) -> String {
    run(&["ls-files", "-s", "--", path])
}

/// The only file with changes, in the diff.
async fn diff() -> Session {
    let mut session = Session::open_uncommitted(1).await;
    session.open_diff(0).await;
    session
}

const HEAD: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\n";
const WORK: &str = "one\nTWO\nTHREE\nFOUR\nfive\nsix\nseven\nEIGHT\nnine\n";

fn two_hunks() {
    write("a.txt", HEAD);
    commit_all();
    write("a.txt", WORK);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_row_side_by_side_is_both_lines() {
    let Some(_) = enter("a_row_side_by_side_is_both_lines") else {
        return;
    };
    two_hunks();
    let mut session = diff().await;
    session.keys("t").await;
    assert!(session.footer().contains("stacked"));
    session.keys("t").await;
    session.keys("v").await;
    assert_eq!(session.footer(), "hunk 1/2 · selected +1 -1 · file 1/1");
    session.keys("jo").await;
    assert_eq!(session.footer(), "hunk 1/2 · selected +2 -2 · file 1/1");
    // the other end moves now
    session.keys("j").await;
    assert_eq!(session.footer(), "hunk 1/2 · selected +1 -1 · file 1/1");
    println!("{}", session.rows().join("\n"));
    session.keys("s").await;
    session
        .wait_for_footer("hunk 1/2 partly staged · file 1/1")
        .await;
    println!("{}", session.rows().join("\n"));
    assert_eq!(status(&session.app), "Staged the lines (+1 -1)");
    assert_eq!(index("a.txt"), HEAD.replace("three", "THREE"));
    assert_eq!(read("a.txt"), WORK);
    let marks = |session: &Session| {
        let rows = session.rows();
        rows.iter().filter(|row| row.contains('╏')).count()
    };
    assert_eq!(marks(&session), 1, "{:#?}", session.rows());

    // the lines around it, and all is staged
    session.keys("v2js").await;
    session.wait_for_footer("hunk 1/2 staged · file 1/1").await;
    assert_eq!(marks(&session), 0, "{:#?}", session.rows());
    assert_eq!(index("a.txt"), WORK.replace("EIGHT", "eight"));
    // one back
    session.keys("vu").await;
    session
        .wait_for_footer("hunk 1/2 partly staged · file 1/1")
        .await;
    assert_eq!(status(&session.app), "Unstaged the lines (+1 -1)");
    assert_eq!(
        index("a.txt"),
        HEAD.replace("three", "THREE").replace("four", "FOUR")
    );
    assert_eq!(read("a.txt"), WORK);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_side_can_be_chosen_alone_in_the_stacked_layout() {
    let Some(_) = enter("a_side_can_be_chosen_alone_in_the_stacked_layout") else {
        return;
    };
    two_hunks();
    let mut session = diff().await;
    session.keys("t").await;
    session.keys("v").await;
    assert_eq!(
        session.footer(),
        "hunk 1/2 · selected +0 -1 · file 1/1 · stacked"
    );
    session.keys("jjj").await;
    assert_eq!(
        session.footer(),
        "hunk 1/2 · selected +1 -3 · file 1/1 · stacked"
    );
    println!("{}", session.rows().join("\n"));
    session.keys("s").await;
    session
        .wait_for_footer("hunk 1/2 partly staged · file 1/1 · stacked")
        .await;
    println!("{}", session.rows().join("\n"));
    assert_eq!(index("a.txt"), "one\nTWO\nfive\nsix\nseven\neight\nnine\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn n_takes_hunks_whole_and_escape_drops_the_selection_first() {
    let Some(_) = enter("n_takes_hunks_whole_and_escape_drops_the_selection_first") else {
        return;
    };
    two_hunks();
    let mut session = diff().await;
    session.keys("vn").await;
    assert_eq!(session.footer(), "hunk 2/2 · selected +4 -4 · file 1/1");
    // no other hunk
    session.keys("n").await;
    assert_eq!(session.footer(), "hunk 2/2 · selected +4 -4 · file 1/1");
    session.keys("N").await;
    assert_eq!(session.footer(), "hunk 1/2 · selected +1 -1 · file 1/1");
    session.keys("<esc>").await;
    assert_eq!(session.footer(), "hunk 1/2 · file 1/1");
    session.keys("vG").await;
    assert_eq!(session.footer(), "hunk 2/2 · selected +4 -4 · file 1/1");
    // the context lines don't matter
    session.keys("s").await;
    session.wait_for_footer("hunk 2/2 staged · file 1/1").await;
    assert_eq!(index("a.txt"), WORK);
    session.keys("v<esc><esc>").await;
    session
        .wait_for_screen("the list", |rows| !on_screen(rows, "DIFF"))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reverting_lines_is_one_undo_step() {
    let Some(_) = enter("reverting_lines_is_one_undo_step") else {
        return;
    };
    two_hunks();
    let mut session = diff().await;
    // THREE is staged, and stays
    session.keys("vjojs").await;
    session
        .wait_for_footer("hunk 1/2 partly staged · file 1/1")
        .await;
    session.keys("vGr").await;
    session.wait_for_footer("hunk 1/1 staged · file 1/1").await;
    assert_eq!(read("a.txt"), HEAD.replace("three", "THREE"));
    assert_eq!(index("a.txt"), HEAD.replace("three", "THREE"));
    session.keys("vr").await;
    assert_eq!(
        status(&session.app),
        "The lines are staged: unstage them first"
    );
    session.keys("<esc>q<esc><esc>").await;
    session.keys(":open a.txt<ret>").await;
    session.keys("u:w<ret>").await;
    assert_eq!(read("a.txt"), WORK);
}

#[tokio::test(flavor = "multi_thread")]
async fn some_lines_of_a_new_file() {
    let Some(_) = enter("some_lines_of_a_new_file") else {
        return;
    };
    write("new.txt", "a\nb\nc\nd");
    let mut session = diff().await;
    session.keys("jv").await;
    session.keys("j").await;
    session.keys("s").await;
    session
        .wait_for_footer("hunk 1/1 partly staged · file 1/1")
        .await;
    assert_eq!(index("new.txt"), "a\nb\n");
    assert_eq!(read("new.txt"), "a\nb\nc\nd");
    // the last one, without an ending
    session.keys("vG").await;
    session.keys("okkks").await;
    session.keys("vu").await;
    session.keys("vGou").await;
    session.wait_for_footer("hunk 1/1").await;
    // untracked again
    assert_eq!(run(&["status", "--porcelain"]), "?? new.txt\n");
    // and lines of it are reverted without a question
    session.keys("vjr").await;
    session
        .wait_for_screen("the lines are gone", |rows| !on_screen(rows, "+ b"))
        .await;
    assert_eq!(read("new.txt"), "c\nd");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_lines_of_a_deleted_file() {
    let Some(_) = enter("the_lines_of_a_deleted_file") else {
        return;
    };
    write("a.txt", "a\nb\nc\n");
    write("b.txt", "x\n");
    commit_all();
    std::fs::remove_file(cwd().join("a.txt")).unwrap();
    let mut session = diff().await;
    session.keys("vs").await;
    session
        .wait_for_footer("hunk 1/1 partly staged · file 1/1")
        .await;
    assert_eq!(index("a.txt"), "b\nc\n");
    session.keys("vGs").await;
    session.wait_for_footer("hunk 1/1 staged · file 1/1").await;
    assert_eq!(run(&["status", "--porcelain"]), "D  a.txt\n");
    // a line of it is back in the index
    session.keys("vu").await;
    session
        .wait_for_footer("hunk 1/1 partly staged · file 1/1")
        .await;
    assert_eq!(index("a.txt"), "a\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_mode_and_the_encoding_stay() {
    use std::os::unix::fs::PermissionsExt;
    let Some(_) = enter("the_mode_and_the_encoding_stay") else {
        return;
    };
    write("a.txt", b"caf\xe9\nd\xe9j\xe0 vu\ncr\xe8me br\xfbl\xe9e\n");
    commit_all();
    write("a.txt", b"th\xe9\nd\xe9j\xe0 vu\ncr\xe8me fra\xeeche\n");
    std::fs::set_permissions(cwd().join("a.txt"), PermissionsExt::from_mode(0o755)).unwrap();
    let mut session = diff().await;
    session.keys("vs").await;
    session.wait_for_footer("hunk 1/2 staged · file 1/1").await;
    // as git stores it: the patch of that hunk has these bytes
    write("should", b"th\xe9\nd\xe9j\xe0 vu\ncr\xe8me br\xfbl\xe9e\n");
    let id = run(&["hash-object", "should"]);
    assert_eq!(entry("a.txt"), format!("100644 {} 0\ta.txt\n", id.trim()));
    // the whole file takes the mode too
    session.keys("S").await;
    session.wait_for_footer("hunk 1/2 staged · file 1/1").await;
    assert!(entry("a.txt").starts_with("100755"), "{}", entry("a.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn line_endings_are_said_and_not_marked() {
    let Some(_) = enter("line_endings_are_said_and_not_marked") else {
        return;
    };
    write("a.txt", HEAD);
    commit_all();
    let crlf = |text: &str| text.replace('\n', "\r\n");
    write("a.txt", crlf(HEAD));
    let mut session = Session::new();
    session.keys(":open a.txt<ret><space>=").await;
    let note = "line endings changed: LF -> CRLF";
    session
        .wait_for_screen(note, |rows| on_screen(rows, note))
        .await;
    println!("{}", session.rows().join("\n"));
    assert!(on_screen(&session.rows(), "DIFF  line endings"));
    assert!(!on_screen(&session.rows(), "- one"));
    session.keys("s").await;
    assert_eq!(
        status(&session.app),
        "Only the line endings changed: they are staged with the whole file"
    );
    session.keys("q").await;

    // with another change too, only that one is marked, and its lines take the index's endings
    write("a.txt", crlf(WORK));
    session.keys(":reload<ret><space>=").await;
    session.wait_for_footer("hunk 1/2").await;
    assert!(on_screen(&session.rows(), note));
    session.keys("s").await;
    session.wait_for_footer("hunk 1/2 staged").await;
    assert_eq!(index("a.txt"), WORK.replace("EIGHT", "eight"));
    session.keys("nvr").await;
    session.wait_for_footer("hunk 1/1 staged").await;
    assert_eq!(read("a.txt"), crlf(&WORK.replace("EIGHT", "eight")));
    // the whole file is staged as it is
    session.keys("S").await;
    session.wait_for_footer("hunk 1/1 staged").await;
    assert_eq!(index("a.txt"), read("a.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_moved_file_is_staged_with_its_lines() {
    let Some(_) = enter("a_moved_file_is_staged_with_its_lines") else {
        return;
    };
    let head: String = (1..30).map(|n| format!("line {n}\n")).collect();
    write("old.txt", &head);
    commit_all();
    std::fs::remove_file(cwd().join("old.txt")).unwrap();
    let work = head
        .replace("line 3\n", "three\n")
        .replace("line 20\n", "twenty\n");
    write("new.txt", &work);
    let mut session = diff().await;
    session.keys("vs").await;
    session.wait_for_footer("hunk 1/2 staged · file 1/1").await;
    assert_eq!(index("new.txt"), head.replace("line 3\n", "three\n"));
    assert_eq!(entry("old.txt"), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_lines_of_a_commit_are_not_selected() {
    let Some(_) = enter("the_lines_of_a_commit_are_not_selected") else {
        return;
    };
    two_hunks();
    commit_all();
    let mut session = Session::open_log().await;
    session.keys("<ret>").await;
    session
        .wait_for_screen("the files", |rows| on_screen(rows, "a.txt"))
        .await;
    session.keys("<ret>").await;
    session.wait_for_footer("hunk 1/2").await;
    session.keys("v").await;
    assert_eq!(
        status(&session.app),
        "Only uncommitted changes can be staged by lines"
    );
}
