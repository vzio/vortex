//! What a large file costs: its syntax tree is made in the background, after the text is on
//! screen, and saving it doesn't read it back.

use super::{hex_view::*, *};
use vortex_view::doc;

fn rust_file(size: usize) -> (tempfile::TempDir, std::path::PathBuf) {
    let line = "fn name() -> usize { 1 }\n";
    file_with("large.rs", line.repeat(size / line.len()).as_bytes())
}

async fn session_on(path: &std::path::Path) -> Session {
    let app = helpers::AppBuilder::new()
        .with_file(path, None)
        .build()
        .unwrap();
    Session::new(app)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_text_is_parsed_after_it_is_shown() {
    let (_dir, path) = rust_file(300 * 1024);
    let mut session = session_on(&path).await;
    // opened, and no tree yet: whoever opens it didn't wait for one
    assert!(doc!(session.app.editor).is_unparsed());
    assert!(doc!(session.app.editor).syntax().is_none());
    // edited before the first tree is there: the tree is that of the text now
    session.keys("O// first<esc>").await;
    session
        .wait_for("the tree", |app| doc!(app.editor).syntax().is_some())
        .await;
    let doc = doc!(session.app.editor);
    let tree = doc.syntax().unwrap().tree();
    assert_eq!(
        tree.root_node().end_byte() as usize,
        doc.text().len_bytes(),
        "the tree is of another text"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_text_is_parsed_at_once() {
    let (_dir, path) = rust_file(10 * 1024);
    let session = session_on(&path).await;
    assert!(doc!(session.app.editor).syntax().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_text_too_large_to_highlight_says_so() {
    let (_dir, path) = rust_file(33 * 1024 * 1024);
    let mut session = session_on(&path).await;
    session
        .wait_for("the message", |app| {
            status(app).ends_with("large.rs is too large to highlight")
        })
        .await;
    assert!(doc!(session.app.editor).syntax().is_none());
    // said once, and it can be edited
    session.keys("O// first<esc>").await;
    assert!(doc!(session.app.editor)
        .text()
        .slice(..)
        .line(0)
        .to_string()
        .starts_with("// first"));
    assert!(!doc!(session.app.editor).is_unparsed());
}

/// Collecting the words of a large text to complete them would take seconds, and hold on to every
/// large text opened and closed meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn the_words_of_a_large_text_are_not_collected() {
    assert!(!collects_words(5 * 1024 * 1024).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_words_of_other_texts_are_collected() {
    assert!(collects_words(1024 * 1024).await);
}

/// Whether the words of a text of this size are collected. (Once per test: an application takes the
/// jobs of its runtime.)
async fn collects_words(size: usize) -> bool {
    let (_dir, path) = rust_file(size);
    let mut config = helpers::test_config();
    config.editor.word_completion.enable = true;
    let app = helpers::AppBuilder::new()
        .with_config(config)
        .with_file(&path, None)
        .build()
        .unwrap();
    let mut session = Session::new(app);
    session
        .wait_for("the text", |app| doc!(app.editor).text().len_bytes() > 1)
        .await;
    let collects = doc!(session.app.editor).has_words_indexed();
    collects
}

/// A line too long to wrap and to highlight: one row, drawn right wherever the view is on it.
#[tokio::test(flavor = "multi_thread")]
async fn a_line_too_long_to_wrap_is_one_row() {
    let numbers: String = (0..50_000).map(|n| format!("{n:06} ")).collect();
    let text = format!("// {numbers}end\n// second line\n");
    let (_dir, path) = file_with("long.rs", text.as_bytes());
    let mut config = helpers::test_config();
    config.editor.soft_wrap.enable = Some(true);
    let app = helpers::AppBuilder::new()
        .with_config(config)
        .with_file(&path, None)
        .build()
        .unwrap();
    let mut session = Session::new(app);
    session
        .wait_for("the message", |app| {
            status(app).ends_with("long.rs has lines too long to highlight")
        })
        .await;
    let rows = screen_rows(&session.app);
    assert!(rows[0].contains("// 000000 000001"), "{rows:#?}");
    assert!(rows[1].contains("// second line"), "{rows:#?}");
    session.keys("gl").await;
    let rows = screen_rows(&session.app);
    assert!(rows[0].contains("049998 049999 end"), "{rows:#?}");
    // typed at the end, and at the start
    session.keys("a!<esc>ggi*<esc>").await;
    let rows = screen_rows(&session.app);
    assert!(rows[0].contains("*// 000000 000001"), "{rows:#?}");
    let line = doc!(session.app.editor).text().line(0).to_string();
    assert!(line.ends_with("049999 end!\n"));
}
