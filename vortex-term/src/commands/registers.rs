//! Registers and macros: selecting and inserting registers, recording and replaying macros.

use super::*;

pub(super) fn select_register(cx: &mut Context) {
    cx.editor.autoinfo = Some(Info::from_registers(
        "Select register",
        &cx.editor.registers,
    ));
    cx.on_next_key(move |cx, event| {
        cx.editor.autoinfo = None;
        if let Some(ch) = event.char() {
            cx.editor.selected_register = Some(ch);
        }
    })
}

pub(super) fn insert_register(cx: &mut Context) {
    // TODO: count is reset to 1 before next key so we move it into the closure here.
    // Would be nice to carry over.
    let count = cx.count();
    cx.editor.autoinfo = Some(Info::from_registers(
        "Insert register",
        &cx.editor.registers,
    ));
    cx.on_next_key(move |cx, event| {
        cx.editor.autoinfo = None;
        if let Some(ch) = event.char() {
            cx.register = Some(ch);
            let paste_kind = vortex_view::key_macro::Paste::Cursor;
            crate::macros::literal::record(cx.editor, ch, paste_kind, count);
            paste(cx.editor, ch, Paste::Cursor, count);
        }
    })
}

pub(super) fn copy_between_registers(cx: &mut Context) {
    cx.editor.autoinfo = Some(Info::from_registers(
        "Copy from register",
        &cx.editor.registers,
    ));
    cx.on_next_key(move |cx, event| {
        cx.editor.autoinfo = None;

        let Some(source) = event.char() else {
            return;
        };

        let Some(values) = cx.editor.registers.read(source, cx.editor) else {
            cx.editor.set_error(format!("register {source} is empty"));
            return;
        };
        let values: Vec<_> = values.map(|value| value.to_string()).collect();

        cx.editor.autoinfo = Some(Info::from_registers(
            "Copy into register",
            &cx.editor.registers,
        ));
        cx.on_next_key(move |cx, event| {
            cx.editor.autoinfo = None;

            let Some(dest) = event.char() else {
                return;
            };

            let n_values = values.len();
            match cx.editor.registers.write(dest, values) {
                Ok(_) => cx.editor.set_status(format!(
                    "yanked {n_values} value{} from register {source} to {dest}",
                    if n_values == 1 { "" } else { "s" }
                )),
                Err(err) => cx.editor.set_error(err.to_string()),
            }
        });
    });
}

pub(super) fn record_macro(cx: &mut Context) {
    if let Some(mut recording) = cx.editor.macros.recording.take() {
        // Remove the keypress which ends the recording
        recording.steps.pop();
        let s = vortex_view::key_macro::format(&recording.steps);
        match cx.editor.registers.write(recording.register, vec![s]) {
            Ok(_) => cx
                .editor
                .set_status(format!("Recorded to register [{}]", recording.register)),
            Err(err) => cx.editor.set_error(err.to_string()),
        }
    } else {
        let reg = cx.register.take().unwrap_or('@');
        cx.editor.macros.recording = Some(vortex_view::key_macro::Recording::new(reg));
        cx.editor
            .set_status(format!("Recording to register [{}]", reg));
    }
}

pub(super) fn replay_macro(cx: &mut Context) {
    let reg = cx.register.unwrap_or('@');
    let count = cx.count();
    // played one step at a time (this fork), the first at once, drawn with the key's frame
    if crate::macros::play::replay_register(cx.editor, reg, count, None) {
        cx.callback.push(Box::new(crate::macros::play::tick));
    }
}
