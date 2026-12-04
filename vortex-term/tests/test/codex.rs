//! Codex (this fork): opening (`V`, `Space V`, `:codex`, the dashboard's `c`), the keys
//! (moving without re-centring, `Enter`, `Esc`, `V`, zoom, search, history, toggles) and the
//! session (kept in memory after closing, an edited buffer invalidated). No language server
//! here: the files' functions come from their tags query; the facts from a server are in
//! `codex_facts.rs`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use vortex_codex_layout::{Cell, Class, Hue};
use vortex_term::codex::{session, Codex};
use vortex_view::screen::ScreenKind;

use super::git_log::{screen_rows, Session};
use super::helpers::{test_config, AppBuilder};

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
    }
}

pub(super) fn codex(session: &Session) -> Option<&Codex> {
    let screen = session.app.editor.focused_screen()?;
    (screen.kind == ScreenKind::Codex).then_some(())?;
    screen.state::<Codex>()
}

/// The focus and the cursor, as paths (`src/net`, `src/net/http.rs > send`).
pub(super) fn place(session: &Session) -> Option<(String, String)> {
    codex(session)?.focus_and_cursor()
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
    assert!(before == Some(ScreenKind::Markdown) || after == Some(ScreenKind::Markdown));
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
    session.wait_for_place("", "").await;
    session.keys("V").await;
    session
        .keys(&format!(":codex {}/src/net<ret>", root.display()))
        .await;
    session.wait_for_place("src/net", "src/net").await;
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
    session.wait_for_place("src/net", "src/net").await;
    // Esc: one level out, the cursor on where it came from
    session.keys("<esc>").await;
    session.wait_for_place("src", "src/net").await;
    // Enter: into the cursor's node
    session.keys("<ret>").await;
    session.wait_for_place("src/net", "src/net").await;
    session.keys("<esc><esc>").await;
    session.wait_for_place("", "src").await;
    // at the top, Esc leaves Codex
    session.keys("<esc>").await;
    assert!(codex(&session).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_the_cursor_moves_neither_the_focus_nor_the_zoom() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "src/main.rs", 1);
    session
        .keys(&format!(":codex {}/src<ret>", root.display()))
        .await;
    session.wait_for_place("src", "src").await;
    let scale = codex(&session).unwrap().scale();
    let mut seen = std::collections::HashSet::new();
    for key in [
        "l", "j", "h", "k", "l", "l", "j", "j", "h", "H", "L", "J", "K",
    ] {
        session.keys(key).await;
        session.run_for(Duration::from_millis(10)).await;
        let (focus, cursor) = place(&session).unwrap();
        assert_eq!(focus, "src");
        seen.insert(cursor);
        assert_eq!(codex(&session).unwrap().scale(), scale);
    }
    assert!(seen.len() > 1, "the cursor never moved: {seen:?}");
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
async fn zoom_search_history_and_toggles() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "src/main.rs", 1);
    session
        .keys(&format!(":codex {}/src<ret>", root.display()))
        .await;
    session.wait_for_place("src", "src").await;
    let fit = codex(&session).unwrap().scale().unwrap();
    session.keys("+").await;
    session.run_for(Duration::from_millis(30)).await;
    let closer = codex(&session).unwrap().scale().unwrap();
    assert!(closer < fit, "{closer} < {fit}");
    session.keys("--").await;
    session.run_for(Duration::from_millis(30)).await;
    assert!(codex(&session).unwrap().scale().unwrap() > closer);

    // `s` finds a node by name: its parent focused, the cursor on it
    session.keys("stcp<ret>").await;
    session.wait_for_place("src/net", "src/net/tcp.rs").await;
    // `ga` swaps with the last place, and back
    session.keys("ga").await;
    session.wait_for_place("src", "src").await;
    session.keys("ga").await;
    session.wait_for_place("src/net", "src/net/tcp.rs").await;

    // tree lines on, colors by kind, the focused view
    assert_eq!(codex(&session).unwrap().toggles(), (true, false, false));
    session.keys("t").await;
    assert_eq!(codex(&session).unwrap().toggles(), (false, false, false));
    session.keys("c").await;
    assert_eq!(codex(&session).unwrap().toggles(), (false, true, false));
    session.keys("e").await;
    assert_eq!(codex(&session).unwrap().toggles(), (false, true, true));

    // `?` shows the keys in a box, not in the status line
    session.keys("?").await;
    let rows = screen_rows(&session.app);
    assert!(
        rows.iter().any(|row| row.contains("tree lines on / off")),
        "{rows:#?}"
    );
    assert!(super::git_log::status(&session.app).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_session_stays_after_closing_and_an_edit_invalidates_its_file() {
    let (_dir, root) = repo();
    let mut session = open_at(&root, "src/net/http.rs", 1);
    session.keys("V").await;
    session
        .wait_for_place("src/net/http.rs", "src/net/http.rs > get")
        .await;
    assert_eq!(session::with(|s| s.is_running()), Some(true));
    session.keys("V").await;
    // closed: the model stays, nothing runs
    assert_eq!(session::with(|s| s.is_running()), Some(false));
    let functions = |session: &mut Session| {
        let _ = session;
        session::with(|s| {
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
}

/// Opens Codex on `src` of the repository, the cursor on it, and lets it draw.
async fn open_src(root: &std::path::Path) -> Session {
    let mut session = open_at(root, "src/main.rs", 1);
    session
        .keys(&format!(":codex {}/src<ret>", root.display()))
        .await;
    session.wait_for_place("src", "src").await;
    session.run_for(Duration::from_millis(60)).await;
    session
}

fn cell(class: Class, hue: Hue, group: u16) -> Cell {
    Cell {
        ch: 'x',
        class,
        hue,
        group,
        node: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cells_take_their_colors_from_what_they_draw() {
    let (_dir, root) = repo();
    let session = open_src(&root).await;
    let theme = &session.app.editor.theme;
    let codex = codex(&session).unwrap();
    let fg = |class, hue| codex.cell_style(theme, cell(class, hue, 1)).fg;
    // a card's border: its node's kind color
    let [folder, file, code] =
        [Hue::Folder, Hue::File, Hue::Code].map(|hue| fg(Class::Border, hue));
    assert_eq!(folder, theme.codex_kind(0).fg);
    assert_eq!(file, theme.codex_kind(1).fg);
    assert_eq!(code, theme.codex_kind(2).fg);
    assert!(folder != file && file != code && folder != code);
    // a tree line is a folder's, an import a file's, a call code's
    assert_eq!(fg(Class::Tree, Hue::Folder), theme.codex_line(0).fg);
    assert_eq!(fg(Class::Edge, Hue::File), theme.codex_line(1).fg);
    assert_eq!(fg(Class::Edge, Hue::Code), theme.codex_line(2).fg);
    // names and the focus add bold to the kind color
    let title = codex.cell_style(theme, cell(Class::Title, Hue::File, 1));
    assert_eq!(title.fg, theme.codex_kind(1).fg);
    assert!(title
        .add_modifier
        .contains(vortex_view::graphics::Modifier::BOLD));
}

#[tokio::test(flavor = "multi_thread")]
async fn c_switches_to_tints_and_back_to_kinds() {
    let (_dir, root) = repo();
    let mut session = open_src(&root).await;
    let theme = session.app.editor.theme.clone();
    let kind = theme.codex_kind(1);
    // a top folder (group, from 1) whose tint is not the file color
    let group = (1..=8u16)
        .find(|&group| theme.codex_tint(group as usize - 1).fg != kind.fg)
        .expect("some tint differs from the file color");
    let tint = theme.codex_tint(group as usize - 1);
    let border = cell(Class::Border, Hue::File, group);
    let style = |session: &Session| codex(session).unwrap().cell_style(&theme, border);
    assert!(!codex(&session).unwrap().toggles().1);
    assert_eq!(style(&session).fg, kind.fg);
    session.keys("c").await;
    assert!(codex(&session).unwrap().toggles().1);
    assert_eq!(style(&session).fg, tint.fg);
    assert_ne!(style(&session).fg, kind.fg);
    session.keys("c").await;
    assert!(!codex(&session).unwrap().toggles().1);
    assert_eq!(style(&session).fg, kind.fg);
}

#[tokio::test(flavor = "multi_thread")]
async fn t_hides_and_shows_the_tree_lines() {
    let (_dir, root) = repo();
    let mut session = open_src(&root).await;
    let tree_cells = |session: &Session| {
        codex(session)
            .and_then(|codex| codex.drawing())
            .map(|drawing| {
                drawing
                    .canvas
                    .cells
                    .iter()
                    .filter(|cell| cell.class == Class::Tree)
                    .count()
            })
            .unwrap_or(0)
    };
    assert!(tree_cells(&session) > 0, "{:#?}", screen_rows(&session.app));
    session.keys("t").await;
    session.run_for(Duration::from_millis(60)).await;
    assert_eq!(codex(&session).unwrap().toggles().0, false);
    assert_eq!(tree_cells(&session), 0);
    session.keys("t").await;
    session.run_for(Duration::from_millis(60)).await;
    assert!(tree_cells(&session) > 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn e_expands_the_view_and_back() {
    let (_dir, root) = repo();
    let mut session = open_src(&root).await;
    let text = |session: &Session| {
        let drawing = codex(session).unwrap().drawing().unwrap();
        (drawing.canvas.to_text(), drawing.placement.cards.len())
    };
    let focused = text(&session);
    session.keys("e").await;
    session.run_for(Duration::from_millis(60)).await;
    assert!(codex(&session).unwrap().toggles().2);
    let expanded = text(&session);
    assert_ne!(expanded.0, focused.0);
    session.keys("e").await;
    session.run_for(Duration::from_millis(60)).await;
    assert!(!codex(&session).unwrap().toggles().2);
    assert_eq!(text(&session), focused);
}
