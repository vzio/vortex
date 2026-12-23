//! The terminals as windows (the mod, `:sh`, the window menu, the two modes, the terminal
//! commands, the `vx` shim), against a real shell on a pty.
//!
//! A terminal window is in insert mode (every key goes to the program, `Esc` included; only the
//! mod, `C-space` by default, is the editor's: it enters normal mode) or in normal mode (the
//! normal keymap over the terminal's lines). Entering a terminal's window always lands in insert.
//!
//! The shell is `sh` so rc files don't matter. The shell's work happens on other threads and
//! reaches the editor through the job queue, so the tests pump the event loop until a condition
//! holds, with a deadline, rather than sleeping.

use std::{
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use termina::event::{Event, KeyEvent};
use tokio::sync::mpsc::UnboundedSender;
use tokio_stream::wrappers::UnboundedReceiverStream;
use vortex_term::{
    application::Application,
    config::Config,
    terminal::shim::{self, OpenFile, Request, Response},
};
use vortex_view::{
    current_ref, doc,
    document::Mode,
    editor::{Config as EditorConfig, Severity},
    graphics::Rect,
    input::parse_macro,
    terminal::{ShellStatus, Terminal, TerminalConfig, TerminalPosition},
    ViewId,
};

use super::*;

const DEADLINE: Duration = Duration::from_secs(10);

pub(super) fn config_with_shell(shell: &[&str]) -> Config {
    let mut config = test_config();
    config.editor = EditorConfig {
        terminal: TerminalConfig {
            shell: shell.iter().map(|s| s.to_string()).collect(),
            ..TerminalConfig::default()
        },
        ..test_editor_config()
    };
    config
}

/// An application whose input the test controls, and that keeps running between steps.
pub(super) struct Harness {
    pub(super) app: Application,
    pub(super) tx: UnboundedSender<io::Result<Event>>,
    rx: UnboundedReceiverStream<io::Result<Event>>,
    running: bool,
}

impl Harness {
    pub(super) fn new(builder: AppBuilder) -> anyhow::Result<Self> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        Ok(Self {
            app: builder.build()?,
            tx,
            rx: UnboundedReceiverStream::new(rx),
            running: true,
        })
    }

    fn with_shell(shell: &[&str]) -> anyhow::Result<Self> {
        Self::new(AppBuilder::new().with_config(config_with_shell(shell)))
    }

    pub(super) fn sh() -> anyhow::Result<Self> {
        Self::with_shell(&["sh"])
    }

    /// Runs the event loop for a short while: until it is idle, at most `limit`.
    async fn step(&mut self, limit: Duration) {
        if !self.running {
            return;
        }
        let idle = tokio::time::timeout(limit, self.app.event_loop_until_idle(&mut self.rx));
        if let Ok(still_running) = idle.await {
            self.running = still_running;
        }
    }

    /// Sends the keys (`parse_macro` syntax) and lets the editor process them.
    pub(super) async fn keys(&mut self, keys: &str) -> anyhow::Result<()> {
        for key in parse_macro(keys)? {
            self.tx.send(Ok(Event::Key(KeyEvent::from(key))))?;
        }
        self.step(Duration::from_secs(3)).await;
        Ok(())
    }

    /// Runs the event loop until `cond` holds. Panics with `what` after the deadline.
    pub(super) async fn until(&mut self, what: &str, cond: impl Fn(&Application) -> bool) {
        let start = Instant::now();
        loop {
            if cond(&self.app) {
                return;
            }
            assert!(
                start.elapsed() < DEADLINE,
                "timed out waiting for: {what}\nstatus: {:?}\nscreen:\n{}",
                self.app.editor.get_status(),
                screen(&self.app)
            );
            self.step(Duration::from_millis(100)).await;
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Runs the event loop until `future` (a blocking call on another thread) is done.
    async fn await_blocking<T: Send + 'static>(
        &mut self,
        what: &str,
        handle: tokio::task::JoinHandle<T>,
    ) -> T {
        let start = Instant::now();
        while !handle.is_finished() {
            assert!(
                start.elapsed() < DEADLINE,
                "timed out waiting for: {what}\nstatus: {:?}\nscreen:\n{}",
                self.app.editor.get_status(),
                screen(&self.app)
            );
            self.step(Duration::from_millis(100)).await;
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        handle.await.unwrap()
    }

    /// Runs the event loop for `duration` (to check that something does *not* happen).
    async fn pump_for(&mut self, duration: Duration) {
        let start = Instant::now();
        while start.elapsed() < duration {
            self.step(Duration::from_millis(50)).await;
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    pub(super) async fn finish(mut self) -> anyhow::Result<()> {
        if self.running {
            // closes the shell too: it is dropped with the editor
            for key in parse_macro("<esc>:q!<ret>")? {
                self.tx.send(Ok(Event::Key(KeyEvent::from(key))))?;
            }
            let _ = tokio::time::timeout(Duration::from_secs(2), self.app.event_loop(&mut self.rx))
                .await;
        }
        let errs = self.app.close().await;
        anyhow::ensure!(errs.is_empty(), "errors closing the app: {errs:?}");
        Ok(())
    }
}

/// The scratch terminal, while its shell runs.
fn scratch(app: &Application) -> Option<&Terminal> {
    app.editor.terminals.scratch()
}

/// The scratch terminal's window, while it is shown.
fn scratch_view(app: &Application) -> Option<ViewId> {
    app.editor.view_of(app.editor.terminals.scratch?)
}

/// The focused window's terminal (its own window or its lines in view mode), if it is one.
fn focused_terminal(app: &Application) -> Option<vortex_view::screen::ScreenId> {
    vortex_term::terminal::focused(&app.editor).map(|(screen, _)| screen)
}

/// The terminal shown in the focused window, else the scratch one.
fn terminal(app: &Application) -> Option<&Terminal> {
    focused_terminal(app)
        .and_then(|doc| app.editor.terminals.get(doc))
        .or_else(|| scratch(app))
}

/// The text of a terminal's screen, rows separated by newlines.
fn screen_of(terminal: Option<&Terminal>) -> String {
    let Some(terminal) = terminal else {
        return String::from("<no shell>");
    };
    let mut rows: Vec<String> = Vec::new();
    terminal.shell.visit_cells(|row, _col, cell| {
        while rows.len() <= row as usize {
            rows.push(String::new());
        }
        let text = if cell.text.is_empty() {
            " "
        } else {
            cell.text.as_str()
        };
        rows[row as usize].push_str(text);
    });
    rows.iter()
        .map(|row| row.trim_end())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text of the focused (else the scratch) terminal's screen.
fn screen(app: &Application) -> String {
    screen_of(terminal(app))
}

fn screen_contains(app: &Application, needle: &str) -> bool {
    screen(app).contains(needle)
}

/// A line that ends in `sh`'s prompt: `$` from dash, `sh-3.2$` from the bash that is `sh` on
/// macOS (`#` for root).
pub(super) fn has_prompt(app: &Application) -> bool {
    screen(app)
        .lines()
        .any(|line| line.trim_end().ends_with(['$', '#']))
}

fn shell_running(app: &Application) -> bool {
    scratch(app).is_some()
}

/// Opens the scratch terminal and waits until the shell has drawn its prompt.
pub(super) async fn open_panel(h: &mut Harness) -> anyhow::Result<()> {
    h.keys("<C-space>").await?;
    h.until("the shell's prompt", has_prompt).await;
    Ok(())
}

/// Reads the shim's socket path out of the shell's environment (typed in insert mode).
async fn socket_path(h: &mut Harness, dir: &Path) -> anyhow::Result<PathBuf> {
    let out = dir.join("socket");
    h.keys(&format!(
        "printenv VORTEX_TERMINAL_SOCKET <gt> {}<ret>",
        out.display()
    ))
    .await?;
    let read = || std::fs::read_to_string(&out).unwrap_or_default();
    let start = Instant::now();
    while !read().ends_with('\n') {
        assert!(start.elapsed() < DEADLINE, "no socket path written");
        h.step(Duration::from_millis(50)).await;
    }
    Ok(PathBuf::from(read().trim()))
}

async fn send(socket: PathBuf, request: Request) -> tokio::task::JoinHandle<io::Result<Response>> {
    tokio::task::spawn_blocking(move || shim::send(&socket, &request))
}

fn in_editor(app: &Application) -> bool {
    focused_terminal(app).is_none()
}

/// Whether the focused window shows a terminal's lines (a terminal's normal mode).
fn viewing(app: &Application) -> bool {
    vortex_term::terminal::viewing(&app.editor)
}

/// Starts a program in the focused terminal that prints each byte it reads, one at a time (`od
/// -c`: `033` is Esc, `027` is `C-w`, `024` is `C-t`, `\0` is NUL), and waits until it runs.
async fn raw_loop(h: &mut Harness) -> anyhow::Result<()> {
    h.keys(concat!(
        "stty raw -echo; echo raw-ready; ",
        "while :; do dd bs=1 count=1 2<gt>/dev/null | od -An -c; done<ret>"
    ))
    .await?;
    h.until("the byte reader to run", |app| {
        screen(app).lines().any(|l| l.trim() == "raw-ready")
    })
    .await;
    Ok(())
}

/// How many times `needle` is on the focused terminal's screen.
fn count_on_screen(app: &Application, needle: &str) -> usize {
    screen(app).matches(needle).count()
}

/// How many lines of the screen are exactly `line` (once trimmed).
fn count_lines(app: &Application, line: &str) -> usize {
    screen(app).lines().filter(|l| l.trim() == line).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn mod_shows_and_hides_the_scratch_terminal() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    assert!(scratch(&h.app).is_none());
    let editor_view = h.app.editor.tree.focus;

    h.keys("<C-space>").await?;
    let view = scratch_view(&h.app).expect("shown");
    assert_eq!(h.app.editor.tree.focus, view, "focused");
    assert_eq!(h.app.editor.mode(), Mode::Insert, "lands in insert mode");
    assert!(!viewing(&h.app));
    h.until("the shell's prompt", has_prompt).await;
    let pid = scratch(&h.app).unwrap().shell.pid();

    // in insert mode the mod enters normal mode: the lines show, the terminal stays
    h.keys("<C-space>").await?;
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(viewing(&h.app));
    assert!(focused_terminal(&h.app).is_some());
    assert!(scratch_view(&h.app).is_some(), "still shown");

    // in normal mode it hides the terminal; the shell keeps running
    h.keys("<C-space>").await?;
    assert!(scratch_view(&h.app).is_none(), "hidden");
    assert!(!viewing(&h.app));
    assert_eq!(h.app.editor.tree.focus, editor_view);
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert_eq!(scratch(&h.app).unwrap().shell.pid(), pid);

    // shown again, with the same shell, where it was
    h.keys("<C-space>").await?;
    assert!(scratch_view(&h.app).is_some());
    assert_eq!(scratch(&h.app).unwrap().shell.pid(), pid);
    assert!(focused_terminal(&h.app).is_some());
    h.finish().await
}

/// `:q` and `C-w q` on the scratch terminal hide it, like the mod: the shell keeps running.
#[tokio::test(flavor = "multi_thread")]
async fn q_hides_the_scratch_terminal() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let pid = scratch(&h.app).unwrap().shell.pid();
    h.keys("<C-space>:q<ret>").await?;
    assert!(scratch_view(&h.app).is_none(), "hidden");
    assert!(in_editor(&h.app));
    assert_eq!(h.app.editor.tree.views().count(), 1);
    assert_eq!(scratch(&h.app).unwrap().shell.pid(), pid, "the shell runs");
    h.keys("<C-space>").await?;
    assert!(scratch_view(&h.app).is_some());
    h.keys("<C-space><C-w>q").await?;
    assert!(scratch_view(&h.app).is_none(), "hidden again");
    assert_eq!(scratch(&h.app).unwrap().shell.pid(), pid);
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn mod_hides_it_from_another_window() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    // back to the editor's window with a window motion
    h.keys("<C-space><C-w>k").await?;
    assert!(in_editor(&h.app));
    assert!(scratch_view(&h.app).is_some(), "still shown");
    h.keys("<C-space>").await?;
    assert!(scratch_view(&h.app).is_none(), "hidden");
    assert!(in_editor(&h.app));
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn insert_mode_keys_go_to_the_shell() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let doc_text = doc!(h.app.editor).text().to_string();

    // `i`, `dd` and `x` would change a document; `C-w` is the shell's too
    h.keys("ixdd typed-text").await?;
    h.until("the typed text on the screen", |app| {
        screen_contains(app, "ixdd typed-text")
    })
    .await;
    assert_eq!(doc!(h.app.editor).text().to_string(), doc_text);
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.keys("<C-w>").await?;
    h.until("C-w erased a word in the shell", |app| {
        screen_contains(app, "ixdd") && !screen_contains(app, "typed-text")
    })
    .await;
    assert!(scratch_view(&h.app).is_some(), "C-w went to the shell");
    assert!(focused_terminal(&h.app).is_some());
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.finish().await
}

/// The mod enters normal mode and is not sent to the program.
#[tokio::test(flavor = "multi_thread")]
async fn the_mod_in_insert_mode_does_not_reach_the_program() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    raw_loop(&mut h).await?;
    h.keys("<C-space>").await?;
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(viewing(&h.app));
    h.pump_for(Duration::from_millis(300)).await;
    assert_eq!(count_lines(&h.app, "\\0"), 0, "{}", screen(&h.app));
    // the program is alive: `i` back to insert, and a key reaches it
    h.keys("iz").await?;
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.until("z read by the program", |app| count_lines(app, "z") == 1)
        .await;
    assert_eq!(count_lines(&h.app, "\\0"), 0, "{}", screen(&h.app));
    h.finish().await
}

/// In insert mode `Esc` goes to the program, as often as it is pressed, and the mode stays.
#[tokio::test(flavor = "multi_thread")]
async fn esc_in_insert_mode_goes_to_the_program_every_time() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let view = scratch_view(&h.app).unwrap();
    let windows_before = windows(&h.app);
    raw_loop(&mut h).await?;
    for n in 1..=3 {
        h.keys("<esc>").await?;
        h.until("the Esc read by the program", |app| {
            count_on_screen(app, "033") == n
        })
        .await;
        assert_eq!(h.app.editor.mode(), Mode::Insert);
        assert!(!viewing(&h.app));
        assert_eq!(h.app.editor.tree.focus, view);
    }
    h.keys("<esc><esc>").await?;
    h.until("five Esc read by the program", |app| {
        count_on_screen(app, "033") == 5
    })
    .await;
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert_eq!(windows(&h.app), windows_before);
    assert_eq!(scratch_view(&h.app), Some(view));
    h.finish().await
}

/// `C-w`, `C-t` and `C-S-t` are the program's in insert mode: nothing moves, nothing is rerun.
/// (`C-S-t` is the same byte as `C-t`: a terminal has no `C-T`.)
#[tokio::test(flavor = "multi_thread")]
async fn ctrl_w_ctrl_t_and_ctrl_shift_t_in_insert_mode_go_to_the_program() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let view = scratch_view(&h.app).unwrap();
    let windows_before = windows(&h.app);
    raw_loop(&mut h).await?;

    h.keys("<C-w>").await?;
    h.until("C-w (027) read by the program", |app| {
        count_on_screen(app, "027") == 1
    })
    .await;
    h.keys("<C-t>").await?;
    h.until("C-t (024) read by the program", |app| {
        count_on_screen(app, "024") == 1
    })
    .await;
    h.keys("<C-T>").await?;
    h.until("C-S-t (024) read by the program", |app| {
        count_on_screen(app, "024") == 2
    })
    .await;
    // `C-w j` is two bytes for the program, not a window motion
    h.keys("<C-w>j").await?;
    h.until("C-w again and j", |app| {
        count_on_screen(app, "027") == 2 && count_lines(app, "j") == 1
    })
    .await;

    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(!viewing(&h.app));
    assert_eq!(h.app.editor.tree.focus, view);
    assert_eq!(scratch_view(&h.app), Some(view));
    assert_eq!(windows(&h.app), windows_before);
    assert!(h.app.editor.terminals.strip.is_none());
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn sh_command_runs_in_the_scratch_terminal() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    h.keys(":sh echo hi-$((1+1))<ret>").await?;
    assert!(scratch_view(&h.app).is_some());
    assert!(focused_terminal(&h.app).is_some());
    h.until("the output", |app| {
        screen(app).lines().any(|line| line.trim() == "hi-2")
    })
    .await;

    // the long name, and no command: just shows it
    h.keys("<C-space><C-space>").await?;
    assert!(scratch_view(&h.app).is_none());
    h.keys(":run-shell-command<ret>").await?;
    assert!(focused_terminal(&h.app).is_some());
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn exit_closes_the_window() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    h.keys("exit<ret>").await?;
    h.until("the window to close", |app| !shell_running(app))
        .await;
    assert!(scratch_view(&h.app).is_none());
    assert!(in_editor(&h.app));
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(h.app.editor.screens.is_empty());

    // a fresh shell
    h.keys("<C-space>").await?;
    assert!(scratch(&h.app).is_some() && focused_terminal(&h.app).is_some());
    h.until("the new prompt", has_prompt).await;
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn sh_exit_closes_the_window() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    h.keys(":sh exit<ret>").await?;
    h.until("the window to close", |app| !shell_running(app))
        .await;
    assert!(scratch_view(&h.app).is_none());

    h.keys(":sh echo again<ret>").await?;
    assert!(focused_terminal(&h.app).is_some());
    h.until("the output of the new shell", |app| {
        screen(app).lines().any(|line| line.trim() == "again")
    })
    .await;
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn shim_focus_focuses_the_editor_window() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let socket = socket_path(&mut h, dir.path()).await?;
    assert!(focused_terminal(&h.app).is_some());

    let call = send(socket, Request::Focus).await;
    let response = h.await_blocking("the answer to Focus", call).await?;
    assert_eq!(response, Response::Done);
    assert!(in_editor(&h.app));
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(scratch_view(&h.app).is_some(), "the terminal stays shown");
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn shim_open_goes_to_line_and_column() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "one\ntwo three\nfour\n")?;
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let socket = socket_path(&mut h, dir.path()).await?;

    let request = Request::Open {
        files: vec![OpenFile {
            path: file.clone(),
            line: Some(2),
            column: Some(3),
        }],
        wait: false,
    };
    let call = send(socket, request).await;
    let response = h.await_blocking("the answer to Open", call).await?;
    assert_eq!(response, Response::Done);

    let editor = &h.app.editor;
    // in the window for documents, which has the focus
    assert!(in_editor(&h.app));
    assert!(scratch_view(&h.app).is_some());
    let (view, document) = current_ref!(editor);
    assert_eq!(
        document.path().map(|p| p.canonicalize().unwrap()),
        Some(file.canonicalize()?)
    );
    let text = document.text().slice(..);
    let cursor = document.selection(view.id).primary().cursor(text);
    let line = text.char_to_line(cursor);
    assert_eq!((line, cursor - text.line_to_char(line)), (1, 2));
    assert!(editor.terminals.waiters.is_empty());
    h.finish().await
}

/// `vx --wait`: the client is answered when the buffer is closed.
async fn open_and_wait(
    h: &mut Harness,
    dir: &Path,
) -> anyhow::Result<(PathBuf, tokio::task::JoinHandle<io::Result<Response>>)> {
    let file = dir.join("msg.txt");
    std::fs::write(&file, "message\n")?;
    let socket = socket_path(h, dir).await?;
    let request = Request::Open {
        files: vec![OpenFile {
            path: file.clone(),
            line: None,
            column: None,
        }],
        wait: true,
    };
    let call = send(socket, request).await;
    h.until("the file to open", |app| {
        app.editor.terminals.waiters.len() == 1
    })
    .await;
    // nothing answers while the buffer is open
    h.pump_for(Duration::from_millis(300)).await;
    assert!(!call.is_finished(), "answered before the buffer closed");
    assert!(scratch_view(&h.app).is_some());
    assert!(in_editor(&h.app));
    assert!(doc!(h.app.editor).path().is_some());
    Ok((file, call))
}

#[tokio::test(flavor = "multi_thread")]
async fn shim_wait_answers_when_the_buffer_closes() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let (file, call) = open_and_wait(&mut h, dir.path()).await?;

    h.keys(":q<ret>").await?;
    let response = h.await_blocking("the answer after :q", call).await?;
    assert_eq!(response, Response::Done);
    assert!(h.running, "`:q` on the awaited buffer quit the editor");
    assert!(focused_terminal(&h.app).is_some(), "back in the terminal");
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(h.app.editor.terminals.waiters.is_empty());
    assert!(h.app.editor.documents().all(|d| d.path() != Some(&file)));
    assert_eq!(std::fs::read_to_string(&file)?, "message\n");
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn shim_wait_answers_after_wq() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let (file, call) = open_and_wait(&mut h, dir.path()).await?;

    h.keys("A!<esc>:wq<ret>").await?;
    let response = h.await_blocking("the answer after :wq", call).await?;
    assert_eq!(response, Response::Done);
    assert!(h.running);
    assert!(focused_terminal(&h.app).is_some());
    assert_eq!(std::fs::read_to_string(&file)?, "message!\n");
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn shim_wait_answers_after_force_quit() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let (file, call) = open_and_wait(&mut h, dir.path()).await?;

    h.keys("A!<esc>:q!<ret>").await?;
    let response = h.await_blocking("the answer after :q!", call).await?;
    assert_eq!(response, Response::Done);
    assert!(h.running);
    assert!(focused_terminal(&h.app).is_some());
    assert_eq!(std::fs::read_to_string(&file)?, "message\n");
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn status_of_the_last_command() -> anyhow::Result<()> {
    if std::process::Command::new("bash")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("bash is missing, skipping");
        return Ok(());
    }
    let mut h = Harness::with_shell(&["bash"])?;
    h.keys("<C-space>").await?;
    h.until("the prompt", |app| {
        scratch(app).is_some_and(|terminal| {
            let mut any = false;
            terminal
                .shell
                .visit_cells(|_, _, cell| any |= !cell.text.trim().is_empty());
            any
        })
    })
    .await;

    h.keys("false<ret><C-space><C-space>").await?;
    assert!(scratch_view(&h.app).is_none());
    h.until("the status to be Finished(1)", |app| {
        scratch(app).map(|t| t.shell.status()) == Some(ShellStatus::Finished(1))
    })
    .await;

    // seeing the terminal again acknowledges the result
    h.keys("<C-space>").await?;
    assert_eq!(scratch(&h.app).unwrap().shell.status(), ShellStatus::Idle);
    h.finish().await
}

async fn popup_command(command: &str) -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    h.keys(command).await?;
    h.until(
        "the command to run",
        |app| matches!(app.editor.get_status(), Some((msg, _)) if msg.as_ref() == "Command run"),
    )
    .await;
    assert!(scratch(&h.app).is_none(), "{command} started the shell");
    assert!(in_editor(&h.app));
    h.finish().await
}

/// `:!` and `:shell-popup` keep their old behaviour: a popup, not a terminal.
#[tokio::test(flavor = "multi_thread")]
async fn bang_without_space_is_a_popup() -> anyhow::Result<()> {
    popup_command(":!echo popup<ret>").await
}

#[tokio::test(flavor = "multi_thread")]
async fn bang_with_space_is_a_popup() -> anyhow::Result<()> {
    popup_command(":! echo popup<ret>").await
}

#[tokio::test(flavor = "multi_thread")]
async fn shell_popup_is_a_popup() -> anyhow::Result<()> {
    popup_command(":shell-popup echo popup<ret>").await
}

fn bash() -> bool {
    std::process::Command::new("bash")
        .arg("--version")
        .output()
        .is_ok()
}

/// The text of the focused terminal's document (normal mode's lines) and its primary selection.
fn view_selection(app: &Application) -> (String, String) {
    let (view, doc) = current_ref!(app.editor);
    let text = doc.text().slice(..);
    let range = doc.selection(view.id).primary();
    (
        text.to_string(),
        text.slice(range.from()..range.to()).to_string(),
    )
}

// ---------------------------------------------------------------------------------------------
// Helpers for the tests below
// ---------------------------------------------------------------------------------------------

fn config_at(shell: &[&str], position: TerminalPosition, size: u16) -> Config {
    let mut config = test_config();
    config.editor = EditorConfig {
        terminal: TerminalConfig {
            shell: shell.iter().map(|s| s.to_string()).collect(),
            position,
            size,
            ..TerminalConfig::default()
        },
        ..test_editor_config()
    };
    config
}

fn windows(app: &Application) -> usize {
    app.editor.tree.windows().count()
}

pub(super) fn area_of(app: &Application, view: ViewId) -> Rect {
    app.editor.tree.window(view).expect("a window").area()
}

fn near(actual: u16, expected: f64, tolerance: f64) -> bool {
    (actual as f64 - expected).abs() <= tolerance
}

/// The process is gone (or only a zombie).
fn process_gone(pid: u32) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Err(_) => true,
        Ok(stat) => stat
            .rsplit(')')
            .next()
            .is_some_and(|rest| rest.trim_start().starts_with('Z')),
    }
}

/// The text of the line of the primary cursor of the focused document.
fn cursor_line_text(app: &Application) -> String {
    let (view, doc) = current_ref!(app.editor);
    let text = doc.text().slice(..);
    let line = doc.selection(view.id).primary().cursor_line(text);
    text.line(line).to_string()
}

fn cursor_line(app: &Application) -> usize {
    let (view, doc) = current_ref!(app.editor);
    let text = doc.text().slice(..);
    doc.selection(view.id).primary().cursor_line(text)
}

fn status_text(app: &Application) -> String {
    app.editor
        .get_status()
        .map(|(message, _)| message.to_string())
        .unwrap_or_default()
}

fn error_text(app: &Application) -> Option<String> {
    app.editor
        .get_status()
        .filter(|(_, severity)| **severity == Severity::Error)
        .map(|(message, _)| message.to_string())
}

fn yanked(app: &Application) -> Option<String> {
    app.editor
        .registers
        .first('"', &app.editor)
        .map(|s| s.to_string())
}

/// Waits for the first prompt of a bash with Vortex's integration, then for the screen to settle.
async fn open_bash(h: &mut Harness) -> anyhow::Result<()> {
    h.keys("<C-space>").await?;
    h.until("the markers", |app| {
        scratch(app).is_some_and(|t| t.shell.has_vortex_integration())
    })
    .await;
    h.pump_for(Duration::from_millis(300)).await;
    Ok(())
}

/// Runs `command` in the focused terminal (insert mode) and waits for a line `out` on its screen.
async fn run_and_wait(h: &mut Harness, command: &str, out: &str) -> anyhow::Result<()> {
    h.keys(command).await?;
    h.keys("<ret>").await?;
    h.until(out, |app| screen(app).lines().any(|l| l == out))
        .await;
    h.pump_for(Duration::from_millis(200)).await;
    Ok(())
}

// 1. The scratch terminal's place and size

#[tokio::test(flavor = "multi_thread")]
async fn scratch_terminal_at_the_bottom_by_default() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    let editor_view = h.app.editor.tree.focus;
    let tree = h.app.editor.tree.area();
    open_panel(&mut h).await?;
    let view = scratch_view(&h.app).expect("shown");
    let area = area_of(&h.app, view);
    assert_eq!(area.x, tree.x, "full width: {area:?} in {tree:?}");
    assert_eq!(area.width, tree.width, "full width: {area:?} in {tree:?}");
    assert_eq!(
        area.y + area.height,
        tree.y + tree.height,
        "at the bottom: {area:?} in {tree:?}"
    );
    assert!(
        near(area.height, tree.height as f64 * 0.33, 3.0),
        "about 33%: {area:?} in {tree:?}"
    );
    // the editor window is above it
    let above = area_of(&h.app, editor_view);
    assert_eq!(above.y, tree.y);
    assert!(above.y + above.height <= area.y);
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn scratch_terminal_on_the_right() -> anyhow::Result<()> {
    let mut h = Harness::new(AppBuilder::new().with_config(config_at(
        &["sh"],
        TerminalPosition::Right,
        40,
    )))?;
    let tree = h.app.editor.tree.area();
    h.keys(":sh<ret>").await?;
    h.until("the shell's prompt", has_prompt).await;
    let view = scratch_view(&h.app).expect("shown");
    assert_eq!(h.app.editor.tree.focus, view);
    let area = area_of(&h.app, view);
    assert_eq!(area.y, tree.y, "full height: {area:?} in {tree:?}");
    assert_eq!(
        area.height, tree.height,
        "full height: {area:?} in {tree:?}"
    );
    assert_eq!(
        area.x + area.width,
        tree.x + tree.width,
        "the right edge: {area:?} in {tree:?}"
    );
    assert!(
        near(area.width, tree.width as f64 * 0.40, 3.0),
        "about 40%: {area:?} in {tree:?}"
    );
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn scratch_terminal_at_the_top() -> anyhow::Result<()> {
    let mut h =
        Harness::new(AppBuilder::new().with_config(config_at(&["sh"], TerminalPosition::Top, 50)))?;
    let tree = h.app.editor.tree.area();
    h.keys(":sh<ret>").await?;
    h.until("the shell's prompt", has_prompt).await;
    let area = area_of(&h.app, scratch_view(&h.app).expect("shown"));
    assert_eq!(area.y, tree.y, "at the top: {area:?} in {tree:?}");
    assert_eq!(area.x, tree.x);
    assert_eq!(area.width, tree.width, "full width: {area:?} in {tree:?}");
    assert!(
        near(area.height, tree.height as f64 * 0.50, 3.0),
        "about 50%: {area:?} in {tree:?}"
    );
    h.finish().await
}

// 2. Hiding and showing, window motions

#[tokio::test(flavor = "multi_thread")]
async fn mod_brings_it_back_at_the_same_place_and_size() -> anyhow::Result<()> {
    let mut h = Harness::new(AppBuilder::new().with_config(config_at(
        &["sh"],
        TerminalPosition::Right,
        40,
    )))?;
    open_panel(&mut h).await?;
    let before = area_of(&h.app, scratch_view(&h.app).unwrap());
    let pid = scratch(&h.app).unwrap().shell.pid();
    let editor_windows = windows(&h.app);

    h.keys("<C-space><C-space>").await?;
    assert!(scratch_view(&h.app).is_none());
    assert_eq!(windows(&h.app), editor_windows - 1);
    // the editor window has the whole width again
    assert_eq!(
        area_of(&h.app, h.app.editor.tree.focus).width,
        h.app.editor.tree.area().width
    );
    assert!(shell_running(&h.app), "the shell keeps running");

    h.keys("<C-space>").await?;
    let view = scratch_view(&h.app).expect("shown again");
    assert_eq!(area_of(&h.app, view), before);
    assert_eq!(scratch(&h.app).unwrap().shell.pid(), pid, "the same shell");
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn window_motions_go_to_and_from_the_scratch_terminal() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    let editor_view = h.app.editor.tree.focus;
    open_panel(&mut h).await?;
    let view = scratch_view(&h.app).unwrap();
    assert_eq!(h.app.editor.mode(), Mode::Insert);

    // out: the mod, then a window motion of the normal keymap: focus on the editor window
    h.keys("<C-space>").await?;
    assert!(viewing(&h.app));
    h.keys("<C-w>k").await?;
    assert_eq!(h.app.editor.tree.focus, editor_view);
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    // in: insert mode, focus on the terminal
    h.keys("<C-w>j").await?;
    assert_eq!(h.app.editor.tree.focus, view);
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    // and again
    h.keys("<C-space><C-w>k").await?;
    assert_eq!(h.app.editor.tree.focus, editor_view);
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    h.keys("<C-w>j").await?;
    assert_eq!(h.app.editor.tree.focus, view);
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.finish().await
}

/// Entering a terminal's window lands in insert mode and shows the live screen, whatever mode it
/// was left in.
#[tokio::test(flavor = "multi_thread")]
async fn entering_a_terminal_lands_in_insert_whatever_mode_it_was_left_in() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    let editor_view = h.app.editor.tree.focus;
    open_panel(&mut h).await?;
    let view = scratch_view(&h.app).unwrap();

    // left in normal mode (the mod, then a window motion), entered by a window motion
    h.keys("<C-space>").await?;
    assert!(viewing(&h.app));
    h.keys("<C-w>k").await?;
    assert_eq!(h.app.editor.tree.focus, editor_view);
    h.keys("<C-w>j").await?;
    assert_eq!(h.app.editor.tree.focus, view);
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(!viewing(&h.app));
    h.keys("echo live-$((1+2))<ret>").await?;
    h.until("the shell is live", |app| count_lines(app, "live-3") == 1)
        .await;

    // left after roaming in normal mode
    h.keys("<C-space>gg").await?;
    assert!(viewing(&h.app));
    assert_eq!(cursor_line(&h.app), 0);
    h.keys("<C-w>k<C-w>j").await?;
    assert_eq!(h.app.editor.tree.focus, view);
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(!viewing(&h.app));
    h.keys("echo live-$((2+3))<ret>").await?;
    h.until("the shell is live again", |app| {
        count_lines(app, "live-5") == 1
    })
    .await;

    // hidden from normal mode, shown again with the mod
    h.keys("<C-space>k").await?;
    assert!(viewing(&h.app));
    h.keys("<C-space>").await?;
    assert!(scratch_view(&h.app).is_none(), "hidden");
    assert_eq!(h.app.editor.tree.focus, editor_view);
    h.keys("<C-space>").await?;
    let shown = scratch_view(&h.app).expect("shown again");
    assert_eq!(h.app.editor.tree.focus, shown);
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(!viewing(&h.app));
    h.keys("echo live-$((3+4))<ret>").await?;
    h.until("the shell is live after the mod", |app| {
        count_lines(app, "live-7") == 1
    })
    .await;
    h.finish().await
}

// 3. More terminals

async fn new_terminal_with(keys: &str, expect_split_wider: bool) -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    let before = windows(&h.app);
    assert!(h.app.editor.terminals.scratch.is_none());
    h.keys(keys).await?;
    assert_eq!(windows(&h.app), before + 1, "a window was added");
    let doc = focused_terminal(&h.app).expect("the new terminal is focused");
    assert_ne!(Some(doc), h.app.editor.terminals.scratch, "not the scratch");
    assert_eq!(h.app.editor.terminals.list.len(), 1);
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.until("the new shell's prompt", has_prompt).await;
    let tree = h.app.editor.tree.area();
    let area = area_of(&h.app, h.app.editor.tree.focus);
    if expect_split_wider {
        // beside the editor window
        assert_eq!(area.height, tree.height, "{area:?} in {tree:?}");
        assert!(area.width < tree.width);
    } else {
        // below it
        assert_eq!(area.width, tree.width, "{area:?} in {tree:?}");
        assert!(area.height < tree.height);
    }
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn window_menu_opens_a_terminal_in_a_horizontal_split() -> anyhow::Result<()> {
    new_terminal_with("<C-w>Ts", false).await
}

#[tokio::test(flavor = "multi_thread")]
async fn window_menu_opens_a_terminal_in_a_vertical_split() -> anyhow::Result<()> {
    new_terminal_with("<C-w>Tv", true).await
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_command_opens_a_terminal_in_a_horizontal_split() -> anyhow::Result<()> {
    new_terminal_with(":terminal<ret>", false).await
}

#[tokio::test(flavor = "multi_thread")]
async fn vterminal_command_opens_a_terminal_in_a_vertical_split() -> anyhow::Result<()> {
    new_terminal_with(":vterminal<ret>", true).await
}

/// The mod only shows and hides the scratch terminal: in another terminal's normal mode it
/// leaves that terminal (the focus goes to the window for documents, the terminal stays shown).
#[tokio::test(flavor = "multi_thread")]
async fn mod_only_shows_and_hides_the_scratch_terminal() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    h.keys(":terminal<ret>").await?;
    let other = focused_terminal(&h.app).expect("a terminal");
    h.until("its prompt", has_prompt).await;
    let before = windows(&h.app);

    // from the terminal's normal mode the mod leaves it: the focus goes to the editor window
    h.keys("<C-space>").await?;
    assert!(viewing(&h.app));
    h.keys("<C-space>").await?;
    assert!(in_editor(&h.app));
    assert!(!viewing(&h.app));
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(h.app.editor.view_of(other).is_some(), "the terminal stays");
    assert!(h.app.editor.terminals.scratch.is_none(), "no scratch one");
    assert_eq!(windows(&h.app), before);

    // from the editor it shows the scratch terminal, a new one
    h.keys("<C-space>").await?;
    let scratch_doc = h
        .app
        .editor
        .terminals
        .scratch
        .expect("the scratch terminal");
    assert_ne!(scratch_doc, other);
    assert_eq!(windows(&h.app), before + 1);
    assert!(h.app.editor.view_of(other).is_some(), "the other stays");
    assert_eq!(focused_terminal(&h.app), Some(scratch_doc));
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.until("the scratch prompt", has_prompt).await;

    // and hides only that one
    h.keys("<C-space><C-space>").await?;
    assert!(scratch_view(&h.app).is_none());
    assert_eq!(windows(&h.app), before);
    assert!(h.app.editor.view_of(other).is_some());
    assert_eq!(h.app.editor.terminals.list.len(), 2);
    h.finish().await
}

/// From a text window's insert mode the mod shows the scratch terminal too (unless
/// `[keys.insert]` binds it).
#[tokio::test(flavor = "multi_thread")]
async fn mod_in_a_documents_insert_mode_shows_the_scratch_terminal() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    let editor_view = h.app.editor.tree.focus;
    h.keys("i").await?;
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(in_editor(&h.app));

    h.keys("<C-space>").await?;
    let view = scratch_view(&h.app).unwrap_or_else(|| {
        panic!(
            "shown; the document is {:?}",
            doc!(h.app.editor).text().to_string()
        )
    });
    assert_ne!(view, editor_view);
    assert_eq!(h.app.editor.tree.focus, view);
    assert!(focused_terminal(&h.app).is_some());
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(!viewing(&h.app));
    h.until("the shell's prompt", has_prompt).await;
    h.finish().await
}

/// Remapping `toggle_terminal` moves all three uses of the mod, and the old key is the
/// program's.
#[tokio::test(flavor = "multi_thread")]
async fn a_remapped_toggle_moves_the_mod() -> anyhow::Result<()> {
    let toml = "[keys.normal]\nC-o = \"toggle_terminal\"\nC-space = \"no_op\"\n";
    let loaded = vortex_term::config::Config::load(
        Ok(&toml.to_string()),
        Err(vortex_term::config::ConfigLoadError::default()),
    )
    .unwrap();
    let mut config = config_with_shell(&["sh"]);
    config.keys = loaded.keys;
    let mut h = Harness::new(AppBuilder::new().with_config(config))?;
    let editor_view = h.app.editor.tree.focus;

    // from the editor: shows the scratch terminal, and the old key does nothing there
    h.keys("<C-space>").await?;
    assert!(scratch_view(&h.app).is_none());
    h.keys("<C-o>").await?;
    let view = scratch_view(&h.app).expect("shown by C-o");
    assert_eq!(h.app.editor.tree.focus, view);
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.until("the shell's prompt", has_prompt).await;
    raw_loop(&mut h).await?;

    // in insert mode the old mod is the program's (NUL) and C-o enters normal mode
    h.keys("<C-space>").await?;
    h.until("NUL read by the program", |app| {
        count_lines(app, "\\0") == 1
    })
    .await;
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(!viewing(&h.app));
    h.keys("<C-o>").await?;
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(viewing(&h.app));
    h.pump_for(Duration::from_millis(200)).await;
    assert_eq!(count_lines(&h.app, "\\0"), 1, "C-o didn't reach it");

    // in normal mode C-o hides the terminal
    h.keys("<C-o>").await?;
    assert!(scratch_view(&h.app).is_none(), "hidden by C-o");
    assert_eq!(h.app.editor.tree.focus, editor_view);
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(shell_running(&h.app));
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn q_closes_another_terminal_and_kills_its_shell() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    let before = windows(&h.app);
    h.keys(":terminal<ret>").await?;
    let doc = focused_terminal(&h.app).expect("a terminal");
    h.until("its prompt", has_prompt).await;
    let pid = h
        .app
        .editor
        .terminals
        .get(doc)
        .unwrap()
        .shell
        .pid()
        .unwrap();
    assert!(!process_gone(pid));

    h.keys("<C-space>:q<ret>").await?;
    assert!(h.running, "`:q` quit the editor");
    assert_eq!(windows(&h.app), before, "its window is closed");
    assert!(
        h.app.editor.terminals.get(doc).is_none(),
        "the terminal is gone"
    );
    assert!(h.app.editor.terminals.list.is_empty());
    assert!(in_editor(&h.app));
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    let start = Instant::now();
    while !process_gone(pid) {
        assert!(start.elapsed() < DEADLINE, "the shell {pid} still runs");
        h.step(Duration::from_millis(50)).await;
    }
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn ctrl_w_v_in_a_terminal_opens_another_terminal() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let first = focused_terminal(&h.app).unwrap();
    let before = windows(&h.app);
    h.keys("<C-space><C-w>v").await?;
    assert_eq!(windows(&h.app), before + 1);
    let second = focused_terminal(&h.app).expect("a terminal is focused");
    assert_ne!(first, second);
    assert_eq!(h.app.editor.terminals.list.len(), 2);
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.until("the new prompt", has_prompt).await;
    // the first is still shown and still the scratch one
    assert!(h.app.editor.view_of(first).is_some());
    assert_eq!(h.app.editor.terminals.scratch, Some(first));
    h.finish().await
}

// 4. Resizing

#[tokio::test(flavor = "multi_thread")]
async fn splits_resize_the_shell() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let first = focused_terminal(&h.app).unwrap();
    let first_view = h.app.editor.tree.focus;
    let _ = first;
    let inner_size = |app: &Application| {
        let inner = app
            .editor
            .tree
            .screen_view(first_view)
            .unwrap()
            .inner_area();
        (inner.height, inner.width)
    };
    let shell_size = |app: &Application| {
        let size = app.editor.terminals.get(first).unwrap().shell.size();
        (size.rows, size.cols)
    };
    h.until("the shell sized to its window", |app| {
        shell_size(app) == inner_size(app)
    })
    .await;
    let (rows, cols) = shell_size(&h.app);
    let tree = h.app.editor.tree.area();
    assert_eq!(cols, tree.width, "full width");

    // a vertical split of the editor window above doesn't change the terminal's width
    h.keys("<C-space><C-w>k<C-w>v").await?;
    h.keys("<C-w>j").await?;
    assert_eq!(focused_terminal(&h.app), Some(first));
    h.pump_for(Duration::from_millis(200)).await;
    assert_eq!(shell_size(&h.app), (rows, cols));
    assert_eq!(shell_size(&h.app), inner_size(&h.app));

    // a terminal beside it halves its width, right away
    h.keys("<C-space><C-w>Tv").await?;
    let second = focused_terminal(&h.app).expect("a new terminal");
    assert_ne!(second, first);
    let (_, narrow) = shell_size(&h.app);
    assert!(
        near(narrow, cols as f64 / 2.0, 3.0),
        "about half of {cols}: {narrow}"
    );
    assert_eq!(shell_size(&h.app), inner_size(&h.app));
    let sum = area_of(&h.app, first_view).width + area_of(&h.app, h.app.editor.tree.focus).width;
    assert!(sum == cols || sum + 1 == cols, "{sum} of {cols}");

    // and the shell knows: stty reports the same
    h.until("the new prompt", has_prompt).await;
    h.keys("<C-space><C-w>h").await?;
    assert_eq!(focused_terminal(&h.app), Some(first));
    let (rows, cols) = shell_size(&h.app);
    h.keys("stty size<ret>").await?;
    let wanted = format!("{rows} {cols}");
    h.until("stty size", |app| {
        screen(app).lines().any(|l| l.trim() == wanted)
    })
    .await;

    // closing the neighbour gives the width back
    h.keys("<C-space><C-w>l<C-space>:q<ret>").await?;
    h.until("the width back", |app| shell_size(app).1 > cols)
        .await;
    h.finish().await
}

// 5. Normal mode: the normal keymap over the terminal's lines

/// `seq 1 200` in the focused terminal (insert mode), settled.
async fn fill_scrollback(h: &mut Harness) -> anyhow::Result<()> {
    h.keys("seq 1 200<ret>").await?;
    h.until("the end of the output", |app| {
        screen(app).lines().any(|l| l == "200")
    })
    .await;
    h.pump_for(Duration::from_millis(200)).await;
    Ok(())
}

/// The scrollback is the document: `gg`, search, `v` selects straight away, `jj` extends, `y`
/// yanks.
#[tokio::test(flavor = "multi_thread")]
async fn normal_mode_roams_the_scrollback_searches_selects_and_yanks() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    fill_scrollback(&mut h).await?;

    // the mod: normal mode, the lines are the document
    h.keys("<C-space>").await?;
    assert!(viewing(&h.app));
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(focused_terminal(&h.app).is_some());

    // `gg` goes to the top of the scrollback
    h.keys("gg").await?;
    assert!(viewing(&h.app));
    assert_eq!(cursor_line(&h.app), 0);
    let (text, _) = view_selection(&h.app);
    assert!(
        text.contains("\n1\n2\n"),
        "the scrollback is the document:\n{text}"
    );
    assert!(text.lines().count() > 200);

    // search for a line
    h.keys("/150<ret>").await?;
    assert!(viewing(&h.app));
    assert_eq!(cursor_line_text(&h.app).trim_end(), "150");
    assert_eq!(view_selection(&h.app).1, "150");

    // `v` selects straight away, `jj` extends it, `y` yanks and ends the selection
    h.keys("v").await?;
    assert_eq!(h.app.editor.mode(), Mode::Select);
    h.keys("jj").await?;
    assert_eq!(view_selection(&h.app).1, "150\n151\n152");
    h.keys("y").await?;
    assert_eq!(yanked(&h.app).as_deref(), Some("150\n151\n152"));
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(viewing(&h.app));
    h.finish().await
}

/// `i`, `a`, `I`, `A` and `Esc` snap back to the live prompt, wherever the cursor roamed.
#[tokio::test(flavor = "multi_thread")]
async fn i_a_capital_i_capital_a_and_esc_snap_back_to_the_prompt() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    fill_scrollback(&mut h).await?;
    let view = scratch_view(&h.app).unwrap();
    for (n, keys) in ["i", "a", "I", "<esc>"].into_iter().enumerate() {
        h.keys("<C-space>gg").await?;
        assert!(viewing(&h.app), "{keys}");
        assert_eq!(cursor_line(&h.app), 0, "{keys}");
        h.keys(keys).await?;
        assert_eq!(h.app.editor.mode(), Mode::Insert, "{keys}");
        assert!(!viewing(&h.app), "{keys}");
        assert_eq!(h.app.editor.tree.focus, view, "{keys}");
        // typing goes to the shell's prompt
        let word = format!("snapped-{n}");
        h.keys(&format!("echo {word}<ret>")).await?;
        h.until(&word, |app| count_lines(app, &word) == 1).await;
    }
    h.finish().await
}

/// `A` snaps back like `i`, `a` and `I`.
#[tokio::test(flavor = "multi_thread")]
async fn a_capital_a_snaps_back_to_the_prompt() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    fill_scrollback(&mut h).await?;
    let view = scratch_view(&h.app).unwrap();
    h.keys("<C-space>gg").await?;
    assert!(viewing(&h.app));
    assert_eq!(cursor_line(&h.app), 0);
    h.keys("A").await?;
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(!viewing(&h.app));
    assert_eq!(h.app.editor.tree.focus, view);
    h.keys("echo snapped-a<ret>").await?;
    h.until("the output", |app| count_lines(app, "snapped-a") == 1)
        .await;
    h.finish().await
}

/// `Esc` in select mode goes straight to insert, snapping back.
#[tokio::test(flavor = "multi_thread")]
async fn esc_from_select_mode_goes_straight_to_insert() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    fill_scrollback(&mut h).await?;
    h.keys("<C-space>gg").await?;
    h.keys("v").await?;
    assert_eq!(h.app.editor.mode(), Mode::Select);
    assert!(viewing(&h.app));
    h.keys("<esc>").await?;
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(!viewing(&h.app));
    h.keys("echo from-select<ret>").await?;
    h.until("the output", |app| count_lines(app, "from-select") == 1)
        .await;
    h.finish().await
}

/// Keys that change text do nothing and say so; the mode and the lines stay.
#[tokio::test(flavor = "multi_thread")]
async fn text_keys_refuse_in_a_terminals_normal_mode() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    run_and_wait(&mut h, "echo some-output", "some-output").await?;
    h.keys("<C-space>").await?;
    let (text, _) = view_selection(&h.app);
    // `x` is `extend_line_below` in this keymap: it selects, it changes no text
    h.keys("x").await?;
    assert_eq!(view_selection(&h.app).0, text);
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(viewing(&h.app));
    for key in ["d", "p", "u", "c", "o"] {
        h.app.editor.clear_status();
        h.keys(key).await?;
        assert_eq!(view_selection(&h.app).0, text, "{key} changed the lines");
        assert_eq!(h.app.editor.mode(), Mode::Normal, "{key}");
        assert!(viewing(&h.app), "{key}");
        assert_eq!(
            error_text(&h.app).as_deref(),
            Some("a terminal has no text to edit"),
            "{key}"
        );
    }
    h.finish().await
}

/// The normal keymap's window motions and `:` work from a terminal's normal mode.
#[tokio::test(flavor = "multi_thread")]
async fn window_motions_and_commands_work_in_a_terminals_normal_mode() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    let editor_view = h.app.editor.tree.focus;
    h.keys(":terminal<ret>").await?;
    let first = focused_terminal(&h.app).expect("a terminal");
    h.until("its prompt", has_prompt).await;
    let before = windows(&h.app);

    // a window motion
    h.keys("<C-space>").await?;
    assert!(viewing(&h.app));
    h.keys("<C-w>k").await?;
    assert_eq!(h.app.editor.tree.focus, editor_view);
    h.keys("<C-w>j").await?;
    assert_eq!(focused_terminal(&h.app), Some(first));

    // a typed command: `:vterminal` opens a terminal beside this one
    h.keys("<C-space>:vterminal<ret>").await?;
    assert_eq!(windows(&h.app), before + 1);
    let second = focused_terminal(&h.app).expect("the new terminal");
    assert_ne!(second, first);
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.until("its prompt", has_prompt).await;

    // `:sh` runs a command in the scratch terminal, which it shows
    h.keys("<C-space>:sh echo colon-$((1+1))<ret>").await?;
    assert_eq!(h.app.editor.terminals.scratch, focused_terminal(&h.app));
    assert_ne!(focused_terminal(&h.app), Some(second));
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.until("the output", |app| count_lines(app, "colon-2") == 1)
        .await;
    h.finish().await
}

/// A remap of a normal key works in a terminal's normal mode.
#[tokio::test(flavor = "multi_thread")]
async fn a_remapped_normal_key_works_in_a_terminals_normal_mode() -> anyhow::Result<()> {
    let toml = "[keys.normal]\nX = \"goto_file_start\"\n";
    let loaded = vortex_term::config::Config::load(
        Ok(&toml.to_string()),
        Err(vortex_term::config::ConfigLoadError::default()),
    )
    .unwrap();
    let mut config = config_with_shell(&["sh"]);
    config.keys = loaded.keys;
    let mut h = Harness::new(AppBuilder::new().with_config(config))?;
    open_panel(&mut h).await?;
    fill_scrollback(&mut h).await?;
    h.keys("<C-space>").await?;
    assert!(cursor_line(&h.app) > 100, "the cursor is at the prompt");
    h.keys("X").await?;
    assert_eq!(cursor_line(&h.app), 0);
    assert!(viewing(&h.app));
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    h.finish().await
}

// 6. OSC 133: prompts, output, editing the command line

const NO_MARKERS_PROMPTS: &str = "no prompts: the shell sends no OSC 133 markers";
const NO_MARKERS_EDIT: &str = "no prompt: the shell sends no OSC 133 markers";

/// Three commands in a bash with Vortex's integration, then the terminal's normal mode.
async fn bash_with_three_commands(h: &mut Harness) -> anyhow::Result<()> {
    open_bash(h).await?;
    run_and_wait(h, "echo out-one", "out-one").await?;
    run_and_wait(h, "echo out-two", "out-two").await?;
    run_and_wait(h, "echo out-three", "out-three").await?;
    h.keys("<C-space>").await?;
    assert!(viewing(&h.app));
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn bracket_dollar_walks_the_prompts() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = Harness::with_shell(&["bash"])?;
    bash_with_three_commands(&mut h).await?;
    // from the last prompt, `[$` goes to the prompts before it
    for expected in ["echo out-three", "echo out-two", "echo out-one"] {
        h.keys("[$").await?;
        let line = cursor_line_text(&h.app);
        assert!(line.contains(expected), "{expected}: {line}");
    }
    // at the first prompt, `[$` stays
    h.keys("[$").await?;
    assert!(cursor_line_text(&h.app).contains("echo out-one"));
    for expected in ["echo out-two", "echo out-three"] {
        h.keys("]$").await?;
        let line = cursor_line_text(&h.app);
        assert!(line.contains(expected), "{expected}: {line}");
    }
    // the last prompt has no command yet
    h.keys("]$").await?;
    let last = cursor_line_text(&h.app);
    assert!(!last.contains("echo"), "{last}");
    assert!(
        last.trim_end().ends_with(['$', '#']),
        "the last prompt line: {last:?}"
    );
    // and the cursor is on its line, so `]$` stays there
    h.keys("]$").await?;
    assert_eq!(cursor_line_text(&h.app), last);
    assert!(viewing(&h.app));
    h.finish().await
}

/// A count goes that many prompts, as a key and as the typed commands' argument.
#[tokio::test(flavor = "multi_thread")]
async fn a_count_goes_that_many_prompts() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = Harness::with_shell(&["bash"])?;
    bash_with_three_commands(&mut h).await?;
    h.keys("[$").await?;
    assert!(cursor_line_text(&h.app).contains("echo out-three"));
    h.keys("2[$").await?;
    let line = cursor_line_text(&h.app);
    assert!(line.contains("echo out-one"), "2[$ from out-three: {line}");
    h.keys("2]$").await?;
    let line = cursor_line_text(&h.app);
    assert!(line.contains("echo out-three"), "2]$ from out-one: {line}");

    // the typed commands
    h.keys(":terminal-prev-prompt 2<ret>").await?;
    let line = cursor_line_text(&h.app);
    assert!(line.contains("echo out-one"), "prev 2: {line}");
    h.keys(":terminal-next-prompt<ret>").await?;
    let line = cursor_line_text(&h.app);
    assert!(line.contains("echo out-two"), "next: {line}");
    h.keys(":terminal-next-prompt 1<ret>").await?;
    let line = cursor_line_text(&h.app);
    assert!(line.contains("echo out-three"), "next 1: {line}");
    h.keys(":terminal-prev-prompt<ret>").await?;
    let line = cursor_line_text(&h.app);
    assert!(line.contains("echo out-two"), "prev: {line}");
    assert!(viewing(&h.app));
    h.finish().await
}

/// In select mode the prompt jumps extend the selection.
#[tokio::test(flavor = "multi_thread")]
async fn prompt_jumps_extend_the_selection_in_select_mode() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = Harness::with_shell(&["bash"])?;
    bash_with_three_commands(&mut h).await?;
    h.keys("[$[$").await?;
    assert!(cursor_line_text(&h.app).contains("echo out-two"));
    h.keys("v]$").await?;
    assert_eq!(h.app.editor.mode(), Mode::Select);
    let (_, selected) = view_selection(&h.app);
    // from the prompt of out-two to the start of the next prompt
    assert!(selected.contains("echo out-two\nout-two\n"), "{selected:?}");
    assert!(!selected.contains("echo out-three"), "{selected:?}");
    assert!(cursor_line_text(&h.app).contains("echo out-three"));
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn mo_and_terminal_select_output_select_the_output_of_a_command() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = Harness::with_shell(&["bash"])?;
    open_bash(&mut h).await?;
    run_and_wait(&mut h, "echo out-one", "out-one").await?;
    run_and_wait(&mut h, "printf 'x\\ny\\n'", "y").await?;
    h.keys("<C-space>").await?;
    // on the last prompt: the previous command's output
    h.keys("mo").await?;
    assert_eq!(view_selection(&h.app).1, "x\ny\n");
    // from inside an output, `[$` is its own prompt, then the one before
    h.keys("[$[$mo").await?;
    assert_eq!(view_selection(&h.app).1, "out-one\n");
    // the command under the cursor, from its prompt, by name
    h.keys("]$]$:terminal-select-output<ret>").await?;
    assert_eq!(view_selection(&h.app).1, "x\ny\n");
    h.keys("y").await?;
    assert_eq!(yanked(&h.app).as_deref(), Some("x\ny\n"));
    assert!(viewing(&h.app));
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_the_command_line_edit_leaves_the_line() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = Harness::with_shell(&["bash"])?;
    open_bash(&mut h).await?;
    h.keys("echo keep<C-space>").await?;
    let windows_before = windows(&h.app);
    h.keys(":terminal-edit-command<ret>").await?;
    h.until("the edit buffer", in_editor).await;
    assert_eq!(doc!(h.app.editor).text().to_string(), "echo keep");
    assert_eq!(windows(&h.app), windows_before + 1);
    h.keys("A-changed<esc>:q!<ret>").await?;
    h.until("back in the terminal", |app| {
        focused_terminal(app).is_some()
    })
    .await;
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(!viewing(&h.app));
    assert_eq!(windows(&h.app), windows_before, "the buffer is closed");
    h.pump_for(Duration::from_millis(400)).await;
    assert!(screen_contains(&h.app, "echo keep"), "{}", screen(&h.app));
    assert!(!screen_contains(&h.app, "changed"), "{}", screen(&h.app));
    // the line is intact: it runs as typed
    h.keys("<ret>").await?;
    h.until("run", |app| screen(app).lines().any(|l| l == "keep"))
        .await;
    h.finish().await
}

/// `:wq` in the edit buffer sends the edited line back to the prompt.
#[tokio::test(flavor = "multi_thread")]
async fn editing_the_command_line_sends_it_back() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = Harness::with_shell(&["bash"])?;
    open_bash(&mut h).await?;
    h.keys("echo half<C-space>:terminal-edit-command<ret>")
        .await?;
    h.until("the edit buffer", in_editor).await;
    assert_eq!(doc!(h.app.editor).text().to_string(), "echo half");
    h.keys("A-done<esc>:wq<ret>").await?;
    h.until("back in the terminal with the line", |app| {
        focused_terminal(app).is_some() && screen_contains(app, "echo half-done")
    })
    .await;
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.keys("<ret>").await?;
    h.until("run", |app| screen(app).lines().any(|l| l == "half-done"))
        .await;
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn editing_the_command_line_refuses_while_a_program_runs() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = Harness::with_shell(&["bash"])?;
    open_bash(&mut h).await?;
    h.keys("sleep 5<ret>").await?;
    h.until("the program to run", |app| {
        scratch(app).is_some_and(|t| !t.shell.at_prompt())
    })
    .await;
    h.keys("<C-space>").await?;
    assert!(viewing(&h.app));
    let windows_before = windows(&h.app);
    h.keys(":terminal-edit-command<ret>").await?;
    h.pump_for(Duration::from_millis(200)).await;
    assert_eq!(
        error_text(&h.app).as_deref(),
        Some("a program runs: there is no command line to edit")
    );
    assert_eq!(windows(&h.app), windows_before, "no buffer opened");
    assert!(focused_terminal(&h.app).is_some());
    assert!(h.app.editor.documents().all(|d| d.path().is_none()));
    // let go of the program
    h.keys("i<C-c>").await?;
    h.finish().await
}

/// In a text buffer the terminal commands say so.
#[tokio::test(flavor = "multi_thread")]
async fn the_terminal_commands_refuse_in_a_text_buffer() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    for keys in [
        "]$",
        "[$",
        "mo",
        ":terminal-next-prompt<ret>",
        ":terminal-prev-prompt 2<ret>",
        ":terminal-select-output<ret>",
        ":terminal-edit-command<ret>",
    ] {
        h.app.editor.clear_status();
        h.keys(keys).await?;
        assert_eq!(
            error_text(&h.app).as_deref(),
            Some("not a terminal"),
            "{keys}"
        );
    }
    assert!(scratch(&h.app).is_none());
    h.finish().await
}

// 7. A shell without markers

#[tokio::test(flavor = "multi_thread")]
async fn without_markers_modes_and_windows_work_and_the_prompt_commands_say_so(
) -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    assert!(!scratch(&h.app).unwrap().shell.has_markers());
    run_and_wait(&mut h, "echo plain-out", "plain-out").await?;

    // modes: the mod, the lines, `Esc` back to the prompt
    h.keys("<C-space>").await?;
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(viewing(&h.app));
    assert!(view_selection(&h.app).0.contains("plain-out"));
    h.keys("<esc>").await?;
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(!viewing(&h.app));

    // windows
    h.keys("<C-space><C-w>k").await?;
    assert!(in_editor(&h.app));
    h.keys("<C-w>j").await?;
    assert!(focused_terminal(&h.app).is_some());
    assert_eq!(h.app.editor.mode(), Mode::Insert);

    // the prompt commands need markers
    h.keys("<C-space>").await?;
    for keys in [
        "]$",
        "[$",
        "mo",
        ":terminal-next-prompt<ret>",
        ":terminal-prev-prompt<ret>",
        ":terminal-select-output<ret>",
    ] {
        h.app.editor.clear_status();
        h.keys(keys).await?;
        assert_eq!(
            error_text(&h.app).as_deref(),
            Some(NO_MARKERS_PROMPTS),
            "{keys}"
        );
    }
    assert!(viewing(&h.app), "still in normal mode");

    // and so does editing the command line
    h.app.editor.clear_status();
    h.keys(":terminal-edit-command<ret>").await?;
    assert_eq!(error_text(&h.app).as_deref(), Some(NO_MARKERS_EDIT));
    assert!(focused_terminal(&h.app).is_some());
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn bash_without_integration_has_no_markers() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut config = config_with_shell(&["bash", "--norc", "--noprofile"]);
    config.editor.terminal.shell_integration = false;
    let mut h = Harness::new(AppBuilder::new().with_config(config))?;
    h.keys("<C-space>").await?;
    h.until("a prompt", |app| {
        screen(app)
            .lines()
            .any(|l| l.trim_end().ends_with(['$', '#']))
    })
    .await;
    run_and_wait(&mut h, "echo bash-out", "bash-out").await?;
    h.keys("<C-space>").await?;
    assert!(viewing(&h.app));
    h.keys("[$").await?;
    assert_eq!(error_text(&h.app).as_deref(), Some(NO_MARKERS_PROMPTS));
    h.app.editor.clear_status();
    h.keys(":terminal-edit-command<ret>").await?;
    assert_eq!(error_text(&h.app).as_deref(), Some(NO_MARKERS_EDIT));
    h.finish().await
}

// 8. `vx` in a terminal

/// The real `vx` client, as a shell function (the shim's script runs the test binary).
async fn define_vx(h: &mut Harness) -> anyhow::Result<()> {
    let exe = env!("CARGO_BIN_EXE_vx");
    h.keys(&format!("vx() {{ '{exe}' \"$@\"; }}<ret>")).await?;
    h.pump_for(Duration::from_millis(300)).await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn vx_file_in_a_terminal_opens_it_in_the_editor_window() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("opened.txt");
    std::fs::write(&file, "one\ntwo\n")?;
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    define_vx(&mut h).await?;
    h.keys(&format!("vx {}<ret>", file.display())).await?;
    h.until("the file in the editor", |app| {
        in_editor(app) && doc!(app.editor).path().is_some()
    })
    .await;
    assert_eq!(
        doc!(h.app.editor).path().map(|p| p.canonicalize().unwrap()),
        Some(file.canonicalize()?)
    );
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(scratch_view(&h.app).is_some(), "the terminal stays shown");
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn vx_wait_blocks_the_shell_until_the_buffer_is_written_and_closed() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("wait.txt");
    std::fs::write(&file, "msg\n")?;
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    define_vx(&mut h).await?;
    h.keys(&format!(
        "vx --wait {}; echo waited-$((1+1))<ret>",
        file.display()
    ))
    .await?;
    h.until("the file in the editor", |app| {
        in_editor(app) && app.editor.terminals.waiters.len() == 1
    })
    .await;
    // the shell hasn't got its prompt back
    h.pump_for(Duration::from_millis(500)).await;
    assert!(
        !screen(&h.app).lines().any(|l| l == "waited-2"),
        "{}",
        screen(&h.app)
    );
    assert!(in_editor(&h.app));

    h.keys("A!<esc>:wq<ret>").await?;
    h.until("the marker after the wait", |app| {
        screen(app).lines().any(|l| l == "waited-2")
    })
    .await;
    assert!(focused_terminal(&h.app).is_some(), "back in the terminal");
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert_eq!(std::fs::read_to_string(&file)?, "msg!\n");
    h.until("the prompt", has_prompt).await;
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn vx_wait_returns_to_the_terminal_it_came_from() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("from.txt");
    std::fs::write(&file, "msg\n")?;
    let mut h = Harness::sh()?;
    // the scratch terminal exists, and the one that asks is another
    open_panel(&mut h).await?;
    h.keys("<C-space><C-w>k:terminal<ret>").await?;
    let asker = focused_terminal(&h.app).expect("a new terminal");
    assert_ne!(Some(asker), h.app.editor.terminals.scratch);
    h.until("its prompt", has_prompt).await;
    define_vx(&mut h).await?;
    h.keys(&format!("vx --wait {}<ret>", file.display()))
        .await?;
    h.until("the file in the editor", |app| {
        in_editor(app) && app.editor.terminals.waiters.len() == 1
    })
    .await;
    h.keys(":q<ret>").await?;
    h.until("back in the terminal", |app| {
        focused_terminal(app).is_some()
    })
    .await;
    assert_eq!(focused_terminal(&h.app), Some(asker));
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.finish().await
}

// 9. Watch mode over a terminal split

fn make_watch_repo(parent: &Path) -> PathBuf {
    let work = parent.join("work");
    std::fs::create_dir_all(&work).unwrap();
    super::git_log::git(&work, "", &["init", "-q"]);
    for name in ["a.txt", "b.txt"] {
        std::fs::write(work.join(name), "1\n2\n3\n").unwrap();
    }
    super::git_log::git(&work, "", &["add", "-A"]);
    super::git_log::git(&work, "", &["commit", "-q", "-m", "Start"]);
    work
}

/// The window that isn't a terminal: its file name and the line of its cursor.
fn editor_window(app: &Application) -> Option<(String, usize)> {
    app.editor.tree.views().find_map(|(view, _)| {
        let doc = app.editor.document(view.doc)?;
        if doc.lines_of().is_some() {
            return None;
        }
        let text = doc.text().slice(..);
        Some((
            doc.path()?.file_name()?.to_string_lossy().into_owned(),
            doc.selection(view.id).primary().cursor_line(text),
        ))
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_mode_follows_an_agent_in_a_terminal_split() -> anyhow::Result<()> {
    let Some(repo) = super::git_log::Repo::enter_with(
        module_path!(),
        "watch_mode_follows_an_agent_in_a_terminal_split",
        make_watch_repo,
    ) else {
        return Ok(());
    };
    let mut h = Harness::sh()?;
    h.keys(":open a.txt<ret>").await?;
    // watch mode from the editor window; then the terminal for the agent opens beside it
    h.keys(":watch<ret>").await?;
    assert!(h.app.editor.watch.is_active(), "{}", status_text(&h.app));
    h.pump_for(Duration::from_millis(400)).await;
    h.keys("<C-w>Tv").await?;
    let terminal_doc = focused_terminal(&h.app).expect("the terminal is focused");
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    h.until("the prompt", has_prompt).await;
    assert!(h.app.editor.watch.is_active());
    assert_eq!(
        h.app
            .editor
            .terminals
            .get(terminal_doc)
            .unwrap()
            .shell
            .cwd()
            .map(|p| p.canonicalize().unwrap()),
        Some(repo.canonicalize()?)
    );

    // the "agent": appends to two files every 200 ms
    h.keys(concat!(
        "for i in 1 2 3 4 5; do echo \"x$i\" <gt><gt> a.txt; sleep 0.2; ",
        "echo \"y$i\" <gt><gt> b.txt; sleep 0.2; done<ret>"
    ))
    .await?;
    let start = Instant::now();
    let mut typed = false;
    while start.elapsed() < Duration::from_millis(2600) {
        h.step(Duration::from_millis(50)).await;
        assert_eq!(focused_terminal(&h.app), Some(terminal_doc), "focus kept");
        assert_eq!(h.app.editor.mode(), Mode::Insert, "mode kept");
        if !typed && start.elapsed() > Duration::from_millis(900) {
            typed = true;
            h.keys("echo still-typing<ret>").await?;
        }
    }
    h.until(
        "the agent to finish and the editor window to follow",
        // the newest file's first new hunk: its lines 4 to 8
        |app| editor_window(app) == Some(("b.txt".to_string(), 3)),
    )
    .await;
    assert_eq!(focused_terminal(&h.app), Some(terminal_doc));
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(h.app.editor.watch.is_active());
    // the terminal's window still shows the terminal
    let view = h.app.editor.view_of(terminal_doc).expect("still shown");
    assert!(h.app.editor.tree.is_visible(view));
    // keys typed meanwhile reached the shell
    h.until("the typed command to run", |app| {
        // (typed while the loop still ran, its output is behind the prompt: "$ still-typing")
        let output = |line: &str| line.ends_with("still-typing") && !line.contains("echo");
        screen(app).lines().any(|line| output(line.trim_end()))
    })
    .await;

    // window motions go to the editor window and back while following
    h.keys("<C-space><C-w>h").await?;
    assert_eq!(focused_terminal(&h.app), None, "in the editor window");
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(h.app.editor.watch.is_active());
    assert!(h.app.editor.watch.session.as_ref().unwrap().following);
    h.keys("<C-w>l").await?;
    assert_eq!(
        focused_terminal(&h.app),
        Some(terminal_doc),
        "back in the terminal"
    );
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(h.app.editor.watch.is_active());
    h.finish().await
}

/// In a terminal's normal mode `Esc` goes back to insert, also in watch mode: it doesn't leave
/// watch mode, and watch's keys are never typed into the terminal's insert mode.
#[tokio::test(flavor = "multi_thread")]
async fn esc_in_a_terminals_normal_mode_goes_back_to_insert_while_watching() -> anyhow::Result<()> {
    let Some(_) = super::git_log::Repo::enter_with(
        module_path!(),
        "esc_in_a_terminals_normal_mode_goes_back_to_insert_while_watching",
        make_watch_repo,
    ) else {
        return Ok(());
    };
    let mut h = Harness::sh()?;
    h.keys(":vterminal<ret>").await?;
    let terminal_doc = focused_terminal(&h.app).expect("a terminal");
    h.until("the prompt", has_prompt).await;
    h.keys("<C-space>:watch<ret>").await?;
    assert!(h.app.editor.watch.is_active(), "{}", status_text(&h.app));
    h.pump_for(Duration::from_millis(300)).await;
    assert_eq!(focused_terminal(&h.app), Some(terminal_doc));
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(viewing(&h.app));

    h.keys("<esc>").await?;
    assert_eq!(h.app.editor.mode(), Mode::Insert, "Esc typed again");
    assert!(!viewing(&h.app));
    assert!(h.app.editor.watch.is_active(), "still watching");
    // watch's keys (`n`, `a`, `x`, `y`...) are the program's in insert mode
    h.keys("echo typed-while-$((3+4))<ret>").await?;
    h.until("the output", |app| count_lines(app, "typed-while-7") == 1)
        .await;
    assert!(h.app.editor.watch.is_active());

    // `Esc` from the normal mode again, after roaming
    h.keys("<C-space>gg<esc>").await?;
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(!viewing(&h.app));
    assert!(h.app.editor.watch.is_active());
    h.keys("echo again-$((4+4))<ret>").await?;
    h.until("the output", |app| count_lines(app, "again-8") == 1)
        .await;
    h.finish().await
}

// 10. `height` is the old name of `size`

#[tokio::test(flavor = "multi_thread")]
async fn height_is_an_alias_of_size() -> anyhow::Result<()> {
    let parsed: EditorConfig = toml::from_str("[terminal]\nheight = 25\n")?;
    assert_eq!(parsed.terminal.size, 25);
    let both: EditorConfig = toml::from_str("[terminal]\nheight = 25\nsize = 60\n")?;
    assert_eq!(both.terminal.size, 60, "size wins");
    let position: EditorConfig = toml::from_str("[terminal]\nposition = \"right\"\n")?;
    assert_eq!(position.terminal.position, TerminalPosition::Right);
    assert_eq!(position.terminal.size, 33, "the default");

    let mut config = test_config();
    config.editor = EditorConfig {
        terminal: TerminalConfig {
            shell: vec!["sh".to_string()],
            ..parsed.terminal
        },
        ..test_editor_config()
    };
    let mut h = Harness::new(AppBuilder::new().with_config(config))?;
    let tree = h.app.editor.tree.area();
    open_panel(&mut h).await?;
    let area = area_of(&h.app, scratch_view(&h.app).unwrap());
    assert!(
        near(area.height, tree.height as f64 * 0.25, 3.0),
        "25%: {area:?} in {tree:?}"
    );
    h.finish().await
}

// 11. The buffer list

#[tokio::test(flavor = "multi_thread")]
async fn terminals_are_listed_by_name_and_switching_shows_the_hidden_one() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let doc = h.app.editor.terminals.scratch.unwrap();
    let names = |app: &Application| {
        app.editor
            .screens
            .iter()
            .map(|screen| screen.name.clone())
            .collect::<Vec<_>>()
    };
    let listed = names(&h.app);
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert!(listed[0].starts_with("sh "), "{listed:?}");

    // hidden, it is still listed
    h.keys("<C-space><C-space>").await?;
    assert!(scratch_view(&h.app).is_none());
    assert_eq!(names(&h.app), listed);

    // switching to it (the buffer picker) shows its window
    h.app.editor.show_screen(doc);
    h.step(Duration::from_millis(200)).await;
    assert!(scratch_view(&h.app).is_some(), "shown by the switch");
    assert_eq!(focused_terminal(&h.app), Some(doc));
    h.finish().await
}

// ---------------------------------------------------------------------------------------------
// rerun the last command (`C-S-t`)
// ---------------------------------------------------------------------------------------------

/// A bash with Vortex's integration, configured with a `rerun-size`.
fn rerun_harness(rerun_size: Option<u16>) -> anyhow::Result<Harness> {
    let mut config = config_with_shell(&["bash"]);
    if let Some(size) = rerun_size {
        config.editor.terminal.rerun_size = size;
    }
    Harness::new(AppBuilder::new().with_config(config))
}

/// Runs `command` (macro notation: `<gt>` for `>`) in the scratch terminal (shown, insert mode)
/// and waits for it to end: the shell is at its prompt again and knows it as its last command.
async fn run_last(h: &mut Harness, command: &str) -> anyhow::Result<()> {
    h.keys(command).await?;
    h.keys("<ret>").await?;
    let command = command.replace("<gt>", ">");
    h.until("the command to end", move |app| {
        scratch(app).is_some_and(|t| {
            t.shell.at_prompt() && t.shell.last_command().as_deref() == Some(command.as_str())
        })
    })
    .await;
    h.pump_for(Duration::from_millis(200)).await;
    Ok(())
}

/// A bash that has run `command`, then the scratch terminal hidden: the focus is on the
/// document window, in normal mode.
async fn bash_ran_and_hidden(h: &mut Harness, command: &str) -> anyhow::Result<()> {
    open_bash(h).await?;
    run_last(h, command).await?;
    h.keys("<C-space><C-space>").await?;
    assert!(scratch_view(&h.app).is_none());
    assert!(in_editor(&h.app));
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    Ok(())
}

fn shell_rows(app: &Application) -> u16 {
    scratch(app).expect("a scratch terminal").shell.size().rows
}

/// The lines of the file, none while it doesn't exist.
fn lines_of(file: &Path) -> Vec<String> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

/// `C-S-t` is `<C-T>` in the macro notation.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_key_parses_as_c_capital_t() -> anyhow::Result<()> {
    let keys = parse_macro("<C-T>")?;
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].to_string(), "C-T");
    Ok(())
}

/// Rerunning runs exactly the last command again, from a hidden terminal.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_runs_the_last_command_again() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("count");
    let mut h = rerun_harness(None)?;
    open_bash(&mut h).await?;
    run_last(&mut h, "echo older-command").await?;
    let command = format!("echo rerun-$((40+2)) <gt><gt> {}", file.display());
    run_last(&mut h, &command).await?;
    assert_eq!(lines_of(&file), ["rerun-42"]);
    h.keys("<C-space><C-space>").await?;
    assert!(scratch_view(&h.app).is_none());

    h.keys("<C-T>").await?;
    h.until("the second line", |_| lines_of(&file).len() >= 2)
        .await;
    h.pump_for(Duration::from_millis(500)).await;
    assert_eq!(lines_of(&file), ["rerun-42", "rerun-42"], "only the last");
    assert!(scratch_view(&h.app).is_some(), "the strip shows");
    h.finish().await
}

/// The strip is `rerun-size` lines tall (default 4), and the document keeps the focus and mode.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_strip_has_the_rerun_size_and_keeps_the_focus() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = rerun_harness(None)?;
    bash_ran_and_hidden(&mut h, "echo strip-out").await?;
    let editor_view = h.app.editor.tree.focus;
    let tree = h.app.editor.tree.area();

    h.keys("<C-T>").await?;
    let view = scratch_view(&h.app).expect("the strip shows");
    assert!(h.app.editor.terminals.strip.is_some());
    h.until("the shell's size", |app| (4..=5).contains(&shell_rows(app)))
        .await;
    let area = area_of(&h.app, view);
    assert_eq!(area.width, tree.width, "full width: {area:?} in {tree:?}");
    assert_eq!(
        area.y + area.height,
        tree.y + tree.height,
        "at the bottom: {area:?} in {tree:?}"
    );
    assert_eq!(h.app.editor.tree.focus, editor_view, "the focus stays");
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    h.finish().await
}

/// A custom `rerun-size`.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_strip_follows_a_custom_rerun_size() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = rerun_harness(Some(6))?;
    bash_ran_and_hidden(&mut h, "echo strip-out").await?;
    h.keys("<C-T>").await?;
    assert!(h.app.editor.terminals.strip.is_some());
    h.until("the shell's size", |app| (6..=7).contains(&shell_rows(app)))
        .await;
    h.finish().await
}

/// From insert mode in a document, the rerun keeps insert mode and the focus.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_from_insert_mode_in_a_document_keeps_it() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = rerun_harness(None)?;
    bash_ran_and_hidden(&mut h, "echo strip-out").await?;
    let editor_view = h.app.editor.tree.focus;
    h.keys("i").await?;
    assert_eq!(h.app.editor.mode(), Mode::Insert);

    h.keys("<C-T>").await?;
    assert!(scratch_view(&h.app).is_some(), "the strip shows");
    assert!(h.app.editor.terminals.strip.is_some());
    assert_eq!(h.app.editor.tree.focus, editor_view);
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    assert!(in_editor(&h.app));
    h.finish().await
}

/// A terminal that is shown reruns where it is: same size, same focus, no strip.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_in_a_shown_terminal_keeps_its_size_and_the_focus() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("count");
    let mut h = rerun_harness(None)?;
    open_bash(&mut h).await?;
    let command = format!("echo shown <gt><gt> {}", file.display());
    run_last(&mut h, &command).await?;
    let view = scratch_view(&h.app).unwrap();
    let area = area_of(&h.app, view);
    let rows = shell_rows(&h.app);
    // to the document window, the terminal stays shown
    h.keys("<C-space><C-w>k").await?;
    let editor_view = h.app.editor.tree.focus;
    assert_ne!(editor_view, view);

    h.keys("<C-T>").await?;
    h.until("the second line", |_| lines_of(&file).len() >= 2)
        .await;
    h.pump_for(Duration::from_millis(300)).await;
    assert_eq!(scratch_view(&h.app), Some(view));
    assert_eq!(area_of(&h.app, view), area, "the window keeps its size");
    assert_eq!(shell_rows(&h.app), rows);
    assert_eq!(h.app.editor.tree.focus, editor_view, "the focus stays");
    assert_eq!(h.app.editor.mode(), Mode::Normal);
    assert!(h.app.editor.terminals.strip.is_none());
    h.finish().await
}

/// A command that succeeds ends in the statusline, with its time.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_success_shows_the_command_and_its_time() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = rerun_harness(None)?;
    bash_ran_and_hidden(&mut h, "echo fine").await?;
    h.app.editor.clear_status();
    h.keys("<C-T>").await?;
    h.until("the result", |app| status_text(app).contains('✓'))
        .await;
    let status = status_text(&h.app);
    let secs = status.strip_prefix("echo fine ✓ ").expect(&status);
    let secs = secs.strip_suffix('s').expect(&status);
    assert!(secs.parse::<f64>().is_ok(), "{status}");
    assert_ne!(
        h.app.editor.get_status().map(|(_, severity)| *severity),
        Some(Severity::Error)
    );
    h.finish().await
}

/// A command that fails ends as an error with its exit code.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_failure_shows_the_exit_code_as_an_error() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = rerun_harness(None)?;
    bash_ran_and_hidden(&mut h, "(exit 3)").await?;
    h.app.editor.clear_status();
    h.keys("<C-T>").await?;
    h.until("the result", |app| error_text(app).is_some()).await;
    assert_eq!(error_text(&h.app).as_deref(), Some("(exit 3) ✗ exit 3"));
    h.finish().await
}

/// The strip stays up after the command succeeded.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_strip_stays_after_a_success() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = rerun_harness(None)?;
    bash_ran_and_hidden(&mut h, "true").await?;
    h.keys("<C-T>").await?;
    h.until("the result", |app| status_text(app).contains('✓'))
        .await;
    h.pump_for(Duration::from_millis(300)).await;
    assert!(scratch_view(&h.app).is_some());
    assert!(h.app.editor.terminals.strip.is_some());
    h.finish().await
}

/// The strip stays up after the command failed.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_strip_stays_after_a_failure() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = rerun_harness(None)?;
    bash_ran_and_hidden(&mut h, "false").await?;
    h.keys("<C-T>").await?;
    h.until("the result", |app| error_text(app).is_some()).await;
    h.pump_for(Duration::from_millis(300)).await;
    assert!(scratch_view(&h.app).is_some());
    assert!(h.app.editor.terminals.strip.is_some());
    h.finish().await
}

/// The mod on the strip grows it to the normal size and focuses it; in normal mode it hides it.
#[tokio::test(flavor = "multi_thread")]
async fn mod_grows_the_strip_and_focuses_it() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = rerun_harness(None)?;
    bash_ran_and_hidden(&mut h, "true").await?;
    let tree = h.app.editor.tree.area();
    h.keys("<C-T>").await?;
    h.until("the result", |app| status_text(app).contains('✓'))
        .await;
    let view = scratch_view(&h.app).expect("the strip");
    let strip_height = area_of(&h.app, view).height;

    h.keys("<C-space>").await?;
    let view = scratch_view(&h.app).expect("still shown");
    assert!(h.app.editor.terminals.strip.is_none());
    assert_eq!(h.app.editor.tree.focus, view, "focused");
    assert_eq!(h.app.editor.mode(), Mode::Insert);
    let area = area_of(&h.app, view);
    assert!(area.height > strip_height, "{area:?}");
    assert!(
        near(area.height, tree.height as f64 * 0.33, 3.0),
        "about 33%: {area:?} in {tree:?}"
    );

    // in the terminal's insert mode the mod enters normal mode, the next one hides it
    h.keys("<C-space><C-space>").await?;
    assert!(scratch_view(&h.app).is_none(), "hidden by the second");
    assert!(shell_running(&h.app));
    h.finish().await
}

/// Without a scratch terminal there is nothing to rerun, and none is started.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_refuses_without_a_scratch_terminal() -> anyhow::Result<()> {
    let mut h = rerun_harness(None)?;
    h.keys("<C-T>").await?;
    assert_eq!(
        error_text(&h.app).as_deref(),
        Some("no scratch terminal is running")
    );
    h.pump_for(Duration::from_millis(300)).await;
    assert!(scratch(&h.app).is_none());
    assert!(h.app.editor.terminals.scratch.is_none());
    assert!(h.app.editor.terminals.strip.is_none());
    assert_eq!(windows(&h.app), 1);
    h.finish().await
}

const NO_MARKERS_RERUN: &str = "the shell sends no OSC 133 markers: its last command is unknown";

/// A shell without markers (`sh`) refuses.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_refuses_a_shell_without_markers() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    run_last_plain(&mut h).await?;
    h.keys("<C-space><C-space>").await?;
    assert!(scratch_view(&h.app).is_none());
    h.keys("<C-T>").await?;
    assert_eq!(error_text(&h.app).as_deref(), Some(NO_MARKERS_RERUN));
    assert!(scratch_view(&h.app).is_none(), "no strip");
    assert!(h.app.editor.terminals.strip.is_none());
    h.finish().await
}

/// `echo plain-out` in a shell without markers.
async fn run_last_plain(h: &mut Harness) -> anyhow::Result<()> {
    run_and_wait(h, "echo plain-out", "plain-out").await
}

/// Bash with `shell-integration = false` refuses too.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_refuses_bash_without_integration() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut config = config_with_shell(&["bash", "--norc", "--noprofile"]);
    config.editor.terminal.shell_integration = false;
    let mut h = Harness::new(AppBuilder::new().with_config(config))?;
    h.keys("<C-space>").await?;
    h.until("a prompt", has_prompt).await;
    run_and_wait(&mut h, "echo bash-out", "bash-out").await?;
    h.keys("<C-space><C-space>").await?;
    h.keys("<C-T>").await?;
    assert_eq!(error_text(&h.app).as_deref(), Some(NO_MARKERS_RERUN));
    assert!(scratch_view(&h.app).is_none());
    h.finish().await
}

/// While a program runs in the terminal, nothing is rerun.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_refuses_while_a_program_runs() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = rerun_harness(None)?;
    open_bash(&mut h).await?;
    h.keys("sleep 5<ret>").await?;
    h.until("the program to run", |app| {
        scratch(app).is_some_and(|t| !t.shell.at_prompt())
    })
    .await;
    h.keys("<C-space><C-space>").await?;
    assert!(scratch_view(&h.app).is_none());
    h.keys("<C-T>").await?;
    assert_eq!(
        error_text(&h.app).as_deref(),
        Some("a program is still running in the scratch terminal")
    );
    assert!(scratch_view(&h.app).is_none(), "no strip");
    assert!(h.app.editor.terminals.strip.is_none());
    // let go of the program
    h.keys("<C-space><C-c>").await?;
    h.finish().await
}

/// A fresh shell has no command to rerun.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_refuses_before_any_command() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = rerun_harness(None)?;
    open_bash(&mut h).await?;
    h.until("at the prompt", |app| {
        scratch(app).is_some_and(|t| t.shell.at_prompt())
    })
    .await;
    h.keys("<C-space><C-space>").await?;
    assert!(scratch_view(&h.app).is_none());
    h.keys("<C-T>").await?;
    assert_eq!(
        error_text(&h.app).as_deref(),
        Some("no command has run in the scratch terminal yet")
    );
    assert!(scratch_view(&h.app).is_none(), "no strip");
    assert!(h.app.editor.terminals.strip.is_none());
    h.finish().await
}

/// A command typed over several lines (a continuation prompt) isn't rerun.
#[tokio::test(flavor = "multi_thread")]
async fn rerun_refuses_a_command_over_several_lines() -> anyhow::Result<()> {
    if !bash() {
        return Ok(());
    }
    let mut h = rerun_harness(None)?;
    open_bash(&mut h).await?;
    h.keys("echo 'two<ret>lines'<ret>").await?;
    h.until("the command to end", |app| {
        scratch(app).is_some_and(|t| {
            t.shell.at_prompt() && t.shell.last_command().is_some_and(|c| c.contains('\n'))
        })
    })
    .await;
    h.keys("<C-space><C-space>").await?;
    h.keys("<C-T>").await?;
    assert_eq!(
        error_text(&h.app).as_deref(),
        Some("the last command spans several lines: it isn't rerun")
    );
    assert!(scratch_view(&h.app).is_none(), "no strip");
    h.finish().await
}

/// `:q` and `:bc` in the scratch terminal's normal mode act on the terminal, not on its lines as a
/// buffer: they hide it, and its shell keeps running.
#[tokio::test(flavor = "multi_thread")]
async fn q_and_bc_in_the_scratch_terminals_normal_mode_hide_it() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    open_panel(&mut h).await?;
    let pid = scratch(&h.app).unwrap().shell.pid();
    for command in [":q", ":bc"] {
        h.keys(&format!("<C-space>{command}<ret>")).await?;
        assert!(scratch_view(&h.app).is_none(), "{command} hides it");
        assert!(in_editor(&h.app), "{command}: back in the editor");
        assert_eq!(h.app.editor.mode(), Mode::Normal);
        assert_eq!(
            scratch(&h.app).unwrap().shell.pid(),
            pid,
            "{command}: the shell runs"
        );
        // shown again live, in insert mode
        h.keys("<C-space>").await?;
        assert!(scratch_view(&h.app).is_some(), "{command}: shown again");
        assert_eq!(h.app.editor.mode(), Mode::Insert);
        assert!(!viewing(&h.app));
        h.keys("echo again-ok<ret>").await?;
        h.until("typing at the prompt", |app| {
            screen(app).lines().any(|line| line.trim() == "again-ok")
        })
        .await;
        h.keys("clear<ret>").await?;
        h.until("cleared", |app| !screen_contains(app, "again-ok"))
            .await;
    }
    h.finish().await
}
