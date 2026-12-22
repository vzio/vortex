//! What runs look like: a block's result beside it (render mode: on its caption line; the
//! editing view: after its opening fence), the summary under the title, the lines of runnable
//! blocks with their hidden characters as marks.
//!
//! | State | Shows | Scope (fallback) |
//! | --- | --- | --- |
//! | not run | nothing | |
//! | running | a spinner and the time so far | `ui.folio.run.running` (`warning`) |
//! | passed | `ok 1.2s · 12:03` | `ui.folio.run.passed` (`diff.plus`) |
//! | failed | `exit 101 · 3.4s · 12:03` | `ui.folio.run.failed` (`error`) |
//! | stopped | `stopped` | `ui.folio.run.stopped` (`ui.text.inactive`) |
//! | couldn't start | `error: fish not found` | `ui.folio.run.failed` (`error`) |
//!
//! A stale result is dimmed and says `(stale)`. Hidden characters are drawn in
//! `ui.folio.run.char` (`warning`).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;
use vortex_core::Position;
use vortex_view::graphics::{Modifier, Style};
use vortex_view::{Document, DocumentId, Editor, Theme};

use super::blocks::{self, Runnable, Tag};
use super::chars;
use super::store::{self, Result, Runs, State};
use crate::events::LineEnds;
use crate::ui::document::{LinePos, TextRenderer};
use crate::ui::text_decorations::Decoration;

/// The spinner's frames (the language servers' progress spinner), one each 80 ms.
const FRAMES: [&str; 8] = ["⣾", "⣽", "⣻", "⢿", "⡿", "⣟", "⣯", "⣷"];

/// A document's runnable blocks, read once per version of its text.
pub fn runnable_of(doc: &Document) -> Arc<Runnable> {
    // (by the path too: ids and versions start again in each editor, as in tests)
    type Cache = HashMap<(DocumentId, Option<std::path::PathBuf>), (i32, Arc<Runnable>)>;
    static CACHE: std::sync::LazyLock<Mutex<Cache>> = std::sync::LazyLock::new(Default::default);
    let key = (doc.id(), doc.path().map(|path| path.to_path_buf()));
    let version = doc.version();
    if let Some((at, runnable)) = CACHE.lock().get(&key) {
        if *at == version {
            return runnable.clone();
        }
    }
    let runnable = Arc::new(blocks::read(&doc.text().to_string()));
    let mut cache = CACHE.lock();
    cache.retain(|(id, _), _| *id != doc.id());
    cache.insert(key, (version, runnable.clone()));
    runnable
}

/// What is drawn beside a block for its result: `ok 1.2s · 12:03`, a spinner and the time while
/// it runs, `(stale)` after a result older than a change of the code.
pub fn label(result: &Result, stale: bool) -> String {
    let mut text = match &result.state {
        State::Running { started } => {
            let elapsed = started.elapsed();
            let frame = (elapsed.as_millis() / 80) as usize % FRAMES.len();
            format!(
                "{}{} {}",
                result.prefix(),
                FRAMES[frame],
                store::seconds(elapsed)
            )
        }
        _ => result.text(),
    };
    if stale {
        text.push_str(" (stale)");
    }
    text
}

/// The style of a result.
pub fn style(theme: &Theme, state: &State, stale: bool) -> Style {
    let style = match state {
        State::Running { .. } => theme.get_or("ui.folio.run.running", "warning"),
        State::Passed { .. } => theme.get_or("ui.folio.run.passed", "diff.plus"),
        State::Failed { .. } | State::Killed { .. } | State::Error(_) => {
            theme.get_or("ui.folio.run.failed", "error")
        }
        State::Stopped => theme.get_or("ui.folio.run.stopped", "ui.text.inactive"),
    };
    if stale {
        style.add_modifier(Modifier::DIM)
    } else {
        style
    }
}

/// A text drawn with its style: a block's label, the summary.
pub type Label = (String, Style);

/// The style of a hidden character's mark.
pub fn mark_style(theme: &Theme) -> Style {
    theme.get_or("ui.folio.run.char", "warning")
}

/// The label and style of each block of `runnable` that has a result, by the line of its fence,
/// and the summary.
pub fn labels(
    theme: &Theme,
    runs: &Runs,
    path: &Path,
    runnable: &Runnable,
) -> (HashMap<usize, Label>, Option<Label>) {
    let root = super::root_of(path);
    let mut labels = HashMap::new();
    for block in &runnable.blocks {
        let Some(result) = runs.result(path, &block.key) else {
            continue;
        };
        let stale = root
            .as_ref()
            .is_some_and(|root| runs.is_stale(root, result));
        labels.insert(
            block.fence,
            (label(result, stale), style(theme, &result.state, stale)),
        );
    }
    let summary = store::summary(runs, path, runnable)
        .map(|summary| (summary, theme.get("ui.text.inactive")));
    (labels, summary)
}

/// A runnable block's lines as render mode shows them: highlighted as their shell's language,
/// a `console` block's output dimmed, hidden characters as marks.
pub fn lines(
    block: &blocks::Block,
    code: Style,
    dim: Style,
    marks: Style,
    theme: &Theme,
    loader: &vortex_core::syntax::Loader,
) -> Vec<Vec<(String, Style)>> {
    let language = match block.tag {
        Tag::Fish => "fish",
        Tag::Console => "",
        _ => "bash",
    };
    let highlighted: Vec<Vec<(String, Style)>> = if language.is_empty() {
        block
            .lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let style = if block.is_output(i) {
                    code.patch(dim)
                } else {
                    code
                };
                vec![(line.replace('\t', "    "), style)]
            })
            .collect()
    } else {
        crate::ui::markdown::highlighted_code_block(
            &block.lines.join("\n"),
            language,
            Some(theme),
            loader,
            None,
        )
        .lines
        .into_iter()
        .map(|spans| {
            spans
                .0
                .into_iter()
                .map(|span| (span.content.replace('\t', "    "), code.patch(span.style)))
                .collect()
        })
        .collect()
    };
    highlighted
        .into_iter()
        .map(|spans| with_marks(spans, code.patch(marks)))
        .collect()
}

/// `spans` with their hidden characters as marks in `style`.
fn with_marks(spans: Vec<(String, Style)>, style: Style) -> Vec<(String, Style)> {
    let mut out: Vec<(String, Style)> = Vec::new();
    for (text, span_style) in spans {
        let mut plain = String::new();
        for ch in text.chars() {
            if chars::is_hidden(ch) {
                if !plain.is_empty() {
                    out.push((std::mem::take(&mut plain), span_style));
                }
                out.push((chars::mark(ch), style));
            } else {
                plain.push(ch);
            }
        }
        if !plain.is_empty() {
            out.push((plain, span_style));
        }
    }
    out
}

/// The editing view's results: after the opening fence of each block that has one, and the
/// summary after the title.
pub struct Results {
    labels: HashMap<usize, (String, Style)>,
}

/// Columns between the end of the line and the label.
const GAP: usize = 3;

impl Results {
    /// The decoration of a Folio document with results; `None` for any other.
    fn new(doc: &Document, theme: &Theme) -> Option<Self> {
        let path = doc.path()?;
        if !store::with(|runs| runs.has(path)) {
            return None;
        }
        let runnable = runnable_of(doc);
        let (mut labels, summary) = store::with(|runs| labels(theme, runs, path, &runnable));
        if let (Some(summary), Some(title)) = (summary, runnable.title) {
            labels.entry(title).or_insert(summary);
        }
        (!labels.is_empty()).then_some(Self { labels })
    }

    /// The label of the document's line `line` (for tests).
    pub fn label(&self, line: usize) -> Option<&str> {
        self.labels.get(&line).map(|(text, _)| text.as_str())
    }
}

/// The results of a Folio document's shell blocks, after their opening fences.
pub(crate) fn results(event: &mut LineEnds) {
    if let Some(results) = Results::new(event.doc, &event.editor.theme) {
        event.decorations.add_decoration(results);
    }
}

impl Decoration for Results {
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
        let Some((text, style)) = self.labels.get(&pos.doc_line) else {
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
        let x = renderer.viewport.x + start_in_view as u16;
        let style = *style;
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

/// The editing view's results of the document `doc`, for tests: by line.
pub fn editing_labels(editor: &Editor, doc: DocumentId) -> Vec<(usize, String)> {
    let Some(document) = editor.document(doc) else {
        return Vec::new();
    };
    let Some(results) = Results::new(document, &editor.theme) else {
        return Vec::new();
    };
    let mut labels: Vec<(usize, String)> = results
        .labels
        .into_iter()
        .map(|(line, (text, _))| (line, text))
        .collect();
    labels.sort();
    labels
}
