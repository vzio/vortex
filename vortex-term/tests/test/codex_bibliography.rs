//! Codex: the Bibliography through the real editor, against the scripted fake server
//! (`tests/fake_lsp/main.rs`) and a repository made with the `git` command: what each node's
//! sections list (Dependencies, Changes with, import cycles, Implementations, Definition, Type
//! definition, References streamed and grouped), which are left out where no server answers them,
//! `Enter` on each kind of entry (and `ga` back), a package as a node with its docs, the Atlas's
//! relations and `:codex-browse`.
//!
//! The sections' contents are read from the Index the screen holds (`Codex::index`), its text
//! from the sheet it drew. Every wait has a deadline (`until`), never a fixed sleep alone.

use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};
use vortex_codex_layout::index::{Index, Role};
use vortex_codex_layout::minimap::Mode;
use vortex_codex_layout::sections::{Section, SectionKind};
use vortex_core::Position;
use vortex_term::application::Application;

use super::codex_facts::{range, Fixture};
use super::codex_minimap::{middle_has, minimap_of, right_has, until};
use super::codex_streaming::{codex_of, place_of, Dependency};
use super::fake_lsp::Script;
use super::git_log::git;

// ---------------------------------------------------------------------------------------------
// helpers

fn index(app: &Application) -> Option<&Index> {
    codex_of(app)?.index()
}

fn section(app: &Application, role: Role, kind: SectionKind) -> Option<&Section> {
    index(app)?
        .column(role)?
        .sections
        .iter()
        .find(|section| section.kind == kind)
}

/// The labels of the entries of a section, in their order (an empty string for none).
pub(super) fn labels(app: &Application, role: Role, kind: SectionKind) -> Vec<String> {
    section(app, role, kind)
        .map(|section| {
            section
                .items
                .iter()
                .map(|&id| section.label(id).unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// What a column of the Index drew, row by row (without its empty rows).
fn column_text(app: &Application, role: Role) -> String {
    let Some(index) = index(app) else {
        return String::new();
    };
    let Some(column) = index.column(role) else {
        return String::new();
    };
    index
        .sheet
        .to_text()
        .lines()
        .map(|line| {
            line.chars()
                .skip(column.x)
                .take(column.width)
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn middle_text(app: &Application) -> String {
    column_text(app, Role::Middle)
}

pub(super) fn right_text(app: &Application) -> String {
    column_text(app, Role::Right)
}

/// Whether a column's text (its rows joined) contains `text`.
pub(super) fn right_says(app: &Application, text: &str) -> bool {
    right_text(app).contains(text)
}

pub(super) fn middle_says(app: &Application, text: &str) -> bool {
    middle_text(app).contains(text)
}

pub(super) fn cursor_is(app: &Application, want: &str) -> bool {
    place_of(app).is_some_and(|(_, cursor)| cursor == want)
}

pub(super) fn place_is(app: &Application, focus: &str, cursor: &str) -> bool {
    place_of(app) == Some((focus.to_string(), cursor.to_string()))
}

/// Moves the cursor to the item of the middle column called `want` (as `focus_and_cursor` names
/// it): `j` down, then `k` up, pumping the editor after each key.
pub(super) async fn cursor_to(fixture: &mut Fixture, want: &str) {
    cursor_where(fixture, want, |cursor| cursor == want).await
}

/// Like [`cursor_to`], for the first item whose name `is` what is wanted.
async fn cursor_where(fixture: &mut Fixture, what: &str, is: impl Fn(&str) -> bool) {
    let there = |app: &Application| place_of(app).is_some_and(|(_, cursor)| is(&cursor));
    for key in ["j", "k"] {
        for _ in 0..40 {
            if there(&fixture.harness.app) {
                return;
            }
            fixture.keys(key).await;
            fixture.harness.pump_for(Duration::from_millis(30)).await;
        }
    }
    assert!(
        there(&fixture.harness.app),
        "the cursor never reached {what:?}: {:?}\n{}",
        place_of(&fixture.harness.app),
        fixture.rows().join("\n")
    );
}

/// `:codex <root>/<path>`.
pub(super) async fn open_codex(fixture: &mut Fixture, path: &str) {
    let root = fixture.root.clone();
    fixture
        .keys(&format!(":codex {}/{path}<ret>", root.display()))
        .await;
}

/// A `DocumentSymbol`: `lines` is the range, `name_at` the selection (line, from, to).
pub(super) fn symbol(
    name: &str,
    kind: u32,
    lines: (u32, u32),
    name_at: (u32, u32, u32),
    children: Value,
) -> Value {
    json!({
        "name": name,
        "kind": kind,
        "range": {"start": {"line": lines.0, "character": 0},
                  "end": {"line": lines.1, "character": 40}},
        "selectionRange": range(name_at.0, name_at.1, name_at.2),
        "children": children,
    })
}

pub(super) const FUNCTION: u32 = 12;
pub(super) const METHOD: u32 = 6;
const FIELD: u32 = 8;
pub(super) const INTERFACE: u32 = 11;
const CONSTANT: u32 = 14;
pub(super) const STRUCT: u32 = 23;

/// The requests of a method the server got.
pub(super) fn asked(fixture: &Fixture, method: &str) -> usize {
    fixture.log().count(method)
}

/// The editor's cursor line (0-based) and the file of the buffer in front.
pub(super) fn editor_place(app: &Application) -> (String, usize) {
    let (view, doc) = vortex_view::current_ref!(app.editor);
    let text = doc.text().slice(..);
    let line = text.char_to_line(doc.selection(view.id).primary().cursor(text));
    let path = doc
        .path()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    (path, line)
}

// ---------------------------------------------------------------------------------------------
// Dependencies

const THREE_USES: &str = "use serde_like::thing;\nuse serde_like::other;\nuse serde_like::more;\n\npub fn first() {\n    thing();\n}\n";
const ONE_USE: &str = "use serde_like::thing;\n\npub fn second() {\n    thing();\n}\n";

/// Two files of a repository that import a package outside it: three sites in one, one in the
/// other. The server answers every `use` with a place in the package.
async fn two_importers(dep: &Dependency) -> Fixture {
    let dep_root = dep.root.clone();
    let script = move |_: &Path| {
        let mut script = Script::new().capabilities(json!({"definitionProvider": true}));
        for (file, lines) in [("src/lib.rs", 3), ("src/other.rs", 1)] {
            for line in 0..lines {
                script = script.definition(
                    json!({"uri_suffix": file, "line": line}),
                    Fixture::location(&dep_root, "src/lib.rs", 0, 7, 12),
                );
            }
        }
        script
    };
    Fixture::start(
        &[("src/lib.rs", THREE_USES), ("src/other.rs", ONE_USE)],
        Some(&script),
        "src/lib.rs",
        Position::new(0, 0),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_lists_the_packages_it_imports_with_the_sites() {
    let dep = Dependency::new();
    let mut fixture = two_importers(&dep).await;
    // the folder: the cursor is on a file, its Bibliography is the right column
    open_codex(&mut fixture, "src").await;
    cursor_to(&mut fixture, "src/lib.rs").await;
    until(&mut fixture, "the three sites of lib.rs", |app| {
        labels(app, Role::Right, SectionKind::Dependencies) == ["3 sites"]
    })
    .await;
    assert!(
        right_says(&fixture.harness.app, "Dependencies (1)"),
        "{}",
        right_text(&fixture.harness.app)
    );
    assert!(right_says(&fixture.harness.app, "serde_like"));
    // the other file has one site: singular
    cursor_to(&mut fixture, "src/other.rs").await;
    until(&mut fixture, "the one site of other.rs", |app| {
        labels(app, Role::Right, SectionKind::Dependencies) == ["1 site"]
    })
    .await;
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// Changes with

/// Makes `root` a git repository whose history couples the files of `src/`:
///
/// - `a.rs` has 12 commits (with the huge one left out): 4 with `b.rs`, 2 with `c.rs`, 3 with
///   `d.rs`, 3 alone;
/// - one commit changes 120 more files and all four (ignored: more than 100 files), one commit
///   deletes them again (ignored too).
///
/// So `b.rs` is coupled to `a.rs` (4 of 12, a third), `c.rs` is not (2 shared, under 3), `d.rs`
/// is not (3 shared, but a quarter of 12); and `a.rs` is coupled to `d.rs` (3 of 3: not
/// symmetric).
fn make_history(root: &Path) {
    std::fs::remove_dir(root.join(".git")).unwrap();
    git(root, "", &["init", "-q"]);
    let mut day = 0;
    let mut commit = |root: &Path, touch: &[&str], message: &str| {
        for file in touch {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut text = std::fs::read_to_string(&path).unwrap_or_default();
            text.push_str(&format!("// {message}\n"));
            std::fs::write(path, text).unwrap();
        }
        day += 1;
        let date = format!("2024-01-{day:02} 12:00:00 +0000");
        // (only what the commit touches: the files not yet changed are not in it)
        let mut add = vec!["add", "-A", "--"];
        add.extend(touch);
        git(root, &date, &add);
        git(root, &date, &["commit", "-q", "-m", message]);
    };
    let (a, b, c, d) = ("src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs");
    for n in 0..4 {
        commit(root, &[a, b], &format!("a and b {n}"));
    }
    for n in 0..2 {
        commit(root, &[a, c], &format!("a and c {n}"));
    }
    for n in 0..3 {
        commit(root, &[a, d], &format!("a and d {n}"));
    }
    for n in 0..3 {
        commit(root, &[a], &format!("a alone {n}"));
    }
    // the huge commit: 120 new files, and the four files too
    let bulk: Vec<String> = (0..120).map(|n| format!("bulk/f{n:03}.txt")).collect();
    let mut huge: Vec<&str> = bulk.iter().map(String::as_str).collect();
    huge.extend([a, b, c, d]);
    commit(root, &huge, "format everything");
    // and 120 deletions
    std::fs::remove_dir_all(root.join("bulk")).unwrap();
    commit(root, &["bulk"], "remove the bulk again");
}

const FILE: &str = "pub fn f() {}\n";

async fn history_fixture() -> Fixture {
    Fixture::start_with(
        &[
            ("src/a.rs", FILE),
            ("src/b.rs", FILE),
            ("src/c.rs", FILE),
            ("src/d.rs", FILE),
        ],
        None,
        "src/a.rs",
        Position::new(0, 0),
        make_history,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_with_lists_the_files_changed_in_the_same_commits() {
    let mut fixture = history_fixture().await;
    open_codex(&mut fixture, "src").await;
    cursor_to(&mut fixture, "src/a.rs").await;
    // the walk runs in the background: the section fills when it is done
    until(&mut fixture, "the files coupled to a.rs", |app| {
        right_has(app, SectionKind::ChangesWith, 1)
    })
    .await;
    // b.rs only: its 4 commits of a.rs's 12 (the huge commit is not counted in either number)
    assert_eq!(
        labels(&fixture.harness.app, Role::Right, SectionKind::ChangesWith),
        ["4 of 12 commits"]
    );
    let text = right_text(&fixture.harness.app);
    assert!(text.contains("Changes with (1)"), "{text}");
    assert!(text.contains("b.rs"), "{text}");
    assert!(!text.contains("c.rs") && !text.contains("d.rs"), "{text}");
    // d.rs changes in 3 commits, all with a.rs: not symmetric
    cursor_to(&mut fixture, "src/d.rs").await;
    until(&mut fixture, "a.rs coupled to d.rs", |app| {
        labels(app, Role::Right, SectionKind::ChangesWith) == ["3 of 3 commits"]
    })
    .await;
    assert!(right_says(&fixture.harness.app, "a.rs"));
    // c.rs shares only 2 commits with a.rs, and a.rs is in only 2 of c.rs's commits too:
    // nothing under the thresholds, and it says so
    cursor_to(&mut fixture, "src/c.rs").await;
    until(&mut fixture, "c.rs has none", |app| right_says(app, "none")).await;
    assert!(
        section(&fixture.harness.app, Role::Right, SectionKind::ChangesWith)
            .is_some_and(|section| section.items.is_empty())
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_symbol_found_by_name_has_the_cursor_and_not_a_file_that_changes_with_its() {
    // no server, and the symbols of a.rs not asked yet: its only item is b.rs, below them
    let mut fixture = Fixture::start_with(
        &[
            ("src/a.rs", "pub fn f() {}\n\npub fn wanted() {}\n"),
            ("src/b.rs", FILE),
            ("src/c.rs", FILE),
            ("src/d.rs", FILE),
            ("docs/x.md", "# X\n"),
        ],
        None,
        "docs/x.md",
        Position::new(0, 0),
        make_history,
    )
    .await;
    open_codex(&mut fixture, "docs").await;
    until(&mut fixture, "the names read", |app| {
        let read = |session: &mut vortex_term::codex::session::Session| {
            session.names_read().is_none() && !session.names.is_empty()
        };
        vortex_term::codex::session::with(&app.editor, read).unwrap()
    })
    .await;
    fixture.keys("swanted<ret>").await;
    until(&mut fixture, "the files coupled to a.rs", |app| {
        middle_has(app, SectionKind::ChangesWith, 1)
    })
    .await;
    until(&mut fixture, "the cursor on the symbol", |app| {
        cursor_is(app, "src/a.rs > wanted")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_changes_with_entry_goes_to_that_file_and_ga_comes_back() {
    let mut fixture = history_fixture().await;
    open_codex(&mut fixture, "src").await;
    cursor_to(&mut fixture, "src/a.rs").await;
    // into a.rs: its Changes with is the middle column's last section
    fixture.keys("l").await;
    until(&mut fixture, "b.rs listed under a.rs", |app| {
        middle_has(app, SectionKind::ChangesWith, 1)
    })
    .await;
    cursor_to(&mut fixture, "src/b.rs").await;
    fixture.keys("<ret>").await;
    until(&mut fixture, "at b.rs among its siblings", |app| {
        place_is(app, "src", "src/b.rs")
    })
    .await;
    fixture.keys("ga").await;
    assert!(place_is(&fixture.harness.app, "src/a.rs", "src/b.rs"));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_with_says_there_is_no_git_history_without_a_repository() {
    // (the fixture's `.git` is an empty folder: no history to walk)
    let mut fixture = Fixture::start(
        &[("src/a.rs", FILE), ("src/b.rs", FILE)],
        None,
        "src/a.rs",
        Position::new(0, 0),
    )
    .await;
    open_codex(&mut fixture, "src").await;
    cursor_to(&mut fixture, "src/a.rs").await;
    until(&mut fixture, "the note", |app| {
        right_says(app, "no git history")
    })
    .await;
    assert!(right_says(&fixture.harness.app, "Changes with"));
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// Import cycles

const IMPORTER: &str = "use crate::next::item;\n\npub fn item() {}\n";

/// `a` imports `b`, `b` imports `c`, `c` imports `a` (a cycle), and `d` imports `a` (not in it).
async fn cycle_fixture() -> Fixture {
    let script = |root: &Path| {
        let mut script = Script::new().capabilities(json!({"definitionProvider": true}));
        for (from, to) in [("a", "b"), ("b", "c"), ("c", "a"), ("d", "a")] {
            script = script.definition(
                json!({"uri_suffix": format!("src/{from}.rs"), "line": 0}),
                Fixture::location(root, &format!("src/{to}.rs"), 2, 7, 11),
            );
        }
        script
    };
    Fixture::start(
        &[
            ("src/a.rs", IMPORTER),
            ("src/b.rs", IMPORTER),
            ("src/c.rs", IMPORTER),
            ("src/d.rs", IMPORTER),
        ],
        Some(&script),
        "src/a.rs",
        Position::new(0, 0),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn files_in_an_import_cycle_say_so_and_the_others_do_not() {
    let mut fixture = cycle_fixture().await;
    open_codex(&mut fixture, "src/a.rs").await;
    // a.rs: imports b.rs (in the cycle), imported by c.rs (in the cycle) and d.rs (not)
    until(&mut fixture, "the imports of a.rs", |app| {
        middle_has(app, SectionKind::Imports, 1) && middle_has(app, SectionKind::ImportedBy, 2)
    })
    .await;
    // (the importers of a.rs are known once every file's imports are: the labels follow)
    until(&mut fixture, "the cycle marked", |app| {
        labels(app, Role::Middle, SectionKind::Imports) == ["(cycle dependency)"]
    })
    .await;
    let app = &fixture.harness.app;
    let mut importers = labels(app, Role::Middle, SectionKind::ImportedBy);
    importers.sort();
    assert_eq!(
        importers,
        ["", "(cycle dependency)"],
        "{}",
        middle_text(app)
    );
    let text = middle_text(app);
    assert!(text.contains("(cycle dependency)"), "{text}");
    // d.rs imports a.rs, which is not in a cycle with d.rs: no mark
    cursor_to(&mut fixture, "src/d.rs").await;
    fixture.keys("<ret>").await;
    until(&mut fixture, "at d.rs", |app| {
        place_is(app, "src", "src/d.rs")
    })
    .await;
    fixture.keys("l").await;
    until(&mut fixture, "the imports of d.rs", |app| {
        middle_has(app, SectionKind::Imports, 1)
    })
    .await;
    assert_eq!(
        labels(&fixture.harness.app, Role::Middle, SectionKind::Imports),
        [""]
    );
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_an_import_of_a_cycle_goes_to_that_file_and_ga_comes_back() {
    let mut fixture = cycle_fixture().await;
    open_codex(&mut fixture, "src/a.rs").await;
    until(&mut fixture, "the import of a.rs marked", |app| {
        labels(app, Role::Middle, SectionKind::Imports) == ["(cycle dependency)"]
    })
    .await;
    cursor_to(&mut fixture, "src/b.rs").await;
    fixture.keys("<ret>").await;
    until(&mut fixture, "at b.rs among its siblings", |app| {
        place_is(app, "src", "src/b.rs")
    })
    .await;
    fixture.keys("ga").await;
    assert!(place_is(&fixture.harness.app, "src/a.rs", "src/b.rs"));
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// Implementations, Definition, Type definition

const SHAPE: &str = "pub trait Shape {\n    fn area(&self) -> f64;\n}\n";
const CIRCLE: &str =
    "pub struct Circle;\n\nimpl Shape for Circle {\n    fn area(&self) -> f64 { 0.0 }\n}\n";
const SQUARE: &str =
    "pub struct Square;\n\nimpl Shape for Square {\n    fn area(&self) -> f64 { 1.0 }\n}\n";
const MAIN: &str = "pub fn main() {\n    Circle.area();\n}\n";
const MODEL: &str = "pub struct Holder {\n    pub shape: Circle,\n}\npub const ORIGIN: Circle = Circle;\npub const ALIAS: Circle = Circle;\n";

/// A trait with two implementors and a caller, and a struct with a field and a constant whose
/// types are elsewhere.
pub(super) fn traits_script(root: &Path, references: bool) -> Script {
    let mut capabilities = json!({
        "documentSymbolProvider": true,
        "definitionProvider": true,
        "implementationProvider": true,
        "typeDefinitionProvider": true,
        "callHierarchyProvider": true,
    });
    if references {
        capabilities["referencesProvider"] = json!(true);
    }
    let area = Fixture::item(root, "src/shape.rs", "area", 1, 7, 11);
    let main = Fixture::item(root, "src/main.rs", "main", 0, 7, 11);
    Script::new()
        .capabilities(capabilities)
        .document_symbols_closed(
            "src/shape.rs",
            json!([symbol(
                "Shape",
                INTERFACE,
                (0, 2),
                (0, 10, 15),
                json!([symbol("area", METHOD, (1, 1), (1, 7, 11), json!([]))])
            )]),
        )
        .document_symbols_closed(
            "src/circle.rs",
            json!([symbol("Circle", STRUCT, (0, 0), (0, 11, 17), json!([]))]),
        )
        .document_symbols_closed(
            "src/square.rs",
            json!([symbol("Square", STRUCT, (0, 0), (0, 11, 17), json!([]))]),
        )
        .document_symbols_closed(
            "src/main.rs",
            json!([symbol("main", FUNCTION, (0, 2), (0, 7, 11), json!([]))]),
        )
        .document_symbols_closed(
            "src/model.rs",
            json!([
                symbol(
                    "Holder",
                    STRUCT,
                    (0, 2),
                    (0, 11, 17),
                    json!([symbol("shape", FIELD, (1, 1), (1, 8, 13), json!([]))])
                ),
                symbol("ORIGIN", CONSTANT, (3, 3), (3, 10, 16), json!([])),
                symbol("ALIAS", CONSTANT, (4, 4), (4, 10, 15), json!([])),
            ]),
        )
        // the trait: two implementors; its method: one
        .implementation(
            json!({"uri_suffix": "src/shape.rs", "line": 0}),
            json!([
                Fixture::location(root, "src/circle.rs", 0, 11, 17),
                Fixture::location(root, "src/square.rs", 0, 11, 17),
            ]),
        )
        .implementation(
            json!({"uri_suffix": "src/shape.rs", "line": 1}),
            json!([Fixture::location(root, "src/circle.rs", 0, 11, 17)]),
        )
        // a constant's type, another's definition (elsewhere), the struct's (itself)
        .type_definition(
            json!({"uri_suffix": "src/model.rs", "line": 3}),
            Fixture::location(root, "src/circle.rs", 0, 11, 17),
        )
        .definition(
            json!({"uri_suffix": "src/model.rs", "line": 0}),
            Fixture::location(root, "src/model.rs", 0, 11, 17),
        )
        .definition(
            json!({"uri_suffix": "src/model.rs", "line": 4}),
            Fixture::location(root, "src/circle.rs", 0, 11, 17),
        )
        // the method's callers
        .call_item("src/shape.rs", 1, area.clone())
        .call_item("src/main.rs", 0, main.clone())
        .incoming_calls_in(
            "area",
            "src/shape.rs",
            json!([{"from": main, "fromRanges": [range(1, 11, 15)]}]),
        )
}

pub(super) async fn traits_fixture(references: bool, open: &str) -> Fixture {
    let script = move |root: &Path| traits_script(root, references);
    Fixture::start(
        &[
            ("src/shape.rs", SHAPE),
            ("src/circle.rs", CIRCLE),
            ("src/square.rs", SQUARE),
            ("src/main.rs", MAIN),
            ("src/model.rs", MODEL),
        ],
        Some(&script),
        open,
        Position::new(0, 0),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trait_lists_its_implementations_and_a_method_its_own() {
    let mut fixture = traits_fixture(false, "src/shape.rs").await;
    open_codex(&mut fixture, "src/shape.rs").await;
    until(&mut fixture, "the cursor on the trait", |app| {
        cursor_is(app, "src/shape.rs > Shape")
    })
    .await;
    // the trait's right column: its implementations, asked now it is shown
    until(&mut fixture, "the implementors of Shape", |app| {
        right_has(app, SectionKind::Implementations, 2)
    })
    .await;
    let text = right_text(&fixture.harness.app);
    assert!(text.contains("Implementations (2)"), "{text}");
    assert!(text.contains("Circle") && text.contains("Square"), "{text}");
    // a type is no references provider here: no such heading, and it was never asked
    assert!(!text.contains("References"), "{text}");
    assert_eq!(asked(&fixture, "textDocument/references"), 0);
    // the method of a trait has its own
    fixture.keys("l").await;
    until(&mut fixture, "the cursor on the method", |app| {
        cursor_is(app, "src/shape.rs > Shape > area")
    })
    .await;
    until(&mut fixture, "the implementor of area", |app| {
        right_has(app, SectionKind::Implementations, 1)
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_an_implementation_goes_to_that_symbol_and_ga_comes_back() {
    let mut fixture = traits_fixture(false, "src/shape.rs").await;
    open_codex(&mut fixture, "src/shape.rs").await;
    until(&mut fixture, "the implementors of Shape", |app| {
        cursor_is(app, "src/shape.rs > Shape") && right_has(app, SectionKind::Implementations, 2)
    })
    .await;
    // into the trait: its Implementations are the middle column's
    fixture.keys("l").await;
    until(&mut fixture, "inside the trait", |app| {
        middle_has(app, SectionKind::Implementations, 2)
    })
    .await;
    cursor_to(&mut fixture, "src/square.rs > Square").await;
    fixture.keys("<ret>").await;
    until(&mut fixture, "at Square among its siblings", |app| {
        place_is(app, "src/square.rs", "src/square.rs > Square")
    })
    .await;
    fixture.keys("ga").await;
    assert!(place_is(
        &fixture.harness.app,
        "src/shape.rs > Shape",
        "src/square.rs > Square"
    ));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_constant_shows_its_type_definition_and_its_definition_where_they_are_elsewhere() {
    let mut fixture = traits_fixture(false, "src/model.rs").await;
    open_codex(&mut fixture, "src/model.rs").await;
    // the struct: its definition is itself, so there is no Definition section
    until(&mut fixture, "the cursor on Holder", |app| {
        cursor_is(app, "src/model.rs > Holder")
    })
    .await;
    fixture
        .until_model("the definition of Holder answered", |model, root| {
            let Some(file) = model.file(&root.join("src/model.rs")) else {
                return false;
            };
            model.symbols(file).into_iter().any(|id| {
                model.symbol_path(id).as_deref() == Some("Holder")
                    && matches!(
                        model.related_state(id, vortex_codex::model::Relation::Definition),
                        vortex_codex::model::RelatedState::Ready
                    )
            })
        })
        .await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    let text = right_text(&fixture.harness.app);
    assert!(!text.contains("Definition"), "{text}");
    assert!(!text.contains("Type definition"), "{text}");
    assert!(!text.contains("References"), "{text}");
    // the constant whose type is elsewhere: its Type definition, and no Definition (the
    // server has none for it)
    cursor_to(&mut fixture, "src/model.rs > ORIGIN").await;
    until(&mut fixture, "the type of the constant", |app| {
        right_has(app, SectionKind::TypeDefinition, 1)
    })
    .await;
    let text = right_text(&fixture.harness.app);
    assert!(text.contains("Type definition (1)"), "{text}");
    assert!(text.contains("Circle"), "{text}");
    assert!(!text.contains("Definition (1)"), "{text}");
    // the constant whose definition is elsewhere (a re-export would be): its Definition
    cursor_to(&mut fixture, "src/model.rs > ALIAS").await;
    until(&mut fixture, "the definition of the constant", |app| {
        right_has(app, SectionKind::Definition, 1)
    })
    .await;
    let text = right_text(&fixture.harness.app);
    assert!(text.contains("Definition (1)"), "{text}");
    assert!(text.contains("Circle"), "{text}");
    // into the constant: Enter on its definition goes to that node among its siblings
    fixture.keys("l").await;
    until(&mut fixture, "inside the constant", |app| {
        middle_has(app, SectionKind::Definition, 1)
    })
    .await;
    cursor_to(&mut fixture, "src/circle.rs > Circle").await;
    fixture.keys("<ret>").await;
    until(&mut fixture, "at Circle among its siblings", |app| {
        place_is(app, "src/circle.rs", "src/circle.rs > Circle")
    })
    .await;
    fixture.keys("ga").await;
    assert!(place_is(
        &fixture.harness.app,
        "src/model.rs > ALIAS",
        "src/circle.rs > Circle"
    ));
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// References

const TARGET: &str = "pub fn target() {}\n\npub fn one() {\n    target();\n    target();\n}\n\npub fn two() {\n    target();\n}\n";
const OTHER: &str = "pub fn three() {\n    target();\n}\n";

/// `target` (src/lib.rs) is referenced twice in `one` and once in `two` (src/lib.rs), once in
/// `three` (src/other.rs); the server streams two batches `gap_ms` apart.
async fn references_fixture(gap_ms: u64) -> Fixture {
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
                    [at("src/lib.rs", 8), at("src/other.rs", 1)],
                ]),
                gap_ms,
            )
    };
    Fixture::start(
        &[("src/lib.rs", TARGET), ("src/other.rs", OTHER)],
        Some(&script),
        "src/lib.rs",
        Position::new(0, 0),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn references_stream_in_and_are_grouped_by_file_and_symbol() {
    let mut fixture = references_fixture(2500).await;
    open_codex(&mut fixture, "src/lib.rs").await;
    cursor_to(&mut fixture, "src/lib.rs > target").await;
    // the first batch: two references, the rest still on its way
    until(&mut fixture, "the first batch counted", |app| {
        right_says(app, "References (2) loading...")
    })
    .await;
    // then all four, the heading counting the references and not the symbols they are in
    until(&mut fixture, "the four references", |app| {
        right_says(app, "References (4)") && !right_says(app, "loading...")
    })
    .await;
    // the file with the most references first, a file's by line; each entry says where
    until(&mut fixture, "the entries bound to their symbols", |app| {
        labels(app, Role::Right, SectionKind::References)
            == ["2 times, from line 4", "line 9", "line 2"]
    })
    .await;
    let text = right_text(&fixture.harness.app);
    let at = |name: &str| text.find(name).unwrap_or_else(|| panic!("{name}:\n{text}"));
    // (`three` is a symbol of the other file: its entry is the file while its symbols are unknown)
    let other = text
        .find("three")
        .or(text.find("other.rs"))
        .expect("the other file");
    assert!(at("one") < at("two") && at("two") < other, "{text}");
    // the request carried a token to stream the partial results to
    let log = fixture.log();
    // (the cursor was on `one` first: that request is not the one scripted)
    let requests: Vec<Value> = log
        .requests("textDocument/references")
        .into_iter()
        .filter(|params| params["position"]["line"] == 0)
        .collect();
    assert_eq!(requests.len(), 1, "{requests:#?}");
    assert!(
        requests[0]["partialResultToken"].is_string()
            || requests[0]["partialResultToken"].is_number(),
        "{requests:#?}"
    );
    assert_eq!(requests[0]["context"]["includeDeclaration"], json!(false));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_reference_opens_the_editor_at_its_first_reference() {
    let mut fixture = references_fixture(0).await;
    open_codex(&mut fixture, "src/lib.rs").await;
    cursor_to(&mut fixture, "src/lib.rs > target").await;
    until(&mut fixture, "the references listed", |app| {
        right_says(app, "References (4)")
            && labels(app, Role::Right, SectionKind::References).len() == 3
    })
    .await;
    // into `target`: its References are the middle column's
    fixture.keys("l").await;
    until(&mut fixture, "inside target", |app| {
        place_of(app).is_some_and(|(focus, _)| focus == "src/lib.rs > target")
            && middle_says(app, "References (4)")
    })
    .await;
    // the entry of `two`: its one reference is on line 9 (index 8)
    cursor_to(&mut fixture, "src/lib.rs > two").await;
    fixture.keys("<ret>").await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    assert!(
        codex_of(&fixture.harness.app).is_none(),
        "Codex is still open"
    );
    let (path, line) = editor_place(&fixture.harness.app);
    assert!(path.ends_with("src/lib.rs"), "{path}");
    assert_eq!(line, 8);
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// Capability gating

#[tokio::test(flavor = "multi_thread")]
async fn sections_the_server_cannot_answer_are_left_out_and_never_asked() {
    // the same trait, but the server does not advertise references nor implementations
    let script = |root: &Path| {
        let mut script = traits_script(root, false);
        // (the script's capabilities, less the implementations)
        script = script.capabilities(json!({
            "documentSymbolProvider": true,
            "definitionProvider": true,
            "typeDefinitionProvider": true,
            "callHierarchyProvider": true,
        }));
        script
    };
    let mut fixture = Fixture::start(
        &[
            ("src/shape.rs", SHAPE),
            ("src/circle.rs", CIRCLE),
            ("src/square.rs", SQUARE),
            ("src/main.rs", MAIN),
            ("src/model.rs", MODEL),
        ],
        Some(&script),
        "src/shape.rs",
        Position::new(0, 0),
    )
    .await;
    open_codex(&mut fixture, "src/shape.rs").await;
    until(&mut fixture, "the trait's sections", |app| {
        cursor_is(app, "src/shape.rs > Shape") && right_says(app, "Callers")
    })
    .await;
    // into the trait too: its method's sections
    fixture.keys("l").await;
    fixture.harness.pump_for(Duration::from_millis(600)).await;
    for text in [
        right_text(&fixture.harness.app),
        middle_text(&fixture.harness.app),
    ] {
        assert!(!text.contains("Implementations"), "{text}");
        assert!(!text.contains("References"), "{text}");
    }
    assert_eq!(asked(&fixture, "textDocument/implementation"), 0);
    assert_eq!(asked(&fixture, "textDocument/references"), 0);
    // a server that does advertise them is asked (the same script, with them)
    fixture.finish().await;
    let mut fixture = traits_fixture(true, "src/shape.rs").await;
    open_codex(&mut fixture, "src/shape.rs").await;
    until(&mut fixture, "the trait's implementations", |app| {
        right_has(app, SectionKind::Implementations, 2)
    })
    .await;
    until(&mut fixture, "the references section", |app| {
        right_says(app, "References")
    })
    .await;
    assert!(asked(&fixture, "textDocument/references") > 0);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_server_there_are_no_references_nor_implementations() {
    let mut fixture = Fixture::start(
        &[("src/lib.rs", TARGET), ("src/other.rs", OTHER)],
        None,
        "src/lib.rs",
        Position::new(0, 0),
    )
    .await;
    open_codex(&mut fixture, "src/lib.rs").await;
    until(&mut fixture, "a function's sections", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor.contains(" > "))
            && right_says(app, "no server for calls")
    })
    .await;
    // (a moment for anything that would come late)
    fixture.harness.pump_for(Duration::from_millis(300)).await;
    for text in [
        right_text(&fixture.harness.app),
        middle_text(&fixture.harness.app),
    ] {
        assert!(!text.contains("References"), "{text}");
        assert!(!text.contains("Implementations"), "{text}");
        assert!(!text.contains("Type definition"), "{text}");
    }
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// A package as a node, its docs, `:codex-browse`

const LIB_USES: &str =
    "use serde_like::thing;\nuse serde_like::thing;\n\npub fn first() {\n    thing();\n}\n";
const OTHER_USE: &str = "use serde_like::thing;\n\npub fn second() {\n    thing();\n}\n";

/// Two files import `thing` of a package outside the repository (two sites and one); hover
/// answers for any place of the repository.
async fn package_fixture(dep: &Dependency) -> Fixture {
    package_fixture_with(dep, |script| script).await
}

async fn package_fixture_with(dep: &Dependency, slow: fn(Script) -> Script) -> Fixture {
    let dep_root = dep.root.clone();
    let script = move |root: &Path| {
        let here = root.display().to_string();
        let mut script = Script::new().capabilities(json!({
            "definitionProvider": true,
            "hoverProvider": true,
        }));
        for (file, lines) in [("src/lib.rs", 2), ("src/other.rs", 1)] {
            for line in 0..lines {
                script = script.definition(
                    json!({"uri_suffix": file, "uri_contains": here, "line": line}),
                    Fixture::location(&dep_root, "src/lib.rs", 0, 7, 12),
                );
            }
        }
        slow(script.hover(
            json!({"uri_contains": here}),
            "thing: the documented function",
        ))
    };
    Fixture::start(
        &[("src/lib.rs", LIB_USES), ("src/other.rs", OTHER_USE)],
        Some(&script),
        "src/lib.rs",
        Position::new(0, 0),
    )
    .await
}

/// Codex on `src/lib.rs` with the cursor on its package, then Enter: inside the package.
async fn into_the_package(fixture: &mut Fixture) {
    open_codex(fixture, "src/lib.rs").await;
    until(fixture, "the package listed", |app| {
        middle_has(app, SectionKind::Dependencies, 1)
    })
    .await;
    cursor_to(fixture, "serde_like").await;
    fixture.keys("<ret>").await;
    until(fixture, "inside the package", |app| {
        place_of(app).is_some_and(|(focus, _)| focus == "serde_like")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_dependency_goes_into_the_package_and_ga_comes_back() {
    let dep = Dependency::new();
    let mut fixture = package_fixture(&dep).await;
    into_the_package(&mut fixture).await;
    // who imports it (with the sites), and which parts of it are used (with the places)
    until(&mut fixture, "the importers and the parts", |app| {
        middle_has(app, SectionKind::ImportedBy, 2) && middle_has(app, SectionKind::Used, 1)
    })
    .await;
    let app = &fixture.harness.app;
    let mut importers = labels(app, Role::Middle, SectionKind::ImportedBy);
    importers.sort();
    assert_eq!(importers, ["1 site", "2 sites"], "{}", middle_text(app));
    assert_eq!(
        labels(app, Role::Middle, SectionKind::Used),
        ["3 places"],
        "{}",
        middle_text(app)
    );
    let text = middle_text(app);
    assert!(
        text.contains("Imported by (2)") && text.contains("Used (1)"),
        "{text}"
    );
    assert!(text.contains("thing"), "{text}");
    // `ga` goes back to where Enter was pressed
    fixture.keys("ga").await;
    assert!(
        place_is(&fixture.harness.app, "src/lib.rs", "serde_like"),
        "{:?}",
        place_of(&fixture.harness.app)
    );
    // and `l` goes into a package as well (`h` comes back)
    fixture.keys("l").await;
    until(&mut fixture, "inside the package again", |app| {
        place_of(app).is_some_and(|(focus, _)| focus == "serde_like")
    })
    .await;
    fixture.keys("h").await;
    until(&mut fixture, "out of the package", |app| {
        place_of(app).is_some_and(|(focus, _)| focus != "serde_like")
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_used_part_shows_its_documentation() {
    let dep = Dependency::new();
    let mut fixture = package_fixture(&dep).await;
    into_the_package(&mut fixture).await;
    until(&mut fixture, "the used part", |app| {
        middle_has(app, SectionKind::Used, 1)
    })
    .await;
    cursor_where(&mut fixture, "the part", |cursor| cursor.contains("thing")).await;
    fixture.keys("<ret>").await;
    // the server's hover at a place of the repository that imports the part, in a popup
    until(&mut fixture, "the documentation", |app| {
        app.editor.language_servers.iter_clients().count() > 0
            && format!("{:?}", super::git_log::screen_rows(app)).contains("the documented function")
    })
    .await;
    let log = fixture.log();
    let hovers = log.requests("textDocument/hover");
    assert_eq!(hovers.len(), 1, "{hovers:#?}");
    let uri = hovers[0]["textDocument"]["uri"].as_str().unwrap();
    let root = fixture.root.display().to_string();
    assert!(
        uri.contains(&root),
        "{uri}: a place of the repository, not of the package"
    );
    // Codex stays open behind the popup
    assert!(codex_of(&fixture.harness.app).is_some());
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_browse_opens_the_package_once_it_is_known_and_the_dependencies_without_a_name() {
    let dep = Dependency::new();
    let mut fixture = package_fixture(&dep).await;
    // a name of a package the session doesn't know yet: the file's Dependencies, then the
    // package once an answer points into it
    fixture.keys(":codex-browse serde_like<ret>").await;
    until(&mut fixture, "the package as the node", |app| {
        place_of(app).is_some_and(|(focus, _)| focus == "serde_like")
    })
    .await;
    until(&mut fixture, "its importers and parts", |app| {
        middle_has(app, SectionKind::Used, 1)
    })
    .await;
    // the session knows it now
    assert!(vortex_term::codex::packages(&fixture.harness.app.editor)
        .contains(&"serde_like".to_string()));
    // leave, and without a name: the buffer's file, the cursor in its Dependencies
    fixture.keys("V").await;
    assert!(codex_of(&fixture.harness.app).is_none());
    fixture.keys(":codex-browse<ret>").await;
    until(&mut fixture, "the dependencies of the buffer", |app| {
        place_is(app, "src/lib.rs", "serde_like")
    })
    .await;
    // and with the known name again: the package at once
    fixture.keys("V:codex-browse serde_like<ret>").await;
    until(&mut fixture, "the package again", |app| {
        place_of(app).is_some_and(|(focus, _)| focus == "serde_like")
    })
    .await;
    // one that nothing imports: said, once every import was answered
    fixture.keys("V:codex-browse nowhere<ret>").await;
    until(&mut fixture, "that there is none", |app| {
        super::git_log::status(app) == "No import leads to a package called 'nowhere'"
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_says_that_it_looks_for_a_package_no_import_has_led_to_yet() {
    let dep = Dependency::new();
    let slow = |script: Script| script.delay("textDocument/definition", 1000);
    let mut fixture = package_fixture_with(&dep, slow).await;
    fixture.keys(":codex-browse serde_like<ret>").await;
    let says = |app: &Application| {
        let rows = super::git_log::screen_rows(app);
        rows.iter()
            .any(|row| row.contains("looking for serde_like"))
    };
    until(&mut fixture, "what it waits for", says).await;
    until(&mut fixture, "the package, and no more of it", |app| {
        place_of(app).is_some_and(|(focus, _)| focus == "serde_like") && !says(app)
    })
    .await;
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
// Atlas

#[tokio::test(flavor = "multi_thread")]
async fn the_atlas_draws_a_trait_with_its_callers_and_its_implementations() {
    let mut fixture = traits_fixture(false, "src/shape.rs").await;
    open_codex(&mut fixture, "src/shape.rs").await;
    // the method of the trait: callers on the left, implementations on the right
    fixture.keys("l").await;
    until(&mut fixture, "the cursor on the method", |app| {
        cursor_is(app, "src/shape.rs > Shape > area")
    })
    .await;
    until(&mut fixture, "the relations of the method", |app| {
        minimap_of(app).is_some_and(|map| {
            map.mode == Mode::Relations
                && map.to_text().contains("relations of area()")
                && map.sides[0].0.len() == 1
                && map.sides[1].0.len() == 1
        })
    })
    .await;
    let text = minimap_of(&fixture.harness.app).unwrap().to_text();
    assert!(text.contains("main"), "{text}");
    assert!(text.contains("Circle"), "{text}");
    // the trait itself: its implementations (two)
    fixture.keys("h").await;
    until(&mut fixture, "the cursor on the trait", |app| {
        cursor_is(app, "src/shape.rs > Shape")
    })
    .await;
    until(&mut fixture, "the relations of the trait", |app| {
        minimap_of(app).is_some_and(|map| {
            map.mode == Mode::Relations
                && map.to_text().contains("relations of Shape")
                && map.sides[1].0.len() == 2
        })
    })
    .await;
    let text = minimap_of(&fixture.harness.app).unwrap().to_text();
    assert!(text.contains("Circle") && text.contains("Square"), "{text}");
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_caller_goes_to_it_and_ga_comes_back() {
    let mut fixture = traits_fixture(false, "src/shape.rs").await;
    open_codex(&mut fixture, "src/shape.rs").await;
    fixture.keys("l").await;
    until(&mut fixture, "inside the trait", |app| {
        cursor_is(app, "src/shape.rs > Shape > area")
    })
    .await;
    // into the method: its Callers are the middle column's
    fixture.keys("l").await;
    until(&mut fixture, "the caller listed", |app| {
        middle_has(app, SectionKind::Callers, 1)
    })
    .await;
    cursor_to(&mut fixture, "src/main.rs > main").await;
    fixture.keys("<ret>").await;
    until(&mut fixture, "at main among its siblings", |app| {
        place_is(app, "src/main.rs", "src/main.rs > main")
    })
    .await;
    fixture.keys("ga").await;
    assert!(place_is(
        &fixture.harness.app,
        "src/shape.rs > Shape > area",
        "src/main.rs > main"
    ));
    fixture.finish().await;
}

// ---------------------------------------------------------------------------------------------
