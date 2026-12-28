//! Codex before it has read anything: what is sent to the Folio by the name of a symbol, what a
//! card says while its file is read, a language server that still loads the workspace, and asking
//! on (more functions than one plan holds, again after an edit).

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::json;
use vortex_codex_layout::folio::{Missing, RelationKind};
use vortex_core::{Position, Transaction};
use vortex_term::application::Application;
use vortex_term::codex::session;

use super::codex_bibliography::{cursor_is, into, open_codex, symbol, FUNCTION};
use super::codex_facts::Fixture;
use super::codex_folio::{
    calls_script, graph_has, has_item, has_link, with_folio, APP, LONELY, ONE, START, TWO,
};
use super::codex_list::until;
use super::fake_lsp::Script;

const FILES: [(&str, &str); 6] = [
    ("src/start.rs", START),
    ("src/app.rs", APP),
    ("src/one.rs", ONE),
    ("src/two.rs", TWO),
    ("src/lonely.rs", LONELY),
    ("notes.txt", "what the repository is about\n"),
];

/// The editor on a text file: Codex never opened, no server runs.
async fn cold(loading_ms: u64) -> Fixture {
    cold_with(&move |root: &Path| calls_script(root).loading(loading_ms)).await
}

async fn cold_with(script: &dyn Fn(&Path) -> Script) -> Fixture {
    Fixture::build(
        &FILES,
        Some(script),
        None,
        "notes.txt",
        Position::new(0, 0),
        |_| {},
        |config| config.editor.codex.start_servers = true,
    )
    .await
}

fn missing(app: &Application, path: &str) -> Option<Missing> {
    with_folio(app, |state| {
        let item = state.folio.items.iter().find(|item| item.path == path)?;
        (!item.present).then_some(item.missing)
    })
    .flatten()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_symbol_is_added_by_its_path_before_codex_was_opened() {
    let mut fixture = cold(0).await;
    fixture.keys(":folio-add src/app.rs <gt> run<ret>").await;
    until(&mut fixture, "run on the Folio", |app| {
        has_item(app, "src/app.rs > run")
    })
    .await;
    assert!(fixture.harness.app.editor.get_status().is_none());
    // its file only
    let asked = fixture.requests();
    let symbols: Vec<&String> = asked
        .iter()
        .filter(|request| request.contains("documentSymbol"))
        .collect();
    assert!(
        symbols.iter().all(|request| request.contains("src/app.rs")),
        "{symbols:?}"
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_symbol_the_file_does_not_have_is_an_error() {
    let mut fixture = cold(0).await;
    fixture
        .keys(":folio-add src/app.rs <gt> nothing<ret>")
        .await;
    until(&mut fixture, "the error", |app| {
        app.editor
            .get_status()
            .is_some_and(|(message, _)| message.contains("No nothing in src/app.rs"))
    })
    .await;
    assert!(!has_item(&fixture.harness.app, "src/app.rs > nothing"));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_loads_is_not_believed_yet() {
    let mut fixture = cold(1500).await;
    for symbol in ["src/app.rs <gt> run", "src/one.rs <gt> first"] {
        fixture.keys(&format!(":folio-add {symbol}<ret>")).await;
    }
    until(&mut fixture, "both on the Folio, and the call", |app| {
        for path in ["src/app.rs > run", "src/one.rs > first"] {
            assert_ne!(missing(app, path), Some(Missing::Gone), "{path}");
        }
        has_link(
            app,
            "src/app.rs > run",
            RelationKind::Calls,
            "src/one.rs > first",
        )
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_loads_a_project_when_a_file_is_opened_is_not_believed_yet() {
    let script = |root: &Path| calls_script(root).loading_on_open(1500);
    let mut fixture = cold_with(&script).await;
    for symbol in ["src/app.rs <gt> run", "src/one.rs <gt> first"] {
        fixture.keys(&format!(":folio-add {symbol}<ret>")).await;
    }
    until(&mut fixture, "both on the Folio, and the call", |app| {
        for path in ["src/app.rs > run", "src/one.rs > first"] {
            assert_ne!(missing(app, path), Some(Missing::Gone), "{path}");
        }
        has_link(
            app,
            "src/app.rs > run",
            RelationKind::Calls,
            "src/one.rs > first",
        )
    })
    .await;
    fixture.finish().await;
}

/// Waits for the server to be initialized, and makes it a minute ago: it was waited for long enough.
pub(super) async fn give_up_waiting(fixture: &mut Fixture) {
    let client = |app: &Application| {
        let mut clients = app.editor.language_servers.iter_clients();
        clients.find(|client| client.is_initialized()).cloned()
    };
    until(fixture, "the server initialized", |app| {
        client(app).is_some()
    })
    .await;
    // it has said by then that it loads
    fixture.harness.pump_for(Duration::from_millis(400)).await;
    let client = client(&fixture.harness.app).unwrap();
    assert!(!client.settling().is_settled());
    let long_ago = Instant::now().checked_sub(Duration::from_secs(61)).unwrap();
    client.settling().initialized_at(long_ago);
    assert!(client.settling().is_settled() && !client.settling().has_loaded());
}

/// How many requests of `method` the server got.
fn asked(fixture: &Fixture, method: &str) -> usize {
    let requests = fixture.requests();
    requests.iter().filter(|one| one.contains(method)).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_server_did_not_find_while_it_loads_is_asked_again() {
    let script = |root: &Path| calls_script(root).loading_outright(5000);
    let mut fixture = cold_with(&script).await;
    for symbol in ["src/app.rs <gt> run", "src/one.rs <gt> first"] {
        fixture.keys(&format!(":folio-add {symbol}<ret>")).await;
    }
    give_up_waiting(&mut fixture).await;
    until(
        &mut fixture,
        "both on the Folio, asked of nobody else",
        |app| {
            ["src/app.rs > run", "src/one.rs > first"]
                .iter()
                .all(|path| has_item(app, path))
        },
    )
    .await;
    // asked meanwhile, and told that there is nothing: no fact
    fixture.harness.pump_for(Duration::from_millis(1500)).await;
    let early = asked(&fixture, "prepareCallHierarchy");
    assert!(early > 0, "{:?}", fixture.requests());
    let app = &fixture.harness.app;
    let known = session::with(&app.editor, |session| {
        let model = session.model.as_ref().unwrap();
        let file = model.file(Path::new("src/app.rs")).unwrap();
        let run = model.symbols(file)[0];
        assert!(session.early.has(file));
        (model.calls_known(run), model.callers_known(run))
    });
    assert_eq!(known, Some((false, false)));
    // it says that it is ready
    until(&mut fixture, "the call", |app| {
        for path in ["src/app.rs > run", "src/one.rs > first"] {
            assert_ne!(missing(app, path), Some(Missing::Gone), "{path}");
        }
        has_link(
            app,
            "src/app.rs > run",
            RelationKind::Calls,
            "src/one.rs > first",
        )
    })
    .await;
    assert!(asked(&fixture, "prepareCallHierarchy") > early);
    // once: nothing is asked on
    fixture.harness.pump_for(Duration::from_millis(500)).await;
    let all = fixture.requests().len();
    fixture.harness.pump_for(Duration::from_millis(700)).await;
    assert_eq!(fixture.requests().len(), all);
    fixture.finish().await;
}

const MANY: usize = 150;

/// `Many` has [`MANY`] methods, each called by `user`; in a language whose types have no life told.
fn many_script(root: &Path) -> Script {
    let mut script = Script::new()
        .capabilities(json!({"documentSymbolProvider": true, "callHierarchyProvider": true}));
    let mut methods = Vec::new();
    for i in 0..MANY {
        let (line, name) = (i as u32 + 1, format!("m{i}"));
        let to = 11 + name.len() as u32;
        methods.push(symbol(
            &name,
            FUNCTION,
            (line, line),
            (line, 11, to),
            json!([]),
        ));
        let item = Fixture::item(root, "src/many.lua", &name, line, 11, to);
        script = script.call_item("src/many.lua", line, item);
    }
    let last = MANY as u32 + 1;
    script.document_symbols_closed(
        "src/many.lua",
        json!([symbol("Many", 23, (0, last), (0, 9, 13), json!(methods))]),
    )
}

async fn many() -> Fixture {
    let mut text = "local   Many = {\n".to_string();
    for i in 0..MANY {
        text.push_str(&format!("    pub fn m{i} = 0,\n"));
    }
    text.push_str("}\n");
    Fixture::start(
        &[
            ("src/many.lua", &text),
            ("src/other.lua", "function other() end\n"),
        ],
        Some(&many_script),
        "src/other.lua",
        Position::new(0, 0),
    )
    .await
}

/// How many functions' callers are answered.
fn answered(app: &Application) -> usize {
    vortex_term::codex::session::with(&app.editor, |session| {
        let model = session.model.as_ref()?;
        let file = model.file(&model.root.join("src/many.lua"))?;
        let symbols = model.symbols(file);
        Some(
            symbols
                .iter()
                .filter(|&&id| model.callers_answered(id) && model.calls_answered(id))
                .count(),
        )
    })
    .flatten()
    .unwrap_or(0)
}

/// The rounds of answers dropped so far.
fn round(app: &Application) -> Option<u64> {
    vortex_term::codex::session::with(&app.editor, |session| {
        session.model.as_ref().map(|model| model.round())
    })
    .flatten()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_type_with_many_methods_is_asked_to_the_end_and_again_after_an_edit() {
    let mut fixture = many().await;
    open_codex(&mut fixture, "src/many.lua").await;
    until(&mut fixture, "on the type", |app| {
        cursor_is(app, "src/many.lua > Many")
    })
    .await;
    into(&mut fixture).await;
    until(&mut fixture, "every method answered", |app| {
        answered(app) == MANY
    })
    .await;
    // an edit drops the callers of every function: they are asked again
    let asked = |fixture: &Fixture| {
        let requests = fixture.requests();
        requests
            .iter()
            .filter(|r| r.contains("incomingCalls"))
            .count()
    };
    assert_eq!(asked(&fixture), MANY);
    // not always the first: a server that is slow to start tells the symbols again
    let first = round(&fixture.harness.app);
    let editor = &mut fixture.harness.app.editor;
    let (doc, view) = editor
        .documents()
        .map(|doc| (doc.id(), *doc.selections().keys().next().unwrap()))
        .next()
        .unwrap();
    let doc = editor.document_mut(doc).unwrap();
    let insert = [(0, 0, Some("// edited\n".into()))].into_iter();
    let edit = Transaction::change(doc.text(), insert);
    doc.apply(&edit, view);
    let before = asked(&fixture);
    until(&mut fixture, "every method answered again", |app| {
        round(app) > first && answered(app) == MANY
    })
    .await;
    assert!(asked(&fixture) > before);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_cloned_while_codex_is_open_appears() {
    let mut fixture = cold(0).await;
    open_codex(&mut fixture, "src").await;
    until(&mut fixture, "the map", |app| graph_has(app, "src/app.rs")).await;
    let cloned = fixture.root.join("cloned");
    std::fs::create_dir_all(cloned.join(".git")).unwrap();
    std::fs::write(cloned.join("lib.rs"), "pub fn cloned() {}\n").unwrap();
    std::fs::write(fixture.root.join("src/new.rs"), "pub fn new() {}\n").unwrap();
    assert!(!graph_has(&fixture.harness.app, "cloned"));
    // back from the terminal it was cloned in
    vortex_event::dispatch(vortex_term::events::TerminalFocusGained {
        editor: &mut fixture.harness.app.editor,
    });
    until(&mut fixture, "the clone and the file", |app| {
        graph_has(app, "cloned") && graph_has(app, "src/new.rs")
    })
    .await;
    // `repository, not scanned`: nothing of it was read
    assert!(!graph_has(&fixture.harness.app, "cloned/lib.rs"));
    fixture.finish().await;
}
