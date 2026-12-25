//! The Markdown render mode (see docs/guide/markdown/render-mode.md): a Markdown buffer shown as a
//! rendered, read-only page, one key away from its source.
//!
//! It isn't a buffer: it is a screen ([`KIND`], see docs/guide/windows-and-screens.md) that covers
//! the text window of its source, and [`crate::screens`] draws it in that window and routes its
//! keys. `V`, `Esc` or `ga` close it and the window shows the source again; a key that edits (`i`,
//! `o`, `c`, `d`...) puts the source's cursor at the reading line, closes the page and runs there.
//!
//! Keys: watch and debug mode's first (`screens::modes_first`), then its own
//! ([`MarkdownView::handle_key`]: `]`, `[`, `t`, `Tab`, `Enter`, `?`, `Esc`); then the keymap,
//! whose commands it takes over where it has its own version ([`MarkdownView::command`]: moving,
//! scrolling, searching, the toggle). Every other command runs on the source, at the line under
//! the reading line ([`MarkdownView::sync_source`]), so that `i` inserts there and `:`, `space` and
//! the rest work as usual.
//!
//! - [`parse`]: Markdown to styled blocks.
//! - [`page`]: the blocks laid out at a width, the headings and links.
//! - [`wrap`]: wrapping styled text.
//! - [`table`]: tables whose cells wrap in their columns.

mod keys;
mod links;
pub mod page;
pub mod parse;
mod render;
pub mod screen;
mod search;
pub mod table;
pub mod wrap;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use vortex_core::regex::Regex;
use vortex_core::Selection;
use vortex_view::document::Mode;
use vortex_view::editor::MarkdownViewStartup;
use vortex_view::graphics::Rect;
use vortex_view::screen::{Placement, Screen};
use vortex_view::view::ViewPosition;
use vortex_view::{Document, DocumentId, Editor, ViewId};

use crate::diagram::Drawings;
use crate::events::{FocusMoved, Started};
use crate::ui::glide::Glide;
use crate::ui::keyhelp::KeyHelp;

pub(crate) use links::{fragment_line, is_web, open_link};
use page::Page;
use parse::Target;
pub use screen::KIND;

/// Whether `doc` is Markdown, by its language configuration.
pub fn is_markdown(doc: &Document) -> bool {
    doc.language_name() == Some("markdown")
}

/// Whether a Markdown buffer opened this way opens rendered: `browsing` for the file tree, the
/// command line and links in the render mode.
pub fn opens_rendered(editor: &Editor, doc: &Document, browsing: bool) -> bool {
    is_markdown(doc)
        && match editor.config().markdown_view {
            MarkdownViewStartup::Always => true,
            MarkdownViewStartup::Browse => browsing,
            MarkdownViewStartup::Never => false,
        }
}

/// A Markdown file named on the command line opens rendered.
pub(crate) fn started(event: &mut Started) {
    let editor = &mut *event.editor;
    if event.files_named && !event.over_files && opens_rendered(editor, doc!(editor), true) {
        open(editor, Start::Source);
    }
}

/// `markdown-view = "always"`: a Markdown buffer the focus comes to is rendered.
pub(crate) fn follows_focus(editor: &Editor) -> bool {
    editor.config().markdown_view == MarkdownViewStartup::Always
}

/// The focus came to another text window or buffer: a Markdown one shows its page from the next
/// frame.
pub(crate) fn focus_moved(event: &mut FocusMoved) {
    let editor = &mut *event.editor;
    if is_markdown(doc!(editor)) && editor.mode() == Mode::Normal {
        open(editor, Start::Source);
    }
}

/// Where the render mode starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// At the source's cursor, the top of the view at the source's top.
    Source,
    /// At these lines of the page (shown again from history).
    Page { top: usize, reading: usize },
    /// At this heading (a link to `file.md#heading`); at the top if there is none.
    Anchor(String),
}

/// What a key did in the render mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyResult {
    /// Not one of its keys: the keymap takes it.
    Ignored,
    Consumed,
    /// Back to the source.
    Close,
}

/// What the render mode does with a command of the keymap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandResult {
    /// Its own version ran.
    Taken,
    /// Back to the source (the toggle).
    Close,
    /// Runs on the source, at the reading line (now synced).
    Run,
}

/// The search typed in the prompt, shared with it.
#[derive(Debug, Default)]
struct Search {
    query: String,
    /// The query before this search, back on `Esc`.
    previous: String,
    /// The reading line when the search started.
    from: usize,
    changed: bool,
    aborted: bool,
}

/// The page laid out, and what it was laid out for.
struct Laid {
    page: Page,
    version: i32,
    widths: page::Widths,
    theme: String,
    /// The drawings of diagram commands that had arrived (see
    /// [`crate::diagram::Drawings::generation`]).
    diagrams: usize,
    /// A Folio document's: Codex's facts and the Folio window it was drawn with, and the
    /// snippets shown as they are today (see [`crate::folios::show`]).
    folio: Option<(u64, std::collections::BTreeSet<usize>)>,
}

/// Where the page goes in the area drawn.
#[derive(Debug, Clone, Copy)]
struct Columns {
    widths: page::Widths,
    /// The prose's left edge.
    left: u16,
    /// The window's columns, its margins left out: what tables and code blocks may take.
    inner_left: u16,
    inner_right: u16,
}

impl Columns {
    /// Where the line `line` starts on the screen.
    fn line_left(&self, line: &page::Line) -> u16 {
        self.left
            .saturating_sub(line.shift as u16)
            .max(self.inner_left)
    }
}

pub struct MarkdownView {
    pub view: ViewId,
    pub doc: DocumentId,
    version: i32,
    laid: Option<Laid>,
    start: Option<Start>,
    /// The first line of the page on the screen.
    top: usize,
    /// How the drawing catches up with a page scroll, from another `top`.
    glide: Glide<usize>,
    /// The reading line: what `i` edits, where `Enter` looks for a link.
    reading: usize,
    /// The link selected with `Tab`: its line and its place among the line's links.
    selected: Option<(usize, usize)>,
    search: Rc<RefCell<Search>>,
    regex: Option<Regex>,
    matches: Vec<(usize, usize, usize)>,
    /// The reading line the source was last synced to.
    synced: Option<usize>,
    /// How far each code block is scrolled sideways, by its index; 0 when not here. Kept while
    /// the render mode is up, for the page's version.
    offsets: HashMap<usize, usize>,
    /// The area of the last drawing (the page and its status row).
    area: Rect,
    /// A Folio document's snippets shown as they are today (`T`), by their lines in the source.
    today: std::collections::BTreeSet<usize>,
}

impl MarkdownView {
    /// The render mode of the focused view's buffer, or why not.
    pub fn open(editor: &mut Editor, start: Start) -> Result<Self, &'static str> {
        let view = editor.tree.focus;
        let Some(doc_id) = editor.tree.try_get(view).map(|view| view.doc) else {
            return Err("Not a Markdown buffer");
        };
        let doc = &editor.documents[&doc_id];
        if !is_markdown(doc) {
            return Err("Not a Markdown buffer");
        }
        if editor.mode() != Mode::Normal {
            return Err("Only in normal mode");
        }
        Ok(Self {
            view,
            doc: doc_id,
            version: doc.version(),
            laid: None,
            start: Some(start),
            top: 0,
            glide: Glide::default(),
            reading: 0,
            selected: None,
            search: Default::default(),
            regex: None,
            matches: Vec::new(),
            synced: None,
            offsets: HashMap::new(),
            area: editor.tree.area(),
            today: Default::default(),
        })
    }

    /// Whether the text window it covers still shows its buffer (the page syncs that window's
    /// cursor to the reading line).
    pub fn covers(&self, editor: &Editor) -> bool {
        editor
            .tree
            .try_get(self.view)
            .is_some_and(|view| view.doc == self.doc)
    }

    /// Whether it stays after a text command ran on its source: still covering it, in normal
    /// mode, the text unedited (a reload from disk keeps it, and the page follows).
    fn stays(&self, editor: &Editor) -> bool {
        editor.mode() == Mode::Normal
            && self.covers(editor)
            && editor
                .document(self.doc)
                .is_some_and(|doc| doc.version() == self.version || !doc.is_modified())
    }

    /// Shown again over the text window `view` (history).
    pub fn reopened(&mut self, view: ViewId) {
        self.view = view;
    }

    /// The top and reading lines, for showing it again later.
    pub fn position(&self) -> (usize, usize) {
        (self.top, self.reading)
    }

    /// The page as it is now, laid out for the last area drawn.
    pub fn page(&mut self, editor: &mut Editor) -> &Page {
        self.lay_out(editor);
        &self.laid.as_ref().unwrap().page
    }

    /// The lines of the page as text (for tests).
    pub fn text(&mut self, editor: &mut Editor) -> Vec<String> {
        self.page(editor)
            .lines
            .iter()
            .map(|line| line.text())
            .collect()
    }

    pub fn reading(&self) -> usize {
        self.reading
    }

    pub fn top(&self) -> usize {
        self.top
    }

    /// The page's widths in `area` (the prose's, capped by `markdown-width`, and the window's
    /// less a cell each side), the prose's left edge (centered), and the window's columns that
    /// tables and code blocks may take.
    fn page_columns(&self, editor: &Editor) -> Columns {
        let area = self.area;
        let margin = u16::from(area.width > 20);
        let wide = (area.width - 2 * margin).max(1) as usize;
        let cap = editor.config().markdown_width as usize;
        let prose = if cap == 0 { wide } else { wide.min(cap) };
        let widths = page::Widths { prose, wide };
        let inner_left = area.x + margin;
        Columns {
            widths,
            left: inner_left + widths.left_room() as u16,
            inner_left,
            inner_right: inner_left + wide as u16,
        }
    }

    /// The rows of the page on the screen (the last row is the status row).
    fn height(&self) -> usize {
        (self.area.height as usize).saturating_sub(1).max(1)
    }

    /// Lays the page out again if the buffer, the width or the theme changed, keeping the place.
    fn lay_out(&mut self, editor: &mut Editor) {
        let widths = self.page_columns(editor).widths;
        let Some(doc) = editor.document(self.doc) else {
            return;
        };
        let version = doc.version();
        let theme = editor.theme.name().to_string();
        let drawings = Drawings::of(editor);
        let diagrams = drawings.generation();
        let folio = crate::folios::is_folio_doc(doc)
            .then(|| (crate::folios::show::generation(editor), self.today.clone()));
        if self.laid.as_ref().is_some_and(|laid| {
            laid.version == version
                && laid.widths == widths
                && laid.theme == theme
                && laid.diagrams == diagrams
                && laid.folio == folio
        }) {
            return;
        }
        // keep the place by the lines of the source
        let kept = self.laid.as_ref().map(|laid| {
            let line = |i: usize| laid.page.lines.get(i).map_or(0, |line| line.source);
            (line(self.top), line(self.reading))
        });
        let text = doc.text().to_string();
        let loader = editor.syn_loader.load();
        let commands = editor.config().markdown_diagrams.clone();
        let additions = match (&folio, doc.path()) {
            (Some((_, today)), Some(path)) => {
                let today = today.iter().copied().collect();
                crate::folios::show::Page::new(editor, path, &text, &today)
            }
            _ => None,
        };
        let page = Page::new(
            &text,
            widths,
            &editor.theme,
            &loader,
            &commands,
            &drawings,
            additions
                .as_ref()
                .map(|page| page as &dyn crate::markdown_view::parse::Additions),
        );
        if self
            .laid
            .as_ref()
            .is_some_and(|laid| laid.version != version)
        {
            // other code blocks, maybe
            self.offsets.clear();
        }
        if version != self.version {
            self.version = version;
        }
        self.laid = Some(Laid {
            page,
            version,
            widths,
            theme,
            diagrams,
            folio,
        });
        if let Some((top, reading)) = kept {
            let page = &self.laid.as_ref().unwrap().page;
            self.top = page.line_of_source(top);
            self.reading = page.line_of_source(reading);
            self.synced = None;
        }
        let blocks = &self.laid.as_ref().unwrap().page.code_blocks;
        self.offsets.retain(|block, offset| {
            blocks.get(*block).is_some_and(|block| {
                *offset = (*offset).min(block.max_offset());
                *offset > 0
            })
        });
        self.find_matches();
        if let Some(start) = self.start.take() {
            self.start_at(editor, start);
        }
        self.clamp();
    }

    fn start_at(&mut self, editor: &Editor, start: Start) {
        let page = &self.laid.as_ref().unwrap().page;
        match start {
            Start::Source => {
                let Some(view) = editor.tree.try_get(self.view) else {
                    return;
                };
                let doc = &editor.documents[&self.doc];
                let text = doc.text().slice(..);
                let cursor = doc.selection(view.id).primary().cursor(text);
                let anchor = doc.view_offset(view.id).anchor.min(text.len_chars());
                self.reading = page.line_of_source(text.char_to_line(cursor));
                self.top = page.line_of_source(text.char_to_line(anchor));
                // the source was where the page starts: going back without moving keeps it
                self.synced = Some(self.reading);
            }
            Start::Page { top, reading } => {
                self.top = top;
                self.reading = reading;
            }
            Start::Anchor(anchor) => {
                let line = page.anchor(&anchor).unwrap_or(0);
                self.reading = line;
                self.top = line;
            }
        }
        self.keep_visible();
    }

    fn len(&self) -> usize {
        self.laid
            .as_ref()
            .map_or(0, |laid| laid.page.lines.len())
            .max(1)
    }

    fn max_top(&self) -> usize {
        self.len().saturating_sub(self.height())
    }

    fn clamp(&mut self) {
        self.reading = self.reading.min(self.len() - 1);
        self.top = self.top.min(self.max_top());
    }

    fn scrolloff(&self, editor: &Editor) -> usize {
        editor
            .config()
            .scrolloff
            .min(self.height().saturating_sub(1) / 2)
    }

    /// Scrolls so that the reading line is on the screen.
    fn keep_visible(&mut self) {
        self.clamp();
        let height = self.height();
        if self.reading < self.top {
            self.top = self.reading;
        } else if self.reading >= self.top + height {
            self.top = self.reading + 1 - height;
        }
        self.clamp();
    }

    /// Moves the reading line by `delta` lines, the page following with a margin.
    fn move_reading(&mut self, editor: &Editor, delta: isize) {
        self.reading = self
            .reading
            .saturating_add_signed(delta)
            .min(self.len() - 1);
        let margin = self.scrolloff(editor);
        let height = self.height();
        if self.reading < self.top + margin {
            self.top = self.reading.saturating_sub(margin);
        } else if self.reading + margin >= self.top + height {
            self.top = (self.reading + margin + 1).saturating_sub(height);
        }
        self.clamp();
    }

    /// Scrolls the page by `delta` lines, the reading line staying on the screen.
    fn scroll(&mut self, editor: &Editor, delta: isize) {
        self.top = self.top.saturating_add_signed(delta).min(self.max_top());
        let margin = self.scrolloff(editor);
        let height = self.height();
        let lowest = self.top + margin.min(self.top);
        let highest = (self.top + height).saturating_sub(1 + margin).max(lowest);
        let at_end = self.top == self.max_top();
        if self.reading < lowest {
            self.reading = lowest;
        } else if self.reading > highest && !at_end {
            self.reading = highest;
        }
        self.clamp();
    }

    /// Puts the reading line on `line`, at the top of the screen.
    pub fn go_to_line(&mut self, line: usize) {
        self.reading = line.min(self.len() - 1);
        self.top = self.reading;
        self.selected = None;
        self.clamp();
    }

    /// Scrolls the code block of `line` so that the columns `start..end` of the page show.
    fn reveal(&mut self, line: usize, start: usize, end: usize) {
        let Some(block) = self.code_block_of(line) else {
            return;
        };
        let code = &self.laid.as_ref().unwrap().page.code_blocks[block];
        let (column, visible) = (code.column, code.visible);
        let offset = self.offset(block);
        let (start, end) = (start.saturating_sub(column), end.saturating_sub(column));
        if start < offset {
            self.shift_block(block, start as isize - offset as isize);
        } else if end > offset + visible {
            self.shift_block(block, (end - visible) as isize - offset as isize);
        }
    }

    /// Whether the page is a Folio document's.
    fn is_folio(&self, editor: &Editor) -> bool {
        editor
            .document(self.doc)
            .is_some_and(crate::folios::is_folio_doc)
    }

    /// `T` on a Folio document's snippet: its lines as they are today, or back as they were at
    /// the pin.
    fn toggle_today(&mut self, editor: &mut Editor) {
        let page = &self.laid.as_ref().unwrap().page;
        let line = &page.lines[self.reading];
        let snippet = line
            .code
            .and_then(|block| page.code_blocks[block].link)
            .or_else(|| line.links().first().map(|link| link.2))
            .filter(|&link| matches!(page.links[link], Target::Place(_)))
            .map(|_| line.source);
        let Some(source) = snippet else {
            editor.set_error("Not on a snippet");
            return;
        };
        if !self.today.remove(&source) {
            self.today.insert(source);
        }
        self.lay_out(editor);
    }

    /// Puts the source's cursor on the line under the reading line (on its first character that
    /// isn't a space) and its view's top at the line under the page's top, unless that was
    /// already done for this reading line (so that `x` then `d` delete the line).
    pub fn sync_source(&mut self, editor: &mut Editor, force: bool) {
        self.lay_out(editor);
        if !force && self.synced == Some(self.reading) {
            return;
        }
        let Some(laid) = &self.laid else {
            return;
        };
        let line_of = |i: usize| laid.page.lines.get(i).map_or(0, |line| line.source);
        let (reading, top) = (line_of(self.reading), line_of(self.top));
        let Some(doc) = editor.documents.get_mut(&self.doc) else {
            return;
        };
        let (cursor, anchor) = {
            let text = doc.text().slice(..);
            let last = text.len_lines().saturating_sub(1);
            let (reading, top) = (reading.min(last), top.min(last).min(reading.min(last)));
            let start = text.line_to_char(reading);
            let first = text
                .line(reading)
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .count();
            let line_end = start + text.line(reading).len_chars();
            let cursor = (start + first).min(line_end.saturating_sub(1).max(start));
            (cursor, text.line_to_char(top))
        };
        doc.set_selection(self.view, Selection::point(cursor));
        doc.set_view_offset(
            self.view,
            ViewPosition {
                anchor,
                horizontal_offset: 0,
                vertical_offset: 0,
            },
        );
        self.synced = Some(self.reading);
    }
}

/// The render mode up in the editor, if any.
pub fn markdown_of(editor: &mut Editor) -> Option<&mut MarkdownView> {
    let screen = editor.tree.focused_screen()?;
    editor.screens.state_mut::<MarkdownView>(screen)
}

/// The buffer whose page is focused.
pub fn focused_page(editor: &Editor) -> Option<DocumentId> {
    let screen = editor.tree.focused_screen()?;
    if editor.screens.kind(screen) != Some(KIND) {
        return None;
    }
    editor.screens.get(screen)?.source
}

/// The buffer whose page is focused, and the line of its source at the reading line.
pub fn reading_place(editor: &mut Editor) -> Option<(DocumentId, usize)> {
    let screen = editor.tree.focused_screen()?;
    if editor.screens.kind(screen) != Some(KIND) {
        return None;
    }
    crate::screens::with_state::<MarkdownView, _>(editor, screen, |page, editor| {
        page.lay_out(editor);
        let laid = page.laid.as_ref()?;
        let line = laid.page.lines.get(page.reading)?;
        Some((page.doc, line.source))
    })
    .flatten()
}

/// The focused page, when it is one of `doc`, reads on at the line `source` of its text.
pub fn read_from(editor: &mut Editor, doc: DocumentId, source: usize) {
    if focused_page(editor) != Some(doc) {
        return;
    }
    let Some(screen) = editor.tree.focused_screen() else {
        return;
    };
    crate::screens::with_state::<MarkdownView, _>(editor, screen, |page, editor| {
        let line = page.page(editor).line_of_source(source);
        page.go_to_line(line);
    });
}

/// The render mode of the focused text window's buffer: its page, a screen over the window (`Esc`
/// and `V` show the source again), at `start`. Says why not when it can't.
pub fn open(editor: &mut Editor, start: Start) -> bool {
    match MarkdownView::open(editor, start) {
        Ok(markdown) => {
            let name = editor
                .document(markdown.doc)
                .map(|doc| format!("{}, rendered", doc.display_name()))
                .unwrap_or_default();
            let source = markdown.doc;
            let screen = editor.add_screen(
                Screen::new(KIND, name)
                    .with_source(Some(source))
                    .with_state(markdown),
            );
            editor.open_screen(screen, Placement::Cover);
            true
        }
        Err(err) => {
            editor.set_error(err);
            false
        }
    }
}

/// Back to the source from the focused page: `sync` puts its cursor at the reading line and its
/// top at the page's top (the toggle, `Esc`), not when history shows another place. History
/// keeps the page, `ga` shows it again.
pub fn close(editor: &mut Editor, sync: bool) {
    let view = editor.tree.focus;
    let Some(screen) = editor.tree.focused_screen() else {
        return;
    };
    if editor.screens.kind(screen) != Some(KIND) {
        return;
    }
    if sync {
        if let Some(mut state) = editor.screens.take_state(screen) {
            if let Some(markdown) = state.downcast_mut::<MarkdownView>() {
                if markdown.covers(editor) {
                    markdown.sync_source(editor, true);
                }
            }
            editor.screens.put_state(screen, state);
        }
    }
    crate::screens::close(editor, view);
}

/// `V`, `:markdown-view`: the render mode of the focused Markdown buffer, or back to its source.
pub fn toggle(editor: &mut Editor) {
    if markdown_of(editor).is_some() {
        close(editor, true);
    } else {
        open(editor, Start::Source);
    }
}

/// The keys of the render mode, for `?`.
pub fn help() -> KeyHelp {
    KeyHelp::new(
        "Markdown",
        &[
            (
                "read",
                vec![
                    ("j / k", "the reading line down / up"),
                    ("C-d / C-u", "half a page down / up"),
                    ("gg / ge", "the top / the end"),
                    ("] / [", "next / previous heading"),
                    ("t", "the outline: jump to a heading"),
                    ("/  n / N", "search the page, next / previous"),
                ],
            ),
            (
                "code blocks",
                vec![
                    ("h / l", "scroll the reading line's block sideways"),
                    ("H / L", "half its width"),
                    ("gh / gl", "its start / its end"),
                ],
            ),
            (
                "links",
                vec![
                    ("Tab / S-Tab", "next / previous link"),
                    (
                        "Enter",
                        "follow: a file opens, #heading jumps, a web link is yanked",
                    ),
                ],
            ),
            (
                "a Folio document",
                vec![
                    (
                        "Enter",
                        "on a snippet or a reference: the file today, at its lines",
                    ),
                    ("T", "on a snippet: its lines today, and back to the pin's"),
                    ("r", "on a shell block: run it in a terminal"),
                    (
                        "space o",
                        "on a diagram: into the Folio window, bound to it",
                    ),
                ],
            ),
            (
                "edit",
                vec![
                    ("V / Esc", "back to the source, at the reading line"),
                    ("i a o c ...", "edit the source at the reading line"),
                    ("ga / gA", "history"),
                ],
            ),
        ],
    )
}

/// The positions the render mode had in each buffer, for history to show it there again.
pub type Positions = HashMap<DocumentId, (usize, usize)>;
