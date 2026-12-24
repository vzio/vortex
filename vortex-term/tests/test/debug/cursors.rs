//! Thread cursors: every thread is drawn where it is, live and in rewind.

use std::path::Path;
use std::time::Duration;

use serde_json::json;
use vortex_term::debug;
use vortex_view::{
    debug::{lineline::Why, spectator::ThreadKey},
    graphics::Modifier,
};

use super::{
    engine::{env, is_ready, said, spectator, Env},
    fake_adapter::{Script, Stop},
};

fn lines(lines: &[u64]) -> Vec<Stop> {
    lines.iter().map(|line| Stop::new(*line, "step")).collect()
}

fn key(e: &Env, thread: i64) -> ThreadKey {
    let mut key = spectator(&e.h.app).spectated.expect("a followed thread");
    key.thread = serde_json::from_value(json!(thread)).unwrap();
    key
}

/// The row of the window that shows `line` (1-based), and the column its text starts at.
fn place(e: &Env, line: usize) -> (u16, u16) {
    let rows = e.h.rows();
    let number = format!(" {line} ");
    let row = rows
        .iter()
        .position(|row| row.chars().take(8).collect::<String>().contains(&number))
        .unwrap_or_else(|| panic!("line {line} isn't shown: {rows:#?}"));
    // `    step(3);`: the text of every line starts at the same column
    let whole = rows
        .iter()
        .find_map(|row| row.find("step(").map(|at| row[..at].chars().count()));
    (whole.expect("a line without cursors") as u16, row as u16)
}

/// The start of the text of `line`, `n` characters.
fn text(e: &Env, line: usize, n: usize) -> String {
    let (x, y) = place(e, line);
    e.h.rows()[y as usize]
        .chars()
        .skip(x as usize)
        .take(n)
        .collect()
}

/// Whether the cell `skip` after the start of `line`'s text looks like the cursor of a thread
/// that isn't the main one.
fn is_other(e: &Env, line: usize, skip: u16) -> bool {
    let (x, y) = place(e, line);
    let cell = e.h.app.screen().get(x + skip, y).unwrap();
    let style = e.h.app.editor.theme.get("ui.debug.thread.other");
    cell.modifier.contains(Modifier::REVERSED) && Some(cell.fg) == style.fg
}

async fn started(script: impl FnOnce(&str) -> Script) -> anyhow::Result<Env> {
    let mut e = env(script).await?;
    e.launch()?;
    e.settled(1).await;
    e.h.until("the engine ready", is_ready).await;
    e.debug_mode().await?;
    Ok(e)
}

/// The time this thread has computed.
fn thread_time() -> Duration {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `time` is a valid place to write to
    let result = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
    assert_eq!(result, 0);
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

async fn forward(e: &mut Env) -> anyhow::Result<()> {
    let stops = spectator(&e.h.app).history.stops.len();
    e.h.keys("l").await?;
    e.settled(stops + 1).await;
    e.h.pump_for(Duration::from_millis(60)).await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn threads_are_drawn_where_they_are_live_and_in_rewind() -> anyhow::Result<()> {
    let mut e = started(|p| {
        Script::new(p)
            .like_lldb()
            .lines()
            .thread_program(1, lines(&[2, 3, 4, 5, 6]))
            .thread_program(2, lines(&[8, 9, 10, 10, 10]))
            .thread_program(3, lines(&[12, 13, 10, 10, 10]))
    })
    .await?;
    // alone on its line, a thread shows the character under it
    assert_eq!(text(&e, 2, 7), "step(2)");
    assert_eq!(text(&e, 8, 7), "step(8)");
    assert!(is_other(&e, 8, 0) && is_other(&e, 12, 0));
    assert!(!is_other(&e, 2, 0), "the main thread");
    let (x, y) = place(&e, 2);
    let followed = e.h.app.screen().get(x, y).unwrap().modifier;
    assert!(followed.contains(Modifier::BOLD), "{followed:?}");
    let (x, y) = place(&e, 8);
    let other = e.h.app.screen().get(x, y).unwrap().modifier;
    assert!(!other.contains(Modifier::BOLD), "{other:?}");

    // they move
    forward(&mut e).await?;
    assert!(is_other(&e, 9, 0) && is_other(&e, 13, 0));
    assert!(!is_other(&e, 8, 0) && !is_other(&e, 12, 0));

    // two on a line stand side by side, each with its number
    forward(&mut e).await?;
    assert_eq!(text(&e, 10, 8), "23ep(10)");
    assert!(is_other(&e, 10, 0) && is_other(&e, 10, 1) && !is_other(&e, 10, 2));

    // in rewind, where they were
    e.h.keys("h").await?;
    assert!(e.h.app.editor.debug.is_rewinding());
    assert_eq!(text(&e, 10, 8), "step(10)");
    assert!(is_other(&e, 9, 0) && is_other(&e, 13, 0));
    e.h.keys("h").await?;
    assert!(is_other(&e, 8, 0) && is_other(&e, 12, 0));
    // and back
    e.h.keys("p").await?;
    assert_eq!(text(&e, 10, 8), "23ep(10)");

    // a click follows a thread
    let (x, y) = place(&e, 10);
    e.h.click(x + 1, y).await?;
    assert_eq!(spectator(&e.h.app).spectated, Some(key(&e, 3)));
    e.h.until("its frames", |app| {
        let frame = app.editor.debug.adapters.current_stack_frame();
        frame.is_some_and(|frame| frame.line == 10)
    })
    .await;
    // the one followed comes first
    e.h.pump_for(Duration::from_millis(60)).await;
    assert_eq!(text(&e, 10, 8), "32ep(10)");
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn your_own_cursor_stays_on_top_in_view_mode() -> anyhow::Result<()> {
    let mut e = started(|p| {
        Script::new(p)
            .like_lldb()
            .lines()
            .thread_program(1, lines(&[2, 3]))
            .thread_program(2, lines(&[4, 5]))
    })
    .await?;
    assert!(is_other(&e, 4, 0));
    e.h.keys("v:goto<space>4<ret>gs").await?;
    assert!(!is_other(&e, 4, 0), "your cursor is there");
    // a click on the thread's cell follows it, out of view mode
    let (x, y) = place(&e, 2);
    e.h.keys(":goto<space>5<ret>").await?;
    assert!(is_other(&e, 4, 0));
    e.h.click(x, y + 2).await?;
    assert_eq!(spectator(&e.h.app).spectated, Some(key(&e, 2)));
    assert!(e.h.app.editor.debug.following());
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_frozen_thread_is_marked_and_a_hidden_one_counted() -> anyhow::Result<()> {
    let mut e = started(|p| {
        Script::new(p)
            .like_lldb()
            .lines()
            .thread_program(1, lines(&[2, 3, 4]))
            .thread_program(2, lines(&[8, 9, 10]))
    })
    .await?;
    let two = key(&e, 2);
    e.h.app.editor.debug.spectator.toggle_frozen(two);
    e.h.keys("v").await?;
    assert_eq!(text(&e, 8, 7), "❄tep(8)");
    e.h.app.editor.debug.spectator.toggle_frozen(two);

    // a thread in code playback doesn't follow, and one that is nowhere yet
    let (four, five) = (key(&e, 4), key(&e, 5));
    let editor = &mut e.h.app.editor;
    let record = &mut editor.debug.engine.record;
    record.hit(four, Some((Path::new("/usr/lib/x.c"), 3)), Why::Line, None);
    record.thread_started(five);
    e.h.keys("v").await?;
    let rows = e.h.rows();
    assert!(
        rows.iter().any(|row| row.contains("2 hidden threads")),
        "{rows:#?}"
    );
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nothing_is_drawn_at_full_speed_and_only_known_places_after() -> anyhow::Result<()> {
    let mut e = started(|p| {
        Script::new(p)
            .like_lldb()
            .lines()
            .thread_program(
                1,
                vec![Stop::new(2, "step"), Stop::new(20, "step").delay(700)],
            )
            .thread_program(
                2,
                vec![Stop::new(8, "step"), Stop::new(9, "step").delay(700)],
            )
    })
    .await?;
    assert!(is_other(&e, 8, 0));
    e.breakpoint(20);
    e.h.until("your breakpoint", is_ready).await;
    e.h.send("L")?;
    e.h.until("full speed", |app| {
        app.editor.debug.engine.full_speed.is_some()
    })
    .await;
    // drawn now, before the editor hears that it ended
    e.h.app.render().await;
    assert!(!is_other(&e, 8, 0), "nobody knows where it is");
    e.h.until("the breakpoint", |app| {
        let frame = app.editor.debug.adapters.current_stack_frame();
        frame.is_some_and(|frame| frame.line == 20)
    })
    .await;
    e.h.pump_for(Duration::from_millis(100)).await;
    assert!(!is_other(&e, 8, 0), "an old place is never shown");
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn five_hundred_threads_cost_a_frame_little() -> anyhow::Result<()> {
    let mut e = started(|p| {
        Script::new(p)
            .like_lldb()
            .lines()
            .thread_program(1, lines(&[2, 3, 4]))
    })
    .await?;
    let keys: Vec<ThreadKey> = (2..=500).map(|thread| key(&e, thread)).collect();
    let path = e.path.clone();
    // each was hit a hundred times, and is on one of six lines
    let record = &mut e.h.app.editor.debug.engine.record;
    for _ in 0..100 {
        for (i, key) in keys.iter().enumerate() {
            let place = Some((path.as_path(), 5 + i % 6));
            record.hit(*key, place, Why::Line, None);
        }
    }
    e.h.keys("v").await?;
    // more than fit: the last one is `+`
    let (x, y) = place(&e, 6);
    let row: String = e.h.rows()[y as usize].chars().skip(x as usize).collect();
    let row = row.trim_end();
    assert!(row.starts_with("28ekqwCIOU+"), "{row}");

    // a frame, with them and without, in the time that this thread computes: what another
    // program does on the machine isn't in it
    async fn frame(e: &mut Env) -> Duration {
        let mut best = Duration::MAX;
        for _ in 0..40 {
            let start = thread_time();
            e.h.app.render().await;
            best = best.min(thread_time() - start);
        }
        best
    }
    let with = frame(&mut e).await;
    e.h.app.editor.debug.engine.record.clear();
    let without = frame(&mut e).await;
    println!("a frame with 500 threads: {with:?}, with 1: {without:?}");
    // (an unoptimized build)
    assert!(
        with < without + Duration::from_millis(8),
        "{with:?}, without them {without:?}"
    );
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_setting_turns_them_off() -> anyhow::Result<()> {
    let mut e = started(|p| {
        Script::new(p)
            .like_lldb()
            .lines()
            .thread_program(1, lines(&[2, 3]))
            .thread_program(2, lines(&[8, 9]))
    })
    .await?;
    assert!(is_other(&e, 8, 0));
    // every window of the file shows them
    let drawn = |e: &Env| {
        let screen = e.h.app.screen();
        let (_, y) = place(e, 8);
        let is_thread = |x: &u16| {
            let cell = screen.get(*x, y).unwrap();
            cell.modifier.contains(Modifier::REVERSED) && *cell.symbol == *"s"
        };
        (0..screen.area.width).filter(is_thread).count()
    };
    assert_eq!(drawn(&e), 1);
    e.h.keys(":vsplit<ret>").await?;
    assert_eq!(drawn(&e), 2, "{:#?}", e.h.rows());
    debug::mode::leave(&mut e.h.app.editor);
    e.h.keys(":set<space>debugger.thread-cursors<space>false<ret>")
        .await?;
    e.debug_mode().await?;
    assert!(!is_other(&e, 8, 0));
    assert!(!said(&e.h.app, "hidden"));
    e.h.finish().await
}
