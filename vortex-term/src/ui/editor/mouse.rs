//! The mouse: clicks on the mode bar, presses, drags, scrolling.

use crate::{
    commands,
    compositor::{Context, EventResult},
};

use std::mem::take;
use vortex_core::{movement::Direction, Range, Selection};
use vortex_view::{
    document::Mode,
    input::{MouseButton, MouseEvent, MouseEventKind},
    keyboard::KeyModifiers,
    Editor,
};

use super::EditorView;

impl EditorView {
    /// Runs the command of the mode bar's badge under a click (this fork).
    fn click_modebar(
        &mut self,
        event: &MouseEvent,
        cx: &mut commands::Context,
    ) -> Option<EventResult> {
        if !matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
            return None;
        }
        let drawn = self.modebar.as_ref()?;
        let area = drawn.area;
        let inside = (area.left()..area.right()).contains(&event.column)
            && (area.top()..area.bottom()).contains(&event.row);
        if !inside {
            return None;
        }
        if let Some(command) = drawn.command_at(event.column, event.row).cloned() {
            command.execute(cx);
        } else if let Some(spot) = drawn.spot_at(event.column, event.row) {
            crate::ui::modebar::click_spot(cx.editor, spot);
        }
        // the command may open something (the changes picker) through a callback
        let callbacks = take(&mut cx.callback);
        let callback: Option<crate::compositor::Callback> = (!callbacks.is_empty()).then(|| {
            Box::new(
                move |compositor: &mut crate::compositor::Compositor, cx: &mut Context| {
                    for callback in callbacks {
                        callback(compositor, cx)
                    }
                },
            ) as crate::compositor::Callback
        });
        Some(EventResult::Consumed(callback))
    }

    pub(super) fn handle_mouse_event(
        &mut self,
        event: &MouseEvent,
        cxt: &mut commands::Context,
    ) -> EventResult {
        if event.kind != MouseEventKind::Moved {
            self.handle_non_key_input(cxt)
        }

        if let Some(result) = self.click_modebar(event, cxt) {
            return result;
        }

        // an element of a statusline a click acts on
        if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
            let spot = self.status_spots.get_mut().iter().find(|spot| {
                (spot.area.left()..spot.area.right()).contains(&event.column)
                    && spot.area.top() == event.row
            });
            if let Some(spot) = spot {
                if let Err(err) = (spot.click)(cxt.editor) {
                    cxt.editor.set_error(err.to_string());
                }
                return EventResult::Consumed(None);
            }
        }

        // a screen's window (this fork) takes the mouse over it
        {
            let mut ccx = Context {
                editor: cxt.editor,
                jobs: cxt.jobs,
                scroll: None,
            };
            if let Some(result) = crate::screens::handle_mouse(&mut ccx, event) {
                return result;
            }
        }

        let config = cxt.editor.config();
        let MouseEvent {
            kind,
            row,
            column,
            modifiers,
            ..
        } = *event;

        let pos_and_view = |editor: &Editor, row, column, ignore_virtual_text| {
            editor.tree.views().find_map(|(view, _focus)| {
                view.pos_at_screen_coords(
                    &editor.documents[&view.doc],
                    row,
                    column,
                    ignore_virtual_text,
                )
                .map(|pos| (pos, view.id))
            })
        };

        let gutter_coords_and_view = |editor: &Editor, row, column| {
            editor.tree.views().find_map(|(view, _focus)| {
                view.gutter_coords_at_screen_coords(row, column)
                    .map(|coords| (coords, view.id))
            })
        };

        // a mode may hold the mouse, as it holds the movement keys
        if !crate::modes::before_mouse(cxt.editor, kind) {
            return EventResult::Consumed(None);
        }

        match kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let editor = &mut cxt.editor;

                if let Some((pos, view_id)) = pos_and_view(editor, row, column, true) {
                    editor.focus(view_id);

                    let prev_view_id = view!(editor).id;
                    let doc = doc_mut!(editor, &view!(editor, view_id).doc);

                    if modifiers == KeyModifiers::ALT {
                        let selection = doc.selection(view_id).clone();
                        doc.set_selection(view_id, selection.push(Range::point(pos)));
                    } else if editor.mode == Mode::Select {
                        // Discards non-primary selections for consistent UX with normal mode
                        let primary = doc.selection(view_id).primary().put_cursor(
                            doc.text().slice(..),
                            pos,
                            true,
                        );
                        self.mouse_down_range = Some(primary);
                        doc.set_selection(view_id, Selection::single(primary.anchor, primary.head));
                    } else {
                        doc.set_selection(view_id, Selection::point(pos));
                    }

                    if view_id != prev_view_id {
                        self.clear_completion(editor);
                    }

                    editor.ensure_cursor_in_view(view_id);

                    return EventResult::Consumed(None);
                }

                // a click in the gutter is the mode's that is on: debug mode sets breakpoints
                let click = crate::modes::current(editor).and_then(|mode| mode.gutter_click());
                if let Some(((coords, view_id), click)) =
                    gutter_coords_and_view(editor, row, column).zip(click)
                {
                    editor.focus(view_id);

                    let (view, doc) = current!(cxt.editor);

                    let Some(path) = doc.path().map(ToOwned::to_owned) else {
                        return EventResult::Ignored(None);
                    };

                    if let Some(char_idx) =
                        view.pos_at_visual_coords(doc, coords.row as u16, coords.col as u16, true)
                    {
                        let line = doc.text().char_to_line(char_idx);
                        click(cxt.editor, path, line);
                        return EventResult::Consumed(None);
                    }
                }

                EventResult::Ignored(None)
            }

            MouseEventKind::Drag(MouseButton::Left) => {
                let (view, doc) = current!(cxt.editor);

                let pos = match view.pos_at_screen_coords(doc, row, column, true) {
                    Some(pos) => pos,
                    None => return EventResult::Ignored(None),
                };

                let mut selection = doc.selection(view.id).clone();
                let primary = selection.primary_mut();
                *primary = primary.put_cursor(doc.text().slice(..), pos, true);
                doc.set_selection(view.id, selection);
                let view_id = view.id;
                cxt.editor.ensure_cursor_in_view(view_id);
                EventResult::Consumed(None)
            }

            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let current_view = cxt.editor.tree.focus;

                let direction = match event.kind {
                    MouseEventKind::ScrollUp => Direction::Backward,
                    MouseEventKind::ScrollDown => Direction::Forward,
                    _ => unreachable!(),
                };

                match pos_and_view(cxt.editor, row, column, false) {
                    Some((_, view_id)) => cxt.editor.tree.focus = view_id,
                    None => return EventResult::Ignored(None),
                }

                let offset = config.scroll_lines.unsigned_abs();
                commands::scroll(cxt, offset, direction, false);

                cxt.editor.tree.focus = current_view;
                // the focus may be a screen's window (this fork): it has no text cursor to keep
                // in view
                if cxt.editor.tree.try_get(current_view).is_some() {
                    cxt.editor.ensure_cursor_in_view(current_view);
                }

                EventResult::Consumed(None)
            }

            MouseEventKind::Up(MouseButton::Left) => {
                if !config.middle_click_paste {
                    return EventResult::Ignored(None);
                }

                let (view, doc) = current!(cxt.editor);

                let should_yank = match self.mouse_down_range.take() {
                    Some(down_range) => doc.selection(view.id).primary() != down_range,
                    None => {
                        // This should not happen under normal cases. We fall back to the original
                        // behavior of yanking on non-single-char selections.
                        doc.selection(view.id)
                            .primary()
                            .slice(doc.text().slice(..))
                            .len_chars()
                            > 1
                    }
                };

                if should_yank {
                    commands::yank_main_selection_to_register(
                        cxt.editor,
                        config.mouse_yank_register,
                    );
                    EventResult::Consumed(None)
                } else {
                    EventResult::Ignored(None)
                }
            }

            MouseEventKind::Up(MouseButton::Right) => {
                if let Some((pos, view_id)) = gutter_coords_and_view(cxt.editor, row, column) {
                    cxt.editor.focus(view_id);

                    if let Some((pos, _)) = pos_and_view(cxt.editor, row, column, true) {
                        doc_mut!(cxt.editor).set_selection(view_id, Selection::point(pos));
                    } else {
                        let (view, doc) = current!(cxt.editor);

                        if let Some(pos) = view.pos_at_visual_coords(doc, pos.row as u16, 0, true) {
                            doc.set_selection(view_id, Selection::point(pos));
                            match modifiers {
                                KeyModifiers::ALT => {
                                    commands::MappableCommand::dap_edit_log.execute(cxt)
                                }
                                _ => commands::MappableCommand::dap_edit_condition.execute(cxt),
                            };
                        }
                    }

                    cxt.editor.ensure_cursor_in_view(view_id);
                    return EventResult::Consumed(None);
                }
                EventResult::Ignored(None)
            }

            MouseEventKind::Up(MouseButton::Middle) => {
                let editor = &mut cxt.editor;
                if !config.middle_click_paste {
                    return EventResult::Ignored(None);
                }

                if modifiers == KeyModifiers::ALT {
                    commands::replace_selections_with_register(
                        cxt.editor,
                        config.mouse_yank_register,
                        cxt.count(),
                    );

                    return EventResult::Consumed(None);
                }

                if let Some((pos, view_id)) = pos_and_view(editor, row, column, true) {
                    let doc = doc_mut!(editor, &view!(editor, view_id).doc);
                    doc.set_selection(view_id, Selection::point(pos));
                    cxt.editor.focus(view_id);

                    commands::paste(
                        cxt.editor,
                        config.mouse_yank_register,
                        commands::Paste::Before,
                        cxt.count(),
                    );

                    return EventResult::Consumed(None);
                }

                EventResult::Ignored(None)
            }

            _ => EventResult::Ignored(None),
        }
    }
}
