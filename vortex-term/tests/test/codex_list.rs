//! Codex, the Index's list: what it lists for a file and a function, its digits, `Enter` on a
//! relation, and the callers asked on demand (against the scripted fake server of
//! `codex_facts.rs`).
//!
//! Every wait has a deadline.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::json;
use vortex_codex_layout::index::{Entry, Index, Role};
use vortex_codex_layout::sections::SectionKind;
use vortex_core::Position;
use vortex_term::application::Application;
use vortex_term::codex::Codex;

use super::codex::{codex, open_at, place, repo};
use super::codex_facts::{range, Fixture};
use super::codex_streaming::{codex_of, place_of};
use super::fake_lsp::Script;
use super::git_log::{screen_rows, Session};

const DEADLINE: Duration = Duration::from_secs(20);

/// Codex open on `path` (relative to the repository) in the Index, drawn, the cursor on
/// `cursor`.
async fn open_index(root: &Path, path: &str, cursor: &str) -> Session {
    let mut session = open_at(root, "src/main.rs", 1);
    session
        .keys(&format!(":codex {}/{path}<ret>", root.display()))
        .await;
    session.wait_for_place(path, cursor).await;
    session.run_for(Duration::from_millis(100)).await;
    assert!(!codex(&session).unwrap().expanded());
    session
}

fn screen(session: &Session) -> &Codex {
    codex(session).expect("Codex is open")
}

fn index(session: &Session) -> &Index {
    screen(session).index().expect("the Index is drawn")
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

/// The same on a fixture.
pub(super) async fn until(fixture: &mut Fixture, what: &str, check: impl Fn(&Application) -> bool) {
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

pub(super) fn sheet_of(app: &Application) -> String {
    codex_of(app)
        .and_then(Codex::index)
        .map(|index| index.sheet.to_text())
        .unwrap_or_default()
}

/// Whether the middle column has a section of `kind` with `count` items.
pub(super) fn middle_has(app: &Application, kind: SectionKind, count: usize) -> bool {
    codex_of(app)
        .and_then(Codex::index)
        .and_then(Index::middle)
        .is_some_and(|column| {
            column
                .sections
                .iter()
                .any(|section| section.kind == kind && section.items.len() == count)
        })
}

/// The row of the sheet that has item `item` of section `section` of the list.
fn item_row(index: &Index, section: usize, item: usize) -> String {
    let column = index.middle().unwrap();
    let entry = column
        .entries
        .iter()
        .position(|&entry| entry == Entry::Item(section, item))
        .unwrap();
    let rect = column.rect(entry).expect("the item is shown");
    let text = index.sheet.to_text();
    let row = text.lines().nth(rect.y as usize).unwrap();
    let row: String = row
        .chars()
        .skip(rect.x as usize)
        .take(rect.w as usize)
        .collect();
    row.trim().to_string()
}

fn kinds_listed(index: &Index) -> Vec<SectionKind> {
    let column = index.middle().unwrap();
    column.sections.iter().map(|section| section.kind).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn inside_a_file_the_list_has_symbols_imports_and_importers_each_numbered_from_1() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net", "src/net/http.rs").await;
    session.keys("l").await;
    wait_until(&mut session, "the symbols of http.rs", |session| {
        place(session).is_some_and(|(focus, _)| focus == "src/net/http.rs")
            && index(session)
                .middle()
                .is_some_and(|column| column.sections.iter().any(|s| !s.items.is_empty()))
    })
    .await;
    let index = index(&session);
    let roles: Vec<Role> = index.columns.iter().map(|column| column.role).collect();
    assert_eq!(roles, [Role::Crumbs, Role::Middle]);
    // the crumbs: the repository down to the focus, the focus marked
    let crumbs = index.column(Role::Crumbs).unwrap();
    assert_eq!(crumbs.items().count(), 4);
    assert!(crumbs.marked_item().is_some());
    // the list: the file's Bibliography, in this order, with its headings
    assert_eq!(
        kinds_listed(index),
        [
            SectionKind::Symbols,
            SectionKind::Imports,
            SectionKind::ImportedBy,
            SectionKind::Dependencies,
            SectionKind::ChangesWith,
        ]
    );
    let text = index.sheet.to_text();
    for heading in ["Imports", "Imported by", "Dependencies", "Changes with"] {
        assert!(text.contains(heading), "{heading}:\n{text}");
    }
    // each section with items is numbered from 1 (a heading's section has its own count)
    let middle = index.middle().unwrap();
    for (at, section) in middle.sections.iter().enumerate() {
        if !section.items.is_empty() {
            let row = item_row(index, at, 0);
            assert!(row.ends_with(" 1"), "{:?}: {row}", section.kind);
        }
    }
    assert_eq!(middle.sections[0].items.len(), 3, "get, send, post");
}

#[tokio::test(flavor = "multi_thread")]
async fn inside_a_function_the_list_has_callers_and_what_it_does() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net/http.rs", "src/net/http.rs > get").await;
    // the file's symbols, numbered from 1
    let row = item_row(index(&session), 0, 0);
    assert!(row.ends_with(" 1"), "{row}");
    session.keys("l").await;
    wait_until(&mut session, "the headings", |session| {
        let text = index(session).sheet.to_text();
        text.contains("Callers") && text.contains("What it does")
    })
    .await;
    assert_eq!(
        kinds_listed(index(&session)),
        [SectionKind::Callers, SectionKind::Named, SectionKind::Does]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sections_of_the_first_function_say_why_they_are_empty() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net/http.rs", "src/net/http.rs > get").await;
    session.keys("l").await;
    session.run_for(Duration::from_millis(800)).await;
    let text = index(&session).sheet.to_text();
    assert!(text.contains("no server"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_key_the_sections_of_a_function_say_no_server_answers_calls() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net/http.rs", "src/net/http.rs > get").await;
    session.keys("j").await;
    session
        .wait_for_place("src/net/http.rs", "src/net/http.rs > post")
        .await;
    session.keys("l").await;
    wait_until(&mut session, "the note of the sections", |session| {
        index(session).sheet.to_text().contains("no server")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn digits_j_k_h_and_l_in_the_columns() {
    let (_dir, root) = repo();
    // the symbols of http.rs in the middle column: digits jump within the section
    let mut session = open_index(&root, "src/net/http.rs", "src/net/http.rs > get").await;
    let focus = place(&session).unwrap().0;
    session.keys("j").await;
    session.run_for(Duration::from_millis(60)).await;
    session.keys("j").await;
    session.run_for(Duration::from_millis(60)).await;
    let third = place(&session).unwrap().1;
    assert_ne!(third, "src/net/http.rs > get");
    session.keys("k").await;
    session.run_for(Duration::from_millis(60)).await;
    let second = place(&session).unwrap().1;
    assert_ne!(second, third);
    // one digit: three items, so `3` goes there at once, `1` back to the first
    session.keys("3").await;
    session.wait_for_place(&focus, &third).await;
    session.keys("1").await;
    session
        .wait_for_place(&focus, "src/net/http.rs > get")
        .await;
    assert_eq!(screen(&session).digits(), "");
    // `h` goes up a level: the file is the cursor in its folder
    session.keys("h").await;
    session.wait_for_place("src/net", "src/net/http.rs").await;
    // `l` makes the hovered item the focus: the list has what is below it
    session.keys("l").await;
    wait_until(&mut session, "inside http.rs", |session| {
        place(session).is_some_and(|(focus, _)| focus == "src/net/http.rs")
    })
    .await;
    assert!(
        index(&session)
            .middle()
            .unwrap()
            .sections
            .iter()
            .any(|section| section.kind == SectionKind::Symbols && section.items.len() == 3),
        "{}",
        index(&session).sheet.to_text()
    );
    // `Enter` on a symbol still opens the editor
    session.keys("<ret>").await;
    assert!(codex(&session).is_none());
}

const ONE: &str = "use crate::b::two;\n\npub fn one() {}\n";
const TWO: &str = "pub fn two() {}\n";

/// `src/a/one.rs` imports `src/b/two.rs`; the server resolves the import.
pub(super) async fn imports_fixture() -> Fixture {
    let script = |root: &Path| {
        Script::new()
            .capabilities(json!({"definitionProvider": true}))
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

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_an_import_goes_to_that_node_and_ga_comes_back() {
    let mut fixture = imports_fixture().await;
    let root = fixture.root.clone();
    fixture
        .keys(&format!(":codex {}/src/a/one.rs<ret>", root.display()))
        .await;
    // the file's own sections: its symbol, and the import once the server answered
    until(&mut fixture, "the import listed", |app| {
        middle_has(app, SectionKind::Imports, 1) && middle_has(app, SectionKind::Symbols, 1)
    })
    .await;
    let before = place_of(&fixture.harness.app).unwrap();
    assert_eq!(before.0, "src/a/one.rs");
    // `j` crosses into the next section: the import
    fixture.keys("j").await;
    until(&mut fixture, "the cursor on the import", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor == "src/b/two.rs")
    })
    .await;
    // a digit within that section: `1` is the same item
    fixture.keys("1").await;
    assert_eq!(place_of(&fixture.harness.app).unwrap().1, "src/b/two.rs");
    // Enter goes there: it is the cursor, its folder the focus
    fixture.keys("<ret>").await;
    until(&mut fixture, "at two.rs among its siblings", |app| {
        place_of(app) == Some(("src/b".to_string(), "src/b/two.rs".to_string()))
    })
    .await;
    assert!(codex_of(&fixture.harness.app).is_some());
    // two.rs is imported by one.rs: the same on the way back, through `Imported by`
    fixture.keys("l").await;
    until(&mut fixture, "inside two.rs", |app| {
        middle_has(app, SectionKind::ImportedBy, 1)
    })
    .await;
    let inside = place_of(&fixture.harness.app).unwrap();
    assert_eq!(inside.0, "src/b/two.rs");
    // `ga` swaps with the place before
    fixture.keys("ga").await;
    assert_eq!(
        place_of(&fixture.harness.app),
        Some(("src/b".to_string(), "src/b/two.rs".to_string()))
    );
    fixture.keys("ga").await;
    assert_eq!(place_of(&fixture.harness.app), Some(inside));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_an_importer_goes_to_it() {
    let mut fixture = imports_fixture().await;
    let root = fixture.root.clone();
    fixture
        .keys(&format!(":codex {}/src/b/two.rs<ret>", root.display()))
        .await;
    until(&mut fixture, "the importer listed", |app| {
        middle_has(app, SectionKind::ImportedBy, 1)
    })
    .await;
    fixture.keys("j").await;
    until(&mut fixture, "the cursor on the importer", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor == "src/a/one.rs")
    })
    .await;
    fixture.keys("<ret>").await;
    until(&mut fixture, "at one.rs among its siblings", |app| {
        place_of(app) == Some(("src/a".to_string(), "src/a/one.rs".to_string()))
    })
    .await;
    fixture.keys("ga").await;
    assert_eq!(
        place_of(&fixture.harness.app).map(|(focus, _)| focus),
        Some("src/b/two.rs".to_string())
    );
    fixture.finish().await;
}

const LIB: &str =
    "pub fn first() {\n    util::target();\n}\n\npub fn second() {\n    util::target();\n}\n";
const UTIL: &str = "pub fn target() {}\n";

/// `first` and `second` (src/lib.rs) call `target` (src/util.rs); the server answers the call
/// hierarchy both ways, the incoming calls after `incoming_ms`.
async fn calls_fixture(incoming_ms: u64) -> Fixture {
    let script = move |root: &Path| {
        let target = || Fixture::item(root, "src/util.rs", "target", 0, 7, 13);
        let mut script = Script::new()
            .capabilities(json!({"callHierarchyProvider": true}))
            .call_item("src/util.rs", 0, target())
            .delay("callHierarchy/incomingCalls", incoming_ms);
        let mut callers = Vec::new();
        for (line, name) in [(0, "first"), (4, "second")] {
            let item = Fixture::item(root, "src/lib.rs", name, line, 7, 7 + name.len() as u32);
            script = script
                .call_item("src/lib.rs", line, item.clone())
                .outgoing_calls_in(
                    name,
                    "src/lib.rs",
                    json!([{"to": target(), "fromRanges": [range(line + 1, 4, 10)]}]),
                );
            callers.push(json!({"from": item, "fromRanges": [range(line + 1, 4, 10)]}));
        }
        script.incoming_calls_in("target", "src/util.rs", json!(callers))
    };
    Fixture::start(
        &[("src/lib.rs", LIB), ("src/util.rs", UTIL)],
        Some(&script),
        "src/lib.rs",
        Position::new(1, 4),
    )
    .await
}

fn incoming(fixture: &Fixture) -> usize {
    fixture.log().count("callHierarchy/incomingCalls")
}

/// The callers of a function, closed in one row.
fn callers_told(app: &Application) -> bool {
    sheet_of(app).contains("▸ Called at 2 places  by ")
}

fn callers_listed(app: &Application) -> bool {
    middle_has(app, SectionKind::Callers, 2)
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_caller_and_on_a_callee_goes_to_that_function() {
    let mut fixture = calls_fixture(0).await;
    let root = fixture.root.clone();
    // with the focus on the function, its callers and callees are the list
    fixture
        .keys(&format!(":codex {}/src/util.rs<ret>", root.display()))
        .await;
    until(&mut fixture, "on target", |app| {
        place_of(app).is_some_and(|(focus, cursor)| {
            focus == "src/util.rs" && cursor == "src/util.rs > target"
        })
    })
    .await;
    fixture.keys("l").await;
    until(&mut fixture, "that target is called", callers_told).await;
    fixture.keys("l").await;
    until(&mut fixture, "the callers of target", callers_listed).await;
    assert_eq!(
        place_of(&fixture.harness.app).unwrap().0,
        "src/util.rs > target"
    );
    // `j` from the first caller... the cursor starts on the first item of the first section
    let cursor = place_of(&fixture.harness.app).unwrap().1;
    assert!(
        cursor == "src/lib.rs > first" || cursor == "src/lib.rs > second",
        "{cursor}"
    );
    fixture.keys("<ret>").await;
    until(&mut fixture, "at the caller among its siblings", |app| {
        place_of(app).is_some_and(|(focus, _)| focus == "src/lib.rs")
    })
    .await;
    let (focus, caller) = place_of(&fixture.harness.app).unwrap();
    assert_eq!(focus, "src/lib.rs");
    assert!(caller.starts_with("src/lib.rs > "), "{caller}");
    // `ga`: back to target's callers
    fixture.keys("ga").await;
    assert_eq!(
        place_of(&fixture.harness.app),
        Some(("src/util.rs > target".to_string(), caller.clone()))
    );
    // the callees of a caller: into it, and `d` on the call
    fixture.keys("<ret>").await;
    until(&mut fixture, "at the caller again", |app| {
        place_of(app) == Some(("src/lib.rs".to_string(), caller.clone()))
    })
    .await;
    fixture.keys("l").await;
    until(&mut fixture, "what the caller does", |app| {
        sheet_of(app).contains("util::target()")
    })
    .await;
    // (no server says where the call leads: its name does, and one function has it)
    until(&mut fixture, "that the call opens", |app| {
        sheet_of(app).contains("▹ util::target()")
    })
    .await;
    fixture.keys("d").await;
    until(&mut fixture, "at target", |app| {
        place_of(app).is_some_and(|(focus, _)| focus == "src/util.rs > target")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn callers_are_asked_once_the_function_is_shown_and_not_again() {
    let mut fixture = calls_fixture(0).await;
    let root = fixture.root.clone();
    fixture
        .keys(&format!(":codex {}/src<ret>", root.display()))
        .await;
    until(&mut fixture, "the Index on src", |app| {
        place_of(app).is_some_and(|(focus, cursor)| focus == "src" && cursor != "src")
    })
    .await;
    // at the folder level no function is shown: nothing asked, however long it waits
    fixture.harness.pump_for(Duration::from_millis(800)).await;
    assert_eq!(incoming(&fixture), 0, "{:#?}", fixture.requests());
    if place_of(&fixture.harness.app).is_some_and(|(_, cursor)| cursor != "src/util.rs") {
        fixture.keys("j").await;
    }
    assert_eq!(place_of(&fixture.harness.app).unwrap().1, "src/util.rs");
    fixture.harness.pump_for(Duration::from_millis(500)).await;
    assert_eq!(incoming(&fixture), 0, "{:#?}", fixture.requests());
    // into util.rs, then into `target`: its callers are asked and listed
    fixture.keys("l").await;
    until(&mut fixture, "on target", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor == "src/util.rs > target")
    })
    .await;
    fixture.keys("l").await;
    until(&mut fixture, "the callers of target", callers_told).await;
    let asked = incoming(&fixture);
    assert!(asked >= 1, "{:#?}", fixture.requests());
    let text = sheet_of(&fixture.harness.app);
    assert!(text.contains("first"), "{text}");
    // away and back: the answer is kept
    fixture.keys("hhkjll").await;
    until(&mut fixture, "inside target again", |app| {
        place_of(app).is_some_and(|(focus, _)| focus == "src/util.rs > target")
    })
    .await;
    fixture.harness.pump_for(Duration::from_millis(600)).await;
    assert!(callers_told(&fixture.harness.app));
    assert_eq!(incoming(&fixture), asked, "{:#?}", fixture.requests());
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_callers_section_says_loading_until_the_server_answers() {
    let mut fixture = calls_fixture(2500).await;
    let root = fixture.root.clone();
    // (`keys` would wait for the answer: the keys are sent and the editor pumped by `until`)
    fixture
        .harness
        .send(&format!(":codex {}/src/util.rs<ret>", root.display()))
        .unwrap();
    until(&mut fixture, "on target", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor == "src/util.rs > target")
    })
    .await;
    fixture.harness.send("l").unwrap();
    until(&mut fixture, "the section says loading...", |app| {
        sheet_of(app).contains("loading...")
    })
    .await;
    assert!(!callers_listed(&fixture.harness.app));
    until(&mut fixture, "the callers told", callers_told).await;
    let text = sheet_of(&fixture.harness.app);
    assert!(
        text.contains("first") && !text.contains("loading..."),
        "{text}"
    );
    fixture.finish().await;
}

/// The Atlas has an older name: the name must not come back where users see it
/// (the screen, the `?` help of the Index and of the Atlas, the status text).
#[tokio::test(flavor = "multi_thread")]
async fn the_old_name_of_the_atlas_is_nowhere_on_screen() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src", "src/net").await;
    let old = concat!("constel", "lation");
    let check = |session: &Session, what: &str| {
        let rows = screen_rows(&session.app).join("\n").to_lowercase();
        let status = screen(session).status(&session.app.editor).to_lowercase();
        for text in [&rows, &status] {
            assert!(!text.contains(old), "{what}: {text}");
        }
    };
    check(&session, "the Index");
    session.keys("?").await;
    let help = screen_rows(&session.app).join("\n").to_lowercase();
    assert!(!help.contains(old), "the Index's help: {help}");
    session.keys("<esc>e").await;
    session.run_for(Duration::from_millis(100)).await;
    assert!(screen(&session).expanded());
    assert!(screen(&session)
        .status(&session.app.editor)
        .contains("atlas"));
    session.keys("?").await;
    let help = screen_rows(&session.app).join("\n").to_lowercase();
    assert!(!help.contains(old), "the Atlas's help: {help}");
    assert!(help.contains("atlas"), "{help}");
}
