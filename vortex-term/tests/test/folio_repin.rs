//! `:folio-repin` (see docs/guide/codex/folio-documents.md) with diagrams: it asks for the facts
//! that Codex doesn't have, shows that it waits, and moves the pin once every diagram is brought
//! up to date; or changes nothing, and names the files nobody answers for.

use std::path::Path;
use std::time::Duration;

use vortex_core::Position;
use vortex_term::application::Application;
use vortex_view::editor::MarkdownViewStartup;

use super::codex_cold::give_up_waiting;
use super::codex_facts::Fixture;
use super::codex_folio::{calls_script, APP, LONELY, ONE, START, TWO};
use super::codex_minimap::until;
use super::fake_lsp::Script;
use super::git_log::git;

/// `run` calls `first`; a stored call that isn't in the code; your own relation.
const DIAGRAM: &str = "```codex
codex 1
fn 0,0 src/app.rs > run
fn 1,0 src/one.rs > first
fn 1,1 src/lonely.rs > alone
rel calls src/app.rs > run -> src/lonely.rs > alone
mine uses src/one.rs > first -> src/lonely.rs > alone
```
";

const PINNED: &str = "0123456789012345678901234567890123456789";

/// The editor on the source of a Folio document with `blocks` of [`DIAGRAM`]; Codex never opened.
/// The server is `script`'s, or `command` in place of it.
async fn document(
    script: impl Fn(&Path) -> Script,
    command: Option<&str>,
    blocks: usize,
) -> Fixture {
    shown(script, command, blocks, MarkdownViewStartup::Never).await
}

/// [`document`], rendered or not.
async fn shown(
    script: impl Fn(&Path) -> Script,
    command: Option<&str>,
    blocks: usize,
    startup: MarkdownViewStartup,
) -> Fixture {
    let mut text = format!("# Doc\n\n<!-- codex: commit {PINNED} -->\n\nProse.\n");
    for _ in 0..blocks {
        text.push('\n');
        text.push_str(DIAGRAM);
    }
    Fixture::build(
        &[
            ("src/start.rs", START),
            ("src/app.rs", APP),
            ("src/one.rs", ONE),
            ("src/two.rs", TWO),
            ("src/lonely.rs", LONELY),
            (".vortex/folios/doc.md", &text),
        ],
        Some(&script),
        command,
        ".vortex/folios/doc.md",
        Position::new(4, 0),
        |root| {
            std::fs::remove_dir_all(root.join(".git")).unwrap();
            git(root, "", &["init", "-q"]);
            git(root, "", &["add", "-A"]);
            git(root, "", &["commit", "-q", "-m", "first"]);
        },
        |config| {
            config.editor.codex.start_servers = true;
            config.editor.markdown_view = startup;
        },
    )
    .await
}

fn head(fixture: &Fixture) -> String {
    let head = git(&fixture.root, "", &["rev-parse", "HEAD"]);
    head.trim().to_string()
}

fn text(app: &Application) -> String {
    let mut documents = app.editor.documents();
    let folio = documents.find(|doc| doc.path().is_some_and(|path| path.ends_with("doc.md")));
    folio.unwrap().text().to_string()
}

fn status(app: &Application) -> String {
    let status = app.editor.get_status();
    status.map_or(String::new(), |(text, _)| text.to_string())
}

/// The calls the block stores, and your relation.
fn relations(text: &str) -> Vec<&str> {
    text.lines().filter(|line| line.contains(" -> ")).collect()
}

const CALL: &str = "rel calls src/app.rs > run -> src/one.rs > first";
const MINE: &str = "mine uses src/one.rs > first -> src/lonely.rs > alone";

#[tokio::test(flavor = "multi_thread")]
async fn it_asks_for_the_facts_and_then_moves_the_pin_in_one_step() {
    let script = |root: &Path| calls_script(root).delay("callHierarchy/outgoingCalls", 400);
    let mut fixture = document(script, None, 2).await;
    let head = head(&fixture);
    let before = text(&fixture.harness.app);
    fixture.keys(":folio-repin<ret>").await;
    // it waits: beside the pin, not in the status line
    assert_eq!(text(&fixture.harness.app), before);
    let rows = fixture.rows().join("\n");
    assert!(rows.contains("repinning"), "{rows}");
    assert_eq!(status(&fixture.harness.app), "");
    until(&mut fixture, "the pin at HEAD", |app| {
        text(app).contains(&head)
    })
    .await;
    let after = text(&fixture.harness.app);
    let once = [CALL, MINE];
    let twice: Vec<&str> = once.iter().chain(&once).copied().collect();
    assert_eq!(relations(&after), twice, "{after}");
    assert!(status(&fixture.harness.app).starts_with("pinned at"));
    assert!(!fixture.rows().join("\n").contains("repinning"));
    // nothing asks on
    assert!(!vortex_term::codex::session::in_use(
        &fixture.harness.app.editor
    ));
    fixture.keys("u").await;
    assert_eq!(text(&fixture.harness.app), before);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_loads_is_waited_for() {
    let mut fixture = document(|root| calls_script(root).loading(1200), None, 1).await;
    let head = head(&fixture);
    fixture.keys(":folio-repin<ret>").await;
    until(&mut fixture, "the pin at HEAD", |app| {
        text(app).contains(&head)
    })
    .await;
    assert_eq!(relations(&text(&fixture.harness.app)), [CALL, MINE]);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_loads_on_for_a_minute_is_no_answer() {
    let script = |root: &Path| calls_script(root).loading_outright(60_000);
    let mut fixture = document(script, None, 1).await;
    let before = text(&fixture.harness.app);
    fixture.keys(":folio-repin<ret>").await;
    give_up_waiting(&mut fixture).await;
    until(&mut fixture, "the refusal", |app| {
        status(app).contains("Not repinned: no answer for src/app.rs")
    })
    .await;
    assert_eq!(text(&fixture.harness.app), before);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_server_nothing_changes_and_the_files_are_named() {
    let mut fixture = document(calls_script, Some("no-such-server"), 1).await;
    let before = text(&fixture.harness.app);
    fixture.keys(":folio-repin<ret>").await;
    until(&mut fixture, "the refusal", |app| {
        status(app).contains("Not repinned")
    })
    .await;
    let said = status(&fixture.harness.app);
    for file in ["src/app.rs", "src/lonely.rs", "src/one.rs"] {
        assert!(said.contains(file), "{said}");
    }
    assert_eq!(text(&fixture.harness.app), before);
    assert!(!fixture.rows().join("\n").contains("repinning"));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_while_it_waits_stays_and_the_facts_go_where_they_belong() {
    let script = |root: &Path| calls_script(root).delay("callHierarchy/outgoingCalls", 700);
    let mut fixture = document(script, None, 1).await;
    let head = head(&fixture);
    fixture.keys(":folio-repin<ret>").await;
    // lines above the pin and the block, and still typing when the answers are in
    fixture.keys("ggOFirst line.<ret>Second line.").await;
    fixture.harness.pump_for(Duration::from_millis(3500)).await;
    let typing = text(&fixture.harness.app);
    assert!(typing.contains("Second line.") && typing.contains(PINNED));
    fixture.keys("<esc>").await;
    until(&mut fixture, "the pin at HEAD", |app| {
        text(app).contains(&head)
    })
    .await;
    let after = text(&fixture.harness.app);
    assert!(
        after.starts_with("First line.\nSecond line.\n# Doc\n"),
        "{after}"
    );
    assert_eq!(relations(&after), [CALL, MINE]);
    assert_eq!(after.matches("```").count(), 2, "{after}");
    fixture.keys("u").await;
    assert_eq!(
        text(&fixture.harness.app),
        typing,
        "the edit is its own step"
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn asked_again_while_it_waits_it_stops() {
    let script = |root: &Path| calls_script(root).delay("callHierarchy/outgoingCalls", 3000);
    let mut fixture = document(script, None, 1).await;
    let before = text(&fixture.harness.app);
    fixture.keys(":folio-repin<ret>").await;
    fixture.keys(":folio-repin<ret>").await;
    assert_eq!(status(&fixture.harness.app), "repin stopped");
    assert_eq!(text(&fixture.harness.app), before);
    assert!(!vortex_term::codex::session::in_use(
        &fixture.harness.app.editor
    ));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn on_the_page_it_waits_beside_the_pin_and_shows_the_document_of_today() {
    let script = |root: &Path| calls_script(root).delay("callHierarchy/outgoingCalls", 600);
    let mut fixture = shown(script, None, 1, MarkdownViewStartup::Browse).await;
    let head = head(&fixture);
    fixture.keys(":folio-repin<ret>").await;
    let rows = fixture.rows().join("\n");
    assert!(rows.contains("· repinning"), "{rows}");
    until(&mut fixture, "the pin at HEAD", |app| {
        text(app).contains(&head)
    })
    .await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    let rows = fixture.rows().join("\n");
    assert!(rows.contains(&head[..7]), "{rows}");
    assert!(!rows.contains("repinning"), "{rows}");
    fixture.finish().await;
}
