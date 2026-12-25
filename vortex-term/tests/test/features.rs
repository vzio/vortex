//! What the features do at the core's moments (`src/features.rs`): nothing while they aren't in
//! use, and in the order of the list where it shows.

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use termina::event::{Event, Modifiers, MouseButton, MouseEvent, MouseEventKind};
use vortex_dap::{Source, StackFrame};
use vortex_event::register_hook;
use vortex_term::events::BeforeFrame;
use vortex_view::{
    debug::{spectator::StepInFlight, timing::LineTime, ThreadKey},
    doc,
    editor::{EditorEvent, InlineBlameShow},
    watch::{Baseline, Flash, Session as WatchSession},
};

use super::folio_runs::{config, open_with, wait_until, Repo};
use super::git_log::{screen_rows, Session};

fn repo() -> Repo {
    Repo::new(&[("a.rs", "fn main() {\n    one();\n    two();\n}\n")])
}

/// Typing, moving, clicking, scrolling and drawing in a text file: every feature is asked
/// whether it is in use, and none does anything.
#[tokio::test(flavor = "multi_thread")]
async fn a_feature_not_in_use_does_nothing() {
    let repo = repo();
    let mut session = open_with(&repo.root.join("a.rs"), config(true)).await;
    let before = vortex_event::runs::count();
    session.keys("jlwbix<esc>u").await;
    session.keys(":3<ret>").await;
    for kind in [
        MouseEventKind::ScrollDown,
        MouseEventKind::ScrollUp,
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        let mouse = MouseEvent {
            kind,
            column: 8,
            row: 1,
            modifiers: Modifiers::NONE,
        };
        session.tx.send(Ok(Event::Mouse(mouse))).unwrap();
    }
    session.run_for(Duration::from_millis(50)).await;
    assert_eq!(
        vortex_event::runs::count() - before,
        0,
        "hooks that ran past their condition"
    );

    // and one that is in use does
    stop_at(&mut session, 2);
    session.app.render().await;
    assert_eq!(vortex_event::runs::count() - before, 1);
}

/// What a hook asks for while a frame begins comes with the next frame, and only once.
#[tokio::test(flavor = "multi_thread")]
async fn a_redraw_asked_for_while_a_frame_begins_is_drawn_next() {
    let repo = repo();
    let mut session = open_with(&repo.root.join("a.rs"), config(true)).await;
    let frames = Arc::new(AtomicUsize::new(0));
    let asks = Arc::new(AtomicUsize::new(0));
    let (count, ask) = (frames.clone(), asks.clone());
    register_hook!(move |_event: &mut BeforeFrame<'_>| {
        count.fetch_add(1, Ordering::Relaxed);
        if ask.swap(0, Ordering::Relaxed) > 0 {
            vortex_event::request_redraw();
        }
        Ok(())
    });
    // what the start asked for is drawn, and a frame nobody asked more of is the last one
    session.app.render().await;
    session.run_for(Duration::from_millis(500)).await;
    let before = frames.load(Ordering::Relaxed);
    asks.store(1, Ordering::Relaxed);
    session.app.render().await;
    let drawn = || frames.load(Ordering::Relaxed) - before;
    let start = Instant::now();
    while drawn() < 2 && start.elapsed() < Duration::from_secs(10) {
        session.run_for(Duration::from_millis(50)).await;
    }
    assert_eq!(drawn(), 2, "the frame that was asked for");
    // the screen is still again
    session.run_for(Duration::from_millis(500)).await;
    assert_eq!(drawn(), 2, "frames nobody asked for");
}

/// The program stopped at `line` (from 1) of the focused file, and the debugger steps on.
fn stop_at(session: &mut Session, line: usize) {
    let frame = frame(session, line);
    let spectator = &mut session.app.editor.debug.spectator;
    spectator.shown_frame = Some(frame);
    let now = Instant::now();
    spectator.step = Some(StepInFlight {
        key: ThreadKey {
            session: Default::default(),
            thread: Default::default(),
        },
        sent: now,
        requests: 1,
        request_sent: now,
        times: Vec::new(),
        from: None,
        function: "main".into(),
        depth: 1,
        cpu_before: None,
        instructions_before: None,
        single: true,
        continued: false,
        alive: Default::default(),
    });
}

fn frame(session: &Session, line: usize) -> StackFrame {
    let source = Source {
        name: None,
        path: doc!(session.app.editor).path().map(ToOwned::to_owned),
        source_reference: None,
        presentation_hint: None,
        origin: None,
        sources: None,
        adapter_data: None,
        checksums: None,
    };
    StackFrame {
        id: 1,
        name: "main".into(),
        source: Some(source),
        line,
        column: 1,
        end_line: None,
        end_column: None,
        can_restart: None,
        instruction_pointer_reference: None,
        module_id: None,
        presentation_hint: None,
    }
}

/// The line the program stopped at and the lines watch mode followed to, both under the text:
/// the flash is on top.
#[tokio::test(flavor = "multi_thread")]
async fn the_flash_is_over_the_frame_line() {
    let repo = repo();
    let mut session = open_with(&repo.root.join("a.rs"), config(true)).await;
    let theme = vortex_view::Theme::from(
        toml::from_str::<toml::Value>(
            r##"
"ui.background" = { bg = "#000000" }
"ui.selection" = { bg = "#00ff00" }
"ui.highlight.frameline" = { bg = "#0000ff" }
"ui.highlight.watch" = { bg = "#ff0000" }
"##,
        )
        .unwrap(),
    );
    session.app.editor.set_theme(theme).unwrap();
    let background = |session: &Session| {
        let screen = session.app.screen();
        let rows = screen_rows(&session.app);
        let row = rows.iter().position(|row| row.contains("one();")).unwrap();
        screen.get(60, row as u16).unwrap().bg
    };
    let doc = doc!(session.app.editor).id();
    stop_at(&mut session, 2);
    session.app.render().await;
    let frame_line = background(&session);
    assert_eq!(
        Some(frame_line),
        session.app.editor.theme.get("ui.highlight.frameline").bg
    );

    let baseline = Baseline::new(
        repo.root.clone(),
        repo.root.join(".git"),
        None,
        true,
        session.app.editor.diff_providers.clone(),
        HashMap::new(),
    );
    let mut watch = WatchSession::new(1, Arc::new(baseline));
    watch.active = false;
    watch.flash = Some(Flash {
        doc,
        lines: 1..2,
        start: Instant::now(),
    });
    session.app.editor.watch.session = Some(watch);
    session.app.render().await;
    // fading, so somewhere between its own color and the background: no blue in either
    let flashing = background(&session);
    assert_ne!(flashing, frame_line);
    session.app.editor.debug.spectator.shown_frame = None;
    session.app.render().await;
    assert_ne!(background(&session), frame_line);
}

/// After the end of a line: the debugger's time, then the blame.
#[tokio::test(flavor = "multi_thread")]
async fn the_time_of_a_line_comes_before_its_blame() {
    let repo = repo();
    let file = repo.root.join("a.rs");
    let mut config = config(true);
    config.editor.inline_blame.enable = true;
    config.editor.inline_blame.show = InlineBlameShow::AllLines;
    let mut session = open_with(&file, config).await;
    let line = |session: &Session| {
        let rows = screen_rows(&session.app);
        rows.into_iter().find(|row| row.contains("one();")).unwrap()
    };
    wait_until(&mut session, "the blame", |session| {
        line(session).contains("Jane Doe")
    })
    .await;
    let time = LineTime {
        active: Some(Duration::from_millis(1234)),
        hits: 1,
        ..LineTime::default()
    };
    session.app.editor.debug.spectator.timing.set(file, 1, time);
    session.app.render().await;
    let line = line(&session);
    let (time, blame) = (line.find("1.2").unwrap(), line.find("Jane Doe").unwrap());
    assert!(time < blame, "{line}");
}

/// A frame asked for in the background is drawn 33 ms later, also when the idle timer is shorter
/// and starts again at every event.
#[tokio::test(flavor = "multi_thread")]
async fn a_frame_asked_for_does_not_wait_for_the_idle_timer() {
    let mut config = super::helpers::test_config();
    config.editor.idle_timeout = Duration::from_millis(25);
    let mut app = super::helpers::AppBuilder::new()
        .with_config(config)
        .build()
        .unwrap();
    app.editor.needs_redraw = false;
    vortex_event::request_redraw();
    for _ in 0..20 {
        app.editor.reset_idle_timer();
        let event = app.editor.wait_event();
        let event = tokio::time::timeout(Duration::from_millis(15), event).await;
        if matches!(event, Ok(EditorEvent::Redraw)) {
            return;
        }
    }
    panic!("no frame in 300 ms");
}
