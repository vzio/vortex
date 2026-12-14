//! History and bookmarks in the terminal UI (this fork): `ga`, the history picker (`gA`),
//! showing a screen again, and the bookmark commands and picker. What a jump records and how history
//! toggles are in `vortex_view::history`; bookmarks are in `vortex_view::bookmarks`.

use std::path::PathBuf;

use vortex_core::Selection;
use vortex_view::{
    align_view,
    bookmarks::{At, Bookmark, Direction},
    history::{Jump, Place},
    keyboard::{KeyCode, KeyModifiers},
    Align, DocumentId, Editor,
};

use crate::{
    commands::Context,
    compositor::Compositor,
    ctrl, job,
    ui::{self, overlay::overlaid, Picker, PickerColumn},
};

/// `ga`: toggles like alt-tab between where you are and the newest place of the focused
/// view's history; a count goes to an older one.
pub fn toggle(cx: &mut Context) {
    let count = cx.count();
    cx.callback.push(Box::new(move |compositor, cx| {
        step(compositor, cx.editor, count);
    }));
}

/// `C-o`: one place back in the focused window's history, `history_forward` one forward: a walk
/// through the places, see `vortex_view::history`.
pub fn back(cx: &mut Context) {
    let count = cx.count();
    cx.callback.push(Box::new(move |compositor, cx| {
        walk(compositor, cx.editor, false, count);
    }));
}

/// `history_forward`, no default key.
pub fn forward(cx: &mut Context) {
    let count = cx.count();
    cx.callback.push(Box::new(move |compositor, cx| {
        walk(compositor, cx.editor, true, count);
    }));
}

/// A step of a walk through the focused window's history (`C-o`, `history_forward`), like [`step`]
/// from the editor, a diff or the hex view, but one place at a time, with no place recorded in
/// the walked place's stead: the present stays in the list until the walk ends. From a screen
/// that covers the window, the first step back closes it (what the window held is shown; with
/// no walk on, that is the step, as for `ga`); a screen shown again over its source is reached
/// like any other place. Returns whether it moved; it says why not.
pub fn walk(compositor: &mut Compositor, editor: &mut Editor, forward: bool, count: usize) -> bool {
    let name = if forward {
        "history_forward"
    } else {
        "history_back"
    };
    if !crate::watch::before_command(editor, name) {
        return false;
    }
    let _ = compositor;
    if forward && !editor.history_walking() {
        editor.set_status("No jumps to go forward to");
        return false;
    }
    let focus = editor.tree.focus;
    let mut from_screen = None;
    if editor.is_screen_view(focus) {
        if editor.tree.under(focus).is_none() {
            editor.set_status("A screen's window has no history");
            return false;
        }
        let walking = editor.history_walking();
        let arrived = editor.focused_screen().is_some_and(|screen| screen.arrived);
        if arrived {
            // it keeps its place in the list, if it came from there
            if let Some((_, mut screen)) = crate::screens::leave(editor, focus) {
                let kind = screen.kind;
                let name = screen.name.clone();
                from_screen = Some(Place::Screen(match screen.place.take() {
                    Some(stash) => {
                        *stash.borrow_mut() = Some(screen);
                        vortex_view::history::Screen { kind, name, stash }
                    }
                    None => vortex_view::history::Screen::stashed(screen),
                }));
            }
        } else {
            crate::screens::close(editor, focus);
            if !walking {
                return true;
            }
        }
    }
    let leaving_screen = from_screen.is_some();
    let here = from_screen.unwrap_or_else(|| editor.place());
    let place = match editor.history_walk(forward, count, &here) {
        Ok(place) => place,
        Err(message) => {
            editor.set_status(message);
            return false;
        }
    };
    // a screen shown over the window it was left from covers `here`: `ga` on it closes it
    let covers_here = match (&place, &here) {
        (Place::Screen(screen), Place::Text { doc, .. }) if !leaving_screen => {
            screen.source().is_none_or(|source| source == *doc)
        }
        _ => false,
    };
    show(editor, place, !covers_here);
    true
}

/// `ga` from the editor, a diff or the hex view: goes to the place of the focused window's
/// history `count` back, recording the place it leaves in its stead, so that `ga` again comes
/// back. From a screen that covers the window (a diff, a page, the hex view), `ga` shows what
/// the window held, the screen kept in its history (`ga` again shows it again); a screen that
/// came by a jump (a page reached by a link, one `ga` brought back from another screen) swaps
/// with the place it came from instead. A screen's window of its own (a terminal, the debug
/// panel) has no history. Returns whether it moved; it says why not.
pub fn step(compositor: &mut Compositor, editor: &mut Editor, count: usize) -> bool {
    // a step may open another buffer or screen: it waits for watch mode to end, also from the keys that
    // don't go through the keymap (the hex view, a diff)
    if !crate::watch::before_command(editor, "history_toggle") {
        // watch mode holds it: the bar says so
        return false;
    }
    let _ = compositor;
    // a walk (`C-o`) ends first: the places are in the order of the toggle again
    editor.end_history_walk();
    let focus = editor.tree.focus;
    // Codex keeps its own places: `ga` swaps with the last one, while there is one
    if let Some(screen) = editor.tree.focused_screen() {
        let stepped =
            crate::screens::with_state::<crate::codex::Codex, _>(editor, screen, |codex, _| {
                codex.step_back()
            });
        if stepped == Some(true) {
            return true;
        }
    }
    let mut count = count.max(1);
    let mut skip = 0;
    let mut from_screen = None;
    if editor.is_screen_view(focus) {
        if editor.tree.under(focus).is_none() {
            editor.set_status("A screen's window has no history");
            return false;
        }
        let arrived = editor.focused_screen().is_some_and(|screen| screen.arrived);
        if arrived {
            // came by a jump: it swaps with the place the jump left, not with its source
            if let Some((_, screen)) = crate::screens::leave(editor, focus) {
                from_screen = Some(Place::Screen(vortex_view::history::Screen::stashed(screen)));
            }
        } else {
            // what the window showed is the other half of the toggle
            crate::screens::close(editor, focus);
            if count == 1 {
                return true;
            }
            // deeper: the screen just kept is the newest, and stays so
            count -= 1;
            skip = 1;
        }
    }
    let leaving_screen = from_screen.is_some();
    let here = from_screen.unwrap_or_else(|| editor.place());
    let index = match editor.history_target(count, skip, &here) {
        Ok(index) => index,
        Err(message) => {
            editor.set_status(message);
            return false;
        }
    };
    go(editor, index, skip, here, leaving_screen);
    true
}

/// Goes to the place at `index` of the focused window's history from `here` (a screen that
/// was just left, `leaving_screen`, or the editor's place), recording `here` in its stead.
fn go(editor: &mut Editor, index: usize, skip: usize, here: Place, leaving_screen: bool) {
    let target = editor
        .tree
        .get(editor.tree.text_focus())
        .history
        .places()
        .nth(index)
        .cloned();
    // a screen shown over the window it was left from covers `here`, which comes back when it
    // closes: nothing to record, and `ga` on it closes it. A page of another buffer moves the
    // window to its source: `here` is recorded, and `ga` on it comes back here.
    let covers_here = match (&target, &here) {
        (Some(Place::Screen(screen)), Place::Text { doc, .. }) if !leaving_screen => {
            screen.source().is_none_or(|source| source == *doc)
        }
        _ => false,
    };
    let record = (!covers_here).then_some(here);
    match editor.history_go_to(index, skip, record) {
        Ok(place) => show(editor, place, !covers_here),
        Err(message) => editor.set_status(message),
    }
}

/// Shows `place` in the focused window, without recording a jump; a screen shown again is
/// `arrived` when `ga` on it is to come back to the place it was shown from.
fn show(editor: &mut Editor, place: Place, arrived: bool) {
    match place {
        Place::Text { doc, selection } => editor.show_place(doc, selection),
        Place::Screen(screen) => {
            if let Some(mut screen) = screen.take() {
                screen.arrived = arrived;
                editor.without_history(|editor| crate::screens::reopen(editor, screen));
            }
        }
    }
}

// The history picker

/// A row of the history picker: a place of the focused view's history, or the present.
#[derive(Debug, Clone)]
pub struct HistoryRow {
    /// Its index in the history; `None` for the present, listed first.
    pub index: Option<usize>,
    /// The present: where you are.
    pub current: bool,
    /// The file (relative to the working directory) or the buffer's name, and the line; or the
    /// screen.
    pub name: String,
    /// The line's text, trimmed; empty for a screen.
    pub text: String,
    /// What the preview shows: the buffer and the line.
    preview: Option<(DocumentId, usize)>,
}

/// A place as the picker shows it.
fn describe(editor: &Editor, place: &Place) -> (String, String, Option<(DocumentId, usize)>) {
    match place {
        Place::Text { doc, selection } => {
            let Some(document) = editor.document(*doc) else {
                return ("(closed)".to_string(), String::new(), None);
            };
            let text = document.text().slice(..);
            let cursor = selection.primary().cursor(text).min(text.len_chars());
            let line = text.char_to_line(cursor);
            let name = match document.path() {
                Some(path) => vortex_stdx::path::get_relative_path(path)
                    .display()
                    .to_string(),
                None => document.display_name().into_owned(),
            };
            let content = text.line(line).to_string();
            (
                format!("{name}:{}", line + 1),
                content.trim().to_string(),
                Some((*doc, line)),
            )
        }
        Place::Screen(screen) => (screen_label(screen.kind, &screen.name), String::new(), None),
    }
}

/// How the history picker names a screen: the hex view is named after its file, so it says so, to
/// tell it from the file's places.
fn screen_label(kind: vortex_view::screen::ScreenKind, name: &str) -> String {
    match kind {
        vortex_view::screen::ScreenKind::Hex => format!("{name} (hex)"),
        _ => name.to_string(),
    }
}

/// The rows of the history picker for the focused view, newest first: the present first (a
/// screen covering the window, then what it covers), then the places it jumped from.
pub fn history_rows(editor: &Editor, here: &Place) -> Vec<HistoryRow> {
    let history = &editor.tree.get(editor.tree.text_focus()).history;
    let mut rows = Vec::with_capacity(history.len() + 2);
    // a screen covering the window is the present, and what it covers is the toggle's other half
    let covering = editor
        .focused_screen()
        .filter(|_| editor.tree.under(editor.tree.focus).is_some());
    if let Some(screen) = covering {
        rows.push(HistoryRow {
            index: None,
            current: true,
            name: screen_label(screen.kind, &screen.name),
            text: String::new(),
            preview: None,
        });
    }
    let (name, text, preview) = describe(editor, here);
    rows.push(HistoryRow {
        // past the history's places: going there closes the screen
        index: covering.map(|_| history.len()),
        current: covering.is_none(),
        name,
        text,
        preview,
    });
    let places: Vec<&Place> = history.places().collect();
    for (index, place) in places.into_iter().enumerate().rev() {
        let (name, text, preview) = describe(editor, place);
        rows.push(HistoryRow {
            index: Some(index),
            current: false,
            name,
            text,
            preview,
        });
    }
    rows
}

/// `gA`: the history picker, the focused view's places newest first, the present marked.
pub fn history_picker(cx: &mut Context) {
    cx.callback.push(Box::new(|compositor, cx| {
        open_history_picker(compositor, cx.editor, None)
    }));
}

/// Opens the history picker; `here` is the place of the screen on top it is opened from (the
/// diff view, shown as the present), `None` for the editor's place.
pub fn open_history_picker(compositor: &mut Compositor, editor: &mut Editor, here: Option<Place>) {
    // it may open another buffer or screen: it waits for watch mode to end, as `ga` does
    if !crate::watch::before_command(editor, "history_picker") {
        return;
    }
    // the picker lists the places in the order of the toggle: a walk (`C-o`) ends
    editor.end_history_walk();
    let present = here.clone().unwrap_or_else(|| editor.place());
    let rows = history_rows(editor, &present);
    if rows.iter().all(|row| row.index.is_none()) {
        editor.set_status("No jumps yet");
        return;
    }
    // like alt-tab, on the place after the present: `gA` `Enter` is `ga`
    let cursor = rows.iter().position(|row| !row.current).unwrap_or(0) as u32;
    let columns = [
        PickerColumn::new("", |row: &HistoryRow, _| {
            if row.current { "●" } else { " " }.into()
        }),
        PickerColumn::new("place", |row: &HistoryRow, _| row.name.as_str().into()),
        PickerColumn::new("line", |row: &HistoryRow, _| row.text.as_str().into()),
    ];
    let picker = Picker::new(columns, 1, rows, (), |cx, row: &HistoryRow, _action| {
        let Some(index) = row.index else {
            // the present: already there
            return;
        };
        cx.jobs.callback(async move {
            let call: job::Callback = job::Callback::EditorCompositor(Box::new(
                move |editor: &mut Editor, compositor: &mut Compositor| {
                    go_to_place(compositor, editor, index);
                },
            ));
            Ok(call)
        });
    })
    .with_modes()
    .without_header()
    // going there is history's own step, not a new jump
    .without_jumps()
    .with_help(
        "History",
        vec![(
            "history",
            vec![
                ("Enter", "go there"),
                ("C-y", "yank file:line"),
                ("ga", "(outside) the last place, and back"),
            ],
        )],
    )
    .with_initial_cursor(cursor)
    .with_preview(|_editor, row: &HistoryRow| {
        row.preview
            .map(|(doc, line)| (doc.into(), Some((line, line))))
    })
    .with_stacked_key_handler(ctrl!('y'), |cx, row: &HistoryRow| {
        match row
            .preview
            .and_then(|(doc, line)| crate::yank_place::doc_place(cx.editor, doc, line))
        {
            Some(place) => crate::yank_place::yank(cx.editor, vec![place]),
            None => cx.editor.set_error("No file at this place"),
        }
    });
    compositor.push(Box::new(overlaid(picker)));
}

/// Goes to the place at `index` of the focused window's history, without recording a jump:
/// like `ga`, the place left takes its stead. From a screen that covers the window, the screen
/// closes first (kept in the history, as `ga` keeps it).
fn go_to_place(_compositor: &mut Compositor, editor: &mut Editor, index: usize) {
    let focus = editor.tree.focus;
    let mut skip = 0;
    if editor.is_screen_view(focus) && editor.tree.under(focus).is_some() {
        let covered = index >= editor.tree.get(editor.tree.text_focus()).history.len();
        crate::screens::close(editor, focus);
        if covered {
            // the place the screen covered: closing it shows it
            return;
        }
        // the screen just kept is the newest, and stays so
        skip = 1;
    }
    let here = editor.place();
    if editor
        .tree
        .get(editor.tree.text_focus())
        .history
        .places()
        .nth(index)
        .is_some_and(|place| editor.same_place(place, &here))
    {
        editor.set_status("Already there");
        return;
    }
    go(editor, index, skip, here, false);
}

// Bookmarks

/// `C-s`: sets a bookmark on the line of each cursor, or removes the one there.
pub fn toggle_bookmark(cx: &mut Context) {
    let (view, doc) = current_ref!(cx.editor);
    let text = doc.text().slice(..);
    let mut lines: Vec<usize> = doc
        .selection(view.id)
        .iter()
        .map(|range| range.cursor_line(text))
        .collect();
    lines.dedup();
    let doc_id = doc.id();
    let (set, removed) = cx.editor.toggle_bookmarks(doc_id, &lines);
    let total = cx.editor.bookmarks().len();
    let message = match (set, removed) {
        (1, 0) => format!("Bookmark {} set", number_of_last(cx.editor)),
        (0, 1) => "Bookmark removed".to_string(),
        (set, 0) => format!("{set} bookmarks set"),
        (0, removed) => format!("{removed} bookmarks removed"),
        (set, removed) => format!("{set} bookmarks set, {removed} removed"),
    };
    cx.editor.set_status(format!("{message} ({total} in all)"));
}

/// The number of the bookmark set last.
fn number_of_last(editor: &Editor) -> usize {
    let current = editor.bookmark_state.current;
    editor
        .bookmarks()
        .iter()
        .position(|bookmark| Some(bookmark.seq) == current)
        .map_or(0, |index| index + 1)
}

/// `C-i`: the next bookmark, in the order they were set.
pub fn next_bookmark(cx: &mut Context) {
    go_round(cx.editor, Direction::Next);
}

/// `C-o`: the previous bookmark.
pub fn prev_bookmark(cx: &mut Context) {
    go_round(cx.editor, Direction::Previous);
}

fn go_round(editor: &mut Editor, direction: Direction) {
    let Some(bookmark) = editor.bookmark_step(direction) else {
        editor.set_status("No bookmarks");
        return;
    };
    let total = editor.bookmarks().len();
    let number = editor
        .bookmarks()
        .iter()
        .position(|other| other.seq == bookmark.seq)
        .map_or(0, |index| index + 1);
    if go_to(editor, &bookmark) {
        editor.set_status(format!("Bookmark {number} of {total}"));
    }
}

/// Goes to a bookmark, a jump; returns whether it got there.
pub fn go_to(editor: &mut Editor, bookmark: &Bookmark) -> bool {
    editor.bookmark_state.current = Some(bookmark.seq);
    let from = editor.place();
    let opened = editor.without_history(|editor| match &bookmark.at {
        At::Buffer { doc, .. } => Ok(*doc),
        At::File { path, .. } => editor
            .open(path, vortex_view::editor::Action::Replace)
            .map_err(|err| format!("{}: {err}", path.display())),
    });
    let doc = match opened {
        Ok(doc) => doc,
        Err(err) => {
            editor.set_error(err);
            return false;
        }
    };
    // the line again: a file opened just now has its bookmarks back
    let line = editor
        .document(doc)
        .and_then(|document| {
            let text = document.text().slice(..);
            document
                .bookmarks
                .lines(text)
                .find(|&(seq, _)| seq == bookmark.seq)
        })
        .map_or(bookmark.line(), |(_, line)| line);
    editor.unfocus_debug_panel();
    editor.without_history(|editor| {
        let view_id = editor.tree.focus;
        if editor.tree.get(view_id).doc != doc {
            editor.switch(doc, vortex_view::editor::Action::Replace);
        }
        let (view, document) = current!(editor);
        let text = document.text().slice(..);
        let line = line.min(text.len_lines().saturating_sub(1));
        let start = text.line_to_char(line);
        let pos = text
            .line(line)
            .chars()
            .position(|c| !c.is_whitespace())
            .map_or(start, |col| start + col);
        document.set_selection(view.id, Selection::point(pos));
        align_view(document, view, Align::Center);
    });
    editor.record_jump(Jump::Bookmark, from);
    true
}

/// A row of the bookmark picker.
#[derive(Debug, Clone)]
pub struct Row {
    pub number: usize,
    pub bookmark: Bookmark,
    pub path: Option<PathBuf>,
    pub name: String,
    pub text: String,
}

fn rows(editor: &Editor) -> Vec<Row> {
    editor
        .bookmarks()
        .into_iter()
        .enumerate()
        .map(|(index, bookmark)| {
            let line = bookmark.line();
            let (path, name, text) = match &bookmark.at {
                At::Buffer { doc, .. } => {
                    let document = &editor.documents[doc];
                    let text = document.text().slice(..);
                    let content = if line < text.len_lines() {
                        text.line(line).to_string()
                    } else {
                        String::new()
                    };
                    (
                        document.path().map(|path| path.to_path_buf()),
                        document.display_name().into_owned(),
                        content,
                    )
                }
                At::File { path, .. } => {
                    let content = std::fs::read_to_string(path)
                        .ok()
                        .and_then(|text| text.lines().nth(line).map(str::to_string))
                        .unwrap_or_default();
                    (Some(path.clone()), String::new(), content)
                }
            };
            let name = match &path {
                Some(path) => vortex_stdx::path::get_relative_path(path)
                    .display()
                    .to_string(),
                None => name,
            };
            Row {
                number: index + 1,
                bookmark,
                path,
                name,
                text: text.trim().to_string(),
            }
        })
        .collect()
}

/// The key of the bookmark picker that removes the selected bookmark.
pub const REMOVE_KEY: &str = "C-x";

/// `space j`: the bookmarks in the order they were set, with their number, file and line; `Enter`
/// goes to one, `C-x` removes it.
pub fn bookmark_picker(cx: &mut Context) {
    cx.callback.push(Box::new(|compositor, cx| {
        open_picker(compositor, cx.editor, 0)
    }));
}

fn open_picker(compositor: &mut Compositor, editor: &mut Editor, cursor: u32) {
    let rows = rows(editor);
    if rows.is_empty() {
        editor.set_status("No bookmarks");
        return;
    }
    let columns = [
        PickerColumn::new("#", |row: &Row, _| row.number.to_string().into()),
        PickerColumn::new("file", |row: &Row, _| {
            format!("{}:{}", row.name, row.bookmark.line() + 1).into()
        }),
        PickerColumn::new("line", |row: &Row, _| row.text.as_str().into()),
    ];
    let picker = Picker::new(columns, 1, rows, (), |cx, row: &Row, action| {
        if !matches!(action, vortex_view::editor::Action::Replace) {
            // a split first, then the bookmark in it
            let doc = match &row.bookmark.at {
                At::Buffer { doc, .. } => Some(*doc),
                At::File { .. } => None,
            };
            if let Some(doc) = doc {
                cx.editor.switch(doc, action);
            }
        }
        go_to(cx.editor, &row.bookmark);
    })
    .with_modes()
    .without_header()
    .with_help(
        "Bookmarks",
        vec![(
            "bookmarks",
            vec![
                ("Enter", "go to it"),
                ("C-s C-v", "in a split"),
                ("C-x", "remove it"),
                ("C-y", "yank file:line"),
            ],
        )],
    )
    .with_initial_cursor(cursor)
    .with_preview(|_editor, row: &Row| match &row.bookmark.at {
        At::Buffer { doc, line } => Some(((*doc).into(), Some((*line, *line)))),
        At::File { path, line } => Some((path.as_path().into(), Some((*line, *line)))),
    })
    .with_stacked_key_handler(ctrl!('y'), |cx, row: &Row| {
        let place = match &row.bookmark.at {
            At::Buffer { doc, line } => crate::yank_place::doc_place(cx.editor, *doc, *line),
            At::File { path, line } => Some(format!(
                "{}:{}",
                crate::yank_place::shown_path(path, false),
                line + 1
            )),
        };
        match place {
            Some(place) => crate::yank_place::yank(cx.editor, vec![place]),
            None => cx.editor.set_error("This buffer has no file"),
        }
    })
    .with_stacked_key_handler(
        vortex_view::input::KeyEvent {
            code: KeyCode::Char('x'),
            modifiers: KeyModifiers::CONTROL,
        },
        |cx, row: &Row| {
            cx.editor.remove_bookmark(row.bookmark.seq);
            let cursor = (row.number - 1) as u32;
            cx.editor
                .set_status(format!("Bookmark {} removed", row.number));
            // the picker again, with the numbers closing the gap
            cx.jobs.callback(async move {
                let call: job::Callback = job::Callback::EditorCompositor(Box::new(
                    move |editor: &mut Editor, compositor: &mut Compositor| {
                        compositor.remove(ui::picker::ID);
                        let left = editor.bookmarks().len() as u32;
                        if left > 0 {
                            open_picker(compositor, editor, cursor.min(left - 1));
                        }
                    },
                ));
                Ok(call)
            });
        },
    );
    compositor.push(Box::new(overlaid(picker)));
}

/// The bookmark picker's rows as text, for tests: `number  file:line  text`.
pub fn picker_rows(editor: &Editor) -> Vec<String> {
    rows(editor)
        .iter()
        .map(|row| {
            format!(
                "{}  {}:{}  {}",
                row.number,
                row.name,
                row.bookmark.line() + 1,
                row.text
            )
        })
        .collect()
}

/// The documents with bookmarks, for tests.
pub fn bookmarked_docs(editor: &Editor) -> Vec<DocumentId> {
    let mut docs: Vec<DocumentId> = editor
        .bookmarks()
        .iter()
        .filter_map(|bookmark| match bookmark.at {
            At::Buffer { doc, .. } => Some(doc),
            At::File { .. } => None,
        })
        .collect();
    docs.dedup();
    docs
}
