//! The debug panel's screen.

use tui::buffer::Buffer as Surface;
use vortex_view::{
    document::Mode,
    graphics::Rect,
    screen::{Screen, ScreenId, ScreenKind},
    tree::ScreenView,
};

use super::Handled;
use crate::compositor::{Compositor, Context, EventResult};
use crate::screens::{Key, ScreenUi};

pub struct PanelUi;

impl ScreenUi for PanelUi {
    fn kind(&self) -> ScreenKind {
        vortex_view::debug::KIND
    }

    fn render(
        &self,
        cx: &mut Context,
        _view: &ScreenView,
        area: Rect,
        surface: &mut Surface,
        _focused: bool,
    ) {
        super::render(cx.editor, area, surface);
    }

    fn own_status_row(&self) -> bool {
        true
    }

    /// Its keys in normal mode, with nothing pending; a key it doesn't take goes on to debug
    /// mode's layer and the keymap (`Space` and what follows).
    fn handle_key(&self, cx: &mut Context, _screen: ScreenId, key: Key) -> Option<EventResult> {
        if !key.idle || cx.editor.mode() != Mode::Normal {
            return None;
        }
        match super::handle_key(cx.editor, key.event) {
            Handled::No => None,
            Handled::Yes => Some(EventResult::Consumed(None)),
            Handled::Prompt(prompt) => Some(EventResult::Consumed(Some(Box::new(
                move |compositor: &mut Compositor, _: &mut Context| compositor.push(prompt),
            )))),
        }
    }

    /// A window of its own: it is hidden, and its state is the debugger's.
    fn keep(&self, _screen: &mut Screen) -> bool {
        false
    }
}
