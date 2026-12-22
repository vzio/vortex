//! The Folio's screen: what the windows and the editor ask of a [`FolioScreen`].

use tui::buffer::Buffer as Surface;
use vortex_view::{
    graphics::Rect,
    screen::{Placement, Screen, ScreenId, ScreenKind, ScreenType},
    tree::{Layout, ScreenView},
    Editor,
};

use super::{FolioScreen, KeyResult};
use crate::compositor::{Context, EventResult};
use crate::screens::{self, Key, ScreenUi};

struct Folio;

/// The Folio: what was chosen from Codex, with the relations among it, in a window of its own,
/// beside Codex. Its state is a [`FolioScreen`].
pub const KIND: ScreenKind = ScreenKind::of(&Folio);

impl ScreenType for Folio {
    fn label(&self) -> &'static str {
        "folio"
    }

    fn can_be_covered(&self) -> bool {
        false
    }

    fn placement(&self, _editor: &mut Editor, _screen: ScreenId) -> Placement {
        Placement::Split(Layout::Vertical)
    }
}

pub struct FolioUi;

impl ScreenUi for FolioUi {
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
        screens::with_state::<FolioScreen, _>(cx.editor, view.screen, |folio, editor| {
            folio.render(editor, area, surface)
        });
    }

    fn status(&self, editor: &Editor, screen: ScreenId) -> String {
        let folio = editor.screens.state::<FolioScreen>(screen);
        folio.map(|folio| folio.status(editor)).unwrap_or_default()
    }

    fn handle_key(&self, cx: &mut Context, screen: ScreenId, key: Key) -> Option<EventResult> {
        if !key.idle {
            return None;
        }
        let view = cx.editor.tree.focus;
        let (result, callback) =
            screens::with_commands_on::<FolioScreen, _>(cx, screen, |folio, cx| {
                folio.handle_key(key.event, cx)
            })?;
        match result {
            KeyResult::Ignored => return None,
            KeyResult::Consumed => {}
            KeyResult::Close => screens::close(cx.editor, view),
            KeyResult::Open(path, line) => super::open_item(cx.editor, &path, line),
            KeyResult::Index(node) => {
                if let Err(error) = super::show_in_index(cx.editor, node) {
                    cx.editor.set_error(error.to_string());
                }
            }
        }
        Some(EventResult::Consumed(callback))
    }

    /// A window of its own: the Folio stays in the session.
    fn keep(&self, _screen: &mut Screen) -> bool {
        false
    }
}
