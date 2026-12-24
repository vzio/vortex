//! A commit's whole message, in a box over the commit log, the list of a commit's changes or its
//! diff (`m`), see docs/guide/git/commit-log.md.
//!
//! It is a layer of its own: the view under it keeps its keys for moving, and in the log the box
//! follows the cursor. The commit is read in the background, one at a time.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use tui::buffer::Buffer as Surface;
use tui::widgets::{Block, Widget};
use vortex_core::unicode::width::UnicodeWidthStr;
use vortex_core::Position;
use vortex_vcs::{CommitDetails, CommitInfo, Person};
use vortex_view::graphics::{Color, CursorKind, Margin, Rect, Style};
use vortex_view::input::{KeyEvent, MouseEvent, MouseEventKind};
use vortex_view::keyboard::{KeyCode, KeyModifiers};
use vortex_view::Editor;

use crate::compositor::{Callback, Component, Compositor, Context, Event, EventResult};
use crate::dashboard::wrap::{wrap, Breaks};
use crate::live::Pending;
use crate::ui::keyhelp::KeyHelp;

/// The id of the popup in the compositor.
pub const ID: &str = "commit-message";

/// The widest the box is.
const MAX_WIDTH: u16 = 84;

/// The narrowest it is made for a narrow screen.
const MIN_WIDTH: u16 = 30;

/// What the popup is about.
#[derive(Clone, PartialEq, Eq)]
pub enum Subject {
    /// A commit, by its full id.
    Commit(String),
    /// The uncommitted changes.
    Uncommitted,
}

/// The subject, shared with the view under the popup, which may change it (the commit log, as its
/// cursor moves).
pub type Shown = Rc<RefCell<Subject>>;

/// A piece of a line of the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Text,
    Label,
    /// Something `y` yanks: its index among [`Contents::targets`].
    Target(usize),
}

/// A commit as the box writes it.
#[derive(Default)]
struct Contents {
    /// The lines before they are wrapped.
    lines: Vec<Vec<(String, Part)>>,
    /// What can be yanked, in the order shown: the commit's hash comes first.
    targets: Vec<String>,
}

impl Contents {
    fn new(commit: &CommitDetails) -> Self {
        let mut contents = Self::default();
        contents.line("commit ", &commit.short_id);
        let id = contents.target(commit.id.clone());
        contents.lines.push(vec![(commit.id.clone(), id)]);
        contents.line("Author     ", &person(&commit.author));
        contents.line("Date       ", &commit.author_date);
        if commit.committer != commit.author {
            contents.line("Committer  ", &person(&commit.committer));
            contents.line("Committed  ", &commit.commit_date);
        }
        if !commit.parents.is_empty() {
            let mut line = vec![("Parents    ".to_string(), Part::Label)];
            for (i, (id, short)) in commit.parents.iter().enumerate() {
                if i > 0 {
                    line.push((" ".to_string(), Part::Text));
                }
                let target = contents.target(id.clone());
                line.push((short.clone(), target));
            }
            contents.lines.push(line);
        }
        contents.lines.push(Vec::new());
        for line in commit.message.lines() {
            let line = line.replace('\t', "        ");
            let pieces = contents.message_line(&line, commit);
            contents.lines.push(pieces);
        }
        contents
    }

    fn line(&mut self, label: &str, value: &str) {
        self.lines.push(vec![
            (label.to_string(), Part::Label),
            (value.to_string(), Part::Text),
        ]);
    }

    fn target(&mut self, yanked: String) -> Part {
        self.targets.push(yanked);
        Part::Target(self.targets.len() - 1)
    }

    /// A line of the message, its links and the hashes of commits apart.
    fn message_line(&mut self, line: &str, commit: &CommitDetails) -> Vec<(String, Part)> {
        let mut found: Vec<(usize, usize, String)> = links(line)
            .into_iter()
            .map(|(start, end)| (start, end, line[start..end].to_string()))
            .collect();
        let mut start = 0;
        for word in line.split(|c: char| !c.is_alphanumeric() && c != '_') {
            let end = start + word.len();
            if let Some(mention) = commit.mentioned.iter().find(|m| m.word == word) {
                // (a hash in a link is part of the link)
                if !found.iter().any(|&(from, to, _)| from < end && start < to) {
                    found.push((start, end, mention.id.clone()));
                }
            }
            // past the separator, which may be wider than a byte
            start = end + line[end..].chars().next().map_or(0, char::len_utf8);
        }
        found.sort_by_key(|&(start, ..)| start);

        let mut pieces = Vec::new();
        let mut done = 0;
        for (start, end, yanked) in found {
            pieces.push((line[done..start].to_string(), Part::Text));
            let target = self.target(yanked);
            pieces.push((line[start..end].to_string(), target));
            done = end;
        }
        pieces.push((line[done..].to_string(), Part::Text));
        pieces
    }

    /// The rows of the box in `width` columns, and the row the `selected` target starts on. Each
    /// piece's style only says what it is, see [`marker`].
    fn rows(&self, width: usize, selected: Option<usize>) -> (Rows, Option<usize>) {
        let mut rows = Vec::new();
        let mut reveal = None;
        for line in &self.lines {
            let spans: Vec<_> = line
                .iter()
                .map(|(text, part)| {
                    let kind = match part {
                        Part::Target(i) if Some(*i) == selected => SELECTED,
                        Part::Label => LABEL,
                        Part::Text | Part::Target(_) => TEXT,
                    };
                    (text.clone(), marker(kind))
                })
                .collect();
            for row in wrap(&spans, width, usize::MAX, Breaks::Url) {
                if reveal.is_none() && row.iter().any(|(_, style)| *style == marker(SELECTED)) {
                    reveal = Some(rows.len());
                }
                rows.push(row);
            }
        }
        (rows, reveal)
    }
}

type Rows = Vec<Vec<crate::dashboard::wrap::Span>>;

const TEXT: u8 = 0;
const LABEL: u8 = 1;
const SELECTED: u8 = 2;

/// Stands for a kind of text while it is wrapped; the theme's style is put in when drawn.
fn marker(kind: u8) -> Style {
    Style::default().fg(Color::Indexed(kind))
}

fn person(person: &Person) -> String {
    format!("{} <{}>", person.name, person.email)
}

/// Where the web links of `line` are: without the punctuation after them, and without a closing
/// bracket that nothing in them opens.
fn links(line: &str) -> Vec<(usize, usize)> {
    let mut links = Vec::new();
    let mut from = 0;
    while let Some(at) = line[from..].find("://") {
        let at = from + at;
        from = at + 3;
        let Some(start) = ["https", "http"]
            .iter()
            .find(|scheme| line[..at].ends_with(*scheme))
            .map(|scheme| at - scheme.len())
        else {
            continue;
        };
        let end = line[from..]
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`'))
            .map_or(line.len(), |end| from + end);
        let mut link = &line[start..end];
        loop {
            let unopened = |open: char, close: char| {
                link.ends_with(close) && link.matches(close).count() > link.matches(open).count()
            };
            let trailing = link.ends_with(['.', ',', ';', ':', '!', '?', '\'', '*'])
                || unopened('(', ')')
                || unopened('[', ']')
                || unopened('{', '}');
            if !trailing {
                break;
            }
            link = &link[..link.len() - 1];
        }
        if start + link.len() > from {
            links.push((start, start + link.len()));
            from = start + link.len();
        }
    }
    links
}

/// What was read of the last commit asked for.
struct Read {
    id: String,
    contents: Result<Contents, String>,
}

pub struct CommitMessage {
    cwd: PathBuf,
    trust_full: bool,
    shown: Shown,
    pending: Pending<(String, Result<CommitDetails, String>)>,
    /// Whether a commit is being read: the next one waits for it.
    reading: bool,
    /// The last commit read, shown until the next one is.
    read: Option<Read>,
    /// The target `Tab` is on.
    selected: Option<usize>,
    /// Whether the box must scroll to it.
    reveal: bool,
    scroll: usize,
    /// The rows and the body's height, as last drawn.
    rows: usize,
    body: usize,
    /// Where the box was drawn.
    area: Rect,
}

impl CommitMessage {
    pub(crate) fn new(editor: &Editor, cwd: PathBuf, shown: Shown) -> Self {
        let trust_full = crate::commands::git_log::trust_full(editor, &cwd);
        Self {
            cwd,
            trust_full,
            shown,
            pending: Pending::default(),
            reading: false,
            read: None,
            selected: None,
            reveal: false,
            scroll: 0,
            rows: 0,
            body: 0,
            area: Rect::default(),
        }
    }

    /// The popup about the commits from `oldest` to `newest` of a list or a diff: of one commit,
    /// or an error, as a range has no message.
    pub(crate) fn of_range(
        editor: &mut Editor,
        cwd: PathBuf,
        oldest: &CommitInfo,
        newest: &CommitInfo,
    ) -> Option<Self> {
        // (whichever parent a merge is compared with)
        if oldest.against_parent(1).id != newest.id {
            editor.set_error("A range of commits has no one message");
            return None;
        }
        let shown = Rc::new(RefCell::new(Subject::Commit(newest.id.clone())));
        Some(Self::new(editor, cwd, shown))
    }

    /// A callback that shows the popup.
    pub(crate) fn push(self) -> Callback {
        Box::new(move |compositor, _| compositor.replace_or_push(ID, self))
    }

    /// Takes what was read, and asks for the commit wanted when it isn't the one read.
    fn refresh(&mut self, editor: &Editor) {
        if let Some((id, commit)) = self.pending.take() {
            self.reading = false;
            self.read = Some(Read {
                id,
                contents: commit.map(|commit| Contents::new(&commit)),
            });
            (self.selected, self.scroll) = (None, 0);
        }
        let Subject::Commit(id) = &*self.shown.borrow() else {
            return;
        };
        if self.reading || self.read.as_ref().is_some_and(|read| read.id == *id) {
            return;
        }
        self.reading = true;
        let providers = editor.diff_providers.clone();
        let (cwd, trust_full, id) = (self.cwd.clone(), self.trust_full, id.clone());
        self.pending.run(move || {
            let commit = providers
                .commit_details(&cwd, trust_full, &id)
                .map_err(|err| format!("{err:#}"));
            (id, commit)
        });
    }

    fn contents(&self) -> Option<&Contents> {
        match *self.shown.borrow() {
            Subject::Commit(_) => self.read.as_ref()?.contents.as_ref().ok(),
            Subject::Uncommitted => None,
        }
    }

    /// `Tab` and `S-Tab`.
    fn select(&mut self, forward: bool) {
        let Some(len) = self.contents().map(|contents| contents.targets.len()) else {
            return;
        };
        self.selected = Some(match (self.selected, forward) {
            (None, true) => 0,
            (None, false) => len - 1,
            (Some(at), true) => (at + 1) % len,
            (Some(at), false) => (at + len - 1) % len,
        });
        self.reveal = true;
    }

    /// `y`: the selected target, else the commit's hash.
    fn yank(&self, editor: &mut Editor) {
        if matches!(*self.shown.borrow(), Subject::Uncommitted) {
            editor.set_error("These changes aren't committed yet");
            return;
        }
        let Some(contents) = self.contents() else {
            return;
        };
        let target = contents.targets[self.selected.unwrap_or(0)].clone();
        crate::yank_place::yank(editor, vec![target]);
    }

    fn scroll_by(&mut self, rows: isize) {
        let last = self.rows.saturating_sub(self.body);
        self.scroll = self.scroll.saturating_add_signed(rows).min(last);
    }

    fn handle_key(&mut self, key: KeyEvent, cx: &mut Context) -> EventResult {
        let close = || -> Callback {
            Box::new(|compositor: &mut Compositor, _| {
                compositor.remove(ID);
            })
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let half = (self.body / 2).max(1) as isize;
        match key.code {
            KeyCode::Char('d') if ctrl => self.scroll_by(half),
            KeyCode::Char('u') if ctrl => self.scroll_by(-half),
            KeyCode::PageDown => self.scroll_by(half),
            KeyCode::PageUp => self.scroll_by(-half),
            KeyCode::Tab => self.select(!key.modifiers.contains(KeyModifiers::SHIFT)),
            KeyCode::Char('y') if !ctrl && !alt => self.yank(cx.editor),
            KeyCode::Char('m' | 'q') if !ctrl && !alt => {
                return EventResult::Consumed(Some(close()))
            }
            KeyCode::Esc => return EventResult::Consumed(Some(close())),
            KeyCode::Char('?') if !ctrl && !alt => {
                return EventResult::Consumed(Some(key_help().push()))
            }
            // the view's under it: moving there keeps the box
            KeyCode::Up | KeyCode::Down => return EventResult::Ignored(None),
            KeyCode::Char('n' | 'p') if ctrl => return EventResult::Ignored(None),
            KeyCode::Char(c)
                if !ctrl && !alt && (c.is_ascii_digit() || "jkgGenNvhl][cwb".contains(c)) =>
            {
                return EventResult::Ignored(None)
            }
            _ => return EventResult::Ignored(Some(close())),
        }
        EventResult::Consumed(None)
    }

    fn handle_mouse(&mut self, mouse: &MouseEvent) -> EventResult {
        let area = self.area;
        let inside = (area.left()..area.right()).contains(&mouse.column)
            && (area.top()..area.bottom()).contains(&mouse.row);
        if !inside {
            return EventResult::Ignored(None);
        }
        match mouse.kind {
            MouseEventKind::ScrollDown => self.scroll_by(3),
            MouseEventKind::ScrollUp => self.scroll_by(-3),
            _ => {}
        }
        EventResult::Consumed(None)
    }
}

fn key_help() -> KeyHelp {
    KeyHelp::new(
        "Commit message",
        &[(
            "message",
            vec![
                ("C-d C-u", "scroll half a page down, up"),
                ("Tab S-Tab", "the next, previous link or hash"),
                ("y", "yank it, else the commit's hash"),
                ("m q Esc", "close"),
            ],
        )],
    )
}

impl Component for CommitMessage {
    fn handle_event(&mut self, event: &Event, cx: &mut Context) -> EventResult {
        match event {
            Event::Key(key) => self.handle_key(*key, cx),
            Event::Mouse(mouse) => self.handle_mouse(mouse),
            _ => EventResult::Ignored(None),
        }
    }

    /// On the right of the screen, so that what it is about stays visible on the left.
    fn render(&mut self, area: Rect, surface: &mut Surface, cx: &mut Context) {
        self.refresh(cx.editor);
        self.area = Rect::default();
        let width = (u32::from(area.width) * 3 / 5) as u16;
        let width = width.clamp(MIN_WIDTH.min(area.width), MAX_WIDTH);
        let max_height = area.height.saturating_sub(2);
        if width < 5 || max_height < 3 {
            return;
        }
        let inner_width = usize::from(width - 4);

        let subject = self.shown.borrow().clone();
        let note = |text: &str| {
            let spans = [(text.to_string(), marker(TEXT))];
            (
                wrap(&spans, inner_width, usize::MAX, Breaks::Words),
                None,
                None,
            )
        };
        let (rows, reveal, title) = match (&subject, &self.read) {
            (Subject::Uncommitted, _) => note("Not committed yet"),
            // nothing until the first one is read
            (Subject::Commit(_), None) => return,
            (Subject::Commit(_), Some(read)) => match &read.contents {
                Ok(contents) => {
                    let (rows, reveal) = contents.rows(inner_width, self.selected);
                    let title = contents.lines[0].get(1).map(|(id, _)| format!(" {id} "));
                    (rows, reveal, title)
                }
                Err(err) => note(err),
            },
        };

        self.rows = rows.len();
        let height = (rows.len() + 2).min(usize::from(max_height)) as u16;
        self.body = usize::from(height - 2);
        if std::mem::take(&mut self.reveal) {
            if let Some(row) = reveal {
                if row < self.scroll {
                    self.scroll = row;
                } else if row >= self.scroll + self.body {
                    self.scroll = row + 1 - self.body;
                }
            }
        }
        self.scroll_by(0);
        self.area = Rect::new(area.right() - width, area.y + 1, width, height);

        let theme = &cx.editor.theme;
        let popup_style = theme.get("ui.popup.info");
        let text_style = theme.get("ui.text.info");
        let label_style = theme
            .try_get("ui.text.inactive")
            .map_or(text_style, |dim| popup_style.patch(dim));
        let selected_style =
            text_style.patch(theme.get_or("ui.markdown.link.selected", "ui.selection.primary"));

        surface.clear_with(self.area, popup_style);
        let mut block = Block::bordered().border_style(popup_style);
        if let Some(title) = &title {
            block = block.title(title.as_str());
        }
        let inner = block.inner(self.area).inner(Margin::horizontal(1));
        block.render(self.area, surface);
        for (row, y) in rows
            .iter()
            .skip(self.scroll)
            .zip(inner.top()..inner.bottom())
        {
            let mut x = inner.x;
            for (text, kind) in row {
                let style = if *kind == marker(SELECTED) {
                    selected_style
                } else if *kind == marker(LABEL) {
                    label_style
                } else {
                    text_style
                };
                let left = usize::from(inner.right().saturating_sub(x));
                (x, _) = surface.set_stringn(x, y, text, left, style);
            }
        }
        if self.rows > self.body {
            let shown = format!(
                " {}-{}/{} ",
                self.scroll + 1,
                self.scroll + self.body,
                self.rows
            );
            let x = self.area.right().saturating_sub(shown.width() as u16 + 1);
            surface.set_string(x, self.area.bottom() - 1, &shown, popup_style);
        }
    }

    fn cursor(&self, _area: Rect, _editor: &Editor) -> (Option<Position>, CursorKind) {
        // no cursor of the view under it shows through the box
        let at = (self.area.width > 0).then(|| Position {
            row: self.area.y.into(),
            col: self.area.x.into(),
        });
        (at, CursorKind::Hidden)
    }

    fn id(&self) -> Option<&'static str> {
        Some(ID)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(line: &str) -> Vec<&str> {
        links(line)
            .into_iter()
            .map(|(start, end)| &line[start..end])
            .collect()
    }

    #[test]
    fn links_end_before_punctuation_and_unopened_brackets() {
        assert_eq!(
            found("see https://a.example/x, (http://b.example/y)."),
            ["https://a.example/x", "http://b.example/y"]
        );
        assert_eq!(
            found("<https://a.example> https://en.example/A_(b) [https://c.example/]"),
            [
                "https://a.example",
                "https://en.example/A_(b)",
                "https://c.example/"
            ]
        );
        assert!(found("ftp://a.example https:// and ://x").is_empty());
    }
}
