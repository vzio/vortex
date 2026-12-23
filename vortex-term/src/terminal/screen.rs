//! A terminal's screen: its keys, its mouse and its commands are the focused terminal's
//! ([`modes`]), also in normal mode, when a text window of its lines covers it.

use tui::buffer::Buffer as Surface;
use vortex_core::Position;
use vortex_view::{
    graphics::{CursorKind, Rect},
    input::MouseEvent,
    screen::{Screen, ScreenId, ScreenKind},
    tree::{Layout, ScreenView},
    Document, Editor, View,
};

use super::modes;
use crate::commands::Effect;
use crate::compositor::{Context, EventResult};
use crate::screens::{Gate, Key, ScreenUi};

pub struct TerminalUi;

impl ScreenUi for TerminalUi {
    fn kind(&self) -> ScreenKind {
        vortex_view::terminal::KIND
    }

    fn render(
        &self,
        cx: &mut Context,
        view: &ScreenView,
        _area: Rect,
        surface: &mut Surface,
        focused: bool,
    ) {
        super::render(cx.editor, view, surface, focused);
        super::line::render_border(cx.editor, view.area, surface);
    }

    fn render_lines(
        &self,
        editor: &Editor,
        doc: &Document,
        view: &View,
        surface: &mut Surface,
    ) -> bool {
        super::render_lines(editor, doc, view, surface)
    }

    fn render_line(
        &self,
        editor: &Editor,
        screen: ScreenId,
        row: Rect,
        surface: &mut Surface,
        focused: bool,
        mode: Option<&str>,
    ) -> bool {
        super::line::render(editor, screen, row, surface, focused, mode);
        true
    }

    fn cursor(&self, editor: &Editor) -> Option<(Option<Position>, CursorKind)> {
        super::cursor(editor).map(|(position, kind)| (Some(position), kind))
    }

    fn handle_key(&self, cx: &mut Context, _screen: ScreenId, key: Key) -> Option<EventResult> {
        let handled = modes::handle_key(cx.editor, key.event, key.idle, key.is_mod);
        (handled == modes::Handled::Yes).then_some(EventResult::Consumed(None))
    }

    fn handle_paste(&self, editor: &mut Editor, text: &str) {
        modes::handle_paste(editor, text);
    }

    fn handle_mouse(
        &self,
        cx: &mut Context,
        _screen: ScreenId,
        mouse: &MouseEvent,
    ) -> Option<EventResult> {
        super::handle_mouse(cx.editor, mouse).then_some(EventResult::Consumed(None))
    }

    fn takes(&self, effect: Effect) -> bool {
        modes::takes(effect)
    }

    fn before_command(&self, editor: &mut Editor, effect: Effect) -> Gate {
        modes::before_command(editor, effect)
    }

    fn after_key(&self, editor: &mut Editor) {
        modes::after_key(editor);
    }

    fn split(&self, editor: &mut Editor, layout: Layout) -> bool {
        super::window::open_new(editor, layout);
        true
    }

    /// Its shell ends with it.
    fn keep(&self, _screen: &mut Screen) -> bool {
        false
    }
}
