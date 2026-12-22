//! Codex (this fork), the Index's three columns and its minimap: what each column lists, `Enter`
//! on a relation, the minimap's room, its two modes, its relation lines and style, and the
//! callers asked on demand (against the scripted fake server of `codex_facts.rs`).
//!
//! The terminal of the tests is 120 columns wide (room for the minimap); narrower and shorter
//! ones are made with `resize`. Every wait has a deadline.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::json;
use termina::event::Event;
use vortex_codex_layout::index::{Index, Paint, Role};
use vortex_codex_layout::minimap::{Minimap, Mode, Tone};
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

/// Resizes the terminal and lets a frame be drawn.
async fn resize(session: &mut Session, cols: u16, rows: u16) {
    session.app.resize_screen(cols, rows);
    let event = Event::WindowResized(termina::WindowSize {
        cols,
        rows,
        pixel_width: None,
        pixel_height: None,
    });
    session.tx.send(Ok(event)).unwrap();
    assert!(session.app.event_loop_until_idle(&mut session.input).await);
    session.run_for(Duration::from_millis(150)).await;
}

fn screen(session: &Session) -> &Codex {
    codex(session).expect("Codex is open")
}

fn index(session: &Session) -> &Index {
    screen(session).index().expect("the Index is drawn")
}

fn minimap(session: &Session) -> &Minimap {
    screen(session).minimap().expect("the minimap is drawn")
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

/// The right edge of the columns (where the last one ends).
fn columns_end(index: &Index) -> usize {
    index
        .columns
        .iter()
        .map(|column| column.x + column.width)
        .max()
        .unwrap_or(0)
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

#[tokio::test(flavor = "multi_thread")]
async fn on_a_file_the_right_column_has_symbols_imports_and_importers_each_numbered_from_1() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net", "src/net/http.rs").await;
    wait_until(&mut session, "the symbols of http.rs", |session| {
        index(session)
            .column(Role::Right)
            .is_some_and(|column| column.sections.iter().any(|s| !s.items.is_empty()))
    })
    .await;
    let index = index(&session);
    let roles: Vec<Role> = index.columns.iter().map(|column| column.role).collect();
    assert_eq!(roles, [Role::Crumbs, Role::Middle, Role::Right]);
    // the crumbs: the repository down to the focus, the focus marked
    let crumbs = index.column(Role::Crumbs).unwrap();
    assert_eq!(crumbs.items().count(), 3);
    assert!(crumbs.marked_item().is_some());
    // the right column: the file's Bibliography, in this order, with its headings
    let right = index.column(Role::Right).unwrap();
    let kinds: Vec<SectionKind> = right.sections.iter().map(|section| section.kind).collect();
    assert_eq!(
        kinds,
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
    for column in [index.middle().unwrap(), right] {
        for (at, section) in column.sections.iter().enumerate() {
            if !section.items.is_empty() {
                assert_eq!(column.number(at, 0).trim(), "1", "{:?}", section.kind);
            }
        }
    }
    assert_eq!(right.sections[0].items.len(), 3, "get, send, post");
}

#[tokio::test(flavor = "multi_thread")]
async fn on_a_function_the_right_column_has_callers_and_callees() {
    let (_dir, root) = repo();
    // the function is the cursor: `V`-like opening on the file, then into it
    let mut session = open_index(&root, "src/net/http.rs", "src/net/http.rs > get").await;
    wait_until(&mut session, "callers and callees headings", |session| {
        let text = index(session).sheet.to_text();
        text.contains("Callers") && text.contains("Callees")
    })
    .await;
    let right = index(&session).column(Role::Right).unwrap();
    let kinds: Vec<SectionKind> = right.sections.iter().map(|section| section.kind).collect();
    assert_eq!(kinds, [SectionKind::Callers, SectionKind::Callees]);
    // the middle column lists the file's symbols, numbered from 1
    let middle = index(&session).middle().unwrap();
    assert_eq!(middle.number(0, 0).trim(), "1");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sections_of_the_first_function_say_why_they_are_empty_without_a_key() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net/http.rs", "src/net/http.rs > get").await;
    session.run_for(Duration::from_millis(800)).await;
    let text = index(&session).sheet.to_text();
    assert!(text.contains("no server for calls"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_key_the_sections_of_a_function_say_no_server_answers_calls() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net/http.rs", "src/net/http.rs > get").await;
    session.keys("j").await;
    session
        .wait_for_place("src/net/http.rs", "src/net/http.rs > post")
        .await;
    wait_until(&mut session, "the note of the sections", |session| {
        index(session)
            .sheet
            .to_text()
            .contains("no server for calls")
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
    // `l` makes the hovered item the focus: the right column became the middle one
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

fn callers_listed(app: &Application) -> bool {
    middle_has(app, SectionKind::Callers, 2)
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_caller_and_on_a_callee_goes_to_that_function() {
    let mut fixture = calls_fixture(0).await;
    let root = fixture.root.clone();
    // the focus is the function: its callers and callees are the middle column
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
    // the callees of a caller: into it, down to its callee, Enter
    fixture.keys("<ret>").await;
    until(&mut fixture, "at the caller again", |app| {
        place_of(app) == Some(("src/lib.rs".to_string(), caller.clone()))
    })
    .await;
    fixture.keys("l").await;
    until(&mut fixture, "the callee listed", |app| {
        middle_has(app, SectionKind::Callees, 1)
    })
    .await;
    fixture.keys("j").await;
    until(&mut fixture, "the cursor on the callee", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor == "src/util.rs > target")
    })
    .await;
    fixture.keys("<ret>").await;
    until(&mut fixture, "at target among its siblings", |app| {
        place_of(app)
            == Some((
                "src/util.rs".to_string(),
                "src/util.rs > target".to_string(),
            ))
    })
    .await;
    fixture.finish().await;
}

/// Whether the right column has a section of `kind` with `count` items.
pub(super) fn right_has(app: &Application, kind: SectionKind, count: usize) -> bool {
    codex_of(app)
        .and_then(Codex::index)
        .and_then(|index| index.column(Role::Right))
        .is_some_and(|column| {
            column
                .sections
                .iter()
                .any(|section| section.kind == kind && section.items.len() == count)
        })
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
    // into util.rs: `target` is shown, its callers are asked and listed
    fixture.keys("l").await;
    until(&mut fixture, "the callers of target", |app| {
        right_has(app, SectionKind::Callers, 2)
    })
    .await;
    let asked = incoming(&fixture);
    assert!(asked >= 1, "{:#?}", fixture.requests());
    let text = sheet_of(&fixture.harness.app);
    assert!(text.contains("Callers") && text.contains("first"), "{text}");
    // away and back: the answer is kept
    fixture.keys("hkjl").await;
    until(&mut fixture, "inside util.rs again", |app| {
        place_of(app).is_some_and(|(focus, _)| focus == "src/util.rs")
    })
    .await;
    fixture.harness.pump_for(Duration::from_millis(600)).await;
    assert!(right_has(&fixture.harness.app, SectionKind::Callers, 2));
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
    until(&mut fixture, "the section says loading...", |app| {
        sheet_of(app).contains("loading...")
    })
    .await;
    assert!(!right_has(&fixture.harness.app, SectionKind::Callers, 2));
    until(&mut fixture, "the caller listed", |app| {
        right_has(app, SectionKind::Callers, 2)
    })
    .await;
    let text = sheet_of(&fixture.harness.app);
    assert!(
        text.contains("first") && !text.contains("loading..."),
        "{text}"
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_minimap_needs_room_and_the_columns_take_it_back_without() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src", "src/net").await;
    // the test terminal is wide: the minimap is beside the columns
    let room = index(&session).minimap.expect("a room for the minimap");
    assert!(room.w >= 40, "{room:?}");
    assert!(screen(&session).minimap().is_some());
    let wide_end = columns_end(index(&session));
    let wide = session.app.screen().area.width;
    // a narrow terminal: no minimap, the columns take the width
    resize(&mut session, 100, 40).await;
    assert!(index(&session).minimap.is_none());
    assert!(screen(&session).minimap().is_none());
    assert!(screen(&session).minimap_on(), "it is on, only without room");
    assert!(columns_end(index(&session)) >= wide_end);
    // wide again: it is back
    resize(&mut session, wide, 40).await;
    assert!(index(&session).minimap.is_some_and(|room| room.w >= 40));
    assert!(screen(&session).minimap().is_some());
    // a very wide one
    resize(&mut session, 200, 50).await;
    assert!(index(&session).minimap.is_some_and(|room| room.w >= 40));
    assert!(screen(&session).minimap().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn m_toggles_the_minimap_and_the_columns_widen() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src", "src/net").await;
    assert!(screen(&session).minimap_on());
    let with = columns_end(index(&session));
    session.keys("m").await;
    session.run_for(Duration::from_millis(150)).await;
    assert!(!screen(&session).minimap_on());
    assert!(screen(&session).minimap().is_none());
    assert!(index(&session).minimap.is_none());
    assert!(columns_end(index(&session)) > with);
    assert_eq!(
        place(&session),
        Some(("src".to_string(), "src/net".to_string()))
    );
    session.keys("m").await;
    session.run_for(Duration::from_millis(150)).await;
    assert!(screen(&session).minimap_on());
    assert!(screen(&session).minimap().is_some());
    assert!(index(&session).minimap.is_some());
    assert_eq!(columns_end(index(&session)), with);
}

/// A relations graph sits in the middle across and at the top, its first row right under the
/// caption.
fn assert_at_the_top_and_centered(map: &Minimap) {
    let hovered = map.hovered.expect("a hovered card");
    let dx = i64::from(hovered.x) + i64::from(hovered.w) / 2 - map.width as i64 / 2;
    let first = (1..map.height)
        .find(|&y| (0..map.width).any(|x| map.get(x, y).ch != ' '))
        .expect("a graph");
    assert!(
        dx.abs() <= 4 && first == 1,
        "{dx}, first row {first}\n{}",
        map.to_text()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_minimap_follows_the_cursor_and_keeps_it_centered() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src/net", "src/net/http.rs").await;
    let first = minimap(&session).clone();
    assert_at_the_top_and_centered(&first);
    session.keys("j").await;
    session.wait_for_place("src/net", "src/net/tcp.rs").await;
    wait_until(&mut session, "the minimap of tcp.rs", |session| {
        screen(session)
            .minimap()
            .is_some_and(|map| map.to_text() != first.to_text())
    })
    .await;
    let second = minimap(&session);
    assert_at_the_top_and_centered(second);
    assert!(second.to_text().contains("tcp.rs"), "{}", second.to_text());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_structure_zoom_differs_at_the_root_and_in_a_folder() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "src/main.rs", 1);
    session
        .keys(&format!(":codex {}<ret>", root.display()))
        .await;
    session.wait_for_place("", "src").await;
    session.run_for(Duration::from_millis(150)).await;
    let at_root = minimap(&session).clone();
    assert_eq!(at_root.mode, Mode::Structure);
    session.keys("l").await;
    session.wait_for_place("src", "src/net").await;
    wait_until(&mut session, "the minimap of src", |session| {
        screen(session)
            .minimap()
            .is_some_and(|map| map.to_text() != at_root.to_text())
    })
    .await;
    let in_src = minimap(&session);
    assert_eq!(in_src.mode, Mode::Structure);
    assert_ne!(in_src.to_text(), at_root.to_text());
}

/// The places after each key, each given time to settle.
async fn walk(session: &mut Session, keys: &[&str]) -> Vec<Option<(String, String)>> {
    let mut seen = Vec::new();
    for key in keys {
        session.keys(key).await;
        session.run_for(Duration::from_millis(200)).await;
        seen.push(place(session));
    }
    seen
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_do_the_same_with_the_minimap_on_and_off() {
    let (_dir, root) = repo();
    let keys = [
        "j", "k", "j", "l", "j", "j", "k", "h", "h", "k", "l", "l", "h",
    ];
    let mut on = open_index(&root, "src/net", "src/net/http.rs").await;
    assert!(screen(&on).minimap().is_some());
    let with = walk(&mut on, &keys).await;
    assert!(screen(&on).minimap().is_some(), "still on");
    let mut off = open_index(&root, "src/net", "src/net/http.rs").await;
    off.keys("m").await;
    off.run_for(Duration::from_millis(150)).await;
    assert!(screen(&off).minimap().is_none());
    let without = walk(&mut off, &keys).await;
    assert_eq!(with, without);
    // it walked: more than one place
    let distinct: std::collections::HashSet<_> = with.iter().collect();
    assert!(distinct.len() >= 5, "{with:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn e_toggles_the_atlas_with_the_minimap_on_and_back() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src", "src/net").await;
    assert!(screen(&session).minimap().is_some());
    session.keys("e").await;
    session.run_for(Duration::from_millis(100)).await;
    assert!(screen(&session).expanded());
    session.keys("e").await;
    session.run_for(Duration::from_millis(150)).await;
    assert!(!screen(&session).expanded());
    assert!(screen(&session).minimap().is_some());
    assert!(screen(&session).minimap_on());
    assert_eq!(
        place(&session),
        Some(("src".to_string(), "src/net".to_string()))
    );
}

/// The Atlas has an older name: the name must not come back where users see it
/// (the `?` help of the Index and of the Atlas, the status text, the minimap's caption).
#[tokio::test(flavor = "multi_thread")]
async fn the_old_name_of_the_atlas_is_nowhere_on_screen() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src", "src/net").await;
    let old = concat!("constel", "lation");
    let seen = |session: &Session| {
        let rows = screen_rows(&session.app).join("\n").to_lowercase();
        let caption = minimap(session).to_text().to_lowercase();
        (
            rows,
            caption,
            screen(session).status(&session.app.editor).to_lowercase(),
        )
    };
    let check = |session: &Session, what: &str| {
        let (rows, caption, status) = seen(session);
        for text in [&rows, &caption, &status] {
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

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_drawn_as_structure_a_file_or_a_function_as_relations() {
    let (_dir, root) = repo();
    let mut session = open_index(&root, "src", "src/net").await;
    let map = minimap(&session);
    assert_eq!(map.mode, Mode::Structure);
    assert!(map.to_text().contains("structure"), "{}", map.to_text());
    // `j` to a file: the next draw is the relations of the file
    session.keys("j").await;
    wait_until(&mut session, "the relations of a file", |session| {
        screen(session)
            .minimap()
            .is_some_and(|map| map.mode == Mode::Relations)
    })
    .await;
    let (_, cursor) = place(&session).unwrap();
    let name = cursor.rsplit('/').next().unwrap().to_string();
    let text = minimap(&session).to_text();
    assert!(text.contains(&format!("relations of {name}")), "{text}");
    assert!(!text.contains("structure"), "{text}");
    // into the file, onto a function
    session.keys("l").await;
    wait_until(&mut session, "on a function", |session| {
        place(session).is_some_and(|(_, cursor)| cursor.contains(" > "))
    })
    .await;
    wait_until(&mut session, "the relations of a function", |session| {
        screen(session).minimap().is_some_and(|map| {
            map.to_text().contains("relations of ") && map.to_text().contains("()")
        })
    })
    .await;
    assert_eq!(minimap(&session).mode, Mode::Relations);
    // and back to a folder: structure again
    session.keys("hh").await;
    wait_until(&mut session, "structure again", |session| {
        screen(session)
            .minimap()
            .is_some_and(|map| map.mode == Mode::Structure)
    })
    .await;
    assert!(minimap(&session).to_text().contains("structure"));
}

/// Twelve files under `src/imp` import `src/core/target.rs`, which has one function that twelve
/// functions of `src/call/lib.rs` call.
async fn crowd_fixture() -> Fixture {
    let names: Vec<String> = (1..=12).map(|n| format!("a{n:02}")).collect();
    let script = {
        let names = names.clone();
        move |root: &Path| {
            let target = || Fixture::item(root, "src/core/target.rs", "target", 0, 7, 13);
            let mut script = Script::new()
                .capabilities(json!({"definitionProvider": true, "callHierarchyProvider": true}))
                .call_item("src/core/target.rs", 0, target());
            for name in &names {
                script = script.definition(
                    json!({"uri_suffix": format!("src/imp/{name}.rs"), "line": 0}),
                    Fixture::location(root, "src/core/target.rs", 0, 7, 13),
                );
            }
            let mut callers = Vec::new();
            for (at, name) in names.iter().enumerate() {
                let line = at as u32 * 3;
                let item = Fixture::item(root, "src/call/lib.rs", &format!("f{name}"), line, 7, 10);
                script = script.call_item("src/call/lib.rs", line, item.clone());
                callers.push(json!({"from": item, "fromRanges": [range(line + 1, 4, 10)]}));
            }
            script.incoming_calls_in("target", "src/core/target.rs", json!(callers))
        }
    };
    let mut files: Vec<(String, String)> = names
        .iter()
        .map(|name| {
            (
                format!("src/imp/{name}.rs"),
                "use crate::core::target;\n\npub fn local() {}\n".to_string(),
            )
        })
        .collect();
    files.push((
        "src/core/target.rs".to_string(),
        "pub fn target() {}\n".to_string(),
    ));
    files.push((
        "src/call/lib.rs".to_string(),
        names
            .iter()
            .map(|name| format!("pub fn f{name}() {{\n    target();\n}}\n"))
            .collect(),
    ));
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    Fixture::start(
        &files,
        Some(&script),
        "src/core/target.rs",
        Position::new(0, 0),
    )
    .await
}

pub(super) fn minimap_of(app: &Application) -> Option<&Minimap> {
    codex_of(app).and_then(Codex::minimap)
}

#[tokio::test(flavor = "multi_thread")]
async fn relations_are_trimmed_and_a_crowded_side_says_how_many_more() {
    let mut fixture = crowd_fixture().await;
    let root = fixture.root.clone();
    // a low terminal: not all twelve importers fit
    fixture.harness.app.resize_screen(120, 16);
    fixture
        .keys(&format!(":codex {}/src/core<ret>", root.display()))
        .await;
    until(&mut fixture, "the importers counted", |app| {
        minimap_of(app)
            .is_some_and(|map| map.mode == Mode::Relations && map.to_text().contains(" importers"))
    })
    .await;
    let map = minimap_of(&fixture.harness.app).unwrap();
    let text = map.to_text();
    assert!(text.contains("relations of target.rs"), "{text}");
    let more = text
        .lines()
        .find(|line| line.contains("+") && line.contains("importers"))
        .unwrap_or_else(|| panic!("no `+N importers`:\n{text}"));
    let shown = map.sides[0].0.len();
    let extra = map.sides[0].1;
    assert!(
        shown < 12 && shown + extra == 12,
        "{shown} + {extra}\n{text}"
    );
    assert!(more.contains(&format!("+{extra} importers")), "{more}");
    // names carry their place, trimmed to the folder they share
    assert!(text.contains(".../"), "{text}");
    assert!(!text.contains("src/imp/a"), "{text}");
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crowd_of_callers_says_how_many_more() {
    let mut fixture = crowd_fixture().await;
    let root = fixture.root.clone();
    fixture.harness.app.resize_screen(120, 16);
    fixture
        .keys(&format!(
            ":codex {}/src/core/target.rs<ret>",
            root.display()
        ))
        .await;
    until(&mut fixture, "the callers counted", |app| {
        minimap_of(app)
            .is_some_and(|map| map.mode == Mode::Relations && map.to_text().contains(" callers"))
    })
    .await;
    let text = minimap_of(&fixture.harness.app).unwrap().to_text();
    assert!(text.contains("relations of target()"), "{text}");
    let map = minimap_of(&fixture.harness.app).unwrap();
    assert!(map.sides[0].1 > 0, "{text}");
    assert!(
        text.contains(&format!("+{} callers", map.sides[0].1)),
        "{text}"
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn relation_lines_have_their_own_style() {
    let mut fixture = imports_fixture().await;
    let root = fixture.root.clone();
    fixture
        .keys(&format!(":codex {}/src/a<ret>", root.display()))
        .await;
    until(&mut fixture, "the import drawn as a relation", |app| {
        minimap_of(app).is_some_and(|map| {
            map.mode == Mode::Relations && map.cells.iter().any(|cell| cell.tone == Tone::Relation)
        })
    })
    .await;
    let app = &fixture.harness.app;
    let codex = codex_of(app).unwrap();
    let relation = codex.minimap_cell_style(&app.editor.theme, Tone::Relation, 0);
    for paint in [
        Paint::Blank,
        Paint::Border,
        Paint::Number,
        Paint::Folder,
        Paint::Name,
        Paint::Mark,
        Paint::Text,
        Paint::Marker,
        Paint::Heading,
        Paint::Separator,
    ] {
        let style = codex.index_cell_style(&app.editor.theme, paint);
        assert_ne!(relation.fg, style.fg, "{paint:?}: {relation:?} / {style:?}");
    }
    fixture.finish().await;
}

#[allow(dead_code)]
fn unused(_: PathBuf) {}
