//! What the keys of the Archive do.

use std::num::NonZeroUsize;

use vortex_codex::archive::PathKind;
use vortex_codex_layout::Direction;
use vortex_vcs::CommitInfo;
use vortex_view::{
    input::KeyEvent,
    keyboard::{KeyCode, KeyModifiers},
    Editor,
};

use super::screen::{Archive, Mode};
use super::session::{self, Past};
use crate::commands::{self, git_log};
use crate::past;
use crate::ui::keyhelp::KeyHelp;

/// What a key did.
pub enum KeyResult {
    Ignored,
    Consumed,
    Close,
    /// The Archive, and the Codex under it.
    CloseAll,
}

impl Archive {
    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut commands::Context) -> KeyResult {
        let shift_only = key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT;
        if !shift_only {
            return KeyResult::Ignored;
        }
        // (the count typed before the key is the editor's: the context of a key has none yet)
        let count = cx.editor.count.map_or(1, NonZeroUsize::get);
        let result = match (&self.mode, key.code) {
            (_, KeyCode::Char('V')) => KeyResult::CloseAll,
            (_, KeyCode::Char('?')) => {
                cx.callback.push(help().push());
                KeyResult::Consumed
            }
            (Mode::Playing(_), KeyCode::Esc) => KeyResult::Close,
            (Mode::Playing(_), KeyCode::Enter) => {
                self.skip();
                KeyResult::Consumed
            }
            (Mode::Playing(_), _) => KeyResult::Ignored,
            (_, KeyCode::Tab) => {
                self.on_map = !self.on_map;
                KeyResult::Consumed
            }
            _ if self.on_map => self.map_key(key.code, cx),
            _ => self.graph_key(key.code, count, cx),
        };
        if !matches!(result, KeyResult::Ignored) {
            cx.editor.count = None;
        }
        result
    }

    fn graph_key(&mut self, key: KeyCode, count: usize, cx: &mut commands::Context) -> KeyResult {
        let rows = count as i64;
        match key {
            KeyCode::Esc => return KeyResult::Close,
            KeyCode::Char('j') | KeyCode::Down => self.move_rows(cx.editor, rows),
            KeyCode::Char('k') | KeyCode::Up => self.move_rows(cx.editor, -rows),
            KeyCode::Char(c @ ('h' | 'l')) => {
                for _ in 0..count.min(vortex_codex_layout::commits::LANES) {
                    let to = self.past(cx.editor, |past, at| past.commits.beside(at, c == 'l'));
                    let Some(to) = to.flatten() else {
                        break;
                    };
                    self.go(to);
                }
            }
            KeyCode::Char('/') => self.search_prompt(cx),
            KeyCode::Char(c @ ('n' | 'N')) => {
                for _ in 0..count.min(1000) {
                    self.next_match(cx.editor, c == 'n');
                }
            }
            KeyCode::Char('y') => {
                let hash = self.past(cx.editor, |past, at| past.commits.hex(at));
                crate::yank_place::yank(cx.editor, hash.into_iter().collect());
            }
            KeyCode::Enter => self.open_changes(cx),
            _ => return KeyResult::Ignored,
        }
        KeyResult::Consumed
    }

    fn map_key(&mut self, key: KeyCode, cx: &mut commands::Context) -> KeyResult {
        let direction = |c: char| match c.to_ascii_lowercase() {
            'h' => Some(Direction::Left),
            'j' => Some(Direction::Down),
            'k' => Some(Direction::Up),
            'l' => Some(Direction::Right),
            _ => None,
        };
        match key {
            KeyCode::Esc => {
                if !self.map.leave() {
                    self.on_map = false;
                }
            }
            KeyCode::Enter => self.enter(cx),
            KeyCode::Char('+' | '=') => self.map.zoom(true),
            KeyCode::Char('-') => self.map.zoom(false),
            KeyCode::Char('t') => self.map.tree_lines = !self.map.tree_lines,
            KeyCode::Char('c') => self.map.tint = !self.map.tint,
            KeyCode::Char(c) => match direction(c) {
                Some(direction) => self.map.move_cursor(direction, c.is_ascii_uppercase()),
                None => return KeyResult::Ignored,
            },
            _ => return KeyResult::Ignored,
        }
        KeyResult::Consumed
    }

    /// The commands of the keymap that mean something in the graph. Returns whether `name` is one.
    pub fn command(&mut self, name: &str, count: Option<NonZeroUsize>, editor: &Editor) -> bool {
        if self.on_map || matches!(self.mode, Mode::Playing(_)) {
            return false;
        }
        let page = i64::from(self.rows.max(1));
        let row = count.map_or(0, NonZeroUsize::get) as i64;
        match name {
            "goto_file_start" | "goto_line" => self.go_to_row(editor, row.max(1) - 1),
            "goto_last_line" | "goto_file_end" => self.go_to_row(editor, i64::MAX),
            "page_cursor_half_down" => self.move_rows(editor, (page / 2).max(1)),
            "page_cursor_half_up" => self.move_rows(editor, -(page / 2).max(1)),
            "page_down" | "page_cursor_down" => self.move_rows(editor, page),
            "page_up" | "page_cursor_up" => self.move_rows(editor, -page),
            _ => return false,
        }
        true
    }

    /// `f` on what was read, and the commit of the cursor.
    fn past<R>(&self, editor: &Editor, f: impl FnOnce(&Past, u32) -> R) -> Option<R> {
        let at = self.at?;
        session::with(editor, self.root(), |session| {
            (at < session.past.commits.len() as u32).then(|| f(&session.past, at))
        })?
    }

    fn move_rows(&mut self, editor: &Editor, rows: i64) {
        if let Some(row) = self.past(editor, |past, at| past.commits.turned(at)) {
            self.go_to_row(editor, i64::from(row) + rows);
        }
    }

    fn go_to_row(&mut self, editor: &Editor, row: i64) {
        let to = self.past(editor, |past, _| {
            let last = past.commits.len() as i64 - 1;
            past.commits.turned(row.clamp(0, last) as u32)
        });
        if let Some(to) = to {
            self.go(to);
        }
    }

    /// `/`: asks for what to search; the next draw goes there.
    fn search_prompt(&mut self, cx: &mut commands::Context) {
        let asked = self.asked.clone();
        let prompt = crate::ui::Prompt::new(
            "commit:".into(),
            None,
            |_, _| Vec::new(),
            move |_, input: &str, event| {
                if event == crate::ui::PromptEvent::Validate && !input.is_empty() {
                    *asked.borrow_mut() = Some(input.to_lowercase());
                }
            },
        );
        cx.callback.push(Box::new(move |compositor, _| {
            compositor.push(Box::new(prompt))
        }));
    }

    /// Goes to the next commit that matches, an older one or a newer one.
    pub fn next_match(&mut self, editor: &mut Editor, older: bool) {
        let Some(query) = self.query.clone() else {
            return;
        };
        let to = self.past(editor, |past, at| {
            let commits = &past.commits;
            commits.search(at, older, |age| commits.matches(age, &query))
        });
        match to {
            Some(Some(to)) => self.go(to),
            Some(None) => editor.set_error(format!("No commit matches '{query}'")),
            None => {}
        }
    }

    fn info(&self, editor: &Editor) -> Option<CommitInfo> {
        self.past(editor, |past, at| CommitInfo {
            id: past.commits.hex(at),
            short_id: past.short_hex(at),
            summary: past.commits.summary(at).to_string(),
            author: past.commits.author(at).to_string(),
            date: past.commits.date(at),
        })
    }

    /// `Enter` on a commit: the list of its changes, the commit log's.
    fn open_changes(&mut self, cx: &mut commands::Context) {
        let Some(info) = self.info(cx.editor) else {
            return;
        };
        let (root, requests) = (self.root().to_path_buf(), self.requests.clone());
        cx.callback.push(Box::new(move |_, cx| {
            let range = git_log::CommitRange::single(&info);
            git_log::open_commit_files(cx, root, range, &requests);
        }));
    }

    /// `Enter` on the map: into a folder, or a file as it was at the commit.
    fn enter(&mut self, cx: &mut commands::Context) {
        let Some(file) = self.map.enter() else {
            return;
        };
        let (Some(newest), Some(at)) = (self.info(cx.editor), self.map.at()) else {
            return;
        };
        let found = self.past(cx.editor, |past, _| {
            let node = &past.history.nodes[file.index() - 1];
            (past.history.path(file), node.kind, self.map.has(file))
        });
        let Some((path, kind, true)) = found.filter(|_| self.at == Some(at)) else {
            return;
        };
        if kind == PathKind::Submodule {
            let message = format!("{path} is a submodule: its files are another repository's");
            return cx.editor.set_error(message);
        }
        let (root, view) = (self.root().to_path_buf(), cx.editor.tree.focus);
        cx.callback.push(Box::new(move |compositor, cx| {
            let request = past::Request {
                source: past::Source::Commits {
                    oldest: newest.clone(),
                    newest,
                    path: root.join(&path),
                    old_path: root.join(&path),
                },
                cwd: root,
                side: past::Side::After,
                place: past::Place::FirstHunk,
            };
            past::open(cx.editor, compositor, request, past::From::Diff(view));
        }));
    }
}

/// The keys of the Archive, for `?`.
fn help() -> KeyHelp {
    KeyHelp::new(
        "Archive",
        &[
            (
                "while it plays",
                vec![("Enter", "skip to the end"), ("Esc", "leave")],
            ),
            (
                "graph",
                vec![
                    ("j k", "an older / a newer commit"),
                    ("gg ge", "the newest / the oldest commit"),
                    (
                        "h l",
                        "the branch on the left / right, at a fork or a merge",
                    ),
                    ("/ n N", "search subjects, authors and hashes; the next one"),
                    ("Enter", "what the commit changed"),
                    ("y", "yank the hash"),
                    ("Esc", "leave"),
                ],
            ),
            (
                "map",
                vec![
                    ("h j k l", "the cursor to the nearest card"),
                    ("H J K L", "the cursor to the next group"),
                    ("Enter", "into a folder; a file as it was at the commit"),
                    ("+ / -", "closer / farther"),
                    ("t c", "tree lines, tints on / off"),
                    ("Esc", "out one folder; back to the graph"),
                ],
            ),
            (
                "both",
                vec![
                    ("Tab", "the graph / the map"),
                    ("V", "leave, and Codex too"),
                    ("ga", "afterwards: back to the commit you were on"),
                ],
            ),
        ],
    )
}
