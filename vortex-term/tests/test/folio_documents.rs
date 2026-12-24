//! Folio documents (see docs/guide/codex/folio-documents.md) through the real editor, in
//! repositories made with the `git` command: the commands and the pin on `:w`, snippets drawn at
//! the pin and followed to today (changed, gone, `T`, `Enter`), captured text for uncommitted
//! changes, the Folio window bound to a block (`space o`, a hand edit, `x`), yours drawn as yours,
//! the export, and the cost: a rendered document starts no language server.
//!
//! Every wait has a deadline, never a fixed sleep alone.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vortex_core::Position;
use vortex_term::config::Config;
use vortex_view::editor::MarkdownViewStartup;

use super::codex_facts::Fixture;
use super::fake_lsp::Script;
use super::git_log::{git, screen_rows, status, Session};
use super::helpers::{kinds, test_config, AppBuilder};

const DEADLINE: Duration = Duration::from_secs(20);

/// A git repository: `files` committed in one commit.
struct Repo {
    _dir: tempfile::TempDir,
    root: PathBuf,
    day: u32,
}

impl Repo {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        git(&root, "", &["init", "-q"]);
        let mut repo = Self {
            _dir: dir,
            root,
            day: 0,
        };
        repo.commit(files, "first");
        repo
    }

    /// A repository that isn't one: no `.git`.
    fn plain(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let repo = Self {
            _dir: dir,
            root,
            day: 0,
        };
        for (path, text) in files {
            repo.write(path, text);
        }
        repo
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.root.join(path)).unwrap_or_default()
    }

    fn commit(&mut self, files: &[(&str, &str)], message: &str) {
        for (path, text) in files {
            self.write(path, text);
        }
        self.day += 1;
        let date = format!("2024-01-{:02} 12:00:00 +0000", self.day);
        git(&self.root, &date, &["add", "-A"]);
        git(&self.root, &date, &["commit", "-q", "-m", message]);
    }

    fn head(&self) -> String {
        git(&self.root, "", &["rev-parse", "HEAD"])
            .trim()
            .to_string()
    }

    fn doc(&self, name: &str) -> PathBuf {
        self.root.join(format!(".vortex/folios/{name}.md"))
    }
}

fn config(startup: MarkdownViewStartup) -> Config {
    let mut config = test_config();
    config.editor.markdown_view = startup;
    config
}

/// A session on `file`, rendered when it is Markdown and `rendered`.
async fn open(file: &Path, rendered: bool) -> Session {
    let startup = match rendered {
        true => MarkdownViewStartup::Browse,
        false => MarkdownViewStartup::Never,
    };
    let app = AppBuilder::new()
        .with_config(config(startup))
        .with_file(file, None)
        .build()
        .unwrap();
    // the default theme: the log's test theme has too few scopes for highlighted code
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut session = Session {
        app,
        tx,
        input: tokio_stream::wrappers::UnboundedReceiverStream::new(rx),
        from_here: false,
    };
    session.first_frame().await;
    session
}

async fn wait_until(session: &mut Session, what: &str, check: impl Fn(&Session) -> bool) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        session.run_for(Duration::from_millis(30)).await;
        if check(session) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for: {what}\nstatus: {}\nrows:\n{}",
            status(&session.app),
            screen_rows(&session.app).join("\n")
        );
    }
}

fn rows(session: &Session) -> String {
    screen_rows(&session.app).join("\n")
}

fn says(session: &Session, text: &str) -> bool {
    rows(session).contains(text)
}

/// The text of the buffer in front.
fn buffer(session: &Session) -> String {
    vortex_view::doc!(session.app.editor).text().to_string()
}

/// The buffer in front's file and cursor line (from 0).
fn editor_place(session: &Session) -> (String, usize) {
    let (view, doc) = vortex_view::current_ref!(session.app.editor);
    let text = doc.text().slice(..);
    let line = text.char_to_line(doc.selection(view.id).primary().cursor(text));
    let path = doc
        .path()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    (path, line)
}

const AUTH_V1: &str =
    "pub fn open() {\n    let token = read();\n    check(token);\n}\n\npub fn close() {}\n";

// ---------------------------------------------------------------------------------------------
// the commands and the pin

#[tokio::test(flavor = "multi_thread")]
async fn folio_new_starts_a_document_pinned_at_head_and_w_writes_it() {
    let repo = Repo::new(&[("src/auth.rs", AUTH_V1)]);
    let mut session = open(&repo.root.join("src/auth.rs"), false).await;
    session.keys(":folio-new demo<ret>").await;
    wait_until(&mut session, "the new buffer", |session| {
        buffer(session).starts_with("# demo")
    })
    .await;
    assert!(!repo.doc("demo").exists(), "not written before :w");
    let head = repo.head();
    assert_eq!(
        buffer(&session),
        format!("# demo\n\n<!-- codex: commit {head} -->\n\n```codex\ncodex 1\n```\n")
    );
    session.keys(":w<ret>").await;
    wait_until(&mut session, "written", |_| repo.doc("demo").exists()).await;
    assert!(repo.read(".vortex/folios/demo.md").contains(&head));
    // a name that exists is refused
    session.keys(":folio-new demo<ret>").await;
    session.run_for(Duration::from_millis(60)).await;
    assert!(
        status(&session.app).contains("exists"),
        "{}",
        status(&session.app)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn w_pins_a_document_without_a_pin_and_keeps_one_it_has() {
    let mut repo = Repo::new(&[("src/auth.rs", AUTH_V1)]);
    let first = repo.head();
    repo.write(
        ".vortex/folios/notes.md",
        "# Notes\n\nAbout src/auth.rs:2-3.\n",
    );
    let mut session = open(&repo.doc("notes"), false).await;
    session.keys("ggA<ret>Hello.<esc>:w<ret>").await;
    wait_until(&mut session, "pinned at HEAD", |_| {
        repo.read(".vortex/folios/notes.md")
            .contains(&format!("<!-- codex: commit {first} -->"))
    })
    .await;
    // a later commit and another save: the pin stays
    repo.commit(&[("src/other.rs", "pub fn other() {}\n")], "second");
    session.keys("GoMore.<esc>:w<ret>").await;
    wait_until(&mut session, "saved again", |_| {
        repo.read(".vortex/folios/notes.md").contains("More.")
    })
    .await;
    let text = repo.read(".vortex/folios/notes.md");
    assert!(text.contains(&first), "{text}");
    assert!(!text.contains(&repo.head()), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn outside_git_a_document_has_no_pin_and_nothing_is_marked() {
    let repo = Repo::plain(&[
        ("src/auth.rs", AUTH_V1),
        (".vortex/folios/notes.md", "# Notes\n\nsrc/auth.rs:2-3\n"),
    ]);
    let mut session = open(&repo.doc("notes"), true).await;
    wait_until(&mut session, "the snippet", |session| {
        says(session, "let token = read();")
    })
    .await;
    assert!(!says(&session, "since"), "{}", rows(&session));
    session.keys("V:w<ret>").await;
    session.run_for(Duration::from_millis(100)).await;
    assert!(!repo
        .read(".vortex/folios/notes.md")
        .contains("codex: commit"));
}

#[tokio::test(flavor = "multi_thread")]
async fn folio_repin_moves_the_pin_to_head_as_an_undoable_edit() {
    let mut repo = Repo::new(&[("src/auth.rs", AUTH_V1)]);
    let first = repo.head();
    repo.write(
        ".vortex/folios/notes.md",
        &format!("# Notes\n<!-- codex: commit {first} -->\n\nsrc/auth.rs:2-3\n"),
    );
    // two lines above the snippet's
    repo.commit(
        &[("src/auth.rs", &format!("// one\n// two\n{AUTH_V1}"))],
        "second",
    );
    let head = repo.head();
    let mut session = open(&repo.doc("notes"), false).await;
    session.keys(":folio-repin<ret>").await;
    wait_until(&mut session, "repinned", |session| {
        buffer(session).contains(&head)
    })
    .await;
    assert!(
        buffer(&session).contains("src/auth.rs:4-5"),
        "the lines as they are today:\n{}",
        buffer(&session)
    );
    session.keys("u").await;
    session.run_for(Duration::from_millis(60)).await;
    assert!(buffer(&session).contains(&first));
    assert!(buffer(&session).contains("src/auth.rs:2-3"));
}

// ---------------------------------------------------------------------------------------------
// snippets at the pin

/// A repository whose `notes` document is pinned at the first commit, with a snippet of
/// `src/auth.rs:2-3`; `later` is what the file became in a second commit (if any).
fn pinned(later: Option<&str>) -> (Repo, String) {
    let mut repo = Repo::new(&[("src/auth.rs", AUTH_V1)]);
    let first = repo.head();
    repo.write(
        ".vortex/folios/notes.md",
        &format!(
            "# Notes\n<!-- codex: commit {first} -->\n\nThe token is read in src/auth.rs:2-3 first.\n\nsrc/auth.rs:2-3\n"
        ),
    );
    if let Some(later) = later {
        repo.commit(&[("src/auth.rs", later)], "second");
    }
    (repo, first[..7].to_string())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_snippet_shows_its_lines_at_the_pin() {
    let (repo, short) = pinned(None);
    let mut session = open(&repo.doc("notes"), true).await;
    wait_until(&mut session, "the snippet", |session| {
        says(session, &format!("src/auth.rs:2-3 @ {short}"))
    })
    .await;
    assert!(says(&session, "let token = read();"));
    assert!(says(&session, "check(token);"));
    assert!(!says(&session, "since"), "{}", rows(&session));
}

#[tokio::test(flavor = "multi_thread")]
async fn lines_moved_by_later_commits_are_followed_and_enter_opens_them_today() {
    let (repo, short) = pinned(Some(&format!("// a\n// b\n// c\n{AUTH_V1}")));
    let mut session = open(&repo.doc("notes"), true).await;
    wait_until(&mut session, "the snippet", |session| {
        says(session, &format!("src/auth.rs:2-3 @ {short}"))
    })
    .await;
    assert!(!says(&session, "changed since"), "{}", rows(&session));
    // the reading line onto the snippet's caption, then Enter
    let deadline = Instant::now() + DEADLINE;
    while !editor_place(&session).0.ends_with("src/auth.rs") {
        session.keys("j<ret>").await;
        session.run_for(Duration::from_millis(30)).await;
        assert!(Instant::now() < deadline, "{}", rows(&session));
    }
    assert_eq!(editor_place(&session).1, 4, "line 2 then is line 5 today");
}

#[tokio::test(flavor = "multi_thread")]
async fn changed_lines_are_marked_and_still_show_the_pinned_text_t_shows_today() {
    let today = AUTH_V1.replace("check(token);", "verify(token);");
    let (repo, short) = pinned(Some(&today));
    let mut session = open(&repo.doc("notes"), true).await;
    wait_until(&mut session, "the mark", |session| {
        says(session, &format!("changed since {short}"))
    })
    .await;
    assert!(says(&session, "check(token);"), "the pin's text");
    assert!(!says(&session, "verify(token);"));
    // T on the snippet: today's lines
    let deadline = Instant::now() + DEADLINE;
    while !says(&session, "· today") {
        session.keys("jT").await;
        session.run_for(Duration::from_millis(30)).await;
        assert!(Instant::now() < deadline, "{}", rows(&session));
    }
    assert!(says(&session, "verify(token);"), "{}", rows(&session));
}

#[tokio::test(flavor = "multi_thread")]
async fn lines_deleted_since_the_pin_are_marked_gone() {
    let (repo, short) = pinned(Some("pub fn close() {}\n"));
    let mut session = open(&repo.doc("notes"), true).await;
    wait_until(&mut session, "the mark", |session| {
        says(session, &format!("gone since {short}"))
    })
    .await;
    assert!(says(&session, "let token = read();"), "the pin's text");
}

#[tokio::test(flavor = "multi_thread")]
async fn saving_with_uncommitted_changes_captures_the_snippets_text() {
    let repo = Repo::new(&[("src/auth.rs", AUTH_V1)]);
    repo.write(".vortex/folios/notes.md", "# Notes\n\nsrc/auth.rs:2-3\n");
    // not committed
    repo.write(
        "src/auth.rs",
        &AUTH_V1.replace("check(token);", "audit(token);"),
    );
    let mut session = open(&repo.doc("notes"), false).await;
    session.keys(":w<ret>").await;
    wait_until(&mut session, "saved with a capture", |_| {
        repo.read(".vortex/folios/notes.md").contains("captured")
    })
    .await;
    let text = repo.read(".vortex/folios/notes.md");
    assert!(text.contains("+ uncommitted -->"), "{text}");
    assert!(text.contains("audit(token);"), "{text}");
    assert!(text.contains("```rust captured"), "{text}");
}

// ---------------------------------------------------------------------------------------------
// the Folio window bound to a block

const BOUND: &str = "# Flow

```codex
codex 1
fn 0,0 src/auth.rs > open
fn 1,0 src/auth.rs > close
mine calls src/auth.rs > open -> src/auth.rs > close
  label then
```
";

#[tokio::test(flavor = "multi_thread")]
async fn space_o_binds_the_folio_window_a_hand_edit_shows_and_x_lets_it_go() {
    let repo = Repo::new(&[("src/auth.rs", AUTH_V1)]);
    repo.write(".vortex/folios/flow.md", BOUND);
    let mut session = open(&repo.doc("flow"), false).await;
    // the cursor in the block
    session.keys("/fn 0<ret><space>o").await;
    wait_until(&mut session, "the window bound", |session| {
        says(session, "flow.md · diagram 1")
    })
    .await;
    assert!(says(&session, "open"), "{}", rows(&session));
    // a hand edit of the block (the editor keeps focus beside the Folio)
    let deadline = Instant::now() + DEADLINE;
    while !editor_place(&session).0.ends_with("flow.md") {
        session.keys("<C-w>w").await;
        session.run_for(Duration::from_millis(30)).await;
        assert!(Instant::now() < deadline, "{}", rows(&session));
    }
    session
        .keys("/fn 1,0<ret>ofn 2,0 src/auth.rs <gt> helper<esc>")
        .await;
    wait_until(&mut session, "the new card", |session| {
        says(session, "helper")
    })
    .await;
    // x on the window lets the block go
    let on_folio = |session: &Session| {
        session
            .app
            .editor
            .focused_screen()
            .is_some_and(|screen| screen.kind == kinds::FOLIO)
    };
    while !on_folio(&session) {
        session.keys("<C-w>w").await;
        session.run_for(Duration::from_millis(30)).await;
        assert!(Instant::now() < deadline, "{}", rows(&session));
    }
    // a window action is an edit of the block: it marks the buffer modified, u undoes it
    let flow = repo.doc("flow");
    let doc_text = |session: &Session| {
        let doc = session.app.editor.document_by_path(&flow).unwrap();
        (doc.text().to_string(), doc.is_modified())
    };
    let before = doc_text(&session).0;
    let cards = |text: &str| text.lines().filter(|line| line.starts_with("fn ")).count();
    assert_eq!(cards(&before), 3, "{before}");
    session.keys("d").await;
    wait_until(&mut session, "the card taken off the block", |session| {
        cards(&doc_text(session).0) == 2
    })
    .await;
    assert!(doc_text(&session).1, "the buffer is modified");
    assert!(
        !std::fs::read_to_string(&flow).unwrap().contains("helper"),
        "not written"
    );
    session.keys("x").await;
    wait_until(&mut session, "unbound", |session| {
        !says(session, "flow.md · diagram 1")
    })
    .await;
    // in the document, u brings the card back
    while on_folio(&session) || !editor_place(&session).0.ends_with("flow.md") {
        session.keys("<C-w>w").await;
        session.run_for(Duration::from_millis(30)).await;
        assert!(Instant::now() < deadline, "{}", rows(&session));
    }
    session.keys("u").await;
    wait_until(&mut session, "the card back", |session| {
        cards(&doc_text(session).0) == 3
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn your_relations_are_drawn_with_rounded_corners_and_named_in_the_legend() {
    let repo = Repo::new(&[("src/auth.rs", AUTH_V1)]);
    repo.write(
        ".vortex/folios/flow.md",
        "# Flow\n\n```codex\ncodex 1\nfn 0,0 src/auth.rs > open\nfn 1,1 src/auth.rs > close\nmine calls src/auth.rs > open -> src/auth.rs > close\n```\n",
    );
    let mut session = open(&repo.doc("flow"), true).await;
    wait_until(&mut session, "the diagram", |session| {
        says(session, "╭╯ mine")
    })
    .await;
    let drawn = rows(&session);
    assert!(
        drawn.contains('╮') || drawn.contains('╰') || drawn.contains('╭'),
        "{drawn}"
    );
}

// ---------------------------------------------------------------------------------------------
// on the page

#[tokio::test(flavor = "multi_thread")]
async fn the_commands_of_a_document_work_on_its_page() {
    let mut repo = Repo::new(&[("src/auth.rs", AUTH_V1)]);
    let first = repo.head();
    let page = format!(
        "# Flow\n<!-- codex: commit {first} -->\n\nsrc/auth.rs:2-3\n\nThe first.\n\n```codex\ncodex 1\nfn 0,0 src/auth.rs > open\n```\n\nThe second.\n\n```codex\ncodex 1\nfn 0,0 src/auth.rs > close\n```\n"
    );
    repo.write(".vortex/folios/flow.md", &page);
    repo.commit(
        &[("src/auth.rs", &format!("// one\n// two\n{AUTH_V1}"))],
        "second",
    );
    let head = repo.head();
    let flow = repo.doc("flow");
    let text = |session: &Session| {
        let doc = session.app.editor.document_by_path(&flow).unwrap();
        doc.text().to_string()
    };
    let rendered = |session: &Session| {
        session
            .app
            .editor
            .focused_screen()
            .is_some_and(|screen| screen.kind == vortex_term::markdown_view::KIND)
    };
    for (key, close) in [("<space>o", "close"), (":folio-load<ret>", "close")] {
        let mut session = open(&flow, true).await;
        assert!(rendered(&session));
        // the diagram at the reading line, not at the source's cursor
        session.keys(&format!("/{close}<ret>{key}")).await;
        wait_until(&mut session, "the window bound", |session| {
            says(session, "flow.md · diagram 2")
        })
        .await;
    }
    let mut session = open(&flow, true).await;
    session.keys(":folio-export<ret>").await;
    let export = repo.root.join(".vortex/folios/flow.export.md");
    wait_until(&mut session, "the export", |_| export.exists()).await;
    session.keys(":folio-repin<ret>").await;
    wait_until(&mut session, "repinned", |session| {
        text(session).contains(&head)
    })
    .await;
    assert!(text(&session).contains("src/auth.rs:4-5"));
    assert!(rendered(&session), "the page stays");
    wait_until(&mut session, "the page's pin", |session| {
        says(session, &format!("pinned at {}", &head[..7]))
    })
    .await;
}

// ---------------------------------------------------------------------------------------------
// export

#[tokio::test(flavor = "multi_thread")]
async fn folio_export_writes_plain_markdown_beside_the_document() {
    let (repo, short) = pinned(None);
    let mut text = repo.read(".vortex/folios/notes.md");
    text.push_str("\n```codex\ncodex 1\nfn 0,0 src/auth.rs > open\nfn 1,0 src/auth.rs > close\nmine calls src/auth.rs > open -> src/auth.rs > close\n```\n");
    repo.write(".vortex/folios/notes.md", &text);
    let mut session = open(&repo.doc("notes"), false).await;
    session.keys(":folio-export<ret>").await;
    let export = repo.root.join(".vortex/folios/notes.export.md");
    wait_until(&mut session, "the export", |_| export.exists()).await;
    let exported = std::fs::read_to_string(&export).unwrap();
    assert!(
        exported.contains(&format!("Pinned at commit {short}.")),
        "{exported}"
    );
    assert!(exported.contains("```mermaid"), "{exported}");
    assert!(exported.contains("-.->"), "yours dotted: {exported}");
    assert!(
        exported.contains(&format!("`src/auth.rs:2-3 @ {short}`")),
        "{exported}"
    );
    assert!(exported.contains("let token = read();"), "{exported}");
    assert!(exported.contains("The token is read in src/auth.rs:2-3 first."));
    // an existing export only with !
    std::fs::write(&export, "mine\n").unwrap();
    session.keys(":folio-export<ret>").await;
    session.run_for(Duration::from_millis(100)).await;
    assert_eq!(std::fs::read_to_string(&export).unwrap(), "mine\n");
    session.keys(":folio-export!<ret>").await;
    wait_until(&mut session, "replaced", |_| {
        std::fs::read_to_string(&export)
            .unwrap()
            .contains("```mermaid")
    })
    .await;
}

// ---------------------------------------------------------------------------------------------
// cost

#[tokio::test(flavor = "multi_thread")]
async fn a_rendered_document_starts_no_language_server() {
    let doc = "# Notes\n\nsrc/lib.rs:1-2 and `src/lib.rs > first`\n\nsrc/lib.rs:1-2\n\n```codex\ncodex 1\nfn 0,0 src/lib.rs > first\n```\n";
    let script = |_: &Path| Script::new();
    let mut fixture = Fixture::build(
        &[
            ("src/lib.rs", "pub fn first() {\n    second();\n}\n"),
            (".vortex/folios/notes.md", doc),
        ],
        Some(&script),
        None,
        ".vortex/folios/notes.md",
        Position::new(0, 0),
        |_| {},
        |config| config.editor.markdown_view = MarkdownViewStartup::Browse,
    )
    .await;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        fixture.harness.step(Duration::from_millis(50)).await;
    }
    let rows = fixture.rows().join("\n");
    assert!(
        rows.contains("pub fn first() {"),
        "the snippet is drawn:\n{rows}"
    );
    assert_eq!(
        fixture
            .harness
            .app
            .editor
            .language_servers
            .iter_clients()
            .count(),
        0,
        "no server was started"
    );
}
