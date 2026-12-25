//! Stops of several threads close together: no breakpoint is lost to an answer that comes late,
//! and the view goes to the thread that stopped the program.

use serde_json::json;
use vortex_core::syntax::config::ThreadCommands;
use vortex_term::debug;
use vortex_view::debug::{
    engine::EngineKind,
    spectator::{Mode, ThreadKey},
};

use super::{
    engine::{adapter_config, engine, env, is_ready, spectator, Env},
    fake_adapter::{Script, Stop},
    panel::screen_rows,
};

fn key(e: &Env, thread: i64) -> ThreadKey {
    let mut key = spectator(&e.h.app).spectated.expect("a followed thread");
    key.thread = serde_json::from_value(json!(thread)).unwrap();
    key
}

fn spectated(app: &vortex_term::application::Application) -> String {
    spectator(app)
        .spectated
        .map(|key| key.thread.to_string())
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_breakpoint_of_another_thread_is_lost_while_playback_steps() -> anyhow::Result<()> {
    // thread 1 plays 25 lines a second, thread 2 comes to your breakpoint again and again, at
    // another moment between two lines each time
    const HITS: u64 = 12;
    let mut e = env(|p| {
        Script::new(p)
            .lines()
            .threads()
            .non_stop()
            .capability("supportsSingleThreadExecutionRequests", json!(true))
            .thread_program(
                1,
                (0..4000)
                    .map(|i| Stop::new(2 + i % 8, "step").delay(4))
                    .collect(),
            )
            .thread_program(
                2,
                (0..=HITS)
                    .map(|i| {
                        let delay = if i == 0 { 0 } else { 100 + i * 4 };
                        Stop::new(20, "step").thread(2).delay(delay)
                    })
                    .collect(),
            )
    })
    .await?;
    e.breakpoint(20);
    e.launch()?;
    e.settled(1).await;
    e.h.until("the engine ready", is_ready).await;
    e.debug_mode().await?;
    e.fast().await?;
    // (thread 2 starts at the breakpoint)
    e.h.pump_for(std::time::Duration::from_millis(250)).await;
    let two = key(&e, 2);
    let one = key(&e, 1);
    for hit in 1..=HITS {
        debug::threads::spectate(&mut e.h.app.editor, one);
        // playback never lets the editor be idle: waits until it has stepped a few lines
        let before = e.fake.advanced(1);
        e.h.send("<space>")?;
        let fake = &e.fake;
        e.h.until(&format!("playback stepping before hit {hit}"), |app| {
            spectator(app).mode == Mode::Playing && fake.advanced(1) >= before + 5
        })
        .await;
        debug::threads::continue_thread(&mut e.h.app.editor, two);
        e.h.until(&format!("playback paused at hit {hit}"), |app| {
            spectator(app).mode == Mode::Paused && spectated(app) == "2"
        })
        .await;
        assert_eq!(e.fake.advanced(2), 1 + hit as usize);
        assert!(
            debug::playback::is_stopped(&e.h.app.editor, two),
            "thread 2 shows as stopped"
        );
    }
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_late_event_that_all_threads_run_drops_no_breakpoint() -> anyhow::Result<()> {
    // thread 2 comes to your breakpoint between the request that runs thread 1 and the event
    // that every thread runs
    let mut e = env(|p| {
        Script::new(p)
            .lines()
            .threads()
            .non_stop()
            .late_continued(2000)
            .thread_program(
                1,
                vec![Stop::new(2, "step"), Stop::new(3, "step").delay(4000)],
            )
            .thread_program(2, vec![Stop::new(20, "step").thread(2).delay(1500)])
    })
    .await?;
    e.breakpoint(20);
    e.launch()?;
    e.settled(1).await;
    e.h.until("the engine ready", is_ready).await;
    e.debug_mode().await?;
    let two = key(&e, 2);
    e.h.keys("l").await?;
    assert_eq!(spectated(&e.h.app), "1");
    e.h.until("the breakpoint of thread 2", |app| spectated(app) == "2")
        .await;
    // the event comes
    e.h.pump_for(std::time::Duration::from_millis(1500)).await;
    assert!(debug::playback::is_stopped(&e.h.app.editor, two));
    assert_eq!(shown_line(&e), Some(20));
    e.h.finish().await
}

fn lines(lines: &[u64]) -> Vec<Stop> {
    lines.iter().map(|line| Stop::new(*line, "step")).collect()
}

fn shown_line(e: &Env) -> Option<usize> {
    let frame = e.h.app.editor.debug.adapters.current_stack_frame()?;
    Some(frame.line)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_breakpoint_on_another_thread_takes_the_view_whichever_thread_the_adapter_hints_at(
) -> anyhow::Result<()> {
    // as lldb-dap: every thread is reported at every stop, and the hint is on all but the one
    // last continued, which here hasn't moved
    let mut e = env(|p| {
        Script::new(p)
            .like_lldb()
            .lines()
            .thread_program(1, vec![Stop::new(3, "step").stays(3), Stop::new(4, "step")])
            .thread_program(2, lines(&[20, 21]))
    })
    .await?;
    e.breakpoint(3);
    e.breakpoint(20);
    e.breakpoint(21);
    // no hidden breakpoints: only yours
    e.h.app.editor.debug.engine.kind = EngineKind::Stepping;
    e.launch()?;
    e.settled(1).await;
    assert_eq!(spectated(&e.h.app), "1");
    assert_eq!(shown_line(&e), Some(3));

    let one = key(&e, 1);
    debug::threads::continue_thread(&mut e.h.app.editor, one);
    e.h.until("the breakpoint of thread 2", |app| {
        spectated(app) == "2"
            && app
                .editor
                .debug
                .adapters
                .current_stack_frame()
                .is_some_and(|frame| frame.line == 21)
    })
    .await;
    let client = e.h.app.editor.debug.adapters.get_active_client().unwrap();
    assert_eq!(client.thread_id.unwrap().to_string(), "2");
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hits_at_the_same_moment_are_all_seen_and_the_program_goes_on_once() -> anyhow::Result<()> {
    // threads 2 and 3 hit hidden breakpoints with thread 1's, and once one of yours
    let mut e = env(|p| {
        Script::new(p)
            .like_lldb()
            .lines()
            .thread_program(1, lines(&[2, 3, 4, 5, 6, 7, 8, 9]))
            .thread_program(2, lines(&[10, 11, 12, 13, 14, 15]))
            .thread_program(3, lines(&[20, 21, 22, 23, 24, 25]))
    })
    .await?;
    e.breakpoint(23);
    e.start().await?;
    e.h.until("the engine ready", is_ready).await;
    e.debug_mode().await?;
    e.fast().await?;
    assert_eq!(spectated(&e.h.app), "1");
    // the adapter's text about a hidden breakpoint isn't shown
    let rows = screen_rows(&e.h.app);
    assert!(
        rows.iter().any(|row| row.contains("stopped: line")),
        "{rows:#?}"
    );
    assert!(
        !rows.iter().any(|row| row.contains("breakpoint 3.1")),
        "{rows:#?}"
    );
    e.h.keys("<space>").await?;
    e.h.until("playback paused at your breakpoint", |app| {
        spectator(app).mode == Mode::Paused && spectated(app) == "3"
    })
    .await;
    e.h.until("its frames", |app| {
        app.editor
            .debug
            .adapters
            .current_stack_frame()
            .is_some_and(|frame| frame.line == 23)
    })
    .await;
    // nobody ran past it
    assert_eq!(
        (1..=3).map(|t| e.fake.advanced(t)).collect::<Vec<_>>(),
        [4, 4, 4]
    );
    let hits = |thread: &str| -> Vec<u32> {
        engine(&e.h.app)
            .record
            .iter()
            .filter(|hit| hit.thread.thread.to_string() == thread)
            .map(|hit| hit.line + 1)
            .collect()
    };
    assert_eq!(hits("1"), [2, 3, 4, 5]);
    assert_eq!(hits("2"), [10, 11, 12, 13]);
    assert_eq!(hits("3"), [20, 21, 22, 23]);
    e.h.finish().await
}

/// Launches with lldb's commands to freeze a thread.
fn launch_like_lldb(e: &mut Env) -> anyhow::Result<()> {
    let mut config = adapter_config(e.path.parent().unwrap(), None);
    config.thread_commands = Some(ThreadCommands {
        freeze: "`script print(GetThreadByID({thread}).Suspend())".into(),
        thaw: "`script print(GetThreadByID({thread}).Resume())".into(),
        done: Some("True".into()),
    });
    debug::start(
        &mut e.h.app.editor,
        Some(e.fake.addr),
        &config,
        "fake",
        "launch",
        json!({"program": "prog"}),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_frozen_thread_stays_where_it_is_while_all_the_others_go_on() -> anyhow::Result<()> {
    let mut e = env(|p| {
        Script::new(p)
            .like_lldb()
            .lines()
            .thread_program(1, lines(&[2, 3, 4, 5, 6, 7, 8, 9]))
            .thread_program(2, lines(&[10, 11, 12, 13, 14, 15]))
            .thread_program(3, lines(&[20, 21, 22, 23, 24, 25]))
    })
    .await?;
    launch_like_lldb(&mut e)?;
    e.settled(1).await;
    e.h.until("the engine ready", is_ready).await;
    e.debug_mode().await?;
    let two = key(&e, 2);
    debug::threads::toggle_freeze(&mut e.h.app.editor, two);
    let fake = &e.fake;
    e.h.until("thread 2 suspended", |_| fake.suspended() == [2])
        .await;
    for _ in 0..3 {
        let stops = spectator(&e.h.app).history.stops.len();
        e.h.keys("l").await?;
        e.settled(stops + 1).await;
    }
    assert_eq!(
        (1..=3).map(|t| e.fake.advanced(t)).collect::<Vec<_>>(),
        [4, 1, 4],
        "thread 3 went on with thread 1, thread 2 didn't"
    );
    assert_eq!(spectated(&e.h.app), "1");
    // it was at its line once, though the adapter reports it at every stop
    let hits = |e: &Env| {
        engine(&e.h.app)
            .record
            .iter()
            .filter(|hit| hit.thread == two)
            .count()
    };
    assert_eq!(hits(&e), 1);

    // thawed, it goes on
    debug::threads::toggle_freeze(&mut e.h.app.editor, two);
    let stops = spectator(&e.h.app).history.stops.len();
    e.h.keys("l").await?;
    e.settled(stops + 1).await;
    assert!(e.fake.suspended().is_empty());
    assert_eq!(e.fake.advanced(2), 2);
    assert_eq!(hits(&e), 2);
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_debugger_that_cant_freeze_a_thread_says_so_and_none_is_marked() -> anyhow::Result<()> {
    let mut e = env(|p| {
        Script::new(p)
            .like_lldb()
            .no_freeze()
            .lines()
            .thread_program(1, lines(&[2, 3, 4]))
            .thread_program(2, lines(&[10, 11, 12]))
    })
    .await?;
    launch_like_lldb(&mut e)?;
    e.settled(1).await;
    let two = key(&e, 2);
    debug::threads::toggle_freeze(&mut e.h.app.editor, two);
    e.h.until("the mark is gone", |app| spectator(app).frozen.is_empty())
        .await;
    let (message, _) = e.h.app.editor.get_status().expect("an error");
    assert!(
        message.starts_with("The debugger couldn't freeze thread 2: error: there is no embedded"),
        "{message}"
    );
    e.h.finish().await
}
