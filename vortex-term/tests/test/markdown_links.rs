//! Markdown links, end to end: `gd` on a link, `Enter` on a link of the render mode, the completion
//! inside a link, the broken links as diagnostics, and the backlinks and broken links pickers.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vortex_core::diagnostic::{DiagnosticProvider, Severity};
use vortex_view::doc;
use vortex_view::editor::MarkdownViewStartup;

use super::git_log::{status, Session};
use super::helpers::{test_config, AppBuilder};

/// A work tree (an empty `.git` makes it one) in a directory of the workspace.
struct Tree {
    dir: tempfile::TempDir,
    root: PathBuf,
}

impl Tree {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("md-links-test-")
            .tempdir_in(env!("CARGO_MANIFEST_DIR"))
            .unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::create_dir(root.join(".git")).unwrap();
        let tree = Self { dir, root };
        for (name, text) in files {
            tree.write(name, text);
        }
        tree
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// The name of the tree's directory, as it starts the relative paths of the rows.
    fn name(&self) -> String {
        self.dir
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into()
    }
}

fn config(startup: MarkdownViewStartup) -> vortex_term::config::Config {
    let mut config = test_config();
    config.editor.markdown_view = startup;
    config
}

async fn open_with(startup: MarkdownViewStartup, file: &Path) -> Session {
    let app = AppBuilder::new()
        .with_config(config(startup))
        .with_file(file, None)
        .build()
        .unwrap();
    let mut session = Session::with_app(app);
    session.app.editor.set_theme(theme()).unwrap();
    session.first_frame().await;
    session.app.resize_screen(160, 30);
    session.run_for(Duration::from_millis(100)).await;
    session
}

fn theme() -> vortex_view::Theme {
    vortex_view::Theme::from(
        toml::from_str::<toml::Value>(r##""ui.selection" = { bg = "#333333" }"##).unwrap(),
    )
}

/// A session on `file`, shown as source.
async fn source(file: &Path) -> Session {
    open_with(MarkdownViewStartup::Never, file).await
}

/// A session on `file`, shown rendered.
async fn rendered(file: &Path) -> Session {
    let session = open_with(MarkdownViewStartup::Browse, file).await;
    assert!(up(&session), "{:#?}", session.rows());
    session
}

fn up(session: &Session) -> bool {
    session.app.editor.tree.focused_screen().is_some()
}

fn path_of(session: &Session) -> PathBuf {
    std::fs::canonicalize(doc!(session.app.editor).path().expect("a file")).unwrap()
}

fn cursor_line(session: &Session) -> usize {
    let (view, doc) = vortex_view::current_ref!(session.app.editor);
    let text = doc.text().slice(..);
    text.char_to_line(doc.selection(view.id).primary().cursor(text))
}

fn register(session: &Session, name: char) -> Option<Vec<String>> {
    session
        .app
        .editor
        .registers
        .read(name, &session.app.editor)
        .map(|values| values.map(|value| value.into_owned()).collect())
}

fn text_of(session: &Session) -> String {
    doc!(session.app.editor).text().to_string()
}

/// Runs the editor until `condition` is true of the session.
async fn wait_until(session: &mut Session, what: &str, condition: impl Fn(&Session) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !condition(session) {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}:\n{:#?}\nstatus: {:?}",
            session.rows(),
            status(&session.app)
        );
        session.run_for(Duration::from_millis(20)).await;
    }
}

/// Waits until the focused buffer is the file `path`.
async fn wait_for_file(session: &mut Session, path: &Path) {
    let path = std::fs::canonicalize(path).unwrap();
    wait_until(session, &format!("{} to open", path.display()), |s| {
        s.app.editor.tree.try_get(s.app.editor.tree.focus).is_some()
            && doc!(s.app.editor)
                .path()
                .and_then(|p| std::fs::canonicalize(p).ok())
                .as_deref()
                == Some(path.as_path())
    })
    .await;
}

/// Moves the cursor into the first `needle` of the buffer with a search, and presses `gd`.
async fn gd_on(session: &mut Session, needle: &str) {
    session.keys(&format!("gg/{needle}<ret>gd")).await;
}

fn links(session: &Session) -> Vec<(String, Severity)> {
    doc!(session.app.editor)
        .diagnostics()
        .iter()
        .filter(|d| d.provider == DiagnosticProvider::Links)
        .map(|d| (d.message.clone(), d.severity.unwrap()))
        .collect()
}

const SETUP: &str = "\
# Setup

Prepare the machine.

## Install steps

Run the installer.

## Install steps

Run it again.

## Other things
";

// gd

#[tokio::test(flavor = "multi_thread")]
async fn gd_on_a_link_opens_the_file_and_ga_comes_back() {
    let tree = Tree::new(&[
        ("docs/setup.md", SETUP),
        (
            "index.md",
            "# Index\n\nSee the [Setup guide](docs/setup.md) first.\n\
             Then [the steps](docs/setup.md#install-steps) and [again](docs/setup.md#install-steps-1).\n\
             Or [the root](/docs/setup.md#other-things).\n",
        ),
    ]);
    let mut session = source(&tree.path("index.md")).await;

    gd_on(&mut session, "Setup guide").await;
    wait_for_file(&mut session, &tree.path("docs/setup.md")).await;
    assert_eq!(cursor_line(&session), 0);
    // opened as text
    assert!(text_of(&session).starts_with("# Setup"));

    session.keys("ga").await;
    assert_eq!(path_of(&session), tree.path("index.md"));
    assert_eq!(cursor_line(&session), 2);

    gd_on(&mut session, "the steps").await;
    wait_for_file(&mut session, &tree.path("docs/setup.md")).await;
    assert_eq!(cursor_line(&session), 4, "the first Install steps");

    session.keys("ga").await;
    gd_on(&mut session, "again").await;
    wait_for_file(&mut session, &tree.path("docs/setup.md")).await;
    assert_eq!(cursor_line(&session), 8, "the repeat is install-steps-1");

    session.keys("ga").await;
    gd_on(&mut session, "the root").await;
    wait_for_file(&mut session, &tree.path("docs/setup.md")).await;
    assert_eq!(
        cursor_line(&session),
        12,
        "a link from the root of the tree"
    );

    session.keys("ga").await;
    assert_eq!(path_of(&session), tree.path("index.md"));
}

#[tokio::test(flavor = "multi_thread")]
async fn gd_on_an_anchor_of_this_file_goes_to_the_heading() {
    let tree = Tree::new(&[(
        "page.md",
        "# Page\n\nGo to [below](#second-part).\n\n## First part\n\ntext\n\n## Second part\n\ntext\n",
    )]);
    let mut session = source(&tree.path("page.md")).await;
    gd_on(&mut session, "below").await;
    wait_until(&mut session, "the cursor on the heading", |s| {
        cursor_line(s) == 8
    })
    .await;
    assert_eq!(path_of(&session), tree.path("page.md"));
}

#[tokio::test(flavor = "multi_thread")]
async fn gd_goes_to_a_line_of_a_file_that_is_not_markdown() {
    let tree = Tree::new(&[
        ("src/main.rs", "fn main() {\n    run();\n}\n\nfn run() {}\n"),
        ("page.md", "# Page\n\nThe [entry point](src/main.rs#L5).\n"),
    ]);
    let mut session = source(&tree.path("page.md")).await;
    gd_on(&mut session, "entry point").await;
    wait_for_file(&mut session, &tree.path("src/main.rs")).await;
    assert_eq!(cursor_line(&session), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn gd_on_a_wiki_link() {
    let tree = Tree::new(&[
        ("docs/setup.md", SETUP),
        (
            "index.md",
            "# Index\n\n[[setup]]\n\n[[Setup|the setup]]\n\n[[setup#install-steps-1]]\n\n\
             [[setup#Install steps]]\n\n[[docs/setup]]\n",
        ),
    ]);
    let mut session = source(&tree.path("index.md")).await;
    let expected = [
        ("setup]]", 0),
        ("the setup", 0),
        ("install-steps-1", 8),
        ("#Install steps", 4),
        ("docs/setup", 0),
    ];
    for (needle, line) in expected {
        gd_on(&mut session, needle).await;
        wait_for_file(&mut session, &tree.path("docs/setup.md")).await;
        wait_until(&mut session, &format!("line {line} for {needle}"), |s| {
            cursor_line(s) == line
        })
        .await;
        session.keys("ga").await;
        assert_eq!(path_of(&session), tree.path("index.md"), "{needle}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn gd_on_a_wiki_link_of_two_files_offers_both_closest_first() {
    let tree = Tree::new(&[
        ("docs/setup.md", "# Docs setup\n"),
        ("notes/setup.md", "# Notes setup\n"),
        ("notes/daily.md", "# Daily\n\nRead [[setup]] again.\n"),
    ]);
    let name = tree.name();
    let mut session = source(&tree.path("notes/daily.md")).await;
    gd_on(&mut session, "setup").await;
    let near = format!("{name}/notes/setup.md");
    let far = format!("{name}/docs/setup.md");
    session
        .wait_for_screen("the picker", |rows| {
            rows.iter().any(|row| row.contains(&far)) && rows.iter().any(|row| row.contains(&near))
        })
        .await;
    let rows = session.rows();
    let at = |what: &str| rows.iter().position(|row| row.contains(what)).unwrap();
    assert!(at(&near) < at(&far), "the closest first: {rows:#?}");
    // nothing opened yet
    assert_eq!(path_of(&session), tree.path("notes/daily.md"));

    // Enter on the selected (first) one
    session.keys("<ret>").await;
    wait_for_file(&mut session, &tree.path("notes/setup.md")).await;

    // the other one
    session.keys("ga").await;
    gd_on(&mut session, "setup").await;
    session
        .wait_for_screen("the picker", |rows| {
            rows.iter().any(|row| row.contains(&far))
        })
        .await;
    session.keys("j<ret>").await;
    wait_for_file(&mut session, &tree.path("docs/setup.md")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn gd_on_a_wiki_link_with_a_folder_narrows_it() {
    let tree = Tree::new(&[
        ("docs/setup.md", "# Docs setup\n"),
        ("notes/setup.md", "# Notes setup\n"),
        ("notes/daily.md", "# Daily\n\nRead [[docs/setup]] again.\n"),
    ]);
    let mut session = source(&tree.path("notes/daily.md")).await;
    gd_on(&mut session, "docs/setup").await;
    wait_for_file(&mut session, &tree.path("docs/setup.md")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn gd_on_a_missing_file_or_heading_says_so() {
    let tree = Tree::new(&[
        ("docs/setup.md", SETUP),
        (
            "index.md",
            "# Index\n\n[Gone](docs/gone.md)\n\n[[nothing]]\n\n[Heading](docs/setup.md#nope)\n",
        ),
    ]);
    let mut session = source(&tree.path("index.md")).await;

    gd_on(&mut session, "Gone").await;
    wait_until(&mut session, "the error", |s| {
        status(&s.app) == "No file docs/gone.md"
    })
    .await;
    assert_eq!(path_of(&session), tree.path("index.md"));

    gd_on(&mut session, "nothing").await;
    wait_until(&mut session, "the error", |s| {
        status(&s.app) == "No file named nothing"
    })
    .await;
    assert_eq!(path_of(&session), tree.path("index.md"));

    gd_on(&mut session, "Heading").await;
    wait_for_file(&mut session, &tree.path("docs/setup.md")).await;
    wait_until(&mut session, "the error", |s| {
        let status = status(&s.app);
        status.starts_with("No heading #nope in ") && status.ends_with("docs/setup.md")
    })
    .await;
    assert_eq!(cursor_line(&session), 0, "at the top");
}

#[tokio::test(flavor = "multi_thread")]
async fn gd_on_a_web_link_yanks_it_and_a_link_in_code_is_none() {
    let tree = Tree::new(&[
        ("docs/setup.md", SETUP),
        (
            "index.md",
            "# Index\n\nThe [site](https://example.com/vortex).\n\n\
             ```md\nA [code link](docs/setup.md) here.\n```\n\n\
             Inline `[code](docs/setup.md)` too.\n",
        ),
    ]);
    let mut session = source(&tree.path("index.md")).await;

    gd_on(&mut session, "site").await;
    wait_until(&mut session, "the yank", |s| {
        register(s, '+') == Some(vec!["https://example.com/vortex".to_string()])
    })
    .await;
    assert_eq!(status(&session.app), "yanked https://example.com/vortex");
    session.run_for(Duration::from_millis(200)).await;
    assert_eq!(path_of(&session), tree.path("index.md"));

    for needle in ["code link", "\\[code\\]"] {
        gd_on(&mut session, needle).await;
        session.run_for(Duration::from_millis(400)).await;
        assert_eq!(status(&session.app), "No definition found.", "{needle}");
        assert_eq!(path_of(&session), tree.path("index.md"), "{needle}");
    }
}

// the render mode

#[tokio::test(flavor = "multi_thread")]
async fn enter_on_a_link_of_the_render_mode() {
    let tree = Tree::new(&[
        ("docs/setup.md", SETUP),
        (
            "index.md",
            "# Index\n\nRead [[setup]] first.\n\nThen [[setup#Install steps]] again.\n\n\
             The [site](https://example.com/vortex).\n",
        ),
    ]);
    let mut session = rendered(&tree.path("index.md")).await;

    session.keys("<tab><ret>").await;
    on_page(&mut session, "Prepare the machine.").await;
    wait_until(&mut session, "the page of the note", up).await;
    assert!(
        session
            .rows()
            .iter()
            .any(|row| row.contains("Prepare the machine.")),
        "{:#?}",
        session.rows()
    );
    // rendered: the source's markup is not on the screen
    assert!(!session
        .rows()
        .iter()
        .any(|row| row.contains("## Install steps")));

    session.keys("ga").await;
    on_page(&mut session, "Then").await;
    session.keys("gg<tab><tab><ret>").await;
    on_page(&mut session, "Prepare the machine.").await;
    // the heading is the reading line: it is on the screen, the intro above it may not be
    session
        .wait_for_screen("the heading", |rows| {
            rows.iter().any(|row| row.contains("Install steps"))
        })
        .await;
    let reading = session
        .app
        .with_markdown(|markdown, _| markdown.reading())
        .expect("the render mode");
    let line = session
        .app
        .with_markdown(|markdown, editor| markdown.text(editor))
        .unwrap()
        .iter()
        .position(|line| line.contains("Install steps"))
        .unwrap();
    assert_eq!(reading, line);

    session.keys("ga").await;
    on_page(&mut session, "Then").await;
    session.keys("gg<tab><tab><tab><ret>").await;
    wait_until(&mut session, "the yank", |s| {
        register(s, '+') == Some(vec!["https://example.com/vortex".to_string()])
    })
    .await;
}

async fn on_page(session: &mut Session, text: &str) {
    session
        .wait_for_screen(text, |rows| rows.iter().any(|row| row.contains(text)))
        .await;
}

// completion

/// Types `keys` in insert mode on a new line at the end of the buffer, and waits for the menu
/// to show `label`.
async fn complete(session: &mut Session, keys: &str, label: &str) {
    session.keys(&format!("Go{keys}")).await;
    session
        .wait_for_screen(&format!("the completion of {label}"), |rows| {
            rows.iter().any(|row| row.contains(label))
        })
        .await;
}

fn completion_session_config() -> vortex_term::config::Config {
    let mut config = config(MarkdownViewStartup::Never);
    config.editor.auto_pairs = vortex_core::syntax::config::AutoPairConfig::Enable(false);
    config
}

async fn completion_session(file: &Path) -> Session {
    let app = AppBuilder::new()
        .with_config(completion_session_config())
        .with_file(file, None)
        .build()
        .unwrap();
    let mut session = Session::with_app(app);
    session.app.editor.set_theme(theme()).unwrap();
    session.first_frame().await;
    session.app.resize_screen(160, 30);
    session.run_for(Duration::from_millis(100)).await;
    session
}

#[tokio::test(flavor = "multi_thread")]
async fn completion_after_wiki_brackets_offers_the_notes() {
    let tree = Tree::new(&[
        ("docs/setup.md", SETUP),
        ("docs/guide.md", "# Guide\n"),
        ("notes/daily.md", "# Daily\n"),
        ("notes/ideas.md", "# Ideas\n"),
        ("src/main.rs", "fn main() {}\n"),
    ]);
    let mut session = completion_session(&tree.path("docs/guide.md")).await;
    complete(&mut session, "[[", "daily").await;
    let rows = session.rows().join("\n");
    for note in ["setup", "ideas", "daily"] {
        assert!(rows.contains(note), "{note}: {rows}");
    }
    assert!(!rows.contains("main"), "only the Markdown notes: {rows}");

    // narrowing, then accepting
    session.keys("ide").await;
    session
        .wait_for_screen("the narrowed menu", |rows| {
            !rows.iter().any(|row| row.contains("daily"))
        })
        .await;
    session.keys("<tab>").await;
    session.run_for(Duration::from_millis(100)).await;
    assert!(
        text_of(&session)
            .lines()
            .any(|line| line.starts_with("[[ideas")),
        "{:?}",
        text_of(&session)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn completion_after_a_parenthesis_offers_files_and_folders() {
    let tree = Tree::new(&[
        ("docs/setup.md", SETUP),
        ("docs/guide.md", "# Guide\n"),
        ("docs/sub/deep.md", "# Deep\n"),
        ("docs/image.png", "x"),
    ]);
    let mut session = completion_session(&tree.path("docs/guide.md")).await;
    complete(&mut session, "[a](", "sub/").await;
    let rows = session.rows().join("\n");
    assert!(rows.contains("setup.md"), "{rows}");
    assert!(rows.contains("image.png"), "{rows}");
    // the folder is offered with a slash: pick it
    session.keys("su").await;
    session
        .wait_for_screen("the narrowed menu", |rows| {
            !rows.iter().any(|row| row.contains("image.png"))
        })
        .await;
    session.keys("<tab>").await;
    session.run_for(Duration::from_millis(100)).await;
    assert!(
        text_of(&session)
            .lines()
            .any(|line| line.starts_with("[a](sub/")),
        "{:?}",
        text_of(&session)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn completion_after_a_hash_offers_the_headings_as_slugs() {
    let tree = Tree::new(&[
        ("docs/setup.md", SETUP),
        ("docs/guide.md", "# Guide\n\n## Using it\n"),
    ]);
    // the headings of the file linked to
    let mut session = completion_session(&tree.path("docs/guide.md")).await;
    complete(&mut session, "[a](setup.md#", "install-steps-1").await;
    let rows = session.rows().join("\n");
    assert!(rows.contains("other-things"), "{rows}");
    assert!(!rows.contains("using-it"), "{rows}");
    session.keys("other<tab>").await;
    session.run_for(Duration::from_millis(100)).await;
    assert!(
        text_of(&session)
            .lines()
            .any(|line| line.starts_with("[a](setup.md#other-things")),
        "{:?}",
        text_of(&session)
    );

    // the headings of this buffer
    session.keys("<esc>").await;
    complete(&mut session, "[b](#", "using-it").await;
    let rows = session.rows().join("\n");
    assert!(rows.contains("guide"), "{rows}");
}

// broken links as diagnostics

#[tokio::test(flavor = "multi_thread")]
async fn broken_links_are_hints_and_heal_when_the_file_appears() {
    let tree = Tree::new(&[
        ("docs/setup.md", SETUP),
        (
            "index.md",
            "# Index\n\n[Fine](docs/setup.md) and [fine too](docs/setup.md#install-steps).\n\n\
             [Missing](docs/later.md)\n\n[Heading](docs/setup.md#nope)\n\n\
             [Web](https://example.com/nope)\n\n[[nothing]]\n",
        ),
    ]);
    let mut session = source(&tree.path("index.md")).await;
    wait_until(&mut session, "the diagnostics", |s| links(s).len() == 3).await;
    let mut found = links(&session);
    found.sort();
    assert_eq!(
        found,
        [
            ("No file docs/later.md".to_string(), Severity::Hint),
            ("No file named nothing".to_string(), Severity::Hint),
            ("No heading #nope in setup.md".to_string(), Severity::Hint),
        ]
    );
    let diagnostic = doc!(session.app.editor)
        .diagnostics()
        .iter()
        .find(|d| d.message == "No file docs/later.md")
        .unwrap()
        .clone();
    assert_eq!(diagnostic.source.as_deref(), Some("markdown"));
    assert_eq!(diagnostic.line, 4);
    let text = text_of(&session);
    let chars: String = text
        .chars()
        .skip(diagnostic.range.start)
        .take(diagnostic.range.end - diagnostic.range.start)
        .collect();
    assert_eq!(chars, "[Missing](docs/later.md)");

    // ]d goes to the first one
    session.keys("gg]d").await;
    assert_eq!(cursor_line(&session), 4);
    session.keys("]d").await;
    assert_eq!(cursor_line(&session), 6);

    // the diagnostics picker lists them
    session.keys("<space>d").await;
    session
        .wait_for_screen("the diagnostics", |rows| {
            rows.iter().any(|row| row.contains("No file docs/later.md"))
        })
        .await;
    assert!(session
        .rows()
        .iter()
        .any(|row| row.contains("No heading #nope in setup.md")));
    session.keys("<esc>").await;
    session.keys("<esc>").await;

    // the file appears: the next check finds the link good
    tree.write("docs/later.md", "# Later\n");
    session.keys("ix<esc>").await;
    wait_until(&mut session, "the link to heal", |s| links(s).len() == 2).await;
    assert!(!links(&session)
        .iter()
        .any(|(message, _)| message == "No file docs/later.md"));
}

#[tokio::test(flavor = "multi_thread")]
async fn links_are_checked_again_when_the_focus_changes_buffers() {
    let tree = Tree::new(&[("a.md", "# A\n\n[Later](later.md)\n"), ("b.md", "# B\n")]);
    let mut session = source(&tree.path("a.md")).await;
    wait_until(&mut session, "the diagnostic", |s| links(s).len() == 1).await;
    tree.write("later.md", "# Later\n");
    session
        .keys(&format!(":open {}<ret>", tree.path("b.md").display()))
        .await;
    session.keys(":bp<ret>").await;
    assert_eq!(path_of(&session), tree.path("a.md"));
    wait_until(&mut session, "the link to heal", |s| links(s).is_empty()).await;
}

// the pickers

/// The rows of the list of the picker on top, as text: its lines under the prompt row.
fn listed(session: &Session) -> Vec<String> {
    session.frame().into_iter().skip(1).collect()
}

/// The `n` of the `m/n` count of the prompt row of the picker on top.
fn matched(session: &Session) -> Option<(usize, usize)> {
    let frame = session.frame();
    let row = frame.first()?.split("││").next()?.trim_end().to_string();
    let count = row.rsplit(' ').next()?;
    let (shown, all) = count.split_once('/')?;
    Some((shown.parse().ok()?, all.parse().ok()?))
}

#[tokio::test(flavor = "multi_thread")]
async fn the_backlinks_picker_lists_the_links_to_the_file() {
    let tree = Tree::new(&[
        (".gitignore", "ignored/\n"),
        ("docs/setup.md", SETUP),
        (
            "index.md",
            "# Preface of index\n\nSee [the setup](docs/setup.md) and [[setup]].\n\n\
             Steps in [[setup#Install steps]].\n\nNothing about [it](other.md).\n",
        ),
        (
            "docs/guide.md",
            "# Preface of guide\n\nThe [steps](setup.md#install-steps) matter.\n",
        ),
        (
            "code.md",
            "# Preface of code\n\n```md\n[no](docs/setup.md) and [[setup]]\n```\n\nand `[[setup]]`\n",
        ),
        (
            "ignored/hidden.md",
            "# Preface of hidden\n\n[the setup](../docs/setup.md)\n",
        ),
        ("other.md", "# Preface of other\n\nNo links.\n"),
    ]);
    let name = tree.name();
    let mut session = source(&tree.path("docs/setup.md")).await;
    session.keys("<space>m").await;
    session
        .wait_for_screen("the backlinks", |rows| {
            rows.iter().filter(|row| row.contains(".md:")).count() >= 4
        })
        .await;
    session.run_for(Duration::from_millis(300)).await;
    session.widen().await;
    let rows = listed(&session);
    let list = rows
        .iter()
        .filter(|row| row.contains(".md:"))
        .map(|row| row.split("││").next().unwrap().trim().to_string())
        .collect::<Vec<_>>();
    let expect = [
        (
            format!("{name}/index.md:3"),
            "See [the setup](docs/setup.md) and [[setup]].",
        ),
        (
            format!("{name}/index.md:5"),
            "Steps in [[setup#Install steps]].",
        ),
        (
            format!("{name}/docs/guide.md:3"),
            "The [steps](setup.md#install-steps) matter.",
        ),
    ];
    assert_eq!(list.len(), 4, "{rows:#?}");
    for (place, text) in expect {
        assert!(
            list.iter()
                .any(|row| row.contains(&place) && row.contains(text)),
            "{place}: {list:#?}"
        );
    }
    assert!(!list
        .iter()
        .any(|row| row.contains("code.md") || row.contains("hidden")));
    assert_eq!(matched(&session).map(|(_, all)| all), Some(4));
    // the preview shows the linking file (the first row is selected)
    let preface = session
        .rows()
        .iter()
        .any(|row| row.contains("Preface of index") || row.contains("Preface of guide"));
    assert!(preface, "{:#?}", session.rows());

    // modal: opens in normal mode, `j` moves, Enter opens at the line
    let at = list
        .iter()
        .position(|row| row.contains("index.md:5"))
        .unwrap();
    session.keys(&"j".repeat(at)).await;
    session.keys("<ret>").await;
    wait_for_file(&mut session, &tree.path("index.md")).await;
    session.run_for(Duration::from_millis(100)).await;
    assert_eq!(cursor_line(&session), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_backlinks_picker_streams_many_files() {
    let mut files: Vec<(String, String)> = (0..300)
        .map(|i| {
            (
                format!("notes/n{i:03}.md"),
                format!("# Note {i}\n\nSee [[target]] now.\n"),
            )
        })
        .collect();
    files.push(("target.md".into(), "# Target\n".into()));
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let tree = Tree::new(&borrowed);
    let mut session = source(&tree.path("target.md")).await;
    session.keys("<space>m").await;
    session.widen().await;
    wait_until(&mut session, "all 300 links", |s| {
        s.app.screen().area.height > 0 && matched(s).is_some_and(|(_, all)| all == 300)
    })
    .await;
    assert_eq!(matched(&session), Some((300, 300)));

    // closing the picker works while it is done
    session.keys("<esc>").await;
    assert_eq!(path_of(&session), tree.path("target.md"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_workspace_diagnostics_picker_lists_broken_links_of_closed_files() {
    let tree = Tree::new(&[
        ("docs/setup.md", SETUP),
        (
            "index.md",
            "# Index\n\n[Fine](docs/setup.md)\n\n[Gone](docs/gone.md) is gone.\n\n\
             The [web](https://example.com/x) is never checked.\n",
        ),
        (
            "docs/guide.md",
            "# Guide\n\nAbout [[phantom]] things.\n\nAnd [the heading](setup.md#nope).\n",
        ),
        (
            "code.md",
            "# Code\n\n```md\n[Gone](docs/code-gone.md)\n```\n",
        ),
    ]);
    let name = tree.name();
    // only index.md is open: guide.md is read from the disk
    let mut session = source(&tree.path("index.md")).await;
    wait_until(&mut session, "the problems of the open file", |s| {
        !doc!(s.app.editor).diagnostics().is_empty()
    })
    .await;
    session.keys("<space>D").await;
    session
        .wait_for_screen("the broken links", |rows| {
            rows.iter().any(|row| row.contains("No file named phantom"))
                && rows.iter().any(|row| row.contains("No file docs/gone.md"))
                && rows
                    .iter()
                    .any(|row| row.contains("No heading #nope in setup.md"))
        })
        .await;
    session.run_for(Duration::from_millis(300)).await;
    let rows = session.rows().join("\n");
    assert!(!rows.contains("code-gone"), "{rows}");
    assert!(
        rows.contains(&format!("{name}/docs/guide.md")) || rows.contains("guide.md"),
        "{rows}"
    );

    // Enter on the heading problem opens guide.md at its line
    session.keys("<esc>").await;
    session.keys("<space>D").await;
    session
        .wait_for_screen("the broken links", |rows| {
            rows.iter()
                .any(|row| row.contains("No heading #nope in setup.md"))
        })
        .await;
    session.run_for(Duration::from_millis(200)).await;
    session.keys("nope").await;
    session.run_for(Duration::from_millis(300)).await;
    session.keys("<ret>").await;
    wait_for_file(&mut session, &tree.path("docs/guide.md")).await;
    wait_until(&mut session, "the cursor on the link", |s| {
        cursor_line(s) == 4
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ret_on_a_page_says_that_a_heading_is_missing() {
    let tree = Tree::new(&[
        ("docs/setup.md", SETUP),
        ("index.md", "# Index\n\n[Heading](docs/setup.md#nope)\n"),
    ]);
    let mut session = rendered(&tree.path("index.md")).await;
    session.keys("<tab><ret>").await;
    wait_until(&mut session, "the error", |s| {
        let status = status(&s.app);
        status.starts_with("No heading #nope in ") && status.ends_with("docs/setup.md")
    })
    .await;
}
