//! The state of the running attempt, the counting of keys, and the check for the goal.
//!
//! The state lives in the editor's extensions ([`Session`]), so two editors never share an
//! attempt, and a new editor starts with none.
//!
//! [`before_input`] and [`after_input`] wrap the handling of every event that comes from the
//! terminal (keys replayed by a macro or typed by the tests' helpers through the same path count
//! too, the replay of `@` doesn't). The count includes every key, the ones typed into prompts too.
//! `:practice` commands don't count: when the command is run from the command line, the count
//! goes back to what it was before the `:` that opened the command line.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use anyhow::anyhow;
use vortex_core::Rope;
use vortex_view::document::Mode;
use vortex_view::editor::Action;
use vortex_view::input::{Event, KeyEvent};
use vortex_view::keyboard::{KeyCode, KeyModifiers};
use vortex_view::{current, Document, DocumentId, Editor};

use super::command::Row;
use super::exercise::{load_exercises, Exercise};
use super::progress::Progress;
use crate::compositor::Compositor;
use crate::events::{AfterInput, BeforeInput, PlaybackEnded};
use crate::ui::overlay::Overlay;
use crate::ui::{EditorView, Picker, Prompt};

/// The exercise that is being practiced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    /// Index in [`exercises`].
    pub exercise: usize,
    /// The buffer with the exercise.
    pub doc: DocumentId,
    /// Keys pressed so far. Frozen when solved.
    pub keys: usize,
    /// The number of keys it took, once the buffer holds the goal.
    pub solved_at: Option<usize>,
    /// How many hints were revealed.
    pub hints: usize,
    /// The fewest keys this exercise was ever solved with, as of the start of the attempt or
    /// its solution.
    pub best: Option<usize>,
    /// The commands used so far, in the key names of `index.toml` (`w`, `count`, `mi`, `<esc>`,
    /// `insert:<C-w>`, `:sort`, ...), see [`key_name`] and the table in the format description.
    /// Frozen when solved.
    pub commands: Vec<String>,
    /// Characters typed in insert mode so far (`Enter` and `Tab` count one each, deleting
    /// doesn't, nor does the argument of a command). Frozen when solved.
    pub typed: usize,
    /// Characters typed into a prompt other than the command line (the regex of `/`, `s`, `K`,
    /// the command of `|`, ...). Frozen when solved.
    pub prompt_typed: usize,
}

/// The exercises of an editor, shared: read where only the editor can be borrowed (the panel's
/// drawing, the completion of `:practice`), loaded on first use.
#[derive(Default)]
struct Library(RefCell<Option<Rc<[Exercise]>>>);

/// What the practice of an editor keeps: its attempt and the counting of its keys.
#[derive(Default)]
struct Session {
    /// The file with the progress; `None`: the one in the data directory. Only tests set it.
    progress_file: Option<PathBuf>,
    attempt: Option<Attempt>,
    panel_hidden: bool,
    /// The count before the key that is being handled.
    count_before_key: usize,
    /// Whether a command line was open after the last key.
    prompt_open: bool,
    /// The count before the key that opened the command line that is open.
    count_before_prompt: Option<usize>,
    /// Set by `:practice`: the keys that typed it don't count.
    restore_count: bool,
    /// The keys of the sequence the keymap is waiting to complete, as named.
    pending_keys: Vec<String>,
    /// The number of commands recorded before the key that is being handled.
    commands_before_key: usize,
    /// The number of commands recorded before the key that opened the command line that is open.
    commands_before_prompt: Option<usize>,
}

/// Runs `f` on the session of `editor`, made now if there is none yet.
fn with<R>(editor: &mut Editor, f: impl FnOnce(&mut Session) -> R) -> R {
    f(editor.extensions.get_or_default::<Session>())
}

/// Runs `f` on the session of `editor`, if there is one.
fn read<R>(editor: &Editor, f: impl FnOnce(&Session) -> R) -> Option<R> {
    editor.extensions.get::<Session>().map(f)
}

/// All the exercises, loaded from the runtime directory on first use.
pub fn exercises(editor: &Editor) -> anyhow::Result<Rc<[Exercise]>> {
    let library = editor.extensions.shared::<Library>();
    if let Some(exercises) = library.0.borrow().clone() {
        return Ok(exercises);
    }
    let loaded: Rc<[Exercise]> = load_exercises()?.into();
    *library.0.borrow_mut() = Some(loaded.clone());
    Ok(loaded)
}

/// Uses `exercises` instead of the ones of the runtime directory.
pub fn set_exercises(editor: &Editor, exercises: Vec<Exercise>) {
    *editor.extensions.shared::<Library>().0.borrow_mut() = Some(exercises.into());
}

/// Makes `editor` keep its progress in `path` rather than in the data directory. Tests use it so
/// that they never touch the real file.
pub fn set_progress_file(editor: &mut Editor, path: impl Into<PathBuf>) {
    with(editor, |session| session.progress_file = Some(path.into()));
}

/// The file with the progress.
pub fn progress_file(editor: &Editor) -> PathBuf {
    read(editor, |session| session.progress_file.clone())
        .flatten()
        .unwrap_or_else(|| vortex_loader::data_dir().join("practice.toml"))
}

/// Whether there is a running attempt: nothing is counted nor drawn without one. Asked on every
/// key, so it never makes the session.
pub(crate) fn is_open(editor: &Editor) -> bool {
    read(editor, |session| session.attempt.is_some()).unwrap_or(false)
}

/// Set on the buffer of the running attempt (in its extensions) when the attempt starts, and
/// taken off when another one takes its place: the buffer says it is an exercise, for what is
/// asked of a document alone.
struct ExerciseMark;

/// Whether `doc` is the buffer of the running attempt.
pub fn is_exercise(doc: &Document) -> bool {
    doc.extensions.has::<ExerciseMark>()
}

/// The running attempt, if there is one.
pub fn attempt(editor: &Editor) -> Option<Attempt> {
    read(editor, |session| session.attempt.clone()).flatten()
}

/// The progress, and what is wrong with the file if it can't be read.
pub(super) fn load_progress(editor: &Editor) -> (Progress, Option<anyhow::Error>) {
    match Progress::load(&progress_file(editor)) {
        Ok(progress) => (progress, None),
        Err(err) => (Progress::default(), Some(err)),
    }
}

/// Starts the exercise with this id in the current view.
pub fn start_exercise(editor: &mut Editor, id: &str) -> anyhow::Result<()> {
    let exercises = exercises(editor)?;
    let index = exercises
        .iter()
        .position(|exercise| exercise.id == id)
        .ok_or_else(|| anyhow!("no exercise `{id}`"))?;
    start_index(editor, index)
}

/// Starts the exercise at `index` in [`exercises`] in the current view: a new buffer with its
/// text and selection replaces the buffer of the view, and the count starts at 0. A buffer of
/// the attempt before is closed.
///
/// When the exercise has `before` texts, the buffer starts with the first one and each later text
/// (the rest of `before`, then `start`) is applied as a transaction that is committed to the undo
/// history as a revision of its own, so that `u` goes back through them one by one. The buffer is
/// never modified as far as saving goes.
pub fn start_index(editor: &mut Editor, index: usize) -> anyhow::Result<()> {
    let exercises = exercises(editor)?;
    let exercise = exercises
        .get(index)
        .ok_or_else(|| anyhow!("no exercise number {index}"))?;
    let (text, selection) = exercise.start_state()?;
    // The texts the buffer goes through, the first one is how it starts.
    let mut texts = exercise
        .before
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    texts.push(&text);

    let mut doc = Document::from(
        Rope::from(texts[0]),
        None,
        editor.config.clone(),
        editor.syn_loader.clone(),
    );
    if let Some(language) = &exercise.language {
        doc.set_language_by_language_id(language, &editor.syn_loader.load())?;
    }
    // Indent like the text, else like the language, as a file that is opened would.
    doc.detect_indent_and_line_ending();
    // The text has `\n`, whatever line ending is the default.
    doc.line_ending = vortex_core::line_ending::LineEnding::LF;
    if let Some(base) = &exercise.base {
        doc.set_diff_base(base.clone().into_bytes());
    }

    let doc_id = editor.new_file_from_document(Action::Replace, doc);
    let (view, doc) = current!(editor);
    for pair in texts.windows(2) {
        let transaction =
            vortex_core::diff::compare_ropes(&Rope::from(pair[0]), &Rope::from(pair[1]));
        doc.apply(&transaction, view.id);
        doc.append_changes_to_history(view);
    }
    doc.set_selection(view.id, selection);
    doc.reset_modified();

    let (best, error) = {
        let (progress, error) = load_progress(editor);
        (progress.best(&exercise.id), error)
    };
    let previous = with(editor, |session| {
        session.restore_count = false;
        session.count_before_prompt = None;
        // the last attempt's, when its buffer was closed before this one started
        session.count_before_key = 0;
        session.commands_before_key = 0;
        let previous = session.attempt.replace(Attempt {
            exercise: index,
            doc: doc_id,
            keys: 0,
            solved_at: None,
            hints: 0,
            best,
            commands: Vec::new(),
            typed: 0,
            prompt_typed: 0,
        });
        session.pending_keys.clear();
        session.commands_before_prompt = None;
        // The same exercise again keeps the hints the person has seen.
        if let Some(previous) = &previous {
            if previous.exercise == index {
                session.attempt.as_mut().unwrap().hints = previous.hints;
            }
        }
        previous
    });
    if let Some(doc) = editor.documents.get_mut(&doc_id) {
        doc.extensions.insert(ExerciseMark);
    }
    if let Some(previous) = previous {
        if previous.doc != doc_id {
            if let Some(doc) = editor.documents.get_mut(&previous.doc) {
                doc.extensions.remove::<ExerciseMark>();
            }
            if editor.documents.contains_key(&previous.doc) {
                let _ = editor.close_document(previous.doc, true);
            }
        }
    }
    if let Some(error) = error {
        editor.set_error(format!("progress is not saved: {error}"));
    }
    Ok(())
}

/// Shows the buffer of the running attempt: in the view that has it, else in the current view.
pub(super) fn focus_attempt(editor: &mut Editor) -> anyhow::Result<()> {
    let attempt = attempt(editor).ok_or_else(|| anyhow!("no exercise is open"))?;
    let shown = editor
        .tree
        .views()
        .find_map(|(view, _)| (view.doc == attempt.doc).then_some(view.id));
    match shown {
        Some(view_id) => editor.focus(view_id),
        None => editor.switch(attempt.doc, Action::Replace),
    }
    Ok(())
}

/// The running attempt of a buffer that is still open.
pub(super) fn live_attempt(editor: &Editor) -> Option<Attempt> {
    attempt(editor).filter(|attempt| editor.documents.contains_key(&attempt.doc))
}

/// `:practice` was run: the keys that typed it don't count.
pub(super) fn command_ran(editor: &mut Editor) {
    with(editor, |session| session.restore_count = true);
}

/// Reveals the next hint of the running attempt. Returns its number and text, or `None` when
/// all were shown.
pub(super) fn reveal_hint(editor: &mut Editor) -> anyhow::Result<Option<(usize, String)>> {
    let attempt = attempt(editor).ok_or_else(|| anyhow!("no exercise is open"))?;
    let exercises = exercises(editor)?;
    let hints = &exercises[attempt.exercise].hints;
    if attempt.hints >= hints.len() {
        return Ok(None);
    }
    with(editor, |session| {
        session.attempt.as_mut().unwrap().hints += 1
    });
    Ok(Some((attempt.hints + 1, hints[attempt.hints].clone())))
}

/// Shows or hides the panel, returns whether it shows now.
pub(super) fn toggle_panel(editor: &mut Editor) -> bool {
    with(editor, |session| {
        session.panel_hidden = !session.panel_hidden;
        !session.panel_hidden
    })
}

pub(super) fn panel_visible(editor: &Editor) -> bool {
    read(editor, |session| !session.panel_hidden).unwrap_or(true)
}

/// Ends the session when the buffer of the attempt is gone.
fn sync(editor: &mut Editor) {
    let gone = read(editor, |session| {
        session
            .attempt
            .as_ref()
            .is_some_and(|attempt| !editor.documents.contains_key(&attempt.doc))
    })
    .unwrap_or(false);
    if gone {
        with(editor, |session| {
            session.attempt = None;
            session.restore_count = false;
            session.count_before_prompt = None;
            session.commands_before_prompt = None;
            session.pending_keys.clear();
        });
    }
}

fn command_line_open(compositor: &mut Compositor) -> bool {
    compositor
        .find::<Prompt>()
        .is_some_and(|prompt| prompt.history_register() == Some(':'))
}

fn picker_open(compositor: &mut Compositor) -> bool {
    compositor.find::<Overlay<Picker<Row, ()>>>().is_some()
}

/// The name of a key in the notation of macros, which is also how `index.toml` names it: a
/// character without modifiers is itself (`w`, `%`, `"`), anything else is `<...>` as
/// `parse_macro` reads it (`<esc>`, `<ret>`, `<space>`, `<C-o>`, `<A-;>`, `<S-tab>`), and so are
/// `<` and `>` themselves, as `<lt>` and `<gt>`. Shift is part of a character (`A`), not a
/// modifier.
pub fn key_name(key: &KeyEvent) -> String {
    let mut key = *key;
    if matches!(key.code, KeyCode::Char(_)) {
        key.modifiers.remove(KeyModifiers::SHIFT);
    }
    match key.code {
        KeyCode::Char(c) if key.modifiers.is_empty() && !matches!(c, ' ' | '<' | '>') => {
            c.to_string()
        }
        _ => format!("<{key}>"),
    }
}

/// What a key is, by the state before it (see the table in the format description).
enum Class {
    /// Text, or the argument of a command.
    Nothing,
    /// A command that is complete with this key.
    Command(String),
    /// A digit of a count.
    Count,
    /// A key of a sequence of the keymap, which may need more keys to be a command.
    Sequence(String),
}

/// Text a key types, which the metric counts apart from the keys.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Typed {
    No,
    /// A character in insert mode.
    Insert,
    /// A character in a prompt that is not the command line.
    Prompt,
}

fn classify(key: &KeyEvent, editor: &Editor, compositor: &mut Compositor) -> (Class, Typed) {
    use vortex_view::keyboard::KeyCode::*;
    let shifted = key.modifiers.difference(KeyModifiers::SHIFT).is_empty();
    if let Some(prompt) = compositor.find::<Prompt>() {
        let command_line = prompt.history_register() == Some(':');
        let plain_enter = key.code == Enter && key.modifiers.is_empty();
        if command_line && plain_enter {
            let word = prompt.line().split_whitespace().next().unwrap_or_default();
            return (Class::Command(format!(":{word}")), Typed::No);
        }
        let typed = if !command_line && matches!(key.code, Char(_)) && shifted {
            Typed::Prompt
        } else {
            Typed::No
        };
        return (Class::Nothing, typed);
    }
    let (awaits_char, idle) = compositor
        .find::<EditorView>()
        .map_or((false, true), |view| {
            (view.awaits_char(), view.keymaps.pending().is_empty())
        });
    if awaits_char {
        return (Class::Nothing, Typed::No);
    }
    match editor.mode {
        Mode::Insert => match key.code {
            Esc if key.modifiers.is_empty() => (Class::Command(key_name(key)), Typed::No),
            Char(_) if shifted => (Class::Nothing, Typed::Insert),
            Enter | Tab if key.modifiers.is_empty() => (Class::Nothing, Typed::Insert),
            Backspace | Delete if key.modifiers.is_empty() => (Class::Nothing, Typed::No),
            _ => (
                Class::Command(format!("insert:{}", key_name(key))),
                Typed::No,
            ),
        },
        Mode::Normal | Mode::Select => {
            let class = match key.code {
                Char(digit @ '0'..='9')
                    if idle
                        && key.modifiers.is_empty()
                        && (digit != '0' || editor.count.is_some()) =>
                {
                    Class::Count
                }
                _ => Class::Sequence(key_name(key)),
            };
            (class, Typed::No)
        }
    }
}

/// Call before an event from the terminal is handled: counts the keys and names the commands.
pub(crate) fn before_input(event: &mut BeforeInput) {
    let (editor, compositor) = (&mut *event.editor, &mut *event.compositor);
    let event = event.input;
    sync(editor);
    if !is_open(editor) {
        return;
    }
    // The picker of `:practice list` is open before and after the keys that use it.
    let picker = picker_open(compositor);
    let keys = if picker {
        0
    } else {
        match event {
            Event::Key(_) => 1,
            Event::Paste(text) => text.chars().count(),
            _ => 0,
        }
    };
    let (class, typed) = match event {
        Event::Key(key) if !picker => classify(key, editor, compositor),
        _ => (Class::Nothing, Typed::No),
    };
    with(editor, |session| {
        let attempt = session.attempt.as_mut().unwrap();
        session.count_before_key = attempt.keys;
        session.commands_before_key = attempt.commands.len();
        if attempt.solved_at.is_none() {
            attempt.keys += keys;
            match typed {
                Typed::No => (),
                Typed::Insert => attempt.typed += 1,
                Typed::Prompt => attempt.prompt_typed += 1,
            }
            match class {
                Class::Nothing => (),
                Class::Command(name) => attempt.commands.push(name),
                Class::Count => attempt.commands.push("count".to_owned()),
                Class::Sequence(name) => session.pending_keys.push(name),
            }
        }
    });
}

/// Call after an event from the terminal was handled: names the command of a finished sequence
/// of keys, takes back the keys of `:practice` commands, keeps the buffer of the exercise
/// unmodified so that it never blocks quitting, and checks for the goal.
pub(crate) fn after_input(event: &mut AfterInput) {
    let (editor, compositor) = (&mut *event.editor, &mut *event.compositor);
    sync(editor);
    let prompt_open = command_line_open(compositor);
    let keymap_idle = compositor
        .find::<EditorView>()
        .is_none_or(|view| view.keymaps.pending().is_empty());
    let doc_id = with(editor, |session| {
        let was_open = std::mem::replace(&mut session.prompt_open, prompt_open);
        let Some(attempt) = session.attempt.as_mut() else {
            session.count_before_prompt = None;
            session.commands_before_prompt = None;
            session.pending_keys.clear();
            return None;
        };
        if attempt.solved_at.is_some() {
            session.pending_keys.clear();
        } else if keymap_idle && !session.pending_keys.is_empty() {
            let sequence = std::mem::take(&mut session.pending_keys).concat();
            // `:` opens the command line, which names the command when it is run
            if sequence != ":" {
                attempt.commands.push(sequence);
            }
        }
        if prompt_open && !was_open {
            session.count_before_prompt = Some(session.count_before_key);
            session.commands_before_prompt = Some(attempt.commands.len());
        }
        if std::mem::take(&mut session.restore_count) {
            attempt.keys = session
                .count_before_prompt
                .unwrap_or(session.count_before_key);
            if attempt.solved_at.is_none() {
                attempt.commands.truncate(
                    session
                        .commands_before_prompt
                        .unwrap_or(session.commands_before_key),
                );
            }
        }
        if !prompt_open {
            session.count_before_prompt = None;
            session.commands_before_prompt = None;
        }
        Some(attempt.doc)
    });
    let Some(doc_id) = doc_id else { return };
    if let Some(doc) = editor.documents.get_mut(&doc_id) {
        doc.reset_modified();
    }
    check_solved(editor);
}

/// A macro finished playing: its last step may solve the exercise. An instant macro finishes inside
/// the key that played it, before [`after_input`] names that key's command, so it is named here
/// first (no other key can be pending while a macro plays).
pub(crate) fn playback_ended(event: &mut PlaybackEnded) {
    let editor = &mut *event.editor;
    sync(editor);
    with(editor, |session| {
        let Some(attempt) = session.attempt.as_mut() else {
            return;
        };
        if attempt.solved_at.is_none() && !session.pending_keys.is_empty() {
            let sequence = std::mem::take(&mut session.pending_keys).concat();
            if sequence != ":" {
                attempt.commands.push(sequence);
            }
        }
    });
    check_solved(editor);
}

/// Whether the buffer holds the goal while in normal mode.
fn check_solved(editor: &mut Editor) {
    let Some(attempt) = attempt(editor).filter(|attempt| attempt.solved_at.is_none()) else {
        return;
    };
    if editor.mode != Mode::Normal {
        return;
    }
    let Ok(exercises) = exercises(editor) else {
        return;
    };
    let exercise = &exercises[attempt.exercise];
    let Some(doc) = editor.documents.get(&attempt.doc) else {
        return;
    };
    if !exercise.is_goal(&doc.text().to_string()) {
        return;
    }
    solved(editor, exercise, attempt.keys);
}

fn solved(editor: &mut Editor, exercise: &Exercise, keys: usize) {
    let path = progress_file(editor);
    let saved = Progress::load(&path).and_then(|mut progress| {
        let new_best = progress.record(&exercise.id, keys);
        progress.save(&path)?;
        Ok((new_best, progress.best(&exercise.id).unwrap_or(keys)))
    });
    with(editor, |session| {
        let attempt = session.attempt.as_mut().unwrap();
        attempt.solved_at = Some(keys);
        if let Ok((_, best)) = &saved {
            attempt.best = Some(*best);
        }
    });
    let par = exercise.par();
    let unit = if keys == 1 { "key" } else { "keys" };
    match saved {
        Ok((true, _)) => {
            editor.set_status(format!("Solved in {keys} {unit} · par {par} · new best"))
        }
        Ok((false, best)) => {
            editor.set_status(format!("Solved in {keys} {unit} · par {par} · best {best}"))
        }
        Err(err) => editor.set_error(format!(
            "Solved in {keys} {unit} · par {par} · progress is not saved: {err}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vortex_view::input::parse_macro;

    #[test]
    fn key_names_read_back_with_parse_macro() {
        for name in [
            "<esc>",
            "<ret>",
            "<space>",
            "<C-o>",
            "<A-;>",
            "<A-.>",
            "<S-tab>",
            "\"",
            "%",
            "w",
            "A",
            "-",
            "<tab>",
            "<backspace>",
            "<C-w>",
            "<A-ret>",
        ] {
            let keys = parse_macro(name).unwrap();
            assert_eq!(keys.len(), 1, "{name}");
            assert_eq!(key_name(&keys[0]), name);
        }
    }

    #[test]
    fn less_than_and_greater_than_are_lt_and_gt() {
        // (a lone `<` or `>` is not a macro)
        for name in ["<lt>", "<gt>", "<C-lt>", "<A-gt>"] {
            let key = parse_macro(name).unwrap()[0];
            assert_eq!(key_name(&key), name);
        }
    }

    #[test]
    fn shift_is_part_of_a_character() {
        let shifted = KeyEvent {
            code: KeyCode::Char('A'),
            modifiers: KeyModifiers::SHIFT,
        };
        assert_eq!(key_name(&shifted), "A");
        let tab = KeyEvent {
            code: KeyCode::Tab,
            modifiers: KeyModifiers::SHIFT,
        };
        assert_eq!(key_name(&tab), "<S-tab>");
    }
}
