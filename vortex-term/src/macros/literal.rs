//! The literal register (this fork): a paste from it while recording is kept as its text.
//!
//! Outside recording the register is a register like the others: yank to it, paste from it.
//! While a macro records, a paste from it (`p`, `P`, `R`, `C-r` in insert mode) replaces the
//! keys of the paste in the recording with one literal insertion: the values it pasted, one per
//! cursor, a count repeated in them. Playing the macro puts that text in again the same way,
//! with no auto-pairs, indentation or completion (it isn't typed), whatever the register holds
//! by then. Nothing of this runs while no macro records: [`record`] returns at once.

use vortex_view::{
    document::Mode,
    key_macro::{Literal, Paste, LITERAL_REGISTER},
    Editor,
};

use crate::commands;

/// A paste from `register` just ran with `count`: while a macro records (and none plays), a
/// paste from the literal register is recorded as the text it pasted.
pub fn record(editor: &mut Editor, register: char, paste: Paste, count: usize) {
    if register != LITERAL_REGISTER
        || editor.macros.recording.is_none()
        || !editor.macros.replaying.is_empty()
    {
        return;
    }
    let values: Vec<String> = match editor.registers.read(register, editor) {
        Some(values) => values.map(|value| value.repeat(count.max(1))).collect(),
        None => return,
    };
    if values.is_empty() {
        return;
    }
    if let Some(recording) = &mut editor.macros.recording {
        recording.literal(Literal { paste, values });
    }
}

/// Plays a literal insertion: its values go in as the paste it was recorded from.
pub fn play(editor: &mut Editor, literal: &Literal) {
    let values = &literal.values;
    match literal.paste {
        Paste::After => commands::paste_values(editor, values, commands::Paste::After, 1),
        Paste::Before => commands::paste_values(editor, values, commands::Paste::Before, 1),
        Paste::Cursor => commands::paste_values(editor, values, commands::Paste::Cursor, 1),
        Paste::Replace => commands::replace_selections_with_values(editor, values, 1),
    }
    if editor.mode == Mode::Select {
        editor.mode = Mode::Normal;
    }
    let scrolloff = editor.config().scrolloff;
    let (view, doc) = vortex_view::current!(editor);
    view.ensure_cursor_in_view(doc, scrolloff);
}
