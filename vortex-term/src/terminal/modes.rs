//! A terminal window's two modes, the editor's insert and normal modes:
//!
//! - **insert**, the window's default: every key goes to the program, translated as xterm would,
//!   `Esc` included, every time. Only the mod (the key of `toggle_terminal` in the normal keymap,
//!   `C-space` by default) is Vortex's: it enters normal mode. Entering a terminal's window by any
//!   means lands here.
//! - **normal** (and select, extending in it): the terminal's lines, scrollback included, as they
//!   were when it started, are a read-only text document in a text window over the terminal's
//!   ([`vortex_view::Document::screen_lines`]), and keys are read with the normal keymap, as in a
//!   buffer: movement, search, `v` selecting, `y` yanking, `C-w`, `space`, `:`, and every remap of
//!   the normal keymap. Keys that change text do nothing, with a message. `i`, `a`, `I`, `A` and
//!   `Esc` go back to insert, the cursor where the shell has it; the mod hides the terminal (the
//!   scratch one) or leaves it (another).
//!
//! `Esc` always drops a window back to its default mode: normal in a buffer, insert in a terminal.

use vortex_core::{Range, Rope, Selection};
use vortex_view::{
    document::Mode,
    input::KeyEvent,
    keyboard::KeyCode,
    screen::ScreenId,
    terminal::{LineKind, Snapshot, Terminal},
    view::ViewPosition,
    Document, Editor, ViewId,
};

use super::input::{encode_key, encode_paste};

/// The focused window's terminal, with the focused window: the terminal's own, or the text
/// window of its lines in normal mode.
pub fn focused(editor: &Editor) -> Option<(ScreenId, ViewId)> {
    let focus = editor.tree.focus;
    if let Some(screen) = editor.tree.focused_screen() {
        return editor
            .terminals
            .is_terminal(screen)
            .then_some((screen, focus));
    }
    let view = editor.tree.try_get(focus)?;
    let screen = editor.document(view.doc)?.lines_of()?;
    editor
        .terminals
        .is_terminal(screen)
        .then_some((screen, focus))
}

fn terminal(editor: &Editor) -> Option<&Terminal> {
    let (screen, _) = focused(editor)?;
    editor.terminals.get(screen)
}

/// Whether the focused window is a terminal showing its lines (normal mode).
pub fn viewing(editor: &Editor) -> bool {
    terminal(editor).is_some_and(Terminal::viewing)
}

/// What a key did to the focused terminal.
#[derive(Debug, PartialEq, Eq)]
pub enum Handled {
    /// It isn't the terminal's: the keymap (the normal keymap, in normal mode) has it.
    No,
    Yes,
}

/// A key for the focused terminal, before the keymap. `idle`: no key, count or register is
/// pending, so that `Esc` is free. `is_mod`: the key is the terminal's mod.
pub fn handle_key(editor: &mut Editor, key: KeyEvent, idle: bool, is_mod: bool) -> Handled {
    let Some((screen, view)) = focused(editor) else {
        return Handled::No;
    };
    let esc = key.code == KeyCode::Esc && key.modifiers.is_empty();
    if editor.mode() == Mode::Insert {
        if viewing(editor) {
            // a command left insert mode on with the lines shown: typing is on the live screen
            leave_view(editor, screen);
            editor.mode = Mode::Insert;
        }
        if is_mod {
            enter_view(editor, screen, view);
            return Handled::Yes;
        }
        // a Folio document's run that ended: no program takes keys, `Esc` or `ga` goes back
        if let Some(run) = editor
            .terminals
            .get(screen)
            .and_then(|terminal| terminal.run)
            .filter(|run| run.ended)
        {
            let plain = key.modifiers.is_empty();
            let back = esc || (run.g && plain && key.code == KeyCode::Char('a'));
            if back {
                crate::folios::runs::back_from(editor, run);
            } else if let Some(terminal) = editor.terminals.get_mut(screen) {
                if let Some(run) = terminal.run.as_mut() {
                    run.g = plain && key.code == KeyCode::Char('g');
                }
            }
            return Handled::Yes;
        }
        if let Some(terminal) = editor.terminals.get(screen) {
            if let Some(bytes) = encode_key(key, &terminal.shell.input_modes()) {
                terminal.shell.write(&bytes);
            }
        }
        return Handled::Yes;
    }
    if !viewing(editor) {
        // normal mode on the live screen (a mode set from elsewhere): normal mode shows the lines
        enter_view(editor, screen, view);
    }
    if esc && idle {
        // `Esc` drops the window back to its default mode, from selecting too
        snap_back(editor, screen);
        return Handled::Yes;
    }
    Handled::No
}

/// Back to insert mode on the live screen, the cursor where the shell has it, wherever the
/// normal cursor went.
fn snap_back(editor: &mut Editor, screen: ScreenId) {
    leave_view(editor, screen);
    editor.mode = Mode::Insert;
}

/// A paste in the focused terminal: it goes to the program in insert mode, and nowhere in normal
/// mode (the lines can't change).
pub fn handle_paste(editor: &mut Editor, text: &str) -> bool {
    let Some(terminal) = terminal(editor) else {
        return false;
    };
    if editor.mode() == Mode::Insert && !terminal.viewing() {
        terminal
            .shell
            .write(&encode_paste(text, &terminal.shell.input_modes()));
    }
    true
}

/// What a terminal's normal mode does with a static command, before it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// It isn't about the terminal: the rest decides (the fork's modes may hold it).
    Pass,
    /// It is the terminal's (its own commands, the ones that walk its lines): it runs, and the
    /// fork's modes don't hold it.
    Run,
    /// Done here (snapping back to insert) or refused (it would change text): it doesn't run.
    Done,
}

/// Before a static command runs with a terminal focused in normal mode: the commands that walk
/// the lines are the terminal's, `i`/`a`/`I`/`A` snap back to insert, the commands about windows
/// and the editor pass, and the ones that change text are refused with a message.
pub fn before_command(editor: &mut Editor, name: &str) -> Gate {
    let Some((screen, view)) = focused(editor) else {
        return Gate::Pass;
    };
    if editor.mode() == Mode::Insert {
        return Gate::Pass;
    }
    if matches!(
        name,
        "insert_mode" | "append_mode" | "insert_at_line_start" | "insert_at_line_end"
    ) {
        snap_back(editor, screen);
        return Gate::Done;
    }
    if name.starts_with("terminal_") {
        return Gate::Run;
    }
    let walks = walks_lines(name);
    if walks || passes(name) {
        if !viewing(editor) {
            enter_view(editor, screen, view);
        }
        return if walks { Gate::Run } else { Gate::Pass };
    }
    editor.set_error("a terminal has no text to edit");
    Gate::Done
}

/// The commands that walk a terminal's lines: moving, selecting, scrolling, searching, yanking,
/// but not moving between windows.
fn walks_lines(name: &str) -> bool {
    use crate::watch::Effect;
    if name.starts_with("jump_view_")
        || name.starts_with("swap_view_")
        || name.starts_with("rotate_view")
        || name == "transpose_view"
    {
        return false;
    }
    matches!(name, "search_next" | "search_prev")
        || matches!(crate::watch::effect_of(name), Effect::Move | Effect::Search)
}

/// The commands that change no text and run in a terminal's normal mode as anywhere: the ones
/// about windows and the editor (pickers, `:`, the window commands, the fork's modes), `gf` (a
/// path in the output opens in the window for documents), and a few that only replay or record
/// keys.
fn passes(name: &str) -> bool {
    crate::screens::acts_on_windows(name)
        || crate::watch::effect_of(name) == crate::watch::Effect::None
        || matches!(
            name,
            "goto_file"
                | "record_macro"
                | "replay_macro"
                | "command_mode"
                | "command_palette"
                | "select_register"
                | "toggle_bookmark"
        )
}

/// Whether a terminal's live window (in insert mode, or a mouse click on it) takes the static
/// command `name`: its own, or one that walks its lines (which shows them, in normal mode).
pub fn takes(name: &str) -> bool {
    name.starts_with("terminal_")
        || matches!(
            name,
            "insert_mode" | "append_mode" | "insert_at_line_start" | "insert_at_line_end"
        )
        || walks_lines(name)
}

/// After a key with a terminal focused: a command that entered insert mode types in the shell
/// again, on its live screen.
pub fn after_key(editor: &mut Editor) {
    let Some((screen, _)) = focused(editor) else {
        return;
    };
    if editor.mode() == Mode::Insert && viewing(editor) {
        snap_back(editor, screen);
    }
}

/// Normal mode in the terminal's window `view`: the terminal's lines as they are become a
/// read-only text document in a text window over it, the cursor where the program's is (or at
/// the bottom of what was shown), the view where it was.
pub fn enter_view(editor: &mut Editor, screen: ScreenId, view: ViewId) {
    let Some(terminal) = editor.terminals.get_mut(screen) else {
        return;
    };
    let snapshot = terminal.shell.snapshot();
    let name = terminal.name();
    let rows = editor
        .tree
        .screen_view(view)
        .map(|view| view.inner_area().height.max(1) as usize)
        .unwrap_or(1);
    let terminal = editor.terminals.get_mut(screen).unwrap();
    let mut text = String::new();
    for line in &snapshot.lines {
        text.push_str(&line.text);
        text.push('\n');
    }
    let text = Rope::from(text);
    let last = snapshot.lines.len().saturating_sub(1);
    let (line, col) = match snapshot.cursor {
        Some((line, col)) if snapshot.view_top == snapshot.screen_top => (line, col),
        _ => ((snapshot.view_top + rows - 1).min(last), 0),
    };
    let line = line.min(last);
    let char_in_line = snapshot
        .lines
        .get(line)
        .map(|l| l.cols.iter().take_while(|&&c| c < col).count())
        .unwrap_or(0);
    let pos = text.line_to_char(line) + char_in_line;
    let top = text.line_to_char(snapshot.view_top.min(last));
    terminal.snapshot = Some(snapshot);
    let lines = Document::screen_lines(
        screen,
        name,
        text,
        editor.config.clone(),
        editor.syn_loader.clone(),
    );
    let (doc, lines_view) = editor.cover_with_document(view, lines);
    if let Some(terminal) = editor.terminals.get_mut(screen) {
        terminal.lines = Some(doc);
    }
    let document = editor.documents.get_mut(&doc).unwrap();
    document.set_selection(lines_view, Selection::point(pos));
    document.set_view_offset(
        lines_view,
        ViewPosition {
            anchor: top,
            ..ViewPosition::default()
        },
    );
    if editor.mode() != Mode::Normal {
        editor.mode = Mode::Normal;
    }
}

/// Back to the live screen: the window of its lines goes, and the terminal's is shown again, at
/// its bottom. The caller sets the mode.
pub fn leave_view(editor: &mut Editor, screen: ScreenId) {
    editor.drop_terminal_lines(screen);
}

/// The lines of normal mode, in the focused window: their document's id.
fn lines(editor: &Editor) -> Option<vortex_view::DocumentId> {
    let (screen, _) = focused(editor)?;
    editor.terminals.get(screen)?.lines
}

/// The lines where a prompt starts (the first line of each run of prompt lines).
fn prompt_starts(snapshot: &Snapshot) -> Vec<usize> {
    let lines = &snapshot.lines;
    (0..lines.len())
        .filter(|&i| {
            lines[i].kind == LineKind::Prompt && (i == 0 || lines[i - 1].kind != LineKind::Prompt)
        })
        .collect()
}

/// Says why the prompt keys do nothing: the shell sends no markers.
fn without_markers(editor: &mut Editor) -> bool {
    let markers = terminal(editor).is_some_and(|terminal| terminal.shell.has_markers());
    if !markers {
        editor.set_error("no prompts: the shell sends no OSC 133 markers");
    }
    !markers
}

/// The focused terminal for a command on its prompts, its lines shown (normal mode): says why
/// when there is none (another window, or a shell without markers).
fn prompts_here(editor: &mut Editor) -> Option<(ScreenId, ViewId)> {
    let Some((screen, view)) = focused(editor) else {
        editor.set_error("not a terminal");
        return None;
    };
    if without_markers(editor) {
        return None;
    }
    if !viewing(editor) {
        enter_view(editor, screen, view);
    }
    focused(editor)
}

/// `]$` (`forward`) or `[$` in a terminal's normal mode: the cursor to the start of the next or
/// previous prompt, `count` times; in select mode the selection extends to it.
pub fn goto_prompt(editor: &mut Editor, forward: bool, count: usize) {
    let Some((screen, view)) = prompts_here(editor) else {
        return;
    };
    let Some(doc) = lines(editor) else {
        return;
    };
    let starts = prompt_starts(
        editor
            .terminals
            .get(screen)
            .unwrap()
            .snapshot
            .as_ref()
            .unwrap(),
    );
    let extend = editor.mode() == Mode::Select;
    let document = editor.documents.get_mut(&doc).unwrap();
    let text = document.text().clone();
    let selection = document.selection(view).clone();
    let head_line = text.char_to_line(selection.primary().cursor(text.slice(..)));
    let mut line = head_line;
    for _ in 0..count.max(1) {
        let next = if forward {
            starts.iter().copied().find(|&start| start > line)
        } else {
            starts.iter().rev().copied().find(|&start| start < line)
        };
        match next {
            Some(next) => line = next,
            None => break,
        }
    }
    if line == head_line {
        return;
    }
    let pos = text.line_to_char(line);
    let range = selection.primary();
    let range = if extend {
        range.put_cursor(text.slice(..), pos, true)
    } else {
        Range::point(pos)
    };
    document.set_selection(view, Selection::single(range.anchor, range.head));
}

/// `mo` in a terminal's normal mode: selects the whole output of the command under the cursor (from the line
/// after its prompt and command to the line before the next prompt), or of the last command's
/// when the cursor is on the last prompt.
pub fn select_output(editor: &mut Editor) {
    let Some((screen, view)) = prompts_here(editor) else {
        return;
    };
    let Some(doc) = lines(editor) else {
        return;
    };
    let snapshot = editor
        .terminals
        .get(screen)
        .unwrap()
        .snapshot
        .as_ref()
        .unwrap();
    let lines = &snapshot.lines;
    let starts = prompt_starts(snapshot);
    let document = editor.documents.get(&doc).unwrap();
    let text = document.text().clone();
    let cursor_line = text.char_to_line(document.selection(view).primary().cursor(text.slice(..)));
    // the output of the prompt starting at `start`: the lines after its prompt lines, to the next
    // prompt, without the blank lines at its end
    let output = |start: usize| {
        let first = (start..lines.len())
            .find(|&i| lines[i].kind != LineKind::Prompt)
            .unwrap_or(lines.len());
        let mut end = starts
            .iter()
            .copied()
            .find(|&s| s > start)
            .unwrap_or(lines.len());
        while end > first && lines[end - 1].text.trim().is_empty() {
            end -= 1;
        }
        (first < end).then_some(first..end)
    };
    let at = starts.iter().rposition(|&start| start <= cursor_line);
    let found = match at {
        Some(at) => {
            output(starts[at]).or_else(|| at.checked_sub(1).and_then(|at| output(starts[at])))
        }
        None => None,
    };
    let Some(range) = found else {
        editor.set_error("no output here");
        return;
    };
    let from = text.line_to_char(range.start);
    let to = text.line_to_char(range.end);
    let document = editor.documents.get_mut(&doc).unwrap();
    document.set_selection(view, Selection::single(from, to));
}
