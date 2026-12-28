//! Codex: the map while it is still being made. Answers (symbols, calls, imports, a package outside
//! the repository) and files created on disk arrive after the layout was made; the screen must draw
//! and move on the map it has, never index past it, and the new nodes must appear once the map
//! catches up. Against the scripted fake server with delays, so that the answers come while keys
//! are being pressed.
//!
//! The big-repository tests (submodules, responsiveness) are in `codex_submodules.rs`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use vortex_codex::model::Model;
use vortex_core::Position;
use vortex_term::application::Application;
use vortex_term::codex::{session, Codex};

use super::codex_facts::{range, Fixture};
use super::codex_list::until;
use super::fake_lsp::Script;
use super::helpers::{hasty, kinds};

pub(super) fn codex_of(app: &Application) -> Option<&Codex> {
    let screen = app.editor.focused_screen()?;
    (screen.kind == kinds::CODEX).then_some(())?;
    screen.state::<Codex>()
}

/// The focus and the cursor of the open Codex, as paths.
pub(super) fn place_of(app: &Application) -> Option<(String, String)> {
    codex_of(app)?.focus_and_cursor(&app.editor)
}

/// A `DocumentSymbol` of a function over the lines `from..=to`.
pub(super) fn symbol(name: &str, from: u32, to: u32) -> Value {
    json!({
        "name": name,
        "kind": 12,
        "range": {"start": {"line": from, "character": 0}, "end": {"line": to, "character": 1}},
        "selectionRange": range(from, 7, 7 + name.len() as u32),
    })
}

/// Whether the model has a package outside the repository called `name`.
fn has_dependency(model: &Model, name: &str) -> bool {
    // an edge into the package or into a part of it (what the repository uses of it)
    model.package(name).is_some_and(|package| {
        model
            .edges()
            .any(|edge| edge.to == package || model.node(edge.to).parent == Some(package))
    })
}

/// Whether the map (the graph the screen draws) has a card for the model's node at `path`.
fn mapped(app: &Application, path: &str) -> bool {
    session::with(&app.editor, |s| {
        let (Some(model), Some(map)) = (s.model.as_ref(), s.map.as_ref()) else {
            return false;
        };
        model
            .find(Path::new(path))
            .is_some_and(|id| map.to_graph.contains_key(&id))
    })
    .unwrap_or(false)
}

/// Whether the Atlas has a card for the package `name`.
fn dependency_mapped(app: &Application, name: &str) -> bool {
    session::with(&app.editor, |s| {
        let (Some(model), Some(drawn)) = (s.model.as_ref(), s.atlas.drawn()) else {
            return false;
        };
        has_dependency(model, name)
            && model.package(name).is_some_and(|package| {
                let ids = &drawn.map.to_graph;
                ids.get(&package)
                    .is_some_and(|&id| drawn.layout().contains(id))
            })
    })
    .unwrap_or(false)
}

/// Whether a path of `focus_and_cursor` (`src/a.rs > f`) is a node of the model: a folder or a
/// file, a function of a file (its file is checked), the repository (empty), or a package.
fn is_a_node(app: &Application, path: &str) -> bool {
    let file = path.split(" > ").next().unwrap_or(path);
    session::with(&app.editor, |s| {
        let Some(model) = s.model.as_ref() else {
            return false;
        };
        file.is_empty() || model.find(Path::new(file)).is_some() || has_dependency(model, file)
    })
    .unwrap_or(false)
}

/// The fixture's place must exist: Codex is open and its focus and cursor are nodes.
fn assert_valid_place(fixture: &Fixture, after: &str) {
    let place = place_of(&fixture.harness.app);
    let Some((focus, cursor)) = place else {
        panic!(
            "Codex has no place after {after}:\n{}",
            fixture.rows().join("\n")
        );
    };
    assert!(
        is_a_node(&fixture.harness.app, &focus) && is_a_node(&fixture.harness.app, &cursor),
        "focus {focus:?} or cursor {cursor:?} is no node after {after}\n{}",
        fixture.rows().join("\n")
    );
}

const LIB: &str =
    "pub fn first() {\n    1;\n}\n\npub fn second() {\n    2;\n}\n\npub fn third() {\n    3;\n}\n";

#[tokio::test(flavor = "multi_thread")]
async fn v_before_the_symbols_arrive_ends_on_the_function_under_the_cursor() {
    // the server holds the symbols back: `V` focuses the file, whose functions don't exist yet
    let script = |_: &Path| {
        Script::new()
            .capabilities(json!({"documentSymbolProvider": true}))
            .document_symbols_closed(
                "src/lib.rs",
                json!([
                    symbol("first", 0, 2),
                    symbol("second", 4, 6),
                    symbol("third", 8, 10)
                ]),
            )
            .delay("textDocument/documentSymbol", 1500)
    };
    let mut fixture = Fixture::start(
        &[("src/lib.rs", LIB)],
        Some(&script),
        "src/lib.rs",
        // in `second`
        Position::new(5, 4),
    )
    .await;
    // the server ready to be asked
    until(&mut fixture, "the server is ready", |app| {
        let mut clients = app.editor.language_servers.iter_clients();
        clients.any(|client| client.settling().is_settled())
    })
    .await;
    let start = Instant::now();
    fixture.keys("V").await;
    let mut waited = false;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let loaded = session::with(&fixture.harness.app.editor, |s| {
            let model = s.model.as_ref()?;
            let file = model.file(&s.root.join("src/lib.rs"))?;
            Some(!model.symbols(file).is_empty())
        })
        .flatten()
        .unwrap_or(false);
        if loaded {
            break;
        }
        waited = true;
        // harmless input while it waits (the tree lines on and off), and frames
        fixture.keys("tt").await;
        assert_valid_place(&fixture, "keys before the symbols");
        assert!(
            Instant::now() < deadline,
            "no symbols:\n{}",
            fixture.rows().join("\n")
        );
    }
    assert!(
        waited,
        "the symbols were there at once: the delay did nothing"
    );
    assert!(start.elapsed() >= Duration::from_millis(400));
    // the cursor goes to the function once they arrive
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        fixture.harness.pump_for(Duration::from_millis(30)).await;
        if place_of(&fixture.harness.app)
            == Some(("src/lib.rs".into(), "src/lib.rs > second".into()))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "{:?}\n{}",
            place_of(&fixture.harness.app),
            fixture.rows().join("\n")
        );
    }
    fixture.finish().await;
}

pub(super) const DEP_LIB: &str = "use serde_like::thing;\n\npub fn first() {\n    thing();\n}\n\npub fn second() {\n    thing();\n}\n";

/// A package outside the repository: `serde_like/src/lib.rs` with a `Cargo.toml` next to the
/// `src` folder, in a folder of its own. The directory is deleted when this is dropped.
pub(super) struct Dependency {
    _dir: tempfile::TempDir,
    pub(super) root: PathBuf,
}

impl Dependency {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path())
            .unwrap()
            .join("serde_like");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"serde_like\"\n",
        )
        .unwrap();
        std::fs::write(root.join("src/lib.rs"), "pub fn thing() {}\n").unwrap();
        Self { _dir: dir, root }
    }
}

/// Codex on `src/lib.rs` of a repository whose functions call into `dep` and whose `use` leads
/// there, the server answering after `delay_ms`; the editor's cursor is in `first`.
pub(super) async fn dependency_fixture(dep: &Dependency, delay_ms: u64) -> Fixture {
    let dep_root = dep.root.clone();
    let script = move |root: &Path| {
        let thing = Fixture::item(&dep_root, "src/lib.rs", "thing", 0, 7, 12);
        let mut script = Script::new()
            .capabilities(json!({"callHierarchyProvider": true, "definitionProvider": true}))
            .definition(
                json!({"uri_suffix": "src/lib.rs", "line": 0}),
                Fixture::location(&dep_root, "src/lib.rs", 0, 7, 12),
            )
            .delay("callHierarchy/outgoingCalls", delay_ms)
            .delay("textDocument/definition", delay_ms);
        for (line, name) in [(2, "first"), (6, "second")] {
            script = script
                .call_item(
                    "src/lib.rs",
                    line,
                    Fixture::item(root, "src/lib.rs", name, line, 7, 7 + name.len() as u32),
                )
                .outgoing_calls_in(
                    name,
                    "src/lib.rs",
                    json!([{"to": thing, "fromRanges": [range(line + 1, 4, 9)]}]),
                );
        }
        script
    };
    let fixture = Fixture::start(
        &[("src/lib.rs", DEP_LIB)],
        Some(&script),
        "src/lib.rs",
        Position::new(3, 4),
    )
    .await;
    fixture
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_into_a_dependency_add_a_node_the_map_places_at_the_next_rebuild() {
    // The crash: an answer revealing a package outside the repository adds a node, the map
    // keeps the layout made without it, and the screen indexed past it (`V` focuses a file,
    // whose functions' calls are asked first: calls into `std` hit it at once).
    let dep = Dependency::new();
    // (the answers come after the map with the symbols was made: the server holds them 600 ms)
    let mut fixture = dependency_fixture(&dep, 600).await;
    // the Atlas (`e`) is the view that asks for calls
    fixture.keys("Ve").await;
    fixture
        .until_model("the package in the model", |model, _| {
            has_dependency(model, "serde_like")
        })
        .await;
    // frames and moves while the map catches up, and after
    for key in ["h", "j", "k", "l", "H", "J", "K", "L", "j", "l"] {
        fixture.keys(key).await;
        fixture.harness.pump_for(Duration::from_millis(40)).await;
        assert_valid_place(&fixture, key);
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    while !dependency_mapped(&fixture.harness.app, "serde_like") {
        fixture.harness.pump_for(Duration::from_millis(30)).await;
        assert!(
            Instant::now() < deadline,
            "never placed:\n{}",
            fixture.rows().join("\n")
        );
    }
    // out to the repository's level: the package is a card there
    fixture.keys("<esc><esc>").await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    let rows = fixture.rows().join("\n");
    assert!(rows.contains("serde_like"), "{rows}");
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn symbols_a_package_and_a_new_file_arrive_while_the_map_is_older() {
    let dep = Dependency::new();
    let mut fixture = dependency_fixture(&dep, 700).await;
    // Codex opens and closes before any answer; a file is made while it is closed; it opens
    // again: the walk finds the file, the answers come later, each after the last map.
    fixture.keys("V").await;
    fixture.keys("V").await;
    std::fs::write(
        fixture.root.join("src/extra.rs"),
        "pub fn extra() {\n    1;\n}\n",
    )
    .unwrap();
    fixture.keys("Ve").await;
    let deadline = Instant::now() + Duration::from_secs(20);
    // frames where the model has something the map has not
    let mut older = 0;
    loop {
        fixture.harness.pump_for(Duration::from_millis(15)).await;
        assert_valid_place(&fixture, "a frame");
        let model_has = session::with(&fixture.harness.app.editor, |s| {
            s.model.as_ref().is_some_and(|model| {
                model.find(Path::new("src/extra.rs")).is_some()
                    || has_dependency(model, "serde_like")
            })
        })
        .unwrap_or(false);
        let done = mapped(&fixture.harness.app, "src/extra.rs")
            && dependency_mapped(&fixture.harness.app, "serde_like");
        if model_has && !done {
            older += 1;
        }
        if done {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the map never caught up:\n{}",
            fixture.rows().join("\n")
        );
    }
    eprintln!("frames drawn on a map older than the model: {older}");
    // the new file is a card in its folder
    fixture.keys("<esc>").await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    assert!(
        fixture.rows().join("\n").contains("extra.rs"),
        "{}",
        fixture.rows().join("\n")
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_and_entering_while_answers_stream_in_never_loses_the_cursor() {
    let dep = Dependency::new();
    let mut fixture = dependency_fixture(&dep, 250).await;
    // (the keys are not to wait for the answers: they come while the keys are pressed)
    hasty(&fixture.harness.app);
    fixture.keys("V").await;
    // every key of the map, a search for each kind of node, and Enter, over and over
    let keys = [
        "h",
        "j",
        "k",
        "l",
        "H",
        "J",
        "K",
        "L",
        "sserde_like<ret>",
        "<ret>",
        "<esc>",
        "slib<ret>",
        "l",
        "<ret>",
        "sfirst<ret>",
        "J",
        "<esc>",
        "<esc>",
        "ssrc<ret>",
        "<ret>",
        "K",
        "h",
        "ssecond<ret>",
        "H",
        "L",
        "<esc>",
        "sthing<ret>",
    ];
    for round in 0..3 {
        for key in keys {
            if codex_of(&fixture.harness.app).is_none() {
                // Enter on a function went to the editor: back to Codex
                fixture.keys("V").await;
            }
            // (not for the server, which stays: the keys come while it answers)
            fixture.harness.app.settle_from_here();
            fixture.keys(key).await;
            fixture.harness.pump_for(Duration::from_millis(20)).await;
            if codex_of(&fixture.harness.app).is_some() {
                assert_valid_place(&fixture, &format!("{key} (round {round})"));
            }
        }
    }
    fixture.finish().await;
}
