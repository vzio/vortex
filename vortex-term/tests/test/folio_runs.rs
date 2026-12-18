//! Folio documents run their shell blocks (this fork, see FORK.md, "Running commands"), through
//! the real editor and real shells on ptys: what runs (only the block or lines under the cursor,
//! never more), the run's terminal (the command echoed, the exit status read from the process),
//! the results drawn beside the blocks, the question before characters that may hide, and the
//! checkboxes of a checklist.
//!
//! Every wait has a deadline, never a fixed sleep alone.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vortex_term::config::Config;
use vortex_term::folios::runs::{blocks, store};
use vortex_view::editor::MarkdownViewStartup;

use super::git_log::{git, screen_rows, status, Session};
use super::helpers::{test_config, AppBuilder};

const DEADLINE: Duration = Duration::from_secs(20);

/// A git repository with `files`, committed; `vx` opens its Folio document `name`.
pub(super) struct Repo {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
}

impl Repo {
    pub fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        git(&root, "", &["init", "-q"]);
        let repo = Self { _dir: dir, root };
        for (path, text) in files {
            repo.write(path, text);
        }
        git(&repo.root, "2024-01-01 12:00:00 +0000", &["add", "-A"]);
        git(
            &repo.root,
            "2024-01-01 12:00:00 +0000",
            &["commit", "-q", "-m", "first"],
        );
        repo
    }

    pub fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    pub fn doc(&self, name: &str) -> PathBuf {
        self.root.join(format!(".vortex/folios/{name}.md"))
    }
}

pub(super) fn config(rendered: bool) -> Config {
    let mut config = test_config();
    config.editor.markdown_view = match rendered {
        true => MarkdownViewStartup::Browse,
        false => MarkdownViewStartup::Never,
    };
    config
}

/// A session on `file`, rendered when `rendered`.
pub(super) async fn open(file: &Path, rendered: bool) -> Session {
    open_with(file, config(rendered)).await
}

pub(super) async fn open_with(file: &Path, config: Config) -> Session {
    let app = AppBuilder::new()
        .with_config(config)
        .with_file(file, None)
        .build()
        .unwrap();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut session = Session {
        app,
        tx,
        input: tokio_stream::wrappers::UnboundedReceiverStream::new(rx),
    };
    session.first_frame().await;
    session
}

pub(super) async fn wait_until(
    session: &mut Session,
    what: &str,
    check: impl Fn(&Session) -> bool,
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        if check(session) {
            return;
        }
        session.run_for(Duration::from_millis(30)).await;
        assert!(
            Instant::now() < deadline,
            "timed out waiting for: {what}\nstatus: {}\nrows:\n{}",
            status(&session.app),
            screen_rows(&session.app).join("\n")
        );
    }
}

pub(super) fn rows(session: &Session) -> String {
    screen_rows(&session.app).join("\n")
}

/// The result of the block whose fence is on line `fence` (from 0) of the Folio document `path`.
pub(super) fn result(path: &Path, fence: usize) -> Option<store::Result> {
    let text = std::fs::read_to_string(path).unwrap();
    let runnable = blocks::read(&text);
    let block = runnable.blocks.iter().find(|block| block.fence == fence)?;
    store::with(|runs| runs.result(path, &block.key).cloned())
}

/// The text of the result of the block at `fence`, as drawn ("ok 0.0s · 12:03").
pub(super) fn result_text(path: &Path, fence: usize) -> Option<String> {
    result(path, fence).map(|result| result.text())
}

/// The focused terminal's screen, rows separated by newlines.
pub(super) fn terminal_screen(session: &Session) -> String {
    let Some((screen, _)) = vortex_term::terminal::focused(&session.app.editor) else {
        return String::from("<no terminal>");
    };
    let Some(terminal) = session.app.editor.terminals.get(screen) else {
        return String::from("<no terminal>");
    };
    let mut rows: Vec<String> = Vec::new();
    terminal.shell.visit_cells(|row, _col, cell| {
        while rows.len() <= row as usize {
            rows.push(String::new());
        }
        rows[row as usize].push_str(if cell.text.is_empty() {
            " "
        } else {
            &cell.text
        });
    });
    rows.iter()
        .map(|row| row.trim_end())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Moves the cursor of the editing view to line `line` (from 0).
pub(super) async fn goto_line(session: &mut Session, line: usize) {
    session.keys(&format!("{}gg", line + 1)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn space_x_runs_the_block_under_the_cursor_in_a_terminal() {
    let repo = Repo::new(&[(
        ".vortex/folios/run.md",
        "# Run\n\n```sh\necho hello\nexit 3\n```\n",
    )]);
    let doc = repo.doc("run");
    let mut session = open(&doc, false).await;
    goto_line(&mut session, 3).await;
    session.keys("<space>x").await;
    wait_until(&mut session, "the run's end", |_| {
        result(&doc, 2).is_some_and(|result| result.state.failed())
    })
    .await;
    assert_eq!(
        result_text(&doc, 2).unwrap().split(" · ").next(),
        Some("exit 3")
    );
    wait_until(&mut session, "the end line", |session| {
        terminal_screen(session).contains("[exit 3")
    })
    .await;
    let screen = terminal_screen(&session);
    assert!(screen.contains("$ echo hello\n> exit 3\nhello"), "{screen}");
}

/// The line (from 0) of the first line of `text` containing `needle`.
pub(super) fn line_with(text: &str, needle: &str) -> usize {
    text.lines()
        .position(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("no line with {needle:?}"))
}

/// Whether a run of the document `doc` is going on.
pub(super) fn running(doc: &Path) -> bool {
    store::with(|runs| runs.going.values().any(|going| going.path == doc))
}

/// The text of the buffer in front.
pub(super) fn buffer(session: &Session) -> String {
    vortex_view::doc!(session.app.editor).text().to_string()
}

/// The text of the document `doc`'s buffer.
pub(super) fn doc_text(session: &Session, doc: &Path) -> String {
    session
        .app
        .editor
        .document_by_path(doc)
        .map(|doc| doc.text().to_string())
        .unwrap_or_default()
}

/// Waits until no run of `doc` goes on, then goes back from its terminal (when one is focused)
/// with `Esc`.
pub(super) async fn finish(session: &mut Session, doc: &Path) {
    if running(doc) {
        wait_until(session, "the runs' end", |_| !running(doc)).await;
        session.run_for(Duration::from_millis(30)).await;
    }
    if vortex_term::terminal::focused(&session.app.editor).is_some() {
        session.keys("<esc>").await;
    }
}

/// The result of the block whose fence is on the line holding `fence` of the buffer `text`.
fn result_at(doc: &Path, text: &str, needle: &str) -> Option<store::Result> {
    let fence = line_with(text, needle);
    let runnable = blocks::read(text);
    let block = runnable
        .blocks
        .iter()
        .find(|block| block.span().contains(&fence))?;
    store::with(|runs| runs.result(doc, &block.key).cloned())
}

// ---------------------------------------------------------------------------------------------
// you run what you read, and only that

/// Four blocks, each adding its name to `runs.log` in the repository's root.
const FOUR: &str = "# Four\n\n```sh\necho one >> runs.log\n```\n\nText between.\n\n```bash\necho two >> runs.log\n```\n\n```console\n$ echo three >> runs.log\nthree\n```\n\n```fish\necho four >> runs.log\n```\n";

/// The blocks that ran, in order, from `runs.log`.
fn ran(repo: &Repo) -> Vec<String> {
    std::fs::read_to_string(repo.root.join("runs.log"))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// After `keys`, waits a while for runs that would start, and for them to end.
async fn after(session: &mut Session, doc: &Path, keys: &str) {
    // a run starts with the key (or not at all): wait only for one that goes on
    session.keys(keys).await;
    finish(session, doc).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn no_command_or_key_runs_more_than_one_block() {
    let repo = Repo::new(&[(".vortex/folios/four.md", FOUR)]);
    let doc = repo.doc("four");
    let mut session = open(&doc, false).await;
    let fish = vortex_stdx::env::which("fish").is_ok();
    let mut expected: Vec<String> = Vec::new();
    // nothing runs on open
    session.run_for(Duration::from_millis(200)).await;
    assert_eq!(ran(&repo), expected, "nothing runs on open");
    // a cursor in a block: that block
    goto_line(&mut session, line_with(FOUR, "echo one")).await;
    after(&mut session, &doc, "<space>x").await;
    expected.push("one".into());
    assert_eq!(ran(&repo), expected);
    // with a count: still that block, once
    goto_line(&mut session, line_with(FOUR, "echo two")).await;
    after(&mut session, &doc, "3<space>x").await;
    expected.push("two".into());
    assert_eq!(ran(&repo), expected, "a count runs the block once");
    // on a fence: the block
    goto_line(&mut session, line_with(FOUR, "```console")).await;
    after(&mut session, &doc, "<space>x").await;
    expected.push("three".into());
    assert_eq!(ran(&repo), expected);
    // the whole document selected: refused
    after(&mut session, &doc, "%<space>x").await;
    assert_eq!(ran(&repo), expected, "% then space x runs nothing");
    assert!(
        status(&session.app).contains("several blocks"),
        "{}",
        status(&session.app)
    );
    after(&mut session, &doc, "%:folio-run<ret>").await;
    assert_eq!(ran(&repo), expected, "% then :folio-run runs nothing");
    // a cursor in each block: refused
    after(&mut session, &doc, "%secho<ret><space>x").await;
    assert_eq!(ran(&repo), expected, "a cursor per block runs nothing");
    after(&mut session, &doc, ",").await;
    // off any block: nothing
    goto_line(&mut session, line_with(FOUR, "Text between")).await;
    after(&mut session, &doc, "<space>x").await;
    assert!(
        status(&session.app).contains("not a runnable block"),
        "{}",
        status(&session.app)
    );
    after(&mut session, &doc, ":folio-run<ret>").await;
    assert_eq!(ran(&repo), expected, "off a block nothing runs");
    // stopping runs nothing
    after(&mut session, &doc, ":folio-run-stop<ret>").await;
    assert_eq!(ran(&repo), expected, ":folio-run-stop runs nothing");
    // the typed command on a block: that block
    goto_line(&mut session, line_with(FOUR, "echo one")).await;
    after(&mut session, &doc, ":folio-run<ret>").await;
    expected.push("one".into());
    assert_eq!(ran(&repo), expected);
    if fish {
        goto_line(&mut session, line_with(FOUR, "echo four")).await;
        after(&mut session, &doc, "<space>x").await;
        expected.push("four".into());
        assert_eq!(ran(&repo), expected);
    }
    // saving and reopening run nothing
    after(&mut session, &doc, ":w<ret>").await;
    assert_eq!(ran(&repo), expected, ":w runs nothing");
    // render mode: r on each line of the page runs the block of that line, once
    after(&mut session, &doc, ":markdown-view<ret>").await;
    assert_eq!(ran(&repo), expected, "render mode runs nothing on its own");
    session.keys("gg").await;
    for line in 0..FOUR.lines().count() {
        let before = ran(&repo).len();
        after(&mut session, &doc, "2r").await;
        let now = ran(&repo).len();
        assert!(
            now <= before + 1,
            "r on the page's line {line} ran {} blocks",
            now - before
        );
        session.keys("j").await;
    }
    let rendered = ran(&repo).len() - expected.len();
    assert!(rendered >= 3, "r ran the blocks it was on ({rendered})");
}

// ---------------------------------------------------------------------------------------------
// checklists that check themselves

const CHECKLIST: &str = "# Release\n\n- [ ] build\n\n  ```sh\n  true\n  ```\n\n- [x] test\n\n  ```sh\n  exit 1\n  ```\n\n- [ ] both\n  - [ ] one\n\n    ```sh\n    true\n    ```\n\n  - [ ] two\n\n    ```sh\n    echo two\n    true\n    ```\n\n- [ ] no blocks\n";

/// Runs the block holding the line with `needle` with `space x`, to its end.
async fn run_block(session: &mut Session, doc: &Path, needle: &str) {
    let text = doc_text(session, doc);
    goto_line(session, line_with(&text, needle)).await;
    session.keys("<space>x").await;
    session.run_for(Duration::from_millis(50)).await;
    finish(session, doc).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_passing_run_checks_its_item_and_a_failing_one_unchecks_it() {
    let repo = Repo::new(&[(".vortex/folios/release.md", CHECKLIST)]);
    let doc = repo.doc("release");
    let mut session = open(&doc, false).await;
    run_block(&mut session, &doc, "  true").await;
    let text = doc_text(&session, &doc);
    assert!(text.contains("- [x] build"), "{text}");
    run_block(&mut session, &doc, "exit 1").await;
    let text = doc_text(&session, &doc);
    assert!(text.contains("- [ ] test"), "{text}");
    // the rest as it was; the buffer modified, the file not written
    assert!(
        text.contains("- [ ] both\n  - [ ] one") && text.contains("- [ ] no blocks"),
        "{text}"
    );
    assert!(session
        .app
        .editor
        .document_by_path(&doc)
        .unwrap()
        .is_modified());
    assert_eq!(std::fs::read_to_string(&doc).unwrap(), CHECKLIST);
    // each outcome is one undo step
    session.keys("u").await;
    let text = doc_text(&session, &doc);
    assert!(
        text.contains("- [x] build") && text.contains("- [x] test"),
        "{text}"
    );
    session.keys("u").await;
    assert_eq!(doc_text(&session, &doc), CHECKLIST);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_parent_waits_for_all_of_its_blocks_and_changes_with_its_child() {
    let repo = Repo::new(&[(".vortex/folios/release.md", CHECKLIST)]);
    let doc = repo.doc("release");
    let mut session = open(&doc, false).await;
    run_block(&mut session, &doc, "    true").await;
    let text = doc_text(&session, &doc);
    // one ran: "one" is checked, "both" waits for "two"
    assert!(text.contains("- [ ] both\n  - [x] one"), "{text}");
    run_block(&mut session, &doc, "echo two").await;
    let text = doc_text(&session, &doc);
    assert!(text.contains("- [x] both\n  - [x] one"), "{text}");
    assert!(text.contains("  - [x] two"), "{text}");
    // the child and its parent in one undo step
    session.keys("u").await;
    let text = doc_text(&session, &doc);
    assert!(
        text.contains("- [ ] both\n  - [x] one") && text.contains("  - [ ] two"),
        "{text}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn partial_runs_do_not_count_and_a_right_box_is_not_edited() {
    let repo = Repo::new(&[(".vortex/folios/release.md", CHECKLIST)]);
    let doc = repo.doc("release");
    let mut session = open(&doc, false).await;
    // the block's line selected: a partial run
    let text = doc_text(&session, &doc);
    goto_line(&mut session, line_with(&text, "echo two")).await;
    session.keys("x<space>x").await;
    session.run_for(Duration::from_millis(50)).await;
    finish(&mut session, &doc).await;
    let result = result_at(&doc, &doc_text(&session, &doc), "echo two").expect("a result");
    assert!(result.text().starts_with("line 1: ok"), "{}", result.text());
    // the other block of "both" passes: "two" still has no whole run
    run_block(&mut session, &doc, "    true").await;
    let text = doc_text(&session, &doc);
    assert!(
        text.contains("- [ ] both\n  - [x] one") && text.contains("  - [ ] two"),
        "{text}"
    );
    // the failing test says [x]: its run unchecks it
    run_block(&mut session, &doc, "exit 1").await;
    let version = session.app.editor.document_by_path(&doc).unwrap().version();
    // again: the box is right, no edit
    run_block(&mut session, &doc, "exit 1").await;
    assert_eq!(
        session.app.editor.document_by_path(&doc).unwrap().version(),
        version
    );
    // the item without blocks is never touched
    assert!(doc_text(&session, &doc).contains("- [ ] no blocks"));
}
