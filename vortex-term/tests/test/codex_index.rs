//! Codex, the Index: its columns, its keys (`j` `k` `h` `l`, `Enter`, `Esc`), the index numbers
//! typed with digits, the settling of the focus column's order, no calls asked and no connection
//! lines drawn, and `e` to the Atlas and back.
//!
//! The repositories are small and made for each test. What the language server gives (imports,
//! calls) comes from the scripted fake server of `codex_facts.rs`; every wait has a deadline.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::json;
use vortex_codex_layout::index::{Index, Role};
use vortex_codex_layout::sections::SectionKind;
use vortex_core::Position;
use vortex_term::application::Application;
use vortex_term::codex::{session, Codex};

use super::codex::{codex, open_at, place, repo};
use super::codex_facts::{range, Fixture};
use super::codex_streaming::{codex_of, place_of};
use super::fake_lsp::Script;
use super::git_log::{screen_rows, status, Session};

const DEADLINE: Duration = Duration::from_secs(20);

/// The repository of `codex.rs` (`src`, `src/net`, `docs`, a README), plus `many/` with twelve
/// files (`file01.rs` has one function, `file12.rs` twelve: the Index lists them heaviest first,
/// so item 1 is `file12.rs`, item 12 `file01.rs`) and `five/` with five files (`f1.rs` to
/// `f5.rs`, the same way).
fn numbered_repo() -> (tempfile::TempDir, PathBuf) {
    let (dir, root) = repo();
    let functions = |count: usize| -> String {
        (1..=count)
            .map(|n| format!("pub fn item{n}() {{\n    let x = 1;\n    let y = x + 1;\n}}\n\n"))
            .collect()
    };
    std::fs::create_dir_all(root.join("many")).unwrap();
    for n in 1..=12 {
        std::fs::write(root.join(format!("many/file{n:02}.rs")), functions(n)).unwrap();
    }
    std::fs::create_dir_all(root.join("five")).unwrap();
    for n in 1..=5 {
        std::fs::write(root.join(format!("five/f{n}.rs")), functions(n)).unwrap();
    }
    (dir, root)
}

/// Codex open on `path` (relative to the repository) in the Index, drawn, with the cursor
/// where the Index put it: `cursor`.
async fn open_index(root: &Path, path: &str, cursor: &str) -> Session {
    let mut session = open_at(root, "src/main.rs", 1);
    session
        .keys(&format!(":codex {}/{path}<ret>", root.display()))
        .await;
    session.wait_for_place(path, cursor).await;
    session.run_for(Duration::from_millis(60)).await;
    assert!(!codex(&session).unwrap().expanded());
    session
}

fn index(session: &Session) -> &Index {
    codex(session)
        .and_then(Codex::index)
        .expect("the Index is drawn")
}

fn sheet(session: &Session) -> String {
    index(session).sheet.to_text()
}

fn codex_status(session: &Session) -> String {
    codex(session)
        .expect("Codex is open")
        .status(&session.app.editor)
}

/// Runs the editor until `check` holds, or fails after the deadline.
async fn wait_until(session: &mut Session, what: &str, check: impl Fn(&Session) -> bool) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        session.run_for(Duration::from_millis(30)).await;
        if check(session) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for: {what}\nplace: {:?}\n{}",
            place(session),
            screen_rows(&session.app).join("\n")
        );
    }
}

/// The same on a fixture (an editor with a language server).
async fn until(fixture: &mut Fixture, what: &str, check: impl Fn(&Application) -> bool) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        fixture.harness.step(Duration::from_millis(50)).await;
        if check(&fixture.harness.app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for: {what}\nplace: {:?}\nrows: {:#?}",
            place_of(&fixture.harness.app),
            fixture.rows(),
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The roles of the columns, left to right.
fn roles(index: &Index) -> Vec<Role> {
    index.columns.iter().map(|column| column.role).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn three_columns_the_breadcrumbs_the_level_and_what_is_below_the_cursor() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net", "src/net/http.rs").await;
    // the symbols of `http.rs` (the cursor's item) arrive in the column on the right
    wait_until(&mut session, "the symbols of http.rs", |session| {
        index(session).column(Role::Right).is_some_and(|column| {
            column.sections.first().is_some_and(|section| {
                section.kind == SectionKind::Symbols && section.items.len() == 3
            })
        })
    })
    .await;
    let index = index(&session);
    assert_eq!(
        roles(index),
        [Role::Crumbs, Role::Middle, Role::Right],
        "{}",
        index.sheet.to_text()
    );
    // left to right
    let xs: Vec<usize> = index.columns.iter().map(|column| column.x).collect();
    assert!(xs.windows(2).all(|pair| pair[0] < pair[1]), "{xs:?}");
    // the breadcrumbs: the repository, `src`, `net`, the last one marked
    let crumbs = index.column(Role::Crumbs).unwrap();
    assert_eq!(crumbs.items().count(), 3, "{}", index.sheet.to_text());
    assert_eq!(
        crumbs.marked_item().map(|(_, id)| id),
        crumbs.items().last().map(|(_, id)| id)
    );
    // the middle column lists the folder's two files, the cursor on the first
    let middle = index.middle().unwrap();
    assert_eq!(middle.items().count(), 2);
    assert_eq!(middle.marked_item().map(|(section, _)| section), Some(0));
    // and the sheet shows the names of each
    let text = sheet(&session);
    for name in [
        "src",
        "net",
        "http.rs",
        "tcp.rs",
        "get",
        "post",
        "Imports",
        "Imported by",
    ] {
        assert!(text.contains(name), "{name}:\n{text}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn j_and_k_move_through_the_focus_column_and_stop_at_the_ends() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net", "src/net/http.rs").await;
    // at the top: `k` stays
    session.keys("k").await;
    session.run_for(Duration::from_millis(100)).await;
    assert_eq!(place(&session).unwrap().1, "src/net/http.rs");
    session.keys("j").await;
    session.wait_for_place("src/net", "src/net/tcp.rs").await;
    // at the bottom: `j` stays
    session.keys("j").await;
    session.run_for(Duration::from_millis(100)).await;
    assert_eq!(place(&session).unwrap().1, "src/net/tcp.rs");
    session.keys("k").await;
    session.wait_for_place("src/net", "src/net/http.rs").await;
    // moving never changes the focus
    assert_eq!(place(&session).unwrap().0, "src/net");
}

#[tokio::test(flavor = "multi_thread")]
async fn l_goes_into_the_item_and_h_comes_back_with_the_cursor_where_it_was() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src", "src/net").await;
    // into a folder: it is the focus, the cursor on its first item
    session.keys("l").await;
    session.wait_for_place("src/net", "src/net/http.rs").await;
    // into a code file: its symbols are the column
    session.keys("l").await;
    wait_until(&mut session, "inside http.rs", |session| {
        place(session).is_some_and(|(focus, cursor)| {
            focus == "src/net/http.rs" && cursor.starts_with("src/net/http.rs > ")
        })
    })
    .await;
    // back out: the cursor on the file it came from, then on the folder
    session.keys("h").await;
    session.wait_for_place("src/net", "src/net/http.rs").await;
    session.keys("h").await;
    session.wait_for_place("src", "src/net").await;
    session.keys("h").await;
    session.wait_for_place("", "src").await;
    // at the top, `h` has nowhere to go
    session.keys("h").await;
    session.run_for(Duration::from_millis(100)).await;
    assert_eq!(
        place(&session),
        Some((String::new(), "src".to_string())),
        "{:#?}",
        screen_rows(&session.app)
    );
    assert!(codex(&session).is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_folder_does_what_l_does() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src", "src/net").await;
    session.keys("<ret>").await;
    session.wait_for_place("src/net", "src/net/http.rs").await;
    assert!(codex(&session).is_some());
    // from the repository's level too
    session.keys("hh").await;
    session.wait_for_place("", "src").await;
    session.keys("<ret>").await;
    session.wait_for_place("src", "src/net").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_file_opens_it_in_the_editor_and_closes_codex() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net", "src/net/http.rs").await;
    session.keys("j").await;
    session.wait_for_place("src/net", "src/net/tcp.rs").await;
    session.keys("<ret>").await;
    assert!(codex(&session).is_none());
    assert!(session.app.editor.focused_screen().is_none());
    let (_view, doc) = vortex_view::current_ref!(session.app.editor);
    assert!(
        doc.path().unwrap().ends_with("src/net/tcp.rs"),
        "{:?}",
        doc.path()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_symbol_opens_the_editor_at_its_line() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net", "src/net/http.rs").await;
    session.keys("l").await;
    wait_until(&mut session, "inside http.rs", |session| {
        place(session).is_some_and(|(focus, _)| focus == "src/net/http.rs")
    })
    .await;
    // the symbols are all as heavy: the order is by name (get, post, send)
    session.keys("j").await;
    session
        .wait_for_place("src/net/http.rs", "src/net/http.rs > post")
        .await;
    session.keys("<ret>").await;
    assert!(codex(&session).is_none());
    let (view, doc) = vortex_view::current_ref!(session.app.editor);
    assert!(doc.path().unwrap().ends_with("src/net/http.rs"));
    let text = doc.text().slice(..);
    let line = text.char_to_line(doc.selection(view.id).primary().cursor(text));
    assert_eq!(line, 10, "the line of `pub fn post`");
}

#[tokio::test(flavor = "multi_thread")]
async fn esc_goes_up_a_level_and_closes_codex_at_the_repository() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net", "src/net/http.rs").await;
    session.keys("<esc>").await;
    session.wait_for_place("src", "src/net").await;
    session.keys("<esc>").await;
    session.wait_for_place("", "src").await;
    assert!(codex(&session).is_some());
    session.keys("<esc>").await;
    assert!(codex(&session).is_none());
    assert!(session.app.editor.focused_screen().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_numbers_of_a_big_folder_are_padded_to_the_same_width() {
    let (_dir, root) = numbered_repo();
    let session = open_index(&root, "many", "many/file12.rs").await;
    let column = index(&session).middle().unwrap();
    assert_eq!(column.items().count(), 12);
    assert_eq!(column.digits(0), 2);
    assert_eq!(column.number(0, 0), "01");
    let text = sheet(&session);
    assert!(text.contains("01") && text.contains("12"), "{text}");
    // a folder of fewer than ten items: one digit
    let session = open_index(&root, "five", "five/f5.rs").await;
    assert_eq!(index(&session).middle().unwrap().digits(0), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_digit_moves_the_cursor_to_the_item_with_the_number_so_far() {
    let (_dir, root) = numbered_repo();
    let mut session = open_index(&root, "many", "many/file12.rs").await;
    assert_eq!(codex_status(&session), "index, folder");
    // a leading zero: no item yet, the status shows the number being typed
    session.keys("0").await;
    assert_eq!(place(&session).unwrap().1, "many/file12.rs");
    assert_eq!(codex_status(&session), "#0_");
    assert_eq!(codex(&session).unwrap().digits(), "0");
    // the second: item 05 is `file08.rs` (the order is heaviest first), a hover, not an open
    session.keys("5").await;
    session.wait_for_place("many", "many/file08.rs").await;
    assert_eq!(codex_status(&session), "index, folder");
    assert_eq!(codex(&session).unwrap().digits(), "");
    assert!(codex(&session).is_some());
    // a two digit number that is the last item: by way of the first one
    session.keys("1").await;
    session.wait_for_place("many", "many/file12.rs").await;
    assert_eq!(codex_status(&session), "#1_");
    session.keys("2").await;
    session.wait_for_place("many", "many/file01.rs").await;
    // no number of two digits starts with 9 here: it ends at once
    session.keys("9").await;
    session.wait_for_place("many", "many/file04.rs").await;
    assert_eq!(codex_status(&session), "index, folder");
    // and the next key acts on the item that was typed
    session.keys("5<ret>").await;
    session.run_for(Duration::from_millis(100)).await;
    assert!(codex(&session).is_none());
    let (_, doc) = vortex_view::current_ref!(session.app.editor);
    assert!(doc.path().unwrap().ends_with("many/file08.rs"));
    // the status line of the editor stays empty: the number is shown by Codex's own status
    assert!(status(&session.app).is_empty(), "{}", status(&session.app));
}

#[tokio::test(flavor = "multi_thread")]
async fn esc_after_a_digit_only_cancels_the_number() {
    let (_dir, root) = numbered_repo();
    let mut session = open_index(&root, "many", "many/file12.rs").await;
    session.keys("j1").await;
    session.wait_for_place("many", "many/file12.rs").await;
    assert_eq!(codex_status(&session), "#1_");
    session.keys("<esc>").await;
    assert_eq!(codex_status(&session), "index, folder");
    // back where it was
    assert_eq!(
        place(&session),
        Some(("many".to_string(), "many/file11.rs".to_string()))
    );
    assert!(codex(&session).is_some());
    // typing the number again starts from nothing: `1` `2` is item 12, not `1` `1` `2`
    session.keys("12").await;
    session.wait_for_place("many", "many/file01.rs").await;
    // and a second Esc is the usual one: up a level
    session.keys("<esc>").await;
    session.wait_for_place("", "many").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_paging_keys_and_gg_ge_move_in_the_index() {
    let (_dir, root) = numbered_repo();
    let mut session = open_index(&root, "many", "many/file12.rs").await;
    session.keys("ge").await;
    session.wait_for_place("many", "many/file01.rs").await;
    session.keys("gg").await;
    session.wait_for_place("many", "many/file12.rs").await;
    // a page goes on to what was cut off, and never past the end
    for _ in 0..12 {
        let before = place(&session).unwrap().1;
        session.keys("<pagedown>").await;
        session.run_for(Duration::from_millis(60)).await;
        // what it leaves is still shown: nothing in between was skipped
        let name = before.rsplit('/').next().unwrap();
        let rows = screen_rows(&session.app).join("\n");
        assert!(rows.contains(name), "{before} isn't in\n{rows}");
    }
    session.wait_for_place("many", "many/file01.rs").await;
    session.keys("<C-u>").await;
    session.run_for(Duration::from_millis(60)).await;
    assert_ne!(place(&session).unwrap().1, "many/file01.rs");
    for _ in 0..12 {
        session.keys("<C-b>").await;
    }
    session.wait_for_place("many", "many/file12.rs").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn digits_are_numbers_never_counts() {
    let (_dir, root) = numbered_repo();
    // twelve items: `1` goes to the first and waits for a second digit; `j` ends the number and
    // moves exactly one
    let mut session = open_index(&root, "many", "many/file12.rs").await;
    session.keys("jj1").await;
    session.wait_for_place("many", "many/file12.rs").await;
    assert_eq!(codex_status(&session), "#1_");
    session.keys("j").await;
    session.wait_for_place("many", "many/file11.rs").await;
    assert_eq!(codex_status(&session), "index, folder");
    assert_eq!(codex(&session).unwrap().digits(), "");

    // five items, one digit: `3` goes to item 3 at once, `j` then moves one item
    let mut session = open_index(&root, "five", "five/f5.rs").await;
    session.keys("3").await;
    session.wait_for_place("five", "five/f3.rs").await;
    session.keys("j").await;
    session.wait_for_place("five", "five/f2.rs").await;
    session.run_for(Duration::from_millis(100)).await;
    assert_eq!(place(&session).unwrap().1, "five/f2.rs");
}

/// `src/a/one.rs` imports `src/b/two.rs`.
const ONE: &str = "use crate::b::two;\n\npub fn one() {}\n";
const TWO: &str = "pub fn two() {}\n";

/// The fake server resolves the import of `one.rs`, after `delay_ms`.
async fn imports_fixture(delay_ms: u64) -> Fixture {
    let script = move |root: &Path| {
        Script::new()
            .capabilities(json!({"definitionProvider": true}))
            .delay("textDocument/definition", delay_ms)
            .definition(
                json!({"uri_suffix": "src/a/one.rs", "line": 0}),
                Fixture::location(root, "src/b/two.rs", 0, 7, 10),
            )
    };
    Fixture::start(
        &[("src/a/one.rs", ONE), ("src/b/two.rs", TWO)],
        Some(&script),
        "src/a/one.rs",
        Position::new(0, 0),
    )
    .await
}

pub(super) fn settled(app: &Application) -> bool {
    codex_of(app).is_some_and(Codex::order_settled)
}

/// The names of the items of the middle column, in their order.
pub(super) fn column(app: &Application) -> Vec<String> {
    let names = || {
        let column = codex_of(app)?.index()?.middle()?;
        session::with(&app.editor, |session| {
            let graph = &session.map.as_ref()?.graph;
            let items = column.items();
            Some(items.map(|(_, id)| graph.node(id).name.clone()).collect())
        })?
    };
    names().unwrap_or_default()
}

fn weights_in(app: &Application) -> bool {
    session::with(&app.editor, |session| session.weights_in()).unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_order_settles_once_the_weights_are_in() {
    let mut fixture = imports_fixture(0).await;
    let root = fixture.root.clone();
    fixture
        .keys(&format!(":codex {}/src<ret>", root.display()))
        .await;
    // no key is pressed: the weights alone settle it
    until(&mut fixture, "the order settled", settled).await;
    assert!(
        weights_in(&fixture.harness.app),
        "settled before the imports were answered"
    );
    // the imports were asked and answered
    assert!(
        fixture
            .edges()
            .iter()
            .any(|edge| edge.starts_with("Imports")),
        "{:#?}",
        fixture.edges()
    );
    // and it holds
    let before = column(&fixture.harness.app);
    assert_eq!(before.len(), 2);
    fixture.harness.pump_for(Duration::from_millis(200)).await;
    assert!(settled(&fixture.harness.app));
    assert_eq!(column(&fixture.harness.app), before);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_in_the_column_settles_the_order_at_once() {
    // the server answers the imports 8 s late: the weights are not in when `j` is pressed
    let mut fixture = imports_fixture(8000).await;
    let root = fixture.root.clone();
    fixture
        .keys(&format!(":codex {}/src<ret>", root.display()))
        .await;
    until(&mut fixture, "the Index drawn on src", |app| {
        place_of(app).is_some_and(|(focus, cursor)| focus == "src" && cursor != "src")
    })
    .await;
    assert!(
        !weights_in(&fixture.harness.app),
        "the imports were answered already"
    );
    assert!(!settled(&fixture.harness.app));
    let before = place_of(&fixture.harness.app).unwrap();
    fixture.keys("j").await;
    let after = place_of(&fixture.harness.app).unwrap();
    assert_ne!(before.1, after.1, "the cursor moved");
    assert!(settled(&fixture.harness.app));
    assert!(
        !weights_in(&fixture.harness.app),
        "settled by the key, not the weights"
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn after_l_into_another_folder_the_order_is_unsettled_until_its_weights_are_in() {
    let mut fixture = imports_fixture(4000).await;
    let root = fixture.root.clone();
    fixture
        .keys(&format!(":codex {}/src<ret>", root.display()))
        .await;
    until(&mut fixture, "the Index drawn on src", |app| {
        place_of(app).is_some_and(|(focus, cursor)| focus == "src" && cursor != "src")
    })
    .await;
    assert!(
        !weights_in(&fixture.harness.app),
        "the imports were answered already"
    );
    // moving settles `src`'s order
    fixture.keys("j").await;
    assert!(settled(&fixture.harness.app));
    // into the folder under the cursor: a new focus, an order that is not settled
    fixture.keys("l").await;
    let (focus, _) = place_of(&fixture.harness.app).unwrap();
    assert!(focus == "src/a" || focus == "src/b", "{focus}");
    assert!(
        !settled(&fixture.harness.app),
        "the new focus's order is settled before its weights"
    );
    // it settles by itself when the imports are answered
    until(&mut fixture, "the order settled again", settled).await;
    assert!(weights_in(&fixture.harness.app));
    assert_eq!(place_of(&fixture.harness.app).unwrap().0, focus);
    fixture.finish().await;
}

const LIB: &str =
    "pub fn first() {\n    util::target();\n}\n\npub fn second() {\n    util::target();\n}\n";
const UTIL: &str = "pub fn target() {}\n";

/// A repository whose functions call `util::target`, with a server that answers call
/// hierarchy requests; the editor is on `src/lib.rs`.
async fn calls_fixture() -> Fixture {
    let script = |root: &Path| {
        let mut script = Script::new()
            .capabilities(json!({"callHierarchyProvider": true}))
            .call_item(
                "src/util.rs",
                0,
                Fixture::item(root, "src/util.rs", "target", 0, 7, 13),
            );
        for (line, name) in [(0, "first"), (4, "second")] {
            script = script
                .call_item(
                    "src/lib.rs",
                    line,
                    Fixture::item(root, "src/lib.rs", name, line, 7, 7 + name.len() as u32),
                )
                .outgoing_calls_in(
                    name,
                    "src/lib.rs",
                    json!([{
                        "to": Fixture::item(root, "src/util.rs", "target", 0, 7, 13),
                        "fromRanges": [range(line + 1, 4, 10)],
                    }]),
                );
        }
        script
    };
    Fixture::start(
        &[("src/lib.rs", LIB), ("src/util.rs", UTIL)],
        Some(&script),
        "src/lib.rs",
        Position::new(1, 4),
    )
    .await
}

fn call_requests(fixture: &Fixture) -> usize {
    let log = fixture.log();
    log.count("textDocument/prepareCallHierarchy") + log.count("callHierarchy/outgoingCalls")
}

#[tokio::test(flavor = "multi_thread")]
async fn the_index_asks_calls_only_for_the_functions_it_shows() {
    let mut fixture = calls_fixture().await;
    let root = fixture.root.clone();
    fixture
        .keys(&format!(":codex {}/src<ret>", root.display()))
        .await;
    // at the folder no function is shown: everything else the Index wants is in (the symbols of
    // both files, the order settled)
    until(&mut fixture, "the Index settled with its symbols", |app| {
        settled(app)
            && session::with(&app.editor, |s| {
                s.model.as_ref().is_some_and(|model| {
                    ["src/lib.rs", "src/util.rs"].iter().all(|file| {
                        model
                            .file(&root.join(file))
                            .is_some_and(|id| !model.symbols(id).is_empty())
                    })
                })
            }) == Some(true)
    })
    .await;
    // a good while for a request that would be asked
    fixture.harness.pump_for(Duration::from_millis(800)).await;
    assert!(!codex_of(&fixture.harness.app).unwrap().expanded());
    assert_eq!(
        call_requests(&fixture),
        0,
        "the Index asked for calls at a folder: {:#?}",
        fixture.requests()
    );
    // into `lib.rs`: its functions are the middle column, their calls are asked
    if place_of(&fixture.harness.app).is_some_and(|(_, cursor)| cursor != "src/lib.rs") {
        fixture.keys("j").await;
    }
    assert_eq!(place_of(&fixture.harness.app).unwrap().1, "src/lib.rs");
    fixture.keys("l").await;
    let deadline = Instant::now() + DEADLINE;
    while call_requests(&fixture) == 0 {
        fixture.harness.pump_for(Duration::from_millis(50)).await;
        assert!(
            Instant::now() < deadline,
            "no calls asked in lib.rs: {:#?}\n{}",
            fixture.requests(),
            fixture.rows().join("\n")
        );
    }
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_index_draws_no_connection_lines() {
    // the Atlas's connection glyphs: arrows, heavy and double lines
    const GLYPHS: &str = "→←↑↓━┃═║";
    let mut fixture = imports_fixture(0).await;
    let root = fixture.root.clone();
    fixture
        .keys(&format!(":codex {}/src<ret>", root.display()))
        .await;
    // there is something to connect: the import of one.rs is in the model
    fixture
        .until_model("the import edge", |model, root| {
            let (Some(one), Some(two)) = (
                model.file(&root.join("src/a/one.rs")),
                model.file(&root.join("src/b/two.rs")),
            ) else {
                return false;
            };
            model
                .edges()
                .any(|edge| edge.from == one && model.file_of(edge.to) == Some(two))
        })
        .await;
    until(&mut fixture, "the order settled", settled).await;
    let sheets = |fixture: &Fixture| -> String {
        codex_of(&fixture.harness.app)
            .and_then(Codex::index)
            .map(|index| index.sheet.to_text())
            .unwrap_or_default()
    };
    // at `src`, in each folder, in the file with the import, and back at the top
    for keys in ["", "l", "l", "hh", "j", "l"] {
        fixture.keys(keys).await;
        fixture.harness.pump_for(Duration::from_millis(200)).await;
        let text = sheets(&fixture);
        assert!(!text.trim().is_empty(), "after {keys:?}: an empty sheet");
        assert!(
            !text.chars().any(|ch| GLYPHS.contains(ch)),
            "after {keys:?}:\n{text}"
        );
    }
    // the sheet is the real one: it has names and boxes
    assert!(!sheets(&fixture).trim().is_empty());
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e_toggles_the_atlas_and_back() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src", "src/net").await;
    assert!(!codex(&session).unwrap().expanded());
    assert_eq!(codex_status(&session), "index, folder");
    session.keys("e").await;
    assert!(codex(&session).unwrap().expanded());
    session.run_for(Duration::from_millis(60)).await;
    assert_eq!(codex_status(&session), "atlas, folder");
    // the Atlas is drawn
    assert!(codex(&session).unwrap().drawing().is_some());
    // the place is the same
    assert_eq!(
        place(&session),
        Some(("src".to_string(), "src/net".to_string()))
    );
    session.keys("e").await;
    assert!(!codex(&session).unwrap().expanded());
    assert_eq!(codex_status(&session), "index, folder");
}

#[tokio::test(flavor = "multi_thread")]
async fn in_the_index_plus_t_and_c_change_nothing() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src", "src/net").await;
    let toggles = codex(&session).unwrap().toggles();
    assert_eq!(toggles, (true, true));
    let rows = screen_rows(&session.app);
    for key in ["+", "=", "-", "t", "c", "H", "J", "K", "L"] {
        session.keys(key).await;
        session.run_for(Duration::from_millis(30)).await;
        let codex = codex(&session).expect("Codex stays open");
        assert_eq!(codex.toggles(), toggles, "after {key:?}");
        assert!(!codex.expanded(), "after {key:?}");
        assert!(
            codex.scale().is_none(),
            "after {key:?}: a camera in the Index"
        );
        assert_eq!(
            codex.status(&session.app.editor),
            "index, folder",
            "after {key:?}"
        );
        assert_eq!(
            place(&session),
            Some(("src".to_string(), "src/net".to_string())),
            "after {key:?}"
        );
    }
    assert_eq!(screen_rows(&session.app), rows);
}
