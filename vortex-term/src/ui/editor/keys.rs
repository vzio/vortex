//! The keys: the layer and keymap lookups, insert and command mode, completion and the idle timeout.

use crate::{
    commands::{self, OnKeyCallback, OnKeyCallbackKind},
    compositor::EventResult,
    events::{OnModeSwitch, PostCommand},
    handlers::completion::CompletionItem,
    key,
    keymap::KeymapResult,
    ui::Completion,
};

use std::{mem::take, num::NonZeroUsize};
use vortex_core::Transaction;
use vortex_view::{
    document::Mode,
    editor::CompleteAction,
    graphics::Rect,
    input::KeyEvent,
    keyboard::{KeyCode, KeyModifiers},
    Editor,
};

use super::{EditorView, InsertEvent};

/// What a key is to the focused screen's layer of the keymap ([`crate::screens::layer`]).
pub(super) enum ScreenKey {
    /// One of its keys: the keymap runs it, before the keys of the modes.
    Its,
    /// It takes no such key: the key is spent.
    Refused,
    /// None of its business.
    None,
}

impl EditorView {
    /// Looks `key` up in the layer of the focused screen, if its keys are in one.
    pub(super) fn screen_layer(&mut self, key: KeyEvent, editor: &mut Editor) -> ScreenKey {
        self.keymaps.screen = crate::screens::layer(editor);
        if self.keymaps.screen.is_none()
            || self.keymaps.sticky().is_some()
            || !self.pseudo_pending.is_empty()
            || self.on_next_key.is_some()
        {
            return ScreenKey::None;
        }
        if self.keymaps.is_screens(key) {
            return ScreenKey::Its;
        }
        let counts = matches!(key, key!('1'..='9'))
            || (editor.count.is_some() && matches!(key, key!('0'..='9')));
        if !self.keymaps.pending().is_empty() || counts || !crate::screens::refuse(editor, key) {
            return ScreenKey::None;
        }
        // a count or a register given to it is spent, as a command spends it
        editor.count = None;
        editor.selected_register = None;
        ScreenKey::Refused
    }

    /// The key of the layer of the fork's mode that is on (watch mode, debug mode), run before
    /// the keymap: `None` when it isn't one of the layer's. A focused screen (a terminal, the
    /// debug panel) took its own keys before.
    pub(super) fn layer_key(&mut self, key: KeyEvent, cx: &mut commands::Context) -> Option<()> {
        let mode = crate::modes::current(cx.editor)?;
        if !self.keymaps.pending().is_empty()
            || self.keymaps.sticky().is_some()
            || !self.pseudo_pending.is_empty()
            || self.on_next_key.is_some()
            || cx.editor.count.is_some()
            || cx.editor.mode() == Mode::Insert
            || !mode.has_keys(cx.editor)
        {
            return None;
        }
        let trie = self.keymaps.layer_get(mode.layer(), key)?;
        if matches!(trie, crate::keymap::KeyTrie::Node(_)) {
            return None;
        }
        cx.count = cx.editor.count.take();
        match trie {
            crate::keymap::KeyTrie::MappableCommand(command) => command.execute(cx),
            crate::keymap::KeyTrie::Sequence(commands) => {
                for command in commands {
                    command.execute(cx);
                }
            }
            crate::keymap::KeyTrie::Node(_) => return None,
        }
        Some(())
    }

    /// Handle events by looking them up in `self.keymaps`. Returns None
    /// if event was handled (a command was executed or a subkeymap was
    /// activated). Only KeymapResult::{NotFound, Cancelled} is returned
    /// otherwise.
    fn handle_keymap_event(
        &mut self,
        mode: Mode,
        cxt: &mut commands::Context,
        event: KeyEvent,
    ) -> Option<KeymapResult> {
        let mut last_mode = mode;
        self.pseudo_pending.extend(self.keymaps.pending());
        let key_result = self.keymaps.get(mode, event);
        cxt.editor.autoinfo = self.keymaps.sticky().map(|node| node.infobox());

        let mut execute_command = |command: &commands::MappableCommand,
                                   cxt: &mut commands::Context| {
            command.execute(cxt);
            vortex_event::dispatch(PostCommand { command, cx: cxt });

            let current_mode = cxt.editor.mode();
            if current_mode != last_mode {
                vortex_event::dispatch(OnModeSwitch {
                    old_mode: last_mode,
                    new_mode: current_mode,
                    cx: cxt,
                });

                // HAXX: if we just entered insert mode from normal, clear key buf
                // and record the command that got us into this mode.
                if current_mode == Mode::Insert {
                    // how we entered insert mode is important, and we should track that so
                    // we can repeat the side effect.
                    self.last_insert.0 = command.clone();
                    self.last_insert.1.clear();
                }
            }

            last_mode = current_mode;
        };

        // a screen may run its own version of a command (a Markdown page), or lend it the text it
        // covers
        let before_command = crate::screens::before_keymap_command;
        match &key_result {
            KeymapResult::Matched(command) => {
                if before_command(cxt, command) {
                    execute_command(command, cxt);
                }
            }
            KeymapResult::Pending(node) => cxt.editor.autoinfo = Some(node.infobox()),
            KeymapResult::MatchedSequence(commands) => {
                for command in commands {
                    if before_command(cxt, command) {
                        execute_command(command, cxt);
                    }
                }
            }
            KeymapResult::NotFound | KeymapResult::Cancelled(_) => return Some(key_result),
        }
        crate::screens::after_keymap_commands(cxt.editor);
        None
    }

    pub(super) fn insert_mode(&mut self, cx: &mut commands::Context, event: KeyEvent) {
        if let Some(keyresult) = self.handle_keymap_event(Mode::Insert, cx, event) {
            match keyresult {
                KeymapResult::NotFound => {
                    if !self.on_next_key(OnKeyCallbackKind::Fallback, cx, event) {
                        // the terminal's mod from a text window's insert mode, as from its normal
                        // mode, unless the insert keymap binds the key; only a key with a modifier
                        // is looked up (`C-space` would type a space)
                        if !event.modifiers.is_empty() && self.keymaps.is_terminal_mod(event) {
                            commands::MappableCommand::toggle_terminal.execute(cx);
                        } else if let Some(ch) = event.char() {
                            commands::insert::insert_char(cx, ch)
                        }
                    }
                }
                KeymapResult::Cancelled(pending) => {
                    for ev in pending {
                        match ev.char() {
                            Some(ch) => commands::insert::insert_char(cx, ch),
                            None => {
                                if let KeymapResult::Matched(command) =
                                    self.keymaps.get(Mode::Insert, ev)
                                {
                                    command.execute(cx);
                                }
                            }
                        }
                    }
                }
                _ => unreachable!(),
            }
        }
    }

    pub(super) fn command_mode(
        &mut self,
        mode: Mode,
        cxt: &mut commands::Context,
        event: KeyEvent,
    ) {
        match (event, cxt.editor.count) {
            // If the count is already started and the input is a number, always continue the count.
            (key!(i @ '0'..='9'), Some(count)) => {
                let i = i.to_digit(10).unwrap() as usize;
                let count = count.get() * 10 + i;
                if count > 100_000_000 {
                    return;
                }
                cxt.editor.count = NonZeroUsize::new(count);
            }
            // A non-zero digit will start the count if that number isn't used by a keymap.
            (key!(i @ '1'..='9'), None) if !self.keymaps.contains_key(mode, event) => {
                let i = i.to_digit(10).unwrap() as usize;
                cxt.editor.count = NonZeroUsize::new(i);
            }
            // special handling for repeat operator
            (key!('.'), _)
                if self.keymaps.pending().is_empty() && !self.keymaps.is_screens(event) =>
            {
                for _ in 0..cxt.editor.count.map_or(1, NonZeroUsize::into) {
                    // first execute whatever put us into insert mode
                    self.last_insert.0.execute(cxt);
                    // refused (a past version): there is nothing to replay into
                    if cxt.editor.mode != Mode::Insert {
                        break;
                    }
                    let mut last_savepoint = None;
                    let mut last_request_savepoint = None;
                    // then replay the inputs
                    for key in self.last_insert.1.clone() {
                        match key {
                            InsertEvent::Key(key) => self.insert_mode(cxt, key),
                            InsertEvent::CompletionApply {
                                trigger_offset,
                                changes,
                            } => {
                                let (view, doc) = current!(cxt.editor);

                                if let Some(last_savepoint) = last_savepoint.as_deref() {
                                    doc.restore(view, last_savepoint, true);
                                }

                                let text = doc.text().slice(..);
                                let cursor = doc.selection(view.id).primary().cursor(text);

                                let shift_position = |pos: usize| -> usize {
                                    (pos + cursor).saturating_sub(trigger_offset)
                                };

                                let tx = Transaction::change(
                                    doc.text(),
                                    changes.iter().cloned().map(|(start, end, t)| {
                                        (shift_position(start), shift_position(end), t)
                                    }),
                                );
                                doc.apply(&tx, view.id);
                            }
                            InsertEvent::TriggerCompletion => {
                                last_savepoint = take(&mut last_request_savepoint);
                            }
                            InsertEvent::RequestCompletion => {
                                let (view, doc) = current!(cxt.editor);
                                last_request_savepoint = Some(doc.savepoint(view));
                            }
                        }
                    }
                }
                cxt.editor.count = None;
            }
            _ => {
                // set the count
                cxt.count = cxt.editor.count;
                // TODO: edge case: 0j -> reset to 1
                // if this fails, count was Some(0)
                // debug_assert!(cxt.count != 0);

                // set the register
                cxt.register = cxt.editor.selected_register.take();

                let res = self.handle_keymap_event(mode, cxt, event);
                if matches!(&res, Some(KeymapResult::NotFound)) {
                    self.on_next_key(OnKeyCallbackKind::Fallback, cxt, event);
                }
                if self.keymaps.pending().is_empty() {
                    cxt.editor.count = None
                } else {
                    cxt.editor.selected_register = cxt.register.take();
                }
            }
        }
    }

    pub fn set_completion(
        &mut self,
        editor: &mut Editor,
        items: Vec<CompletionItem>,
        trigger_offset: usize,
        size: Rect,
    ) -> Option<Rect> {
        let mut completion = Completion::new(editor, items, trigger_offset);

        if completion.is_empty() {
            // skip if we got no completion results
            return None;
        }

        let area = completion.area(size, editor);
        editor.last_completion = Some(CompleteAction::Triggered);
        self.last_insert.1.push(InsertEvent::TriggerCompletion);

        // TODO : propagate required size on resize to completion too
        self.completion = Some(completion);
        Some(area)
    }

    pub fn clear_completion(&mut self, editor: &mut Editor) -> Option<OnKeyCallback> {
        self.completion = None;
        let mut on_next_key: Option<OnKeyCallback> = None;
        editor.handlers.completions.request_controller.restart();
        editor.handlers.completions.active_completions.clear();
        if let Some(last_completion) = editor.last_completion.take() {
            match last_completion {
                CompleteAction::Triggered => (),
                CompleteAction::Applied {
                    trigger_offset,
                    changes,
                    placeholder,
                } => {
                    self.last_insert.1.push(InsertEvent::CompletionApply {
                        trigger_offset,
                        changes,
                    });
                    on_next_key = placeholder.then_some(Box::new(|cx, key| {
                        if let Some(c) = key.char() {
                            let (view, doc) = current!(cx.editor);
                            if let Some(snippet) = &doc.active_snippet {
                                doc.apply(&snippet.delete_placeholder(doc.text()), view.id);
                            }
                            commands::insert::insert_char(cx, c);
                        }
                    }))
                }
                CompleteAction::Selected { savepoint } => {
                    let (view, doc) = current!(editor);
                    doc.restore(view, &savepoint, false);
                }
            }
        }
        on_next_key
    }

    pub fn handle_idle_timeout(&mut self, cx: &mut commands::Context) -> EventResult {
        commands::compute_inlay_hints_for_all_views(cx.editor, cx.jobs);

        EventResult::Ignored(None)
    }

    /// must be called whenever the editor processed input that
    /// is not a `KeyEvent`. In these cases any pending keys/on next
    /// key callbacks must be canceled.
    pub(super) fn handle_non_key_input(&mut self, cxt: &mut commands::Context) {
        cxt.editor.clear_status();
        cxt.editor.reset_idle_timer();
        // HACKS: create a fake key event that will never trigger any actual map
        // and therefore simply acts as "dismiss"
        let null_key_event = KeyEvent {
            code: KeyCode::Null,
            modifiers: KeyModifiers::empty(),
        };
        // dismiss any pending keys
        if let Some((on_next_key, _)) = self.on_next_key.take() {
            on_next_key(cxt, null_key_event);
        }
        self.handle_keymap_event(cxt.editor.mode, cxt, null_key_event);
        self.pseudo_pending.clear();
    }

    pub(super) fn on_next_key(
        &mut self,
        kind: OnKeyCallbackKind,
        ctx: &mut commands::Context,
        event: KeyEvent,
    ) -> bool {
        if let Some((on_next_key, kind_)) = self.on_next_key.take() {
            if kind == kind_ {
                on_next_key(ctx, event);
                true
            } else {
                self.on_next_key = Some((on_next_key, kind_));
                false
            }
        } else {
            false
        }
    }
}
