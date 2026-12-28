//! How Codex opens the first time: when the book is up, how keys end it, what they do before
//! there is an Index, and where there is no book. On a clock the test sets
//! (`animate::set_clock`), so nothing waits for the animation.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use termina::event::{Event, KeyEvent};
use vortex_loader::workspace_trust::WorkspaceTrust;
use vortex_term::animate;
use vortex_term::application::Application;
use vortex_term::args::Args;
use vortex_term::codex::{opening, session};
use vortex_term::compositor::Component;
use vortex_term::config::Config;
use vortex_view::animations::Animation;
use vortex_view::editor::{DashboardBackground, DashboardStartup};
use vortex_view::input::parse_macro;

use super::codex::{codex, place, repo};
use super::git_log::{screen_rows, Repo, Session};
use super::helpers::{test_config, test_syntax_loader, AppBuilder};

/// The thread's clock, set by the test; back to the system's when dropped.
struct Clock(Instant);

impl Clock {
    fn new() -> Self {
        let now = Instant::now();
        animate::set_clock(Some(now));
        Self(now)
    }

    /// Sets the clock to `ms` after the start and draws a frame.
    async fn draw_at(&self, session: &mut Session, ms: u64) {
        animate::set_clock(Some(self.0 + Duration::from_millis(ms)));
        session.app.render().await;
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        animate::set_clock(None);
    }
}

fn config(setting: Animation) -> Config {
    let mut config = test_config();
    config.editor.codex.animations.opening = setting;
    config
}

/// A session of `app`, with the default theme.
fn session_of(app: Application) -> Session {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    Session {
        app,
        tx,
        input: tokio_stream::wrappers::UnboundedReceiverStream::new(rx),
        from_here: false,
    }
}

/// `vx --codex path`, nothing drawn yet.
fn started(path: &Path, setting: Animation) -> Session {
    let app = AppBuilder::new()
        .with_config(config(setting))
        .with_codex(Some(path.to_path_buf()))
        .build()
        .unwrap();
    session_of(app)
}

/// An editor on `file`.
fn editing(file: &Path) -> Session {
    let app = AppBuilder::new()
        .with_config(config(Animation::On))
        .with_file(file, None)
        .build()
        .unwrap();
    session_of(app)
}

/// Whether the book is up: its layer is there and not over.
fn up(session: &mut Session) -> bool {
    let layer = session
        .app
        .compositor_mut()
        .find_id::<opening::Opening>(opening::ID);
    layer.is_some_and(|layer| layer.keeps_main_theme())
}

fn has_index(session: &Session) -> bool {
    codex(session).is_some_and(|codex| codex.shown())
}

/// Runs until there is an Index.
async fn index(session: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        session.run_for(Duration::from_millis(30)).await;
        if has_index(session) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{:#?}",
            screen_rows(&session.app)
        );
    }
}

/// Presses `keys` one right after another, without waiting for anything in between.
async fn press(session: &mut Session, keys: &str) {
    for key in parse_macro(keys).unwrap() {
        let event = Event::Key(KeyEvent::from(key));
        session.app.handle_terminal_events(Ok(event)).await;
    }
}

async fn resize(session: &mut Session, cols: u16, rows: u16) {
    session.app.resize_screen(cols, rows);
    let event = Event::WindowResized(termina::WindowSize {
        rows,
        cols,
        pixel_width: None,
        pixel_height: None,
    });
    session.app.handle_terminal_events(Ok(event)).await;
    session.app.render().await;
}

/// Where `keys` lead in an Index that is there, opened without a book.
async fn reference(root: &Path, keys: &str) -> (String, String) {
    let mut session = started(root, Animation::Off);
    session.app.render().await;
    index(&mut session).await;
    let before = place(&session).unwrap();
    session.keys(keys).await;
    session.run_for(Duration::from_millis(60)).await;
    let after = place(&session).unwrap();
    assert_ne!(before, after, "{keys:?} moves nothing");
    after
}

fn make_repo(dir: &Path) -> PathBuf {
    let work = dir.join("work");
    for (path, text) in [
        ("src/net/http.rs", "pub fn send() {}\n\npub fn recv() {}\n"),
        ("src/net/tcp.rs", "pub fn dial() {}\n"),
        ("docs/notes.md", "# Notes\n"),
        ("main.rs", "fn main() {}\n"),
    ] {
        let path = work.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    std::fs::create_dir_all(work.join(".git")).unwrap();
    work
}

/// The dashboard of the repository the test runs in, its first frame drawn.
async fn dashboard(setting: Animation) -> Session {
    let mut config = config(setting);
    config.editor.dashboard = DashboardStartup::Always;
    config.editor.dashboard_background = DashboardBackground::On;
    let app = AppBuilder::new().with_config(config).build().unwrap();
    let mut session = session_of(app);
    session.first_frame().await;
    session
}

#[tokio::test(flavor = "multi_thread")]
async fn c_on_the_dashboard_opens_the_book_once() {
    if Repo::enter_with(
        module_path!(),
        "c_on_the_dashboard_opens_the_book_once",
        make_repo,
    )
    .is_none()
    {
        return;
    }
    let mut session = dashboard(Animation::On).await;
    let clock = Clock::new();
    session.keys("c").await;
    assert!(up(&mut session));
    index(&mut session).await;
    session.run_for(Duration::from_millis(300)).await;
    for ms in [150, 350, 650, 830, 1000, 1200, 1519] {
        clock.draw_at(&mut session, ms).await;
        assert!(up(&mut session), "{ms} ms");
    }
    clock.draw_at(&mut session, 1520).await;
    assert!(!up(&mut session));
    clock.draw_at(&mut session, 1600).await;
    let over = screen_rows(&session.app);
    session.app.compositor_mut().remove(opening::ID);
    session.app.render().await;
    assert_eq!(over, screen_rows(&session.app));

    session.keys("V").await;
    assert!(codex(&session).is_none());
    session.keys(":dashboard<ret>").await;
    session.keys("c").await;
    assert!(codex(&session).is_some());
    assert!(!up(&mut session));
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_typed_right_after_c_are_all_applied() {
    let Some(root) = Repo::enter_with(
        module_path!(),
        "keys_typed_right_after_c_are_all_applied",
        make_repo,
    ) else {
        return;
    };
    let expected = reference(&root, "j<ret>j").await;
    let mut session = dashboard(Animation::On).await;
    session.keys("cj<ret>j").await;
    assert!(!up(&mut session));
    session.wait_for_place(&expected.0, &expected.1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn with_the_setting_off_c_shows_no_book() {
    if Repo::enter_with(
        module_path!(),
        "with_the_setting_off_c_shows_no_book",
        make_repo,
    )
    .is_none()
    {
        return;
    }
    let mut session = dashboard(Animation::Off).await;
    session.keys("c").await;
    assert!(codex(&session).is_some());
    assert!(!up(&mut session));
}

#[tokio::test(flavor = "multi_thread")]
async fn over_ssh_auto_shows_no_book() {
    let Some(root) = Repo::enter_with(module_path!(), "over_ssh_auto_shows_no_book", make_repo)
    else {
        return;
    };
    // (the only test of this process)
    for name in ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"] {
        std::env::remove_var(name);
    }
    std::env::set_var("TERM", "xterm-256color");
    assert!(up(&mut started(&root, Animation::Auto)));
    std::env::set_var("SSH_TTY", "/dev/pts/1");
    assert!(!up(&mut started(&root, Animation::Auto)));
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_without_a_path_opens_on_the_book() {
    if Repo::enter_with(
        module_path!(),
        "codex_without_a_path_opens_on_the_book",
        make_repo,
    )
    .is_none()
    {
        return;
    }
    let args = Args {
        codex: Some(None),
        ..Args::default()
    };
    let app = Application::new(
        args,
        config(Animation::On),
        test_syntax_loader(None),
        WorkspaceTrust::fully_trusted(),
    )
    .unwrap();
    assert!(up(&mut session_of(app)));
}

#[tokio::test(flavor = "multi_thread")]
async fn plain_shows_no_book() {
    let (_dir, root) = repo();
    let args = Args {
        codex: Some(Some(root)),
        plain: true,
        ..Args::default()
    };
    let app = Application::new(
        args,
        config(Animation::On),
        test_syntax_loader(None),
        WorkspaceTrust::fully_trusted(),
    )
    .unwrap();
    let mut session = session_of(app);
    session.app.render().await;
    assert!(codex(&session).is_some());
    assert!(!up(&mut session));
}

#[tokio::test(flavor = "multi_thread")]
async fn from_a_buffer_there_is_no_book() {
    let (_dir, root) = repo();
    let command = format!(":codex {}<ret>", root.display());
    for keys in ["V", "<space>V", &command] {
        let mut session = editing(&root.join("src/net/http.rs"));
        session.app.render().await;
        session.keys(keys).await;
        assert!(codex(&session).is_some(), "{keys:?}");
        assert!(!up(&mut session), "{keys:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_ends_the_book_and_moves_in_codex() {
    let (_dir, root) = repo();
    let expected = reference(&root, "j").await;
    for ms in [100, 500, 900, 1200] {
        let clock = Clock::new();
        let mut session = started(&root, Animation::On);
        session.app.render().await;
        index(&mut session).await;
        clock.draw_at(&mut session, ms).await;
        assert!(up(&mut session), "{ms} ms");
        session.keys("j").await;
        let layer = session
            .app
            .compositor_mut()
            .find_id::<opening::Opening>(opening::ID)
            .is_some();
        assert!(!layer, "{ms} ms");
        assert_eq!(place(&session).as_ref(), Some(&expected), "{ms} ms");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_or_a_paste_ends_the_book_and_the_moving_mouse_does_not() {
    use termina::event::{Modifiers, MouseButton, MouseEvent, MouseEventKind};
    let (_dir, root) = repo();
    let mouse = |kind| {
        Event::Mouse(MouseEvent {
            kind,
            column: 5,
            row: 5,
            modifiers: Modifiers::NONE,
        })
    };
    for (event, ends) in [
        (mouse(MouseEventKind::Moved), false),
        (mouse(MouseEventKind::Down(MouseButton::Left)), true),
        (mouse(MouseEventKind::ScrollDown), true),
        (Event::Paste("jj".into()), true),
    ] {
        let clock = Clock::new();
        let mut session = started(&root, Animation::On);
        session.app.render().await;
        clock.draw_at(&mut session, 500).await;
        let said = format!("{event:?}");
        session.app.handle_terminal_events(Ok(event)).await;
        assert_eq!(up(&mut session), !ends, "{said}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_before_the_index_are_applied_in_order() {
    let (_dir, root) = repo();
    for keys in ["jj", "j<ret>j", "stcp.rs<ret>", "jstcp.rs<ret>"] {
        let expected = reference(&root, keys).await;
        let mut session = started(&root, Animation::On);
        let (first, rest) = keys.split_at(1);
        press(&mut session, first).await;
        assert!(!has_index(&session), "{keys:?}: the Index was there");
        press(&mut session, rest).await;
        assert!(!up(&mut session), "{keys:?}");
        session.wait_for_place(&expected.0, &expected.1).await;
        // nothing is left over to move it further
        session.run_for(Duration::from_millis(100)).await;
        assert_eq!(place(&session), Some(expected), "{keys:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn v_or_esc_before_the_index_closes_codex() {
    let (_dir, root) = repo();
    for keys in ["V", "<esc>", "jV", "j<esc>"] {
        let mut session = started(&root, Animation::On);
        press(&mut session, keys).await;
        session.run_for(Duration::from_millis(100)).await;
        assert!(codex(&session).is_none(), "{keys:?}");
        assert!(!up(&mut session), "{keys:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_window_has_no_book() {
    let (_dir, root) = repo();
    let mut session = started(&root, Animation::On);
    resize(&mut session, 40, 12).await;
    assert!(!up(&mut session));
    index(&mut session).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resize_in_the_middle_of_the_book() {
    let (_dir, root) = repo();
    let clock = Clock::new();
    let mut session = started(&root, Animation::On);
    session.app.render().await;
    index(&mut session).await;
    clock.draw_at(&mut session, 500).await;
    resize(&mut session, 100, 30).await;
    assert!(up(&mut session));
    clock.draw_at(&mut session, 1200).await;
    resize(&mut session, 56, 16).await;
    assert!(up(&mut session));
    resize(&mut session, 40, 12).await;
    assert!(!up(&mut session));
    resize(&mut session, 100, 30).await;
    assert!(!up(&mut session), "it doesn't come back");
}

/// The book of a folder, at a few moments and until it is over.
async fn whole_book(folder: &Path) {
    let clock = Clock::new();
    let mut session = started(folder, Animation::On);
    session.app.render().await;
    assert!(up(&mut session));
    index(&mut session).await;
    for ms in [350, 830, 1000, 1200] {
        clock.draw_at(&mut session, ms).await;
    }
    clock.draw_at(&mut session, 1600).await;
    assert!(!up(&mut session));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_without_git() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.rs"), "fn a() {}\n").unwrap();
    whole_book(dir.path()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_folder() {
    let dir = tempfile::tempdir().unwrap();
    whole_book(dir.path()).await;
}

#[test]
fn a_folder_that_cannot_be_read() {
    // one blocking thread, held: the folder is gone before the scan starts
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("gone");
        std::fs::create_dir(&root).unwrap();
        let (release, held) = std::sync::mpsc::channel::<()>();
        tokio::task::spawn_blocking(move || held.recv());

        let clock = Clock::new();
        let mut session = started(&root, Animation::On);
        session.app.render().await;
        std::fs::remove_dir(&root).unwrap();
        release.send(()).unwrap();

        let deadline = Instant::now() + Duration::from_secs(20);
        let failed = |session: &Session| {
            session::with(&session.app.editor, |session| session.failed.is_some()) == Some(true)
        };
        while !failed(&session) {
            session.run_for(Duration::from_millis(30)).await;
            assert!(Instant::now() < deadline, "the scan did not fail");
        }
        session.app.render().await;
        clock.draw_at(&mut session, 1600).await;
        assert!(!up(&mut session));
        let rows = screen_rows(&session.app);
        assert!(
            rows.iter().any(|row| row.contains("couldn't read")),
            "{rows:#?}"
        );
    });
}
