//! Codex (this fork): the facts a language server gives it, against the scripted fake server
//! (`tests/fake_lsp/main.rs`): imports resolved by `textDocument/definition` and lifted to
//! folders, calls function by function (the one under the cursor first), visibility, the
//! `possibly incomplete` mark, an edit dropping a file's edges, and a repository with no server
//! (the tags query only). Also `vx --codex <dir>`.
//!
//! Each test makes its own repository (with a `.git`), makes `rust` use the fake server, and
//! waits on the model with a deadline: never a fixed sleep alone.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use vortex_codex::model::{EdgeKind, Incomplete, Load, Model, NodeId, NodeKind};
use vortex_core::Position;
use vortex_term::codex::session;
use vortex_view::screen::ScreenKind;

use super::codex::{codex, open_at, place, repo};
use super::debug::harness::Harness;
use super::fake_lsp::{fake_languages_toml, Log, Script};
use super::git_log::{screen_rows, Session};
use super::helpers::{test_config, test_syntax_loader, AppBuilder};

const DEADLINE: Duration = Duration::from_secs(20);

pub(super) fn range(line: u32, from: u32, to: u32) -> Value {
    json!({"start": {"line": line, "character": from}, "end": {"line": line, "character": to}})
}

pub(super) struct Fixture {
    pub(super) root: PathBuf,
    pub(super) aux: tempfile::TempDir,
    _dir: tempfile::TempDir,
    pub(super) harness: Harness,
}

impl Fixture {
    pub(super) fn uri(root: &Path, relative: &str) -> String {
        format!("file://{}", root.join(relative).display())
    }

    /// A `Location` in a file.
    pub(super) fn location(root: &Path, relative: &str, line: u32, from: u32, to: u32) -> Value {
        json!({"uri": Self::uri(root, relative), "range": range(line, from, to)})
    }

    /// A `CallHierarchyItem` for the function `name` at `line`, columns `from..to`.
    pub(super) fn item(
        root: &Path,
        relative: &str,
        name: &str,
        line: u32,
        from: u32,
        to: u32,
    ) -> Value {
        json!({
            "name": name,
            "kind": 12,
            "uri": Self::uri(root, relative),
            "range": range(line, 0, 40),
            "selectionRange": range(line, from, to),
        })
    }

    /// Makes the repository (the files, relative paths) and starts the editor on `open`, the
    /// cursor at `at`. `script` is given the canonical root; `None` is no server for rust.
    pub(super) async fn start(
        files: &[(&str, &str)],
        script: Option<&dyn Fn(&Path) -> Script>,
        open: &str,
        at: Position,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        for (path, text) in files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let aux = tempfile::tempdir().unwrap();
        let mut config = test_config();
        let loader = match script {
            Some(script) => {
                config.editor.lsp.enable = true;
                let path = script(&root).write(aux.path());
                test_syntax_loader(Some(fake_languages_toml(&path, "rust")))
            }
            None => test_syntax_loader(None),
        };
        let builder = AppBuilder::new()
            .with_config(config)
            .with_lang_loader(loader)
            .with_file(root.join(open), Some(at));
        let mut harness = Harness::new(builder).unwrap();
        if script.is_some() {
            harness
                .until("the fake server is initialized and attached", |app| {
                    app.editor
                        .language_servers
                        .iter_clients()
                        .any(|client| client.is_initialized())
                        && vortex_view::doc!(app.editor)
                            .language_servers()
                            .next()
                            .is_some()
                })
                .await;
        }
        Self {
            root,
            aux,
            _dir: dir,
            harness,
        }
    }

    pub(super) fn log(&self) -> Log {
        Log::load(&Script::log_path(self.aux.path()))
    }

    pub(super) fn rows(&self) -> Vec<String> {
        screen_rows(&self.harness.app)
    }

    /// Pumps the editor until `check` holds of the model (and the session).
    pub(super) async fn until_model(&mut self, what: &str, check: impl Fn(&Model, &Path) -> bool) {
        let start = Instant::now();
        loop {
            let root = self.root.clone();
            let done = session::with(|s| s.model.as_ref().is_some_and(|m| check(m, &root)));
            if done == Some(true) {
                return;
            }
            assert!(
                start.elapsed() < DEADLINE,
                "timed out waiting for: {what}\nedges: {:#?}\nrows: {:#?}\nrequests: {:#?}",
                self.edges(),
                self.rows(),
                self.requests(),
            );
            self.harness.step(Duration::from_millis(50)).await;
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// The model's edges as `kind from -> to`.
    pub(super) fn edges(&self) -> Vec<String> {
        session::with(|s| {
            let model = s.model.as_ref()?;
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
                    .collect(),
            )
        })
        .flatten()
        .unwrap_or_default()
    }

    /// The requests the server got, as `method line`.
    pub(super) fn requests(&self) -> Vec<String> {
        self.log()
            .0
            .iter()
            .filter_map(|line| line.get("message"))
            .filter(|m| m.get("id").is_some() && m["method"] != "initialize")
            .filter_map(|m| {
                let method = m["method"].as_str()?;
                let line = m["params"]["position"]["line"].clone();
                let uri = m["params"]["textDocument"]["uri"]
                    .as_str()
                    .or(m["params"]["item"]["uri"].as_str())
                    .unwrap_or("");
                Some(format!("{method} {uri} {line}"))
            })
            .collect()
    }

    pub(super) async fn keys(&mut self, keys: &str) {
        self.harness.keys(keys).await.unwrap();
    }

    pub(super) async fn finish(self) {
        self.harness.finish().await.unwrap();
    }
}

/// `src/a.rs` or `src/a.rs > Type > method`.
pub(super) fn describe(model: &Model, id: NodeId) -> String {
    let file = model.file_of(id).unwrap_or(id);
    let mut text = model.path(file).display().to_string();
    if let Some(symbol) = model.symbol_path(id) {
        text.push_str(" > ");
        text.push_str(&symbol);
    }
    text
}

/// The node of a file, or of a function of it.
pub(super) fn node(
    model: &Model,
    root: &Path,
    file: &str,
    function: Option<&str>,
) -> Option<NodeId> {
    let file = model.file(&root.join(file))?;
    match function {
        None => Some(file),
        Some(function) => model
            .symbols(file)
            .into_iter()
            .find(|&id| model.symbol_path(id).as_deref() == Some(function)),
    }
}

fn imports_ready(model: &Model, root: &Path, file: &str) -> bool {
    model
        .file(&root.join(file))
        .and_then(|id| model.state(id))
        .is_some_and(|state| matches!(state.imports, Load::Ready { .. }))
}

fn has_edge(model: &Model, kind: EdgeKind, from: NodeId, to_file: NodeId) -> bool {
    model.edges().any(|edge| {
        edge.kind == kind && edge.from == from && model.file_of(edge.to) == Some(to_file)
    })
}

const ONE: &str = "use crate::b::two;\n\npub fn one() {}\n";
const TWO: &str = "pub fn two() {}\n";

fn imports_script(root: &Path) -> Script {
    Script::new()
        .capabilities(json!({"definitionProvider": true}))
        .definition(
            json!({"uri_suffix": "src/a/one.rs", "line": 0}),
            Fixture::location(root, "src/b/two.rs", 0, 7, 10),
        )
}

#[tokio::test(flavor = "multi_thread")]
async fn imports_stream_in_and_are_lifted_to_folders() {
    let script = imports_script;
    let mut fixture = Fixture::start(
        &[("src/a/one.rs", ONE), ("src/b/two.rs", TWO)],
        Some(&script),
        "src/a/one.rs",
        Position::new(0, 0),
    )
    .await;
    fixture.keys("V").await;
    fixture
        .until_model("an import edge from one.rs to two.rs", |model, root| {
            let (Some(one), Some(two)) = (
                node(model, root, "src/a/one.rs", None),
                node(model, root, "src/b/two.rs", None),
            ) else {
                return false;
            };
            has_edge(model, EdgeKind::Imports, one, two)
        })
        .await;

    // the facts of the folders: edges crossing their subtrees
    session::with(|s| {
        let model = s.model.as_ref().unwrap();
        let (graph, ids) = model.graph();
        let facts = vortex_codex_layout::Facts::new(&graph);
        let folder = |path: &str| ids[&model.find(Path::new(path)).unwrap()];
        assert_eq!(facts.imports(folder("src/a")), (0, 1));
        assert_eq!(facts.imports(folder("src/b")), (1, 0));
        // both ends are under `src`: the edge doesn't leave it
        assert_eq!(facts.imports(folder("src")), (0, 0));
    })
    .unwrap();
    fixture.finish().await;
}

const LIB: &str = "pub fn first() {\n    util::target();\n}\n\npub fn second() {\n    util::target();\n}\n\npub fn third() {\n    util::target();\n}\n";
const UTIL: &str = "pub fn target() {}\n";

/// Codex open on `src/lib.rs` (three functions calling `util::target`), the editor's cursor in
/// the last one; waits until the call of the last function arrived.
async fn calls_fixture() -> Fixture {
    let script = |root: &Path| {
        let mut script = Script::new()
            .capabilities(json!({"callHierarchyProvider": true}))
            .call_item(
                "src/util.rs",
                0,
                Fixture::item(root, "src/util.rs", "target", 0, 7, 13),
            );
        for (line, name) in [(0, "first"), (4, "second"), (8, "third")] {
            script = script.call_item(
                "src/lib.rs",
                line,
                Fixture::item(root, "src/lib.rs", name, line, 7, 7 + name.len() as u32),
            );
        }
        script.outgoing_calls_in(
            "third",
            "src/lib.rs",
            json!([{
                "to": Fixture::item(root, "src/util.rs", "target", 0, 7, 13),
                "fromRanges": [range(9, 4, 10)],
            }]),
        )
    };
    let mut fixture = Fixture::start(
        &[("src/lib.rs", LIB), ("src/util.rs", UTIL)],
        Some(&script),
        "src/lib.rs",
        Position::new(9, 4),
    )
    .await;
    fixture.keys("V").await;
    fixture
        .until_model("a call edge from third", |model, root| {
            let (Some(third), Some(util)) = (
                node(model, root, "src/lib.rs", Some("third")),
                node(model, root, "src/util.rs", None),
            ) else {
                return false;
            };
            has_edge(model, EdgeKind::Calls, third, util)
        })
        .await;
    fixture
}

/// The lines of the `prepareCallHierarchy` requests, in order.
fn prepared_lines(fixture: &Fixture) -> Vec<u64> {
    fixture
        .log()
        .requests("textDocument/prepareCallHierarchy")
        .iter()
        .filter_map(|params| params["position"]["line"].as_u64())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_stream_in_function_by_function() {
    let fixture = calls_fixture().await;
    // one request per function, none twice
    let mut lines = prepared_lines(&fixture);
    lines.sort_unstable();
    assert_eq!(lines, [0, 4, 8], "{:#?}", fixture.requests());
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_stream_in_nearest_first() {
    let fixture = calls_fixture().await;
    assert_eq!(
        prepared_lines(&fixture).first(),
        Some(&8),
        "the first call hierarchy request is for the function under the cursor: {:#?}",
        fixture.requests()
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn public_functions_are_marked() {
    let lib = "pub fn shown() {}\n\nfn hidden() {}\n";
    let script = |_: &Path| {
        let symbol = |name: &str, line: u32, from: u32| {
            json!({
                "name": name,
                "kind": 12,
                "range": range(line, 0, 17),
                "selectionRange": range(line, from, from + name.len() as u32),
            })
        };
        Script::new()
            .capabilities(json!({"documentSymbolProvider": true}))
            .document_symbols_closed(
                "src/lib.rs",
                json!([symbol("shown", 0, 7), symbol("hidden", 2, 3)]),
            )
    };
    let mut fixture = Fixture::start(
        &[("src/lib.rs", lib)],
        Some(&script),
        "src/lib.rs",
        Position::new(0, 0),
    )
    .await;
    fixture.keys("V").await;
    fixture
        .until_model("the symbols of lib.rs", |model, root| {
            node(model, root, "src/lib.rs", Some("hidden")).is_some()
        })
        .await;
    let root = fixture.root.clone();
    session::with(|s| {
        let model = s.model.as_ref().unwrap();
        let public = |name: &str| {
            model
                .node(node(model, &root, "src/lib.rs", Some(name)).unwrap())
                .public
        };
        assert_eq!(public("shown"), Some(true));
        assert_eq!(public("hidden"), Some(false));
        let (graph, ids) = model.graph();
        let facts = vortex_codex_layout::Facts::new(&graph);
        let file = ids[&node(model, &root, "src/lib.rs", None).unwrap()];
        let lines = vortex_codex_layout::cards::contents(&graph, &facts, file);
        assert!(lines.contains(&"fn shown".to_string()), "{lines:?}");
        assert!(!lines.contains(&"fn hidden".to_string()), "{lines:?}");
    })
    .unwrap();
    fixture.finish().await;
}

/// `lib` has `twice` (two call sites) first; `resolved` is the server's outgoing calls of it.
async fn incomplete_fixture(lib: &'static str, resolved: bool) -> Fixture {
    let script = move |root: &Path| {
        let script = Script::new()
            .capabilities(json!({"callHierarchyProvider": true}))
            .call_item(
                "src/lib.rs",
                0,
                Fixture::item(root, "src/lib.rs", "twice", 0, 3, 8),
            );
        if resolved {
            script.outgoing_calls(
                "twice",
                json!([{
                    "to": Fixture::item(root, "src/lib.rs", "helper", 5, 3, 9),
                    "fromRanges": [range(1, 4, 10)],
                }]),
            )
        } else {
            script.outgoing_calls("twice", json!([]))
        }
    };
    let mut fixture = Fixture::start(
        &[("src/lib.rs", lib)],
        Some(&script),
        "src/lib.rs",
        Position::new(1, 4),
    )
    .await;
    fixture.keys("V").await;
    fixture
        .until_model("the calls of twice asked", |model, root| {
            node(model, root, "src/lib.rs", Some("twice")).is_some_and(|id| model.calls_known(id))
        })
        .await;
    fixture
}

async fn assert_incomplete_with_two_sites(mut fixture: Fixture) {
    let root = fixture.root.clone();
    session::with(|s| {
        let model = s.model.as_ref().unwrap();
        let twice = node(model, &root, "src/lib.rs", Some("twice")).unwrap();
        assert_eq!(
            model.node(twice).incomplete,
            Some(Incomplete::Unresolved { sites: 2 })
        );
    })
    .unwrap();
    // the cursor is on it: the info line says so
    let start = Instant::now();
    while !fixture
        .rows()
        .iter()
        .any(|row| row.contains("possibly incomplete (2 sites)"))
    {
        assert!(
            start.elapsed() < DEADLINE,
            "no info line: {:#?}",
            fixture.rows()
        );
        fixture.harness.step(Duration::from_millis(50)).await;
    }
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unresolved_call_sites_mark_the_function_incomplete() {
    let lib = "fn twice() {\n    helper();\n    helper();\n}\n\nfn helper() {}\n";
    assert_incomplete_with_two_sites(incomplete_fixture(lib, false).await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn call_sites_the_server_did_not_resolve_mark_the_function_incomplete() {
    // three call sites, the server resolves one of them: two sites are missing
    let lib = "fn twice() {\n    helper();\n    helper();\n    helper();\n}\n\nfn helper() {}\n";
    assert_incomplete_with_two_sites(incomplete_fixture(lib, true).await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_drops_the_file_edges_and_asks_again() {
    let script = imports_script;
    let mut fixture = Fixture::start(
        &[("src/a/one.rs", ONE), ("src/b/two.rs", TWO)],
        Some(&script),
        "src/a/one.rs",
        Position::new(0, 0),
    )
    .await;
    fixture.keys("V").await;
    fixture
        .until_model("the import edge", |model, root| {
            let (Some(one), Some(two)) = (
                node(model, root, "src/a/one.rs", None),
                node(model, root, "src/b/two.rs", None),
            ) else {
                return false;
            };
            has_edge(model, EdgeKind::Imports, one, two)
                && imports_ready(model, root, "src/a/one.rs")
        })
        .await;
    let root = fixture.root.clone();
    let generation = |root: &Path| {
        session::with(|s| {
            let model = s.model.as_ref()?;
            Some(
                model
                    .state(model.file(&root.join("src/a/one.rs"))?)?
                    .generation,
            )
        })
        .flatten()
        .unwrap()
    };
    let before = generation(&root);

    // close Codex, delete the `use` line in the editor, open Codex again
    fixture.keys("V").await;
    assert_eq!(session::with(|s| s.is_running()), Some(false));
    fixture.keys("xd").await;
    fixture.keys("V").await;
    fixture
        .until_model("the imports of one.rs asked again", |model, root| {
            let Some(one) = model.file(&root.join("src/a/one.rs")) else {
                return false;
            };
            model.state(one).is_some_and(|state| {
                state.generation > 0 && matches!(state.imports, Load::Ready { .. })
            })
        })
        .await;
    assert!(generation(&root) > before);
    assert_eq!(
        fixture
            .edges()
            .into_iter()
            .filter(|edge| edge.starts_with("Imports"))
            .collect::<Vec<_>>(),
        Vec::<String>::new()
    );
    // and they don't come back later
    fixture.harness.pump_for(Duration::from_millis(300)).await;
    assert!(fixture
        .edges()
        .iter()
        .all(|edge| !edge.starts_with("Imports")));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn no_server_means_tags_only() {
    let one = "pub fn alpha() {\n    beta();\n}\n\npub fn beta() {}\n";
    let two = "use crate::one::alpha;\n\npub fn gamma() {\n    alpha();\n}\n";
    let mut fixture = Fixture::start(
        &[("src/one.rs", one), ("src/two.rs", two)],
        None,
        "src/one.rs",
        Position::new(0, 0),
    )
    .await;
    fixture.keys("V").await;
    fixture
        .until_model("the functions of both files", |model, root| {
            node(model, root, "src/one.rs", Some("beta")).is_some()
                && node(model, root, "src/two.rs", Some("gamma")).is_some()
        })
        .await;
    fixture.harness.pump_for(Duration::from_millis(300)).await;
    assert_eq!(fixture.edges(), Vec::<String>::new());
    let root = fixture.root.clone();
    session::with(|s| {
        let model = s.model.as_ref().unwrap();
        let file = model.file(&root.join("src/one.rs")).unwrap();
        assert!(matches!(model.node(file).kind, NodeKind::File { .. }));
        let names: Vec<String> = model
            .symbols(file)
            .into_iter()
            .map(|id| model.node(id).name.clone())
            .collect();
        assert_eq!(names, ["alpha", "beta"]);
    })
    .unwrap();
    let rows = fixture.rows().join("\n").to_lowercase();
    assert!(
        !rows.contains("error") && !rows.contains("failed"),
        "{rows}"
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn vx_codex_dir_opens_codex_on_that_folder() {
    let (_dir, root) = repo();
    let app = AppBuilder::new()
        .with_config(test_config())
        .with_codex(Some(root.join("src/net")))
        .build()
        .unwrap();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut session = Session {
        app,
        tx,
        input: tokio_stream::wrappers::UnboundedReceiverStream::new(rx),
    };
    session.wait_for_place("src/net", "src/net").await;
    assert_eq!(
        session
            .app
            .editor
            .focused_screen()
            .map(|screen| screen.kind),
        Some(ScreenKind::Codex)
    );
    assert!(codex(&session).is_some());
    assert_eq!(
        place(&session),
        Some(("src/net".to_string(), "src/net".to_string()))
    );
    let _ = open_at;
}

/// The focus and the cursor of the Codex screen of a fixture, as paths.
fn fixture_place(fixture: &Fixture) -> Option<(String, String)> {
    let screen = fixture.harness.app.editor.focused_screen()?;
    screen
        .state::<vortex_term::codex::Codex>()?
        .focus_and_cursor()
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_stub_focuses_its_far_end() {
    let script = imports_script;
    let mut fixture = Fixture::start(
        &[("src/a/one.rs", ONE), ("src/b/two.rs", TWO)],
        Some(&script),
        "src/a/one.rs",
        Position::new(0, 0),
    )
    .await;
    fixture.keys("V").await;
    fixture
        .until_model("an import edge from one.rs to two.rs", |model, root| {
            let (Some(one), Some(two)) = (
                node(model, root, "src/a/one.rs", None),
                node(model, root, "src/b/two.rs", None),
            ) else {
                return false;
            };
            has_edge(model, EdgeKind::Imports, one, two)
        })
        .await;
    // the stub for `src/b/` is drawn on the border of the file's view
    let deadline = Instant::now() + DEADLINE;
    loop {
        fixture.harness.step(Duration::from_millis(50)).await;
        let stubs = fixture
            .harness
            .app
            .editor
            .focused_screen()
            .and_then(|screen| screen.state::<vortex_term::codex::Codex>())
            .and_then(|codex| codex.drawing())
            .map_or(0, |drawing| drawing.stubs.len());
        if stubs > 0 {
            break;
        }
        assert!(Instant::now() < deadline, "no stub:\n{:#?}", fixture.rows());
    }
    let focus = fixture_place(&fixture).unwrap().0;
    assert_eq!(focus, "src/a/one.rs");
    // the cursor walks onto the stub (it is on the border, off the file's box)
    let mut on_stub = false;
    for key in ["h", "l", "k", "j", "h", "l", "k", "j"] {
        if fixture_place(&fixture).unwrap().1 == "src/b" {
            on_stub = true;
            break;
        }
        fixture.keys(key).await;
        fixture.harness.step(Duration::from_millis(50)).await;
    }
    on_stub |= fixture_place(&fixture).unwrap().1 == "src/b";
    assert!(
        on_stub,
        "{:?}\n{:#?}",
        fixture_place(&fixture),
        fixture.rows()
    );
    fixture.keys("<ret>").await;
    let start = Instant::now();
    loop {
        fixture.harness.step(Duration::from_millis(50)).await;
        if fixture_place(&fixture) == Some(("src/b".to_string(), "src/b".to_string())) {
            break;
        }
        assert!(
            start.elapsed() < DEADLINE,
            "{:?}\n{:#?}",
            fixture_place(&fixture),
            fixture.rows()
        );
    }
    fixture.finish().await;
}
