use crate::events::{AfterWindows, BeforeWindows, FocusMoved, TerminalFocusGained};
use crate::{
    commands::{self, OnKeyCallback, OnKeyCallbackKind},
    compositor::{Component, Context, Event, EventResult},
    key,
    keymap::Keymaps,
    ui::{statusline, Completion, ProgressSpinners},
};

use std::mem::take;
use vortex_core::{unicode::width::UnicodeWidthStr, Change, Position, Range};
use vortex_view::{
    document::Mode,
    graphics::{CursorKind, Modifier, Rect},
    input::KeyEvent,
    keyboard::{KeyCode, KeyModifiers},
    DocumentId, Editor, ViewId,
};

use tui::buffer::Buffer as Surface;

pub(crate) mod glide;
use keys::ScreenKey;

mod highlights;
mod keys;
mod mouse;
mod render;

pub struct EditorView {
    pub keymaps: Keymaps,
    on_next_key: Option<(OnKeyCallback, OnKeyCallbackKind)>,
    pseudo_pending: Vec<KeyEvent>,
    pub(crate) last_insert: (commands::MappableCommand, Vec<InsertEvent>),
    pub(crate) completion: Option<Completion>,
    spinners: ProgressSpinners,
    /// Tracks if the terminal window is focused by reaction to terminal focus events
    terminal_focused: bool,
    /// The glitch over the ghost text of error diagnostics (`glitch-diagnostics` in the theme's
    /// `[effects]`), and the cells of that ghost text in the frame being drawn.
    diagnostic_glitch: crate::ui::glitch::Slot,
    diagnostic_cells: std::cell::RefCell<Vec<(u16, u16)>>,
    /// The mode bar as last drawn, for clicks on its badges.
    modebar: Option<crate::ui::modebar::Drawn>,
    /// The text window and its buffer that had the focus last, as of the last frame.
    focused: Option<(ViewId, DocumentId)>,
    /// Where the statuslines drew the elements a click acts on, in the last frame.
    status_spots: std::cell::RefCell<Vec<statusline::Spot>>,
    /// The range a mouse press made in select mode, to tell a click from a drag on release.
    mouse_down_range: Option<Range>,
}

#[derive(Debug, Clone)]
pub enum InsertEvent {
    Key(KeyEvent),
    CompletionApply {
        trigger_offset: usize,
        changes: Vec<Change>,
    },
    TriggerCompletion,
    RequestCompletion,
}

impl EditorView {
    /// Whether the next key is the argument of a command that is waiting for a character (after
    /// `f`, `r`, `"`, `mi`, insert mode `<C-r>`, ...) rather than a key of its own.
    pub(crate) fn awaits_char(&self) -> bool {
        self.on_next_key.is_some()
    }

    pub fn new(keymaps: Keymaps) -> Self {
        Self {
            keymaps,
            on_next_key: None,
            pseudo_pending: Vec::new(),
            last_insert: (commands::MappableCommand::normal_mode, Vec::new()),
            completion: None,
            spinners: ProgressSpinners::default(),
            terminal_focused: true,
            diagnostic_glitch: Default::default(),
            diagnostic_cells: Default::default(),
            focused: None,
            status_spots: Default::default(),
            modebar: None,
            mouse_down_range: None,
        }
    }

    pub fn spinners_mut(&mut self) -> &mut ProgressSpinners {
        &mut self.spinners
    }
}

/// Whether the focused doc's workspace is in restricted mode and running `trust` would
/// change something visible at the workspace level.
fn workspace_trust_indicator_visible(editor: &Editor) -> bool {
    if editor.workspace_trust.implicit_level()
        == vortex_loader::workspace_trust::ImplicitTrustLevel::Insecure
    {
        return false;
    }
    let (_, doc) = vortex_view::current_ref!(editor);
    editor
        .workspace_trust
        .restricted_for_doc(doc.workspace_root(), doc.servers_to_load())
}

impl Component for EditorView {
    fn handle_event(
        &mut self,
        event: &Event,
        context: &mut crate::compositor::Context,
    ) -> EventResult {
        let mut cx = commands::Context {
            editor: context.editor,
            count: None,
            register: None,
            callback: Vec::new(),
            on_next_key_callback: None,
            jobs: context.jobs,
        };

        match event {
            Event::Paste(text) if crate::screens::is_focused(cx.editor) => {
                // a screen takes the paste: a terminal types it, the others have no text to put it
                // in
                crate::screens::handle_paste(cx.editor, text);
                EventResult::Consumed(None)
            }
            Event::Paste(contents) => {
                self.handle_non_key_input(&mut cx);
                cx.count = cx.editor.count;
                commands::paste_bracketed_value(&mut cx, contents.clone());
                cx.editor.count = None;

                let config = cx.editor.config();
                let mode = cx.editor.mode();
                let (view, doc) = current!(cx.editor);
                view.ensure_cursor_in_view(doc, config.scrolloff);

                // Store a history state if not in insert mode. Otherwise wait till we exit insert
                // to include any edits to the paste in the history state.
                if mode != Mode::Insert {
                    doc.append_changes_to_history(view);
                }

                EventResult::Consumed(None)
            }
            Event::Resize(_width, _height) => {
                // Ignore this event, we handle resizing just before rendering to screen.
                // Handling it here but not re-rendering will cause flashing
                EventResult::Consumed(None)
            }
            Event::Key(mut key) => {
                cx.editor.reset_idle_timer();
                canonicalize_key(&mut key);

                // clear status
                cx.editor.clear_status();

                // a screen (a terminal) takes its keys first: in insert mode all of them (the mod
                // enters normal mode), in normal mode Esc (back to insert)
                let idle = self.keymaps.pending().is_empty()
                    && self.keymaps.sticky().is_none()
                    && self.pseudo_pending.is_empty()
                    && self.on_next_key.is_none()
                    && cx.editor.count.is_none()
                    && cx.editor.selected_register.is_none();
                // a command begins with this key: a paste from the literal register replaces the
                // keys recorded since with its text
                if idle && cx.editor.macros.replaying.is_empty() {
                    if let Some(recording) = &mut cx.editor.macros.recording {
                        recording.command_starts();
                    }
                }
                // watch mode's and debug mode's keys come before the hex view's and a page's own
                // (stepping while looking at memory); a terminal, the diff and the debug panel
                // keep theirs
                let mode_first = crate::screens::modes_first(cx.editor, key)
                    && self.layer_key(key, &mut cx).is_some();
                if !mode_first {
                    let mut ccx = Context {
                        editor: cx.editor,
                        jobs: cx.jobs,
                        scroll: None,
                    };
                    if crate::screens::is_focused(ccx.editor) {
                        let key = crate::screens::Key {
                            event: key,
                            idle,
                            is_mod: self.keymaps.is_terminal_mod(key),
                        };
                        if let Some(result) = crate::screens::handle_key(&mut ccx, key) {
                            return result;
                        }
                    }
                }

                // the keys of a screen, then of watch mode and debug mode come first while they are
                // on
                let layer_handled = mode_first
                    || match self.screen_layer(key, cx.editor) {
                        ScreenKey::Its => false,
                        ScreenKey::Refused => true,
                        ScreenKey::None => self.layer_key(key, &mut cx).is_some(),
                    };

                let mode = cx.editor.mode();

                if !layer_handled
                    && !self.on_next_key(OnKeyCallbackKind::PseudoPending, &mut cx, key)
                {
                    match mode {
                        Mode::Insert => {
                            // let completion swallow the event if necessary
                            let mut consumed = false;
                            if let Some(completion) = &mut self.completion {
                                let res = {
                                    // use a fake context here
                                    let mut cx = Context {
                                        editor: cx.editor,
                                        jobs: cx.jobs,
                                        scroll: None,
                                    };

                                    if let EventResult::Consumed(callback) =
                                        completion.handle_event(event, &mut cx)
                                    {
                                        consumed = true;
                                        Some(callback)
                                    } else if let EventResult::Consumed(callback) =
                                        completion.handle_event(&Event::Key(key!(Enter)), &mut cx)
                                    {
                                        Some(callback)
                                    } else {
                                        None
                                    }
                                };

                                if let Some(callback) = res {
                                    if callback.is_some() {
                                        // assume close_fn
                                        if let Some(cb) = self.clear_completion(cx.editor) {
                                            if consumed {
                                                cx.on_next_key_callback =
                                                    Some((cb, OnKeyCallbackKind::Fallback))
                                            } else {
                                                self.on_next_key =
                                                    Some((cb, OnKeyCallbackKind::Fallback));
                                            }
                                        }
                                    }
                                }
                            }

                            // if completion didn't take the event, we pass it onto commands
                            if !consumed {
                                self.insert_mode(&mut cx, key);

                                // record last_insert key
                                self.last_insert.1.push(InsertEvent::Key(key));
                            }
                        }
                        mode => self.command_mode(mode, &mut cx, key),
                    }
                }

                // a command that entered insert mode in a terminal types again
                crate::screens::after_key(cx.editor);

                self.on_next_key = cx.on_next_key_callback.take();
                match self.on_next_key {
                    Some((_, OnKeyCallbackKind::PseudoPending)) => self.pseudo_pending.push(key),
                    _ => self.pseudo_pending.clear(),
                }

                // appease borrowck
                let callbacks = take(&mut cx.callback);

                // if the command consumed the last view, skip the render.
                // on the next loop cycle the Application will then terminate.
                if cx.editor.should_close() {
                    return EventResult::Ignored(None);
                }

                let config = cx.editor.config();
                let mode = cx.editor.mode();
                let (view, doc) = current!(cx.editor);

                view.ensure_cursor_in_view(doc, config.scrolloff);

                // Store a history state if not in insert mode. This also takes care of
                // committing changes when leaving insert mode.
                if mode != Mode::Insert {
                    doc.append_changes_to_history(view);
                }
                let callback = if callbacks.is_empty() {
                    None
                } else {
                    let callback: crate::compositor::Callback = Box::new(move |compositor, cx| {
                        for callback in callbacks {
                            callback(compositor, cx)
                        }
                    });
                    Some(callback)
                };

                EventResult::Consumed(callback)
            }

            Event::Mouse(event) => {
                let held = glide::hold(cx.editor, event);
                let result = self.handle_mouse_event(event, &mut cx);
                if let Some(held) = held {
                    glide::release(cx.editor, held);
                }
                result
            }
            Event::IdleTimeout => self.handle_idle_timeout(&mut cx),
            Event::FocusGained => {
                self.terminal_focused = true;
                vortex_event::dispatch(TerminalFocusGained {
                    editor: context.editor,
                });
                EventResult::Consumed(None)
            }
            Event::FocusLost => {
                if context.editor.config().auto_save.focus_lost {
                    let options = commands::WriteAllOptions {
                        force: false,
                        write_scratch: false,
                        auto_format: false,
                        code_actions: false,
                    };
                    if let Err(e) = commands::typed::write_all_impl(context, options) {
                        context.editor.set_error(format!("{}", e));
                    }
                }
                self.terminal_focused = false;
                EventResult::Consumed(None)
            }
        }
    }

    fn render(&mut self, area: Rect, surface: &mut Surface, cx: &mut Context) {
        // clear with background color
        surface.set_style(area, cx.editor.theme.get("ui.background"));
        let config = cx.editor.config();

        // check if bufferline should be rendered
        use vortex_view::editor::BufferLine;
        let use_bufferline = match config.bufferline {
            BufferLine::Always => true,
            BufferLine::Multiple if cx.editor.documents.len() > 1 => true,
            _ => false,
        };

        // -1 for commandline and -1 for bufferline
        let mut editor_area = area.clip_bottom(1);
        if use_bufferline {
            editor_area = editor_area.clip_top(1);
        }

        // (before the mode bar: it says what is and isn't in the windows)
        vortex_event::dispatch(BeforeWindows { editor: cx.editor });

        // the mode bar above the message line, below everything else
        let modebar = crate::ui::modebar::current(cx.editor, &self.keymaps, editor_area.width);
        let modebar_area = modebar.as_ref().map(|bar| {
            let height = bar.height().min(editor_area.height.saturating_sub(1));
            let area = Rect::new(
                editor_area.x,
                editor_area.bottom().saturating_sub(height),
                editor_area.width,
                height,
            );
            editor_area = editor_area.clip_bottom(height);
            area
        });

        let rough = crate::debug::rough::height(cx.editor, editor_area).min(editor_area.height.saturating_sub(3));
        let rough_area = Rect::new(editor_area.x, editor_area.bottom() - rough, editor_area.width, rough);
        editor_area = editor_area.clip_bottom(rough);

        // if the terminal size suddenly changed, we need to trigger a resize
        cx.editor.resize(editor_area);

        if use_bufferline {
            Self::render_bufferline(cx.editor, area.with_height(1), surface);
        }

        self.diagnostic_cells.get_mut().clear();
        self.status_spots.get_mut().clear();
        let moved = glide::before_windows(cx.editor);
        for (view, is_focused) in cx.editor.tree.views() {
            let doc = cx.editor.document(view.doc).unwrap();
            self.render_view(cx.editor, doc, view, area, surface, is_focused);
        }
        glide::after_windows(cx.editor, moved);
        // the screens' windows, each within its own area
        let screens: Vec<(vortex_view::tree::ScreenView, bool)> = cx
            .editor
            .tree
            .windows()
            .filter_map(|(window, focused)| match window {
                vortex_view::tree::Window::Screen(view) => Some((view.clone(), focused)),
                vortex_view::tree::Window::Text(_) => None,
            })
            .collect();
        for (view, focused) in &screens {
            crate::screens::render(cx, view, surface, *focused);
        }
        self.glitch_diagnostics(cx.editor, surface);
        // a mode's screen has a background of its own: over the text windows' plain background
        // (text, gutter), not what has its own (the cursor line, selections, statuslines), nor over
        // the screens' windows nor a terminal's lines, whose colors are their own
        if crate::modes::current(cx.editor).is_some() {
            for (view, _) in cx.editor.tree.views() {
                let lines = cx
                    .editor
                    .document(view.doc)
                    .is_some_and(|doc| doc.lines_of().is_some());
                if !lines {
                    crate::modes::paint_screen(&cx.editor.theme, view.area, surface);
                }
            }
        }

        // a text window only: a screen has its own ways to take the focus
        let focused = cx.editor.tree.try_get(cx.editor.tree.focus);
        if let Some(focus) = focused.map(|view| (view.id, view.doc)) {
            if self.focused.replace(focus) != Some(focus) {
                vortex_event::dispatch(FocusMoved { editor: cx.editor });
            }
        }

        vortex_event::dispatch(AfterWindows {
            area: editor_area,
            surface,
            editor: cx.editor,
        });

        if rough > 1 {
            crate::debug::rough::draw(cx.editor, rough_area, surface);
        }
        self.modebar = match (&modebar, modebar_area) {
            (Some(bar), Some(area)) => Some(crate::ui::modebar::render(
                bar,
                &cx.editor.theme,
                area,
                surface,
            )),
            _ => None,
        };

        if config.auto_info {
            if let Some(mut info) = cx.editor.autoinfo.take() {
                info.render(area, surface, cx);
                cx.editor.autoinfo = Some(info)
            }
        }

        let key_width = 15u16; // for showing pending keys
        let mut status_msg_width = 0;

        // render status msg
        if let Some((status_msg, severity)) = cx.editor.get_status() {
            status_msg_width = status_msg.width();
            use vortex_view::editor::Severity;
            let style = if *severity == Severity::Error {
                cx.editor.theme.get("error")
            } else {
                cx.editor.theme.get("ui.text")
            };

            surface.set_string(
                area.x,
                area.y + area.height.saturating_sub(1),
                status_msg,
                style,
            );
        }

        if area.width.saturating_sub(status_msg_width as u16) > key_width {
            let mut disp = String::new();
            if let Some(count) = cx.editor.count {
                disp.push_str(&count.to_string())
            }
            for key in self.keymaps.pending() {
                disp.push_str(&key.key_sequence_format());
            }
            for key in &self.pseudo_pending {
                disp.push_str(&key.key_sequence_format());
            }
            let style = cx.editor.theme.get("ui.text");
            let macro_width = if cx.editor.macros.recording.is_some() {
                3
            } else {
                0
            };
            let restricted = workspace_trust_indicator_visible(cx.editor);
            let trust_width = if restricted { 3 } else { 0 };
            surface.set_string(
                area.x
                    + area
                        .width
                        .saturating_sub(key_width + macro_width + trust_width),
                area.y + area.height.saturating_sub(1),
                disp.get(disp.len().saturating_sub(key_width as usize)..)
                    .unwrap_or(&disp),
                style,
            );
            if restricted {
                let style = style
                    .fg(vortex_view::graphics::Color::Yellow)
                    .add_modifier(Modifier::BOLD);
                surface.set_string(
                    area.x
                        .saturating_add(area.width.saturating_sub(3 + macro_width)),
                    area.y + area.height.saturating_sub(1),
                    "[⚠]",
                    style,
                );
            }
            if let Some(recording) = &cx.editor.macros.recording {
                let disp = format!("[{}]", recording.register);
                let style = style
                    .fg(vortex_view::graphics::Color::Yellow)
                    .add_modifier(Modifier::BOLD);
                surface.set_string(
                    area.x + area.width.saturating_sub(3),
                    area.y + area.height.saturating_sub(1),
                    &disp,
                    style,
                );
            }
        }

        if let Some(completion) = self.completion.as_mut() {
            completion.render(area, surface, cx);
        }
    }

    fn cursor(&self, _area: Rect, editor: &Editor) -> (Option<Position>, CursorKind) {
        // a screen (a terminal) has its own cursor
        if let Some(cursor) = crate::screens::cursor(editor) {
            return cursor;
        }
        let mut cursor = editor.cursor();
        // looking around in watch mode: the cursor of select mode
        if crate::modes::looking_around(editor) && cursor.0.is_some() {
            cursor.1 = editor.config().cursor_shape.from_mode(Mode::Select);
        }
        match cursor {
            // all block cursors are drawn manually
            (pos, CursorKind::Block) => {
                if self.terminal_focused {
                    (pos, CursorKind::Hidden)
                } else {
                    // use terminal cursor when terminal loses focus
                    (pos, CursorKind::Underline)
                }
            }
            cursor => cursor,
        }
    }
}

pub(crate) fn canonicalize_key(key: &mut KeyEvent) {
    if let KeyEvent {
        code: KeyCode::Char(_),
        modifiers: _,
    } = key
    {
        key.modifiers.remove(KeyModifiers::SHIFT)
    }
}

#[cfg(test)]
mod glitch_tests {
    use super::*;
    use crate::{compositor::Component, job::Jobs};
    use arc_swap::{access::Map, ArcSwap};
    use std::sync::Arc;
    use vortex_core::{
        diagnostic::{Diagnostic, DiagnosticProvider, LanguageServerId, Range, Severity},
        Transaction,
    };
    use vortex_view::{
        annotations::diagnostics::DiagnosticFilter,
        editor::{Action, Config as EditorConfig},
    };

    fn theme(effects: &str) -> vortex_view::Theme {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("themes")).unwrap();
        std::fs::write(
            dir.path().join("themes/glitchy.toml"),
            format!("inherits = \"vortex\"\n[effects]\n{effects}\n"),
        )
        .unwrap();
        vortex_view::theme::Loader::new(&[dir.path().to_path_buf()])
            .load("glitchy")
            .unwrap()
    }

    fn row(surface: &Surface, y: u16) -> String {
        (0..surface.area.width)
            .map(|x| surface[(x, y)].symbol.as_str())
            .collect()
    }

    fn diagnostic(line: usize, range: Range, severity: Severity, message: &str) -> Diagnostic {
        Diagnostic {
            range,
            ends_at_word: true,
            starts_at_word: true,
            zero_width: false,
            line,
            message: message.to_string(),
            severity: Some(severity),
            code: None,
            provider: DiagnosticProvider::Lsp {
                server_id: LanguageServerId::default(),
                identifier: None,
            },
            tags: Vec::new(),
            source: None,
            data: None,
        }
    }

    /// Only the ghost text of the error is recorded for the glitch, never the warning's nor
    /// the text of the buffer; and nothing without `glitch-diagnostics` in the theme.
    #[tokio::test]
    async fn only_the_error_ghost_text_is_kept_for_the_glitch() {
        let area = Rect::new(0, 0, 80, 12);
        let mut config = crate::config::Config::default();
        config.editor = EditorConfig {
            end_of_line_diagnostics: DiagnosticFilter::Enable(Severity::Hint),
            ..config.editor
        };
        let config = Arc::new(ArcSwap::from_pointee(config));
        let handlers = crate::handlers::setup(config.clone());
        let mut editor = Editor::new(
            area,
            Arc::new(vortex_view::theme::Loader::new(&[])),
            Arc::new(ArcSwap::from_pointee(
                vortex_core::config::default_lang_loader(),
            )),
            Arc::new(Map::new(
                Arc::clone(&config),
                |config: &crate::config::Config| &config.editor,
            )),
            handlers,
            vortex_loader::workspace_trust::WorkspaceTrust::fully_trusted(),
        );
        editor.new_file(Action::VerticalSplit);
        {
            let (view, doc) = vortex_view::current!(editor);
            let text = "let first = 1;\nlet second = 2;\nlet third = 3;\n";
            let sel = doc.selection(view.id).clone();
            let transaction = Transaction::change_by_selection(doc.text(), &sel, |_| {
                (0, doc.text().len_chars(), Some(text.into()))
            });
            doc.apply(&transaction, view.id);
            // "first" on line 0 is an error, "third" on line 2 a warning
            doc.replace_diagnostics(
                [
                    diagnostic(
                        0,
                        Range { start: 4, end: 9 },
                        Severity::Error,
                        "ERRMSG here",
                    ),
                    diagnostic(
                        2,
                        Range { start: 35, end: 40 },
                        Severity::Warning,
                        "WARNMSG here",
                    ),
                ],
                &[],
                None,
            );
            assert_eq!(doc.diagnostics().len(), 2);
        }
        let mut jobs = Jobs::new();
        let mut view = EditorView::new(crate::keymap::Keymaps::default());

        let mut render = |editor: &mut Editor, view: &mut EditorView| {
            let mut surface = Surface::empty(area);
            let mut cx = crate::compositor::Context {
                editor,
                scroll: None,
                jobs: &mut jobs,
            };
            view.render(area, &mut surface, &mut cx);
            surface
        };

        // no `glitch-diagnostics`: both messages show, nothing is recorded
        let surface = render(&mut editor, &mut view);
        let rows: Vec<String> = (0..area.height).map(|y| row(&surface, y)).collect();
        assert!(rows.iter().any(|r| r.contains("ERRMSG here")), "{rows:#?}");
        assert!(rows.iter().any(|r| r.contains("WARNMSG here")), "{rows:#?}");
        assert!(view.diagnostic_cells.borrow().is_empty());
        assert!(view.diagnostic_glitch.get().is_none());

        // with it: the cells of the error's message, and only those
        editor.set_theme(theme("glitch-diagnostics = 1.0")).unwrap();
        let surface = render(&mut editor, &mut view);
        let rows: Vec<String> = (0..area.height).map(|y| row(&surface, y)).collect();
        let error_row = rows.iter().position(|r| r.contains("ERRMSG here")).unwrap();
        let warning_row = rows
            .iter()
            .position(|r| r.contains("WARNMSG here"))
            .unwrap();
        assert!(view.diagnostic_glitch.get().is_some());
        let mut cells = view.diagnostic_cells.borrow().clone();
        assert!(!cells.is_empty());
        cells.sort_by_key(|&(x, y)| (y, x));
        assert!(
            cells.iter().all(|&(_, y)| y as usize == error_row),
            "{cells:?} error on row {error_row}, warning on {warning_row}"
        );
        // they spell the message: the characters, not the space between the words
        let spelled: String = cells
            .iter()
            .map(|&(x, y)| surface[(x, y)].symbol.as_str())
            .collect();
        assert_eq!(spelled, "ERRMSGhere");
        // and sit after the buffer's text of the line
        let text_end = rows[error_row].find("let first = 1;").unwrap() + "let first = 1;".len();
        assert!(cells.iter().all(|&(x, _)| x as usize >= text_end));
        // the warning stays as it is
        assert!(rows[warning_row].contains("WARNMSG here"));
    }
}

#[cfg(test)]
mod modebar_tests {
    use super::*;
    use crate::{compositor::Component, job::Jobs};
    use arc_swap::{access::Map, ArcSwap};
    use std::sync::Arc;

    /// Without a mode that uses it, the mode bar takes no row and nothing of it is laid out: the
    /// splits reach the message line, as before.
    #[tokio::test]
    async fn no_mode_no_bar() {
        let area = Rect::new(0, 0, 80, 20);
        let config = Arc::new(ArcSwap::from_pointee(crate::config::Config::default()));
        let handlers = crate::handlers::setup(config.clone());
        let mut editor = Editor::new(
            area,
            Arc::new(vortex_view::theme::Loader::new(&[])),
            Arc::new(ArcSwap::from_pointee(
                vortex_core::config::default_lang_loader(),
            )),
            Arc::new(Map::new(
                Arc::clone(&config),
                |config: &crate::config::Config| &config.editor,
            )),
            handlers,
            vortex_loader::workspace_trust::WorkspaceTrust::fully_trusted(),
        );
        editor.new_file(vortex_view::editor::Action::VerticalSplit);
        let mut jobs = Jobs::new();
        let mut view = EditorView::new(crate::keymap::Keymaps::default());
        assert_eq!(crate::ui::modebar::height(&editor), 0);
        assert!(crate::ui::modebar::current(&editor, &view.keymaps, 80).is_none());
        let mut surface = Surface::empty(area);
        let mut cx = crate::compositor::Context {
            editor: &mut editor,
            scroll: None,
            jobs: &mut jobs,
        };
        view.render(area, &mut surface, &mut cx);
        assert!(view.modebar.is_none());
        // all the rows but the message line are the splits'
        assert_eq!(editor.tree.area().height, area.height - 1);
    }
}
