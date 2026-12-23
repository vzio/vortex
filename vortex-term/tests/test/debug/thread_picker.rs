//! The thread picker: a row per thread saying where it is, and the preview of that place.

use serde_json::json;
use vortex_core::syntax::config::ThreadCommands;
use vortex_term::{application::Application, debug};

use super::{
    engine::{adapter_config, env, is_ready, spectator, Env},
    fake_adapter::{Script, Stop},
    panel::screen_rows,
};

/// Three threads, each at a line and in a function of its own.
async fn threads() -> anyhow::Result<Env> {
    env(|p| {
        let at = |line, function: &str| vec![Stop::new(line, "stopped").frame(function, p, line)];
        Script::new(p)
            .like_lldb()
            .lines()
            .thread_program(1, at(3, "dispatch"))
            .thread_program(2, at(12, "produce"))
            .thread_program(3, at(23, "consume"))
    })
    .await
}

/// Half of the screen is the picker's rows, half the preview.
const HALF: usize = 60;

/// The words of the picker's row of the thread at `line`; empty while there is none.
fn row(app: &Application, line: usize) -> Vec<String> {
    let place = format!("main.rs:{line} ");
    screen_rows(app)
        .iter()
        .map(|row| row.chars().take(HALF).collect::<String>())
        // (the picker's own rows, not the debug bar, which names a place too)
        .find(|row| row.starts_with('│') && row.contains(&place))
        .map(|row| row.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default()
}

fn assert_row(app: &Application, line: usize, words: &[&str]) {
    let row = row(app, line);
    for word in words {
        assert!(
            row.iter().any(|w| w == word),
            "no {word:?} in {row:?}: {:#?}",
            screen_rows(app)
        );
    }
}

/// Whether the preview marks `line` (1-based) apart from the line after it.
fn previews(app: &Application, line: usize) -> bool {
    let text = format!("step({line});");
    let screen = app.screen();
    screen_rows(app).iter().enumerate().any(|(y, row)| {
        let preview: String = row.chars().skip(HALF).collect();
        let Some(byte) = preview.find(&text) else {
            return false;
        };
        let x = HALF + preview[..byte].chars().count();
        let style = |y: usize| screen.get(x as u16, y as u16).map(|cell| cell.style());
        style(y) != style(y + 1)
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_thread_has_a_row_with_its_place_and_enter_follows_the_chosen_one(
) -> anyhow::Result<()> {
    let mut e = threads().await?;
    e.launch()?;
    e.settled(1).await;
    e.h.until("the engine ready", is_ready).await;
    e.debug_mode().await?;

    e.h.keys("t").await?;
    e.h.until("the rows", |app| {
        [3, 12, 23].iter().all(|line| !row(app, *line).is_empty())
    })
    .await;
    assert_row(&e.h.app, 3, &["1", "main", "stopped", "dispatch"]);
    assert_row(&e.h.app, 12, &["2", "worker", "stopped", "produce"]);
    assert_row(&e.h.app, 23, &["3", "thread", "stopped", "consume"]);
    e.h.until("the place of thread 1", |app| previews(app, 3))
        .await;

    e.h.keys("<down>").await?;
    e.h.until("the place of thread 2", |app| previews(app, 12))
        .await;
    e.h.keys("<ret>").await?;
    e.h.until("thread 2 followed", |app| {
        spectator(app)
            .spectated
            .is_some_and(|key| key.thread.to_string() == "2")
            && app
                .editor
                .debug
                .adapters
                .current_stack_frame()
                .is_some_and(|frame| frame.line == 12)
    })
    .await;
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_frozen_thread_is_marked_in_its_row() -> anyhow::Result<()> {
    let mut e = threads().await?;
    // lldb's commands to freeze a thread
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
    )?;
    e.settled(1).await;
    e.h.until("the engine ready", is_ready).await;
    e.debug_mode().await?;

    let mut two = spectator(&e.h.app).spectated.expect("a followed thread");
    two.thread = serde_json::from_value(json!(2))?;
    debug::threads::toggle_freeze(&mut e.h.app.editor, two);
    let fake = &e.fake;
    e.h.until("thread 2 suspended", |_| fake.suspended() == [2])
        .await;

    e.h.keys("t").await?;
    e.h.until("the rows", |app| !row(app, 12).is_empty()).await;
    assert_row(&e.h.app, 12, &["worker", "❄", "frozen"]);
    assert!(!row(&e.h.app, 3).iter().any(|word| word == "❄"));
    e.h.finish().await
}
