//! Codex starts the language servers it needs (`editor.codex.start-servers`): opened on a
//! repository with no buffer of its language, it starts the language's server, as opening a file
//! would, and its sections fill; with the setting off, or a server that can't start, the sections
//! say why nothing answers and what to do about it.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::json;
use vortex_core::Position;
use vortex_term::application::Application;

use super::codex_bibliography::{cursor_is, cursor_to, open_codex, symbol, FUNCTION};
use super::codex_facts::Fixture;
use super::codex_list::until;
use super::codex_streaming::place_of;
use super::fake_lsp::Script;

const APP: &str = "pub fn run() {\n    first();\n}\n";
const ONE: &str = "pub fn first() {}\n";
const NOTES: &str = "what the repository is about\n";

/// `run` (src/app.rs) calls `first` (src/one.rs).
fn script(root: &Path) -> Script {
    let run = Fixture::item(root, "src/app.rs", "run", 0, 7, 10);
    let first = Fixture::item(root, "src/one.rs", "first", 0, 7, 12);
    Script::new()
        .capabilities(json!({"documentSymbolProvider": true, "callHierarchyProvider": true}))
        .document_symbols_closed(
            "src/app.rs",
            json!([symbol("run", FUNCTION, (0, 2), (0, 7, 10), json!([]))]),
        )
        .document_symbols_closed(
            "src/one.rs",
            json!([symbol("first", FUNCTION, (0, 0), (0, 7, 12), json!([]))]),
        )
        .call_item("src/app.rs", 0, run)
        .call_item("src/one.rs", 0, first.clone())
        .outgoing_calls_in(
            "run",
            "src/app.rs",
            json!([{"to": first, "fromRanges": [super::codex_facts::range(1, 4, 9)]}]),
        )
}

/// The repository, the editor on a text file (no language server), the rust server `command`
/// (the fake one if `None`), `editor.codex.start-servers` as `start`.
async fn fixture(command: Option<&str>, start: bool) -> Fixture {
    Fixture::build(
        &[
            ("src/app.rs", APP),
            ("src/one.rs", ONE),
            ("notes.txt", NOTES),
        ],
        Some(&script),
        command,
        "notes.txt",
        Position::new(0, 0),
        |_| {},
        |config| config.editor.codex.start_servers = start,
    )
    .await
}

fn clients(app: &Application) -> usize {
    app.editor.language_servers.iter_clients().count()
}

fn screen_says(fixture: &Fixture, text: &str) -> bool {
    fixture.rows().iter().any(|row| row.contains(text))
}

/// Pumps the editor until `check` holds of the fixture (its rows, the server's log).
async fn until_fixture(fixture: &mut Fixture, what: &str, check: impl Fn(&Fixture) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !check(fixture) {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for: {what}\n{}",
            fixture.rows().join("\n")
        );
        fixture.harness.pump_for(Duration::from_millis(50)).await;
    }
}

/// Codex on the page of `run`, from `src`. What Codex reads arrives while the keys are pressed, and may
/// move the cursor to another file or leave `l` nothing to enter: each key goes by where the cursor
/// is then.
async fn on_run(fixture: &mut Fixture) {
    open_codex(fixture, "src").await;
    let deadline = Instant::now() + Duration::from_secs(20);
    while !cursor_is(&fixture.harness.app, "src/app.rs > run") {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the declarations\n{}",
            fixture.rows().join("\n")
        );
        match place_of(&fixture.harness.app) {
            // in another file
            Some((_, cursor)) if cursor.contains(" > ") => fixture.keys("h").await,
            _ => {
                cursor_to(fixture, "src/app.rs").await;
                fixture.keys("l").await;
            }
        }
        fixture.harness.pump_for(Duration::from_millis(30)).await;
    }
    fixture.keys("l").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_starts_the_server_of_a_language_no_buffer_has_and_its_sections_fill() {
    let mut fixture = fixture(None, true).await;
    // nothing starts before Codex opens: the buffer has no server
    fixture.harness.pump_for(Duration::from_millis(300)).await;
    assert_eq!(clients(&fixture.harness.app), 0);
    on_run(&mut fixture).await;
    until(&mut fixture, "the server started and initialized", |app| {
        app.editor
            .language_servers
            .iter_clients()
            .any(|client| client.name() == "fake" && client.is_initialized())
    })
    .await;
    // the server answers the calls: run's Calls section lists first
    until_fixture(&mut fixture, "the calls answered", |fixture| {
        fixture.log().count("callHierarchy/outgoingCalls") > 0 && screen_says(fixture, "first")
    })
    .await;
    assert!(!screen_says(&fixture, "no rust server"));
    // one server, started once
    assert_eq!(clients(&fixture.harness.app), 1);
    assert_eq!(fixture.log().count("initialize"), 1);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn with_start_servers_off_codex_starts_nothing_and_says_what_to_do() {
    let mut fixture = fixture(None, false).await;
    on_run(&mut fixture).await;
    // why on the first line of the note, what to do on the next ones
    until_fixture(&mut fixture, "the calls section says why", |fixture| {
        [
            "no rust server running",
            "open a .rs file, or",
            "see vx --health rust",
        ]
        .iter()
        .all(|line| screen_says(fixture, line))
    })
    .await;
    assert_eq!(clients(&fixture.harness.app), 0);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_cant_start_leaves_the_message_without_opening_a_file() {
    let mut fixture = fixture(Some("/nonexistent/vortex-no-such-server"), true).await;
    on_run(&mut fixture).await;
    // Codex already tried: opening a file wouldn't help, so the message doesn't say to
    until_fixture(&mut fixture, "the calls section says why", |fixture| {
        screen_says(fixture, "no rust server running")
            && screen_says(fixture, "see vx --health rust")
    })
    .await;
    assert!(!screen_says(&fixture, "open a .rs file"));
    assert_eq!(clients(&fixture.harness.app), 0);
    fixture.finish().await;
}
