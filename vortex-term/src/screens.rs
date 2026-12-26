//! Screens, the drawing and input half (`vortex_view::screen` has the store and the windows).
//!
//! What a screen does, it says itself: a kind of screen has a [`ScreenUi`], which draws it, takes
//! its keys, pastes and mouse, and answers what the editor asks about it. This module asks the
//! focused screen, or the one under the mouse, and knows none of them. A new screen is a module
//! with its `ScreenType` and its [`ScreenUi`], and a line in `SCREENS`.
//!
//! The behaviour is a trait on a type without data, and the state stays in the screen
//! (`Screen::state`), rather than a trait on the state itself: drawing and keys need the state
//! and the whole editor, screens' store included, at the same time, so the state is taken out
//! ([`with_state`]) while it is used; an object that is out can't be asked anything, one without
//! data is always there.
//!
//! A screen draws within its window (`ScreenView::inner_area`, the window less its statusline,
//! which [`render_statusline`] draws unless the screen has its own), never over the rest of the
//! editor. Its keys come before the keymap (`handle_event`); what it leaves goes to the keymap,
//! where only the commands about windows and the editor run on a screen ([`allows`]): a text
//! command has no text to act on there.

use tui::buffer::Buffer as Surface;
use vortex_core::Position;
use vortex_view::{
    document::Mode,
    graphics::{CursorKind, Rect},
    input::{KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    keyboard::KeyCode,
    screen::{Closed, Placement, Screen, ScreenId, ScreenKind},
    tree::{Layout, ScreenView, Window},
    Document, Editor, View, ViewId,
};

use crate::commands::{self, Effect, MappableCommand};
use crate::compositor::{self, Compositor, EventResult};
use crate::keymap::Layer;

/// The screens there are.
const SCREENS: &[&dyn ScreenUi] = &[
    &crate::terminal::screen::TerminalUi,
    &crate::commands::hex::HexUi,
    &crate::ui::diff_view::screen::DiffUi,
    &crate::markdown_view::screen::PageUi,
    &crate::debug::screen::PanelUi,
    &crate::codex::kind::CodexUi,
    &crate::codex::folio::screen::FolioUi,
    &crate::archive::ArchiveUi,
    &crate::flow::FlowUi,
];

/// A key for a screen, and what was pending when it came.
#[derive(Debug, Clone, Copy)]
pub struct Key {
    pub event: KeyEvent,
    /// Nothing is pending: no key, no count, no register.
    pub idle: bool,
    /// It is the terminal's mod (see [`crate::keymap::Keymaps::is_terminal_mod`]).
    pub is_mod: bool,
}

/// What a static command does with a screen focused ([`ScreenUi::before_command`]).
#[derive(Debug, PartialEq, Eq)]
pub enum Gate {
    /// It runs, whatever the editor's modes hold: it acts on the screen.
    Run,
    /// It doesn't run: done here, or refused.
    Done,
    /// The screen has no say: the editor's modes decide.
    Pass,
}

/// How a kind of screen is drawn and driven. Every method has the behaviour most screens have,
/// but for the kind and the drawing.
pub trait ScreenUi: Sync {
    /// The kind of the screens it is for.
    fn kind(&self) -> ScreenKind;

    /// Draws the window `view` in `area`, on the background of the theme: the window less its
    /// statusline, or all of it with a status row of its own.
    fn render(
        &self,
        cx: &mut compositor::Context,
        view: &ScreenView,
        area: Rect,
        surface: &mut Surface,
        focused: bool,
    );

    /// Draws its lines shown as text (a terminal's, in normal mode): `doc`, in the text window
    /// `view` over its own. Returns whether it did; else they are drawn as any text.
    fn render_lines(
        &self,
        _editor: &Editor,
        _doc: &Document,
        _view: &View,
        _surface: &mut Surface,
    ) -> bool {
        false
    }

    /// Whether it draws its own status row, the last of its window (a page's position, a diff's
    /// hunks) instead of the statusline.
    fn own_status_row(&self) -> bool {
        false
    }

    /// Draws the last row of its window, `row`, itself, in place of the statusline: a terminal's
    /// line. Also under its lines shown as text. `mode` is the name of the sticky menu that is
    /// open, if it has one. Returns whether it did.
    fn render_line(
        &self,
        _editor: &Editor,
        _screen: ScreenId,
        _row: Rect,
        _surface: &mut Surface,
        _focused: bool,
        _mode: Option<&str>,
    ) -> bool {
        false
    }

    /// The mode its statusline shows, and the theme's scope for it.
    fn mode(&self, editor: &Editor, _screen: ScreenId) -> (&'static str, &'static str) {
        match editor.mode() {
            Mode::Select => ("SEL", "ui.statusline.select"),
            _ => ("NOR", "ui.statusline.normal"),
        }
    }

    /// What it says of itself on the right of its statusline.
    fn status(&self, _editor: &Editor, _screen: ScreenId) -> String {
        String::new()
    }

    /// The terminal's cursor while it is focused; `None` leaves it to the text window over it.
    fn cursor(&self, _editor: &Editor) -> Option<(Option<Position>, CursorKind)> {
        Some((None, CursorKind::Hidden))
    }

    /// Whether the main theme stays while it is focused, not the language's of the buffer.
    fn keeps_main_theme(&self) -> bool {
        false
    }

    /// A key while it is focused, before the keymap. `None` leaves it to the keymap.
    fn handle_key(
        &self,
        _cx: &mut compositor::Context,
        _screen: ScreenId,
        _key: Key,
    ) -> Option<EventResult> {
        None
    }

    /// The layer of the keymap its keys are in, if they can be changed ([`Layer`]): a key of it
    /// comes after [`Self::handle_key`], and before the modes and the keymap.
    fn layer(&self, _editor: &Editor) -> Option<Layer> {
        None
    }

    /// A key that its layer doesn't have: whether it stops there, or goes to the keymap.
    fn refuse(&self, _editor: &mut Editor, _key: KeyEvent) -> bool {
        false
    }

    /// Whether watch mode's and debug mode's keys come before its own: on the screens that only
    /// look, as on a text window. The others (a terminal types, the diff reviews, the debug panel
    /// is debug mode's own) keep their keys.
    fn modes_first(&self, _editor: &Editor) -> bool {
        false
    }

    /// A paste while it is focused. It is text: most screens have nowhere to put it.
    fn handle_paste(&self, _editor: &mut Editor, _text: &str) {}

    /// A mouse event over its window, which a click has focused. `None` when it has no use of it.
    fn handle_mouse(
        &self,
        _cx: &mut compositor::Context,
        _screen: ScreenId,
        _mouse: &MouseEvent,
    ) -> Option<EventResult> {
        None
    }

    /// The mouse dragged with it focused, anywhere no other screen takes it: a selection goes on
    /// outside the window it started in. Returns whether it is one.
    fn handle_drag(&self, _editor: &mut Editor, _mouse: &MouseEvent) -> bool {
        false
    }

    /// A command of the keymap while it is focused, before it runs: the screen's own version of
    /// it runs instead (`false`), or it goes on (`true`).
    fn before_keymap_command(
        &self,
        _cx: &mut commands::Context,
        _screen: ScreenId,
        _command: &MappableCommand,
    ) -> bool {
        true
    }

    /// After the commands of a key that ran on the text it covers, which it lent them
    /// (`Screens::lent`).
    fn after_lent(&self, _editor: &mut Editor, _screen: ScreenId) {}

    /// Whether a static command is its own, beside the ones about windows and the editor.
    fn takes(&self, _effect: Effect) -> bool {
        false
    }

    /// Before a static command runs with it, or a text window of its lines, focused.
    fn before_command(&self, _editor: &mut Editor, _effect: Effect) -> Gate {
        Gate::Pass
    }

    /// After a key with it, or a text window of its lines, focused.
    fn after_key(&self, _editor: &mut Editor) {}

    /// Splits its window its own way (a terminal into a new terminal) for `:hsplit` and `:vsplit`.
    /// Returns whether it did; else the split shows the text it covers.
    fn split(&self, _editor: &mut Editor, _layout: Layout) -> bool {
        false
    }

    /// The file it shows, when it isn't about the text it covers: `:w`, `:reload` and `:goto` act
    /// on it.
    fn file(&self) -> Option<&dyn ScreenFile> {
        None
    }

    /// The file or the folder under its cursor: the commands that show the buffer's file elsewhere
    /// (in the file tree, its history) show that one.
    fn place(&self, _editor: &Editor, _screen: ScreenId) -> Option<std::path::PathBuf> {
        None
    }

    /// `ga` in it: goes to its own last place, if it keeps places and there is one.
    fn step_back(&self, _editor: &mut Editor, _screen: ScreenId) -> bool {
        false
    }

    /// Whether history keeps the closed `screen` to show it again, lightened here of what only an
    /// open one needs.
    fn keep(&self, _screen: &mut Screen) -> bool {
        true
    }

    /// Shows `screen`, which history kept, over the focused text window again.
    fn show_again(&self, editor: &mut Editor, screen: ScreenId) {
        editor.open_screen(screen, Placement::Cover);
    }

    /// How the history picker names one called `name`.
    fn history_name(&self, name: &str) -> String {
        name.to_string()
    }
}

/// The file a screen shows and writes itself ([`ScreenUi::file`]).
pub trait ScreenFile {
    /// `:w`, `:w!` (`force`), with the path given to it.
    fn write(
        &self,
        editor: &mut Editor,
        screen: ScreenId,
        path: Option<&str>,
        force: bool,
    ) -> anyhow::Result<()>;

    /// `:wa`: `screen` has changes that aren't written.
    fn write_with_all(
        &self,
        editor: &mut Editor,
        screen: ScreenId,
        force: bool,
    ) -> anyhow::Result<()>;

    /// `:reload`.
    fn reload(&self, editor: &mut Editor) -> anyhow::Result<()>;

    /// `:goto`, with the place given to it.
    fn goto(&self, editor: &mut Editor, place: &str) -> anyhow::Result<()>;

    /// Whether `command` alone on the command line is a place in it, as a line's number is one in
    /// a text.
    fn is_place(&self, command: &str) -> bool;
}

/// The [`ScreenUi`]s of an editor.
#[derive(Default)]
struct Registered(Vec<&'static dyn ScreenUi>);

/// Registers the screens there are.
pub fn register_all(editor: &mut Editor) {
    for &ui in SCREENS {
        register(editor, ui);
    }
}

/// Registers a kind of screen: `editor` can show it from now on.
pub fn register(editor: &mut Editor, ui: &'static dyn ScreenUi) {
    editor.extensions.get_or_default::<Registered>().0.push(ui);
}

/// The [`ScreenUi`] of `kind`.
pub fn ui(editor: &Editor, kind: ScreenKind) -> Option<&'static dyn ScreenUi> {
    let registered = editor.extensions.get::<Registered>()?;
    registered.0.iter().copied().find(|ui| ui.kind() == kind)
}

/// The [`ScreenUi`] of the open screen `screen`.
fn ui_of(editor: &Editor, screen: ScreenId) -> Option<&'static dyn ScreenUi> {
    ui(editor, editor.screens.kind(screen)?)
}

/// The screen the focused window shows.
fn focused_window(editor: &Editor) -> Option<(ScreenId, &'static dyn ScreenUi)> {
    let screen = editor.tree.focused_screen()?;
    Some((screen, ui_of(editor, screen)?))
}

/// The focused screen: the one the focused window shows, or whose lines it shows as text (a
/// terminal's, in normal mode).
fn focused(editor: &Editor) -> Option<(ScreenId, &'static dyn ScreenUi)> {
    let screen = editor.tree.focused_screen().or_else(|| {
        let view = editor.tree.try_get(editor.tree.focus)?;
        editor.document(view.doc)?.lines_of()
    })?;
    Some((screen, ui_of(editor, screen)?))
}

/// Whether a screen has the focus, or a text window of its lines.
pub fn is_focused(editor: &Editor) -> bool {
    focused(editor).is_some()
}

/// Draws the screen's window `view` (its screen and its statusline), within its area.
pub fn render(
    cx: &mut compositor::Context,
    view: &ScreenView,
    surface: &mut Surface,
    focused: bool,
) {
    let Some(ui) = ui_of(cx.editor, view.screen) else {
        return;
    };
    let area = if ui.own_status_row() {
        view.area
    } else {
        view.inner_area()
    };
    surface.set_style(area, cx.editor.theme.get("ui.background"));
    ui.render(cx, view, area, surface, focused);
    if !ui.own_status_row() {
        render_statusline(cx.editor, view, surface, focused);
    }
}

/// Draws `doc` in the text window `view` when it is the lines of a screen that draws them itself
/// ([`ScreenUi::render_lines`]). Returns whether it did.
pub fn render_lines(editor: &Editor, doc: &Document, view: &View, surface: &mut Surface) -> bool {
    doc.lines_of()
        .and_then(|screen| ui_of(editor, screen))
        .is_some_and(|ui| ui.render_lines(editor, doc, view, surface))
}

/// Draws the last row of a text window that shows a screen's lines, `row`, when the screen draws
/// it itself ([`ScreenUi::render_line`]). Returns whether it did.
pub fn render_line(
    editor: &Editor,
    doc: &Document,
    row: Rect,
    surface: &mut Surface,
    focused: bool,
    mode: Option<&str>,
) -> bool {
    let Some(screen) = doc.lines_of() else {
        return false;
    };
    ui_of(editor, screen)
        .is_some_and(|ui| ui.render_line(editor, screen, row, surface, focused, mode))
}

/// Runs `f` on the state of `screen`, a `T`, with the editor at hand (the state is out of the
/// editor meanwhile). `None` when the screen is gone or isn't a `T`.
pub fn with_state<T: 'static, R>(
    editor: &mut Editor,
    screen: ScreenId,
    f: impl FnOnce(&mut T, &mut Editor) -> R,
) -> Option<R> {
    let mut state = editor.screens.take_state(screen)?;
    let result = state.downcast_mut::<T>().map(|state| f(state, editor));
    editor.screens.put_state(screen, state);
    result
}

/// Runs `f` on the state of `screen`, a `T`, with a command context made of `cx`: a screen's keys
/// that act as commands do. Gives back what it pushed for the compositor as one callback.
pub fn with_commands_on<T: 'static, R>(
    cx: &mut compositor::Context,
    screen: ScreenId,
    f: impl FnOnce(&mut T, &mut commands::Context) -> R,
) -> Option<(R, Option<compositor::Callback>)> {
    let mut state = cx.editor.screens.take_state(screen)?;
    let (result, callback) = with_commands(cx, |ccx| {
        state.downcast_mut::<T>().map(|state| f(state, ccx))
    });
    cx.editor.screens.put_state(screen, state);
    Some((result?, callback))
}

/// `Esc` on a screen (once its own modal layers took theirs), or its own way out: the window
/// shows what the screen covered, or closes when it covered nothing (the scratch terminal and
/// the debug panel are only hidden). A screen that covered a text window is kept in that
/// window's history, so that `ga` shows it again, lightened of what only an open screen needs
/// (a diff's watch of the working tree).
pub fn close(editor: &mut Editor, view: ViewId) {
    if let Some((shown, screen)) = leave(editor, view) {
        editor.record_closed_screen(shown, screen);
    }
}

/// Closes the screen of window `view` without recording it: the text window it uncovered and
/// the screen, when history is to keep it (lightened). A window of its own hides or goes.
pub fn leave(editor: &mut Editor, view: ViewId) -> Option<(ViewId, Screen)> {
    let Closed::Uncovered(shown, mut screen) = editor.close_screen_window(view) else {
        return None;
    };
    let kept = editor.tree.try_get(shown).is_some()
        && ui(editor, screen.kind).is_some_and(|ui| ui.keep(&mut screen));
    kept.then_some((shown, screen))
}

/// Shows again, over the focused text window, a screen that history kept: on its buffer, if it
/// has one (a page's source), which the window shows first. Returns whether it could.
pub fn reopen(editor: &mut Editor, screen: Screen) -> bool {
    let Some(ui) = ui(editor, screen.kind) else {
        return false;
    };
    if let Some(source) = screen.source {
        if editor.document(source).is_none() {
            return false;
        }
        let shows = editor
            .tree
            .try_get(editor.tree.focus)
            .is_some_and(|view| view.doc == source);
        if !shows {
            editor.without_history(|editor| {
                editor.switch(source, vortex_view::editor::Action::Replace)
            });
        }
    }
    let screen = editor.add_screen(screen);
    ui.show_again(editor, screen);
    true
}

/// `ga` with a screen focused: goes to its own last place. Returns whether it had one.
pub fn step_back(editor: &mut Editor) -> bool {
    focused_window(editor).is_some_and(|(screen, ui)| ui.step_back(editor, screen))
}

/// How the history picker names the screen `name` of `kind`.
pub fn history_name(editor: &Editor, kind: ScreenKind, name: &str) -> String {
    match ui(editor, kind) {
        Some(ui) => ui.history_name(name),
        None => name.to_string(),
    }
}

/// Runs `f` with a command context made of `cx`, and gives back what it pushed for the
/// compositor as one callback.
pub fn with_commands<R>(
    cx: &mut compositor::Context,
    f: impl FnOnce(&mut commands::Context) -> R,
) -> (R, Option<compositor::Callback>) {
    let mut ccx = commands::Context {
        editor: cx.editor,
        count: None,
        register: None,
        callback: Vec::new(),
        on_next_key_callback: None,
        jobs: cx.jobs,
    };
    let result = f(&mut ccx);
    let callbacks = std::mem::take(&mut ccx.callback);
    let callback: Option<compositor::Callback> = (!callbacks.is_empty()).then(|| {
        Box::new(
            move |compositor: &mut Compositor, cx: &mut compositor::Context| {
                for callback in callbacks {
                    callback(compositor, cx)
                }
            },
        ) as compositor::Callback
    });
    (result, callback)
}

/// The statusline of a screen's window: the mode the screen is in, its name, and what the screen
/// says of itself on the right (a diff's hunk, the hex view's offset).
pub fn render_statusline(editor: &Editor, view: &ScreenView, surface: &mut Surface, focused: bool) {
    let Some(screen) = editor.screens.get(view.screen) else {
        return;
    };
    let Some(ui) = ui(editor, screen.kind) else {
        return;
    };
    let area = Rect::new(
        view.area.x,
        view.area.bottom().saturating_sub(1),
        view.area.width,
        1.min(view.area.height),
    );
    if area.height == 0 || ui.render_line(editor, view.screen, area, surface, focused, None) {
        return;
    }
    let theme = &editor.theme;
    let base = if focused {
        theme.get("ui.statusline")
    } else {
        theme.get("ui.statusline.inactive")
    };
    surface.set_style(area, base);
    let mut x = area.x;
    if focused {
        let (label, scope) = ui.mode(editor, view.screen);
        let style = base.patch(theme.get(scope));
        let text = format!(" {label} ");
        surface.set_stringn(x, area.y, &text, area.width as usize, style);
        x += text.len() as u16;
    }
    let modified = screen.kind.is_modified(screen);
    let name = format!(" {}{}", screen.name, if modified { " [+]" } else { "" });
    let right = ui.status(editor, view.screen);
    let room = area.right().saturating_sub(x) as usize;
    surface.set_stringn(x, area.y, &name, room, base);
    if !right.is_empty() {
        let width = right.chars().count() as u16 + 1;
        if area.width > width + (x - area.x) + name.len() as u16 {
            surface.set_stringn(area.right() - width, area.y, &right, width as usize, base);
        }
    }
}

/// The cursor of the focused screen, if the focus is on one (or on a terminal's lines).
pub fn cursor(editor: &Editor) -> Option<(Option<Position>, CursorKind)> {
    focused(editor)?.1.cursor(editor)
}

/// Whether the main theme stays with the focus where it is, not the language's of the buffer.
pub fn keeps_main_theme(editor: &Editor) -> bool {
    focused_window(editor).is_some_and(|(_, ui)| ui.keeps_main_theme())
}

/// A key for the focused screen (or a terminal's lines), before the keymap. `None` when the
/// screen leaves it to the keymap.
pub fn handle_key(cx: &mut compositor::Context, key: Key) -> Option<EventResult> {
    let (screen, ui) = focused(cx.editor)?;
    ui.handle_key(cx, screen, key)
}

/// The layer of the keymap that the focused screen's keys are in ([`ScreenUi::layer`]).
pub fn layer(editor: &Editor) -> Option<Layer> {
    focused_window(editor)?.1.layer(editor)
}

/// A key that the layer of the focused screen doesn't have: whether it stops there.
pub fn refuse(editor: &mut Editor, key: KeyEvent) -> bool {
    focused_window(editor).is_some_and(|(_, ui)| ui.refuse(editor, key))
}

/// Whether watch mode's and debug mode's keys come before the focused screen's own
/// ([`ScreenUi::modes_first`]). `Esc` is never the modes' first: it closes the screen, and the
/// next one leaves the mode (a mode and its screen stay atomic).
pub fn modes_first(editor: &Editor, key: KeyEvent) -> bool {
    key.code != KeyCode::Esc && focused_window(editor).is_some_and(|(_, ui)| ui.modes_first(editor))
}

/// A paste with a screen focused, which has it.
pub fn handle_paste(editor: &mut Editor, text: &str) {
    if let Some((_, ui)) = focused(editor) {
        ui.handle_paste(editor, text);
    }
}

/// A mouse event over a screen's window: a click focuses the window, then the screen has it. A
/// drag that it leaves goes on in the focused screen, where it started. `None` when it isn't a
/// screen's.
pub fn handle_mouse(cx: &mut compositor::Context, mouse: &MouseEvent) -> Option<EventResult> {
    let editor = &mut *cx.editor;
    let over = |area: Rect| {
        mouse.column >= area.x
            && mouse.column < area.right()
            && mouse.row >= area.y
            && mouse.row < area.bottom()
    };
    let under = editor.tree.windows().find_map(|(window, _)| match window {
        Window::Screen(view) if over(view.area) => Some((view.id, view.screen)),
        _ => None,
    });
    if let Some((view, screen)) = under {
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) && editor.tree.focus != view {
            editor.focus(view);
        }
        if let Some(ui) = ui_of(editor, screen) {
            if let Some(result) = ui.handle_mouse(cx, screen, mouse) {
                return Some(result);
            }
        }
    }
    if mouse.kind == MouseEventKind::Drag(MouseButton::Left) {
        if let Some((_, ui)) = focused_window(cx.editor) {
            if ui.handle_drag(cx.editor, mouse) {
                return Some(EventResult::Consumed(None));
            }
        }
    }
    under.map(|_| EventResult::Consumed(None))
}

/// Before a command of the keymap runs: whether it is to run. The focused screen may run its own
/// version of it instead ([`ScreenUi::before_keymap_command`]).
pub fn before_keymap_command(cx: &mut commands::Context, command: &MappableCommand) -> bool {
    match focused_window(cx.editor) {
        Some((screen, ui)) => ui.before_keymap_command(cx, screen, command),
        None => true,
    }
}

/// After the commands of a key: a screen that lent one to the text it covers has a look at what
/// it did ([`ScreenUi::after_lent`]).
pub fn after_keymap_commands(editor: &mut Editor) {
    let Some(lent) = editor.screens.lent.take() else {
        return;
    };
    match focused_window(editor) {
        Some((screen, ui)) if screen == lent => ui.after_lent(editor, screen),
        _ => {}
    }
}

/// Whether a static command may run with the focus where it is: anything on a text window; on a
/// screen's window, the screen's own (a terminal's, which may walk its lines) and the commands
/// about windows and the editor, not the ones about text, which it has none of.
pub fn allows(editor: &Editor, effect: Effect) -> bool {
    let Some(screen) = editor.tree.focused_screen() else {
        return true;
    };
    editor.screens.lent == Some(screen)
        || ui_of(editor, screen).is_some_and(|ui| ui.takes(effect))
        || effect.acts_on_windows()
}

/// Before a static command runs: whether it acts on the focused screen itself (then the editor's
/// modes don't hold it), is done or refused there, or is left to the rest.
pub fn before_command(editor: &mut Editor, effect: Effect) -> Gate {
    match focused(editor) {
        Some((_, ui)) => ui.before_command(editor, effect),
        None => Gate::Pass,
    }
}

/// After a key went through the keymap with a screen focused.
pub fn after_key(editor: &mut Editor) {
    if let Some((_, ui)) = focused(editor) {
        ui.after_key(editor);
    }
}

/// Splits the focused screen's window its own way, if it has one ([`ScreenUi::split`]).
pub fn split(editor: &mut Editor, layout: Layout) -> bool {
    focused(editor).is_some_and(|(_, ui)| ui.split(editor, layout))
}

/// The file the focused screen shows and writes itself, if it does ([`ScreenUi::file`]).
pub fn file(editor: &Editor) -> Option<(ScreenId, &'static dyn ScreenFile)> {
    let (screen, ui) = focused_window(editor)?;
    Some((screen, ui.file()?))
}

/// The file or the folder under the focused screen's cursor ([`ScreenUi::place`]).
pub fn place(editor: &Editor) -> Option<std::path::PathBuf> {
    let (screen, ui) = focused_window(editor)?;
    ui.place(editor, screen)
}

/// The file the open screen `screen` shows and writes itself.
pub fn file_of(editor: &Editor, screen: ScreenId) -> Option<&'static dyn ScreenFile> {
    ui_of(editor, screen)?.file()
}

/// The focused screen's name, if it has changes that aren't written.
pub fn unwritten(editor: &Editor) -> Option<String> {
    let screen = editor.focused_screen()?;
    screen.kind.is_modified(screen).then(|| screen.name.clone())
}
