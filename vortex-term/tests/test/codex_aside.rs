//! Codex: tests weigh nothing in the Index, and are drawn faded, last in their column.

use vortex_core::Position;
use vortex_term::application::Application;
use vortex_term::codex::Codex;

use super::codex_facts::Fixture;
use super::codex_index::{column, settled};
use super::codex_list::until;
use super::codex_streaming::codex_of;
use super::git_log::screen_rows;

const CODE: &str = "pub fn work() {}\n";

/// Whether the list's row of `name` has the colour of what stands aside.
fn is_faded(app: &Application, name: &str) -> bool {
    let aside = app.editor.theme.get("ui.text.inactive").fg;
    assert!(aside.is_some());
    let index = codex_of(app).and_then(Codex::index).expect("the Index");
    let list = index.middle().unwrap();
    let rows = screen_rows(app);
    let mut places = rows.iter().enumerate().flat_map(|(y, row)| {
        let found = row.match_indices(name);
        found.map(move |(at, _)| (row[..at].chars().count(), y as u16))
    });
    places.any(|(x, y)| {
        (list.x..list.x + list.width).contains(&x)
            && app.screen().get(x as u16, y).unwrap().style().fg == aside
    })
}

async fn open(files: &[(&str, &str)], tests: Option<&[&str]>, folder: &str) -> Fixture {
    let configure = |config: &mut vortex_term::config::Config| {
        if let Some(tests) = tests {
            config.editor.codex.tests = tests.iter().map(|test| test.to_string()).collect();
        }
    };
    let at = Position::new(0, 0);
    let mut fixture = Fixture::build(files, None, None, files[0].0, at, |_| {}, configure).await;
    let root = fixture.root.clone();
    let command = format!(":codex {}/{folder}<ret>", root.display());
    fixture.keys(&command).await;
    until(&mut fixture, "the order settled", settled).await;
    fixture
}

#[tokio::test(flavor = "multi_thread")]
async fn test_files_come_last_faded_and_numbered() {
    let long = "pub fn check() {}\n".repeat(50);
    let files = [
        ("src/work.rs", CODE),
        ("src/work_test.rs", &*long),
        ("src/tests/more.rs", &*long),
    ];
    let mut fixture = open(&files, None, "src").await;
    let app = &fixture.harness.app;
    assert_eq!(column(app), ["work.rs", "tests", "work_test.rs"]);
    assert!(is_faded(app, "work_test.rs") && !is_faded(app, "work.rs"));
    // its number goes to it, and in it everything is there
    fixture.keys("3").await;
    let place = super::codex_streaming::place_of(&fixture.harness.app).unwrap();
    assert_eq!(place.1, "src/work_test.rs");
    fixture.finish().await;

    // with a list of one's own
    let mut fixture = open(&files, Some(&["work.rs"]), "src").await;
    let app = &fixture.harness.app;
    assert_eq!(column(app), ["tests", "work_test.rs", "work.rs"]);
    fixture.keys("j").await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_weighs_its_code_and_its_test_module_is_faded() {
    let tested = format!(
        "pub fn small() {{}}\n\n#[cfg(test)]\nmod checks {{\n{}}}\n",
        "    fn one() {}\n".repeat(60)
    );
    let code = "pub fn big() {\n    small();\n    small();\n}\n";
    let files = [("src/big.rs", code), ("src/tested.rs", &*tested)];
    let mut fixture = open(&files, None, "src").await;
    assert_eq!(column(&fixture.harness.app), ["big.rs", "tested.rs"]);
    fixture.keys("j").await;
    let rows = fixture.rows().join("\n");
    assert!(rows.contains("63 loc of tests"), "{rows}");
    fixture.keys("l").await;
    until(&mut fixture, "the file's symbols", |app| {
        column(app).starts_with(&["small".to_string(), "checks".to_string()])
    })
    .await;
    let app = &fixture.harness.app;
    assert!(is_faded(app, "checks"), "{:#?}", screen_rows(app));
    assert!(!is_faded(app, "small"));
    fixture.finish().await;
}
