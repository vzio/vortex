//! A kind of screen that exists only here: it opens, draws, takes keys, is covered, closes and
//! comes back through `ga`, and nothing in the editor knows of it but the line that registers it.
//! A screen of the editor needs no more than what is in this file
//! (docs/development/architecture.md, "Adding a screen").

use std::path::{Path, PathBuf};

use termina::event::{Event, Modifiers, MouseEvent as TermMouse, MouseEventKind as TermMouseKind};
use tui::buffer::Buffer as Surface;
use vortex_term::{
    compositor::{Context, EventResult},
    screens::{self, Key, ScreenUi},
};
use vortex_view::{
    graphics::Rect,
    input::{MouseEvent, MouseEventKind},
    keyboard::KeyCode,
    screen::{Placement, Screen, ScreenId, ScreenKind, ScreenType},
    tree::ScreenView,
    Editor,
};

use super::git_log::{on_screen, status, Repo, Session};
use super::helpers::{test_config, AppBuilder};

/// Its state.
struct Counter(usize);

struct CounterScreen;

const KIND: ScreenKind = ScreenKind::of(&CounterScreen);

impl ScreenType for CounterScreen {
    fn label(&self) -> &'static str {
        "counter"
    }
}

struct CounterUi;

impl ScreenUi for CounterUi {
    fn kind(&self) -> ScreenKind {
        KIND
    }

    fn render(
        &self,
        cx: &mut Context,
        view: &ScreenView,
        area: Rect,
        surface: &mut Surface,
        _focused: bool,
    ) {
        let count = cx.editor.screens.state::<Counter>(view.screen).unwrap().0;
        surface.set_string(
            area.x,
            area.y,
            &format!("counted to {count}"),
            cx.editor.theme.get("ui.text"),
        );
    }

    fn status(&self, editor: &Editor, screen: ScreenId) -> String {
        format!("#{}", editor.screens.state::<Counter>(screen).unwrap().0)
    }

    fn handle_key(&self, cx: &mut Context, screen: ScreenId, key: Key) -> Option<EventResult> {
        if !key.idle {
            return None;
        }
        match key.event.code {
            KeyCode::Char('+') => cx.editor.screens.state_mut::<Counter>(screen)?.0 += 1,
            KeyCode::Esc => screens::close(cx.editor, cx.editor.tree.focus),
            _ => return None,
        }
        Some(EventResult::Consumed(None))
    }

    fn handle_mouse(
        &self,
        cx: &mut Context,
        screen: ScreenId,
        mouse: &MouseEvent,
    ) -> Option<EventResult> {
        if mouse.kind == MouseEventKind::ScrollDown {
            cx.editor.screens.state_mut::<Counter>(screen)?.0 += 10;
        }
        None
    }
}

fn make(parent: &Path) -> PathBuf {
    let work = parent.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("a.txt"), "the text\nof a file\n").unwrap();
    work
}

fn open(session: &mut Session, name: &str) {
    let editor = &mut session.app.editor;
    let screen = editor.add_screen(Screen::new(KIND, name).with_state(Counter(0)));
    editor.open_screen(screen, Placement::Cover);
}

fn focused(session: &Session) -> Option<(ScreenKind, &str)> {
    let screen = session.app.editor.focused_screen()?;
    Some((screen.kind, screen.name.as_str()))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_screen_is_a_module_and_a_line() -> anyhow::Result<()> {
    let Some(work) = Repo::enter_with(module_path!(), "a_screen_is_a_module_and_a_line", make)
    else {
        return Ok(());
    };
    let app = AppBuilder::new()
        .with_config(test_config())
        .with_file(work.join("a.txt"), None)
        .build()?;
    let mut session = Session::with_app(app);
    // the line
    screens::register(&mut session.app.editor, &CounterUi);

    // it opens over the text and draws, with its name and what it says of itself below
    open(&mut session, "one");
    session.keys("+").await;
    assert_eq!(focused(&session), Some((KIND, "one")));
    let rows = session.rows();
    assert!(on_screen(&rows, "counted to 1"), "{rows:#?}");
    assert!(!on_screen(&rows, "the text"), "{rows:#?}");
    assert!(
        rows.iter()
            .any(|row| row.contains("NOR") && row.contains(" one") && row.contains("#1")),
        "{rows:#?}"
    );

    // the mouse over it is its own
    let wheel = Event::Mouse(TermMouse {
        kind: TermMouseKind::ScrollDown,
        column: 5,
        row: 5,
        modifiers: Modifiers::NONE,
    });
    session.tx.send(Ok(wheel))?;
    assert!(session.app.event_loop_until_idle(&mut session.input).await);
    assert!(on_screen(&session.rows(), "counted to 11"));

    // a text command doesn't run on it, a command about the editor does: the buffer picker names it
    session.keys("+x").await;
    assert_eq!(status(&session.app), "");
    session.keys("<space>b").await;
    let rows = session.rows();
    assert!(
        rows.iter()
            .any(|row| row.contains("counter") && row.contains("one")),
        "{rows:#?}"
    );
    session.keys("<esc>").await;

    // another one covers it, and shows it again when it closes
    open(&mut session, "two");
    session.keys("+").await;
    assert_eq!(focused(&session), Some((KIND, "two")));
    assert!(on_screen(&session.rows(), "counted to 1"));
    session.keys("<esc>").await;
    assert_eq!(focused(&session), Some((KIND, "one")));
    assert!(on_screen(&session.rows(), "counted to 12"));

    // it closes, and `ga` shows it again as it was, and leaves it again
    session.keys("<esc>").await;
    assert_eq!(focused(&session), None);
    assert!(on_screen(&session.rows(), "the text"));
    session.keys("ga").await;
    assert_eq!(focused(&session), Some((KIND, "one")));
    assert!(on_screen(&session.rows(), "counted to 12"));
    session.keys("ga").await;
    assert_eq!(focused(&session), None);
    Ok(())
}
