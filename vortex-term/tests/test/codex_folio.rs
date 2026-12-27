//! Codex: the Folio through the real editor, against the scripted fake server
//! (`tests/fake_lsp/main.rs`): how it opens beside the Index and the marks it leaves there, sending
//! (an item, both ends of a relation, a symbol's stories), the relations it draws (only among its
//! items), the layout and the drawing, its keys, and closing and showing it again.
//!
//! The Folio's state is read from the Codex session (`session.folio`), its drawing from the
//! page its screen made (`FolioScreen::page`), the Index's marks from the sheet it drew. Every
//! wait has a deadline (`until`), never a fixed sleep alone; a short pump after a key is fine.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use serde_json::json;
use vortex_codex::model::{RelatedState, Relation, Update};
use vortex_codex_layout::folio::{self as layout, Ink, ItemKind, RelationKind, Slot};
use vortex_codex_layout::index::Paint;
use vortex_codex_layout::layout as layout_rect;
use vortex_codex_layout::sections::SectionKind;
use vortex_core::Position;
use vortex_term::application::Application;
use vortex_term::codex::folio::{FolioScreen, FolioState};
use vortex_term::codex::{session, Codex};
use vortex_view::graphics::Rect;
use vortex_view::screen::ScreenKind;

use super::codex_bibliography::{
    cursor_is, cursor_to, editor_place, into, open_codex, symbol, traits_fixture, FUNCTION,
};
use super::codex_facts::{describe, range, Fixture};
use super::codex_list::{middle_has, until};
use super::codex_streaming::place_of;
use super::fake_lsp::{Log, Script};
use super::git_log::screen_rows;
use super::helpers::kinds;

fn folio_screen(app: &Application) -> Option<&FolioScreen> {
    app.editor
        .screens
        .iter()
        .find(|screen| screen.kind == kinds::FOLIO)?
        .state::<FolioScreen>()
}

fn folio_paths(app: &Application) -> Vec<String> {
    session::with(&app.editor, |session| {
        let state = session.folio.as_ref()?;
        Some(state.folio.items.iter().map(|i| i.path.clone()).collect())
    })
    .flatten()
    .unwrap_or_default()
}

fn folio_links(app: &Application) -> Vec<String> {
    session::with(&app.editor, |session| {
        let state = session.folio.as_ref()?;
        Some(
            state
                .folio
                .links
                .iter()
                .map(|l| format!("{} {} {}", l.from, l.kind.label(), l.to))
                .collect(),
        )
    })
    .flatten()
    .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// helpers

/// Reads the Folio of the session.
pub(super) fn with_folio<R>(app: &Application, f: impl FnOnce(&FolioState) -> R) -> Option<R> {
    session::with(&app.editor, |session| session.folio.as_ref().map(f)).flatten()
}

fn folio_set(app: &Application) -> BTreeSet<String> {
    folio_paths(app).into_iter().collect()
}

fn set(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|path| path.to_string()).collect()
}

pub(super) fn has_item(app: &Application, path: &str) -> bool {
    with_folio(app, |state| state.folio.contains(path)).unwrap_or(false)
}

fn folio_cursor(app: &Application) -> Option<String> {
    with_folio(app, |state| state.cursor.clone()).flatten()
}

fn slot_of(app: &Application, path: &str) -> Option<Slot> {
    with_folio(app, |state| {
        state
            .folio
            .items
            .iter()
            .find(|item| item.path == path)
            .and_then(|item| item.slot)
    })
    .flatten()
}

fn kind_of(app: &Application, path: &str) -> Option<ItemKind> {
    with_folio(app, |state| {
        state
            .folio
            .items
            .iter()
            .find(|item| item.path == path)
            .map(|item| item.kind)
    })
    .flatten()
}

pub(super) fn has_link(app: &Application, from: &str, kind: RelationKind, to: &str) -> bool {
    with_folio(app, |state| {
        state
            .folio
            .links
            .iter()
            .any(|link| link.from == from && link.to == to && link.kind == kind)
    })
    .unwrap_or(false)
}

fn link_count(app: &Application) -> usize {
    with_folio(app, |state| state.folio.links.len()).unwrap_or(0)
}

/// Every relation of the Folio is between two of its items, and joins two different ones.
fn assert_links_among_items(app: &Application) {
    let (items, links) = with_folio(app, |state| {
        (
            state
                .folio
                .items
                .iter()
                .map(|item| item.path.clone())
                .collect::<BTreeSet<_>>(),
            state.folio.links.clone(),
        )
    })
    .expect("a Folio");
    for link in &links {
        assert!(
            items.contains(&link.from) && items.contains(&link.to) && link.from != link.to,
            "{link:?} is not among the items {items:?}"
        );
    }
}

/// The Codex screen, whether it has the focus or not.
fn codex_screen(app: &Application) -> Option<&Codex> {
    app.editor
        .screens
        .iter()
        .find(|screen| screen.kind == kinds::CODEX)?
        .state::<Codex>()
}

fn focused(app: &Application) -> Option<ScreenKind> {
    app.editor.focused_screen().map(|screen| screen.kind)
}

/// The window of the screen of `kind`.
fn window_of(app: &Application, kind: ScreenKind) -> Option<Rect> {
    let screen = app
        .editor
        .screens
        .iter()
        .find(|screen| screen.kind == kind)?;
    let view = app
        .editor
        .tree
        .all_screen_views()
        .find(|view| view.screen == screen.id())?;
    (view.area.width > 0 && view.area.height > 0).then_some(view.area)
}

fn apart(a: Rect, b: Rect) -> bool {
    a.x + a.width <= b.x || b.x + b.width <= a.x
}

fn rows_overlap(a: Rect, b: Rect) -> bool {
    a.y < b.y + b.height && b.y < a.y + a.height
}

/// What the Index drew in `Paint::Folio`, row by row (rows without any left out).
fn marked_text(app: &Application) -> Vec<String> {
    let Some(index) = codex_screen(app).and_then(Codex::index) else {
        return Vec::new();
    };
    let sheet = &index.sheet;
    (0..sheet.height)
        .map(|y| {
            (0..sheet.width)
                .map(|x| sheet.get(x, y))
                .filter(|glyph| glyph.paint == Paint::Folio)
                .map(|glyph| glyph.ch)
                .collect::<String>()
        })
        .filter(|text| !text.is_empty())
        .collect()
}

fn screen_says(app: &Application, text: &str) -> bool {
    screen_rows(app).iter().any(|row| row.contains(text))
}

pub(super) fn graph_has(app: &Application, path: &str) -> bool {
    session::with(&app.editor, |session| {
        session
            .map
            .as_ref()
            .map(|map| map.graph.find(path).is_some())
    })
    .flatten()
    .unwrap_or(false)
}

/// The model's edges, as `Kind from -> to`.
fn model_edges(app: &Application) -> Vec<String> {
    session::with(&app.editor, |session| {
        let model = session.model.as_ref()?;
        Some(
            model
                .edges()
                .map(|edge| {
                    format!(
                        "{:?} {} -> {}",
                        edge.kind,
                        describe(model, edge.from),
                        describe(model, edge.to)
                    )
                })
                .collect::<Vec<_>>(),
        )
    })
    .flatten()
    .unwrap_or_default()
}

fn has_edge(app: &Application, text: &str) -> bool {
    model_edges(app).iter().any(|edge| edge == text)
}

/// Whether the server got a request of `method` at `line` of a file ending in `suffix`.
fn requested(aux: &Path, method: &str, suffix: &str, line: u64) -> bool {
    Log::load(&Script::log_path(aux))
        .requests(method)
        .iter()
        .any(|params| {
            params["textDocument"]["uri"]
                .as_str()
                .is_some_and(|uri| uri.ends_with(suffix))
                && params["position"]["line"] == line
        })
}

async fn settle(fixture: &mut Fixture, ms: u64) {
    fixture.harness.pump_for(Duration::from_millis(ms)).await;
}

/// `:folio-add <path>`, once Codex's map has the path.
async fn add_path(fixture: &mut Fixture, path: &str) {
    let wanted = path.to_string();
    until(fixture, &format!("{path} in Codex's map"), move |app| {
        graph_has(app, &wanted)
    })
    .await;
    let typed = path.replace('>', "<gt>");
    fixture.keys(&format!(":folio-add {typed}<ret>")).await;
    let wanted = path.to_string();
    until(fixture, &format!("{path} on the Folio"), move |app| {
        has_item(app, &wanted)
    })
    .await;
}

/// Up to the folder, and through the page of `symbols_of`'s file, which asks its symbols.
async fn up_to_the_folder(fixture: &mut Fixture, symbols_of: &str) {
    fixture.keys("h").await;
    let file = symbols_of.split(" > ").next().unwrap();
    cursor_to(fixture, file).await;
    fixture.keys("l").await;
    let wanted = symbols_of.to_string();
    until(
        fixture,
        &format!("{symbols_of} in Codex's map"),
        move |app| graph_has(app, &wanted),
    )
    .await;
    fixture.keys("h").await;
}

/// What the drawing of the Folio must always be: orthogonal lines, arrows on the directed
/// relations, a card for every item, none over another.
fn assert_drawing_sane(app: &Application) {
    let screen = folio_screen(app).expect("the Folio is open");
    let page = screen.page().expect("the Folio drew a page");
    let text = page.sheet.to_text();
    const ALLOWED: &str = "─│┌┐└┘├┤┬┴┼━┃┏┓┗┛┣┳┫┻╋═║╔╗╚╝╠╦╣╩╬┄┆┈┊";
    for ch in text
        .chars()
        .filter(|c| ('\u{2500}'..='\u{257f}').contains(c))
    {
        assert!(ALLOWED.contains(ch), "{ch:?} is not a line glyph:\n{text}");
    }
    assert!(!text.contains(['╱', '╲', '╳']), "a diagonal:\n{text}");
    // arrows: ASCII, one kind per directed relation drawn
    let mut arrows: BTreeSet<RelationKind> = BTreeSet::new();
    for y in 0..page.sheet.height {
        for x in 0..page.sheet.width {
            let mark = page.sheet.get(x, y);
            if let Ink::Arrow(kind, _) = mark.ink {
                assert!(
                    ['>', '<', '^', 'v'].contains(&mark.ch),
                    "{:?} is not an arrow:\n{text}",
                    mark.ch
                );
                arrows.insert(kind);
            }
        }
    }
    let directed: BTreeSet<RelationKind> = with_folio(app, |state| {
        state
            .folio
            .links
            .iter()
            .map(|link| link.kind)
            .filter(|kind| kind.directed())
            .collect()
    })
    .expect("a Folio");
    for kind in &directed {
        assert!(arrows.contains(kind), "no arrow for {kind:?}:\n{text}");
    }
    // the cards: one for each item, inside the page, none over another
    let items = with_folio(app, |state| state.folio.len()).unwrap_or(0);
    assert_eq!(page.cards.len(), items, "a card for each item:\n{text}");
    let cards: Vec<layout_rect::Rect> = page
        .cards
        .iter()
        .map(|card| card.expect("every item has a card"))
        .collect();
    for (at, card) in cards.iter().enumerate() {
        assert!(
            card.x >= 0
                && card.y >= 0
                && card.right() <= page.sheet.width as i32
                && card.bottom() <= page.sheet.height as i32,
            "card {at} {card:?} is outside the {}x{} page:\n{text}",
            page.sheet.width,
            page.sheet.height
        );
        for (other_at, other) in cards.iter().enumerate().skip(at + 1) {
            assert!(
                !card.intersects(other),
                "cards {at} {card:?} and {other_at} {other:?} overlap:\n{text}"
            );
        }
    }
}

/// Waits until the Folio's page has a card for each of its items.
async fn until_drawn(fixture: &mut Fixture) {
    until(fixture, "a page with a card for each item", |app| {
        let items = with_folio(app, |state| state.folio.len()).unwrap_or(0);
        folio_screen(app)
            .and_then(FolioScreen::page)
            .is_some_and(|page| page.cards.len() == items && page.cards.iter().all(Option::is_some))
    })
    .await;
}

// ---------------------------------------------------------------------------------------------
// the fixtures

pub(super) const START: &str = "pub fn start() {\n    run();\n}\n";
pub(super) const APP: &str = "// the app\n\npub fn run() {\n    first();\n    second();\n}\n";
pub(super) const ONE: &str = "pub fn first() {}\n";
pub(super) const TWO: &str = "pub fn second() {}\n";
pub(super) const LONELY: &str = "pub fn alone() {}\n";

const START_PATH: &str = "src/start.rs > start";
const RUN_PATH: &str = "src/app.rs > run";
const FIRST_PATH: &str = "src/one.rs > first";
const SECOND_PATH: &str = "src/two.rs > second";

/// `start` calls `run` (line 3 of src/app.rs), which calls `first` and `second`; `alone` is in
/// a file of its own.
pub(super) fn calls_script(root: &Path) -> Script {
    let start = Fixture::item(root, "src/start.rs", "start", 0, 7, 12);
    let run = Fixture::item(root, "src/app.rs", "run", 2, 7, 10);
    let first = Fixture::item(root, "src/one.rs", "first", 0, 7, 12);
    let second = Fixture::item(root, "src/two.rs", "second", 0, 7, 13);
    let alone = Fixture::item(root, "src/lonely.rs", "alone", 0, 7, 12);
    Script::new()
        .capabilities(json!({"documentSymbolProvider": true, "callHierarchyProvider": true}))
        .document_symbols_closed(
            "src/start.rs",
            json!([symbol("start", FUNCTION, (0, 2), (0, 7, 12), json!([]))]),
        )
        .document_symbols_closed(
            "src/app.rs",
            json!([symbol("run", FUNCTION, (2, 5), (2, 7, 10), json!([]))]),
        )
        .document_symbols_closed(
            "src/one.rs",
            json!([symbol("first", FUNCTION, (0, 0), (0, 7, 12), json!([]))]),
        )
        .document_symbols_closed(
            "src/two.rs",
            json!([symbol("second", FUNCTION, (0, 0), (0, 7, 13), json!([]))]),
        )
        .document_symbols_closed(
            "src/lonely.rs",
            json!([symbol("alone", FUNCTION, (0, 0), (0, 7, 12), json!([]))]),
        )
        .call_item("src/start.rs", 0, start.clone())
        .call_item("src/app.rs", 2, run.clone())
        .call_item("src/one.rs", 0, first.clone())
        .call_item("src/two.rs", 0, second.clone())
        .call_item("src/lonely.rs", 0, alone)
        .outgoing_calls_in(
            "start",
            "src/start.rs",
            json!([{"to": run, "fromRanges": [range(1, 4, 7)]}]),
        )
        .outgoing_calls_in(
            "run",
            "src/app.rs",
            json!([
                {"to": first, "fromRanges": [range(3, 4, 9)]},
                {"to": second, "fromRanges": [range(4, 4, 10)]},
            ]),
        )
        .incoming_calls_in(
            "run",
            "src/app.rs",
            json!([{"from": start, "fromRanges": [range(1, 4, 7)]}]),
        )
        .incoming_calls_in(
            "first",
            "src/one.rs",
            json!([{"from": run, "fromRanges": [range(3, 4, 9)]}]),
        )
        .incoming_calls_in(
            "second",
            "src/two.rs",
            json!([{"from": run, "fromRanges": [range(4, 4, 10)]}]),
        )
}

/// The repository of `calls_script`, the editor on `file`; the server answers outgoing calls
/// `delay_ms` late.
async fn calls_fixture(file: &str, delay_ms: u64) -> Fixture {
    let script = move |root: &Path| {
        let script = calls_script(root);
        match delay_ms {
            0 => script,
            ms => script.delay("callHierarchy/outgoingCalls", ms),
        }
    };
    Fixture::start(
        &[
            ("src/start.rs", START),
            ("src/app.rs", APP),
            ("src/one.rs", ONE),
            ("src/two.rs", TWO),
            ("src/lonely.rs", LONELY),
        ],
        Some(&script),
        file,
        Position::new(0, 0),
    )
    .await
}

/// Codex open on `run` after the Index listed the folder: the symbols of every file are known
/// when the callees are answered (the server is slow to answer them).
async fn calls_codex() -> Fixture {
    let mut fixture = calls_fixture("src/app.rs", 1500).await;
    open_codex(&mut fixture, "src").await;
    // a file's symbols are asked when its page is open
    for (file, path) in [
        ("src/start.rs", START_PATH),
        ("src/one.rs", FIRST_PATH),
        ("src/two.rs", SECOND_PATH),
    ] {
        cursor_to(&mut fixture, file).await;
        fixture.keys("l").await;
        until(&mut fixture, "the symbols of the file", move |app| {
            graph_has(app, path)
        })
        .await;
        fixture.keys("h").await;
    }
    cursor_to(&mut fixture, "src/app.rs").await;
    fixture.keys("l").await;
    until(&mut fixture, "the cursor on run", |app| {
        cursor_is(app, RUN_PATH)
    })
    .await;
    fixture
}

/// Codex open on `run`; no other file's symbols are known.
async fn calls_codex_cold() -> Fixture {
    calls_codex_cold_at("src/app.rs", RUN_PATH).await
}

/// Codex open on `file` with the cursor on `cursor`; no other file's symbols are known.
async fn calls_codex_cold_at(file: &str, cursor: &'static str) -> Fixture {
    let mut fixture = calls_fixture(file, 0).await;
    open_codex(&mut fixture, file).await;
    until(&mut fixture, "the cursor on the symbol", move |app| {
        cursor_is(app, cursor)
    })
    .await;
    fixture
}

/// `run` with its callers and callees on the Folio: four cards, three calls.
async fn calls_folio() -> Fixture {
    let mut fixture = calls_codex().await;
    fixture.keys("C").await;
    fixture.keys("O").await;
    until(&mut fixture, "run, its caller and its callees", |app| {
        folio_set(app) == set(&[START_PATH, RUN_PATH, FIRST_PATH, SECOND_PATH])
            && link_count(app) == 3
    })
    .await;
    fixture
}

const LIB: &str = "pub fn target() {}\n\npub fn one() {\n    target();\n    target();\n}\n\npub fn two() {\n    target();\n}\n";
const OTHER: &str = "pub fn three() {\n    target();\n}\n";
/// Its reference is in no function.
const EXTRA: &str = "// boot\nconst BOOT: u32 = target();\n";

const TARGET_PATH: &str = "src/lib.rs > target";
const ONE_PATH: &str = "src/lib.rs > one";
const TWO_PATH: &str = "src/lib.rs > two";
const THREE_PATH: &str = "src/other.rs > three";

/// `target` (src/lib.rs) is referenced twice in `one`, once in `two` (src/lib.rs), once in
/// `three` (src/other.rs) and once outside any function of src/extra.rs; the server streams two
/// batches `gap_ms` apart.
async fn users_fixture(gap_ms: u64) -> Fixture {
    let script = move |root: &Path| {
        let at = |file: &str, line: u32| Fixture::location(root, file, line, 4, 10);
        Script::new()
            .capabilities(json!({"documentSymbolProvider": true, "referencesProvider": true}))
            .document_symbols_closed(
                "src/lib.rs",
                json!([
                    symbol("target", FUNCTION, (0, 0), (0, 7, 13), json!([])),
                    symbol("one", FUNCTION, (2, 5), (2, 7, 10), json!([])),
                    symbol("two", FUNCTION, (7, 9), (7, 7, 10), json!([])),
                ]),
            )
            .document_symbols_closed(
                "src/other.rs",
                json!([symbol("three", FUNCTION, (0, 2), (0, 7, 12), json!([]))]),
            )
            .references_streamed(
                json!({"uri_suffix": "src/lib.rs", "line": 0}),
                json!([
                    [at("src/lib.rs", 3), at("src/lib.rs", 4)],
                    [
                        at("src/lib.rs", 8),
                        at("src/other.rs", 1),
                        at("src/extra.rs", 1)
                    ],
                ]),
                gap_ms,
            )
    };
    Fixture::start(
        &[
            ("src/lib.rs", LIB),
            ("src/other.rs", OTHER),
            ("src/extra.rs", EXTRA),
        ],
        Some(&script),
        "src/lib.rs",
        Position::new(0, 0),
    )
    .await
}

/// Three files, `a` importing `b` importing `c`.
async fn chain_fixture() -> Fixture {
    let script = |root: &Path| {
        Script::new()
            .capabilities(json!({"definitionProvider": true}))
            .definition(
                json!({"uri_suffix": "src/a.rs", "line": 0}),
                Fixture::location(root, "src/b.rs", 0, 7, 10),
            )
            .definition(
                json!({"uri_suffix": "src/b.rs", "line": 0}),
                Fixture::location(root, "src/c.rs", 0, 7, 10),
            )
    };
    let mut fixture = Fixture::start(
        &[
            ("src/a.rs", "use crate::b::item;\n\npub fn a() {}\n"),
            ("src/b.rs", "use crate::c::item;\n\npub fn b() {}\n"),
            ("src/c.rs", "pub fn item() {}\n"),
        ],
        Some(&script),
        "src/a.rs",
        Position::new(0, 0),
    )
    .await;
    open_codex(&mut fixture, "src/a.rs").await;
    until(&mut fixture, "Codex open", |app| place_of(app).is_some()).await;
    fixture
}

const SHAPE_PATH: &str = "src/shape.rs > Shape";
const AREA_PATH: &str = "src/shape.rs > Shape > area";
const CIRCLE_PATH: &str = "src/circle.rs > Circle";
const SQUARE_PATH: &str = "src/square.rs > Square";
const MAIN_PATH: &str = "src/main.rs > main";

/// The trait's fixture with Codex open on the trait.
async fn trait_codex() -> Fixture {
    let mut fixture = traits_fixture(false, "src/shape.rs").await;
    open_codex(&mut fixture, "src/shape.rs").await;
    until(&mut fixture, "the cursor on the trait", |app| {
        cursor_is(app, SHAPE_PATH)
    })
    .await;
    fixture
}

/// The trait with its implementations on the Folio.
async fn trait_folio() -> Fixture {
    let mut fixture = trait_codex().await;
    fixture.keys("I").await;
    until(&mut fixture, "the implementations", |app| {
        folio_set(app) == set(&[SHAPE_PATH, CIRCLE_PATH, SQUARE_PATH])
            && has_link(app, CIRCLE_PATH, RelationKind::Implements, SHAPE_PATH)
            && has_link(app, SQUARE_PATH, RelationKind::Implements, SHAPE_PATH)
    })
    .await;
    fixture
}

// ---------------------------------------------------------------------------------------------
// 1. opening beside the Index

#[tokio::test(flavor = "multi_thread")]
async fn f_opens_the_folio_beside_the_index_and_the_focus_stays() {
    let mut fixture = trait_codex().await;
    fixture.keys("h").await;
    cursor_to(&mut fixture, "src/square.rs").await;
    let app = &fixture.harness.app;
    assert!(folio_screen(app).is_none());
    assert!(window_of(app, kinds::FOLIO).is_none());
    let alone = window_of(app, kinds::CODEX).expect("Codex is shown");

    fixture.keys("f").await;
    until(&mut fixture, "the Folio beside Codex", |app| {
        folio_screen(app).is_some() && window_of(app, kinds::FOLIO).is_some()
    })
    .await;
    settle(&mut fixture, 200).await;
    let app = &fixture.harness.app;
    assert_eq!(folio_paths(&fixture.harness.app), ["src/square.rs"]);
    // both windows are shown, side by side, the Folio took room from Codex
    let codex = window_of(app, kinds::CODEX).expect("Codex is still shown");
    let folio = window_of(app, kinds::FOLIO).expect("the Folio is shown");
    assert!(apart(codex, folio), "{codex:?} {folio:?}");
    assert!(rows_overlap(codex, folio), "{codex:?} {folio:?}");
    assert!(codex.width < alone.width, "{codex:?} was {alone:?}");
    // the focus stayed in Codex
    assert_eq!(focused(app), Some(kinds::CODEX));

    // the Index is still usable: `j` and `k` move its cursor
    let here = place_of(app).expect("Codex's place");
    assert_eq!(here.1, "src/square.rs");
    fixture.keys("j").await;
    until(&mut fixture, "the cursor moved down", |app| {
        place_of(app).is_some_and(|place| place != here)
    })
    .await;
    assert_eq!(focused(&fixture.harness.app), Some(kinds::CODEX));
    fixture.keys("k").await;
    until(&mut fixture, "the cursor back", |app| {
        place_of(app).is_some_and(|place| place == here)
    })
    .await;
    // moving did not touch the Folio
    assert_eq!(folio_paths(&fixture.harness.app), ["src/square.rs"]);
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// 2. the marks in the Index

#[tokio::test(flavor = "multi_thread")]
async fn an_item_on_the_folio_is_marked_on_its_row_in_the_index() {
    let mut fixture = trait_codex().await;
    fixture.keys("h").await;
    cursor_to(&mut fixture, "src/square.rs").await;
    settle(&mut fixture, 200).await;
    assert_eq!(
        marked_text(&fixture.harness.app),
        Vec::<String>::new(),
        "nothing is marked before anything was sent"
    );

    fixture.keys("f").await;
    until(&mut fixture, "square.rs marked in the Index", |app| {
        !marked_text(app).is_empty()
    })
    .await;
    let marked = marked_text(&fixture.harness.app);
    assert!(
        marked.iter().all(|text| text.contains("square.rs")),
        "only square.rs is marked: {marked:?}"
    );
    // the other files are not
    assert!(
        !marked
            .iter()
            .any(|text| text.contains("model") || text.contains("shape")),
        "{marked:?}"
    );

    // moving the cursor does not move the mark
    fixture.keys("j").await;
    settle(&mut fixture, 200).await;
    let moved = marked_text(&fixture.harness.app);
    assert!(
        !moved.is_empty() && moved.iter().all(|text| text.contains("square.rs")),
        "{moved:?}"
    );

    // a second item is marked too, and a cleared Folio marks nothing
    fixture.keys("f").await;
    until(&mut fixture, "two files marked", |app| {
        marked_text(app).len() >= 2
    })
    .await;
    fixture.keys(":folio-clear<ret>").await;
    until(&mut fixture, "the marks gone", |app| {
        marked_text(app).is_empty()
    })
    .await;
    assert!(folio_paths(&fixture.harness.app).is_empty());
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// 3. sending an item

#[tokio::test(flavor = "multi_thread")]
async fn a_function_and_a_file_are_sent_once_each() {
    let mut fixture = traits_fixture(false, "src/main.rs").await;
    open_codex(&mut fixture, "src/main.rs").await;
    until(&mut fixture, "the cursor on main", |app| {
        cursor_is(app, MAIN_PATH)
    })
    .await;
    fixture.keys("f").await;
    until(&mut fixture, "the function on the Folio", |app| {
        has_item(app, MAIN_PATH)
    })
    .await;
    assert_eq!(
        kind_of(&fixture.harness.app, MAIN_PATH),
        Some(ItemKind::Function)
    );
    // sent again: still one
    fixture.keys("f").await;
    settle(&mut fixture, 100).await;
    assert_eq!(folio_paths(&fixture.harness.app), [MAIN_PATH]);
    // up to the file
    fixture.keys("h").await;
    cursor_to(&mut fixture, "src/main.rs").await;
    fixture.keys("f").await;
    until(&mut fixture, "the file on the Folio", |app| {
        has_item(app, "src/main.rs")
    })
    .await;
    assert_eq!(
        kind_of(&fixture.harness.app, "src/main.rs"),
        Some(ItemKind::File)
    );
    // by the command, again: nothing is added twice
    fixture.keys(":folio-add src/main.rs<ret>").await;
    settle(&mut fixture, 100).await;
    assert_eq!(
        folio_set(&fixture.harness.app),
        set(&[MAIN_PATH, "src/main.rs"])
    );
    assert_eq!(folio_paths(&fixture.harness.app).len(), 2);
    assert!(!fixture.harness.app.editor.is_err());
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_refused_with_an_error() {
    let mut fixture = trait_codex().await;
    // up to the folder, then to the repository: the cursor is on `src`
    fixture.keys("h").await;
    fixture.keys("h").await;
    until(&mut fixture, "the cursor on the folder", |app| {
        cursor_is(app, "src")
    })
    .await;
    fixture.keys("f").await;
    settle(&mut fixture, 100).await;
    let app = &fixture.harness.app;
    assert!(app.editor.is_err(), "{:?}", app.editor.get_status());
    let status = app.editor.get_status().expect("a message").0.to_string();
    assert!(status.contains("folders"), "{status}");
    assert!(folio_paths(&fixture.harness.app).is_empty());
    assert!(folio_screen(app).is_none(), "a refused send opens nothing");
    // the same by the command
    fixture.keys(":folio-add src<ret>").await;
    settle(&mut fixture, 100).await;
    let app = &fixture.harness.app;
    assert!(app.editor.is_err(), "{:?}", app.editor.get_status());
    assert!(folio_paths(&fixture.harness.app).is_empty());
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn folio_add_from_a_buffer_sends_the_symbol_under_the_cursor() {
    // the cursor on the second line of main.rs: inside `main`
    let mut fixture = traits_fixture(false, "src/main.rs").await;
    fixture.keys("j").await;
    fixture.keys(":folio-add<ret>").await;
    until(
        &mut fixture,
        "the symbol on the Folio once the map has it",
        |app| has_item(app, MAIN_PATH),
    )
    .await;
    assert_eq!(folio_paths(&fixture.harness.app), [MAIN_PATH]);
    assert_eq!(
        kind_of(&fixture.harness.app, MAIN_PATH),
        Some(ItemKind::Function)
    );
    assert!(folio_screen(&fixture.harness.app).is_some());
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn folio_add_from_a_buffer_outside_any_symbol_sends_the_file() {
    // the blank second line of circle.rs: between `Circle` and the impl block
    let mut fixture = traits_fixture(false, "src/circle.rs").await;
    fixture.keys("j").await;
    fixture.keys(":folio-add<ret>").await;
    until(
        &mut fixture,
        "the file on the Folio once the map has it",
        |app| has_item(app, "src/circle.rs"),
    )
    .await;
    assert_eq!(folio_paths(&fixture.harness.app), ["src/circle.rs"]);
    assert_eq!(
        kind_of(&fixture.harness.app, "src/circle.rs"),
        Some(ItemKind::File)
    );
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// 4. both ends of a relation

#[tokio::test(flavor = "multi_thread")]
async fn b_on_an_implementation_sends_it_and_the_trait_with_the_relation() {
    let mut fixture = trait_codex().await;
    // into the trait: its Implementations are in the list
    fixture.keys("l").await;
    until(&mut fixture, "inside the trait", |app| {
        middle_has(app, SectionKind::Implementations, 2)
    })
    .await;
    cursor_to(&mut fixture, SQUARE_PATH).await;
    fixture.keys("b").await;
    until(&mut fixture, "both ends and the relation", |app| {
        folio_set(app) == set(&[SHAPE_PATH, SQUARE_PATH])
            && has_link(app, SQUARE_PATH, RelationKind::Implements, SHAPE_PATH)
    })
    .await;
    // Circle is not on the Folio, so it has no line
    assert_eq!(
        folio_links(&fixture.harness.app),
        [format!("{SQUARE_PATH} implements {SHAPE_PATH}")]
    );
    assert_links_among_items(&fixture.harness.app);
    until_drawn(&mut fixture).await;
    assert_drawing_sane(&fixture.harness.app);
    assert_eq!(
        focused(&fixture.harness.app),
        Some(kinds::CODEX),
        "the focus stays in Codex"
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn b_on_a_caller_sends_it_and_the_function_with_the_relation() {
    let mut fixture = trait_codex().await;
    fixture.keys("l").await;
    until(&mut fixture, "the cursor on the method", |app| {
        cursor_is(app, AREA_PATH)
    })
    .await;
    // into the method: its Callers are the middle column's
    fixture.keys("l").await;
    until(&mut fixture, "the caller listed", |app| {
        middle_has(app, SectionKind::Callers, 1)
    })
    .await;
    cursor_to(&mut fixture, MAIN_PATH).await;
    fixture.keys("b").await;
    until(&mut fixture, "both ends and the call", |app| {
        folio_set(app) == set(&[MAIN_PATH, AREA_PATH])
            && has_link(app, MAIN_PATH, RelationKind::Calls, AREA_PATH)
    })
    .await;
    assert_links_among_items(&fixture.harness.app);
    until_drawn(&mut fixture).await;
    assert_drawing_sane(&fixture.harness.app);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn b_on_something_that_is_not_a_relation_is_an_error() {
    let mut fixture = trait_codex().await;
    // the cursor is on an item, not on an entry of the Bibliography
    fixture.keys("b").await;
    settle(&mut fixture, 100).await;
    let app = &fixture.harness.app;
    assert!(app.editor.is_err(), "{:?}", app.editor.get_status());
    assert!(folio_paths(&fixture.harness.app).is_empty());
    assert!(folio_screen(app).is_none());
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// 5. stories

/// `U` on `target`: the users stream in over 2.5 seconds. With `strict`, the cards are exactly
/// the symbol and its users (a function for a reference in one, else the file).
async fn users_story(strict: bool) {
    let mut fixture = users_fixture(2500).await;
    open_codex(&mut fixture, "src/lib.rs").await;
    cursor_to(&mut fixture, TARGET_PATH).await;
    fixture.keys("U").await;
    // the first batch: two references, both in `one`
    until(&mut fixture, "the first user", |app| {
        has_item(app, ONE_PATH)
    })
    .await;
    let early = folio_set(&fixture.harness.app);
    assert!(
        early.contains(TARGET_PATH) && !early.contains(THREE_PATH) && !early.contains(TWO_PATH),
        "the rest is still on its way: {early:?}"
    );
    assert!(early.len() < 5, "{early:?}");
    // then the others: the count grows as they arrive
    until(&mut fixture, "all the users", |app| {
        [TARGET_PATH, ONE_PATH, TWO_PATH, THREE_PATH, "src/extra.rs"]
            .iter()
            .all(|path| has_item(app, path))
    })
    .await;
    assert!(folio_paths(&fixture.harness.app).len() > early.len());
    settle(&mut fixture, 400).await;
    // grouped: `one` once for its two references, `two` and `three` as functions, and the file
    // whose reference is in no function
    assert_eq!(
        kind_of(&fixture.harness.app, ONE_PATH),
        Some(ItemKind::Function)
    );
    assert_eq!(
        kind_of(&fixture.harness.app, THREE_PATH),
        Some(ItemKind::Function)
    );
    assert_eq!(
        kind_of(&fixture.harness.app, "src/extra.rs"),
        Some(ItemKind::File)
    );
    assert!(!has_item(&fixture.harness.app, "src/lib.rs"));
    if strict {
        assert_eq!(
            folio_set(&fixture.harness.app),
            set(&[TARGET_PATH, ONE_PATH, TWO_PATH, THREE_PATH, "src/extra.rs"]),
            "a file whose function holds the reference is not a card"
        );
        assert_eq!(
            folio_paths(&fixture.harness.app).len(),
            5,
            "{:?}",
            folio_paths(&fixture.harness.app)
        );
    }
    // each user uses the symbol
    until(&mut fixture, "the users' lines", |app| {
        [ONE_PATH, TWO_PATH, THREE_PATH, "src/extra.rs"]
            .iter()
            .all(|user| has_link(app, user, RelationKind::Uses, TARGET_PATH))
    })
    .await;
    assert_links_among_items(&fixture.harness.app);
    until_drawn(&mut fixture).await;
    assert_drawing_sane(&fixture.harness.app);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_failed_is_asked_again_when_the_person_comes_back() {
    let mut fixture = users_fixture(0).await;
    open_codex(&mut fixture, "src/lib.rs").await;
    cursor_to(&mut fixture, "src/lib.rs > target").await;
    into(&mut fixture).await;
    let state = |app: &Application| {
        session::with(&app.editor, |session| {
            let model = session.model.as_ref().unwrap();
            let file = model.file(&model.root.join("src/lib.rs")).unwrap();
            let target = model.symbol_at(file, (0, 8)).unwrap();
            model.related_state(target, Relation::References)
        })
        .unwrap()
    };
    until(&mut fixture, "the references", |app| {
        state(app) == RelatedState::Ready
    })
    .await;
    // the server was too busy
    session::with(&fixture.harness.app.editor, |session| {
        let model = session.model.as_mut().unwrap();
        let path = model.root.join("src/lib.rs");
        let generation = model.state(model.file(&path).unwrap()).unwrap().generation;
        model.apply(Update::Related {
            file: path,
            generation,
            symbol: (0, 7),
            relation: Relation::References,
            places: Vec::new(),
            outside: Vec::new(),
            first: true,
            done: true,
            error: Some("request 7 timed out".into()),
        });
    });
    let failed = |app: &Application| matches!(state(app), RelatedState::Failed(_));
    assert!(failed(&fixture.harness.app));
    settle(&mut fixture, 100).await;
    assert!(failed(&fixture.harness.app), "nothing asks by itself");
    fixture.keys("h").await;
    into(&mut fixture).await;
    until(&mut fixture, "the references again", |app| {
        state(app) == RelatedState::Ready
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn users_stream_in_grouped_into_the_functions_and_files_that_hold_the_references() {
    users_story(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn users_are_exactly_the_functions_and_files_without_a_stale_file_card() {
    users_story(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn callers_bring_the_functions_that_call_the_symbol() {
    let mut fixture = trait_codex().await;
    fixture.keys("l").await;
    until(&mut fixture, "the cursor on the method", |app| {
        cursor_is(app, AREA_PATH)
    })
    .await;
    fixture.keys("C").await;
    until(&mut fixture, "the method and its caller", |app| {
        folio_set(app) == set(&[AREA_PATH, MAIN_PATH])
            && has_link(app, MAIN_PATH, RelationKind::Calls, AREA_PATH)
    })
    .await;
    assert_eq!(folio_links(&fixture.harness.app).len(), 1);
    assert_eq!(
        kind_of(&fixture.harness.app, MAIN_PATH),
        Some(ItemKind::Function)
    );
    assert_eq!(
        kind_of(&fixture.harness.app, AREA_PATH),
        Some(ItemKind::Method)
    );
    until_drawn(&mut fixture).await;
    assert_drawing_sane(&fixture.harness.app);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn callees_bring_the_functions_the_symbol_calls() {
    let mut fixture = calls_codex().await;
    fixture.keys("O").await;
    until(&mut fixture, "run and its callees", |app| {
        folio_set(app) == set(&[RUN_PATH, FIRST_PATH, SECOND_PATH])
            && has_link(app, RUN_PATH, RelationKind::Calls, FIRST_PATH)
            && has_link(app, RUN_PATH, RelationKind::Calls, SECOND_PATH)
    })
    .await;
    settle(&mut fixture, 200).await;
    // its caller is not a callee: it did not come
    assert!(!has_item(&fixture.harness.app, START_PATH));
    assert_eq!(folio_links(&fixture.harness.app).len(), 2);
    assert_links_among_items(&fixture.harness.app);
    until_drawn(&mut fixture).await;
    assert_drawing_sane(&fixture.harness.app);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn callees_are_functions_even_when_their_files_symbols_were_not_known() {
    let mut fixture = calls_codex_cold().await;
    fixture.keys("O").await;
    until(&mut fixture, "run and its callees as functions", |app| {
        folio_set(app) == set(&[RUN_PATH, FIRST_PATH, SECOND_PATH])
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn callers_are_functions_even_when_their_files_symbols_were_not_known() {
    // Codex opens on `first`: the file of its caller, app.rs, was never listed
    let mut fixture = calls_codex_cold_at("src/one.rs", FIRST_PATH).await;
    fixture.keys("C").await;
    until(&mut fixture, "first and its caller as functions", |app| {
        folio_set(app) == set(&[FIRST_PATH, RUN_PATH])
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn implementations_bring_the_types_that_implement_the_interface() {
    let mut fixture = trait_folio().await;
    settle(&mut fixture, 200).await;
    assert_eq!(
        folio_links(&fixture.harness.app).len(),
        2,
        "{:?}",
        folio_links(&fixture.harness.app)
    );
    assert!(
        !has_item(&fixture.harness.app, MAIN_PATH) && !has_item(&fixture.harness.app, AREA_PATH)
    );
    assert_links_among_items(&fixture.harness.app);
    until_drawn(&mut fixture).await;
    assert_drawing_sane(&fixture.harness.app);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_story_on_a_folder_or_where_no_server_answers_is_an_error() {
    // the traits' server does not advertise references
    let mut fixture = trait_codex().await;
    fixture.keys("U").await;
    settle(&mut fixture, 100).await;
    let app = &fixture.harness.app;
    assert!(app.editor.is_err(), "{:?}", app.editor.get_status());
    assert!(folio_paths(&fixture.harness.app).is_empty());
    // a folder has no story
    fixture.keys("h").await;
    fixture.keys("h").await;
    until(&mut fixture, "the cursor on the folder", |app| {
        cursor_is(app, "src")
    })
    .await;
    fixture.keys("C").await;
    settle(&mut fixture, 100).await;
    assert!(fixture.harness.app.editor.is_err());
    assert!(folio_paths(&fixture.harness.app).is_empty());
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// 6. only the relations among the items

#[tokio::test(flavor = "multi_thread")]
async fn imports_join_files_on_the_folio_and_a_file_between_them_is_not_followed() {
    let mut fixture = chain_fixture().await;
    // a and c, not b: a imports b, b imports c, and nothing joins a and c
    add_path(&mut fixture, "src/a.rs").await;
    add_path(&mut fixture, "src/c.rs").await;
    until(&mut fixture, "the model knows a imports b", |app| {
        has_edge(app, "Imports src/a.rs -> src/b.rs")
    })
    .await;
    settle(&mut fixture, 400).await;
    assert_eq!(
        folio_set(&fixture.harness.app),
        set(&["src/a.rs", "src/c.rs"])
    );
    assert_eq!(folio_links(&fixture.harness.app), Vec::<String>::new());
    assert_links_among_items(&fixture.harness.app);
    // b comes: both imports are among the items now
    add_path(&mut fixture, "src/b.rs").await;
    until(&mut fixture, "both imports", |app| {
        has_link(app, "src/a.rs", RelationKind::Imports, "src/b.rs")
            && has_link(app, "src/b.rs", RelationKind::Imports, "src/c.rs")
    })
    .await;
    assert_eq!(
        folio_links(&fixture.harness.app).len(),
        2,
        "{:?}",
        folio_links(&fixture.harness.app)
    );
    assert!(has_edge(
        &fixture.harness.app,
        "Imports src/b.rs -> src/c.rs"
    ));
    assert_links_among_items(&fixture.harness.app);
    // and off again: the lines go with the card
    fixture.keys(":folio-remove src/b.rs<ret>").await;
    until(&mut fixture, "no line left", |app| link_count(app) == 0).await;
    assert_eq!(
        folio_set(&fixture.harness.app),
        set(&["src/a.rs", "src/c.rs"])
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_join_the_functions_on_the_folio_only() {
    let mut fixture = calls_codex().await;
    // run and first: run also calls second, and start calls run, but they are not here
    add_path(&mut fixture, RUN_PATH).await;
    add_path(&mut fixture, FIRST_PATH).await;
    until(&mut fixture, "run calls first", |app| {
        has_link(app, RUN_PATH, RelationKind::Calls, FIRST_PATH)
    })
    .await;
    until(&mut fixture, "the model has the other calls", |app| {
        has_edge(app, "Calls src/app.rs > run -> src/two.rs > second")
    })
    .await;
    settle(&mut fixture, 300).await;
    assert_eq!(
        folio_links(&fixture.harness.app).len(),
        1,
        "{:?}",
        folio_links(&fixture.harness.app)
    );
    assert_links_among_items(&fixture.harness.app);
    // its caller comes: one more line, and it is the caller's
    add_path(&mut fixture, START_PATH).await;
    until(&mut fixture, "start calls run", |app| {
        has_link(app, START_PATH, RelationKind::Calls, RUN_PATH)
    })
    .await;
    assert_eq!(
        folio_links(&fixture.harness.app).len(),
        2,
        "{:?}",
        folio_links(&fixture.harness.app)
    );
    assert_links_among_items(&fixture.harness.app);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn implements_joins_the_implementation_on_the_folio_and_not_the_one_that_is_not() {
    let mut fixture = trait_codex().await;
    up_to_the_folder(&mut fixture, CIRCLE_PATH).await;
    add_path(&mut fixture, SHAPE_PATH).await;
    add_path(&mut fixture, CIRCLE_PATH).await;
    until(&mut fixture, "Circle implements Shape", |app| {
        has_link(app, CIRCLE_PATH, RelationKind::Implements, SHAPE_PATH)
    })
    .await;
    // Square implements it too (the server's one answer), but is not on the Folio
    settle(&mut fixture, 400).await;
    assert_eq!(
        folio_links(&fixture.harness.app).len(),
        1,
        "{:?}",
        folio_links(&fixture.harness.app)
    );
    assert!(!has_item(&fixture.harness.app, SQUARE_PATH));
    assert_links_among_items(&fixture.harness.app);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn uses_join_a_user_and_the_symbol_both_on_the_folio() {
    let mut fixture = users_fixture(0).await;
    open_codex(&mut fixture, "src/lib.rs").await;
    until(&mut fixture, "Codex open", |app| place_of(app).is_some()).await;
    // target and two: the references of `one` and `three` are not among them
    add_path(&mut fixture, TARGET_PATH).await;
    add_path(&mut fixture, TWO_PATH).await;
    until(&mut fixture, "two uses target", |app| {
        has_link(app, TWO_PATH, RelationKind::Uses, TARGET_PATH)
    })
    .await;
    settle(&mut fixture, 300).await;
    assert_eq!(
        folio_links(&fixture.harness.app),
        [format!("{TWO_PATH} uses {TARGET_PATH}")],
        "only the relation between the two"
    );
    assert_links_among_items(&fixture.harness.app);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn type_of_joins_a_constant_and_its_type_when_both_are_on_the_folio() {
    let mut fixture = traits_fixture(false, "src/model.rs").await;
    open_codex(&mut fixture, "src/model.rs").await;
    until(&mut fixture, "Codex open", |app| place_of(app).is_some()).await;
    up_to_the_folder(&mut fixture, CIRCLE_PATH).await;
    let origin = "src/model.rs > ORIGIN";
    add_path(&mut fixture, origin).await;
    // the server answers the constant's type; the type is not on the Folio: no line
    let aux = fixture.aux.path().to_path_buf();
    until(&mut fixture, "the type of ORIGIN asked", move |_| {
        requested(&aux, "textDocument/typeDefinition", "src/model.rs", 3)
    })
    .await;
    settle(&mut fixture, 400).await;
    assert_eq!(folio_links(&fixture.harness.app), Vec::<String>::new());
    // its type comes
    add_path(&mut fixture, CIRCLE_PATH).await;
    until(&mut fixture, "ORIGIN's type", |app| {
        has_link(app, origin, RelationKind::TypeOf, CIRCLE_PATH)
    })
    .await;
    assert_eq!(
        folio_links(&fixture.harness.app).len(),
        1,
        "{:?}",
        folio_links(&fixture.harness.app)
    );
    assert_links_among_items(&fixture.harness.app);
    until_drawn(&mut fixture).await;
    assert_drawing_sane(&fixture.harness.app);
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// 7. the drawing

#[tokio::test(flavor = "multi_thread")]
async fn the_drawing_has_arrows_orthogonal_lines_and_cards_that_never_overlap() {
    let mut fixture = calls_folio().await;
    // more cards, with and without relations
    for file in ["src/lonely.rs", "src/app.rs", "src/one.rs"] {
        fixture.keys(&format!(":folio-add {file}<ret>")).await;
    }
    until(&mut fixture, "the files on the Folio", |app| {
        folio_paths(app).len() == 7
    })
    .await;
    until_drawn(&mut fixture).await;
    settle(&mut fixture, 200).await;
    until_drawn(&mut fixture).await;
    assert_drawing_sane(&fixture.harness.app);
    // the legend names the line drawn
    let page = folio_screen(&fixture.harness.app)
        .and_then(FolioScreen::page)
        .expect("a page");
    assert!(
        page.legend.contains(&RelationKind::Calls),
        "{:?}",
        page.legend
    );
    let text = page.sheet.to_text();
    assert!(text.contains('>'), "an arrow:\n{text}");
    // and on screen
    assert!(screen_says(&fixture.harness.app, "calls"));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_drawing_of_implementations_uses_double_lines_with_arrows() {
    let mut fixture = trait_folio().await;
    until_drawn(&mut fixture).await;
    assert_drawing_sane(&fixture.harness.app);
    let page = folio_screen(&fixture.harness.app)
        .and_then(FolioScreen::page)
        .expect("a page");
    let text = page.sheet.to_text();
    assert!(text.contains('═'), "double lines:\n{text}");
    assert!(page.legend.contains(&RelationKind::Implements));
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// 8. the layout

#[tokio::test(flavor = "multi_thread")]
async fn callers_are_left_of_what_they_call_and_the_layout_is_stable() {
    let mut fixture = calls_folio().await;
    until(&mut fixture, "every card has a slot", |app| {
        [START_PATH, RUN_PATH, FIRST_PATH, SECOND_PATH]
            .iter()
            .all(|path| slot_of(app, path).is_some())
    })
    .await;
    let column = |path: &str| slot_of(&fixture.harness.app, path).expect("a slot").column;
    assert!(column(START_PATH) < column(RUN_PATH));
    assert!(column(RUN_PATH) < column(FIRST_PATH));
    assert!(column(RUN_PATH) < column(SECOND_PATH));
    // two callees are in one column, one above the other
    assert_eq!(column(FIRST_PATH), column(SECOND_PATH));
    assert_ne!(
        slot_of(&fixture.harness.app, FIRST_PATH).unwrap().row,
        slot_of(&fixture.harness.app, SECOND_PATH).unwrap().row
    );

    // a card with no relation to them moves none of them
    let before: Vec<(String, Option<Slot>)> = [START_PATH, RUN_PATH, FIRST_PATH, SECOND_PATH]
        .iter()
        .map(|path| (path.to_string(), slot_of(&fixture.harness.app, path)))
        .collect();
    fixture.keys(":folio-add src/lonely.rs<ret>").await;
    until(&mut fixture, "the unrelated file", |app| {
        has_item(app, "src/lonely.rs") && slot_of(app, "src/lonely.rs").is_some()
    })
    .await;
    settle(&mut fixture, 400).await;
    let after: Vec<(String, Option<Slot>)> = before
        .iter()
        .map(|(path, _)| (path.clone(), slot_of(&fixture.harness.app, path)))
        .collect();
    assert_eq!(before, after, "adding a card moved the others");
    // and a removal moves none either
    fixture.keys(":folio-remove src/lonely.rs<ret>").await;
    settle(&mut fixture, 200).await;
    let removed: Vec<(String, Option<Slot>)> = before
        .iter()
        .map(|(path, _)| (path.clone(), slot_of(&fixture.harness.app, path)))
        .collect();
    assert_eq!(before, removed, "removing a card moved the others");
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn implementations_are_left_of_the_interface() {
    let mut fixture = trait_folio().await;
    until(&mut fixture, "every card has a slot", |app| {
        [SHAPE_PATH, CIRCLE_PATH, SQUARE_PATH]
            .iter()
            .all(|path| slot_of(app, path).is_some())
    })
    .await;
    let column = |path: &str| slot_of(&fixture.harness.app, path).expect("a slot").column;
    assert!(column(CIRCLE_PATH) < column(SHAPE_PATH));
    assert!(column(SQUARE_PATH) < column(SHAPE_PATH));
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// 9. the keys on the Folio

#[tokio::test(flavor = "multi_thread")]
async fn hjkl_move_the_cursor_between_cards_and_the_info_line_names_the_card() {
    let mut fixture = calls_folio().await;
    until(&mut fixture, "every card has a slot", |app| {
        [START_PATH, RUN_PATH, FIRST_PATH, SECOND_PATH]
            .iter()
            .all(|path| slot_of(app, path).is_some())
    })
    .await;
    fixture.keys("F").await;
    until_drawn(&mut fixture).await;
    assert_eq!(focused(&fixture.harness.app), Some(kinds::FOLIO));
    // the card the story was sent from
    assert_eq!(
        folio_cursor(&fixture.harness.app).as_deref(),
        Some(RUN_PATH)
    );

    // the info line: the card's path, kind, lines and relations on the Folio
    until(&mut fixture, "the info line of run", |app| {
        screen_says(app, "src/app.rs > run · function")
    })
    .await;
    let info = with_folio(&fixture.harness.app, |state| {
        let at = state.folio.position(RUN_PATH).expect("run");
        layout::describe(&state.folio, at)
    })
    .expect("a Folio");
    assert!(info.starts_with("src/app.rs > run · function · "), "{info}");
    assert!(info.contains(" loc"), "{info}");
    assert!(info.contains("calls 2"), "{info}");
    assert!(info.contains("called by 1"), "{info}");

    // left: the caller; right: back, and then a callee
    fixture.keys("h").await;
    assert_eq!(
        folio_cursor(&fixture.harness.app).as_deref(),
        Some(START_PATH)
    );
    until(&mut fixture, "the info line of start", |app| {
        screen_says(app, "src/start.rs > start · function")
    })
    .await;
    // nothing further left
    fixture.keys("h").await;
    assert_eq!(
        folio_cursor(&fixture.harness.app).as_deref(),
        Some(START_PATH)
    );
    fixture.keys("l").await;
    assert_eq!(
        folio_cursor(&fixture.harness.app).as_deref(),
        Some(RUN_PATH)
    );
    fixture.keys("l").await;
    let callee = folio_cursor(&fixture.harness.app).expect("a cursor");
    assert!(callee == FIRST_PATH || callee == SECOND_PATH, "{callee}");
    // the callees are one above the other
    let row = |path: &str| slot_of(&fixture.harness.app, path).expect("a slot").row;
    let (upper, lower) = if row(FIRST_PATH) < row(SECOND_PATH) {
        (FIRST_PATH, SECOND_PATH)
    } else {
        (SECOND_PATH, FIRST_PATH)
    };
    if callee == lower {
        fixture.keys("k").await;
        assert_eq!(folio_cursor(&fixture.harness.app).as_deref(), Some(upper));
    }
    fixture.keys("j").await;
    assert_eq!(folio_cursor(&fixture.harness.app).as_deref(), Some(lower));
    fixture.keys("j").await;
    assert_eq!(
        folio_cursor(&fixture.harness.app).as_deref(),
        Some(lower),
        "nothing further down"
    );
    fixture.keys("k").await;
    assert_eq!(folio_cursor(&fixture.harness.app).as_deref(), Some(upper));
    fixture.keys("h").await;
    assert_eq!(
        folio_cursor(&fixture.harness.app).as_deref(),
        Some(RUN_PATH)
    );
    // the cursor is shown: the card under it is highlighted, and the info line follows it
    until(&mut fixture, "the info line back on run", |app| {
        screen_says(app, "src/app.rs > run · function")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn d_removes_the_card_and_its_lines_and_capital_d_clears() {
    let mut fixture = calls_folio().await;
    fixture.keys("F").await;
    until_drawn(&mut fixture).await;
    assert_eq!(
        folio_cursor(&fixture.harness.app).as_deref(),
        Some(RUN_PATH)
    );
    // run is in every line: taking it off leaves three cards and no line
    fixture.keys("d").await;
    until(&mut fixture, "run taken off", |app| {
        !has_item(app, RUN_PATH)
    })
    .await;
    assert_eq!(
        folio_set(&fixture.harness.app),
        set(&[START_PATH, FIRST_PATH, SECOND_PATH])
    );
    assert_eq!(folio_links(&fixture.harness.app), Vec::<String>::new());
    let cursor = folio_cursor(&fixture.harness.app).expect("the cursor goes to another card");
    assert!(has_item(&fixture.harness.app, &cursor), "{cursor}");
    assert_ne!(cursor, RUN_PATH);
    // the info line follows
    until(&mut fixture, "the info of the new card", |app| {
        screen_says(app, &format!("{} · ", cursor))
    })
    .await;
    until_drawn(&mut fixture).await;
    assert_drawing_sane(&fixture.harness.app);
    // again, down to one
    fixture.keys("d").await;
    fixture.keys("d").await;
    until(&mut fixture, "one card left", |app| {
        folio_paths(app).len() == 1
    })
    .await;
    // `D` clears
    fixture.keys("D").await;
    until(&mut fixture, "an empty Folio", |app| {
        folio_paths(app).is_empty()
    })
    .await;
    assert_eq!(folio_cursor(&fixture.harness.app), None);
    assert_eq!(link_count(&fixture.harness.app), 0);
    until(&mut fixture, "the empty page says so", |app| {
        screen_says(app, "Nothing on the Folio yet")
    })
    .await;
    // the window is still there, and `d` on it does nothing
    fixture.keys("d").await;
    assert!(folio_screen(&fixture.harness.app).is_some());
    assert!(folio_paths(&fixture.harness.app).is_empty());
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn u_brings_back_the_folio_capital_d_cleared() {
    let mut fixture = calls_folio().await;
    fixture.keys("F").await;
    until_drawn(&mut fixture).await;
    let all = set(&[START_PATH, RUN_PATH, FIRST_PATH, SECOND_PATH]);
    let links = folio_links(&fixture.harness.app);
    // nothing was cleared yet: an error, and the Folio stays
    fixture.keys("u").await;
    settle(&mut fixture, 100).await;
    let app = &fixture.harness.app;
    assert!(app.editor.is_err(), "{:?}", app.editor.get_status());
    assert_eq!(folio_set(&fixture.harness.app), all);
    fixture.keys("j").await;
    let cursor = folio_cursor(&fixture.harness.app);
    fixture.keys("D").await;
    until(&mut fixture, "an empty Folio", |app| {
        folio_paths(app).is_empty()
    })
    .await;
    // `u`: the cards, their lines and the cursor come back
    fixture.keys("u").await;
    until(&mut fixture, "the Folio back", |app| folio_set(app) == all).await;
    assert_eq!(folio_links(&fixture.harness.app), links);
    assert_eq!(folio_cursor(&fixture.harness.app), cursor);
    until_drawn(&mut fixture).await;
    assert_drawing_sane(&fixture.harness.app);
    // an empty Folio isn't kept: `u` again has nothing to bring back
    fixture.keys("u").await;
    settle(&mut fixture, 100).await;
    let app = &fixture.harness.app;
    assert!(app.editor.is_err(), "{:?}", app.editor.get_status());
    assert_eq!(folio_set(&fixture.harness.app), all);
    // `:folio-clear` can be brought back too
    fixture.keys(":folio-clear<ret>").await;
    until(&mut fixture, "cleared", |app| folio_paths(app).is_empty()).await;
    fixture.keys(":folio-restore<ret>").await;
    until(&mut fixture, "restored", |app| folio_set(app) == all).await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_story_key_on_the_folio_brings_the_stories_of_the_card_under_the_cursor() {
    let mut fixture = calls_codex().await;
    fixture.keys("f").await;
    until(&mut fixture, "run on the Folio", |app| {
        has_item(app, RUN_PATH)
    })
    .await;
    fixture.keys("F").await;
    until_drawn(&mut fixture).await;
    assert_eq!(focused(&fixture.harness.app), Some(kinds::FOLIO));
    fixture.keys("O").await;
    until(&mut fixture, "the callees", |app| {
        folio_set(app) == set(&[RUN_PATH, FIRST_PATH, SECOND_PATH])
    })
    .await;
    fixture.keys("C").await;
    until(&mut fixture, "the caller", |app| has_item(app, START_PATH)).await;
    // the focus stayed on the Folio
    assert_eq!(focused(&fixture.harness.app), Some(kinds::FOLIO));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_story_that_brings_nothing_says_so() {
    let mut fixture = users_fixture(0).await;
    open_codex(&mut fixture, "src/lib.rs").await;
    cursor_to(&mut fixture, "src/lib.rs > one").await;
    fixture.keys("U").await;
    until(&mut fixture, "the message", |app| {
        let message = app.editor.get_status().map(|(text, _)| text.to_string());
        message.as_deref() == Some("No users of one found")
    })
    .await;
    assert_eq!(folio_paths(&fixture.harness.app), ["src/lib.rs > one"]);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_opens_the_cards_file_at_its_line_and_closes_the_codex_cover() {
    let mut fixture = calls_folio().await;
    fixture.keys("F").await;
    until_drawn(&mut fixture).await;
    assert_eq!(
        folio_cursor(&fixture.harness.app).as_deref(),
        Some(RUN_PATH)
    );
    fixture.keys("<ret>").await;
    settle(&mut fixture, 300).await;
    let app = &fixture.harness.app;
    // `run` is on the third line of app.rs
    let (path, line) = editor_place(app);
    assert!(path.ends_with("src/app.rs"), "{path}");
    assert_eq!(line, 2);
    // Codex covered the window: it closed, and the editor has the focus
    assert!(focused(app).is_none(), "{:?}", focused(app));
    assert!(
        window_of(app, kinds::CODEX).is_none(),
        "Codex is still shown"
    );
    // the Folio is the session's: it keeps its cards
    assert_eq!(folio_paths(&fixture.harness.app).len(), 4);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_file_card_opens_the_file_at_the_top() {
    let mut fixture = calls_codex().await;
    fixture.keys("h").await;
    cursor_to(&mut fixture, "src/lonely.rs").await;
    fixture.keys("f").await;
    until(&mut fixture, "the file on the Folio", |app| {
        has_item(app, "src/lonely.rs")
    })
    .await;
    fixture.keys("F").await;
    until_drawn(&mut fixture).await;
    fixture.keys("<ret>").await;
    settle(&mut fixture, 300).await;
    let (path, line) = editor_place(&fixture.harness.app);
    assert!(path.ends_with("src/lonely.rs"), "{path}");
    assert_eq!(line, 0);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn i_shows_the_card_in_codex_and_ga_goes_back() {
    let mut fixture = calls_folio().await;
    let before = place_of(&fixture.harness.app).expect("Codex's place");
    assert_eq!(before.1, RUN_PATH);
    fixture.keys("F").await;
    until_drawn(&mut fixture).await;
    // to a callee
    fixture.keys("l").await;
    let card = folio_cursor(&fixture.harness.app).expect("a cursor");
    assert!(card == FIRST_PATH || card == SECOND_PATH, "{card}");
    fixture.keys("i").await;
    until(&mut fixture, "Codex focused on the card's node", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor == card)
    })
    .await;
    let app = &fixture.harness.app;
    assert_eq!(focused(app), Some(kinds::CODEX));
    let file = card.split(" > ").next().expect("a file").to_string();
    assert_eq!(place_of(app), Some((file, card.clone())));
    // the Folio is still beside it
    assert!(window_of(app, kinds::FOLIO).is_some());
    // `ga` goes back to where Codex was
    fixture.keys("ga").await;
    until(&mut fixture, "back where Codex was", |app| {
        place_of(app) == Some(before.clone())
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_help_lists_the_keys_of_the_folio() {
    let mut fixture = calls_folio().await;
    fixture.keys("F").await;
    until_drawn(&mut fixture).await;
    fixture.keys("?").await;
    until(&mut fixture, "the help", |app| {
        screen_says(app, "take the card off the Folio")
    })
    .await;
    assert!(screen_says(&fixture.harness.app, "close the window"));
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// 10. Esc and showing it again

#[tokio::test(flavor = "multi_thread")]
async fn esc_closes_the_window_the_items_stay_and_folio_shows_them_again() {
    let mut fixture = trait_folio().await;
    fixture.keys("F").await;
    until_drawn(&mut fixture).await;
    assert_eq!(focused(&fixture.harness.app), Some(kinds::FOLIO));
    // move the cursor off the first card: it is kept too
    fixture.keys("h").await;
    let cursor = folio_cursor(&fixture.harness.app);
    let items = folio_paths(&fixture.harness.app);
    let links = folio_links(&fixture.harness.app);
    let slots: Vec<_> = items
        .iter()
        .map(|path| slot_of(&fixture.harness.app, path))
        .collect();

    fixture.keys("<esc>").await;
    settle(&mut fixture, 200).await;
    let app = &fixture.harness.app;
    assert!(folio_screen(app).is_none(), "the window is closed");
    assert!(window_of(app, kinds::FOLIO).is_none());
    assert_eq!(focused(app), Some(kinds::CODEX));
    // the Folio is the session's: nothing went
    assert_eq!(folio_paths(&fixture.harness.app), items);
    assert_eq!(folio_links(&fixture.harness.app), links);
    // and the Index still marks them
    assert!(!marked_text(app).is_empty());

    fixture.keys(":folio<ret>").await;
    until(&mut fixture, "the Folio shown again", |app| {
        folio_screen(app).is_some() && window_of(app, kinds::FOLIO).is_some()
    })
    .await;
    until_drawn(&mut fixture).await;
    let app = &fixture.harness.app;
    assert_eq!(focused(app), Some(kinds::FOLIO));
    assert_eq!(folio_paths(&fixture.harness.app), items);
    assert_eq!(folio_links(&fixture.harness.app), links);
    assert_eq!(folio_cursor(&fixture.harness.app), cursor);
    let again: Vec<_> = items
        .iter()
        .map(|path| slot_of(&fixture.harness.app, path))
        .collect();
    assert_eq!(again, slots);
    assert_drawing_sane(app);
    // beside Codex again
    let codex = window_of(app, kinds::CODEX).expect("Codex");
    let folio = window_of(app, kinds::FOLIO).expect("the Folio");
    assert!(apart(codex, folio));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn f_shows_the_folio_again_after_esc_with_the_same_items() {
    let mut fixture = trait_folio().await;
    let items = folio_paths(&fixture.harness.app);
    fixture.keys("F").await;
    until_drawn(&mut fixture).await;
    fixture.keys("<esc>").await;
    settle(&mut fixture, 200).await;
    assert!(folio_screen(&fixture.harness.app).is_none());
    // `F` in Codex
    fixture.keys("F").await;
    until(&mut fixture, "the Folio shown again", |app| {
        folio_screen(app).is_some()
    })
    .await;
    assert_eq!(folio_paths(&fixture.harness.app), items);
    assert_eq!(folio_links(&fixture.harness.app).len(), 2);
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// smoke

#[tokio::test(flavor = "multi_thread")]
async fn smoke_a_trait_with_its_implementations() {
    let mut fixture = traits_fixture(false, "src/shape.rs").await;
    open_codex(&mut fixture, "src/shape.rs").await;
    until(&mut fixture, "the cursor on the trait", |app| {
        cursor_is(app, "src/shape.rs > Shape")
    })
    .await;
    fixture.keys("I").await;
    until(&mut fixture, "the implementations on the Folio", |app| {
        folio_paths(app).len() >= 3
    })
    .await;
    until(&mut fixture, "the implements lines", |app| {
        folio_links(app)
            .iter()
            .filter(|l| l.contains("implements"))
            .count()
            >= 2
    })
    .await;
    fixture.harness.pump_for(Duration::from_millis(200)).await;
    let app = &fixture.harness.app;
    assert_eq!(
        app.editor.focused_screen().map(|s| s.kind),
        Some(kinds::CODEX),
        "the focus stays in Codex"
    );
    assert!(folio_screen(app).is_some());
    eprintln!(
        "{:?}\n{:?}",
        folio_paths(&fixture.harness.app),
        folio_links(&fixture.harness.app)
    );
    eprintln!("{}", fixture.rows().join("\n"));
    // up to the folder, then the main file
    fixture.keys("h").await;
    cursor_to(&mut fixture, "src/main.rs").await;
    fixture.keys("f").await;
    until(&mut fixture, "main.rs on the Folio", |app| {
        folio_paths(app).contains(&"src/main.rs".to_string())
    })
    .await;
    // into the Folio: F focuses it
    fixture.keys("F").await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    assert_eq!(
        fixture.harness.app.editor.focused_screen().map(|s| s.kind),
        Some(kinds::FOLIO)
    );
    fixture.keys("h").await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    eprintln!("{}", fixture.rows().join("\n"));
    // Esc closes the window, F in Codex shows the same Folio
    fixture.keys("<esc>").await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    assert!(folio_screen(&fixture.harness.app).is_none());
    assert_eq!(folio_paths(&fixture.harness.app).len(), 4);
    fixture.keys("F").await;
    fixture.harness.pump_for(Duration::from_millis(200)).await;
    assert!(folio_screen(&fixture.harness.app).is_some());
    fixture.keys("d").await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    assert_eq!(folio_paths(&fixture.harness.app).len(), 3);
    fixture.keys("<ret>").await;
    fixture.harness.pump_for(Duration::from_millis(200)).await;
    eprintln!("{}", fixture.rows().join("\n"));
    fixture.finish().await;
}
