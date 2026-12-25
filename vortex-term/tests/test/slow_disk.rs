//! A disk that doesn't answer holds nothing: what is read from it is read in the background, and
//! the keys work meanwhile.
//!
//! The disk is a named pipe with the name of a file that is read on the way (`.gitignore` for a
//! listing, `.editorconfig` for a file): opening it waits until the test lets it go, however long
//! that takes. A read on the main thread would never return.

use std::path::{Path, PathBuf};

use super::{hex_view::*, *};
use vortex_view::doc;

/// A file that nobody can read until [`Self::answer`].
struct Unanswered(PathBuf);

impl Unanswered {
    fn new(path: PathBuf) -> Self {
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(made.unwrap().success());
        Self(path)
    }

    /// Whoever waits for the file reads an empty one, and there is none for the next.
    fn answer(self) {}
}

/// (a test that fails answers too: the runtime waits for its threads before the test ends)
impl Drop for Unanswered {
    fn drop(&mut self) {
        let gone = self.0.with_extension("gone");
        std::fs::rename(&self.0, &gone).unwrap();
        // (to read and write: that doesn't wait for a reader, and there may be none)
        let _ = std::fs::File::options().read(true).write(true).open(gone);
    }
}

/// A directory in one of its own: a test that completes a path reads what is ignored in each
/// directory beside its own, which must not be a pipe of another test.
fn directory() -> (tempfile::TempDir, PathBuf) {
    let own = tempfile::tempdir().unwrap();
    let dir = own.path().join("disk");
    std::fs::create_dir(&dir).unwrap();
    (own, dir)
}

fn session() -> Session {
    Session::new(helpers::AppBuilder::new().build().unwrap())
}

fn text(session: &Session) -> String {
    doc!(session.app.editor).text().to_string()
}

fn shows(app: &vortex_term::application::Application, text: &str) -> bool {
    screen_rows(app).iter().any(|row| row.contains(text))
}

/// A text file of 5 MB.
fn large_file(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, "let line = \"of some text\";\n".repeat(200_000)).unwrap();
    path
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_file_opens_once_it_is_read() {
    let (_own, dir) = directory();
    let large = large_file(&dir, "large.txt");
    let disk = Unanswered::new(dir.join(".editorconfig"));
    let mut session = session();
    session
        .keys(&format!(":o {}:3<ret>", large.display()))
        .await;
    // the keys work in the window that is there
    session.keys("ihello<esc>").await;
    assert_eq!(text(&session), "hello\n");
    assert!(shows(&session.app, "Reading large.txt"));
    // asked for again, it isn't read twice
    session.keys(&format!(":o {}<ret>", large.display())).await;

    disk.answer();
    let opened = |app: &vortex_term::application::Application| {
        doc!(app.editor)
            .path()
            .is_some_and(|path| path.ends_with("large.txt"))
    };
    session.wait_for("the file", opened).await;
    assert!(!shows(&session.app, "Reading"));
    let (view, doc) = vortex_view::current_ref!(session.app.editor);
    let cursor = doc
        .selection(view.id)
        .primary()
        .cursor(doc.text().slice(..));
    assert_eq!(doc.text().char_to_line(cursor), 2, "at the line asked for");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_file_does_not_take_a_window_that_moved_on() {
    let (_own, dir) = directory();
    let large = large_file(&dir, "large.txt");
    let disk = Unanswered::new(dir.join(".editorconfig"));
    let elsewhere = tempfile::tempdir().unwrap();
    let small = elsewhere.path().join("small.txt");
    std::fs::write(&small, "small\n").unwrap();
    let mut session = session();
    session.keys(&format!(":o {}<ret>", large.display())).await;
    session.keys(&format!(":o {}<ret>", small.display())).await;
    assert_eq!(text(&session), "small\n");

    disk.answer();
    let large = std::fs::canonicalize(large).unwrap();
    session
        .wait_for("the file", |app| {
            app.editor.document_id_by_path(&large).is_some()
        })
        .await;
    assert_eq!(text(&session), "small\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_file_picker_lists_in_the_background() {
    let (_own, dir) = directory();
    std::fs::write(dir.join("found.txt"), "").unwrap();
    let disk = Unanswered::new(dir.join(".gitignore"));
    let mut session = session();
    session.keys(&format!(":o {}<ret>", dir.display())).await;
    session.keys("found").await;
    assert!(!shows(&session.app, "found.txt"));
    disk.answer();
    session
        .wait_for("the row", |app| shows(app, "found.txt"))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_is_read_in_the_background() {
    let (_own, dir) = directory();
    std::fs::write(dir.join("previewed.txt"), "the contents\n").unwrap();
    let disk = Unanswered::new(dir.join(".editorconfig"));
    let mut session = session();
    session.resize(160, 40).await;
    session.keys(&format!(":o {}<ret>", dir.display())).await;
    session
        .wait_for("the row", |app| shows(app, "previewed.txt"))
        .await;
    session.keys("prev").await;
    assert!(shows(&session.app, "prev"));
    assert!(!shows(&session.app, "the contents"));
    disk.answer();
    session
        .wait_for("the preview", |app| shows(app, "the contents"))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_file_tree_shows_the_directories_it_has() {
    let name = "the_file_tree_shows_the_directories_it_has";
    let Some(work) = super::git_log::Repo::enter_in(module_path!(), name) else {
        return;
    };
    let slow = work.join("slow");
    std::fs::create_dir(&slow).unwrap();
    std::fs::write(slow.join("inside.txt"), "").unwrap();
    let disk = Unanswered::new(slow.join(".gitignore"));
    let app = helpers::AppBuilder::new()
        .with_file(work.join("f1.txt"), None)
        .build()
        .unwrap();
    let mut session = Session::new(app);
    session.keys("<space>e").await;
    session
        .wait_for("the tree", |app| shows(app, "f2.txt"))
        .await;
    // the directory is the first row, the file the next
    session.keys("lj").await;
    // (the preview of the directory, which lists what is in it, gives way to that of the file)
    session
        .wait_for("the preview of the file", |app| !shows(app, "inside.txt"))
        .await;
    disk.answer();
    session
        .wait_for("the directory", |app| shows(app, "inside.txt"))
        .await;
    // the cursor is still on the file, which the rows above it moved down
    session.keys("<ret>").await;
    assert_eq!(text(&session), "f1.txt\n");
    assert!(!shows(&session.app, "inside.txt"));
}

/// The list of the uncommitted changes opens before git is read, and is closed at once.
#[tokio::test(flavor = "multi_thread")]
async fn the_uncommitted_changes_open_before_they_are_read() {
    let name = "the_uncommitted_changes_open_before_they_are_read";
    let Some(work) = super::git_log::Repo::enter_in(module_path!(), name) else {
        return;
    };
    std::fs::write(work.join("m1.txt"), "changed\n").unwrap();
    let mut session = session();
    session.resize(160, 40).await;
    session.keys("<space>l").await;
    session
        .wait_for("the log", |app| shows(app, "Initial commit"))
        .await;
    let disk = Unanswered::new(work.join(".gitignore"));
    session.keys("<ret>").await;
    assert!(shows(&session.app, "Reading the uncommitted changes"));
    session.keys("<esc>").await;
    assert!(!shows(&session.app, "Reading the uncommitted changes"));
    session.keys("<ret>").await;
    disk.answer();
    session
        .wait_for("the row", |app| shows(app, "m1.txt"))
        .await;
}

/// A path in the command line is completed from what is there, and again once more is.
#[tokio::test(flavor = "multi_thread")]
async fn a_path_is_completed_in_the_background() {
    let (_own, dir) = directory();
    std::fs::write(dir.join("completed.txt"), "").unwrap();
    let disk = Unanswered::new(dir.join(".gitignore"));
    let mut session = session();
    session.resize(160, 40).await;
    session.keys(&format!(":o {}/comp", dir.display())).await;
    assert!(shows(&session.app, "/comp"));
    assert!(!shows(&session.app, "completed.txt"));
    disk.answer();
    session
        .wait_for("the name", |app| shows(app, "completed.txt"))
        .await;
    // `tab` takes it
    session.keys("<tab>").await;
    assert!(shows(&session.app, "/completed.txt"));
}

/// A search walks on threads of its own: the one thread of the runtime is free for the rest.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn a_search_leaves_the_runtime_free() {
    let name = "a_search_leaves_the_runtime_free";
    let Some(work) = super::git_log::Repo::enter_in(module_path!(), name) else {
        return;
    };
    let disk = Unanswered::new(work.join(".gitignore"));
    let mut session = session();
    session.resize(160, 40).await;
    session.keys("<space>/m1").await;
    session
        .wait_for("the search", |app| shows(app, "(running)"))
        .await;
    for _ in 0..20 {
        tokio::spawn(tokio::time::sleep(std::time::Duration::from_millis(5)))
            .await
            .unwrap();
    }
    disk.answer();
    session
        .wait_for("the match", |app| shows(app, "m1.txt"))
        .await;
}
