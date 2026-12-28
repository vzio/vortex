//! Codex's screen: what the windows and the editor ask of a [`Codex`].

use tui::buffer::Buffer as Surface;
use vortex_view::{
    graphics::Rect,
    input::{KeyEvent, MouseEvent, MouseEventKind},
    screen::{Screen, ScreenId, ScreenKind, ScreenType},
    tree::ScreenView,
    Editor,
};

use super::{screen::KeyResult, waiting, Codex};
use crate::commands::{self, MappableCommand};
use crate::compositor::{Context, EventResult};
use crate::screens::{self, Key, ScreenUi};

/// Presses `key` in the Codex `screen`, which has the focus.
pub(super) fn press(cx: &mut Context, screen: ScreenId, key: KeyEvent) -> Option<EventResult> {
    let view = cx.editor.tree.focus;
    let (result, callback) =
        screens::with_commands_on::<Codex, _>(cx, screen, |codex, cx| codex.handle_key(key, cx))?;
    match result {
        KeyResult::Ignored => return None,
        KeyResult::Consumed => {}
        KeyResult::Close => screens::close(cx.editor, view),
        KeyResult::Open(path, line) => {
            screens::close(cx.editor, view);
            super::open_file(cx.editor, &path, line);
        }
    }
    Some(EventResult::Consumed(callback))
}

struct CodexScreen;

/// Codex: the repository as a map, from its folders down to functions. Its state is a [`Codex`].
pub const KIND: ScreenKind = ScreenKind::of(&CodexScreen);

impl ScreenType for CodexScreen {
    fn label(&self) -> &'static str {
        "codex"
    }
}

pub struct CodexUi;

impl ScreenUi for CodexUi {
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
        screens::with_state::<Codex, _>(cx.editor, view.screen, |codex, editor| {
            codex.render(editor, area, surface)
        });
    }

    fn status(&self, editor: &Editor, screen: ScreenId) -> String {
        let codex = editor.screens.state::<Codex>(screen);
        codex.map(|codex| codex.status(editor)).unwrap_or_default()
    }

    /// Its own keys, with nothing pending (`ga` goes through the keymap).
    fn handle_key(&self, cx: &mut Context, screen: ScreenId, key: Key) -> Option<EventResult> {
        if !key.idle {
            return None;
        }
        if waiting::keep(cx.editor, screen, key.event) {
            return Some(EventResult::Consumed(None));
        }
        press(cx, screen, key.event)
    }

    /// Text pasted into the search.
    fn handle_paste(&self, editor: &mut Editor, text: &str) {
        let Some(screen) = editor.tree.focused_screen() else {
            return;
        };
        screens::with_state::<Codex, _>(editor, screen, |codex, _| codex.paste(text));
    }

    /// The wheel moves what it is over.
    fn handle_mouse(
        &self,
        cx: &mut Context,
        screen: ScreenId,
        mouse: &MouseEvent,
    ) -> Option<EventResult> {
        let down = match mouse.kind {
            MouseEventKind::ScrollDown => true,
            MouseEventKind::ScrollUp => false,
            _ => return None,
        };
        screens::with_state::<Codex, _>(cx.editor, screen, |codex, editor| {
            codex.wheel(editor, (mouse.column, mouse.row), down)
        });
        Some(EventResult::Consumed(None))
    }

    /// `gg`, `ge` and the paging keys, as the keymap has them.
    fn before_keymap_command(
        &self,
        cx: &mut commands::Context,
        screen: ScreenId,
        command: &MappableCommand,
    ) -> bool {
        let took = screens::with_state::<Codex, _>(cx.editor, screen, |codex, editor| {
            codex.command(command.name(), editor)
        });
        took != Some(true)
    }

    /// The cursor's item, or the file of a symbol.
    fn place(&self, editor: &Editor, screen: ScreenId) -> Option<std::path::PathBuf> {
        editor.screens.state::<Codex>(screen)?.path(editor)
    }

    /// Codex keeps its own places: `ga` swaps with the last one, while there is one.
    fn step_back(&self, editor: &mut Editor, screen: ScreenId) -> bool {
        screens::with_state::<Codex, _>(editor, screen, |codex, _| codex.step_back())
            .unwrap_or(false)
    }

    /// Without its lease: the gathering stops with the last open Codex screen.
    fn keep(&self, screen: &mut Screen) -> bool {
        if let Some(codex) = screen.state_mut::<Codex>() {
            codex.lighten();
        }
        true
    }
}
