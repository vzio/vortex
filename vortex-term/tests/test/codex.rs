//! Codex: opening (`V`, `Space V`, `:codex`, the dashboard's `c`), the keys (`Enter`,
//! `Esc`, `V`, search, history) and the session (kept in
//! memory after closing, an edited buffer invalidated). No language server here: the files'
//! functions come from their tags query; the facts from a server are in
//! `codex_facts.rs`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use vortex_term::codex::{session, Codex};

use super::git_log::{screen_rows, Session};
use super::helpers::{kinds, test_config, AppBuilder};

/// A small Rust repository: two folders, a few files with functions, a README and an image.
pub(super) fn repo() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::create_dir_all(root.join("src/net")).unwrap();
    std::fs::create_dir_all(root.join("docs")).unwrap();
    let functions = |names: &[&str]| -> String {
        names
            .iter()
            .map(|name| format!("pub fn {name}() {{\n    let x = 1;\n    let y = x + 1;\n}}\n\n"))
            .collect()
    };
    std::fs::write(root.join("src/main.rs"), functions(&["main", "run"])).unwrap();
    std::fs::write(
        root.join("src/lib.rs"),
        functions(&["init", "close", "flush"]),
    )
    .unwrap();
    std::fs::write(
        root.join("src/net/http.rs"),
        functions(&["get", "send", "post"]),
    )
    .unwrap();
    std::fs::write(
        root.join("src/net/tcp.rs"),
        functions(&["connect", "listen"]),
    )
    .unwrap();
    std::fs::write(root.join("README.md"), "# Demo\n\nA demo.\n").unwrap();
    std::fs::write(root.join("docs/logo.png"), [0u8; 2048]).unwrap();
    (dir, root)
}

/// A session on `file` of the repository, the cursor on `line` (from 1), with the default
/// theme (the log's test theme has too few scopes for highlighted code).
pub(super) fn open_at(root: &std::path::Path, file: &str, line: usize) -> Session {
    let app = AppBuilder::new()
        .with_config(test_config())
        .with_file(
            root.join(file),
            Some(vortex_core::Position::new(line - 1, 4)),
        )
        .build()
        .unwrap();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    Session {
        app,
        tx,
        input: tokio_stream::wrappers::UnboundedReceiverStream::new(rx),
        from_here: false,
    }
}

pub(super) fn codex(session: &Session) -> Option<&Codex> {
    let screen = session.app.editor.focused_screen()?;
    (screen.kind == kinds::CODEX).then_some(())?;
    screen.state::<Codex>()
}

/// The focus and the cursor, as paths (`src/net`, `src/net/http.rs > send`).
pub(super) fn place(session: &Session) -> Option<(String, String)> {
    codex(session)?.focus_and_cursor(&session.app.editor)
}

impl Session {
    /// Runs the editor until Codex's focus and cursor are these.
    pub(super) async fn wait_for_place(&mut self, focus: &str, cursor: &str) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.run_for(Duration::from_millis(30)).await;
            let now = place(self);
            if now == Some((focus.to_string(), cursor.to_string())) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for focus {focus:?} and cursor {cursor:?}: {now:?}\n{}",
                screen_rows(&self.app).join("\n")
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn v_opens_the_file_with_the_cursor_on_the_function_under_the_editor_cursor() {
    let (_dir, root) = repo();
    // line 7 is in `send`
    let mut session = open_at(&root, "src/net/http.rs", 7);
    session.keys("V").await;
    session
        .wait_for_place("src/net/http.rs", "src/net/http.rs > send")
        .await;
    // the info line says what the cursor is on
    let rows = screen_rows(&session.app);
    assert!(
        rows.iter()
            .any(|row| row.contains("send") && row.contains("loc")),
        "{rows:#?}"
    );
    // `V` leaves from any zoom, back to the buffer
    session.keys("V").await;
    assert!(codex(&session).is_none());
    assert!(session.app.editor.focused_screen().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn v_on_markdown_is_still_the_render_mode() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "README.md", 1);
    let kind = |session: &Session| {
        session
            .app
            .editor
            .focused_screen()
            .map(|screen| screen.kind)
    };
    session.run_for(Duration::from_millis(30)).await;
    // (a Markdown file named at startup may open rendered: `V` toggles either way)
    let before = kind(&session);
    session.keys("V").await;
    let after = kind(&session);
    assert_ne!(before, after);
    assert!(before == Some(kinds::PAGE) || after == Some(kinds::PAGE));
    session.keys("V").await;
    assert_eq!(kind(&session), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn space_v_opens_the_folder_with_the_cursor_on_the_file() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "src/net/tcp.rs", 1);
    session.keys("<space>V").await;
    session.wait_for_place("src/net", "src/net/tcp.rs").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_command_opens_the_repository_or_a_path() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "src/main.rs", 1);
    session.keys(":codex<ret>").await;
    // the Index puts the cursor on the first item (folders first, the heaviest first)
    session.wait_for_place("", "src").await;
    session.keys("V").await;
    session
        .keys(&format!(":codex {}/src/net<ret>", root.display()))
        .await;
    session.wait_for_place("src/net", "src/net/http.rs").await;
    session.keys("V:codex nowhere/at/all<ret>").await;
    assert!(codex(&session).is_none());
    let status = super::git_log::status(&session.app);
    assert!(status.contains("No such file or folder"), "{status}");
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_goes_in_and_esc_goes_out_then_leaves() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "src/main.rs", 1);
    session
        .keys(&format!(":codex {}/src/net<ret>", root.display()))
        .await;
    session.wait_for_place("src/net", "src/net/http.rs").await;
    // Esc: one level out, the cursor on where it came from
    session.keys("<esc>").await;
    session.wait_for_place("src", "src/net").await;
    // Enter on a folder: into it, the cursor on its first item
    session.keys("<ret>").await;
    session.wait_for_place("src/net", "src/net/http.rs").await;
    session.keys("<esc><esc>").await;
    session.wait_for_place("", "src").await;
    // at the top, Esc leaves Codex
    session.keys("<esc>").await;
    assert!(codex(&session).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn slash_finds_as_s_does() {
    let (_dir, root) = repo();
    let mut session = open_src(&root).await;
    session.keys("/tcp<ret>").await;
    session.wait_for_place("src/net", "src/net/tcp.rs").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_function_opens_the_editor_at_its_line() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "src/net/http.rs", 13);
    session.keys("V").await;
    session
        .wait_for_place("src/net/http.rs", "src/net/http.rs > post")
        .await;
    session.keys("<ret>").await;
    assert!(codex(&session).is_none());
    let (view, doc) = vortex_view::current_ref!(session.app.editor);
    assert!(doc.path().unwrap().ends_with("src/net/http.rs"));
    let text = doc.text().slice(..);
    let line = text.char_to_line(doc.selection(view.id).primary().cursor(text));
    assert_eq!(line, 10, "the line of `pub fn post`");
}

#[tokio::test(flavor = "multi_thread")]
async fn history_and_help() {
    let (_dir, root) = repo();
    let mut session = open_src(&root).await;
    // `s` finds a node by name: its parent focused, the cursor on it
    session.keys("stcp<ret>").await;
    session.wait_for_place("src/net", "src/net/tcp.rs").await;
    // `ga` swaps with the last place, and back
    session.keys("ga").await;
    session.wait_for_place("src", "src/net").await;
    session.keys("ga").await;
    session.wait_for_place("src/net", "src/net/tcp.rs").await;

    // `?` shows the keys in a box, not in the status line
    session.keys("?").await;
    let rows = screen_rows(&session.app);
    assert!(
        rows.iter().any(|row| row.contains("the code beside, down")),
        "{rows:#?}"
    );
    assert!(super::git_log::status(&session.app).is_empty());
}

async fn until_rows(session: &mut Session, wanted: &[&str]) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let rows = screen_rows(&session.app).join("\n");
        if wanted.iter().all(|wanted| rows.contains(wanted)) {
            return;
        }
        assert!(Instant::now() < deadline, "{wanted:?} in {rows}");
        session.run_for(Duration::from_millis(30)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn s_finds_what_was_never_looked_at_and_tells_namesakes_apart() {
    let (_dir, root) = repo();
    std::fs::create_dir_all(root.join("docs/tool")).unwrap();
    std::fs::write(root.join("docs/tool/http.rs"), "pub fn post() {}\n").unwrap();
    let mut session = open_at(&root, "README.md", 1);
    let command = format!(":codex {}/docs<ret>", root.display());
    session.keys(&command).await;
    session.wait_for_place("docs", "docs/tool").await;
    let deadline = Instant::now() + Duration::from_secs(20);
    let reading = |session: &Session| {
        let editor = &session.app.editor;
        session::with(editor, |session| session.names_read().is_some()).unwrap()
    };
    while reading(&session) {
        assert!(Instant::now() < deadline);
        session.run_for(Duration::from_millis(30)).await;
    }
    // a function of a file that nothing asked about
    session.keys("ssend<ret>").await;
    session
        .wait_for_place("src/net/http.rs", "src/net/http.rs > send")
        .await;
    // what several have is offered by its path, and found by it
    session.keys("shttp").await;
    until_rows(&mut session, &["  src/net", "  docs/tool"]).await;
    session.keys("<esc>stool/http.rs<ret>").await;
    session
        .wait_for_place("docs/tool", "docs/tool/http.rs")
        .await;
    // nothing by that name: said, and the cursor stays
    session.keys("snowhere<ret>").await;
    until_rows(&mut session, &["nothing has these words"]).await;
    session.keys("<esc>").await;
    assert_eq!(place(&session).unwrap().1, "docs/tool/http.rs");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_session_stays_after_closing_and_an_edit_invalidates_its_file() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "src/net/http.rs", 1);
    session.keys("V").await;
    session
        .wait_for_place("src/net/http.rs", "src/net/http.rs > get")
        .await;
    assert_eq!(
        session::with(&session.app.editor, |s| s.is_running()),
        Some(true)
    );
    session.keys("V").await;
    // closed: the model stays, nothing runs
    assert_eq!(
        session::with(&session.app.editor, |s| s.is_running()),
        Some(false)
    );
    let functions = |session: &mut Session| {
        session::with(&session.app.editor, |s| {
            let model = s.model.as_ref()?;
            let file = model.file(&model.root.join("src/net/http.rs"))?;
            Some(
                model
                    .symbols(file)
                    .into_iter()
                    .map(|id| model.node(id).name.clone())
                    .collect::<Vec<_>>(),
            )
        })
        .flatten()
        .unwrap_or_default()
    };
    assert_eq!(functions(&mut session), ["get", "send", "post"]);
    // an edit: a new function at the top
    session.keys("Opub fn head() {}<esc>").await;
    session.keys("V").await;
    session
        .wait_for_place("src/net/http.rs", "src/net/http.rs > head")
        .await;
    assert_eq!(functions(&mut session), ["head", "get", "send", "post"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_cursor_stays_on_its_symbol_when_the_file_is_asked_again() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "src/net/http.rs", 1);
    session.keys("V").await;
    session
        .wait_for_place("src/net/http.rs", "src/net/http.rs > get")
        .await;
    session.keys("j").await;
    let (focus, cursor) = place(&session).unwrap();
    assert_ne!(cursor, "src/net/http.rs > get");
    let first = |session: &Session| {
        session::with(&session.app.editor, |s| {
            let model = s.model.as_ref().unwrap();
            model
                .symbols(model.file(&root.join("src/net/http.rs")).unwrap())
                .first()
                .copied()
        })
        .flatten()
    };
    let before = first(&session);
    // its symbols are new nodes, a line further down
    let path = root.join("src/net/http.rs");
    let editor = &mut session.app.editor;
    let (doc, view) = editor
        .documents()
        .map(|doc| (doc.id(), *doc.selections().keys().next().unwrap()))
        .next()
        .unwrap();
    let doc = editor.document_mut(doc).unwrap();
    assert_eq!(doc.path().unwrap(), &path);
    let line = [(0, 0, Some("\n".into()))].into_iter();
    let edit = vortex_core::Transaction::change(doc.text(), line);
    doc.apply(&edit, view);
    let deadline = Instant::now() + Duration::from_secs(20);
    while first(&session).is_none_or(|now| Some(now) == before) {
        assert!(Instant::now() < deadline, "the symbols weren't asked again");
        session.run_for(Duration::from_millis(30)).await;
    }
    session.wait_for_place(&focus, &cursor).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_without_code_show_their_size() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "src/main.rs", 1);
    session
        .keys(&format!(":codex {}/docs/logo.png<ret>", root.display()))
        .await;
    session
        .wait_for_place("docs/logo.png", "docs/logo.png")
        .await;
    let rows = screen_rows(&session.app);
    assert!(rows.iter().any(|row| row.contains("2 KB")), "{rows:#?}");
    // what is below a data file: only the files that change with it (no git here)
    assert!(
        rows.iter().any(|row| row.contains("Changes with")),
        "{rows:#?}"
    );
    assert!(
        rows.iter().any(|row| row.contains("no git history")),
        "{rows:#?}"
    );
}

/// Opens Codex on `src` of the repository (the Index puts the cursor on `src/net`, its first
/// item) and lets it draw.
async fn open_src(root: &std::path::Path) -> Session {
    let mut session = open_at(root, "src/main.rs", 1);
    session
        .keys(&format!(":codex {}/src<ret>", root.display()))
        .await;
    session.wait_for_place("src", "src/net").await;
    session.run_for(Duration::from_millis(60)).await;
    session
}

#[tokio::test(flavor = "multi_thread")]
async fn a_path_that_codex_leaves_out_is_said() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "README.md", 1);
    let command = format!(":codex {}/.git<ret>", root.display());
    session.keys(&command).await;
    session.wait_for_place("", "src").await;
    assert_eq!(
        super::git_log::status(&session.app),
        "Codex leaves out .git: hidden or ignored"
    );
}
