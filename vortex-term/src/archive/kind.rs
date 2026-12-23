//! The Archive's screen: what the windows and the editor ask of an [`Archive`].

use tui::buffer::Buffer as Surface;
use vortex_view::{
    graphics::Rect,
    screen::{Screen, ScreenId, ScreenKind, ScreenType},
    tree::ScreenView,
    Editor,
};

use super::{keys::KeyResult, screen::Archive};
use crate::commands::{self, MappableCommand};
use crate::compositor::{Context, EventResult};
use crate::screens::{self, Key, ScreenUi};

struct ArchiveScreen;

/// The Archive: the history of a repository, played and walked through. Its state is an
/// [`Archive`].
pub const KIND: ScreenKind = ScreenKind::of(&ArchiveScreen);

impl ScreenType for ArchiveScreen {
    fn label(&self) -> &'static str {
        "archive"
    }
}

pub struct ArchiveUi;

impl ScreenUi for ArchiveUi {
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
        screens::with_state::<Archive, _>(cx.editor, view.screen, |archive, editor| {
            archive.render(editor, area, surface)
        });
    }

    fn status(&self, editor: &Editor, screen: ScreenId) -> String {
        let archive = editor.screens.state::<Archive>(screen);
        archive.map(Archive::status).unwrap_or_default()
    }

    /// Its own keys, with nothing pending but a count.
    fn handle_key(&self, cx: &mut Context, screen: ScreenId, key: Key) -> Option<EventResult> {
        if !key.idle && cx.editor.count.is_none() {
            return None;
        }
        let view = cx.editor.tree.focus;
        let (result, callback) = screens::with_commands_on::<Archive, _>(cx, screen, |it, cx| {
            it.handle_key(key.event, cx)
        })?;
        match result {
            KeyResult::Ignored => return None,
            KeyResult::Consumed => {}
            KeyResult::Close => screens::close(cx.editor, view),
            KeyResult::CloseAll => super::close_all(cx.editor, view),
        }
        Some(EventResult::Consumed(callback))
    }

    /// `gg`, `ge` and the paging keys, as the keymap has them.
    fn before_keymap_command(
        &self,
        cx: &mut commands::Context,
        screen: ScreenId,
        command: &MappableCommand,
    ) -> bool {
        let count = cx.count;
        let took = screens::with_state::<Archive, _>(cx.editor, screen, |archive, editor| {
            archive.command(command.name(), count, editor)
        });
        took != Some(true)
    }

    /// Without its lease: a history that is still being read stops, and the commit it was on is
    /// what it comes back to.
    fn keep(&self, screen: &mut Screen) -> bool {
        if let Some(archive) = screen.state_mut::<Archive>() {
            archive.lighten();
        }
        true
    }
}
