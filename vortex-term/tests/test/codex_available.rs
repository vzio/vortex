//! What a package offers from outside: the Index's **Available**.

use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};
use vortex_codex_layout::index::Role;
use vortex_codex_layout::sections::SectionKind;
use vortex_core::Position;

use super::codex_bibliography::{
    asked, cursor_is, cursor_to, editor_place, into, labels, middle_says, middle_text, open_codex,
    place_is,
};
use super::codex_facts::Fixture;
use super::codex_list::until;
use super::codex_streaming::Dependency;
use super::fake_lsp::Script;
use super::git_log::screen_rows;

const LIB: &str = "use serde_like::de::Reader;\n\npub fn here() {}\n";
const COMPLETION: &str = "textDocument/completion";

const MODULE: u32 = 9;
const FUNCTION: u32 = 3;
const STRUCT: u32 = 22;
const KEYWORD: u32 = 14;

/// `serde_like` with a module, a type in a file of its own, a function and a macro.
pub(super) fn package() -> Dependency {
    let dep = Dependency::new();
    for (file, text) in [
        (
            "src/lib.rs",
            "pub mod de;\nmod value;\npub use value::Shape;\n\npub fn thing() {}\n",
        ),
        ("src/de.rs", "pub struct Reader;\n\npub fn read() {}\n"),
        (
            "src/value.rs",
            "pub struct Shape {\n    pub raw: u8,\n}\n\nimpl Shape {\n    pub fn parse() {}\n\n    fn hidden() {}\n}\n",
        ),
    ] {
        std::fs::write(dep.root.join(file), text).unwrap();
    }
    dep
}

fn item(label: &str, kind: u32, detail: Option<&str>) -> Value {
    json!({"label": label, "kind": kind, "detail": detail})
}

fn symbol(name: &str, kind: u32, line: u32, at: u32, children: Value) -> Value {
    let end = at + name.len() as u32;
    json!({
        "name": name, "kind": kind, "children": children,
        "range": {"start": {"line": line, "character": 0}, "end": {"line": line, "character": 80}},
        "selectionRange": {
            "start": {"line": line, "character": at}, "end": {"line": line, "character": end}
        },
    })
}

/// A server for `package()`; it completes unless `completes` is off.
fn script(dep: &Path, completes: bool) -> Script {
    let mut capabilities = json!({"definitionProvider": true, "documentSymbolProvider": true});
    if completes {
        capabilities["completionProvider"] = json!({"resolveProvider": true});
    }
    let value = json!([
        symbol(
            "Shape",
            23,
            0,
            11,
            json!([symbol("raw", 8, 1, 8, json!([]))])
        ),
        symbol(
            "impl Shape",
            19,
            4,
            5,
            json!([
                symbol("parse", 6, 5, 11, json!([])),
                symbol("hidden", 6, 7, 7, json!([]))
            ])
        ),
    ]);
    Script::new()
        .capabilities(capabilities)
        .definition(
            json!({"uri_suffix": "src/lib.rs", "before": "use "}),
            Fixture::location(dep, "src/lib.rs", 0, 0, 0),
        )
        .definition(
            json!({"uri_suffix": "src/lib.rs", "line": 0}),
            Fixture::location(dep, "src/de.rs", 0, 11, 17),
        )
        .completion(
            "use serde_like::",
            json!([
                item("thing(…)", FUNCTION, Some("fn()")),
                item("Shape", STRUCT, Some("Shape")),
                item("self", KEYWORD, None),
                item("ensure!(…)", FUNCTION, Some("macro_rules! ensure")),
                item("de", MODULE, None),
            ]),
        )
        .completion(
            "use serde_like::de::",
            json!([
                item("read(…)", FUNCTION, Some("fn()")),
                item("Reader", STRUCT, None),
            ]),
        )
        .resolve(
            "thing(…)",
            json!({
                "label": "thing(…)", "kind": FUNCTION, "detail": "fn()",
                "documentation": "Does the thing.\n\nAt length.",
            }),
        )
        .document_symbols_closed("src/value.rs", value)
        .document_symbols_closed("src/lib.rs", json!([symbol("here", 12, 2, 7, json!([]))]))
}

/// The Index on `src/lib.rs`, its imports known.
async fn fixture(dep: &Dependency, completes: bool) -> Fixture {
    let root = dep.root.clone();
    let script = move |_: &Path| script(&root, completes);
    let files = [("src/lib.rs", LIB)];
    let at = Position::new(0, 0);
    let mut fixture = Fixture::start(&files, Some(&script), "src/lib.rs", at).await;
    open_codex(&mut fixture, "src/lib.rs").await;
    until(&mut fixture, "the package listed", |app| {
        labels(app, Role::Middle, SectionKind::Dependencies).len() == 1
    })
    .await;
    fixture
}

/// The cursor on the package's node, with all it offers.
pub(super) async fn offered(dep: &Dependency) -> Fixture {
    let mut fixture = fixture(dep, true).await;
    fixture.keys(":codex-browse serde_like<ret>").await;
    until(&mut fixture, "all it offers", |app| {
        middle_says(app, "Available  4")
    })
    .await;
    fixture
}

#[tokio::test(flavor = "multi_thread")]
async fn a_package_lists_what_it_offers_and_marks_what_is_used() {
    let dep = package();
    let mut fixture = fixture(&dep, true).await;
    // the cursor is on the file's function: nothing was asked of the package
    assert!(cursor_is(&fixture.harness.app, "src/lib.rs > here"));
    assert_eq!(asked(&fixture, COMPLETION), 0);
    cursor_to(&mut fixture, "serde_like").await;
    // on the package nothing is asked of it either
    assert_eq!(asked(&fixture, COMPLETION), 0);
    into(&mut fixture).await;
    until(&mut fixture, "what it offers", |app| {
        middle_says(app, "Available  4")
    })
    .await;
    let text = middle_text(&fixture.harness.app);
    // modules, types, the rest; the module it uses something of is marked, and nothing twice
    let at = |name: &str| text.find(name).unwrap_or_else(|| panic!("{name}: {text}"));
    let available = at("Available  4");
    let rest = &text[available..];
    let places: Vec<usize> = [" de ", " Shape ", " ensure() ", " thing() "]
        .iter()
        .map(|name| rest.find(name).unwrap_or_else(|| panic!("{name}: {text}")))
        .collect();
    assert!(places.is_sorted(), "{text}");
    assert_eq!(
        labels(&fixture.harness.app, Role::Middle, SectionKind::Available),
        ["used", "", "", ""]
    );
    assert!(!rest.contains("self"), "{text}");
    // beside the list, the documentation of what the cursor is on
    cursor_to(&mut fixture, "serde_like > thing").await;
    until(&mut fixture, "its documentation", |app| {
        screen_rows(app).join("\n").contains("Does the thing.")
    })
    .await;
    // the numbers of what is used are what they were
    assert!(
        text.contains("Used  1") && text.contains("Imported by  1"),
        "{text}"
    );
    // kept: looking again asks nothing
    let before = asked(&fixture, COMPLETION);
    fixture.keys("h").await;
    cursor_to(&mut fixture, "serde_like").await;
    into(&mut fixture).await;
    fixture.harness.pump_for(Duration::from_millis(200)).await;
    assert_eq!(asked(&fixture, COMPLETION), before);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_code_uses_is_offered_where_the_server_completes_only_types_first() {
    let dep = package();
    let root = dep.root.clone();
    let script = move |_: &Path| {
        let capabilities = json!({"definitionProvider": true, "completionProvider": {}});
        Script::new()
            .capabilities(capabilities)
            .definition(
                json!({"uri_suffix": "src/lib.rs"}),
                Fixture::location(&root, "src/lib.rs", 0, 0, 0),
            )
            .completion(
                "shape: serde_like::",
                json!([item("Shape", STRUCT, Some("Shape"))]),
            )
            .completion(
                "{ serde_like::",
                json!([
                    item("Shape", STRUCT, Some("Shape")),
                    item("thing(…)", FUNCTION, Some("fn()")),
                ]),
            )
    };
    let text = "use serde_like;\n\nfn here(shape: serde_like::Shape) { serde_like::thing() }\n";
    let files = [("src/lib.rs", text)];
    let at = Position::new(0, 0);
    let mut fixture = Fixture::start(&files, Some(&script), "src/lib.rs", at).await;
    open_codex(&mut fixture, "src/lib.rs").await;
    until(&mut fixture, "the package listed", |app| {
        labels(app, Role::Middle, SectionKind::Dependencies).len() == 1
    })
    .await;
    fixture.keys(":codex-browse serde_like<ret>").await;
    until(&mut fixture, "the function too", |app| {
        middle_says(app, "Available  2") && middle_says(app, "thing()")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn going_in_shows_a_modules_contents_and_a_types_members() {
    let dep = package();
    let mut fixture = offered(&dep).await;
    // `:codex-browse` leads to the first entry
    assert!(place_is(
        &fixture.harness.app,
        "serde_like",
        "serde_like > de"
    ));
    fixture.keys("l").await;
    until(&mut fixture, "the module's contents", |app| {
        middle_says(app, "Available  2") && middle_says(app, "read()")
    })
    .await;
    assert_eq!(
        labels(&fixture.harness.app, Role::Middle, SectionKind::Available),
        ["used", ""]
    );
    fixture.keys("h").await;
    cursor_to(&mut fixture, "serde_like > Shape").await;
    into(&mut fixture).await;
    until(&mut fixture, "the type's members", |app| {
        middle_says(app, "Members  2") && middle_says(app, "parse()") && middle_says(app, "raw")
    })
    .await;
    assert!(!middle_says(&fixture.harness.app, "hidden"));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_opens_the_source_or_says_that_its_place_is_not_known() {
    let dep = package();
    let mut fixture = offered(&dep).await;
    cursor_to(&mut fixture, "serde_like > ensure").await;
    fixture.keys("<ret>").await;
    let (message, _) = fixture.harness.app.editor.get_status().expect("an error");
    assert!(
        message.contains("place in the package isn't known"),
        "{message}"
    );
    cursor_to(&mut fixture, "serde_like > Shape").await;
    fixture.keys("<ret>").await;
    until(&mut fixture, "the source", |app| {
        let (path, line) = editor_place(app);
        path.ends_with("serde_like/src/value.rs") && line == 0
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_completions_is_named() {
    let dep = package();
    let mut fixture = fixture(&dep, false).await;
    cursor_to(&mut fixture, "serde_like").await;
    into(&mut fixture).await;
    until(&mut fixture, "why there is nothing", |app| {
        middle_says(app, "Available  not supported")
            && middle_says(app, "fake doesn't answer completions")
    })
    .await;
    assert_eq!(asked(&fixture, COMPLETION), 0);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_only_offered_is_not_put_on_a_folio() {
    let dep = package();
    let mut fixture = offered(&dep).await;
    cursor_to(&mut fixture, "serde_like > Shape").await;
    fixture.keys("f").await;
    let (message, _) = fixture.harness.app.editor.get_status().expect("an error");
    assert_eq!(message, "Shape isn't used by the repository");
    assert!(middle_text(&fixture.harness.app).contains("Available"));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_an_import_names_is_offered_though_the_server_completes_only_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let dep = std::fs::canonicalize(dir.path())
        .unwrap()
        .join("queue-like");
    std::fs::create_dir_all(&dep).unwrap();
    std::fs::write(dep.join("package.json"), "{}\n").unwrap();
    std::fs::write(
        dep.join("index.d.ts"),
        "export declare class Job {}\nexport declare class Queue {}\nexport declare class Other {}\n",
    )
    .unwrap();
    let script = move |_: &Path| {
        let class = |line| Fixture::location(&dep, "index.d.ts", line, 21, 24);
        Script::new()
            .capabilities(json!({"definitionProvider": true, "completionProvider": {}}))
            .definition(
                json!({"uri_suffix": "src/a.ts", "before": "import { "}),
                class(0),
            )
            .definition(
                json!({"uri_suffix": "src/a.ts", "before": "Job as "}),
                class(0),
            )
            .definition(
                json!({"uri_suffix": "src/a.ts", "before": "Task, "}),
                class(1),
            )
            .definition(
                json!({"uri_suffix": "src/a.ts"}),
                Fixture::location(&dep, "index.d.ts", 0, 0, 0),
            )
            .completion("import { ", json!([item("Other", 7, None)]))
    };
    let text = "import { Job as Task, Queue } from 'queue-like';\n";
    let files = [("src/a.ts", text)];
    let at = Position::new(0, 0);
    let mut fixture = Fixture::start(&files, Some(&script), "src/a.ts", at).await;
    open_codex(&mut fixture, "src/a.ts").await;
    until(&mut fixture, "the package listed", |app| {
        labels(app, Role::Middle, SectionKind::Dependencies).len() == 1
    })
    .await;
    fixture.keys(":codex-browse queue-like<ret>").await;
    // by its own names, not by the import's
    until(&mut fixture, "the imported ones too", |app| {
        let text = middle_text(app);
        let numbered = |name: &str, number: &str| {
            text.lines()
                .any(|line| line.trim_start().starts_with(name) && line.ends_with(number))
        };
        middle_says(app, "Available  3")
            && numbered("Job", " 1")
            && numbered("Other", " 2")
            && numbered("Queue", " 3")
    })
    .await;
    fixture.finish().await;
}
