//! Smooth scrolling (`editor.animations.scroll`): what a page scroll does is done at the key, and
//! the drawing catches up. On a clock the test sets (`animate::set_clock`), as Codex's animations:
//! the test draws each frame at the time it sets, so no test sleeps.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use termina::event::{Event, Modifiers, MouseButton, MouseEvent, MouseEventKind};
use vortex_term::animate;
use vortex_term::application::Application;
use vortex_view::{current_ref, ViewId};

use super::git_log::{git, on_screen, screen_rows, Repo, Session};
use super::helpers::{test_config, AppBuilder};
use super::screen_windows::resize;

/// The thread's clock, set by the test; back to the system's when dropped.
struct Clock(Instant);

impl Clock {
    fn new() -> Self {
        let now = Instant::now();
        animate::set_clock(Some(now));
        Self(now)
    }

    fn advance(&mut self, millis: u64) {
        self.0 += Duration::from_millis(millis);
        animate::set_clock(Some(self.0));
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        animate::set_clock(None);
    }
}

/// `lines` numbered lines, in a file of their own.
fn file(lines: usize, line: impl Fn(usize) -> String) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("text.txt");
    let text: String = (1..=lines).map(|n| line(n) + "\n").collect();
    std::fs::write(&path, text).unwrap();
    (dir, path)
}

fn numbered(n: usize) -> String {
    format!("text {n}.")
}

fn open_with(path: &Path, scroll: bool, wrap: bool) -> Session {
    let mut config = test_config();
    config.editor.animations.scroll = scroll.into();
    config.editor.soft_wrap.enable = Some(wrap);
    let app = AppBuilder::new()
        .with_config(config)
        .with_file(path, None)
        .build()
        .unwrap();
    // the default theme (the log's test theme has too few scopes for a highlighted file)
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    Session {
        app,
        tx,
        input: tokio_stream::wrappers::UnboundedReceiverStream::new(rx),
        from_here: false,
    }
}

fn open(path: &Path) -> Session {
    open_with(path, true, false)
}

async fn frame(session: &mut Session) {
    session.app.render().await;
}

/// The first line of the focused window's view: where it is, whatever is drawn.
fn top(app: &Application) -> usize {
    let (view, doc) = current_ref!(app.editor);
    let anchor = doc.view_offset(view.id).anchor;
    doc.text().char_to_line(anchor) + 1
}

fn cursor_line(app: &Application) -> usize {
    let (view, doc) = current_ref!(app.editor);
    let text = doc.text().slice(..);
    text.char_to_line(doc.selection(view.id).primary().cursor(text)) + 1
}

/// The number of the line drawn on the first row of a window, read from its text.
fn drawn_at(app: &Application, view: ViewId) -> usize {
    let area = app.editor.tree.get(view).area;
    let row: String = screen_rows(app)[area.y as usize]
        .chars()
        .skip(area.x as usize)
        .take(area.width as usize)
        .collect();
    let number = row
        .split_once("text ")
        .and_then(|(_, rest)| rest.split_once('.'))
        .and_then(|(number, _)| number.parse().ok());
    number.unwrap_or_else(|| panic!("no line on the first row: {row:?}"))
}

fn drawn(app: &Application) -> usize {
    drawn_at(app, app.editor.tree.focus)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_scroll_glides_and_its_effect_is_at_once() {
    let (_dir, path) = file(500, numbered);
    let mut clock = Clock::new();
    let mut session = open(&path);
    session.first_frame().await;
    for (keys, back) in [
        ("<C-d>", "<C-u>"),
        ("<C-f>", "<C-b>"),
        ("<pagedown>", "<pageup>"),
    ] {
        session.keys("gg").await;
        clock.advance(1000);
        frame(&mut session).await;
        for (key, down) in [(keys, true), (back, false)] {
            let before = top(&session.app);
            session.keys(key).await;
            let rest = top(&session.app);
            let distance = rest.abs_diff(before);
            assert!(distance > 10, "{key} scrolled at once: {before} to {rest}");
            assert!((rest..rest + 200).contains(&cursor_line(&session.app)));
            assert_eq!(drawn(&session.app), before, "{key}: drawn where it was");

            // whole rows, always closer, more of them at the start than at the end
            let mut rows = vec![before];
            for _ in 0..15 {
                clock.advance(10);
                frame(&mut session).await;
                rows.push(drawn(&session.app));
                assert_eq!(top(&session.app), rest, "the position doesn't move");
            }
            assert_eq!(rows.last(), Some(&rest), "{key}: there after 150 ms");
            let steps: Vec<usize> = rows.windows(2).map(|w| w[0].abs_diff(w[1])).collect();
            assert!(rows
                .windows(2)
                .all(|w| (w[0] <= w[1]) == down || w[0] == w[1]));
            assert!(
                steps[..5].iter().sum::<usize>() > 2 * steps[10..].iter().sum::<usize>(),
                "{key}: {steps:?}"
            );
        }
    }

    // a frame that is late skips the rows it missed
    session.keys("gg").await;
    session.keys("<C-d>").await;
    clock.advance(400);
    frame(&mut session).await;
    assert_eq!(drawn(&session.app), top(&session.app));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_key_is_followed_within_a_page() {
    let (_dir, path) = file(2000, numbered);
    let mut clock = Clock::new();
    let mut session = open(&path);
    session.first_frame().await;
    let page = {
        let (view, _) = current_ref!(session.app.editor);
        view.inner_height()
    };
    let mut last = drawn(&session.app);
    for press in 0..20 {
        session.keys("<C-d>").await;
        for _ in 0..3 {
            clock.advance(11);
            frame(&mut session).await;
            let (drawn, top) = (drawn(&session.app), top(&session.app));
            assert!(
                drawn > last || drawn == top,
                "it never stops: {last} {drawn}"
            );
            assert!(top - drawn <= page, "{press}: {drawn} of {top}");
            last = drawn;
        }
    }
    clock.advance(150);
    frame(&mut session).await;
    assert_eq!(drawn(&session.app), top(&session.app), "nothing is queued");

    // the other way, on the way
    session.keys("<C-d>").await;
    clock.advance(30);
    frame(&mut session).await;
    let from = drawn(&session.app);
    session.keys("<C-u>").await;
    assert!(drawn(&session.app) >= from, "from where it is drawn");
    clock.advance(150);
    frame(&mut session).await;
    assert_eq!(drawn(&session.app), top(&session.app));
}

#[tokio::test(flavor = "multi_thread")]
async fn other_keys_work_on_the_position_and_jumps_are_at_once() {
    let (_dir, path) = file(500, numbered);
    let mut clock = Clock::new();
    let mut session = open(&path);
    session.first_frame().await;

    session.keys("<C-d>").await;
    clock.advance(30);
    frame(&mut session).await;
    let (rest, line) = (top(&session.app), cursor_line(&session.app));
    assert!(drawn(&session.app) < rest);
    session.keys("j").await;
    assert_eq!(cursor_line(&session.app), line + 1);
    assert_eq!(top(&session.app), rest);
    assert!(drawn(&session.app) < rest, "the glide goes on");

    for (keys, end) in [
        ("ge", 500),
        ("gg", 1),
        ("/text 300<ret>", 300),
        ("100gg", 100),
    ] {
        session.keys(keys).await;
        assert_eq!(cursor_line(&session.app), end, "{keys}");
        assert_eq!(drawn(&session.app), top(&session.app), "{keys} is at once");
        // also in the middle of a glide
        session.keys("<C-u>").await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_glides_when_it_is_off_or_at_the_end() {
    let (_dir, path) = file(500, numbered);
    let mut clock = Clock::new();
    let mut session = open_with(&path, false, false);
    session.first_frame().await;
    session.keys("ge<C-d><C-d>").await;
    let end = top(&session.app);
    assert_eq!(drawn(&session.app), end);
    session.keys("gg<C-d>").await;
    assert_eq!(drawn(&session.app), top(&session.app));
    assert!(top(&session.app) > 10);

    // `:set` turns it on, and off in the middle of a glide
    session.keys(":set animations.scroll true<ret>").await;
    session.keys("<C-d>").await;
    assert!(drawn(&session.app) < top(&session.app));
    clock.advance(20);
    session.keys(":set animations.scroll false<ret>").await;
    assert_eq!(drawn(&session.app), top(&session.app));

    // the end of the text is where it is without a glide, and nothing is left to go there
    session
        .keys(":set animations.scroll true<ret>ge<C-d><C-d>")
        .await;
    assert_eq!(top(&session.app), end);
    clock.advance(150);
    frame(&mut session).await;
    assert_eq!(drawn(&session.app), end);
    session.keys("<C-d>").await;
    assert_eq!((drawn(&session.app), top(&session.app)), (end, end));
}

#[tokio::test(flavor = "multi_thread")]
async fn another_window_of_the_same_file_stays() {
    let (_dir, path) = file(500, numbered);
    let mut clock = Clock::new();
    let mut session = open(&path);
    session.first_frame().await;
    session.keys("<C-w>v").await;
    let focus = session.app.editor.tree.focus;
    let other = {
        let views = session.app.editor.tree.views();
        let mut others = views.map(|(view, _)| view.id).filter(|&id| id != focus);
        others.next().unwrap()
    };
    session.keys("<C-d>").await;
    for _ in 0..3 {
        clock.advance(20);
        frame(&mut session).await;
        assert!((2..top(&session.app)).contains(&drawn(&session.app)));
        assert_eq!(drawn_at(&session.app, other), 1);
    }
    // both glide, each to its place
    session.keys("<C-w>w<C-f>").await;
    clock.advance(20);
    frame(&mut session).await;
    assert!((2..top(&session.app)).contains(&drawn(&session.app)));
    clock.advance(150);
    frame(&mut session).await;
    assert_eq!(drawn_at(&session.app, other), top(&session.app));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_goes_to_the_text_that_is_drawn() {
    let (_dir, path) = file(500, numbered);
    let mut clock = Clock::new();
    let mut session = open(&path);
    session.first_frame().await;
    session.keys("<C-f>").await;
    clock.advance(30);
    frame(&mut session).await;
    let shown = drawn(&session.app);
    assert!(shown < top(&session.app));
    let (column, row) = {
        let (view, doc) = current_ref!(session.app.editor);
        let inner = view.inner_area(doc);
        (inner.x, inner.y + 9)
    };
    let event = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: Modifiers::NONE,
    };
    session.tx.send(Ok(Event::Mouse(event))).unwrap();
    session.keys("").await;
    assert_eq!(cursor_line(&session.app), shown + 9);
    assert_eq!(top(&session.app), shown, "the window stays there");
    assert_eq!(drawn(&session.app), shown);
}

/// Rows, not lines: a window glides through a line that wraps, and the line numbers with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_wrapped_line_glides_row_by_row() {
    let words = |n: usize| {
        let words: Vec<String> = (0..120).map(|word| format!("r{n}w{word:03}")).collect();
        words.join(" ")
    };
    let (_dir, path) = file(60, words);
    let mut clock = Clock::new();
    let mut session = open_with(&path, true, true);
    session.first_frame().await;
    let still = |session: &Session| screen_rows(&session.app)[..20].to_vec();

    session.keys("<C-d>").await;
    clock.advance(200);
    frame(&mut session).await;
    // every row of the way, in order: the first rows of the window at rest after each `zj`
    let end = still(&session);
    session.keys("gg").await;
    let mut way = vec![still(&session)];
    while way.last() != Some(&end) {
        assert!(way.len() < 100, "the way is found");
        session.keys("zj").await;
        way.push(still(&session));
    }
    session.keys("gg<C-d>").await;
    let mut at = 0;
    let mut seen = 0;
    for _ in 0..15 {
        let rows = still(&session);
        let text = |row: &str| row.split_once('r').map(|(_, text)| text.to_string());
        let found = way[at..]
            .iter()
            .position(|way| way.iter().zip(&rows).all(|(a, b)| text(a) == text(b)));
        at += found.unwrap_or_else(|| panic!("not on the way after {at}: {rows:#?}"));
        seen += usize::from(found != Some(0));
        clock.advance(10);
        frame(&mut session).await;
    }
    assert!(seen > 5, "{seen} positions");
    assert_eq!(still(&session), end);
}

/// The first number on the screen of a page or a diff, whatever is before it.
fn first_number(app: &Application) -> usize {
    let rows = screen_rows(app);
    let number = |row: &String| {
        let (_, rest) = row.split_once("text ")?;
        rest.split_once('.')?.0.parse().ok()
    };
    rows.iter().find_map(number).expect("a line of the text")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_markdown_page_glides() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("page.md");
    let text: String = (1..=300).map(|n| format!("- text {n}.\n")).collect();
    std::fs::write(&path, text).unwrap();
    let mut clock = Clock::new();
    let mut session = open(&path);
    session.first_frame().await;
    session.keys(":markdown-view<ret>").await;
    assert_eq!(first_number(&session.app), 1);
    glides_down_and_up(&mut session, &mut clock).await;
}

/// `C-d` then `C-u` on what is on the screen, from its start.
async fn glides_down_and_up(session: &mut Session, clock: &mut Clock) {
    session.keys("<C-d>").await;
    assert_eq!(first_number(&session.app), 1, "drawn where it was");
    clock.advance(30);
    frame(session).await;
    let on_the_way = first_number(&session.app);
    clock.advance(150);
    frame(session).await;
    let there = first_number(&session.app);
    assert!(1 < on_the_way && on_the_way < there, "{on_the_way} {there}");
    session.keys("<C-u>").await;
    assert_eq!(first_number(&session.app), there);
    clock.advance(150);
    frame(session).await;
    assert_eq!(first_number(&session.app), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_diff_glides_in_both_layouts() {
    let make = |parent: &Path| {
        let work = parent.join("work");
        std::fs::create_dir_all(&work).unwrap();
        git(&work, "", &["init", "-q"]);
        let text = |end: &str| -> String {
            let line = |n: usize| format!("text {n}.{end}\n");
            (1..=300).map(line).collect()
        };
        std::fs::write(work.join("a.txt"), text("")).unwrap();
        git(&work, "", &["add", "-A"]);
        git(&work, "", &["commit", "-q", "-m", "Start"]);
        std::fs::write(work.join("a.txt"), text(" changed")).unwrap();
        work
    };
    let Some(work) = Repo::enter_with(module_path!(), "a_diff_glides_in_both_layouts", make) else {
        return;
    };
    for columns in [200, 80] {
        let mut clock = Clock::new();
        let mut session = open(&work.join("a.txt"));
        resize(&mut session, columns, 40).await;
        session.keys("<space>=").await;
        session
            .wait_for_screen("the diff", |rows| on_screen(rows, "hunk "))
            .await;
        session.keys("gg").await;
        assert_eq!(first_number(&session.app), 1);
        glides_down_and_up(&mut session, &mut clock).await;
    }
}
