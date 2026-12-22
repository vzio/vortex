//! What the debugger draws on the lines of the text windows: the line the program stopped at,
//! and the time each took.

use vortex_view::{graphics::Rect, Editor};

use crate::events::{LineBackgrounds, LineEnds};
use crate::ui::{
    document::{LinePos, TextRenderer},
    text_decorations::StepTimes,
};

pub(crate) fn has_frame(editor: &Editor) -> bool {
    editor.current_stack_frame().is_some()
}

/// The line the program stopped at, in its file only.
pub(crate) fn frame_line(event: &mut LineBackgrounds) {
    let Some(frame) = event.editor.current_stack_frame().filter(|frame| {
        let source = frame.source.as_ref().and_then(|s| s.path.as_deref());
        source.is_some() && source == event.doc.path()
    }) else {
        return;
    };
    let line = frame.line.saturating_sub(1);
    let style = event.editor.theme.get("ui.highlight.frameline");
    let area = event.area;
    event
        .decorations
        .add_decoration(move |renderer: &mut TextRenderer, pos: LinePos| {
            if pos.doc_line != line {
                return;
            }
            renderer.set_style(Rect::new(area.x, pos.visual_line, area.width, 1), style);
        });
}

pub(crate) fn has_times(editor: &Editor) -> bool {
    !editor.debug.spectator.timing.lines.is_empty()
}

/// The debugger's time per line.
pub(crate) fn times(event: &mut LineEnds) {
    if let Some(times) = StepTimes::new(event.editor, event.doc, &event.editor.theme) {
        event.decorations.add_decoration(times);
    }
}
