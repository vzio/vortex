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
