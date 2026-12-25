//! Time per line (the debugger's playback): what the thread did while it was at a line, greyed
//! after its end like inline blame, so the code reads as a rough profile.

use std::collections::BTreeMap;

use vortex_core::{syntax::Syntax, unicode::width::UnicodeWidthStr, Position, RopeSlice};
use vortex_view::{
    debug::timing::{labels, LineTime},
    graphics::Style,
    Document, Editor, Theme,
};

use crate::ui::document::{LinePos, TextRenderer};
use crate::ui::text_decorations::Decoration;

/// The scope of the labels; themes that don't define it get inline blame's style, then inlay
/// hints'.
const SCOPE: &str = "ui.virtual.step-time";
const FALLBACKS: [&str; 2] = ["ui.virtual.inline-blame", "ui.virtual.inlay-hint"];
/// Columns between the end of the line and the label.
const GAP: usize = 3;

/// The nodes of the syntax trees that are a call of a function.
const CALLS: &[&str] = &[
    "call",
    "call_expr",
    "call_expression",
    "function_call",
    "function_call_expression",
    "invocation_expression",
    "member_call_expression",
    "method_call",
    "method_call_expression",
    "method_invocation",
    "scoped_call_expression",
];

pub struct StepTimes<'a> {
    times: BTreeMap<usize, &'a LineTime>,
    doc: &'a Document,
    style: Style,
}

impl<'a> StepTimes<'a> {
    /// The decoration for a document with labels: in a rewind, as they were at the stop shown.
    pub fn new(editor: &'a Editor, doc: &'a Document, theme: &Theme) -> Option<Self> {
        let spectator = &editor.debug.spectator;
        let at = spectator.history.current().map(|stop| stop.step);
        let times: BTreeMap<_, _> = spectator.timing.file(doc.path()?, at).collect();
        if times.is_empty() {
            return None;
        }
        let style = theme
            .try_get_exact(SCOPE)
            .or_else(|| {
                FALLBACKS
                    .iter()
                    .find_map(|scope| theme.try_get_exact(scope))
            })
            .unwrap_or_else(|| theme.get("ui.text.inactive"));
        Some(Self { times, doc, style })
    }
}

/// Whether a function is called on `line`: where its arguments start, so a call over several lines
/// is on one.
fn calls(syntax: &Syntax, text: RopeSlice, line: usize) -> bool {
    if line >= text.len_lines() {
        return false;
    }
    let start = text.line_to_byte(line) as u32;
    let end = text.line_to_byte(line + 1) as u32;
    let mut nodes = vec![syntax.tree().root_node()];
    while let Some(node) = nodes.pop() {
        if node.end_byte() <= start || node.start_byte() >= end {
            continue;
        }
        if CALLS.contains(&node.kind()) {
            let arguments = node
                .named_child_count()
                .checked_sub(1)
                .and_then(|last| node.named_child(last))
                .map_or(node.start_byte(), |arguments| arguments.start_byte());
            if (start..end).contains(&arguments) {
                return true;
            }
        }
        nodes.extend(node.children());
    }
    false
}

impl Decoration for StepTimes<'_> {
    fn render_virt_lines(
        &mut self,
        renderer: &mut TextRenderer,
        pos: LinePos,
        virt_off: Position,
    ) -> Position {
        let none = Position::new(0, 0);
        if !pos.is_last_visual_line {
            return none;
        }
        let Some(time) = self.times.get(&pos.doc_line) else {
            return none;
        };
        let start = virt_off.col + GAP - 1;
        let Some(start_in_view) = start.checked_sub(renderer.offset.col) else {
            return none;
        };
        let available = (renderer.viewport.width as usize).saturating_sub(start_in_view);
        if available == 0 {
            return none;
        }
        let calls = self
            .doc
            .syntax()
            .is_some_and(|syntax| calls(syntax, self.doc.text().slice(..), pos.doc_line));
        let labels = labels(time, calls);
        let fits = labels.iter().find(|label| label.width() <= available);
        let Some(text) = fits.or(labels.last()) else {
            return none;
        };
        let x = renderer.viewport.x + start_in_view as u16;
        let style = self.style;
        let (end_x, _) = renderer.set_string_truncated(
            x,
            pos.visual_line,
            text,
            available,
            |_| style,
            true,
            false,
        );
        Position::new(0, GAP - 1 + (end_x - x) as usize)
    }
}
