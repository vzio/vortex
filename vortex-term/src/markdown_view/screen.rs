//! The page's screen: what the windows and the editor ask of a [`MarkdownView`].

use tui::buffer::Buffer as Surface;
use vortex_view::{
    graphics::Rect,
    input::{MouseEvent, MouseEventKind},
    screen::{Placement, ScreenId, ScreenKind, ScreenType},
    tree::ScreenView,
    Editor,
};

use super::{CommandResult, KeyResult, MarkdownView};
use crate::commands::{self, MappableCommand};
use crate::compositor::{Context, EventResult};
use crate::screens::{self, Key, ScreenUi};

struct Page;

/// A Markdown buffer rendered as a page. Its state is a [`MarkdownView`].
pub const KIND: ScreenKind = ScreenKind::of(&Page);

impl ScreenType for Page {
    fn label(&self) -> &'static str {
        "page"
    }
}

pub struct PageUi;

impl ScreenUi for PageUi {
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
        screens::with_state::<MarkdownView, _>(cx.editor, view.screen, |page, editor| {
            page.render(editor, area, surface, focused)
        });
    }

    fn own_status_row(&self) -> bool {
        true
    }

    /// Its own keys (a count for `]`); not while keys are pending.
    fn handle_key(&self, cx: &mut Context, screen: ScreenId, key: Key) -> Option<EventResult> {
        if !key.idle && cx.editor.count.is_none() {
            return None;
        }
        let (result, callback) =
            screens::with_commands_on::<MarkdownView, _>(cx, screen, |page, cx| {
                page.handle_key(key.event, cx)
            })?;
        match result {
            KeyResult::Ignored => return None,
            KeyResult::Consumed => {}
            KeyResult::Close => super::close(cx.editor, true),
        }
        Some(EventResult::Consumed(callback))
    }

    fn modes_first(&self, _editor: &Editor) -> bool {
        true
    }

    fn handle_mouse(
        &self,
        cx: &mut Context,
        screen: ScreenId,
        mouse: &MouseEvent,
    ) -> Option<EventResult> {
        if matches!(mouse.kind, MouseEventKind::Drag(_)) {
            return None;
        }
        screens::with_state::<MarkdownView, _>(cx.editor, screen, |page, editor| {
            page.handle_mouse(mouse, editor);
        });
        Some(EventResult::Consumed(None))
    }

    /// The page runs its own version (or goes, for `V`), or the command runs: a command about
    /// windows or the editor with the page staying, any other on the source at the reading line,
    /// the page gone.
    fn before_keymap_command(
        &self,
        cx: &mut commands::Context,
        screen: ScreenId,
        command: &MappableCommand,
    ) -> bool {
        let Some(mut state) = cx.editor.screens.take_state(screen) else {
            return true;
        };
        let result = state
            .downcast_mut::<MarkdownView>()
            .map(|page| page.command(command, cx));
        cx.editor.screens.put_state(screen, state);
        match result {
            Some(CommandResult::Taken) => false,
            Some(CommandResult::Close) => {
                super::close(cx.editor, true);
                false
            }
            Some(CommandResult::Run) => {
                let stays = command
                    .effect()
                    .is_some_and(|effect| screens::allows(cx.editor, effect));
                if !stays {
                    // a text command: the page lends it to its source, synced to the reading line
                    cx.editor.screens.lent = Some(screen);
                }
                true
            }
            None => true,
        }
    }

    /// The page goes when the command edited the text or left normal mode, and the window shows
    /// the source.
    fn after_lent(&self, editor: &mut Editor, screen: ScreenId) {
        let stays = editor
            .screens
            .state::<MarkdownView>(screen)
            .is_some_and(|page| page.stays(editor));
        if !stays {
            super::close(editor, false);
        }
    }

    fn show_again(&self, editor: &mut Editor, screen: ScreenId) {
        let covered = editor.tree.focus;
        if let Some(page) = editor.screens.state_mut::<MarkdownView>(screen) {
            page.reopened(covered);
        }
        editor.open_screen(screen, Placement::Cover);
    }
}
