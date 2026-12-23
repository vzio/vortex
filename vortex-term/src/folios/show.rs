//! What render mode draws for a Folio document (see docs/guide/codex/folio-documents.md), and where
//! `Enter` on its snippets and references goes.
//!
//! - **The pin** shows as `pinned at a1b2c3d` (`+ uncommitted`).
//! - **A snippet** shows its caption (the reference and the pin) as a link, its mark (`changed
//!   since a1b2c3d`, `gone since a1b2c3d`) in its theme scope, then its lines as they were at the
//!   pin, highlighted; `T` on it shows today's lines instead (caption `· today`), and back.
//!   Captured text shows as the snippet's lines, not as a code block of its own.
//! - **A reference** in a sentence is a link.
//! - **A diagram block** is drawn as the Folio window draws it: compared with today's facts when
//!   Codex's model has those of all of its items (never asked for here: opening a document opens
//!   no Codex), else as it stored, with a quiet `not compared yet` under it. The lines of the
//!   block that weren't read show dimmed under it, with why.
//!
//! Everything is read when the page is laid out (the buffer changed, the width, Codex's facts);
//! nothing is written.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use vortex_codex_layout::block;
use vortex_codex_layout::folio as layout;
use vortex_view::graphics::{Modifier, Style};
use vortex_view::{Editor, Theme};

use super::doc::{self, Reference};
use super::pin::{self, Git, Mark};
use crate::codex::session;
use crate::markdown_view::parse::{Additions, Snippet};

/// A diagram block, drawn.
struct Drawn {
    folio: layout::Folio,
    problems: Vec<block::Problem>,
    /// Compared with today's facts.
    compared: bool,
    /// The document has a pin (a document never saved compares nothing).
    pinned: bool,
}

/// What a Folio document adds to its page, read for one layout.
pub struct Page {
    theme: Theme,
    /// Each line's first byte in the source.
    starts: Vec<usize>,
    snippets: HashMap<usize, Snippet>,
    swallowed: HashSet<usize>,
    diagrams: HashMap<usize, Drawn>,
    pin: Option<(usize, String)>,
    /// The runnable blocks, by the line of their fence.
    runs: HashMap<usize, crate::markdown_view::parse::Run>,
    summary: Option<(String, Style)>,
}

/// Counts what render mode's drawing of a Folio document depends on beside its text: Codex's
/// facts and the Folio window. A page laid out for another count is laid out again.
pub fn generation(editor: &Editor) -> u64 {
    let codex = session::with(editor, |session| {
        let folio = session.folio.as_ref().map_or(0, |state| state.version);
        session.version.wrapping_mul(1_000_003).wrapping_add(folio)
    })
    .unwrap_or(0);
    codex
        .wrapping_mul(31)
        .wrapping_add(super::runs::store::generation(editor))
        .wrapping_mul(31)
        .wrapping_add(super::repin::generation(editor))
}

impl Page {
    /// Reads the document `text` at `path` (a Folio document), with the snippets whose lines
    /// are in `today` shown as they are today.
    pub fn new(editor: &Editor, path: &Path, text: &str, today: &HashSet<usize>) -> Option<Self> {
        let root = pin::root_of(path)?;
        let parsed = doc::parse(text);
        let git = Git::of(editor, &root);
        let theme = editor.theme.clone();
        let mut starts = vec![0];
        starts.extend(
            text.match_indices('\n')
                .map(|(at, _)| at + 1)
                .filter(|&at| at < text.len()),
        );
        let repinning = super::repin::label(editor, path);
        let pin = parsed.pin.as_ref().map(|pin| {
            let mut shown = format!("pinned at {}", pin.short());
            if pin.uncommitted {
                shown.push_str(" + uncommitted");
            }
            if let Some(label) = &repinning {
                shown.push_str(" · ");
                shown.push_str(label);
            }
            (pin.line, shown)
        });
        let mut snippets = HashMap::new();
        let mut swallowed = HashSet::new();
        for snippet in &parsed.snippets {
            if let Some(captured) = &snippet.captured {
                // its fence: the first line of its lines that isn't blank
                swallowed.extend(captured.lines.clone());
            }
            let symbol = match &snippet.reference {
                Reference::Symbol { path } => super::commands::symbol_lines(editor, &root, path),
                Reference::Lines { .. } => None,
            };
            let shown = pin::show(editor, &git, parsed.pin.as_ref(), snippet, symbol);
            let language = snippet
                .captured
                .as_ref()
                .map(|captured| captured.language.clone())
                .filter(|language| !language.is_empty())
                .or_else(|| pin::language_of(editor, &shown.file))
                .unwrap_or_default();
            let mark_style = |mark: &Mark| match mark {
                Mark::Changed(_) => theme.codex_mark("changed"),
                Mark::Gone(_) => theme.codex_mark("gone"),
                Mark::Missing(_) => theme.get("ui.text.inactive"),
            };
            let shown_today = today.contains(&snippet.line);
            let (caption, text, mark) = if shown_today {
                let mark = match &shown.today {
                    Some(_) => None,
                    None => Some(("gone today".to_string(), theme.codex_mark("gone"))),
                };
                (
                    format!("{} · today", snippet.reference.text()),
                    shown.today_text.clone(),
                    mark,
                )
            } else {
                let mark = shown
                    .mark
                    .as_ref()
                    .map(|mark| (mark.text(), mark_style(mark)));
                (shown.caption.clone(), shown.text.clone(), mark)
            };
            snippets.insert(
                snippet.line,
                Snippet {
                    caption,
                    mark,
                    language,
                    text,
                    target: snippet.reference.text(),
                },
            );
        }
        let mut diagrams = HashMap::new();
        for (index, diagram) in parsed.diagrams.iter().enumerate() {
            let (block, problems) = block::parse(&diagram.text);
            let (folio, compared) =
                folio_of(editor, &root, path, index, &block, parsed.pin.is_some());
            diagrams.insert(
                diagram.fence,
                Drawn {
                    folio,
                    problems,
                    compared,
                    pinned: parsed.pin.is_some(),
                },
            );
        }
        let (runs, mut summary) = runs_of(editor, path, text);
        // without a pin to say it beside
        if let Some(label) = repinning.filter(|_| parsed.pin.is_none()) {
            summary = Some((label, theme.get("ui.text.inactive")));
        }
        Some(Self {
            theme,
            starts,
            snippets,
            swallowed,
            diagrams,
            pin,
            runs,
            summary,
        })
    }

    /// The line of the source byte `at`.
    fn line(&self, at: usize) -> usize {
        self.starts
            .partition_point(|&start| start <= at)
            .saturating_sub(1)
    }
}

/// The runnable blocks of the document `text` at `path` as its page shows them, by the line of
/// their fence: a caption (the shell; the last run's result), then the lines; and the summary of
/// the runs, for under the title.
fn runs_of(
    editor: &Editor,
    path: &Path,
    text: &str,
) -> (
    HashMap<usize, crate::markdown_view::parse::Run>,
    Option<(String, Style)>,
) {
    use super::runs::{blocks, draw, store};
    let runnable = blocks::read(text);
    if runnable.blocks.is_empty() {
        return (HashMap::new(), None);
    }
    let theme = &editor.theme;
    let styles = crate::markdown_view::parse::Styles::new(theme);
    let loader = editor.syn_loader.load();
    let (labels, summary) = store::with(editor, |runs| draw::labels(theme, runs, path, &runnable));
    let marks = draw::mark_style(theme);
    let shown = runnable
        .blocks
        .iter()
        .map(|block| {
            let mut caption = vec![(block.tag.name().to_string(), styles.dim)];
            if let Some((label, style)) = labels.get(&block.fence) {
                caption.push((" · ".to_string(), styles.dim));
                caption.push((label.clone(), *style));
            }
            let lines = draw::lines(block, styles.code_block, styles.dim, marks, theme, &loader);
            (
                block.fence,
                crate::markdown_view::parse::Run { caption, lines },
            )
        })
        .collect();
    (shown, summary)
}

/// The Folio a diagram block draws: the Folio window's own when it is bound to this block, else
/// made from the block with Codex's facts if it has them (compared when it has all of its items'
/// and the document has a pin). Never asks for any.
fn folio_of(
    editor: &Editor,
    root: &Path,
    path: &Path,
    index: usize,
    diagram: &block::Diagram,
    pinned: bool,
) -> (layout::Folio, bool) {
    let made = session::with(editor, |session| {
        if session.root != root {
            return None;
        }
        if let Some(state) = &session.folio {
            if let Some(binding) = &state.binding {
                if binding.path == path && binding.index == index && binding.diagram == *diagram {
                    return Some((state.folio.clone(), binding.compared));
                }
            }
        }
        let seen = crate::codex::folio::Seen::of(session)?;
        let map = seen.map;
        let complete = pinned && seen.behind == 0 && {
            let folio = super::diagram::folio_of(
                diagram,
                Some(super::diagram::Today {
                    graph: &map.graph,
                    complete: false,
                }),
            );
            crate::codex::folio::facts_in(&seen, editor, &folio)
        };
        let mut folio = super::diagram::folio_of(
            diagram,
            Some(super::diagram::Today {
                graph: &map.graph,
                complete,
            }),
        );
        if complete {
            seen.mark(editor, &mut folio, true);
        }
        Some((folio, complete))
    })
    .flatten();
    made.unwrap_or_else(|| (super::diagram::folio_of(diagram, None), false))
}

impl Additions for Page {
    fn snippet(&self, at: usize) -> Option<Snippet> {
        let snippet = self.snippets.get(&self.line(at))?;
        Some(Snippet {
            caption: snippet.caption.clone(),
            mark: snippet.mark.clone(),
            language: snippet.language.clone(),
            text: snippet.text.clone(),
            target: snippet.target.clone(),
        })
    }

    fn swallowed(&self, at: usize) -> bool {
        self.swallowed.contains(&self.line(at))
    }

    fn diagram(&self, at: usize, width: usize) -> Option<Vec<Vec<(String, Style)>>> {
        let drawn = self.diagrams.get(&self.line(at))?;
        Some(draw(&self.theme, drawn, width))
    }

    fn html(&self, at: usize) -> Option<(String, Style)> {
        let (line, shown) = self.pin.as_ref()?;
        (*line == self.line(at)).then(|| (shown.clone(), self.theme.get("ui.text.inactive")))
    }

    fn references(&self, text: &str) -> Vec<(Range<usize>, String)> {
        doc::references(text)
            .into_iter()
            .map(|(range, reference)| (range, reference.text()))
            .collect()
    }

    fn runnable(&self, at: usize, _code: Style) -> Option<crate::markdown_view::parse::Run> {
        let run = self.runs.get(&self.line(at))?;
        Some(crate::markdown_view::parse::Run {
            caption: run.caption.clone(),
            lines: run.lines.clone(),
        })
    }

    fn summary(&self) -> Option<(String, Style)> {
        self.summary.clone()
    }
}

/// A diagram block's lines: the drawing, its legend, what wasn't read, and a note when it isn't
/// compared with today's facts yet.
fn draw(theme: &Theme, drawn: &Drawn, width: usize) -> Vec<Vec<(String, Style)>> {
    let dim = theme
        .get("ui.text.inactive")
        .patch(Style::default().add_modifier(Modifier::DIM));
    let mut lines: Vec<Vec<(String, Style)>> = Vec::new();
    if drawn.folio.is_empty() {
        lines.push(vec![("(an empty diagram)".to_string(), dim)]);
    } else {
        let page = layout::page(&drawn.folio, width, usize::MAX / 4);
        let sheet = &page.sheet;
        for y in 0..sheet.height {
            let mut line: Vec<(String, Style)> = Vec::new();
            for x in 0..sheet.width {
                let mark = sheet.get(x, y);
                let style = crate::codex::folio::ink_style(theme, mark.ink);
                match line.last_mut() {
                    Some((text, last)) if *last == style => text.push(mark.ch),
                    _ => line.push((mark.ch.to_string(), style)),
                }
            }
            lines.push(line);
        }
        let legend = layout::legend(&page);
        if !legend.is_empty() {
            lines.push(vec![(legend, theme.get("ui.text.inactive"))]);
        }
    }
    for problem in &drawn.problems {
        lines.push(vec![(
            format!(
                "line {}: {} ({})",
                problem.line + 1,
                problem.text,
                problem.why
            ),
            dim,
        )]);
    }
    let anything = !drawn.folio.is_empty();
    if drawn.pinned && !drawn.compared && anything {
        lines.push(vec![(
            "not compared yet · space o asks for its facts".to_string(),
            dim,
        )]);
    }
    lines
}

/// `Enter` on a snippet or a reference of the document at `from`: the file today at the lines it
/// names, mapped from the pin (the nearest line when they are gone); the file at the pin when it
/// is gone. A symbol at its lines when Codex has read it, else its file.
pub fn follow(cx: &mut crate::commands::Context, from: &Path, place: &str) {
    let editor = &mut *cx.editor;
    let Some(root) = pin::root_of(from) else {
        return;
    };
    let Some(reference) = doc::reference(place) else {
        editor.set_error(format!("Not a place: {place}"));
        return;
    };
    let text = editor
        .document_by_path(from)
        .map(|doc| doc.text().to_string())
        .unwrap_or_default();
    let parsed = doc::parse(&text);
    let file = root.join(reference.file());
    let symbol = match &reference {
        Reference::Symbol { path } => super::commands::symbol_lines(editor, &root, path),
        Reference::Lines { .. } => None,
    };
    let git = Git::of(editor, &root);
    let captured = parsed
        .snippets
        .iter()
        .find(|snippet| snippet.reference == reference)
        .and_then(|snippet| snippet.captured.clone());
    let snippet = doc::Snippet {
        line: 0,
        reference: reference.clone(),
        captured,
    };
    let shown = pin::show(editor, &git, parsed.pin.as_ref(), &snippet, symbol);
    if shown.file_gone {
        match (&parsed.pin, &reference) {
            (Some(pin), Reference::Lines { lines, .. }) => {
                open_at_pin(cx, &root, &file, &pin.commit, lines.clone())
            }
            _ => cx
                .editor
                .set_error(format!("{} isn't there today", reference.file())),
        }
        return;
    }
    let line = shown.today.map_or(shown.nearest, |today| today.start);
    crate::codex::open_file(editor, &file, Some(line as usize));
}

/// The file as it was at the pin's commit (a past version, read-only), at `lines`.
fn open_at_pin(
    cx: &mut crate::commands::Context,
    root: &Path,
    file: &Path,
    commit: &str,
    lines: Range<u32>,
) {
    let info = vortex_vcs::CommitInfo {
        id: commit.to_string(),
        short_id: doc::short(commit).to_string(),
        summary: String::new(),
        author: String::new(),
        date: String::new(),
    };
    let request = crate::past::Request {
        cwd: root.to_path_buf(),
        source: crate::past::Source::Commits {
            oldest: info.clone(),
            newest: info,
            path: file.to_path_buf(),
            old_path: file.to_path_buf(),
        },
        side: crate::past::Side::After,
        place: crate::past::Place::Lines(vec![lines]),
    };
    cx.jobs.callback(async move {
        let call = move |editor: &mut Editor, compositor: &mut crate::compositor::Compositor| {
            crate::past::open(editor, compositor, request, crate::past::From::Lists)
        };
        Ok(crate::job::Callback::EditorCompositor(Box::new(call)))
    });
}

/// A row of `:folio-open`'s picker.
#[derive(Clone)]
pub struct Row {
    pub path: PathBuf,
    pub title: String,
    pub name: String,
    pub counts: String,
}

/// `:folio-open`'s picker: the repository's documents by title, with their counts.
pub fn picker(editor: &Editor) -> Option<crate::ui::Picker<Row, ()>> {
    use crate::ui::PickerColumn;
    let (_, entries) = super::commands::documents(editor);
    if entries.is_empty() {
        return None;
    }
    let rows: Vec<Row> = entries
        .iter()
        .map(|entry| Row {
            path: entry.path.clone(),
            title: entry.title.clone(),
            name: entry.name.clone(),
            counts: counts(entry.doc.diagrams.len(), entry.doc.snippets.len()),
        })
        .collect();
    let columns = [
        PickerColumn::new("title", |row: &Row, _| row.title.as_str().into()),
        PickerColumn::new("name", |row: &Row, _| row.name.as_str().into()),
        PickerColumn::new("", |row: &Row, _| row.counts.as_str().into()),
    ];
    let picker = crate::ui::Picker::new(columns, 0, rows, (), |cx, row: &Row, action| {
        if let Err(error) = cx.editor.open(&row.path, action) {
            cx.editor.set_error(error.to_string());
        }
    })
    .with_preview(|_editor, row: &Row| Some((row.path.as_path().into(), None)));
    Some(picker)
}

/// `2 diagrams · 3 snippets`.
pub fn counts(diagrams: usize, snippets: usize) -> String {
    let plural = |n: usize, one: &str| match n {
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    };
    format!(
        "{} · {}",
        plural(diagrams, "diagram"),
        plural(snippets, "snippet")
    )
}
