//! ROUGH: the Flow's screen, for the windows and the editor.

use tui::buffer::Buffer as Surface;
use vortex_view::{
    graphics::Rect,
    screen::{Screen, ScreenId, ScreenKind, ScreenType},
    tree::ScreenView,
    Editor,
};

use super::screen::{Flow, KeyResult};
use crate::commands::{self, MappableCommand};
use crate::compositor::{Context, EventResult};
use crate::screens::{self, Key, ScreenUi};

struct FlowScreen;

pub const KIND: ScreenKind = ScreenKind::of(&FlowScreen);

impl ScreenType for FlowScreen {
    fn label(&self) -> &'static str {
        "flow"
    }
}

pub struct FlowUi;

impl ScreenUi for FlowUi {
    fn kind(&self) -> ScreenKind {
        KIND
    }

    fn render(&self, cx: &mut Context, view: &ScreenView, area: Rect, surface: &mut Surface, _focused: bool) {
        screens::with_state::<Flow, _>(cx.editor, view.screen, |flow, editor| flow.render(editor, area, surface));
    }

    fn status(&self, editor: &Editor, screen: ScreenId) -> String {
        editor.screens.state::<Flow>(screen).map(Flow::status).unwrap_or_default()
    }

    fn handle_key(&self, cx: &mut Context, screen: ScreenId, key: Key) -> Option<EventResult> {
        if !key.idle {
            return None;
        }
        let view = cx.editor.tree.focus;
        let (result, callback) =
            screens::with_commands_on::<Flow, _>(cx, screen, |flow, cx| flow.handle_key(key.event, cx))?;
        match result {
            KeyResult::Ignored => return None,
            KeyResult::Consumed => {}
            KeyResult::Close => screens::close(cx.editor, view),
            KeyResult::Open(path, line) => {
                screens::close(cx.editor, view);
                crate::codex::open_file(cx.editor, &path, Some(line));
            }
        }
        Some(EventResult::Consumed(callback))
    }

    fn before_keymap_command(&self, cx: &mut commands::Context, screen: ScreenId, command: &MappableCommand) -> bool {
        screens::with_state::<Flow, _>(cx.editor, screen, |flow, _| flow.command(command.name())) != Some(true)
    }

    fn keep(&self, _screen: &mut Screen) -> bool {
        true
    }
}
