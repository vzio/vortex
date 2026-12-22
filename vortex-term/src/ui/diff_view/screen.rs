//! The diff's screen: what the windows and the editor ask of a [`DiffView`].

use tui::buffer::Buffer as Surface;
use vortex_view::{
    graphics::Rect,
    input::MouseEvent,
    screen::{Placement, Screen, ScreenId, ScreenKind, ScreenType},
    tree::ScreenView,
    Editor,
};

use super::DiffView;
use crate::compositor::{Component, Context, Event, EventResult};
use crate::screens::{self, Key, ScreenUi};

struct DiffScreen;

/// The side by side (or stacked) diff of two versions of a file. Its state is a [`DiffView`].
pub const KIND: ScreenKind = ScreenKind::of(&DiffScreen);

impl ScreenType for DiffScreen {
    fn label(&self) -> &'static str {
        "diff"
    }
}

/// Runs `f` on the diff of `screen`, out of the editor meanwhile.
fn with_diff<R>(
    cx: &mut Context,
    screen: ScreenId,
    f: impl FnOnce(&mut DiffView, &mut Context) -> R,
) -> Option<R> {
    let mut state = cx.editor.screens.take_state(screen)?;
    let result = state.downcast_mut::<DiffView>().map(|diff| f(diff, cx));
    cx.editor.screens.put_state(screen, state);
    result
}

pub struct DiffUi;

impl ScreenUi for DiffUi {
    fn kind(&self) -> ScreenKind {
        KIND
    }

    fn render(
        &self,
        cx: &mut Context,
        view: &ScreenView,
        area: Rect,
        surface: &mut Surface,
        focused: bool,
    ) {
        with_diff(cx, view.screen, |diff, cx| {
            diff.set_focused(focused);
            diff.render(area, surface, cx);
        });
    }

    fn own_status_row(&self) -> bool {
        true
    }

    /// Its two sides are two versions of the file, not the buffer under it.
    fn keeps_main_theme(&self) -> bool {
        true
    }

    /// Its own keys; not while keys are pending (`C-w h` moves the focus, not the view).
    fn handle_key(&self, cx: &mut Context, screen: ScreenId, key: Key) -> Option<EventResult> {
        if !key.idle {
            return None;
        }
        match with_diff(cx, screen, |diff, cx| {
            diff.handle_event(&Event::Key(key.event), cx)
        })? {
            EventResult::Ignored(_) => None,
            result => Some(result),
        }
    }

    fn handle_mouse(
        &self,
        cx: &mut Context,
        screen: ScreenId,
        mouse: &MouseEvent,
    ) -> Option<EventResult> {
        with_diff(cx, screen, |diff, cx| {
            diff.handle_event(&Event::Mouse(*mouse), cx)
        })
    }

    /// Without its watch of the working tree.
    fn keep(&self, screen: &mut Screen) -> bool {
        if let Some(diff) = screen.state_mut::<DiffView>() {
            diff.lighten();
        }
        true
    }

    /// Its sides are read again.
    fn show_again(&self, editor: &mut Editor, screen: ScreenId) {
        screens::with_state::<DiffView, _>(editor, screen, |diff, editor| diff.returned(editor));
        editor.open_screen(screen, Placement::Cover);
    }
}
