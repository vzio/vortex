//! Codex, what stands beside the list: the code of what the cursor is on, opened at a call, moved by
//! `C-d` and the wheel; `u`, `d` and `h`; and what the page says when a server leaves calls out.

use std::path::Path;
use std::time::Duration;

use serde_json::json;
use vortex_codex_layout::sections::SectionKind;
use vortex_core::Position;
use vortex_term::application::Application;

use super::codex_facts::{range, Fixture};
use super::codex_list::{middle_has, sheet_of, until};
use super::codex_streaming::place_of;
use super::fake_lsp::Script;
use super::git_log::screen_rows;

const LIB: &str = "\
/// Starts everything.
/// And waits for it.
pub fn first() {
    let one = 1;
    util::target();
}

pub fn second() {
    util::target();
}

pub fn third() {
    util::target();
}
";
const UTIL: &str = "// What the others share.\n\n/// Does the work.\npub fn target() {}\n";

/// `first`, `second` and `third` (src/lib.rs) call `target` (src/util.rs). The server knows of the
/// first two calls, and tells of them; `lost` says how much of that it leaves out.
pub(super) async fn fixture(lost: impl Fn(Script) -> Script) -> Fixture {
    fixture_on("src/lib.rs", lost).await
}

/// The same with `open` in the editor.
async fn fixture_on(open: &str, lost: impl Fn(Script) -> Script) -> Fixture {
    let script = move |root: &Path| {
        let target = Fixture::item(root, "src/util.rs", "target", 3, 7, 13);
        let mut script = Script::new()
            .capabilities(json!({"callHierarchyProvider": true, "definitionProvider": true}))
            .call_item("src/util.rs", 3, target.clone());
        let mut callers = Vec::new();
        for (line, call, name) in [(2, 4, "first"), (7, 8, "second")] {
            let item = Fixture::item(root, "src/lib.rs", name, line, 7, 7 + name.len() as u32);
            let ranges = json!([range(call, 10, 16)]);
            script = script
                .call_item("src/lib.rs", line, item.clone())
                .outgoing_calls_in(
                    name,
                    "src/lib.rs",
                    json!([{"to": target, "fromRanges": ranges}]),
                )
                .definition(
                    json!({"uri_suffix": "src/lib.rs", "line": call}),
                    Fixture::location(root, "src/util.rs", 3, 7, 13),
                );
            callers.push(json!({"from": item, "fromRanges": ranges}));
        }
        // of the third it isn't told: it knows, when it is asked for that place
        let third = json!({"uri_suffix": "src/lib.rs", "line": 12});
        let place = Fixture::location(root, "src/util.rs", 3, 7, 13);
        lost(
            script
                .incoming_calls_in("target", "src/util.rs", json!(callers))
                .definition(third, place),
        )
    };
    let files = [
        ("src/lib.rs", LIB),
        ("src/util.rs", UTIL),
        ("notes.txt", "Notes.\n"),
    ];
    Fixture::start(&files, Some(&script), open, Position::new(0, 0)).await
}

/// What a server that tells of a file's symbols says of src/lib.rs.
fn lib_symbols() -> serde_json::Value {
    let functions = [("first", 2, 5), ("second", 7, 9), ("third", 11, 13)];
    json!(functions.map(|(name, first, last)| {
        let name_at = range(first, 7, 7 + name.len() as u32);
        let whole = json!({"start": {"line": first, "character": 0},
                           "end": {"line": last, "character": 1}});
        json!({"name": name, "kind": 12, "range": whole, "selectionRange": name_at,
               "children": []})
    }))
}

fn screen(app: &Application) -> String {
    screen_rows(app).join("\n")
}

async fn open(fixture: &mut Fixture, path: &str) {
    let root = fixture.root.clone();
    let command = format!(":codex {}/{path}<ret>", root.display());
    fixture.keys(&command).await;
}

/// The row of the screen that has `text`.
fn row(app: &Application, text: &str) -> String {
    let rows = screen_rows(app);
    let row = rows.iter().find(|row| row.contains(text));
    row.unwrap_or_else(|| panic!("{text}:\n{}", rows.join("\n")))
        .clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_code_of_what_the_cursor_is_on_stands_beside_the_list() {
    let mut fixture = fixture(|script| script).await;
    open(&mut fixture, "src/lib.rs").await;
    until(&mut fixture, "the code of first", |app| {
        screen(app).contains("let one = 1;")
    })
    .await;
    let app = &fixture.harness.app;
    // with the comment over it, its numbers those of the file, and nothing of the next one
    assert!(row(app, "/// Starts everything.").contains(" 1  ///"));
    assert!(row(app, "let one = 1;").contains(" 4      let one"));
    let place = place_of(app).unwrap().1;
    fixture.keys("j").await;
    until(&mut fixture, "the code of another", |app| {
        place_of(app).unwrap().1 != place && !screen(app).contains("let one = 1;")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_says_what_it_is_and_what_it_defines() {
    let mut fixture = fixture(|script| script).await;
    open(&mut fixture, "src").await;
    fixture.keys("gg").await;
    until(&mut fixture, "the page of lib.rs", |app| {
        screen(app).contains("pub fn third() {")
    })
    .await;
    // each by its first line, with the first sentence of its comment
    let text = screen(&fixture.harness.app);
    assert!(text.contains("Starts everything.") && !text.contains("let one"));
    assert!(!text.contains("And waits for it"), "{text}");
    fixture.keys("j").await;
    until(&mut fixture, "the words of util.rs", |app| {
        screen(app).contains("What the others share.")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn u_goes_to_the_callers_opened_at_the_call_and_h_comes_back_at_once() {
    let mut fixture = fixture(|script| script).await;
    open(&mut fixture, "src/util.rs").await;
    until(&mut fixture, "on target", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor == "src/util.rs > target")
    })
    .await;
    let from = place_of(&fixture.harness.app);
    fixture.keys("u").await;
    // the third is asked for by itself, and is one of them
    until(&mut fixture, "the three callers", |app| {
        middle_has(app, SectionKind::Callers, 3)
    })
    .await;
    until(&mut fixture, "a call, marked", |app| {
        screen(app).contains("▌     util::target();")
    })
    .await;
    assert!(!screen(&fixture.harness.app).contains("by name"));
    // into the caller, and out again twice
    fixture.keys("l").await;
    let inside = place_of(&fixture.harness.app).unwrap().0;
    assert!(inside.starts_with("src/lib.rs > "), "{inside}");
    fixture.keys("h").await;
    let (focus, cursor) = place_of(&fixture.harness.app).unwrap();
    assert_eq!((focus.as_str(), cursor), ("src/util.rs > target", inside));
    fixture.keys("h").await;
    assert_eq!(place_of(&fixture.harness.app), from);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_that_the_server_leaves_out_is_said_to_be_there() {
    let mut fixture = fixture(|script| script.leaves_out("src/lib.rs", 12)).await;
    open(&mut fixture, "src/util.rs").await;
    fixture.keys("u").await;
    until(&mut fixture, "the row of the place by name", |app| {
        middle_has(app, SectionKind::Callers, 2)
            && sheet_of(app).contains("+1 by name, unconfirmed")
    })
    .await;
    assert!(!sheet_of(&fixture.harness.app).contains("third"));
    // on it: what it means, and where; then `l` lists it, the code opened at the call
    fixture.keys("ge").await;
    fixture.harness.pump_for(Duration::from_millis(200)).await;
    fixture.keys("ggjj").await;
    until(&mut fixture, "what the row means", |app| {
        screen(app).contains("src/lib.rs:13")
    })
    .await;
    fixture.keys("l").await;
    until(&mut fixture, "the function it is in", |app| {
        middle_has(app, SectionKind::Named, 1) && screen(app).contains("▌     util::target();")
    })
    .await;
    assert!(sheet_of(&fixture.harness.app).contains("third()"));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn no_callers_isn_t_said_while_a_name_is_open() {
    let all = |script: Script| {
        let lines = [4, 8, 12];
        lines
            .into_iter()
            .fold(script, |script, line| script.leaves_out("src/lib.rs", line))
    };
    let mut fixture = fixture(all).await;
    open(&mut fixture, "src/util.rs").await;
    fixture.keys("u").await;
    until(&mut fixture, "the row of the places by name", |app| {
        let text = sheet_of(app);
        assert!(!text.contains("none found"), "{text}");
        text.contains("Callers  none confirmed") && text.contains("+3 by name, unconfirmed")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_function_is_read_to_its_end_and_the_list_stays() {
    let body: String = (0..200).map(|n| format!("    step({n});\n")).collect();
    let text = format!("pub fn long() {{\n{body}}}\n\npub fn next() {{}}\n");
    let files = [("src/lib.rs", text.as_str())];
    let mut fixture = Fixture::start(&files, None, "src/lib.rs", Position::new(0, 0)).await;
    open(&mut fixture, "src/lib.rs").await;
    until(&mut fixture, "its beginning", |app| {
        screen(app).contains("step(0);") && screen(app).contains("more: C-d")
    })
    .await;
    let place = place_of(&fixture.harness.app);
    for _ in 0..30 {
        fixture.keys("<C-d>").await;
    }
    let text = screen(&fixture.harness.app);
    assert!(text.contains("step(199);") && text.contains("the end; C-u"));
    // its first line stays in sight, and the cursor where it is
    assert!(text.contains("  1  pub fn long() {"), "{text}");
    assert_eq!(place_of(&fixture.harness.app), place);
    fixture.keys("<C-u>").await;
    assert!(!screen(&fixture.harness.app).contains("step(199);"));
    // another thing opens at its own beginning
    fixture.keys("j").await;
    until(&mut fixture, "the next one", |app| {
        screen(app).contains("pub fn next() {}")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_through_a_list_asks_the_server_nothing() {
    let mut fixture = fixture(|script| script).await;
    open(&mut fixture, "src/lib.rs").await;
    until(&mut fixture, "the functions", |app| {
        middle_has(app, SectionKind::Symbols, 3)
    })
    .await;
    fixture.harness.pump_for(Duration::from_millis(500)).await;
    let calls = |fixture: &Fixture| {
        let log = fixture.log();
        let methods = [
            "textDocument/prepareCallHierarchy",
            "textDocument/references",
            "textDocument/definition",
            "textDocument/documentSymbol",
        ];
        methods.map(|method| log.count(method))
    };
    let before = calls(&fixture);
    fixture.keys("jjkkjj").await;
    fixture.harness.pump_for(Duration::from_millis(500)).await;
    assert_eq!(calls(&fixture), before);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_cannot_start_leaves_the_places_by_name() {
    let mut fixture = fixture_on("notes.txt", Script::fails).await;
    open(&mut fixture, "src/util.rs").await;
    until(&mut fixture, "on target", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor == "src/util.rs > target")
    })
    .await;
    fixture.keys("u").await;
    until(&mut fixture, "the places by name", |app| {
        middle_has(app, SectionKind::Named, 3)
    })
    .await;
    let text = screen(&fixture.harness.app);
    assert!(text.contains("By name  3"), "{text}");
    assert!(text.contains("server running") && !text.contains("still loading"));
    fixture.finish().await;
}

/// Keys are faster than maps: what the page is of may not be in the drawn one yet.
#[tokio::test(flavor = "multi_thread")]
async fn callers_are_asked_for_however_fast_one_gets_there() {
    let mut fixture = fixture(|script| script).await;
    let root = fixture.root.clone();
    let keys = format!(":open {}/src/util.rs<ret>jjjV", root.display());
    fixture.keys(&keys).await;
    fixture.keys("u").await;
    until(&mut fixture, "the three callers", |app| {
        let text = sheet_of(app);
        assert!(!text.contains("none found"), "{text}");
        middle_has(app, SectionKind::Callers, 3)
    })
    .await;
    fixture.finish().await;
}

/// Some servers list a function's parameters and variables in it: it is a function all the same,
/// and its callers are asked for.
#[tokio::test(flavor = "multi_thread")]
async fn a_function_with_variables_in_it_has_callers() {
    let symbol = |name: &str, kind: u32, line: u32, children: serde_json::Value| {
        let range = range(line, 7, 7 + name.len() as u32);
        json!({"name": name, "kind": kind, "range": range, "selectionRange": range,
               "children": children})
    };
    let inner = symbol("work", 13, 3, json!([]));
    let target = symbol("target", 12, 3, json!([inner]));
    let mut fixture = fixture(move |script| {
        script
            .capabilities(json!({
                "callHierarchyProvider": true,
                "definitionProvider": true,
                "documentSymbolProvider": true,
            }))
            .document_symbols("src/util.rs", json!([target]))
            .document_symbols("src/lib.rs", lib_symbols())
    })
    .await;
    let root = fixture.root.clone();
    let keys = format!(":open {}/src/util.rs<ret>jjjVu", root.display());
    fixture.keys(&keys).await;
    until(&mut fixture, "the three callers", |app| {
        let text = sheet_of(app);
        assert!(!text.contains("none found"), "{text}");
        assert!(!text.contains("Members"), "{text}");
        middle_has(app, SectionKind::Callers, 3)
    })
    .await;
    fixture.finish().await;
}

/// `target` as its server nests it once it has loaded, in a type that the syntax doesn't tell of.
fn nested_later(script: Script) -> Script {
    let symbol = |name: &str, kind: u32, lines: (u32, u32), children: serde_json::Value| {
        let name_at = range(lines.0, 7, 7 + name.len() as u32);
        let whole = json!({"start": {"line": lines.0, "character": 0},
                           "end": {"line": lines.1, "character": 20}});
        json!({"name": name, "kind": kind, "range": whole, "selectionRange": name_at,
               "children": children})
    };
    let target = symbol("target", 6, (3, 3), json!([]));
    script
        .capabilities(json!({
            "callHierarchyProvider": true,
            "definitionProvider": true,
            "documentSymbolProvider": true,
        }))
        .document_symbols_closed(
            "src/util.rs",
            json!([symbol("Holder", 5, (2, 3), json!([target]))]),
        )
        .document_symbols_closed("src/lib.rs", lib_symbols())
        .loading(1500)
}

/// Whether the cursor or the page is on what is called `name`.
fn is_on(app: &Application, name: &str) -> bool {
    place_of(app).is_some_and(|(focus, cursor)| focus.ends_with(name) || cursor.ends_with(name))
}

#[tokio::test(flavor = "multi_thread")]
async fn the_cursor_stays_on_its_function_when_the_server_nests_it() {
    let mut fixture = fixture(nested_later).await;
    let root = fixture.root.clone();
    let keys = format!(":open {}/src/util.rs<ret>jjjV", root.display());
    fixture.keys(&keys).await;
    until(&mut fixture, "on target", |app| is_on(app, "target")).await;
    until(&mut fixture, "nested", |app| {
        let on = place_of(app);
        assert!(is_on(app, "target"), "{on:?}");
        on.unwrap().1.ends_with("Holder > target")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_page_stays_when_the_server_tells_it_again() {
    let mut fixture = fixture(nested_later).await;
    let root = fixture.root.clone();
    let keys = format!(":open {}/src/util.rs<ret>jjjVu", root.display());
    fixture.keys(&keys).await;
    // `u` came before the function was known; its callers, before and after the server loaded
    until(&mut fixture, "on the first caller", |app| {
        place_of(app).is_some_and(|(focus, cursor)| {
            focus.ends_with("Holder > target") && cursor.starts_with("src/lib.rs")
        }) && middle_has(app, SectionKind::Callers, 3)
    })
    .await;
    fixture.finish().await;
}

/// The imports of a file are often known before what it defines, which comes first all the same.
#[tokio::test(flavor = "multi_thread")]
async fn the_cursor_waits_for_what_a_file_defines() {
    let mut fixture = fixture(|script| script.delay("textDocument/documentSymbol", 400)).await;
    open(&mut fixture, "src/lib.rs").await;
    until(&mut fixture, "on what it defines", |app| {
        let (_, cursor) = place_of(app).unwrap();
        assert!(!cursor.starts_with("src/util.rs"), "{cursor}");
        cursor.starts_with("src/lib.rs > ")
    })
    .await;
    fixture.finish().await;
}
