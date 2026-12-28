//! Codex's search (`s`, `/`): what it finds as one types, the code beside it, where `Enter` leads and
//! the way back, and the last search kept.

use vortex_core::Position;
use vortex_term::application::Application;

use super::codex_facts::Fixture;
use super::codex_list::until;
use super::codex_streaming::place_of;
use super::git_log::screen_rows;

const STORE: &str = "\
/// Keeps what was fetched.
pub struct Store;

pub fn open(name: &str) -> Store {
    if name.is_empty() {
        panic!(\"store [{name}] has no place\");
    }
    Store
}

/// Throws away what is too old.
pub fn sweep() {}
";
const MAIN: &str = "mod store;\n\nfn main() {\n    store::open(\"a\");\n    store::sweep();\n}\n";

async fn fixture() -> Fixture {
    let files = [("src/main.rs", MAIN), ("src/store.rs", STORE)];
    let mut fixture = Fixture::start(&files, None, "src/main.rs", Position::new(0, 0)).await;
    let command = format!(":codex {}<ret>", fixture.root.display());
    fixture.keys(&command).await;
    until(&mut fixture, "the Index", |app| place_of(app).is_some()).await;
    fixture
}

fn screen(app: &Application) -> String {
    screen_rows(app).join("\n")
}

fn first(app: &Application) -> String {
    screen_rows(app)[1].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_leads_to_the_line_that_writes_it_and_h_back() {
    let mut fixture = fixture().await;
    let from = place_of(&fixture.harness.app);
    fixture.keys("sstore [web] has no place").await;
    until(&mut fixture, "the function that writes it", |app| {
        first(app).trim_start().starts_with("open") && screen(app).contains("6▌")
    })
    .await;
    assert!(screen(&fixture.harness.app).contains("src/store.rs:6  written in open"));
    fixture.keys("<ret>").await;
    until(&mut fixture, "Codex at it, the line marked", |app| {
        let on = place_of(app).is_some_and(|(_, cursor)| cursor == "src/store.rs > open");
        on && screen(app).contains("6▌")
    })
    .await;
    fixture.keys("h").await;
    assert_eq!(place_of(&fixture.harness.app), from);
    // `Enter` on it opens the editor at that line
    fixture.keys("s<ret>").await;
    until(&mut fixture, "it is there again", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor == "src/store.rs > open")
    })
    .await;
    fixture.keys("<ret>").await;
    let (view, doc) = vortex_view::current_ref!(fixture.harness.app.editor);
    let cursor = doc
        .selection(view.id)
        .primary()
        .cursor(doc.text().slice(..));
    assert_eq!(doc.text().char_to_line(cursor), 5);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_search_is_chosen_so_that_typing_replaces_it() {
    let mut fixture = fixture().await;
    fixture.keys("/sweep").await;
    until(&mut fixture, "sweep", |app| first(app).contains("sweep")).await;
    // the comment over it, and its code
    until(&mut fixture, "its code", |app| {
        screen(app).contains("/// Throws away what is too old.")
    })
    .await;
    fixture.keys("<esc>").await;
    assert!(!screen(&fixture.harness.app).contains("search  sweep"));
    fixture.keys("s").await;
    until(&mut fixture, "sweep again", |app| {
        screen(app).contains("search  sweep") && first(app).contains("sweep")
    })
    .await;
    fixture.keys("main").await;
    until(&mut fixture, "main instead", |app| {
        screen(app).contains("search  main") && first(app).contains("main")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_nobody_wrote_is_said_to_be_nowhere() {
    let mut fixture = fixture().await;
    fixture.keys("sxylophone").await;
    until(&mut fixture, "nothing", |app| {
        screen(app).contains("nothing has these words")
    })
    .await;
    // `Enter` on nothing leaves the page as it is
    fixture.keys("<ret>").await;
    assert!(screen(&fixture.harness.app).contains("search  xylophone"));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn text_that_is_not_written_yet_is_found() {
    let mut fixture = fixture().await;
    let root = fixture.root.clone();
    let keys = format!(
        "<esc>:open {}/src/store.rs<ret>ggO// a marmalade<esc>",
        root.display()
    );
    fixture.keys(&keys).await;
    fixture
        .keys(&format!(":codex {}<ret>smarmalade", root.display()))
        .await;
    until(&mut fixture, "the text of the buffer", |app| {
        screen(app).contains("src/store.rs:1")
    })
    .await;
    fixture.finish().await;
}
