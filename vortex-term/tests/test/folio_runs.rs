//! Folio documents run their shell blocks (see docs/guide/codex/running-commands.md), through the
//! real editor and real shells on ptys: what runs (only the block or lines under the cursor, never
//! more), the run's terminal (the command echoed, the exit status read from the process), the
//! results drawn beside the blocks, the question before characters that may hide, and the
//! checkboxes of a checklist.
//!
//! Every wait has a deadline, never a fixed sleep alone.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vortex_term::config::Config;
use vortex_term::folios::runs::{blocks, store};
use vortex_view::editor::MarkdownViewStartup;
use vortex_view::input::parse_macro;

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
        from_here: false,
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

/// The rows on the screen. How long a quick program takes depends on what else the machine does:
/// less than a second reads as `0.0s`.
pub(super) fn rows(session: &Session) -> String {
    let mut rows = screen_rows(&session.app).join("\n");
    for tenth in 1..10 {
        rows = rows.replace(&format!(" 0.{tenth}s"), " 0.0s");
    }
    rows
}

/// The result of the block whose fence is on line `fence` (from 0) of the Folio document `path`.
pub(super) fn result(session: &Session, path: &Path, fence: usize) -> Option<store::Result> {
    let text = std::fs::read_to_string(path).unwrap();
    let runnable = blocks::read(&text);
    let block = runnable.blocks.iter().find(|block| block.fence == fence)?;
    store::with(&session.app.editor, |runs| {
        runs.result(path, &block.key).cloned()
    })
}

/// The text of the result of the block at `fence`, as drawn ("ok 0.0s · 12:03").
pub(super) fn result_text(session: &Session, path: &Path, fence: usize) -> Option<String> {
    result(&session, path, fence).map(|result| result.text())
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
    wait_until(&mut session, "the run's end", |session| {
        result(session, &doc, 2).is_some_and(|result| result.state.failed())
    })
    .await;
    assert_eq!(
        result_text(&session, &doc, 2).unwrap().split(" · ").next(),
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
pub(super) fn running(session: &Session, doc: &Path) -> bool {
    store::with(&session.app.editor, |runs| {
        runs.going.values().any(|going| going.path == doc)
    })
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
    if running(&session, doc) {
        wait_until(session, "the runs' end", |session| !running(session, doc)).await;
        session.run_for(Duration::from_millis(30)).await;
    }
    if vortex_term::terminal::focused(&session.app.editor).is_some() {
        session.keys("<esc>").await;
    }
}

/// The result of the block whose fence is on the line holding `fence` of the buffer `text`.
fn result_at(session: &Session, doc: &Path, text: &str, needle: &str) -> Option<store::Result> {
    let fence = line_with(text, needle);
    let runnable = blocks::read(text);
    let block = runnable
        .blocks
        .iter()
        .find(|block| block.span().contains(&fence))?;
    store::with(&session.app.editor, |runs| {
        runs.result(doc, &block.key).cloned()
    })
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
    let result =
        result_at(&session, &doc, &doc_text(&session, &doc), "echo two").expect("a result");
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

// ---------------------------------------------------------------------------------------------
// helpers of the tests below

/// A Folio document of `blocks`, each as (tag, body), with a heading and a line of prose.
fn document(blocks: &[(&str, &str)]) -> String {
    let mut text = String::from("# Doc\n\nSome prose.\n");
    for (tag, body) in blocks {
        text.push_str(&format!("\n```{tag}\n{body}\n```\n"));
    }
    text
}

/// A session on a repository holding the Folio document `name` with `text`, in the editing view.
async fn repo_session(name: &str, text: &str) -> (Repo, PathBuf, Session) {
    let repo = Repo::new(&[(&format!(".vortex/folios/{name}.md"), text)]);
    let doc = repo.doc(name);
    // a run's spinner redraws every 100 ms: the application is idle between two of them only
    let mut config = config(false);
    config.editor.idle_timeout = Duration::from_millis(40);
    let session = open_with(&doc, config).await;
    (repo, doc, session)
}

/// A file of the repository, read (empty when it isn't there).
fn read(repo: &Repo, path: &str) -> String {
    std::fs::read_to_string(repo.root.join(path)).unwrap_or_default()
}

/// Whether the store holds a result for any block of `doc`.
fn has_results(session: &Session, doc: &Path) -> bool {
    store::with(&session.app.editor, |runs| runs.has(doc))
}

/// Puts the cursor on the first line with `needle`, and runs with `space x`, to the run's end.
async fn run_on(session: &mut Session, doc: &Path, needle: &str) {
    let text = doc_text(session, doc);
    goto_line(session, line_with(&text, needle)).await;
    session.keys("<space>x").await;
    finish(session, doc).await;
}

/// The result of the block holding the line with `needle` in the buffer of `doc`.
fn result_of(session: &Session, doc: &Path, needle: &str) -> Option<store::Result> {
    result_at(&session, doc, &doc_text(session, doc), needle)
}

fn text_of(session: &Session, doc: &Path, needle: &str) -> String {
    result_of(session, doc, needle)
        .unwrap_or_else(|| panic!("no result for {needle:?}"))
        .text()
}

/// The screen's rows, without the blank ones.
fn shown(session: &Session) -> String {
    rows(session)
        .lines()
        .filter(|row| !row.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------------------------------------
// what runs: tags, console lines, shells, folders

#[tokio::test(flavor = "multi_thread")]
async fn every_runnable_tag_runs() {
    let mut tags = vec!["sh", "bash", "shell"];
    for shell in ["zsh", "fish"] {
        if vortex_stdx::env::which(shell).is_ok() {
            tags.push(shell);
        }
    }
    let mut blocks: Vec<(String, String)> = tags
        .iter()
        .map(|tag| (tag.to_string(), format!("echo {tag} >> tags.log")))
        .collect();
    blocks.push(("console".into(), "$ echo console >> tags.log".into()));
    let refs: Vec<(&str, &str)> = blocks
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let (repo, doc, mut session) = repo_session("tags", &document(&refs)).await;
    let mut expected = Vec::new();
    for (tag, body) in &refs {
        run_on(&mut session, &doc, body).await;
        expected.push(tag.to_string());
        let text = text_of(&session, &doc, body);
        assert!(text.starts_with("ok "), "{tag}: {text}");
        assert_eq!(
            read(&repo, "tags.log").lines().collect::<Vec<_>>(),
            expected,
            "{tag}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn other_blocks_are_not_runnable() {
    let text = "# Doc\n\n```rust\nfn main() { println!(\"x\"); }\n```\n\n```\necho plain > plain.txt\n```\n\n```codex\ncodex 1\n```\n";
    let (repo, doc, mut session) = repo_session("other", text).await;
    for needle in ["fn main", "echo plain", "codex 1"] {
        let line = line_with(text, needle);
        goto_line(&mut session, line).await;
        session.keys("<space>x").await;
        assert!(
            status(&session.app).starts_with("not a runnable block"),
            "{needle}: {}",
            status(&session.app)
        );
        session.keys(":folio-run<ret>").await;
        assert!(status(&session.app).starts_with("not a runnable block"));
    }
    session.run_for(Duration::from_millis(100)).await;
    assert!(!has_results(&session, &doc) && !running(&session, &doc));
    assert!(session.app.editor.terminals.list.is_empty());
    assert_eq!(read(&repo, "plain.txt"), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_console_block_runs_only_its_dollar_lines() {
    let body =
        "$ echo ran > ran.txt\nrm -rf nothing-here\necho output > out.txt\n$ echo again >> ran.txt";
    let (repo, doc, mut session) = repo_session("con", &document(&[("console", body)])).await;
    run_on(&mut session, &doc, "echo ran").await;
    assert_eq!(read(&repo, "ran.txt"), "ran\nagain\n");
    assert_eq!(read(&repo, "out.txt"), "", "an output line never runs");
    assert!(text_of(&session, &doc, "echo ran").starts_with("ok "));
    // the terminal echoes the commands with the prompt stripped, not the output lines
    let screen = terminal_screen(&session);
    assert!(!screen.contains("rm -rf"), "{screen}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_sh_block_runs_in_the_editors_shell() {
    let mut config = config(false);
    config.editor.shell = vec!["bash".to_string(), "-c".to_string()];
    let repo = Repo::new(&[(
        ".vortex/folios/s.md",
        &document(&[("sh", "echo \"v=$BASH_VERSION\" > v.txt")]),
    )]);
    let doc = repo.doc("s");
    let mut session = open_with(&doc, config).await;
    run_on(&mut session, &doc, "BASH_VERSION").await;
    let out = read(&repo, "v.txt");
    assert!(out.starts_with("v=") && out.trim().len() > 2, "{out:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_shell_is_an_error_result_naming_it() {
    // the editor's shell isn't installed
    let mut config = config(false);
    config.editor.shell = vec!["no-such-shell-xyz".to_string(), "-c".to_string()];
    let repo = Repo::new(&[(
        ".vortex/folios/s.md",
        &document(&[("sh", "echo hi > hi.txt"), ("bash", "echo hi > bash.txt")]),
    )]);
    let doc = repo.doc("s");
    let mut session = open_with(&doc, config).await;
    run_on(&mut session, &doc, "hi.txt").await;
    assert_eq!(
        text_of(&session, &doc, "echo hi > hi.txt"),
        "error: no-such-shell-xyz not found"
    );
    assert!(status(&session.app).contains("no-such-shell-xyz"));
    assert!(session.app.editor.terminals.list.is_empty());
    // the shell a tag names is its own: bash still runs
    run_on(&mut session, &doc, "bash.txt").await;
    assert_eq!(read(&repo, "bash.txt"), "hi\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tag_naming_a_missing_shell_is_an_error_result() {
    let missing: Vec<&str> = ["fish", "zsh"]
        .into_iter()
        .filter(|shell| vortex_stdx::env::which(shell).is_err())
        .collect();
    let Some(&shell) = missing.first() else {
        return;
    };
    let (repo, doc, mut session) =
        repo_session("m", &document(&[(shell, "echo hi > hi.txt")])).await;
    run_on(&mut session, &doc, "hi.txt").await;
    assert_eq!(
        text_of(&session, &doc, "hi.txt"),
        format!("error: {shell} not found")
    );
    assert!(status(&session.app).contains(&format!("{shell} not found")));
    assert_eq!(read(&repo, "hi.txt"), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_runs_in_the_repository_root() {
    let text = document(&[("sh", "pwd > where.txt")]);
    let (repo, doc, mut session) = repo_session("sub/doc", &text).await;
    run_on(&mut session, &doc, "pwd").await;
    assert_eq!(
        read(&repo, "where.txt").trim(),
        repo.root.to_str().unwrap(),
        "the git root"
    );
    assert!(!repo.root.join(".vortex/folios/sub/where.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn outside_a_repository_a_block_runs_in_its_documents_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let folder = root.join(".vortex/folios");
    std::fs::create_dir_all(&folder).unwrap();
    let doc = folder.join("x.md");
    std::fs::write(&doc, document(&[("sh", "pwd > where.txt")])).unwrap();
    let mut session = open(&doc, false).await;
    run_on(&mut session, &doc, "pwd").await;
    let out = std::fs::read_to_string(folder.join("where.txt")).unwrap();
    assert_eq!(out.trim(), folder.to_str().unwrap());
}

// ---------------------------------------------------------------------------------------------
// the lines a selection names

const LINES: &str = "echo a >> p.log\necho b >> p.log\necho c >> p.log";

fn p_log(repo: &Repo) -> Vec<String> {
    read(repo, "p.log").lines().map(str::to_string).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_selection_of_lines_runs_only_those_lines() {
    let (repo, doc, mut session) = repo_session("p", &document(&[("sh", LINES)])).await;
    let text = doc_text(&session, &doc);
    // one line selected
    goto_line(&mut session, line_with(&text, "echo b")).await;
    session.keys("x<space>x").await;
    finish(&mut session, &doc).await;
    assert_eq!(p_log(&repo), ["b"]);
    let partial = text_of(&session, &doc, "echo a");
    assert!(partial.starts_with("line 2: ok "), "{partial}");
    // two lines
    goto_line(&mut session, line_with(&text, "echo b")).await;
    session.keys("xx<space>x").await;
    finish(&mut session, &doc).await;
    assert_eq!(p_log(&repo), ["b", "b", "c"]);
    let partial = text_of(&session, &doc, "echo a");
    assert!(partial.starts_with("lines 2-3: ok "), "{partial}");
    // a cursor runs the whole block again, and its text has no prefix
    goto_line(&mut session, line_with(&text, "echo b")).await;
    session.keys("<space>x").await;
    finish(&mut session, &doc).await;
    assert_eq!(p_log(&repo), ["b", "b", "c", "a", "b", "c"]);
    let whole = text_of(&session, &doc, "echo a");
    assert!(whole.starts_with("ok "), "{whole}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_selection_reaching_outside_the_block_or_over_two_blocks_is_refused() {
    let text = document(&[("sh", LINES), ("sh", "echo two >> p.log")]);
    let (repo, doc, mut session) = repo_session("r", &text).await;
    // the last line, the closing fence and the blank line after it
    goto_line(&mut session, line_with(&text, "echo c")).await;
    session.keys("xxx<space>x").await;
    assert!(
        status(&session.app).contains("the selection reaches outside the block"),
        "{}",
        status(&session.app)
    );
    // from the first block into the second
    goto_line(&mut session, line_with(&text, "echo c")).await;
    let lines = line_with(&text, "echo two") - line_with(&text, "echo c") + 1;
    session.keys(&"x".repeat(lines)).await;
    session.keys("<space>x").await;
    assert!(
        status(&session.app).contains("the selection spans several blocks: one runs at a time"),
        "{}",
        status(&session.app)
    );
    session.keys(":folio-run<ret>").await;
    assert!(status(&session.app).contains("several blocks"));
    session.run_for(Duration::from_millis(150)).await;
    assert_eq!(p_log(&repo), Vec::<String>::new());
    assert!(!has_results(&session, &doc) && !running(&session, &doc));
}

// ---------------------------------------------------------------------------------------------
// stopping, and a block that already runs

/// Types `keys` while a run goes on: the spinner redraws all the time, so the application is
/// never idle for `Session::keys` to return; this runs it for a short while instead.
async fn press(session: &mut Session, keys: &str) {
    for key in parse_macro(keys).unwrap() {
        session
            .tx
            .send(Ok(termina::event::Event::Key(
                termina::event::KeyEvent::from(key),
            )))
            .unwrap();
    }
    session.run_for(Duration::from_millis(150)).await;
}

const SLEEPER: &str = "echo $$ > pid.txt; sleep 30";

/// The pid the block wrote, once it has.
async fn pid_of(session: &mut Session, repo: &Repo) -> u32 {
    wait_until(session, "the block's pid", |_| {
        read(repo, "pid.txt").trim().parse::<u32>().is_ok()
    })
    .await;
    read(repo, "pid.txt").trim().parse().unwrap()
}

fn alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

async fn assert_stopped(session: &mut Session, doc: &Path, pid: u32) {
    assert_stopped_at(session, doc, 4, pid).await;
}

/// The run of the block whose fence is on line `fence` was stopped, and its process is gone.
async fn assert_stopped_at(session: &mut Session, doc: &Path, fence: usize, pid: u32) {
    wait_until(session, "the run stopped", |session| {
        result(session, doc, fence).is_some_and(|result| result.state == store::State::Stopped)
    })
    .await;
    assert_eq!(
        result_text(&session, doc, fence).as_deref(),
        Some("stopped")
    );
    wait_until(session, "the process gone", |_| !alive(pid)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn folio_run_stop_in_the_terminal_stops_the_process() {
    let (repo, doc, mut session) = repo_session("s", &document(&[("sh", SLEEPER)])).await;
    goto_line(&mut session, 5).await;
    press(&mut session, "<space>x").await;
    let pid = pid_of(&mut session, &repo).await;
    assert!(
        alive(pid),
        "pid {pid}: {}\n{}",
        terminal_screen(&session),
        rows(&session)
    );
    assert!(running(&session, &doc));
    press(&mut session, "<C-space>:folio-run-stop<ret>").await;
    assert_stopped(&mut session, &doc, pid).await;
    assert!(!running(&session, &doc));
    wait_until(&mut session, "the end line", |session| {
        terminal_screen(session).contains("[stopped]")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn folio_run_stop_from_the_block_stops_its_run() {
    let (repo, doc, mut session) = repo_session("s", &document(&[("sh", SLEEPER)])).await;
    goto_line(&mut session, 5).await;
    press(&mut session, "<space>x").await;
    let pid = pid_of(&mut session, &repo).await;
    // back to the document, the cursor still in the block
    press(&mut session, "<C-space><C-w>k").await;
    assert!(vortex_term::terminal::focused(&session.app.editor).is_none());
    press(&mut session, ":folio-run-stop<ret>").await;
    assert_stopped(&mut session, &doc, pid).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_stops_from_its_terminal_after_its_document_got_another_name() {
    let (repo, doc, mut session) = repo_session("s", &document(&[("sh", SLEEPER)])).await;
    goto_line(&mut session, 5).await;
    press(&mut session, "<space>x").await;
    let pid = pid_of(&mut session, &repo).await;
    // saved under another name while it runs
    press(&mut session, "<C-space><C-w>k").await;
    let other = repo.doc("other");
    press(&mut session, &format!(":w {}<ret>", other.display())).await;
    wait_until(&mut session, "the other name", |session| {
        session.app.editor.document_by_path(&other).is_some()
    })
    .await;
    // the run went with the document
    assert!(running(&session, &other), "{}", shown(&session));
    assert!(result(&session, &doc, 4).is_none());
    press(&mut session, "<C-w>j").await;
    assert!(vortex_term::terminal::focused(&session.app.editor).is_some());
    press(&mut session, "<C-space>:folio-run-stop<ret>").await;
    // two lines lower, under the pin its first save there wrote
    assert_stopped_at(&mut session, &other, 6, pid).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_stops_from_its_terminal_after_its_document_left_the_folder() {
    let (repo, _doc, mut session) = repo_session("s", &document(&[("sh", SLEEPER)])).await;
    goto_line(&mut session, 5).await;
    press(&mut session, "<space>x").await;
    let pid = pid_of(&mut session, &repo).await;
    press(&mut session, "<C-space><C-w>k").await;
    let plain = repo.root.join("plain.md");
    press(&mut session, &format!(":w {}<ret>", plain.display())).await;
    wait_until(&mut session, "the other name", |session| {
        session.app.editor.document_by_path(&plain).is_some()
    })
    .await;
    press(&mut session, "<C-w>j").await;
    press(&mut session, "<C-space>:folio-run-stop<ret>").await;
    wait_until(&mut session, "the process gone", |_| !alive(pid)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_page_runs_and_stops_the_block_at_its_reading_line() {
    let text = document(&[("sh", "echo one >> log.txt"), ("sh", SLEEPER)]);
    let repo = Repo::new(&[(".vortex/folios/p.md", &text)]);
    let doc = repo.doc("p");
    let mut session = open(&doc, true).await;
    // the first block, on the key, then the second, with the command
    press(&mut session, "/echo one<ret><space>x").await;
    wait_until(&mut session, "the first block ran", |_| {
        read(&repo, "log.txt") == "one\n"
    })
    .await;
    wait_until(&mut session, "its result", |session| {
        result(session, &doc, 4).is_some_and(|result| result.state.passed())
    })
    .await;
    assert_eq!(read(&repo, "pid.txt"), "", "only the block at the line");
    press(&mut session, "<esc>").await;
    assert!(vortex_term::terminal::focused(&session.app.editor).is_none());
    press(&mut session, "/sleep 30<ret>:folio-run<ret>").await;
    let pid = pid_of(&mut session, &repo).await;
    press(&mut session, "<C-space><C-w>k").await;
    assert!(vortex_term::terminal::focused(&session.app.editor).is_none());
    press(&mut session, ":folio-run-stop<ret>").await;
    wait_until(&mut session, "the process gone", |_| !alive(pid)).await;
    assert_eq!(read(&repo, "log.txt"), "one\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_that_runs_cannot_run_a_second_time() {
    let (repo, doc, mut session) = repo_session("s", &document(&[("sh", SLEEPER)])).await;
    goto_line(&mut session, 5).await;
    press(&mut session, "<space>x").await;
    let pid = pid_of(&mut session, &repo).await;
    press(&mut session, "<C-space><C-w>k").await;
    press(&mut session, "<space>x").await;
    assert!(
        status(&session.app).contains("this block is already running"),
        "{}",
        status(&session.app)
    );
    press(&mut session, ":folio-run<ret>").await;
    assert!(status(&session.app).contains("already running"));
    assert_eq!(session.app.editor.terminals.list.len(), 1);
    press(&mut session, ":folio-run-stop<ret>").await;
    assert_stopped(&mut session, &doc, pid).await;
    // once ended it runs again
    press(&mut session, "<space>x").await;
    assert!(running(&session, &doc), "{}", status(&session.app));
    press(&mut session, "<C-space>:folio-run-stop<ret>").await;
    wait_until(&mut session, "stopped again", |session| {
        !running(session, &doc)
    })
    .await;
}

// ---------------------------------------------------------------------------------------------
// the terminal: the echo, the end line, the exit status, stdin

#[tokio::test(flavor = "multi_thread")]
async fn the_terminal_echoes_the_command_and_ends_with_the_exit_status() {
    let blocks = [
        ("sh", "echo fine"),
        ("sh", "echo bad\nexit 7"),
        ("sh", "kill -TERM $$"),
    ];
    let (_repo, doc, mut session) = repo_session("e", &document(&blocks)).await;
    let text = doc_text(&session, &doc);
    // exit 0
    goto_line(&mut session, line_with(&text, "echo fine")).await;
    session.keys("<space>x").await;
    wait_until(&mut session, "the end line", |s| {
        terminal_screen(s).contains("[ok ")
    })
    .await;
    let screen = terminal_screen(&session);
    assert!(screen.starts_with("$ echo fine\nfine\n"), "{screen}");
    assert!(text_of(&session, &doc, "echo fine").starts_with("ok "));
    finish(&mut session, &doc).await;
    // exit 7
    goto_line(&mut session, line_with(&text, "echo bad")).await;
    session.keys("<space>x").await;
    wait_until(&mut session, "the end line", |s| {
        terminal_screen(s).contains("[exit 7 · ")
    })
    .await;
    let screen = terminal_screen(&session);
    assert!(
        screen.starts_with("$ echo bad\n> exit 7\nbad\n"),
        "{screen}"
    );
    assert!(text_of(&session, &doc, "echo bad").starts_with("exit 7 · "));
    finish(&mut session, &doc).await;
    // a signal
    goto_line(&mut session, line_with(&text, "kill -TERM")).await;
    session.keys("<space>x").await;
    wait_until(&mut session, "the end line", |s| {
        terminal_screen(s).contains("[signal: ")
    })
    .await;
    let signal = text_of(&session, &doc, "kill -TERM");
    assert!(signal.starts_with("signal: "), "{signal}");
    assert!(
        result_of(&session, &doc, "kill -TERM")
            .unwrap()
            .state
            .failed(),
        "a signal counts as a failure"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_terminal_takes_the_programs_input() {
    let (_repo, doc, mut session) =
        repo_session("i", &document(&[("sh", "read x; echo \"got $x\"")])).await;
    goto_line(&mut session, 5).await;
    press(&mut session, "<space>x").await;
    // the terminal is focused, in insert mode: keys go to the program
    assert!(vortex_term::terminal::focused(&session.app.editor).is_some());
    assert_eq!(
        session.app.editor.mode(),
        vortex_view::document::Mode::Insert
    );
    press(&mut session, "hello<ret>").await;
    wait_until(&mut session, "the output", |s| {
        terminal_screen(s).contains("got hello")
    })
    .await;
    wait_until(&mut session, "the end", |session| !running(session, &doc)).await;
    assert!(text_of(&session, &doc, "read x").starts_with("ok "));
    wait_until(&mut session, "the end line", |s| {
        terminal_screen(s).contains("[ok ")
    })
    .await;
}

// ---------------------------------------------------------------------------------------------
// what is drawn: the label of each state, the summary, the stale results

const FRAMES: [&str; 8] = ["⣾", "⣽", "⣻", "⢿", "⡿", "⣟", "⣯", "⣷"];

/// Whether the screen shows a spinner frame right after `before`.
fn spinning(session: &Session, before: &str) -> bool {
    let rows = rows(session);
    FRAMES
        .iter()
        .any(|frame| rows.contains(&format!("{before}{frame} ")))
}

/// Switches between the editing view and render mode.
async fn toggle_view(session: &mut Session) {
    press(session, ":markdown-view<ret>").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn each_state_is_drawn_beside_its_block_in_both_views() {
    let blocks = [
        ("sh", "echo fine"),
        ("sh", "exit 3"),
        ("sh", "echo $$ > pid.txt; sleep 30"),
    ];
    let (repo, doc, mut session) = repo_session("states", &document(&blocks)).await;
    // not run: nothing beside the fence
    assert!(!rows(&session).contains("runs:"), "{}", shown(&session));
    run_on(&mut session, &doc, "echo fine").await;
    run_on(&mut session, &doc, "exit 3").await;
    // running: a spinner and the time so far
    let text = doc_text(&session, &doc);
    goto_line(&mut session, line_with(&text, "sleep 30")).await;
    press(&mut session, "<space>x").await;
    let pid = pid_of(&mut session, &repo).await;
    wait_until(&mut session, "the spinner", |s| spinning(s, "```sh   ")).await;
    press(&mut session, "<C-space><C-w>k").await;
    toggle_view(&mut session).await;
    wait_until(&mut session, "the spinner in render mode", |s| {
        spinning(s, "sh · ")
    })
    .await;
    // the three states, in render mode
    let render = rows(&session);
    assert!(render.contains("sh · ok 0.0s · "), "{}", shown(&session));
    assert!(
        render.contains("sh · exit 3 · 0.0s · "),
        "{}",
        shown(&session)
    );
    toggle_view(&mut session).await;
    let edit = rows(&session);
    assert!(edit.contains("```sh   ok 0.0s · "), "{}", shown(&session));
    assert!(
        edit.contains("```sh   exit 3 · 0.0s · "),
        "{}",
        shown(&session)
    );
    // stopped
    press(&mut session, ":folio-run-stop<ret>").await;
    assert_stopped_at(&mut session, &doc, 12, pid).await;
    assert!(rows(&session).contains("```sh   stopped"));
    toggle_view(&mut session).await;
    assert!(
        rows(&session).contains("sh · stopped"),
        "{}",
        shown(&session)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_shell_is_drawn_as_an_error() {
    let mut config = config(false);
    config.editor.shell = vec!["no-such-shell-xyz".to_string(), "-c".to_string()];
    let repo = Repo::new(&[(".vortex/folios/e.md", &document(&[("sh", "true")]))]);
    let doc = repo.doc("e");
    let mut session = open_with(&doc, config).await;
    run_on(&mut session, &doc, "true").await;
    assert!(
        rows(&session).contains("```sh   error: no-such-shell-xyz not found"),
        "{}",
        shown(&session)
    );
    assert!(rows(&session).contains("runs: 1 not started"));
    session.keys(":markdown-view<ret>").await;
    assert!(
        rows(&session).contains("sh · error: no-such-shell-xyz not found"),
        "{}",
        shown(&session)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_partial_run_is_drawn_with_its_lines() {
    let (_repo, doc, mut session) = repo_session("p", &document(&[("sh", LINES)])).await;
    let text = doc_text(&session, &doc);
    goto_line(&mut session, line_with(&text, "echo b")).await;
    session.keys("x<space>x").await;
    finish(&mut session, &doc).await;
    assert!(
        rows(&session).contains("```sh   line 2: ok "),
        "{}",
        shown(&session)
    );
    session.keys(":markdown-view<ret>").await;
    assert!(
        rows(&session).contains("sh · line 2: ok "),
        "{}",
        shown(&session)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_summary_counts_the_results() {
    let blocks = [("sh", "true"), ("sh", "exit 1"), ("sh", "echo never")];
    let (_repo, doc, mut session) = repo_session("sum", &document(&blocks)).await;
    assert!(!rows(&session).contains("runs:"), "nothing run, no summary");
    run_on(&mut session, &doc, "true").await;
    assert!(rows(&session).contains("# Doc   runs: 1 ok"));
    run_on(&mut session, &doc, "exit 1").await;
    // editing view: at the end of the title line
    assert!(
        rows(&session).contains("# Doc   runs: 1 ok · 1 failed"),
        "{}",
        shown(&session)
    );
    // render mode: a line under the title
    session.keys(":markdown-view<ret>").await;
    let screen = shown(&session);
    let lines: Vec<&str> = screen.lines().map(str::trim).collect();
    let title = lines.iter().position(|row| *row == "Doc").expect("title");
    assert_eq!(
        lines[title + 1],
        "runs: 1 ok · 1 failed",
        "{}",
        shown(&session)
    );
}

/// Opens `other` in the session and types into it, then returns to the Folio document.
async fn edit_other(session: &mut Session, other: &Path) {
    session.keys(&format!(":o {}<ret>", other.display())).await;
    session.keys("ix<esc>").await;
    session.keys(":buffer-previous<ret>").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_is_stale_after_a_change_of_another_file_of_the_repository() {
    let repo = Repo::new(&[
        (".vortex/folios/st.md", &document(&[("sh", "true")])),
        ("src/main.txt", "code\n"),
    ]);
    let doc = repo.doc("st");
    let other = repo.root.join("src/main.txt");
    let mut session = open_with(&doc, {
        let mut config = config(false);
        config.editor.idle_timeout = Duration::from_millis(40);
        config
    })
    .await;
    run_on(&mut session, &doc, "true").await;
    assert!(!rows(&session).contains("(stale)"));
    // editing the Folio document itself (outside the block) keeps it fresh
    goto_line(&mut session, 2).await;
    session.keys("A!<esc>").await;
    assert!(buffer(&session).contains("Some prose.!"));
    assert!(!rows(&session).contains("(stale)"), "{}", shown(&session));
    assert!(result_of(&session, &doc, "true").is_some());
    // a buffer edit of a file of the repository
    edit_other(&mut session, &other).await;
    assert!(
        rows(&session).contains("```sh   ok 0.0s") && rows(&session).contains(" (stale)"),
        "{}",
        shown(&session)
    );
    session.keys(":markdown-view<ret>").await;
    assert!(rows(&session).contains(" (stale)"), "{}", shown(&session));
    session.keys(":markdown-view<ret>").await;
    // a new run is fresh
    run_on(&mut session, &doc, "true").await;
    assert!(!rows(&session).contains("(stale)"), "{}", shown(&session));
    // a save of the other file
    session.keys(&format!(":o {}<ret>", other.display())).await;
    session.keys(":w<ret>").await;
    session.keys(":buffer-previous<ret>").await;
    assert!(rows(&session).contains("(stale)"), "{}", shown(&session));
    // a reload from the disk
    run_on(&mut session, &doc, "true").await;
    assert!(!rows(&session).contains("(stale)"));
    std::fs::write(&other, "changed outside\n").unwrap();
    session.keys(&format!(":o {}<ret>", other.display())).await;
    session.keys(":reload<ret>").await;
    session.keys(":buffer-previous<ret>").await;
    assert!(rows(&session).contains("(stale)"), "{}", shown(&session));
}

// ---------------------------------------------------------------------------------------------
// editing

#[tokio::test(flavor = "multi_thread")]
async fn editing_a_block_clears_its_result_and_editing_elsewhere_keeps_it() {
    let blocks = [("sh", "echo one"), ("sh", "echo two")];
    let (_repo, doc, mut session) = repo_session("ed", &document(&blocks)).await;
    run_on(&mut session, &doc, "echo one").await;
    run_on(&mut session, &doc, "echo two").await;
    assert!(rows(&session).contains("runs: 2 ok"));
    // editing elsewhere (the prose, the fence of the other block's neighbour)
    goto_line(&mut session, 2).await;
    session.keys("A!<esc>").await;
    assert!(rows(&session).contains("runs: 2 ok"), "{}", shown(&session));
    // editing the text of a block: its result goes, the other's stays
    let text = doc_text(&session, &doc);
    goto_line(&mut session, line_with(&text, "echo one")).await;
    session.keys("A!<esc>").await;
    assert!(result_of(&session, &doc, "echo one!").is_none());
    assert!(result_of(&session, &doc, "echo two").is_some());
    let screen = rows(&session);
    assert!(screen.contains("runs: 1 ok"), "{}", shown(&session));
    assert_eq!(
        screen.matches("```sh   ok 0.0s").count(),
        1,
        "{}",
        shown(&session)
    );
    // putting the text back brings nothing back, only a new run does
    session.keys("x").await;
    run_on(&mut session, &doc, "echo one").await;
    assert!(rows(&session).contains("runs: 2 ok"));
}

// ---------------------------------------------------------------------------------------------
// wrapping

/// A line of `n` times `ch` after `before`.
fn long(before: &str, ch: char, n: usize) -> String {
    format!("{before}{}", ch.to_string().repeat(n))
}

fn count_of(session: &Session, ch: char) -> usize {
    rows(session).matches(ch).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn shell_blocks_wrap_with_soft_wrap_off_and_other_lines_do_not() {
    let text = format!(
        "# Doc\n\n{}\n\n```sh\n{}\n```\n\n```rust\n{}\n```\n",
        long("Prose ", '§', 150),
        long("echo ", '¶', 150),
        long("let x = ", '¤', 150),
    );
    let repo = Repo::new(&[(".vortex/folios/w.md", &text)]);
    let doc = repo.doc("w");
    // soft wrap off for the editor and for Markdown (which wraps its prose by default)
    let mut config = config(false);
    config.editor.soft_wrap.enable = Some(false);
    let loader = super::helpers::test_syntax_loader(Some(
        "[[language]]\nname = \"markdown\"\nsoft-wrap = { enable = false }\n".to_string(),
    ));
    let app = AppBuilder::new()
        .with_config(config)
        .with_lang_loader(loader)
        .with_file(&doc, None)
        .build()
        .unwrap();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut session = Session {
        app,
        tx,
        input: tokio_stream::wrappers::UnboundedReceiverStream::new(rx),
        from_here: false,
    };
    session.first_frame().await;
    // the whole shell line is on screen, wrapped once with the indicator; the others are cut
    assert_eq!(count_of(&session, '¶'), 150, "{}", shown(&session));
    assert_eq!(
        rows(&session).matches("↪ ").count(),
        1,
        "{}",
        shown(&session)
    );
    assert!(count_of(&session, '§') < 150, "{}", shown(&session));
    assert!(count_of(&session, '¤') < 150, "{}", shown(&session));
    // the indicator starts the row after the line's first row
    let screen = rows(&session);
    let first = screen
        .lines()
        .position(|row| row.contains("echo ¶"))
        .unwrap();
    assert!(
        screen
            .lines()
            .nth(first + 1)
            .unwrap()
            .trim_start()
            .starts_with("↪ ¶"),
        "{}",
        shown(&session)
    );
    // render mode: the shell line wraps with the mark and shows whole, other code never wraps
    session.keys(":markdown-view<ret>").await;
    assert_eq!(count_of(&session, '¶'), 150, "{}", shown(&session));
    assert!(rows(&session).contains("↪ ¶"), "{}", shown(&session));
    assert!(count_of(&session, '¤') < 150, "{}", shown(&session));
    assert_eq!(
        rows(&session).matches("↪ ").count(),
        1,
        "{}",
        shown(&session)
    );
}

// ---------------------------------------------------------------------------------------------
// the question before characters that may hide

#[tokio::test(flavor = "multi_thread")]
async fn a_command_with_a_hidden_character_asks_before_it_runs() {
    let blocks = [
        ("sh", "echo \u{202e}x > rlo.txt"),
        ("sh", "echo a\u{1b}b > esc.txt"),
        ("sh", "echo plain > plain.txt"),
    ];
    let (repo, doc, mut session) = repo_session("q", &document(&blocks)).await;
    let text = doc_text(&session, &doc);
    // the right-to-left override: Cancel is the default
    goto_line(&mut session, line_with(&text, "rlo.txt")).await;
    session.keys("<space>x").await;
    let screen = rows(&session);
    assert!(
        screen.contains("U+202E right-to-left override at line 1, column 6"),
        "{}",
        shown(&session)
    );
    assert!(screen.contains("Run it?") && screen.contains("Cancel") && screen.contains("Run"));
    session.keys("<ret>").await;
    session.run_for(Duration::from_millis(150)).await;
    assert!(!has_results(&session, &doc) && !running(&session, &doc));
    assert!(session.app.editor.terminals.list.is_empty());
    assert_eq!(read(&repo, "rlo.txt"), "");
    assert!(!rows(&session).contains("Run it?"));
    // Run is the second choice
    session.keys("<space>x<down><ret>").await;
    finish(&mut session, &doc).await;
    assert_eq!(read(&repo, "rlo.txt"), "\u{202e}x\n");
    assert!(text_of(&session, &doc, "rlo.txt").starts_with("ok "));
    // an escape character asks too
    goto_line(&mut session, line_with(&text, "esc.txt")).await;
    session.keys("<space>x").await;
    assert!(
        rows(&session).contains("U+001B escape (ESC) at line 1, column 7"),
        "{}",
        shown(&session)
    );
    session.keys("<ret>").await;
    session.run_for(Duration::from_millis(100)).await;
    assert_eq!(read(&repo, "esc.txt"), "");
    session.keys("<space>x<down><ret>").await;
    finish(&mut session, &doc).await;
    assert_eq!(read(&repo, "esc.txt"), "a\u{1b}b\n");
    // plain ASCII runs at once
    goto_line(&mut session, line_with(&text, "plain.txt")).await;
    session.keys("<space>x").await;
    assert!(!rows(&session).contains("Run it?"), "{}", shown(&session));
    finish(&mut session, &doc).await;
    assert_eq!(read(&repo, "plain.txt"), "plain\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carriage_return_in_a_command_asks_too() {
    let (repo, doc, mut session) =
        repo_session("cr", &document(&[("sh", "echo a\rb > cr.txt")])).await;
    goto_line(&mut session, 5).await;
    session.keys("<space>x").await;
    assert!(
        rows(&session).contains("carriage return (CR)"),
        "{}",
        shown(&session)
    );
    session.keys("<ret>").await;
    session.run_for(Duration::from_millis(100)).await;
    assert!(!has_results(&session, &doc));
    assert_eq!(read(&repo, "cr.txt"), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn hidden_characters_are_drawn_as_marks_in_both_views() {
    let blocks = [("sh", "echo \u{202e}x \u{1b}[0m \u{200b}y")];
    let (_repo, _doc, mut session) = repo_session("marks", &document(&blocks)).await;
    for view in ["editing view", "render mode"] {
        let screen = rows(&session);
        for mark in ["<U+202E>", "<ESC>", "<U+200B>"] {
            assert!(screen.contains(mark), "{view}: {mark}\n{}", shown(&session));
        }
        assert!(!screen.contains('\u{202e}') && !screen.contains('\u{1b}'));
        session.keys(":markdown-view<ret>").await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_buffer_saved_as_a_folio_document_is_marked_and_wrapped_at_once() {
    let text = format!(
        "# Doc\n\n```sh\necho \u{200b}x\n{}\n```\n",
        long("echo ", '¶', 150)
    );
    let repo = Repo::new(&[("notes.md", &text), (".vortex/folios/a.md", "# A\n")]);
    let mut config = config(false);
    config.editor.soft_wrap.enable = Some(false);
    let loader = super::helpers::test_syntax_loader(Some(
        "[[language]]\nname = \"markdown\"\nsoft-wrap = { enable = false }\n".to_string(),
    ));
    let app = AppBuilder::new()
        .with_config(config)
        .with_lang_loader(loader)
        .with_file(repo.root.join("notes.md"), None)
        .build()
        .unwrap();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut session = Session {
        app,
        tx,
        input: tokio_stream::wrappers::UnboundedReceiverStream::new(rx),
        from_here: false,
    };
    session.first_frame().await;
    assert!(!rows(&session).contains("<U+200B>"), "{}", shown(&session));
    assert!(count_of(&session, '¶') < 150, "{}", shown(&session));
    let folio = repo.doc("notes");
    press(&mut session, &format!(":w {}<ret>", folio.display())).await;
    wait_until(&mut session, "saved there", |session| {
        session.app.editor.document_by_path(&folio).is_some()
    })
    .await;
    assert!(rows(&session).contains("<U+200B>"), "{}", shown(&session));
    assert_eq!(count_of(&session, '¶'), 150, "{}", shown(&session));
    // and moved out again, it is a plain file
    let plain = repo.root.join("plain.md");
    press(&mut session, &format!(":move {}<ret>", plain.display())).await;
    wait_until(&mut session, "moved out", |session| {
        session.app.editor.document_by_path(&plain).is_some()
    })
    .await;
    assert!(!rows(&session).contains("<U+200B>"), "{}", shown(&session));
    assert!(count_of(&session, '¶') < 150, "{}", shown(&session));
}

// ---------------------------------------------------------------------------------------------
// cost

#[tokio::test(flavor = "multi_thread")]
async fn opening_rendering_and_saving_start_no_run() {
    let blocks = [
        ("sh", "echo one >> cost.log"),
        ("bash", "echo two >> cost.log"),
        ("console", "$ echo three >> cost.log"),
    ];
    let repo = Repo::new(&[(".vortex/folios/cost.md", &document(&blocks))]);
    let doc = repo.doc("cost");
    for rendered in [false, true] {
        let mut session = open(&doc, rendered).await;
        session.run_for(Duration::from_millis(200)).await;
        let idle = |session: &Session| {
            session.app.editor.terminals.list.is_empty()
                && !has_results(&session, &doc)
                && !running(&session, &doc)
                && read(&repo, "cost.log").is_empty()
        };
        assert!(idle(&session), "opened (rendered: {rendered})");
        // scrolling the page, switching views, editing and saving
        session.keys("jjjkgg").await;
        session.keys(":markdown-view<ret>").await;
        session.keys(":markdown-view<ret>").await;
        session.keys("ix<esc>:w<ret>").await;
        session.run_for(Duration::from_millis(200)).await;
        assert!(idle(&session), "saved (rendered: {rendered})");
        session.keys(":w!<ret>").await;
        session.keys(":reload<ret>").await;
        session.run_for(Duration::from_millis(200)).await;
        assert!(idle(&session), "reloaded (rendered: {rendered})");
        std::fs::write(&doc, document(&blocks)).unwrap();
    }
}

// ---------------------------------------------------------------------------------------------
// the export and the index

const RELEASE: &str = "# Release\n\n- [ ] build\n\n  ```sh\n  true\n  ```\n\n- [ ] test\n\n  ```sh\n  exit 1\n  ```\n\n- [ ] later\n";

#[tokio::test(flavor = "multi_thread")]
async fn the_export_keeps_blocks_and_boxes_and_adds_no_results() {
    let (repo, doc, mut session) = repo_session("release", RELEASE).await;
    run_on(&mut session, &doc, "  true").await;
    run_on(&mut session, &doc, "exit 1").await;
    assert!(rows(&session).contains("runs: 1 ok · 1 failed"));
    session.keys(":w<ret>").await;
    session.keys(":folio-export<ret>").await;
    let export = repo.root.join(".vortex/folios/release.export.md");
    wait_until(&mut session, "the export", |_| export.exists()).await;
    let exported = std::fs::read_to_string(&export).unwrap();
    assert!(exported.contains("- [x] build"), "{exported}");
    assert!(exported.contains("- [ ] test"), "{exported}");
    assert!(exported.contains("- [ ] later"), "{exported}");
    assert!(exported.contains("```sh\n  true\n  ```"), "{exported}");
    assert!(exported.contains("```sh\n  exit 1\n  ```"), "{exported}");
    for result in ["ok 0.", "exit 1 ·", "runs:", "(stale)", "failed", "stopped"] {
        assert!(!exported.contains(result), "{result}: {exported}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_index_counts_the_runs_and_lists_the_items_with_their_results() {
    let (repo, doc, mut session) = repo_session("release", RELEASE).await;
    let entry = |session: &Session| vortex_term::folios::scan::read(&doc, &doc_text(session, &doc));
    // nothing run yet
    let before = entry(&session);
    assert!(
        !before
            .counts(store::of(&session.app.editor))
            .contains(" ok"),
        "{}",
        before.counts(store::of(&session.app.editor))
    );
    assert!(
        before
            .outline(store::of(&session.app.editor))
            .iter()
            .any(|(_, line)| line == "[ ] build · not run"),
        "{:?}",
        before.outline(store::of(&session.app.editor))
    );
    run_on(&mut session, &doc, "  true").await;
    let one = entry(&session);
    assert!(
        one.counts(store::of(&session.app.editor)).contains("1 ok"),
        "{}",
        one.counts(store::of(&session.app.editor))
    );
    assert!(
        one.outline(store::of(&session.app.editor))
            .iter()
            .any(|(_, line)| line == "[x] build · ok"),
        "{:?}",
        one.outline(store::of(&session.app.editor))
    );
    run_on(&mut session, &doc, "exit 1").await;
    let both = entry(&session);
    assert!(
        both.counts(store::of(&session.app.editor))
            .contains("1 ok · 1 failed"),
        "{}",
        both.counts(store::of(&session.app.editor))
    );
    let outline = both.outline(store::of(&session.app.editor));
    assert!(
        outline.iter().any(|(_, line)| line == "[ ] test · failed"),
        "{outline:?}"
    );
    assert!(
        outline.iter().any(|(_, line)| line == "[ ] later"),
        "{outline:?}"
    );
    let _ = repo;
}
