//! Codex, the page of a function: its steps in rows, how they unfold and fold, where its calls
//! lead, when its callers call it, and what it says without a server's word.

use std::path::Path;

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
use crate::pool::open as open_pool;

pub fn serve(limit: usize) -> Result<(), Error> {
    if limit == 0 {
        log::warn!(\"nothing to do\");
        return Err(Error::Limit);
    }
    let pool = open_pool(limit);
    for peer in pool.peers() {
        if peer.is_ready() {
            greet(peer);
        }
    }
    Ok(())
}

fn greet(peer: &Peer) {
    if peer.is_new() {
        peer.name();
        peer.write(\"hello\");
    } else {
        peer.name();
        peer.write(\"again\");
    }
}
";
const POOL: &str = "\
pub fn open(limit: usize) -> Pool {
    Pool::with(limit)
}
";
const OTHER: &str = "\
fn greet(name: &str) {
    println!(\"{name}\");
}

pub fn main() {
    greet(\"all\");
}
";

/// `serve` calls `open` of src/pool.rs, by another name, and `greet`. The server tells of both
/// calls when it is asked for each, and of no caller.
pub(super) fn script(root: &Path) -> Script {
    let at = |line: u32| json!({"uri_suffix": "src/lib.rs", "line": line});
    let item = |file: &str, name: &str, line: u32, from: u32| {
        Fixture::item(root, file, name, line, from, from + name.len() as u32)
    };
    let serve = item("src/lib.rs", "serve", 2, 7);
    let calls = json!([{"from": serve, "fromRanges": [range(10, 12, 17)]}]);
    Script::new()
        .capabilities(json!({"callHierarchyProvider": true, "definitionProvider": true}))
        .call_item("src/lib.rs", 2, serve.clone())
        .call_item("src/lib.rs", 16, item("src/lib.rs", "greet", 16, 3))
        .call_item("src/pool.rs", 0, item("src/pool.rs", "open", 0, 7))
        .incoming_calls_in("greet", "src/lib.rs", calls)
        .definition(at(7), Fixture::location(root, "src/pool.rs", 0, 7, 11))
        .definition(at(10), Fixture::location(root, "src/lib.rs", 16, 3, 8))
}

pub(super) async fn fixture(script: Option<&dyn Fn(&Path) -> Script>) -> Fixture {
    let files = [
        ("src/lib.rs", LIB),
        ("src/pool.rs", POOL),
        ("src/other.rs", OTHER),
        ("src/tool.lua", "function run()\n  walk()\nend\n"),
    ];
    Fixture::start(&files, script, "src/lib.rs", Position::new(0, 0)).await
}

/// On the page of what is called `name`, a function of `path`.
async fn page(fixture: &mut Fixture, path: &str, name: &str) {
    let root = fixture.root.clone();
    let command = format!(":codex {}/{path}<ret>", root.display());
    fixture.keys(&command).await;
    let cursor = format!("{path} > {name}");
    until(fixture, "the functions of the file", |app| {
        middle_has(app, SectionKind::Symbols, 2) || middle_has(app, SectionKind::Symbols, 1)
    })
    .await;
    for _ in 0..4 {
        if place_of(&fixture.harness.app).unwrap().1 == cursor {
            break;
        }
        fixture.keys("j").await;
    }
    fixture.keys("l").await;
    until(fixture, "its page", |app| {
        place_of(app).unwrap().0 == cursor
    })
    .await;
}

/// The rows of the list from `What it does` to the next section, without their numbers.
fn steps(app: &Application) -> Vec<String> {
    let sheet = sheet_of(app);
    let mut rows = Vec::new();
    let lines = sheet
        .lines()
        .skip_while(|row| !row.contains("What it does"));
    for row in lines.skip(1) {
        // (the list has the first 60 columns)
        let row: String = row.chars().take(60).collect();
        let row = row.trim_end();
        let row = row
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .trim_end();
        if row.is_empty() {
            break;
        }
        rows.push(row.to_string());
    }
    rows
}

fn screen(app: &Application) -> String {
    screen_rows(app).join("\n")
}

const CLOSED: [&str; 4] = [
    "▸ if limit == 0 → log::warn!, return Err(Error::Limit)",
    "▸ let pool = open_pool(limit)",
    "▸ for peer in pool.peers() → maybe greet  +2",
    "  → Ok(())",
];

pub(super) async fn serve(fixture: &mut Fixture) {
    page(fixture, "src/lib.rs", "serve").await;
    until(fixture, "what it does", |app| {
        steps(app).iter().any(|row| row.contains("▸ let pool"))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_function_is_told_step_by_step_and_unfolds_where_it_stands() {
    let mut fixture = fixture(Some(&script)).await;
    serve(&mut fixture).await;
    // the page begins with something to read in it: what is closed is closed by `z`
    fixture.keys("z").await;
    if steps(&fixture.harness.app) != CLOSED {
        fixture.keys("z").await;
    }
    assert_eq!(steps(&fixture.harness.app), CLOSED);
    // the code beside is where the row is from
    fixture.keys("gg").await;
    until(&mut fixture, "the line of the first row", |app| {
        screen(app).contains("▌     if limit == 0 {")
    })
    .await;
    fixture.keys("l").await;
    let rows = steps(&fixture.harness.app);
    assert_eq!(rows[0], "▾ if limit == 0");
    assert_eq!(rows[1], "    log::warn!(\"nothing to do\")");
    assert_eq!(rows[2], "    return Err(Error::Limit)");
    assert_eq!(rows[3..], CLOSED[1..]);
    // `h` in it folds it, the cursor on it, and only then goes back
    fixture.keys("jh").await;
    assert_eq!(steps(&fixture.harness.app), CLOSED);
    fixture.keys("h").await;
    let place = place_of(&fixture.harness.app).unwrap();
    assert_eq!(place.0, "src/lib.rs");
    // `Esc` goes back whatever is unfolded, and the page stays as it was left
    fixture.keys("lz<esc>").await;
    assert_eq!(place_of(&fixture.harness.app).unwrap().0, "src/lib.rs");
    fixture.keys("l").await;
    assert!(steps(&fixture.harness.app).len() > CLOSED.len());
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_opens_in_place_and_d_goes_to_its_page() {
    let mut fixture = fixture(Some(&script)).await;
    serve(&mut fixture).await;
    let to_pool = |app: &Application| screen(app).contains("▌     let pool = open_pool(limit);");
    fixture.keys("gg").await;
    for _ in 0..12 {
        if to_pool(&fixture.harness.app) {
            break;
        }
        fixture.keys("j").await;
    }
    assert!(to_pool(&fixture.harness.app));
    // called by a name that only this file has for it
    fixture.keys("l").await;
    until(&mut fixture, "what `open` does", |app| {
        steps(app)
            .iter()
            .any(|row| row.contains("Pool::with(limit)"))
    })
    .await;
    fixture.keys("j").await;
    until(&mut fixture, "its code", |app| {
        screen(app).contains("▌     Pool::with(limit)")
    })
    .await;
    // out of it again, then to its page, and back
    fixture.keys("h").await;
    let rows = steps(&fixture.harness.app);
    assert!(
        !rows.iter().any(|row| row.contains("Pool::with")),
        "{rows:?}"
    );
    fixture.keys("d").await;
    until(&mut fixture, "the page of `open`", |app| {
        place_of(app).unwrap().0 == "src/pool.rs > open"
    })
    .await;
    // its caller is one by the name that it gave to it, asked for by itself
    until(&mut fixture, "that `serve` calls it", |app| {
        sheet_of(app).contains("▸ Called at 1 place  by serve")
    })
    .await;
    fixture.keys("<esc>").await;
    assert_eq!(
        place_of(&fixture.harness.app).unwrap().0,
        "src/lib.rs > serve"
    );
    assert!(to_pool(&fixture.harness.app));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_callers_say_when_they_call() {
    let mut fixture = fixture(Some(&script)).await;
    page(&mut fixture, "src/lib.rs", "greet").await;
    until(&mut fixture, "its caller", |app| {
        sheet_of(app).contains("▸ Called at 1 place  by serve")
    })
    .await;
    // both ways of a decision, each with its condition
    let rows = steps(&fixture.harness.app);
    assert!(rows[0].contains("if peer.is_new()"), "{rows:?}");
    assert!(rows.iter().any(|row| row.contains("else")), "{rows:?}");
    fixture.keys("ggl").await;
    until(&mut fixture, "the caller with its way", |app| {
        middle_has(app, SectionKind::Callers, 1)
            && sheet_of(app).contains("if peer.is_ready(), for peer in pool")
    })
    .await;
    // `h` closes the row that `l` opened
    fixture.keys("h").await;
    assert!(sheet_of(&fixture.harness.app).contains("▸ Called at 1 place"));
    assert_eq!(
        place_of(&fixture.harness.app).unwrap().0,
        "src/lib.rs > greet"
    );
    fixture.finish().await;
}

/// gopls names a method with its type, and jdtls with what it takes.
#[tokio::test(flavor = "multi_thread")]
async fn a_caller_says_its_way_to_a_function_that_the_server_names_with_its_type() {
    let symbol = |name: &str, line: u32, from: u32, last: u32| {
        json!({
            "name": name, "kind": 12, "children": [],
            "range": {
                "start": {"line": line, "character": 0}, "end": {"line": last, "character": 1}
            },
            "selectionRange": range(line, from, from + 5),
        })
    };
    let script = move |root: &Path| {
        let greet = symbol("(*Peer).greet", 16, 3, 24);
        script(root)
            .capabilities(json!({
                "callHierarchyProvider": true,
                "definitionProvider": true,
                "documentSymbolProvider": true,
            }))
            .document_symbols_closed("src/lib.rs", json!([symbol("serve", 2, 7, 14), greet]))
    };
    let mut fixture = fixture(Some(&script)).await;
    page(&mut fixture, "src/lib.rs", "(*Peer).greet").await;
    until(&mut fixture, "its caller", |app| {
        sheet_of(app).contains("▸ Called at 1 place  by serve")
    })
    .await;
    fixture.keys("ggl").await;
    until(&mut fixture, "the caller with its way", |app| {
        sheet_of(app).contains("if peer.is_ready(), for peer in pool")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_that_the_server_leaves_out_is_known_by_its_name_only() {
    let lost = |root: &Path| script(root).leaves_out("src/lib.rs", 10);
    let mut fixture = fixture(Some(&lost)).await;
    serve(&mut fixture).await;
    fixture.keys("zz").await;
    let rows = steps(&fixture.harness.app);
    if !rows.iter().any(|row| row.contains("greet(peer)")) {
        fixture.keys("z").await;
    }
    let rows = steps(&fixture.harness.app);
    // the sign of a name isn't the one of what is confirmed, without a color too
    assert!(
        rows.iter()
            .any(|row| row.ends_with("▹ if peer.is_ready() → greet(peer)")),
        "{rows:#?}"
    );
    assert!(
        rows.iter().any(|row| row.contains("▸ let pool")),
        "{rows:#?}"
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_server_a_function_is_told_and_its_calls_are_names() {
    let mut fixture = fixture(None).await;
    page(&mut fixture, "src/lib.rs", "serve").await;
    until(&mut fixture, "the calls by name", |app| {
        steps(app).iter().any(|row| row.contains("▹ let pool"))
    })
    .await;
    let sheet = sheet_of(&fixture.harness.app);
    assert!(sheet.contains("by name only: "), "{sheet}");
    // two functions have the name `greet`: both are shown, by name
    if !steps(&fixture.harness.app)
        .iter()
        .any(|row| row.contains("greet(peer)"))
    {
        fixture.keys("z").await;
    }
    fixture.keys("gg").await;
    for _ in 0..16 {
        if screen(&fixture.harness.app).contains("▌         if peer.is_ready() {") {
            break;
        }
        fixture.keys("j").await;
    }
    fixture.keys("l").await;
    until(&mut fixture, "both", |app| {
        let rows = steps(app);
        let has = |text: &str| rows.iter().any(|row| row.contains(text));
        has("println!") && has("peer.is_new()") && has("by name")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_language_that_tells_no_steps_has_callees() {
    let mut fixture = fixture(None).await;
    page(&mut fixture, "src/tool.lua", "run").await;
    let sheet = sheet_of(&fixture.harness.app);
    assert!(sheet.contains("Callees"), "{sheet}");
    assert!(!sheet.contains("What it does"), "{sheet}");
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_in_a_buffer_is_told() {
    let mut fixture = fixture(Some(&script)).await;
    serve(&mut fixture).await;
    let root = fixture.root.clone();
    let edit = format!(
        ":open {}/src/lib.rs<ret>8Go    begin();<esc>",
        root.display()
    );
    fixture.keys(&edit).await;
    page(&mut fixture, "src/lib.rs", "serve").await;
    until(&mut fixture, "the new step", |app| {
        steps(app).iter().any(|row| row.ends_with("begin()"))
    })
    .await;
    fixture.finish().await;
}
