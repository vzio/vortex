//! Codex, the page of a type and of a field: what it is told from, its keys, and what it says when
//! the server leaves places out, or there is none.

use std::path::Path;

use serde_json::{json, Value};
use vortex_codex_layout::index::Index;
use vortex_codex_layout::sections::{LifePart, Section, SectionKind};
use vortex_core::Position;
use vortex_term::application::Application;
use vortex_term::codex::Codex;

use super::codex_bibliography::{symbol, STRUCT};
use super::codex_facts::Fixture;
use super::codex_list::until;
use super::codex_streaming::{codex_of, place_of};
use super::fake_lsp::Script;
use super::git_log::screen_rows;

const TRANSPORT: &str = "\
/// Connects to servers.
pub struct Transport {
    tls: Tls,
    pool: Pool,
    names: Names,
    peers: Peers,
    limit: usize,
}

impl Transport {
    pub fn create(limit: usize) -> Self {
        Transport { tls: Tls, pool: Pool, names: Names, peers: Peers, limit }
    }

    pub fn send(&self) {
        self.pool.give();
    }

    pub fn throttle(&mut self, to: usize) {
        self.limit = to;
    }
}
";
const HTTP: &str = "\
use crate::transport::Transport;

pub struct Http {
    transport: Transport,
}

impl Http {
    pub fn start() -> Self {
        Http { transport: Transport::create(8) }
    }

    pub fn ask(&self) {
        self.transport.send();
    }
}
";
const CHECK: &str = "\
use crate::transport::Transport;

pub struct Checker {
    checks: Vec<Transport>,
}
";
const PROXY: &str = "pub struct Proxy {\n    client: Http,\n}\n";
const FILES: [(&str, &str); 4] = [
    ("src/transport.rs", TRANSPORT),
    ("src/http.rs", HTTP),
    ("src/check.rs", CHECK),
    ("src/proxy.rs", PROXY),
];

/// Where `name` is written, whole, in the files.
fn written(name: &str) -> Vec<(&'static str, u32, u32)> {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut places = Vec::new();
    for (path, text) in FILES {
        for (line, text) in text.lines().enumerate() {
            for (at, _) in text.match_indices(name) {
                let before = text[..at].chars().next_back();
                let after = text[at + name.len()..].chars().next();
                if !word(before) && !word(after) && !text.starts_with("///") {
                    places.push((path, line as u32, at as u32));
                }
            }
        }
    }
    places
}

/// A server that tells of every place but those in `without`.
fn server(root: &Path, without: Option<&str>) -> Script {
    let mut script = Script::new().capabilities(json!({
        "referencesProvider": true,
        "definitionProvider": true,
        "documentSymbolProvider": true,
    }));
    let limit = symbol("limit", 8, (6, 6), (6, 4, 9), json!([]));
    let transport = symbol("Transport", STRUCT, (1, 7), (1, 11, 20), json!([limit]));
    script = script.document_symbols_closed("src/transport.rs", json!([transport]));
    let http = symbol("Http", STRUCT, (2, 4), (2, 11, 15), json!([]));
    script = script.document_symbols_closed("src/http.rs", json!([http]));
    let declared = [
        ("Transport", "src/transport.rs", 1),
        ("tls", "src/transport.rs", 2),
        ("pool", "src/transport.rs", 3),
        ("limit", "src/transport.rs", 6),
        ("create", "src/transport.rs", 10),
        ("send", "src/transport.rs", 14),
        ("throttle", "src/transport.rs", 18),
        ("Http", "src/http.rs", 2),
        ("transport", "src/http.rs", 3),
        ("Checker", "src/check.rs", 2),
        ("checks", "src/check.rs", 3),
        ("client", "src/proxy.rs", 1),
        ("Proxy", "src/proxy.rs", 0),
    ];
    for (name, path, line) in declared {
        let to = |&(path, line, at): &(&str, u32, u32)| {
            Fixture::location(root, path, line, at, at + name.len() as u32)
        };
        let places = written(name);
        let known = places.iter().filter(|(path, ..)| Some(*path) != without);
        let known: Vec<Value> = known.map(to).collect();
        script = script.references(json!({"uri_suffix": path, "line": line}), json!(known));
    }
    script
}

pub(super) async fn fixture(without: Option<&'static str>) -> Fixture {
    let script = move |root: &Path| server(root, without);
    let at = Position::new(1, 12);
    Fixture::start(&FILES, Some(&script), "src/transport.rs", at).await
}

fn screen(app: &Application) -> String {
    screen_rows(app).join("\n")
}

/// Whether the page has the part with so many rows.
pub(super) fn has(app: &Application, part: LifePart, count: usize) -> bool {
    let index = codex_of(app).and_then(Codex::index);
    let sections = index.and_then(Index::middle).map(|list| &list.sections);
    let of_part = |section: &&Section| section.kind == SectionKind::Life(part);
    let section = sections.and_then(|sections| sections.iter().find(of_part));
    section.is_some_and(|section| section.texts.len() == count)
}

fn is_page_of(app: &Application, path: &str) -> bool {
    place_of(app).is_some_and(|(focus, _)| focus == path)
}

/// Opens Codex on the type, and goes to its page.
async fn go_to_page(fixture: &mut Fixture) {
    fixture.keys("V").await;
    until(fixture, "on the type", |app| {
        place_of(app).is_some_and(|(_, on)| on.ends_with("> Transport"))
    })
    .await;
    fixture.keys("l").await;
}

pub(super) async fn open_page(fixture: &mut Fixture) {
    go_to_page(fixture).await;
    until(fixture, "its keepers", |app| {
        let done = !screen(app).contains("asking");
        done && has(app, LifePart::Kept, 2)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_page_of_a_type_tells_its_life() {
    let mut fixture = fixture(None).await;
    open_page(&mut fixture).await;
    let text = screen(&fixture.harness.app);
    let mut at = 0;
    // the parts in their order, each with its rows
    for said in [
        "▸ Has  5",
        "Made in  1",
        "Http.start",
        "by create",
        "Kept in  2",
        "Checker.checks",
        "Http.transport",
        "← Proxy",
        "Used",
        "create",
        "makes one",
        "send",
        "by Http",
        "Its other functions  1",
        "throttle",
        "Seen to change it  2",
        "pool.give(…)",
        "sets limit",
        "Its end",
        "no clean-up seen",
    ] {
        let found = text[at..].find(said);
        at += found.unwrap_or_else(|| panic!("{said:?} isn't there, or too early:\n{text}"));
    }
    // nothing of what it takes the place of, and no number for a row that names nothing
    for gone in ["Members", "Callers", "References", "Its end  1"] {
        assert!(!text.contains(gone), "{gone}:\n{text}");
    }
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn l_climbs_from_keeper_to_keeper_and_h_comes_back() {
    let mut fixture = fixture(None).await;
    // `u`: who keeps it
    fixture.keys("V").await;
    until(&mut fixture, "on the type", |app| {
        place_of(app).is_some_and(|(_, on)| on.ends_with("> Transport"))
    })
    .await;
    fixture.keys("u").await;
    until(&mut fixture, "on the first keeper", |app| {
        screen(app).contains("src/check.rs:4  Checker.checks")
    })
    .await;
    fixture.keys("j").await;
    // beside it is the field, marked
    let text = screen(&fixture.harness.app);
    assert!(text.contains("4▌     transport: Transport,"), "{text}");
    // to the keeper's own life
    fixture.keys("l").await;
    until(&mut fixture, "the life of the keeper", |app| {
        is_page_of(app, "src/http.rs > Http") && screen(app).contains("Proxy.client")
    })
    .await;
    // back: on the row one came from
    fixture.keys("h").await;
    until(&mut fixture, "back on the keeper", |app| {
        is_page_of(app, "src/transport.rs > Transport")
            && screen(app).contains("src/http.rs:4  Http.transport")
    })
    .await;
    // `ret` goes to the place, in the editor
    fixture.keys("<ret>").await;
    until(&mut fixture, "the place in the editor", |app| {
        let text = screen(app);
        place_of(app).is_none() && text.contains("src/http.rs") && text.contains("4:")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn u_on_a_closed_row_goes_to_the_keepers_of_the_page() {
    let mut fixture = fixture(None).await;
    open_page(&mut fixture).await;
    fixture.keys("ggu").await;
    until(&mut fixture, "on its first keeper", |app| {
        is_page_of(app, "src/transport.rs > Transport") && screen(app).contains("4▌")
    })
    .await;
    fixture.keys("ggd").await;
    until(&mut fixture, "back at what it has", |app| {
        !screen(app).contains("4▌")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_row_opens_with_l_and_h_closes_it() {
    let mut fixture = fixture(None).await;
    open_page(&mut fixture).await;
    assert!(has(&fixture.harness.app, LifePart::Has, 1));
    fixture.keys("l").await;
    until(&mut fixture, "the fields", |app| has(app, LifePart::Has, 5)).await;
    let text = screen(&fixture.harness.app);
    assert!(text.contains("src/transport.rs:3  tls: Tls"), "{text}");
    fixture.keys("h").await;
    until(&mut fixture, "closed again", |app| {
        has(app, LifePart::Has, 1) && is_page_of(app, "src/transport.rs > Transport")
    })
    .await;
    // with nothing left to close, `h` goes back
    fixture.keys("h").await;
    until(&mut fixture, "the file", |app| {
        is_page_of(app, "src/transport.rs")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_page_says_what_the_server_leaves_out() {
    let mut fixture = fixture(Some("src/http.rs")).await;
    open_page(&mut fixture).await;
    let text = screen(&fixture.harness.app);
    // the keeper and the birth, by what they do; the call by the place it has
    assert!(text.contains("Http.transport") && text.contains("by name only"));
    assert!(text.contains("▸ +2 by name  unknown to fake"), "{text}");
    // nobody is said not to call it
    assert!(text.contains("found by name only, see below"), "{text}");
    // its row opens: the place itself
    fixture.keys("ge").await;
    fixture.keys("l").await;
    fixture.keys("j").await;
    until(&mut fixture, "the place by name", |app| {
        screen(app).contains("13▌")
    })
    .await;
    let text = screen(&fixture.harness.app);
    assert!(
        text.contains("13▌         self.transport.send();"),
        "{text}"
    );
    fixture.finish().await;
}

/// A server that loads its workspace answers with nothing: that is no word on what there is.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_said_not_to_be_there_while_the_server_loads() {
    let script = |root: &Path| server(root, None).loading_outright(4000);
    let at = Position::new(1, 12);
    let mut fixture = Fixture::start(&FILES, Some(&script), "src/transport.rs", at).await;
    go_to_page(&mut fixture).await;
    until(&mut fixture, "the page, as far as it is known", |app| {
        let text = screen(app);
        text.contains("still loads: more may come") && text.contains("throttle")
    })
    .await;
    let text = screen(&fixture.harness.app);
    for claim in ["no call seen", "none seen", "no clean-up seen"] {
        assert!(!text.contains(claim), "{claim}:\n{text}");
    }
    until(&mut fixture, "all of it", |app| {
        let text = screen(app);
        !text.contains("still loads") && text.contains("no call seen")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_server_the_page_is_by_names_and_says_so() {
    let at = Position::new(1, 12);
    let mut fixture = Fixture::start(&FILES, None, "src/transport.rs", at).await;
    open_page(&mut fixture).await;
    let text = screen(&fixture.harness.app);
    assert!(text.contains("by name only: no language server"), "{text}");
    for said in ["Http.start", "Http.transport", "Checker.checks"] {
        assert!(text.contains(said), "{said}:\n{text}");
    }
    assert!(!text.contains("no call seen"), "{text}");
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_page_of_a_field_groups_what_is_done_with_it() {
    let mut fixture = fixture(None).await;
    open_page(&mut fixture).await;
    fixture.keys("l").await;
    until(&mut fixture, "the fields", |app| has(app, LifePart::Has, 5)).await;
    fixture.keys("jjjjl").await;
    until(&mut fixture, "the life of the field", |app| {
        is_page_of(app, "src/transport.rs > Transport > limit")
            && screen(app).contains("self.limit = to;")
    })
    .await;
    // fewer than five places: no headings, each row says what it does
    let text = screen(&fixture.harness.app);
    assert!(text.contains("sets it: self.limit"), "{text}");
    assert!(!text.contains("Set  "), "{text}");
    // the page says whose it is, over the list and in the path
    assert!(
        text.contains("src/transport.rs > Transport > limit"),
        "{text}"
    );
    fixture.finish().await;
}

/// Moving through a list asks for no life, and a page that is left is given up.
#[tokio::test(flavor = "multi_thread")]
async fn lives_are_asked_for_the_open_page_only() {
    let script = |root: &Path| server(root, None).delay("textDocument/references", 300);
    let at = Position::new(1, 12);
    let mut fixture = Fixture::start(&FILES, Some(&script), "src/transport.rs", at).await;
    fixture.keys("V").await;
    until(&mut fixture, "on the type", |app| {
        place_of(app).is_some_and(|(_, on)| on.ends_with("> Transport"))
    })
    .await;
    fixture.keys("jjkkjjkk").await;
    let asked = |fixture: &Fixture| fixture.log().count("textDocument/references");
    assert_eq!(asked(&fixture), 0);
    fixture.keys("l").await;
    until(&mut fixture, "asked", |app| screen(app).contains("asking")).await;
    fixture.keys("h").await;
    let wait = std::time::Duration::from_millis(800);
    fixture.harness.pump_for(wait).await;
    let before = asked(&fixture);
    fixture.harness.pump_for(wait).await;
    assert_eq!(asked(&fixture), before, "asked on for a page that was left");
    fixture.finish().await;
}
