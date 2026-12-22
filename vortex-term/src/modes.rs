//! The modes over the editor's own, watch mode and debug mode: which one is on, and what they
//! have in common.
//!
//! A mode stays on until it is left, one at a time. It is an [`EditorMode`]: its keys come before
//! the keymap, its bar is drawn above the message line, it holds the commands that would edit,
//! and it says whether you look around in it. The core asks the mode that is on, and knows none
//! of them: a new one is a module with its `EditorMode`, a [`Layer`] for its keys and a line in
//! [`MODES`].
//!
//! A mode and its screen are atomic: everything a mode changes (its keys, the bar, the cursor
//! drawn as in select mode while looking around, the background, a focused debug panel) is read
//! from whether the mode is on, and leaving a mode, however it is left (`Esc`, its command, the
//! other mode starting), goes through [`restore_editing`], which gives plain editing back where
//! the mode was showing.

use std::path::PathBuf;

use tui::buffer::Buffer as Surface;
use vortex_view::{
    document::Mode as EditMode,
    graphics::{Color, Rect, Style},
    input::MouseEventKind,
    Editor, Theme,
};

use crate::{
    commands::{effect::InMode, Effect},
    keymap::{Layer, ReverseKeymap},
    ui::modebar::Bar,
};

/// The modes there are, in the order they are asked.
pub const MODES: [Mode; 2] = [crate::watch::MODE, crate::debug::mode::MODE];

/// Until when a mode holds a command (see [`Effect`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// Not at all.
    Never,
    /// While the mode follows: until you look around.
    WhileFollowing,
    /// Until the mode ends.
    UntilItEnds,
}

/// What sets a breakpoint, or whatever a mode's click in the gutter does, on a line of a file.
pub type GutterClick = fn(&mut Editor, PathBuf, usize);

/// How a mode behaves. Its state is the editor's.
pub trait EditorMode: Sync {
    fn is_on(&self, editor: &Editor) -> bool;

    /// Leaves it, as `Esc` does. What it is about (a session) goes on.
    fn leave(&self, editor: &mut Editor);

    /// The layer of the keymap its keys are in.
    fn layer(&self) -> Layer;

    /// Whether its keys come first with the focus where it is.
    fn has_keys(&self, _editor: &Editor) -> bool {
        true
    }

    /// The rows its bar takes.
    fn bar_rows(&self) -> u16;

    /// Its bar, `width` columns wide, with its keys as they are bound.
    fn bar(&self, editor: &Editor, keys: &ReverseKeymap, width: u16) -> Option<Bar>;

    /// A click on a cell of its bar that has a spot.
    fn click_bar(&self, _editor: &mut Editor, _spot: u64) {}

    /// Whether you look around in it: the cursor is your own, drawn as in select mode.
    fn looks_around(&self, editor: &Editor) -> bool;

    /// Before a static command runs, the mode on or not: `false` when it doesn't run.
    fn before_command(&self, editor: &mut Editor, effect: Effect) -> bool;

    /// Before a typed command runs, with what it says it does to the mode that is on.
    fn before_typed(&self, _editor: &mut Editor, _in_mode: InMode) {}

    /// Before the mouse acts on a text window, the mode on or not: `false` when it does nothing.
    fn before_mouse(&self, _editor: &mut Editor, _kind: MouseEventKind) -> bool {
        true
    }

    /// Plain editing is back, whichever mode was left: what this one still showed in the text
    /// goes.
    fn editing_restored(&self, _editor: &mut Editor) {}

    /// What a click in the gutter does while it is on, if anything.
    fn gutter_click(&self) -> Option<GutterClick> {
        None
    }
}

/// A mode. Two are the same when their keys are in the same layer.
#[derive(Clone, Copy)]
pub struct Mode(&'static dyn EditorMode);

impl Mode {
    pub const fn of(mode: &'static dyn EditorMode) -> Self {
        Self(mode)
    }
}

impl std::ops::Deref for Mode {
    type Target = dyn EditorMode;

    fn deref(&self) -> &Self::Target {
        self.0
    }
}

impl PartialEq for Mode {
    fn eq(&self, other: &Self) -> bool {
        self.layer() == other.layer()
    }
}

impl std::fmt::Debug for Mode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Mode").field(&self.layer().name()).finish()
    }
}

/// The mode that is on, if any: one at a time.
pub fn current(editor: &Editor) -> Option<Mode> {
    MODES.into_iter().find(|mode| mode.is_on(editor))
}

/// Leaves the mode that is on, if any. A mode about to start calls it: one at a time.
pub fn leave(editor: &mut Editor) {
    if let Some(mode) = current(editor) {
        mode.leave(editor);
    }
}

/// Whether you look around in the mode that is on.
pub fn looking_around(editor: &Editor) -> bool {
    current(editor).is_some_and(|mode| mode.looks_around(editor))
}

/// Before a static command runs: `false` when a mode holds it (its bar says why).
pub fn before_command(editor: &mut Editor, effect: Effect) -> bool {
    MODES
        .into_iter()
        .all(|mode| mode.before_command(editor, effect))
}

/// Before a typed command runs.
pub fn before_typed(editor: &mut Editor, in_mode: InMode) {
    if let Some(mode) = current(editor) {
        mode.before_typed(editor, in_mode);
    }
}

/// Before the mouse acts on a text window: `false` when a mode holds it.
pub fn before_mouse(editor: &mut Editor, kind: MouseEventKind) -> bool {
    MODES
        .into_iter()
        .all(|mode| mode.before_mouse(editor, kind))
}

/// Plain editing, once a mode was left: normal mode, the keys and the cursor of the buffer (a
/// focused debug panel gives them back), on the file and the line the mode was showing (the
/// focused view, where the mode left the cursor). Called by every way out of a mode.
pub fn restore_editing(editor: &mut Editor) {
    if current(editor).is_some() {
        return;
    }
    if editor.mode() != EditMode::Normal {
        editor.mode = EditMode::Normal;
    }
    editor.unfocus_debug_panel();
    for mode in MODES {
        mode.editing_restored(editor);
    }
}

/// The background of a mode's screen, over the views while a mode is on, so that it doesn't look
/// like a buffer being edited: `ui.background.mode`, else the popups' background.
pub fn screen_style(theme: &Theme) -> Style {
    let background = |style: Style| Style {
        bg: style.bg,
        ..Style::default()
    };
    theme
        .try_get_exact("ui.background.mode")
        .map(background)
        .filter(|style| style.bg.is_some())
        .unwrap_or_else(|| background(theme.get("ui.popup")))
}

/// Paints a mode's screen over `area` (the views): the cells with the plain background
/// (`ui.background`'s, or none) take [`screen_style`]'s; the rest keep theirs.
pub fn paint_screen(theme: &Theme, area: Rect, surface: &mut Surface) {
    let Some(screen) = screen_style(theme).bg else {
        return;
    };
    let plain = theme.get("ui.background").bg.unwrap_or(Color::Reset);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(cell) = surface.get_mut(x, y) {
                if cell.bg == plain || cell.bg == Color::Reset {
                    cell.bg = screen;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vortex_view::graphics::Color;

    fn theme(toml: &str) -> Theme {
        Theme::from(toml::from_str::<toml::Value>(toml).unwrap())
    }

    #[test]
    fn the_screen_has_the_background_of_its_scope() {
        let theme = theme(
            r##"
"ui.background.mode" = { bg = "#112233" }
"ui.popup" = { bg = "#445566" }
"##,
        );
        assert_eq!(screen_style(&theme).bg, Some(Color::Rgb(0x11, 0x22, 0x33)));
    }

    #[test]
    fn the_screen_falls_back_to_the_popup_background() {
        let theme = theme(r##""ui.popup" = { bg = "#445566" }"##);
        assert_eq!(screen_style(&theme).bg, Some(Color::Rgb(0x44, 0x55, 0x66)));
        // a scope without a background is no screen either
        let theme = self::tests::theme(
            r##"
"ui.background.mode" = { fg = "#ffffff" }
"ui.popup" = { bg = "#445566" }
"##,
        );
        assert_eq!(screen_style(&theme).bg, Some(Color::Rgb(0x44, 0x55, 0x66)));
    }

    #[test]
    fn the_screen_style_is_only_a_background() {
        let theme = theme(
            r##"
"ui.background.mode" = { fg = "#ffffff", bg = "#112233", modifiers = ["bold"] }
"##,
        );
        let style = screen_style(&theme);
        assert_eq!(style.fg, None);
        assert!(style.add_modifier.is_empty());
    }

    #[test]
    fn without_a_scope_or_popup_background_the_screen_has_none() {
        assert_eq!(
            screen_style(&theme(r##""ui.text" = { fg = "#ffffff" }"##)).bg,
            None
        );
    }
}
