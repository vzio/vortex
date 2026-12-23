//! Thread cursors: in debug mode every thread is drawn as a cursor on the line where it is.
//!
//! - The places are the ones the engine records: the last hit of each thread on the lineline, or
//!   in rewind its last hit at the stop shown. Nothing is asked of the adapter. Where no hidden
//!   breakpoints count the lines, only the threads whose frames are loaded have a place.
//! - A thread is drawn at the start of the text of its line, in every window that shows the file.
//!   Several on one line stand side by side, each with its mark in place of the character under
//!   it: `1` to `9`, `a` to `z`, `A` to `Z`, in the order the threads were first seen, and `+` for
//!   the ones that don't fit. The one followed comes first.
//! - While the program runs at full speed nothing is drawn: the places would be old ones.
//! - A thread without a place, or in code playback doesn't follow, is only counted, on the bar.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use vortex_core::{doc_formatter::FormattedGrapheme, Position, RopeSlice};
use vortex_dap::registry::DebugAdapterId;
use vortex_view::{
    debug::{
        engine::EngineKind,
        lineline::Counter,
        spectator::{OriginRules, ThreadKey},
        Status,
    },
    graphics::{Modifier, Rect, Style, UnderlineStyle},
    input::{MouseButton, MouseEventKind},
    theme::DashboardCharset,
    Document, Editor, Theme, View,
};

use super::{playback, rewind, threads};
use crate::events::{BeforeInput, BeforeWindows, LineEnds};
use crate::ui::{document::TextRenderer, text_decorations::Decoration};

/// The marks of the threads, by their index in the lineline's table.
const MARKS: &[u8] = b"123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// The last cell of a line with more threads than fit.
const MORE: char = '+';

#[derive(Debug, Clone, PartialEq, Eq)]
struct ThreadCursor {
    key: ThreadKey,
    /// Its index in the lineline's table of threads.
    index: usize,
    /// 0-based.
    line: usize,
    main: bool,
    followed: bool,
    frozen: bool,
}

/// Threads by their index on the lineline, each with its last hit.
type Places = Vec<(usize, Option<Counter>)>;

/// The cursors of the frame being drawn.
#[derive(Default)]
struct Cursors {
    /// By file, each in the order they are drawn in: by line, the followed thread first.
    files: Vec<(PathBuf, Vec<ThreadCursor>)>,
    hidden: usize,
    /// Where the threads were at the counter rewind shows: read from the record once.
    then: Option<(Counter, Places)>,
    /// The cells drawn, for the mouse.
    cells: RefCell<Vec<(u16, u16, ThreadKey)>>,
}

/// The mark of the thread at `index` of the lineline's table; `None` past the last one.
fn mark(index: usize) -> Option<char> {
    MARKS.get(index).map(|mark| *mark as char)
}

/// The number of a thread as its cursor shows it, for the picker: past the marks, the number.
pub fn number(editor: &Editor, key: ThreadKey) -> String {
    match editor.debug.engine.record.thread_index(key) {
        Some(index) => match mark(index as usize) {
            Some(mark) => mark.to_string(),
            None => (index + 1).to_string(),
        },
        None => String::new(),
    }
}

/// How many threads exist whose place isn't drawn.
pub fn hidden(editor: &Editor) -> usize {
    let cursors = editor.extensions.get::<Cursors>();
    cursors.map_or(0, |cursors| cursors.hidden)
}

pub(crate) fn is_on(editor: &Editor) -> bool {
    editor.debug.mode_on()
}

pub(crate) fn before_windows(event: &mut BeforeWindows) {
    let editor = &mut *event.editor;
    let mut cursors = editor.extensions.remove::<Cursors>().unwrap_or_default();
    cursors.files.clear();
    cursors.hidden = 0;
    cursors.cells.get_mut().clear();
    if editor.config().debugger.thread_cursors {
        cursors.place(editor);
    } else {
        cursors.then = None;
    }
    editor.extensions.insert(cursors);
}

/// Whether the program runs without its lines being counted.
fn at_full_speed(editor: &Editor) -> bool {
    let debug = &editor.debug;
    debug.engine.full_speed.is_some()
        || (matches!(debug.status, Status::Running)
            && !debug.spectator.is_playing()
            && debug.spectator.step.is_none())
}

impl Cursors {
    fn place(&mut self, editor: &Editor) {
        match editor.debug.spectator.history.current() {
            Some(snapshot) => {
                let key = snapshot.key;
                let counter = snapshot
                    .seen
                    .filter(|_| editor.debug.engine.kind == EngineKind::Breakpoints);
                let Some(counter) = counter else {
                    // a stop that isn't on the lineline: only its own thread is known
                    self.then = None;
                    self.add_followed(editor, key);
                    return;
                };
                if self.then.as_ref().is_none_or(|(at, _)| *at != counter) {
                    let places = editor.debug.engine.record.places_at(counter);
                    self.then = Some((counter, places));
                }
                let (_, places) = self.then.take().expect("read above");
                self.add_all(editor, Some(key), true, places.iter().copied());
                self.then = Some((counter, places));
            }
            None => {
                self.then = None;
                if !super::bar::has_session(editor) || at_full_speed(editor) {
                    return;
                }
                let record = &editor.debug.engine.record;
                let places = record.places().map(|(id, hit)| (id, hit.map(|hit| hit.at)));
                self.add_all(editor, playback::spectated(editor), false, places);
            }
        }
        for (_, cursors) in &mut self.files {
            cursors.sort_by_key(|cursor| (cursor.line, !cursor.followed, cursor.index));
        }
    }

    fn add_all(
        &mut self,
        editor: &Editor,
        followed: Option<ThreadKey>,
        rewinding: bool,
        places: impl Iterator<Item = (usize, Option<Counter>)>,
    ) {
        let debug = &editor.debug;
        let record = &debug.engine.record;
        let mut rules: HashMap<DebugAdapterId, OriginRules> = HashMap::new();
        // the files are few, the threads may be many
        let mut shown: HashMap<(DebugAdapterId, &Path), bool> = HashMap::new();
        let mut files: HashMap<&Path, usize> = HashMap::new();
        for (index, at) in places {
            let Some(info) = record.thread(index as u16) else {
                continue;
            };
            let key = info.key;
            if followed == Some(key) {
                continue;
            }
            // without hidden breakpoints a thread runs on uncounted: only its frames say where
            // it is, and they go when it does
            let counted = rewinding || debug.engine.is_on(key.session);
            let place = match at.filter(|_| counted).and_then(|at| record.get(at)) {
                Some(hit) => hit.path.map(|path| (path, hit.line as usize)),
                None if rewinding => None,
                None => top_frame(editor, key),
            };
            let place = place.filter(|(path, _)| {
                *shown.entry((key.session, *path)).or_insert_with(|| {
                    let rules = rules
                        .entry(key.session)
                        .or_insert_with(|| playback::origin_rules(editor, key.session));
                    debug.spectator.follow.allows(rules.classify_path(path))
                })
            });
            let Some((path, line)) = place else {
                self.hidden += 1;
                continue;
            };
            let file = *files.entry(path).or_insert_with(|| {
                self.files.push((path.to_owned(), Vec::new()));
                self.files.len() - 1
            });
            self.files[file].1.push(ThreadCursor {
                key,
                index,
                line,
                main: record.main_thread == Some(key),
                followed: false,
                frozen: !rewinding && debug.spectator.is_frozen(key),
            });
        }
        if let Some(key) = followed {
            self.add_followed(editor, key);
        }
    }

    /// The thread followed is always drawn: at its first frame in code playback follows (one
    /// waiting in libc stands where it waits), else where it is, whatever code that is.
    fn add_followed(&mut self, editor: &Editor, key: ThreadKey) {
        let debug = &editor.debug;
        let snapshot = debug.spectator.history.current();
        let frames = match snapshot {
            Some(snapshot) => Some(&snapshot.frames),
            None => debug
                .adapters
                .get_client(key.session)
                .and_then(|client| client.stack_frames.get(&key.thread)),
        };
        let rules = playback::origin_rules(editor, key.session);
        let frame = frames.and_then(|frames| {
            frames
                .iter()
                .find(|frame| debug.spectator.follow.allows(rules.classify(frame)))
                .or(frames.first())
        });
        let frame = frame.or_else(|| match snapshot {
            Some(_) => None,
            None => editor.current_stack_frame(),
        });
        let Some((path, line)) = frame.and_then(place_of) else {
            self.hidden += 1;
            return;
        };
        let file = match self.files.iter().position(|(file, _)| file == path) {
            Some(file) => file,
            None => {
                self.files.push((path.to_owned(), Vec::new()));
                self.files.len() - 1
            }
        };
        let record = &debug.engine.record;
        self.files[file].1.push(ThreadCursor {
            key,
            index: record.thread_index(key).unwrap_or(0) as usize,
            line,
            main: record.main_thread == Some(key),
            followed: true,
            frozen: snapshot.is_none() && debug.spectator.is_frozen(key),
        });
    }
}

fn place_of(frame: &vortex_dap::StackFrame) -> Option<(&Path, usize)> {
    let path = frame.source.as_ref()?.path.as_deref()?;
    Some((path, frame.line.saturating_sub(1)))
}

/// Where a stopped thread is, if its frames are loaded.
fn top_frame(editor: &Editor, key: ThreadKey) -> Option<(&Path, usize)> {
    let client = editor.debug.adapters.get_client(key.session)?;
    client
        .stack_frames
        .get(&key.thread)?
        .first()
        .and_then(place_of)
}

/// The first character of `line` that isn't blank, or its start.
pub(crate) fn text_start(text: RopeSlice, line: usize) -> usize {
    let start = text.line_to_char(line);
    let blank = text
        .line(line)
        .chars()
        .position(|c| !c.is_whitespace())
        .unwrap_or(0);
    start + blank
}

struct Styles {
    main: Style,
    other: Style,
    followed: Style,
    frozen: Style,
    /// What a frozen thread alone on its line shows.
    ice: char,
}

impl Styles {
    fn new(theme: &Theme) -> Styles {
        let first = |scopes: &[&str]| scopes.iter().find_map(|scope| theme.try_get_exact(scope));
        let reversed = Style::default().add_modifier(Modifier::REVERSED);
        let patch = |modifier| Style::default().add_modifier(modifier);
        Styles {
            main: first(&["ui.debug.thread.main", "ui.cursor.normal", "ui.cursor"])
                .unwrap_or(reversed),
            other: first(&["ui.debug.thread.other"]).unwrap_or_else(|| {
                // underlined, to be told apart without colour
                first(&["ui.cursor.insert", "ui.cursor"])
                    .unwrap_or(reversed)
                    .underline_style(UnderlineStyle::Line)
            }),
            followed: first(&["ui.debug.thread.followed"]).unwrap_or(patch(Modifier::BOLD)),
            frozen: first(&["ui.debug.thread.frozen"]).unwrap_or(patch(Modifier::CROSSED_OUT)),
            ice: match theme.effects().dashboard_charset {
                DashboardCharset::Ascii => '*',
                _ => '❄',
            },
        }
    }

    fn of(&self, cursor: &ThreadCursor) -> Style {
        let mut style = if cursor.main { self.main } else { self.other };
        if cursor.followed {
            style = style.patch(self.followed);
        }
        if cursor.frozen {
            style = style.patch(self.frozen);
        }
        style
    }
}

/// The cursors of one window.
struct Drawing<'a> {
    /// By the character they stand at, in the order of the text.
    lines: Vec<(usize, &'a [ThreadCursor])>,
    /// Where those characters are drawn, from the top left corner of the text.
    found: Vec<(Position, &'a [ThreadCursor])>,
    styles: Styles,
    /// Your own cursor stays on top: where it is, asked once the text is drawn.
    yours: Option<(&'a Editor, &'a View, &'a Document)>,
    cells: &'a RefCell<Vec<(u16, u16, ThreadKey)>>,
}

pub(crate) fn draw(event: &mut LineEnds) {
    let (editor, doc) = (event.editor, event.doc);
    let Some(cursors) = editor.extensions.get::<Cursors>() else {
        return;
    };
    let Some((_, threads)) = cursors
        .files
        .iter()
        .find(|(path, _)| Some(path.as_path()) == doc.path())
    else {
        return;
    };
    let text = doc.text().slice(..);
    // only the lines in view: the first one is where the text drawn starts
    let first = text.char_to_line(doc.view_offset(event.view.id).anchor.min(text.len_chars()));
    let last = (first + event.view.inner_height()).min(text.len_lines().saturating_sub(1));
    let from = threads.partition_point(|cursor| cursor.line < first);
    let to = threads.partition_point(|cursor| cursor.line <= last);
    let lines: Vec<_> = threads[from..to.max(from)]
        .chunk_by(|a, b| a.line == b.line)
        .map(|group| (text_start(text, group[0].line), group))
        .collect();
    if lines.is_empty() {
        return;
    }
    event.decorations.add_decoration(Drawing {
        lines,
        found: Vec::new(),
        styles: Styles::new(&editor.theme),
        yours: (event.focused && editor.debug.viewing()).then_some((editor, event.view, doc)),
        cells: &cursors.cells,
    });
}

impl Drawing<'_> {
    fn next(&self, pos: usize) -> usize {
        let index = self.lines.partition_point(|(at, _)| *at < pos);
        self.lines.get(index).map_or(usize::MAX, |(at, _)| *at)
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
        if let Ok(index) = self.lines.binary_search_by_key(&at, |(at, _)| *at) {
            if renderer.column_in_bounds(grapheme.visual_pos.col, 1)
                && renderer.offset.row <= grapheme.visual_pos.row
            {
                let position = grapheme.visual_pos - renderer.offset;
                self.found.push((position, self.lines[index].1));
            }
        }
        self.next(at + 1)
    }

    fn finish_rendering(&mut self, renderer: &mut TextRenderer) {
        let area = renderer.viewport;
        let yours = self
            .yours
            .and_then(|(editor, view, doc)| editor.cursor_cache.get(view, doc));
        let mut cells = self.cells.borrow_mut();
        for (position, threads) in &self.found {
            if position.row >= area.height as usize {
                continue;
            }
            let y = area.y + position.row as u16;
            let room = area.width as usize - position.col;
            // what fits, and has a mark
            let marked = threads
                .iter()
                .take_while(|cursor| threads.len() == 1 || mark(cursor.index).is_some())
                .count();
            let all = marked == threads.len() && marked <= room;
            let shown = if all { marked } else { marked.min(room - 1) };
            for column in 0..shown + usize::from(!all) {
                let here = Position::new(position.row, position.col + column);
                if yours == Some(here) {
                    continue;
                }
                let x = area.x + here.col as u16;
                let Some(cursor) = threads[..shown].get(column) else {
                    renderer.set_string(x, y, &MORE.to_string(), self.styles.other);
                    continue;
                };
                let style = self.styles.of(cursor);
                let symbol = match threads.len() {
                    1 => cursor.frozen.then_some(self.styles.ice),
                    _ => mark(cursor.index),
                };
                match symbol {
                    Some(symbol) => renderer.set_string(x, y, &symbol.to_string(), style),
                    None => renderer.set_style(Rect::new(x, y, 1, 1), style),
                }
                cells.push((x, y, cursor.key));
            }
        }
    }
}

/// A click on a thread's cursor follows it. In rewind, it goes to the stop recorded of that
/// thread nearest to the one shown; with none, to the present.
pub(crate) fn before_input(event: &mut BeforeInput) {
    let vortex_view::input::Event::Mouse(mouse) = event.input else {
        return;
    };
    // a picker or a popup over the windows gets its clicks
    if event.taken
        || mouse.kind != MouseEventKind::Down(MouseButton::Left)
        || event.compositor.layer_count() > 1
    {
        return;
    }
    let editor = &mut *event.editor;
    let key = editor.extensions.get::<Cursors>().and_then(|cursors| {
        let cells = cursors.cells.borrow();
        cells
            .iter()
            .find(|(x, y, _)| (*x, *y) == (mouse.column, mouse.row))
            .map(|(_, _, key)| *key)
    });
    let Some(key) = key else {
        return;
    };
    event.taken = true;
    if let Some(mode) = editor.debug.mode.as_mut() {
        mode.viewing = false;
        mode.note = None;
    }
    let history = &editor.debug.spectator.history;
    let recorded = history
        .current()
        .and_then(|snapshot| history.nearest(snapshot.counter?, Some(key)))
        .filter(|index| history.stops[*index].key == key);
    match recorded {
        Some(index) => rewind::seek(editor, index),
        None => threads::spectate(editor, key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_has_one_character() {
        assert_eq!(mark(0), Some('1'));
        assert_eq!(mark(8), Some('9'));
        assert_eq!(mark(9), Some('a'));
        assert_eq!(mark(60), Some('Z'));
        assert_eq!(mark(61), None);
    }

    #[test]
    fn a_line_starts_at_its_text() {
        let text = vortex_core::Rope::from("a\n    b\n\n   \nc");
        let starts: Vec<usize> = (0..5)
            .map(|line| text_start(text.slice(..), line))
            .collect();
        assert_eq!(starts, [0, 6, 8, 9, 13]);
    }

    #[test]
    fn the_styles_differ_without_colour() {
        let theme = Theme::default();
        let styles = Styles::new(&theme);
        assert_eq!(styles.main.underline_style, None);
        assert_eq!(styles.other.underline_style, Some(UnderlineStyle::Line));
        assert!(styles.followed.add_modifier.contains(Modifier::BOLD));
        assert!(styles.frozen.add_modifier.contains(Modifier::CROSSED_OUT));
    }
}
