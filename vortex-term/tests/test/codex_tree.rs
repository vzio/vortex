//! Codex: the marks of what isn't committed, what the info line says without a language server, and
//! the ways from the Index to the file tree and to a file's history, and back.

use std::path::Path;

use vortex_core::Position;
use vortex_term::application::Application;

use super::codex_facts::Fixture;
use super::codex_index::settled;
use super::codex_minimap::until;
use super::codex_streaming::place_of;
use super::git_log::screen_rows;

fn git(root: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .current_dir(root)
        .args(["-c", "user.name=Test", "-c", "user.email=t@example.com"])
        .args(args)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

/// `src/a.rs` changed since its commit, `src/b.rs` as committed, and the Index open on `folder`.
async fn open(folder: &str) -> Fixture {
    let prepare = |root: &Path| {
        std::fs::remove_dir(root.join(".git")).unwrap();
        git(root, &["init", "-q", "-b", "main"]);
        git(root, &["add", "."]);
        git(root, &["commit", "-q", "-m", "Begin the work"]);
        std::fs::write(root.join("src/a.rs"), "pub fn a() {}\npub fn c() {}\n").unwrap();
    };
    let files = [
        ("src/a.rs", "pub fn a() {}\n"),
        ("src/b.rs", "pub fn b() {}\n"),
        ("docs/c.rs", "pub fn c() {}\n"),
    ];
    let mut fixture =
        Fixture::start_with(&files, None, "docs/c.rs", Position::new(0, 0), prepare).await;
    let root = fixture.root.clone();
    let command = format!(":codex {}/{folder}<ret>", root.display());
    fixture.keys(&command).await;
    until(&mut fixture, "the order settled", settled).await;
    fixture
}

fn shows(app: &Application, text: &str) -> bool {
    screen_rows(app).iter().any(|row| row.contains(text))
}

/// The mark after `name` on its row, and whether it has the colour `scope`.
fn marked(app: &Application, name: &str, mark: &str, scope: &str) -> bool {
    let rows = screen_rows(app);
    rows.iter().enumerate().any(|(y, row)| {
        let Some(at) = row.find(name) else {
            return false;
        };
        let from = row[..at].chars().count() as u16;
        let colour = app.editor.theme.get(scope).fg;
        // up to the end of its card
        (from + name.len() as u16..app.screen().area.width)
            .map_while(|x| app.screen().get(x, y as u16))
            .take_while(|cell| !matches!(&*cell.symbol, "┐" | "┤"))
            .any(|cell| &*cell.symbol == mark && cell.style().fg == colour)
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn changed_files_have_a_letter_and_the_folders_that_hold_them_a_dot() {
    let mut fixture = open("src").await;
    until(&mut fixture, "the file's mark", |app| {
        marked(app, "a.rs", "M", "diff.delta")
    })
    .await;
    assert!(!marked(&fixture.harness.app, "b.rs", "M", "diff.delta"));
    fixture.keys("h").await;
    until(&mut fixture, "the folder's mark", |app| {
        marked(app, "src/", "●", "diff.delta")
    })
    .await;
    assert!(!marked(&fixture.harness.app, "docs/", "●", "diff.delta"));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_history_of_the_file_under_the_cursor_opens_over_codex_and_closes_to_it() {
    let mut fixture = open("src").await;
    fixture.keys("1").await;
    let place = place_of(&fixture.harness.app);
    fixture.keys("<space>L").await;
    until(&mut fixture, "the history", |app| {
        shows(app, "Begin the work")
    })
    .await;
    // the changes that aren't committed too, as for a buffer
    assert!(shows(&fixture.harness.app, "a.rs · file"));
    fixture.keys("<esc>").await;
    until(&mut fixture, "Codex again", |app| {
        !shows(app, "Begin the work") && place_of(app) == place
    })
    .await;

    // a folder has none
    fixture.keys("h").await;
    fixture.keys("<space>L").await;
    let error = fixture
        .harness
        .app
        .editor
        .get_status()
        .unwrap()
        .0
        .to_string();
    assert!(
        error.ends_with("is a folder: the file history is a file's"),
        "{error}"
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_file_tree_shows_the_item_and_opens_codex_on_another() {
    let mut fixture = open("src").await;
    fixture.keys("1").await;
    assert_eq!(place_of(&fixture.harness.app).unwrap().1, "src/a.rs");
    fixture.keys("<space>E").await;
    until(&mut fixture, "the tree at the item", |app| {
        screen_rows(app)
            .iter()
            .any(|row| row.contains(" > ") && row.contains("a.rs"))
    })
    .await;
    // the next one is `b.rs`
    fixture.keys("jV").await;
    until(&mut fixture, "Codex on it", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor == "src/b.rs")
    })
    .await;
    assert!(!shows(&fixture.harness.app, " > "), "the tree is closed");
    fixture.finish().await;
}
