//! The keys and the mouse of the page: its own keys, the commands it takes over, headings and the outline.

use vortex_view::input::{KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use vortex_view::keyboard::{KeyCode, KeyModifiers};
use vortex_view::Editor;

use crate::commands::{self, MappableCommand};
use crate::compositor::Compositor;
use crate::ui::{glide, overlay::overlaid, Picker, PickerColumn};

use super::{
    help, markdown_of,
    page::{self},
    render::Sideways,
    CommandResult, KeyResult, MarkdownView,
};

impl MarkdownView {
    /// Handles one of its own keys: `]`/`[` (headings), `t` (the outline), `Tab`/`S-Tab` (links),
    /// `Enter` (follows a link), `?` (the keys), `Esc` (back to the source).
    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut commands::Context) -> KeyResult {
        self.lay_out(cx.editor);
        self.apply_search();
        // (the count typed before the key is the editor's: the context of a key has none yet)
        let count = cx.editor.count.map_or(cx.count(), |count| count.get());
        let shift_only = key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT;
        match key.code {
            KeyCode::Esc if key.modifiers.is_empty() => return KeyResult::Close,
            KeyCode::Char(']') if shift_only => self.heading(count, true),
            KeyCode::Char('[') if shift_only => self.heading(count, false),
            KeyCode::Char('t') if key.modifiers.is_empty() => self.outline(cx),
            KeyCode::Char('H') if shift_only => self.scroll_code(Sideways::HalfLeft, count),
            KeyCode::Char('L') if shift_only => self.scroll_code(Sideways::HalfRight, count),
            KeyCode::Char('?') if shift_only => {
                cx.callback.push(help().push());
            }
            KeyCode::Tab if key.modifiers.is_empty() => self.next_link(true),
            KeyCode::Tab if key.modifiers == KeyModifiers::SHIFT => self.next_link(false),
            KeyCode::Enter if key.modifiers.is_empty() => self.follow(cx),
            KeyCode::Char('T') if shift_only && self.is_folio(cx.editor) => {
                self.toggle_today(cx.editor)
            }
            KeyCode::Char('r') if key.modifiers.is_empty() && self.is_folio(cx.editor) => {
                self.run_block(cx)
            }
            _ => return KeyResult::Ignored,
        }
        cx.editor.count = None;
        KeyResult::Consumed
    }

    /// Runs the render mode's version of `command` of the keymap, or syncs the source for it.
    pub fn command(
        &mut self,
        command: &MappableCommand,
        cx: &mut commands::Context,
    ) -> CommandResult {
        self.lay_out(cx.editor);
        self.apply_search();
        let count = cx.count() as isize;
        let half = (self.height() / 2).max(1) as isize;
        let full = self.height().max(1) as isize;
        match command.name() {
            "move_visual_line_down" | "move_line_down" => self.move_reading(cx.editor, count),
            "move_visual_line_up" | "move_line_up" => self.move_reading(cx.editor, -count),
            "page_cursor_half_down" => self.page_move(cx.editor, half),
            "page_cursor_half_up" => self.page_move(cx.editor, -half),
            "page_down" | "page_cursor_down" => self.page_move(cx.editor, full),
            "page_up" | "page_cursor_up" => self.page_move(cx.editor, -full),
            "scroll_down" => self.scroll(cx.editor, count),
            "scroll_up" => self.scroll(cx.editor, -count),
            "goto_file_start" => {
                self.reading = cx.count.map_or(0, |n| n.get() - 1).min(self.len() - 1);
                self.top = 0;
                self.keep_visible();
            }
            "goto_last_line" | "goto_file_end" => {
                self.reading = self.len() - 1;
                self.top = self.max_top();
            }
            "goto_window_top" => self.reading = self.top + self.scrolloff(cx.editor),
            "goto_window_center" => self.reading = self.top + self.height() / 2,
            "goto_window_bottom" => {
                self.reading =
                    (self.top + self.height()).saturating_sub(1 + self.scrolloff(cx.editor))
            }
            "move_char_left" => self.scroll_code(Sideways::Left, count as usize),
            "move_char_right" => self.scroll_code(Sideways::Right, count as usize),
            "goto_line_start" | "goto_first_nonwhitespace" => self.scroll_code(Sideways::Start, 1),
            "goto_line_end" => self.scroll_code(Sideways::End, 1),
            "search" => self.search_prompt(cx),
            "search_next" => self.next_match(cx.editor, true),
            "search_prev" => self.next_match(cx.editor, false),
            "markdown_view" => return CommandResult::Close,
            _ => {
                self.sync_source(cx.editor, false);
                return CommandResult::Run;
            }
        }
        self.clamp();
        self.selected = None;
        CommandResult::Taken
    }

    /// `C-d`, `C-u`, `C-f`, `C-b`: the page and the reading line move together, and the drawing
    /// catches up with them.
    pub(super) fn page_move(&mut self, editor: &Editor, delta: isize) {
        let from = self.top;
        self.top = self.top.saturating_add_signed(delta).min(self.max_top());
        self.reading = self
            .reading
            .saturating_add_signed(delta)
            .min(self.len() - 1);
        self.keep_visible();
        if self.top != from && glide::is_on(editor) {
            let rows = self.top as isize - from as isize;
            self.glide.scrolled(from, self.top, rows, self.height());
        }
    }

    /// The mouse: the wheel scrolls, a click puts the reading line there (and selects the link
    /// under it). Returns whether it was over the page.
    pub fn handle_mouse(&mut self, event: &MouseEvent, editor: &mut Editor) -> bool {
        let area = self.area;
        if event.row < area.y || event.row >= area.y + self.height() as u16 {
            return false;
        }
        self.lay_out(editor);
        match event.kind {
            MouseEventKind::ScrollDown => self.scroll(editor, 3),
            MouseEventKind::ScrollUp => self.scroll(editor, -3),
            MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => {
                let line = self.top + (event.row - area.y) as usize;
                if let Some(block) = self.code_block_of(line) {
                    let step = if event.kind == MouseEventKind::ScrollLeft {
                        -4
                    } else {
                        4
                    };
                    self.shift_block(block, step);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                // on what is seen there, during a glide
                if let Some(shown) = self.glide.shown(self.top) {
                    self.top = shown;
                }
                let line = self.top + (event.row - area.y) as usize;
                if line < self.len() {
                    self.reading = line;
                    let columns = self.page_columns(editor);
                    let page_line = &self.laid.as_ref().unwrap().page.lines[line];
                    let column = event.column.saturating_sub(columns.line_left(page_line)) as usize;
                    let links = page_line.links();
                    self.selected = links
                        .iter()
                        .position(|(start, end, _)| (*start..*end).contains(&column))
                        .map(|i| (line, i));
                }
            }
            _ => {}
        }
        true
    }

    /// `]`/`[`: the next or previous heading, at the top of the screen.
    pub(super) fn heading(&mut self, count: usize, forward: bool) {
        let page = &self.laid.as_ref().unwrap().page;
        let lines: Vec<usize> = page.headings.iter().map(|heading| heading.line).collect();
        let target = if forward {
            lines
                .iter()
                .filter(|&&line| line > self.reading)
                .nth(count - 1)
        } else {
            lines
                .iter()
                .rev()
                .filter(|&&line| line < self.reading)
                .nth(count - 1)
        };
        if let Some(&line) = target {
            self.go_to_line(line);
        }
    }

    /// `t`: the outline, a picker of the headings.
    pub(super) fn outline(&mut self, cx: &mut commands::Context) {
        let page = &self.laid.as_ref().unwrap().page;
        if page.headings.is_empty() {
            cx.editor.set_error("No headings");
            return;
        }
        let current = page
            .headings
            .iter()
            .rposition(|heading| heading.line <= self.reading)
            .unwrap_or(0) as u32;
        let columns = [PickerColumn::new(
            "heading",
            |heading: &page::Heading, _| {
                format!("{}{}", "  ".repeat(heading.level - 1), heading.text).into()
            },
        )];
        let picker = Picker::new(
            columns,
            0,
            page.headings.clone(),
            (),
            |cx, heading: &page::Heading, _action| {
                let line = heading.line;
                cx.jobs.callback(async move {
                    let call: crate::job::Callback = crate::job::Callback::EditorCompositor(
                        Box::new(move |editor: &mut Editor, _: &mut Compositor| {
                            if let Some(markdown) = markdown_of(editor) {
                                markdown.go_to_line(line);
                            }
                        }),
                    );
                    Ok(call)
                });
            },
        )
        .without_jumps()
        .with_initial_cursor(current);
        cx.callback.push(Box::new(move |compositor, _| {
            compositor.push(Box::new(overlaid(picker)))
        }));
    }

    /// `r` in a Folio document: runs the shell block at the reading line, whole (see
    /// `folios::runs`).
    pub(super) fn run_block(&mut self, cx: &mut commands::Context) {
        let source = self.laid.as_ref().unwrap().page.lines[self.reading].source;
        let asked = crate::folios::runs::Asked::line(source);
        // back to this page's window (it covers the source's) once the run ended
        let from = cx.editor.tree.focus;
        if let Some(ask) = crate::folios::runs::run(cx.editor, self.doc, &asked, from) {
            cx.push_layer(Box::new(crate::folios::runs::question(ask)));
        }
    }
}
