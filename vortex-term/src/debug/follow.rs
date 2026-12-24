//! Following a variable: the one under the panel's cursor shows its life, in the code (where it
//! is declared, written and read) and on the lineline (the stops where its value changed, and the
//! stops on lines that read it).
//!
//! - **Which variable.** A name can be shadowed, or be in several frames. The variable is the one
//!   of the selected frame: its thread, its function and the depth of the stack. Its places in the
//!   code are the language server's: every place where the name stands in the function belongs to
//!   the declaration the server says, and the declaration meant is the one that can be seen from
//!   the frame's line, or the one the adapter names (`x @ main.rs:3`, as lldb-dap does).
//! - **Requests.** One pair per choice ([`super::declarations`]), and one more for each other
//!   declaration of the same name in the function. They go out a moment after the choice, so that
//!   going down a list asks nothing. A place whose kind the server doesn't say is a use: nothing
//!   is guessed.
//! - **The stops** are read from the record of the stops (`vortex_view::debug::history`), each once.
//!   Only the ones of the same function at the same depth count.
//! - Nothing is here while no variable is followed: the state is an extension of the editor.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

use vortex_core::doc_formatter::FormattedGrapheme;
use vortex_dap::registry::DebugAdapterId;
use vortex_event::{cancelable_future, TaskController};
use vortex_view::{
    debug::{
        history::Snapshot, lineline::Counter, Section, Target, ThreadKey, Tree, VarNode, VarPath,
    },
    graphics::{Modifier, Rect, Style, UnderlineStyle},
    DocumentId, Editor, Theme,
};

use super::{
    bar::Glyph,
    declarations::{self, seen_from, Declaration, Kind},
    mode, names, panel, rewind,
};
use crate::events::{BeforeWindows, LineEnds};
use crate::job;
use crate::ui::{document::TextRenderer, text_decorations::Decoration};

/// How long a variable is chosen before the server is asked.
const SETTLED: Duration = Duration::from_millis(120);
/// Where the variable's value is found at a stop.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    /// In the scope with this name.
    Scope(String),
    /// A watch: the value in the top frame.
    Watch(String),
}

/// What makes two choices the same one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Chosen {
    name: String,
    /// The 1-based line of the declaration, when the adapter names it.
    declared: Option<usize>,
    source: Source,
    thread: ThreadKey,
    function: String,
    depth: usize,
}

/// The places in the code, for the version of the document they were asked for.
#[derive(Debug, Clone)]
struct Places {
    doc: DocumentId,
    version: i32,
    of: Declaration,
    /// The lines where each declaration of the name is the one seen, with whether it is ours;
    /// empty when there is no other declaration.
    seen: Vec<(Range<usize>, bool)>,
    /// The lines that read it.
    reads: BTreeSet<usize>,
}

/// The stops looked at so far.
#[derive(Debug, Clone, Default)]
struct Life {
    /// The first and the last step looked at.
    steps: Option<(usize, usize)>,
    /// How often stops were recorded again, when these were looked at.
    again: usize,
    /// The value at the last stop of the call.
    value: Option<String>,
    /// The steps of the stops where the value changed, and of the stops on lines that read it,
    /// with their place on the lineline.
    changes: Vec<(usize, Option<Counter>)>,
    reads: Vec<(usize, Option<Counter>)>,
}

/// The variable that is followed.
struct Follow {
    chosen: Chosen,
    /// The file and the 0-based line of the frame it was chosen in.
    file: Option<PathBuf>,
    line: usize,
    places: Option<Places>,
    life: Life,
    /// The requests on their way: another choice drops them.
    asking: TaskController,
}

/// `x @ main.rs:3` is `x`, declared on line 3 (lldb-dap, for a name that is shadowed).
pub fn split_name(name: &str) -> (&str, Option<usize>) {
    let Some((plain, place)) = name.split_once(" @ ") else {
        return (name, None);
    };
    let line = place.rsplit(':').next().and_then(|line| line.parse().ok());
    (plain, line)
}

pub(crate) fn is_on(editor: &Editor) -> bool {
    editor.extensions.get::<Follow>().is_some()
}

/// The name of the variable followed.
pub fn name(editor: &Editor) -> Option<&str> {
    let follow = editor.extensions.get::<Follow>()?;
    Some(&follow.chosen.name)
}

/// Session `session` ended: a variable of it isn't followed any more.
pub fn session_ended(editor: &mut Editor, session: DebugAdapterId) {
    let of_session = |follow: &Follow| follow.chosen.thread.session == session;
    if editor.extensions.get::<Follow>().is_some_and(of_session) {
        stop(editor);
    }
}

/// How many places it has in the code, once they are known.
pub fn places(editor: &Editor) -> Option<usize> {
    let follow = editor.extensions.get::<Follow>()?;
    Some(follow.places.as_ref()?.of.places.len())
}

/// The steps of the stops where the value changed.
pub fn changes(editor: &Editor) -> Vec<usize> {
    let follow = editor.extensions.get::<Follow>();
    follow.map_or(Vec::new(), |follow| {
        follow.life.changes.iter().map(|(step, _)| *step).collect()
    })
}

/// Stops following.
pub fn stop(editor: &mut Editor) {
    editor.extensions.remove::<Follow>();
}

/// The variable under the panel's cursor.
pub fn position(editor: &Editor) -> Option<VarPath> {
    if !matches!(editor.debug.section, Section::Variables | Section::Watch) {
        return None;
    }
    match panel::current_target(editor)? {
        Target::Var(path) => Some(path),
        _ => None,
    }
}

/// A key or a click in the panel moved its cursor from `before`: the variable under it is chosen,
/// when it is another one. On a field, the variable it is in.
pub fn cursor_moved(editor: &mut Editor, before: Option<VarPath>) {
    let Some(path) = position(editor) else {
        return;
    };
    if before.as_ref() != Some(&path) {
        choose(editor, &path);
    }
}

/// The panel got the focus: the variable under its cursor is chosen, unless one is followed.
pub fn panel_entered(editor: &mut Editor) {
    if is_on(editor) {
        return;
    }
    if let Some(path) = position(editor) {
        choose(editor, &path);
    }
}

/// Follows the variable at `path`: a scope, a register or an expression isn't one, and leaves the
/// one that is followed.
pub fn choose(editor: &mut Editor, path: &VarPath) {
    let (name, source) = match &path.tree {
        Tree::Scopes => {
            let [scope, name, ..] = path.names.as_slice() else {
                return;
            };
            (name, Source::Scope(scope.clone()))
        }
        Tree::Watch(_) => {
            let Some(expression) = path.names.first() else {
                return;
            };
            (expression, Source::Watch(expression.clone()))
        }
    };
    let (name, declared) = split_name(name);
    if !names::is_name(name) {
        return;
    }
    let history = &editor.debug.spectator.history;
    let (thread, frames, index) = match history.current() {
        Some(snapshot) => (snapshot.key, snapshot.frames.as_slice(), history.frame),
        None => {
            let Some(client) = editor.debug.adapters.get_active_client() else {
                return;
            };
            let Some(thread) = client.thread_id else {
                return;
            };
            let key = ThreadKey {
                session: client.id(),
                thread,
            };
            let frames = client
                .stack_frames
                .get(&thread)
                .map_or(&[][..], Vec::as_slice);
            (key, frames, client.active_frame.unwrap_or(0))
        }
    };
    let Some(frame) = frames.get(index) else {
        return;
    };
    let chosen = Chosen {
        name: name.to_owned(),
        declared,
        source,
        thread,
        function: frame.name.clone(),
        depth: frames.len() - index,
    };
    let file = frame.source.as_ref().and_then(|source| source.path.clone());
    let line = frame.line.saturating_sub(1);
    if editor
        .extensions
        .get::<Follow>()
        .is_some_and(|follow| follow.chosen == chosen)
    {
        return;
    }
    editor.extensions.insert(Follow {
        chosen,
        file,
        line,
        places: None,
        life: Life::default(),
        asking: TaskController::new(),
    });
    ask(editor);
}

// The places in the code

/// Asks the server for the places of the variable just chosen, once it stays chosen a moment.
fn ask(editor: &mut Editor) {
    let Some(follow) = editor.extensions.get_mut::<Follow>() else {
        return;
    };
    if follow.file.is_none() {
        return;
    }
    let handle = follow.asking.restart();
    tokio::spawn(async move {
        let settled = cancelable_future(tokio::time::sleep(SETTLED), &handle).await;
        if settled.is_none() {
            return;
        }
        job::dispatch(move |editor, _| {
            if handle.is_canceled() {
                return;
            }
            let Some(follow) = editor.extensions.get::<Follow>() else {
                return;
            };
            let file = follow.file.as_ref();
            let Some(doc) = file.and_then(|file| editor.document_by_path(file)) else {
                return;
            };
            let (doc, line, name) = (doc, follow.line, follow.chosen.name.clone());
            let text = doc.text();
            // the nearest one up to the frame's line is the likeliest to be the one meant
            let near = text.line_to_char((line + 1).min(text.len_lines()));
            let doc = doc.id();
            declarations::find(
                editor,
                doc,
                &name,
                line,
                near,
                handle,
                move |editor, found| settle(editor, doc, found),
            );
        })
        .await;
    });
}

/// The declarations are known: the places of the one that is meant are the variable's.
fn settle(editor: &mut Editor, id: DocumentId, found: Vec<Declaration>) {
    let Some(doc) = editor.document(id) else {
        return;
    };
    let Some(follow) = editor.extensions.get::<Follow>() else {
        return;
    };
    let known = found.iter().all(|declaration| declaration.at.is_some());
    let meant = match follow.chosen.declared {
        Some(line) => found
            .iter()
            .position(|declaration| declaration.line == Some(line - 1))
            .map(|index| (index, declarations::scopes(doc, &found, false))),
        None => declarations::meant(doc, &found, follow.line),
    };
    let Some((index, blocks)) = meant else {
        log::info!("the declaration of {} isn't known", follow.chosen.name);
        return;
    };
    let text = doc.text().slice(..);
    let of = found[index].clone();
    let reads = of
        .places
        .iter()
        .filter(|(_, kind)| matches!(kind, Kind::Read | Kind::Used))
        .map(|(range, _)| text.char_to_line(range.start))
        .collect();
    let seen = if found.len() > 1 && known {
        let lines: BTreeSet<usize> = blocks
            .iter()
            .flat_map(|(_, scope)| [scope.start, scope.start + 1, scope.end])
            .collect();
        let lines: Vec<usize> = lines.into_iter().collect();
        lines
            .windows(2)
            .map(|pair| (pair[0]..pair[1], seen_from(&blocks, pair[0]) == Some(index)))
            .collect()
    } else {
        Vec::new()
    };
    let places = Places {
        doc: id,
        version: doc.version(),
        of,
        seen,
        reads,
    };
    if let Some(follow) = editor.extensions.get_mut::<Follow>() {
        follow.places = Some(places);
        follow.life = Life::default();
    }
}

// The stops

/// A value with everything recorded inside it, to compare.
fn whole(node: &VarNode, text: &mut String, before: bool) {
    let value = match (&node.by_hand, before) {
        (Some(was), true) => was,
        _ => &node.value,
    };
    text.push_str(value);
    for child in node.children.iter().flatten() {
        text.push('\n');
        text.push_str(&child.name);
        text.push('=');
        whole(child, text, before);
    }
}

impl Follow {
    /// Whether the name means this variable on `line`, as far as is known.
    fn seen_on(&self, line: usize) -> bool {
        let Some(places) = &self.places else {
            return true;
        };
        places
            .seen
            .iter()
            .find(|(lines, _)| lines.contains(&line))
            .is_none_or(|(_, ours)| *ours)
    }

    /// The index of the variable's frame at a stop.
    fn frame(&self, stop: &Snapshot) -> Option<usize> {
        if stop.key != self.chosen.thread {
            return None;
        }
        let index = stop.frames.len().checked_sub(self.chosen.depth)?;
        (stop.frames.get(index)?.name == self.chosen.function).then_some(index)
    }

    /// The variable at a stop, if it was recorded and is certainly this one.
    fn node<'a>(&self, stop: &'a Snapshot, index: usize) -> Option<&'a VarNode> {
        let line = stop.frames[index].line.saturating_sub(1);
        let node = match &self.chosen.source {
            Source::Watch(expression) => {
                if index != 0 || !self.seen_on(line) {
                    return None;
                }
                let watch = stop.watches.iter().find(|w| &w.expression == expression)?;
                watch.node.as_ref()?
            }
            Source::Scope(scope) => {
                let scopes = stop.scopes.get(index)?.as_ref()?;
                let scope = scopes.iter().find(|node| &node.name == scope)?;
                let declared = self.chosen.declared.or_else(|| {
                    let line = self.places.as_ref()?.of.line?;
                    Some(line + 1)
                });
                let mut nodes = scope
                    .children
                    .iter()
                    .flatten()
                    .map(|node| (split_name(&node.name), node))
                    .filter(|((name, _), _)| *name == self.chosen.name)
                    .filter(|((_, line), _)| {
                        line.is_none() || declared.is_none() || *line == declared
                    });
                let ((_, named), node) = nodes.next()?;
                // two with the same name: which is which isn't said
                if nodes.next().is_some() || (named.is_none() && !self.seen_on(line)) {
                    return None;
                }
                node
            }
        };
        (!node.error).then_some(node)
    }

    /// Looks at the stops recorded since the last time.
    fn catch_up<'a>(&mut self, stops: impl Iterator<Item = &'a Snapshot> + Clone, again: usize) {
        let Some(first) = stops.clone().next().map(|stop| stop.step) else {
            self.life = Life::default();
            return;
        };
        if self.life.again != again {
            self.life = Life {
                again,
                ..Life::default()
            };
        }
        if self.life.steps.is_some_and(|(from, _)| from < first) {
            self.life.changes.retain(|(step, _)| *step >= first);
            self.life.reads.retain(|(step, _)| *step >= first);
        }
        let seen = self.life.steps.map_or(0, |(_, last)| last);
        let mut last = seen;
        for stop in stops {
            if stop.step <= seen {
                continue;
            }
            last = stop.step;
            if stop.key != self.chosen.thread {
                continue;
            }
            let Some(index) = self.frame(stop) else {
                // the call returned, or another function took its place
                self.life.value = None;
                continue;
            };
            let line = stop.frames[index].line.saturating_sub(1);
            if index == 0 && self.seen_on(line) {
                let reads = |places: &Places| places.reads.contains(&line);
                if self.places.as_ref().is_some_and(reads) {
                    self.life.reads.push((stop.step, stop.counter));
                }
            }
            let Some(node) = self.node(stop, index) else {
                continue;
            };
            // what the program brought there, and what it went on with
            let (mut came, mut went) = (String::new(), String::new());
            whole(node, &mut came, true);
            whole(node, &mut went, false);
            if self.life.value.as_ref().is_some_and(|value| *value != came) {
                self.life.changes.push((stop.step, stop.counter));
            }
            self.life.value = Some(went);
        }
        self.life.steps = Some((first, last));
    }
}

/// Looks at the new stops.
fn update(editor: &mut Editor) {
    let Some(mut follow) = editor.extensions.remove::<Follow>() else {
        return;
    };
    let history = &editor.debug.spectator.history;
    // at most the history's stops, the new ones only: they are the last
    let from = follow
        .life
        .steps
        .filter(|_| follow.life.again == history.again);
    let start = from.map_or(0, |(_, last)| {
        history.stops.partition_point(|stop| stop.step <= last)
    });
    let new = history.stops.range(start.min(history.stops.len())..);
    let oldest = history.stops.front();
    if start == 0 {
        follow.catch_up(history.stops.iter(), history.again);
    } else if start < history.stops.len() {
        follow.catch_up(oldest.into_iter().chain(new), history.again);
    }
    editor.extensions.insert(follow);
}

pub(crate) fn before_windows(event: &mut BeforeWindows) {
    update(event.editor);
}

/// The marks of the variable for the lineline of `thread`.
pub fn marks(editor: &Editor, thread: Option<ThreadKey>) -> Vec<(Counter, Glyph)> {
    let Some(follow) = editor
        .extensions
        .get::<Follow>()
        .filter(|follow| thread == Some(follow.chosen.thread))
    else {
        return Vec::new();
    };
    let of = |stops: &[(usize, Option<Counter>)], glyph| {
        let counters = stops.iter().filter_map(|(_, counter)| *counter);
        counters.map(|counter| (counter, glyph)).collect::<Vec<_>>()
    };
    let mut marks = of(&follow.life.reads, Glyph::Read);
    marks.extend(of(&follow.life.changes, Glyph::Write));
    marks
}

/// `n` and `N`: goes to the next or the previous stop where the value changed, into rewind when it
/// is in the past.
pub fn go_to_change(editor: &mut Editor, forward: bool) {
    update(editor);
    let Some(follow) = editor.extensions.get::<Follow>() else {
        return;
    };
    let history = &editor.debug.spectator.history;
    let here = history.current().or(history.stops.back());
    let here = here.map_or(0, |stop| stop.step);
    let mut changes = follow.life.changes.iter().map(|(step, _)| *step);
    let step = if forward {
        changes.find(|step| *step > here)
    } else {
        changes.rev().find(|step| *step < here)
    };
    let stop = step.and_then(|step| history.stops.iter().position(|stop| stop.step == step));
    let Some(stop) = stop else {
        let name = &follow.chosen.name;
        let note = match forward {
            true => format!("{name}: no change recorded after this"),
            false => format!("{name}: no change recorded before this"),
        };
        mode::answer(editor, note);
        return;
    };
    rewind::seek(editor, stop);
}

// Drawing

struct Styles {
    declared: Style,
    written: Style,
    read: Style,
    used: Style,
}

impl Styles {
    /// Told apart without colour, and where every underline looks the same.
    fn new(theme: &Theme) -> Self {
        let style = |scope: &str, modifiers, underline| {
            theme.try_get_exact(scope).unwrap_or_else(|| {
                Style::default()
                    .add_modifier(modifiers)
                    .underline_style(underline)
            })
        };
        Self {
            declared: style(
                "ui.debug.variable.declared",
                Modifier::BOLD | Modifier::ITALIC,
                UnderlineStyle::DoubleLine,
            ),
            written: style(
                "ui.debug.variable.written",
                Modifier::BOLD,
                UnderlineStyle::Line,
            ),
            read: style(
                "ui.debug.variable.read",
                Modifier::empty(),
                UnderlineStyle::Dotted,
            ),
            used: style(
                "ui.debug.variable.used",
                Modifier::ITALIC,
                UnderlineStyle::Dashed,
            ),
        }
    }

    fn of(&self, kind: Kind) -> Style {
        match kind {
            Kind::Declared => self.declared,
            Kind::Written => self.written,
            Kind::Read => self.read,
            Kind::Used => self.used,
        }
    }
}

/// The places of the variable in one window.
struct Drawing<'a> {
    places: &'a [(Range<usize>, Kind)],
    /// The cells of the places: the column and the row in the text, and the width.
    found: Vec<(usize, usize, usize, Kind)>,
    styles: Styles,
}

pub(crate) fn draw(event: &mut LineEnds) {
    let Some(places) = event
        .editor
        .extensions
        .get::<Follow>()
        .and_then(|follow| follow.places.as_ref())
    else {
        return;
    };
    // after an edit the places would be off
    if places.doc != event.doc.id() || places.version != event.doc.version() {
        return;
    }
    event.decorations.add_decoration(Drawing {
        places: &places.of.places,
        found: Vec::new(),
        styles: Styles::new(&event.editor.theme),
    });
}

impl Drawing<'_> {
    fn next(&self, pos: usize) -> usize {
        let index = self.places.partition_point(|(range, _)| range.end <= pos);
        self.places
            .get(index)
            .map_or(usize::MAX, |(range, _)| range.start.max(pos))
    }
}

impl Decoration for Drawing<'_> {
    fn reset_pos(&mut self, pos: usize) -> usize {
        self.next(pos)
    }

    fn decorate_grapheme(
        &mut self,
        renderer: &mut TextRenderer,
        grapheme: &FormattedGrapheme,
    ) -> usize {
        let at = grapheme.char_idx;
        let index = self.places.partition_point(|(range, _)| range.end <= at);
        if let Some((_, kind)) = self
            .places
            .get(index)
            .filter(|(range, _)| range.start <= at)
        {
            let (position, width) = (grapheme.visual_pos, grapheme.width());
            if width > 0
                && renderer.column_in_bounds(position.col, width)
                && renderer.offset.row <= position.row
            {
                self.found.push((position.col, position.row, width, *kind));
            }
        }
        self.next(at + 1)
    }

    fn finish_rendering(&mut self, renderer: &mut TextRenderer) {
        let area = renderer.viewport;
        for (column, row, width, kind) in &self.found {
            if row - renderer.offset.row >= area.height as usize {
                continue;
            }
            let x = area.x + (column - renderer.offset.col) as u16;
            let cells = Rect::new(x, *row as u16, *width as u16, 1);
            renderer.set_style(cells, self.styles.of(*kind));
        }
    }
}
