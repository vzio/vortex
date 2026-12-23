//! What a diff does with its keys: stepping through hunks and files, staging, opening the file, closing.

use std::path::Path;
use std::rc::Rc;

use vortex_core::Selection;
use vortex_vcs::staging::line_hunks;
use vortex_view::editor::Action;
use vortex_view::input::KeyEvent;
use vortex_view::keyboard::{KeyCode, KeyModifiers};
use vortex_view::{align_view, current, Align, Editor, ViewId};

use crate::commands::hunks;
use crate::compositor::{Compositor, Context, EventResult};

use super::{relative, render::key_help, Confirm, DiffView};

impl DiffView {
    /// `<`, `>`: the file as it was before or after the change, at the current hunk, over the
    /// diff's window; the diff waits, set aside, until it closes.
    pub(super) fn open_past(&self, side: crate::past::Side, editor: &mut Editor) -> EventResult {
        let Some((source, cwd)) = self.past.clone() else {
            editor.set_error("This diff isn't of a file in git: it has no other versions");
            return EventResult::Consumed(None);
        };
        let place = match self.line_hunks.get(self.current) {
            Some(hunk) => crate::past::Place::Hunk {
                before: hunk.before.start,
                after: hunk.after.start,
            },
            None => crate::past::Place::FirstHunk,
        };
        let view = editor.tree.focus;
        let request = crate::past::Request {
            cwd,
            source,
            side,
            place,
        };
        EventResult::Consumed(Some(Box::new(move |compositor: &mut Compositor, cx| {
            crate::past::open(
                cx.editor,
                compositor,
                request,
                crate::past::From::Diff(view),
            );
        })))
    }

    /// `n`/`N`: the next or previous hunk. Past the last or first one, the first hunk of the next
    /// file of the entry or the last hunk of the previous one, around the ends of the entry.
    pub(super) fn step_hunk(&mut self, forward: bool, editor: &mut Editor) -> EventResult {
        let last = self.hunks.len().saturating_sub(1);
        let inside = !self.hunks.is_empty()
            && if forward {
                self.current < last
            } else {
                self.current > 0
            };
        if inside {
            self.go_to_hunk(if forward {
                self.current + 1
            } else {
                self.current - 1
            });
            return EventResult::Consumed(None);
        }
        if let Some(result) = self.step_file(forward, editor) {
            return result;
        }
        // no other file with changes: around the ends of this one
        if !self.hunks.is_empty() {
            self.go_to_hunk(if forward { 0 } else { last });
        }
        EventResult::Consumed(None)
    }

    /// Replaces the view with the diff of the next (or previous) file of the entry that has
    /// changes, at its first (or last) hunk. `None` when there is no other such file.
    pub(super) fn step_file(&mut self, forward: bool, editor: &mut Editor) -> Option<EventResult> {
        let nav = self.nav.as_ref()?;
        let (list, open) = (nav.files.clone(), nav.open.clone());
        let files = list();
        let len = files.len() as isize;
        if len == 0 {
            return None;
        }
        // the files after (or before) the current one, or after the place it had when it is gone
        let current = files
            .iter()
            .position(|(change, _)| change.path() == nav.current.path());
        let (start, count) = match current {
            Some(pos) => (pos as isize + if forward { 1 } else { -1 }, len - 1),
            None => {
                let pos = files
                    .iter()
                    .position(|(change, _)| change.path() > nav.current.path())
                    .unwrap_or(files.len()) as isize;
                (if forward { pos } else { pos - 1 }, len)
            }
        };
        for step in 0..count {
            let raw = if forward { start + step } else { start - step };
            let (change, skip) = &files[raw.rem_euclid(len) as usize];
            if *skip {
                continue;
            }
            let Ok(mut view) = open(editor, change) else {
                continue;
            };
            if !view.has_changes() {
                continue;
            }
            let mut nav = self.nav.take()?;
            nav.current = change.clone();
            let select = nav.select.clone();
            view.nav = Some(nav);
            (view.height, view.visible, view.text_widths) =
                (self.height, self.visible, self.text_widths);
            view.lists = std::mem::take(&mut self.lists);
            (view.forced, view.focused) = (self.forced, self.focused);
            view.set_layout(self.layout);
            view.go_to_hunk(if forward { 0 } else { usize::MAX });
            *self = view;
            // the list it was opened from, under it, follows
            select(&mut self.lists, change);
            return Some(EventResult::Consumed(None));
        }
        None
    }

    /// `y`: yanks the current hunk's `file:lines`, as `Space :` writes them: the new side's lines,
    /// or the old side's for a hunk that only removes lines.
    pub(super) fn yank_place(&self, editor: &mut Editor) {
        let Some(hunk) = self.line_hunks.get(self.current) else {
            editor.set_error("No changes");
            return;
        };
        let (side, lines) = if hunk.after.is_empty() {
            (&self.left, &hunk.before)
        } else {
            (&self.right, &hunk.after)
        };
        let Some(path) = side.path.as_deref() else {
            editor.set_error("This buffer has no file");
            return;
        };
        let place = format!(
            "{}:{}",
            crate::yank_place::shown_path(path, false),
            crate::yank_place::lines(lines.start as usize, lines.end as usize - 1)
        );
        crate::yank_place::yank(editor, vec![place]);
    }

    /// Runs a hunk action on the current hunk, or on the whole file, then shows the result.
    pub(super) fn act(&mut self, op: hunks::Op, whole_file: bool, editor: &mut Editor) {
        let Some(actions) = &self.actions else {
            return;
        };
        if op != hunks::Op::Revert && actions.staging.is_none() {
            editor.set_status("Only the files of a git working tree can be staged");
            return;
        }
        let scope = if whole_file {
            hunks::Scope::File
        } else {
            match self.line_hunks.get(self.current) {
                Some(hunk) => hunks::Scope::Hunk(hunk.clone()),
                None => {
                    editor.set_status("No changes");
                    return;
                }
            }
        };
        match hunks::run(
            editor,
            actions,
            &self.left.text,
            &self.right.text,
            op,
            scope,
        ) {
            Ok(hunks::Outcome::Done(message)) => editor.set_status(message),
            Ok(hunks::Outcome::ConfirmDelete(path)) => {
                editor.set_warning(format!("Delete untracked {}? (y/n)", relative(&path)));
                self.confirm = Some(Confirm::Delete(path));
            }
            Err(err) => editor.set_error(err.to_string()),
        }
        self.reload(editor);
    }

    /// The answer to `confirm`.
    pub(super) fn answer(
        &mut self,
        confirm: Confirm,
        key: &KeyEvent,
        editor: &mut Editor,
    ) -> EventResult {
        let Confirm::Delete(path) = confirm;
        if key.code != KeyCode::Char('y') || !key.modifiers.is_empty() {
            editor.set_status(format!("Kept {}", relative(&path)));
            return EventResult::Consumed(None);
        }
        match hunks::delete_untracked(editor, &path) {
            // nothing left to show
            Ok(message) => {
                editor.set_status(message);
                // not `close`: the list's own message would hide this one
                self.leave(editor, false)
            }
            Err(err) => {
                editor.set_error(err.to_string());
                EventResult::Consumed(None)
            }
        }
    }

    /// Closes the view (`q`, `Esc`): its window shows what it covered, and the lists it was
    /// opened from come back (see [`super::FileNav::closed`]).
    pub(super) fn close(&mut self, editor: &Editor) -> EventResult {
        self.leave(editor, true)
    }

    /// Closes the view, the lists it was opened from back on the compositor; `tell` calls
    /// [`super::FileNav::closed`].
    pub(super) fn leave(&mut self, editor: &Editor, tell: bool) -> EventResult {
        let view = editor.tree.focus;
        let lists = std::mem::take(&mut self.lists);
        let closed = self
            .nav
            .as_ref()
            .and_then(|nav| nav.closed.clone())
            .filter(|_| tell);
        EventResult::Consumed(Some(Box::new(move |compositor: &mut Compositor, cx| {
            crate::screens::close(cx.editor, view);
            compositor.put_back(lists);
            if let Some(closed) = closed {
                closed(compositor, cx);
            }
        })))
    }

    /// Closes the view and opens the file in its window at the line of the current hunk; the
    /// lists it was opened from go. `ga` comes back to the diff. The diff of an old commit opens
    /// the file at its path of today, looked for in the background, at the place of the line in
    /// today's text.
    pub(super) fn open_file(&mut self, cx: &mut Context) -> EventResult {
        // an old commit's path, when no file is there today
        let old = match &self.past {
            Some((crate::past::Source::Commits { path, .. }, _)) => Some(path),
            _ => None,
        };
        let Some(path) = self.path.as_ref().or(old).cloned() else {
            return self.close(cx.editor);
        };
        let view = cx.editor.tree.focus;
        let line = self.current_right_line().unwrap_or(0);
        let Some((crate::past::Source::Commits { newest, .. }, cwd)) = self.past.clone() else {
            self.lists.clear();
            return EventResult::Consumed(Some(Box::new(move |_: &mut Compositor, cx| {
                open_at(cx.editor, view, &path, line, None);
            })));
        };
        let shown = self.right.text.clone();
        if path.exists() {
            self.lists.clear();
            return EventResult::Consumed(Some(Box::new(move |_: &mut Compositor, cx| {
                open_at(cx.editor, view, &path, line, Some(&shown));
            })));
        }
        let trust_full = crate::commands::git_log::trust_full(cx.editor, &cwd);
        let providers = cx.editor.diff_providers.clone();
        let screen = cx.editor.tree.screen_view(view).map(|view| view.screen);
        cx.jobs.callback(async move {
            let (today, path) = tokio::task::spawn_blocking(move || {
                let today = providers.path_today(&cwd, trust_full, &newest.id, &path);
                (today, path)
            })
            .await?;
            let call = move |editor: &mut Editor, _: &mut Compositor| {
                // the diff was left meanwhile
                if editor.tree.focus != view
                    || editor.tree.screen_view(view).map(|view| view.screen) != screen
                {
                    return;
                }
                match today {
                    Ok(Some(today)) if today.exists() => {
                        open_at(editor, view, &today, line, Some(&shown));
                    }
                    Ok(_) => editor.set_error(format!("{} is gone", relative(&path))),
                    Err(err) => editor.set_error(format!("{err}")),
                }
            };
            Ok(crate::job::Callback::EditorCompositor(Box::new(call)))
        });
        EventResult::Consumed(None)
    }

    /// What only an open diff needs, dropped when history keeps it: the lists it was opened from,
    /// what tied it to them, and its watch of the working tree. Shown again, it reads its sides
    /// again ([`Self::returned`]).
    pub fn lighten(&mut self) {
        self.lists.clear();
        self.live = None;
        if let Some(nav) = &mut self.nav {
            nav.closed = None;
            nav.select = Rc::new(|_, _| {});
        }
    }

    pub(super) fn handle_key(&mut self, key: &KeyEvent, cx: &mut Context) -> EventResult {
        let asked = self.confirm.is_some() || self.pending.is_some();
        if key.code == KeyCode::Enter && !asked {
            return self.open_file(cx);
        }
        let editor = &mut *cx.editor;
        let half_page = (self.height / 2).max(1) as isize;
        let page = self.height.max(1) as isize;

        if let Some(confirm) = self.confirm.take() {
            return self.answer(confirm, key, editor);
        }

        if let Some(prefix) = self.pending.take() {
            match (prefix, key.code) {
                ('g', KeyCode::Char('a')) => return history_step(),
                ('g', KeyCode::Char('A')) => return history_picker(),
                (']' | '[', KeyCode::Char('c')) => return self.step_hunk(prefix == ']', editor),
                ('g', KeyCode::Char('g')) => self.scroll_to(0),
                ('g', KeyCode::Char('e')) => self.scroll_to(usize::MAX),
                ('g', KeyCode::Char('h')) => self.hscroll = 0,
                ('g', KeyCode::Char('l')) => self.hscroll = self.max_hscroll(),
                _ => {}
            }
            return EventResult::Consumed(None);
        }

        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => return self.close(editor),
            KeyCode::Char('?') => return EventResult::Consumed(Some(key_help().push())),
            KeyCode::Char('c') if ctrl => return self.close(editor),
            // the window menu, the space menu and the command line are the editor's
            KeyCode::Char('w') if ctrl => return EventResult::Ignored(None),
            KeyCode::Char(':' | ' ') => return EventResult::Ignored(None),
            KeyCode::Char('>') => return self.open_past(crate::past::Side::After, editor),
            KeyCode::Char('<') => return self.open_past(crate::past::Side::Before, editor),
            KeyCode::Char('t') => {
                let layout = self.layout.other();
                self.forced = Some(layout);
                self.set_layout(layout);
            }
            KeyCode::Char('d') if ctrl => self.page_by(half_page, editor),
            KeyCode::Char('u') if ctrl => self.page_by(-half_page, editor),
            KeyCode::Char('f') if ctrl => self.page_by(page, editor),
            KeyCode::Char('b') if ctrl => self.page_by(-page, editor),
            KeyCode::Char('j') | KeyCode::Down => self.scroll_by(1),
            KeyCode::Char('k') | KeyCode::Up => self.scroll_by(-1),
            KeyCode::PageDown => self.page_by(page, editor),
            KeyCode::PageUp => self.page_by(-page, editor),
            KeyCode::Home => self.scroll_to(0),
            KeyCode::Char('G') | KeyCode::End => self.scroll_to(usize::MAX),
            KeyCode::Char('y') => self.yank_place(editor),
            KeyCode::Char('n') => return self.step_hunk(true, editor),
            KeyCode::Char('N') => return self.step_hunk(false, editor),
            KeyCode::Char('s') => self.act(hunks::Op::Stage, false, editor),
            KeyCode::Char('S') => self.act(hunks::Op::Stage, true, editor),
            KeyCode::Char('u') => self.act(hunks::Op::Unstage, false, editor),
            KeyCode::Char('U') => self.act(hunks::Op::Unstage, true, editor),
            KeyCode::Char('r') => self.act(hunks::Op::Revert, false, editor),
            KeyCode::Char('R') => self.act(hunks::Op::Revert, true, editor),
            KeyCode::Char(c @ (']' | '[' | 'g')) => self.pending = Some(c),
            KeyCode::Char('h') | KeyCode::Left => self.hscroll = self.hscroll.saturating_sub(4),
            KeyCode::Char('l') | KeyCode::Right => {
                self.hscroll = (self.hscroll + 4).min(self.max_hscroll())
            }
            KeyCode::Char('0') => self.hscroll = 0,
            KeyCode::Char('w') => {
                self.wrap = !self.wrap;
                self.hscroll = 0;
                self.scroll_to(self.scroll);
            }
            _ => {}
        }
        EventResult::Consumed(None)
    }
}

/// Closes the diff in `view` and opens `path` there at `line`: a line of `shown`, the version the
/// diff shows, when that isn't the file of today.
fn open_at(editor: &mut Editor, view: ViewId, path: &Path, line: usize, shown: Option<&str>) {
    // the diff is where the file was opened from: it goes in the window's history
    crate::screens::close(editor, view);
    let opened = editor.without_history(|editor| {
        editor.open(path, Action::Replace)?;
        let (view, doc) = current!(editor);
        let text = doc.text();
        let line = match shown {
            Some(shown) => {
                let hunks = line_hunks(&text.to_string(), shown);
                crate::past::to_before(line as u32, &hunks) as usize
            }
            None => line,
        };
        let pos = text.line_to_char(line.min(text.len_lines().saturating_sub(1)));
        doc.set_selection(view.id, Selection::point(pos));
        align_view(doc, view, Align::Center);
        anyhow::Ok(())
    });
    if let Err(err) = opened {
        editor.set_error(format!("{err}"));
    }
}

/// Opens the history picker over the diff: `gA`. Going to a place leaves the diff, as `ga` does.
pub(super) fn history_picker() -> EventResult {
    EventResult::Consumed(Some(Box::new(
        |compositor: &mut Compositor, cx: &mut Context| {
            crate::history::open_history_picker(compositor, cx.editor, None);
        },
    )))
}

/// Takes a history step from the diff: `ga` shows what the window held, the diff kept in its
/// history.
pub(super) fn history_step() -> EventResult {
    EventResult::Consumed(Some(Box::new(
        move |compositor: &mut Compositor, cx: &mut Context| {
            crate::history::step(compositor, cx.editor, 1);
        },
    )))
}
