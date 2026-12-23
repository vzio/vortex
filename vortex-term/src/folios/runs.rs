//! Folio documents run commands (see docs/guide/codex/running-commands.md): a fenced block whose
//! info string's first word is a shell (`sh`, `bash`, `zsh`, `fish`, `shell`, `console`) runs, by
//! an explicit key, in a terminal of its own; its result is drawn beside it, and a task list item
//! over it is checked or unchecked by it.
//!
//! The safety model: **you run what you read, and only that**. Only the block (or the selected
//! lines of it) under the cursor runs, on `space x`, `r` in render mode or `:folio-run`; nothing
//! runs a document, several blocks or the next one, and nothing runs on opening, drawing or
//! saving. What runs is the block's text as shown, nothing added, as a script: `<shell> -c
//! <text>` in the repository's root. A command with characters that aren't plain ASCII asks
//! first.
//!
//! - [`blocks`]: the runnable blocks and task items of a document.
//! - [`chars`]: the characters that ask, and those drawn as marks.
//! - [`store`]: the results, in memory.
//! - [`check`]: the boxes that check themselves.
//! - [`draw`]: what render mode and the editing view show.

pub mod blocks;
pub mod chars;
pub mod check;
pub mod draw;
pub mod store;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::bail;
use tokio::sync::mpsc::unbounded_channel;
use vortex_view::{
    handlers::Handlers,
    screen::{Placement, Screen, ScreenId},
    terminal::{Exit, RerunWatch, RunTerminal, Shell, ShellEvent, ShellOptions, Size, Terminal},
    tree::Layout,
    Document, DocumentId, Editor, ViewId,
};

use crate::events::{DocumentDidSave, PreviewDidOpen};
use crate::job;
use blocks::{Key, Runnable, Tag};
use store::{Going, State, Store};
use vortex_view::events::DocumentPathDidChange;

/// The folder a document's commands run in: the root of the git repository it is in, else its
/// own folder.
pub fn workdir(doc: &Path) -> Option<PathBuf> {
    let folder = doc.parent()?;
    Some(git_root(folder).unwrap_or_else(|| folder.to_path_buf()))
}

fn git_root(folder: &Path) -> Option<PathBuf> {
    folder
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
}

/// What a document's results go stale with: the files of its git repository, else of the folder
/// its `.vortex/folios/` is in.
pub fn root_of(doc: &Path) -> Option<PathBuf> {
    let folder = doc.parent()?;
    git_root(folder).or_else(|| super::pin::root_of(doc))
}

/// The lines a run is asked for, in the document: every line a selection touches, and whether
/// the selection is only a cursor (then the whole block runs).
pub struct Asked {
    pub lines: Vec<std::ops::Range<usize>>,
    pub cursor: bool,
}

impl Asked {
    /// The block on `line`, whole.
    pub fn line(line: usize) -> Self {
        Self {
            lines: std::iter::once(line..line + 1).collect(),
            cursor: true,
        }
    }

    /// The lines of the document's selection in the window `view`.
    pub fn selection(doc: &Document, view: ViewId) -> Self {
        let text = doc.text().slice(..);
        let selection = doc.selection(view);
        let cursor = selection.len() == 1 && selection.primary().len() <= 1;
        let lines = selection
            .iter()
            .map(|range| {
                let (first, last) = range.line_range(text);
                first..last + 1
            })
            .collect();
        Self { lines, cursor }
    }
}

/// A run ready to start, once asked when it holds characters that ask.
#[derive(Debug, Clone)]
pub struct Prepared {
    doc: DocumentId,
    path: PathBuf,
    key: Key,
    /// The block's lines run (indices), when not all of them.
    only: Option<Vec<usize>>,
    script: String,
    command: Vec<String>,
    cwd: PathBuf,
    from: ViewId,
}

/// What `:folio-run` does next.
pub enum Next {
    Started,
    /// The command holds characters that ask first: [`question`].
    Ask(Prepared),
}

/// `space x`, `r`, `:folio-run`: runs the block of document `doc` that `asked` names, or says why
/// not (the error is the caller's to show). Never more than that one block.
pub fn request(
    editor: &mut Editor,
    doc: DocumentId,
    asked: &Asked,
    from: ViewId,
) -> anyhow::Result<Next> {
    let Some(document) = editor.document(doc) else {
        bail!("no document");
    };
    let Some(path) = document
        .path()
        .map(Path::to_path_buf)
        .filter(|path| super::is_folio(path))
    else {
        bail!("not a Folio document: blocks run in .vortex/folios/ only");
    };
    let runnable = blocks::read(&document.text().to_string());
    let touched: Vec<usize> = runnable
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, block)| {
            asked
                .lines
                .iter()
                .any(|lines| lines.start < block.span().end && block.span().start < lines.end)
        })
        .map(|(i, _)| i)
        .collect();
    let block = match touched.as_slice() {
        [] => bail!("not a runnable block: only sh, bash, zsh, fish, shell and console blocks run"),
        [one] => &runnable.blocks[*one],
        _ => bail!("the selection spans several blocks: one runs at a time"),
    };
    let span = block.span();
    if asked
        .lines
        .iter()
        .any(|lines| lines.start < span.start || lines.end > span.end)
    {
        bail!("the selection reaches outside the block");
    }
    // the block's lines selected, by their index
    let mut only: Vec<usize> = (0..block.lines.len())
        .filter(|&i| {
            let line = block.line_of(i);
            asked.lines.iter().any(|lines| lines.contains(&line))
        })
        .collect();
    only.dedup();
    let only =
        (!asked.cursor && !only.is_empty() && only.len() < block.lines.len()).then_some(only);
    let Some(script) = block.script(only.as_deref()) else {
        if block.tag == Tag::Console {
            bail!("nothing to run: a console block runs its lines starting with `$ `");
        }
        bail!("nothing to run: the block is empty");
    };
    let key = block.key.clone();
    if store::with(editor, |runs| runs.going_of(&path, &key).is_some()) {
        bail!("this block is already running");
    }
    let lines = only
        .as_ref()
        .map(|only| only.iter().map(|i| i + 1).collect::<Vec<_>>());
    let command = match shell(editor, block.tag) {
        Ok(command) => command,
        Err(why) => {
            store::with(editor, |runs| {
                runs.set(&path, &key, State::Error(why.clone()), lines)
            });
            vortex_event::request_redraw();
            bail!(why);
        }
    };
    let cwd = workdir(&path).unwrap_or_else(|| PathBuf::from("."));
    let prepared = Prepared {
        doc,
        path,
        key,
        only,
        script,
        command,
        cwd,
        from,
    };
    if chars::suspects(&prepared.script).is_empty() {
        start(editor, prepared)?;
        Ok(Next::Started)
    } else {
        Ok(Next::Ask(prepared))
    }
}

/// The program and its arguments that run a block of `tag`, the script to be added last: the
/// shell it names (`bash -c`), or the editor's (`[editor] shell`, `sh -c` by default). An error
/// saying which one when it isn't installed.
fn shell(editor: &Editor, tag: Tag) -> Result<Vec<String>, String> {
    let command = match tag.program() {
        Some(program) => vec![program.to_string(), "-c".to_string()],
        None => {
            let shell = editor.config().shell.clone();
            if shell.is_empty() {
                vec!["sh".to_string(), "-c".to_string()]
            } else {
                shell
            }
        }
    };
    match vortex_stdx::env::which(&command[0]) {
        Ok(_) => Ok(command),
        Err(_) => Err(format!("{} not found", command[0])),
    }
}

/// Runs what `asked` names in document `doc`, showing why not as an error; when the command holds
/// characters that ask first, gives the run to ask about ([`question`]) instead.
pub fn run(editor: &mut Editor, doc: DocumentId, asked: &Asked, from: ViewId) -> Option<Prepared> {
    match request(editor, doc, asked, from) {
        Ok(Next::Started) => None,
        Ok(Next::Ask(prepared)) => Some(prepared),
        Err(err) => {
            editor.set_error(err.to_string());
            None
        }
    }
}

/// `space x`, `:folio-run`: runs the block under the focused window's selection; on a page, the
/// one at the reading line, whole.
pub fn run_focused(editor: &mut Editor) -> Option<Prepared> {
    let from = editor.tree.focus;
    let place = match editor.tree.try_get(from) {
        Some(view) => Some((
            view.doc,
            Asked::selection(&editor.documents[&view.doc], from),
        )),
        None => {
            crate::markdown_view::reading_place(editor).map(|(doc, line)| (doc, Asked::line(line)))
        }
    };
    let Some((doc, asked)) = place else {
        editor.set_error("not a Folio document: blocks run in .vortex/folios/ only");
        return None;
    };
    run(editor, doc, &asked, from)
}

/// The answers to the question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Cancel,
    Run,
}

impl crate::ui::menu::Item for Answer {
    type Data = ();

    fn format(&self, _data: &Self::Data) -> tui::widgets::Row<'_> {
        match self {
            Answer::Cancel => "Cancel",
            Answer::Run => "Run",
        }
        .into()
    }
}

/// The question's text: what may be hidden in the command, character by character, with its
/// line as it shows with the marks.
pub fn question_text(script: &str) -> String {
    let suspects = chars::suspects(script);
    let lines: Vec<&str> = script.split('\n').collect();
    let mut text = String::from(
        "This command contains characters that may be invisible or look like others:\n",
    );
    let mut last_line = 0;
    for suspect in &suspects {
        text.push_str(&format!(
            "\n  {} at line {}, column {}",
            chars::describe(suspect.ch),
            suspect.line,
            suspect.column
        ));
        if suspect.line != last_line {
            last_line = suspect.line;
            if let Some(line) = lines.get(suspect.line - 1) {
                text.push_str(&format!("\n      {}", chars::marked(line)));
            }
        }
    }
    text.push_str("\n\nRun it?");
    text
}

/// Asks before running a command that holds characters that aren't plain ASCII: cancel is the
/// default.
pub fn question(prepared: Prepared) -> crate::ui::Select<Answer> {
    let text = question_text(&prepared.script);
    let prepared = RefCell::new(Some(prepared));
    crate::ui::Select::new(
        text,
        [Answer::Cancel, Answer::Run],
        (),
        move |editor, answer, event| {
            if event != crate::ui::PromptEvent::Validate || *answer != Answer::Run {
                return;
            }
            if let Some(prepared) = prepared.borrow_mut().take() {
                if let Err(err) = start(editor, prepared) {
                    editor.set_error(err.to_string());
                }
            }
        },
    )
}

/// The command echoed as a shell shows it, first on the terminal's screen: `$ ` before its first
/// line, `> ` before the others, its hidden characters as marks.
fn banner(script: &str) -> String {
    let mut banner = String::new();
    for (i, line) in script.split('\n').enumerate() {
        let prompt = if i == 0 { "$ " } else { "> " };
        banner.push_str("\x1b[1m");
        banner.push_str(prompt);
        banner.push_str(&chars::marked(line));
        banner.push_str("\x1b[0m\r\n");
    }
    banner
}

/// The terminal's name: `run: cargo test`.
fn name(script: &str) -> String {
    let first = script.lines().next().unwrap_or_default();
    let mut name: String = chars::marked(first).chars().take(40).collect();
    if script.lines().count() > 1 || first.chars().count() > 40 {
        name.push('…');
    }
    format!("run: {name}")
}

/// Starts the run: its terminal opens below the window it was asked from, focused, and runs
/// `<shell> -c <text>` in the repository's root, with nothing else set up.
fn start(editor: &mut Editor, prepared: Prepared) -> anyhow::Result<()> {
    let Prepared {
        doc,
        path,
        key,
        only,
        script,
        mut command,
        cwd,
        from,
    } = prepared;
    // it may have started while the question was asked
    if store::with(editor, |runs| runs.going_of(&path, &key).is_some()) {
        bail!("this block is already running");
    }
    command.push(script.clone());
    let area = editor.tree.area();
    let options = ShellOptions {
        command,
        cwd: Some(cwd),
        env: Vec::new(),
        path_prefix: None,
        integration: false,
        size: Size {
            rows: (area.height / 3).max(2),
            cols: area.width.max(2),
        },
        scrollback: editor.config().terminal.scrollback,
        banner: banner(&script),
    };
    let (sender, mut receiver) = unbounded_channel();
    let shell = Shell::spawn(options, sender)?;
    let screen = editor.add_screen(Screen::new(vortex_view::terminal::KIND, name(&script)));
    let id = store::with(editor, |runs| runs.next_id());
    let started = Instant::now();
    store::with(editor, |runs| {
        runs.started(
            id,
            Going {
                path,
                key,
                lines: only.map(|only| only.iter().map(|i| i + 1).collect()),
                started,
                terminal: screen,
                stopping: false,
            },
        )
    });
    tokio::spawn(async move {
        while let Some(event) = receiver.recv().await {
            match event {
                ShellEvent::Exited(exit) => {
                    job::dispatch(move |editor, _| ended(editor, id, screen, exit)).await;
                    break;
                }
                _ => vortex_event::request_redraw(),
            }
        }
    });
    // the spinner and the time so far, while it runs
    let store = store::of(editor).clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if !store.with(|runs| runs.going.contains_key(&id)) {
                break;
            }
            vortex_event::request_redraw();
        }
    });
    let mut terminal = Terminal::new(shell, RerunWatch::default());
    terminal.run = Some(RunTerminal {
        from,
        doc,
        ended: false,
        g: false,
    });
    editor.terminals.list.insert(screen, terminal);
    show(editor, screen, doc, from);
    Ok(())
}

/// Shows the run's terminal: in place of the document's runs that ended (their results are beside
/// their blocks), else below the window it was asked from.
fn show(editor: &mut Editor, screen: ScreenId, doc: DocumentId, from: ViewId) {
    let ended: Vec<ScreenId> = editor
        .terminals
        .list
        .iter()
        .filter(|(_, terminal)| terminal.run.is_some_and(|run| run.doc == doc && run.ended))
        .map(|(&screen, _)| screen)
        .collect();
    for screen in ended {
        editor.close_screen(screen);
    }
    if editor.tree.contains(from) {
        editor.focus(from);
    }
    editor.open_screen(screen, Placement::Split(Layout::Horizontal));
}

/// The run `id` in the terminal `screen` ended: how, on its screen and beside its block; its
/// items' boxes after a whole run.
fn ended(editor: &mut Editor, id: u64, screen: ScreenId, exit: Exit) {
    let Some(going) = store::with(editor, |runs| runs.going.get(&id).cloned()) else {
        return;
    };
    let took = going.started.elapsed();
    let at = chrono::Local::now().format("%H:%M").to_string();
    let terminal = editor.terminals.get_mut(screen);
    let state = if going.stopping || terminal.is_none() {
        State::Stopped
    } else {
        match exit {
            Exit::Code(0) => State::Passed { took, at },
            Exit::Code(code) => State::Failed { code, took, at },
            Exit::Signal(signal) => State::Killed { signal, took, at },
            Exit::Unknown => State::Error("how it ended is unknown".to_string()),
        }
    };
    if let Some(terminal) = terminal {
        let color = match &state {
            State::Passed { .. } => "32",
            State::Stopped => "2",
            _ => "31",
        };
        terminal
            .shell
            .show(&format!("\r\n\x1b[{color}m[{}]\x1b[0m", state.text()));
        if let Some(run) = &mut terminal.run {
            run.ended = true;
        }
    }
    let doc = editor
        .document_by_path(&going.path)
        .filter(|doc| {
            blocks::read(&doc.text().to_string())
                .find(&going.key)
                .is_some()
        })
        .map(|doc| doc.id());
    let whole = going.lines.is_none();
    store::with(editor, |runs| runs.ended(id, state, doc.is_some()));
    if let (Some(doc), true) = (doc, whole) {
        check::apply(editor, doc, &going.key);
    }
    vortex_event::request_redraw();
}

/// `Esc` in a run's terminal once it ended: back to the window it was run from (the terminal
/// stays until closed).
pub fn back_from(editor: &mut Editor, run: RunTerminal) {
    let to = if editor.tree.contains(run.from) {
        // the window that shows it now (render mode may cover it)
        Some(editor.tree.top_of(run.from))
    } else {
        editor.views_of(run.doc).next()
    };
    match to {
        Some(view) => editor.focus(view),
        None => {
            if let Some(view) = editor.document_view() {
                editor.focus(view);
            }
        }
    }
}

/// `:folio-run-stop`: stops the run of the focused run terminal, else of the block under the
/// cursor: its process group gets `SIGTERM`, then `SIGKILL` a second later if it still runs.
pub fn stop(editor: &mut Editor) -> anyhow::Result<()> {
    let id = focused_run(editor).or_else(|| cursor_run(editor));
    let Some(id) = id else {
        bail!("no run of this block is going");
    };
    let Some(screen) = store::with(editor, |runs| {
        let going = runs.going.get_mut(&id)?;
        going.stopping = true;
        Some(going.terminal)
    }) else {
        bail!("no run of this block is going");
    };
    #[cfg(unix)]
    {
        signal(editor, screen, libc::SIGTERM);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            job::dispatch(move |editor, _| {
                if store::with(editor, |runs| runs.going.contains_key(&id)) {
                    signal(editor, screen, libc::SIGKILL);
                }
            })
            .await;
        });
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (id, screen);
        bail!("a run's processes can't be stopped here: close its terminal")
    }
}

#[cfg(unix)]
fn signal(editor: &Editor, screen: ScreenId, signal: i32) {
    if let Some(terminal) = editor.terminals.get(screen) {
        if let Err(err) = terminal.shell.signal_group(signal) {
            log::warn!("stopping a run: {err}");
        }
    }
}

/// The run of the focused terminal, if it is a run's.
fn focused_run(editor: &Editor) -> Option<u64> {
    let (screen, _) = crate::terminal::modes::focused(editor)?;
    store::with(editor, |runs| {
        runs.going
            .iter()
            .find(|(_, going)| going.terminal == screen)
            .map(|(id, _)| *id)
    })
}

/// The run of the block under the cursor of the focused document, or at its page's reading line.
fn cursor_run(editor: &mut Editor) -> Option<u64> {
    let (doc, line) = match crate::markdown_view::reading_place(editor) {
        Some(place) => place,
        None => {
            let (view, doc) = vortex_view::current_ref!(editor);
            let text = doc.text().slice(..);
            let cursor = doc.selection(view.id).primary().cursor(text);
            (doc.id(), text.char_to_line(cursor))
        }
    };
    let doc = editor.document(doc)?;
    let path = doc.path()?;
    let runnable = blocks::read(&doc.text().to_string());
    let block = &runnable.blocks[runnable.block_at(line)?];
    store::with(editor, |runs| runs.going_of(path, &block.key))
}

/// Whether there are results of runs, or runs.
pub(crate) fn any(editor: &Editor) -> bool {
    store::with(editor, |runs| {
        !runs.results.is_empty() || !runs.going.is_empty()
    })
}

/// A save makes the results in its repository stale.
pub(crate) fn saved(event: &mut DocumentDidSave) {
    if let Some(doc) = event.editor.document(event.doc) {
        changed(store::of(event.editor), event.old_path.as_deref(), doc);
    }
}

/// A file changed (a buffer edited or read again, a save): results go stale; a Folio document's
/// edit drops the results of the blocks it no longer has.
fn changed(store: &Store, path: Option<&Path>, doc: &Document) {
    let Some(path) = path else {
        return;
    };
    store.with(|runs| {
        if runs.has(path) {
            let runnable = blocks::read(&doc.text().to_string());
            runs.keep_only(path, &runnable);
        }
        runs.file_changed(path);
    });
}

/// What a document keeps while it is a Folio document: its blocks, as its text is now.
struct Read(Arc<Runnable>);

/// The runnable blocks of `doc`, read once per version of its text.
pub fn runnable_of(doc: &Document) -> Arc<Runnable> {
    match doc.extensions.get::<Read>() {
        Some(read) => read.0.clone(),
        None => Arc::new(blocks::read(&doc.text().to_string())),
    }
}

/// Reads the blocks of a Folio document again: its text is new. Their lines always soft wrap in
/// the editing view, so that what runs shows whole.
fn read(doc: &mut Document) {
    if super::is_folio_doc(doc) {
        let runnable = Arc::new(blocks::read(&doc.text().to_string()));
        doc.set_always_wrapped(runnable.blocks.iter().map(blocks::Block::span).collect());
        doc.extensions.insert(Read(runnable));
    } else if doc.extensions.remove::<Read>().is_some() {
        doc.set_always_wrapped(Vec::new());
    }
}

/// [`read`], for a document shown without being open: the pickers' preview.
pub(crate) fn preview(event: &mut PreviewDidOpen) {
    read(event.doc);
}

/// The marks of the characters that may hide in the shell blocks of `doc`, when it is a Folio
/// document: zero-width characters, bidi controls and ASCII controls (not tabs; a lone carriage
/// return is a line break, which the editor draws already). Visible non-ASCII stays as it is.
pub fn char_marks(doc: &Document) -> vortex_view::document::CharMarks {
    use vortex_core::graphemes::{ensure_grapheme_boundary_prev, next_grapheme_boundary};
    use vortex_core::text_annotations::{InlineAnnotation, Overlay};
    let mut marks = vortex_view::document::CharMarks::default();
    if !super::is_folio_doc(doc) {
        return marks;
    }
    let text = doc.text().slice(..);
    for block in &runnable_of(doc).blocks {
        for i in 0..block.lines.len() {
            let line = block.line_of(i);
            if line >= text.len_lines() {
                break;
            }
            let start = text.line_to_char(line);
            for (offset, ch) in text.line(line).chars().enumerate() {
                if !chars::is_hidden(ch) || ch == '\r' || ch == '\n' {
                    continue;
                }
                let at = start + offset;
                let mark = chars::mark(ch);
                if ensure_grapheme_boundary_prev(text, at) == at {
                    marks
                        .before
                        .push(InlineAnnotation::new(at, &mark[..mark.len() - 1]));
                    marks.over.push(Overlay::new(at, ">"));
                } else {
                    let after = next_grapheme_boundary(text, at);
                    marks.before.push(InlineAnnotation::new(after, mark));
                }
            }
        }
    }
    // annotations go in the order of the text
    marks.before.sort_by_key(|mark| mark.char_idx);
    marks
}

/// A document has another file now (saved under another name, or moved): its results and its runs
/// going on go with it, and it is read as what it is there.
pub(super) fn path_changed(event: &mut DocumentPathDidChange) {
    let store = store::of(event.editor).clone();
    let Some(doc) = event.editor.document_mut(event.doc) else {
        return;
    };
    if let (Some(old), Some(new)) = (event.old_path.as_deref(), doc.path()) {
        store.with(|runs| runs.moved(old, new));
    }
    read(doc);
    if super::is_folio_doc(doc) || !doc.decorations.char_marks.before.is_empty() {
        doc.decorations.char_marks = char_marks(doc);
    }
}

/// Registers the hooks that keep the results: edits and reloads make them stale, a document's
/// close drops its results. The editor gets its store of them.
pub fn register_hooks(handlers: &mut Handlers) {
    use vortex_event::register_hook;
    use vortex_view::events::{DocumentDidChange, DocumentDidClose, DocumentDidOpen};
    let store = Store::default();
    handlers.extensions.insert(store.clone());
    let changes = store.clone();
    register_hook!(move |event: &mut DocumentDidChange<'_>| {
        if !event.ghost_transaction {
            changed(&changes, event.doc.path(), event.doc);
        }
        read(event.doc);
        if super::is_folio_doc(event.doc) || !event.doc.decorations.char_marks.before.is_empty() {
            event.doc.decorations.char_marks = char_marks(event.doc);
        }
        Ok(())
    });
    register_hook!(move |event: &mut DocumentDidOpen<'_>| {
        if let Some(doc) = event.editor.document_mut(event.doc) {
            read(doc);
            if super::is_folio_doc(doc) {
                doc.decorations.char_marks = char_marks(doc);
            }
        }
        Ok(())
    });
    register_hook!(move |event: &mut DocumentDidClose<'_>| {
        if let Some(path) = event.doc.path() {
            store.with(|runs| runs.closed(path));
        }
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_lists_each_character() {
        let text = question_text("echo ok\necho \"\u{202e}gpj.exe\" \x1b");
        assert_eq!(
            text,
            "This command contains characters that may be invisible or look like others:\n\
             \n  U+202E right-to-left override at line 2, column 7\
             \n      echo \"<U+202E>gpj.exe\" <ESC>\
             \n  U+001B escape (ESC) at line 2, column 17\
             \n\nRun it?"
        );
    }

    #[test]
    fn the_banner_echoes_the_command() {
        assert_eq!(
            banner("make\nmake test"),
            "\x1b[1m$ make\x1b[0m\r\n\x1b[1m> make test\x1b[0m\r\n"
        );
        assert_eq!(banner("echo \x1b[2J"), "\x1b[1m$ echo <ESC>[2J\x1b[0m\r\n");
    }

    #[test]
    fn names() {
        assert_eq!(name("cargo test"), "run: cargo test");
        assert_eq!(name("a\nb"), "run: a…");
    }
}
