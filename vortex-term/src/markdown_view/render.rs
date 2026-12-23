//! Drawing the page and its status line, and the code blocks that scroll sideways.

use tui::buffer::Buffer as Surface;
use vortex_core::unicode::width::UnicodeWidthStr;
use vortex_view::graphics::{Rect, Style};
use vortex_view::Editor;

use super::{
    page::{self},
    MarkdownView,
};

impl MarkdownView {
    /// The code block the page's line `line` is in, if it scrolls.
    pub(super) fn code_block_of(&self, line: usize) -> Option<usize> {
        let page = &self.laid.as_ref()?.page;
        let block = page.lines.get(line)?.code?;
        page.code_blocks[block].scrolls().then_some(block)
    }

    /// How far the code block `block` is scrolled.
    pub fn offset(&self, block: usize) -> usize {
        self.offsets.get(&block).copied().unwrap_or(0)
    }

    /// Scrolls the code block `block` by `delta` columns, within its lines.
    pub(super) fn shift_block(&mut self, block: usize, delta: isize) {
        let Some(max) = self
            .laid
            .as_ref()
            .and_then(|laid| laid.page.code_blocks.get(block))
            .map(page::CodeBlock::max_offset)
        else {
            return;
        };
        let offset = self.offset(block).saturating_add_signed(delta).min(max);
        if offset == 0 {
            self.offsets.remove(&block);
        } else {
            self.offsets.insert(block, offset);
        }
    }

    /// `h`/`l`, `H`/`L`, `gh`/`gl`: scrolls the code block of the reading line sideways (only
    /// that block: the rest of the page stays). Nothing outside a code block whose lines are cut.
    pub(super) fn scroll_code(&mut self, way: Sideways, count: usize) {
        let Some(block) = self.code_block_of(self.reading) else {
            return;
        };
        let code = &self.laid.as_ref().unwrap().page.code_blocks[block];
        let half = (code.visible / 2).max(1) as isize;
        let count = count.max(1) as isize;
        let delta = match way {
            Sideways::Left => -count,
            Sideways::Right => count,
            Sideways::HalfLeft => -half * count,
            Sideways::HalfRight => half * count,
            Sideways::Start => isize::MIN / 2,
            Sideways::End => isize::MAX / 2,
        };
        self.shift_block(block, delta);
    }

    /// Draws the page over `area` (its window), its last row the status row.
    pub fn render(
        &mut self,
        editor: &mut Editor,
        area: Rect,
        surface: &mut Surface,
        focused: bool,
    ) {
        self.area = area;
        self.lay_out(editor);
        self.apply_search();
        self.clamp();
        let rest = self.top;
        let top = self
            .glide
            .frame(rest, |rows| rest.saturating_add_signed(-rows))
            .unwrap_or(rest);
        let theme = &editor.theme;
        let background = theme.get("ui.background");
        surface.clear_with(area, background);
        let columns = self.page_columns(editor);
        let reading_style = theme.get_or("ui.markdown.reading", "ui.cursorline.primary");
        let match_style = theme.get_or("ui.markdown.match", "ui.selection");
        let link_style = theme.get_or("ui.markdown.link.selected", "ui.selection.primary");
        let border = theme.get_or("ui.markdown.border", "ui.virtual");
        let right = columns.inner_right.min(area.right());
        let prose_right = (columns.left + columns.widths.prose as u16).min(right);
        let page = &self.laid.as_ref().unwrap().page;
        for row in 0..self.height() {
            let index = top + row;
            let Some(line) = page.lines.get(index) else {
                break;
            };
            let y = area.y + row as u16;
            // a table or a code block wider than the prose breaks out to the left
            let left = columns.line_left(line);
            if index == self.reading {
                let from = left.min(columns.left);
                let to = (left + line.extent() as u16).clamp(prose_right, right);
                surface.set_style(Rect::new(from, y, to - from, 1), reading_style);
                if from > area.x {
                    surface.set_string(from - 1, y, "│", border);
                }
            }
            if let Some((start, end, style)) = line.fill {
                let x = (left + start as u16).min(right);
                let to = (left + end as u16).min(right);
                if x < to {
                    let fill = Style {
                        bg: style.bg,
                        ..Default::default()
                    };
                    surface.set_style(Rect::new(x, y, to - x, 1), fill);
                }
            }
            let shift = line
                .code
                .and_then(|block| Some((page.code_blocks.get(block)?, block)))
                .filter(|(code, _)| code.scrolls())
                .map(|(code, block)| Shift {
                    column: code.column,
                    offset: self.offsets.get(&block).copied().unwrap_or(0),
                    visible: code.visible,
                });
            match shift {
                None => {
                    let mut x = left;
                    for piece in &line.pieces {
                        if x >= right {
                            break;
                        }
                        let (end, _) = surface.set_stringn(
                            x,
                            y,
                            &piece.text,
                            (right - x) as usize,
                            piece.style,
                        );
                        x = end;
                    }
                }
                Some(shift) => draw_code_line(surface, line, left, right, y, shift, border),
            }
            let column = |c: usize| shift.map_or(c, |shift| shift.screen(c));
            for &(_, start, end) in self.matches.iter().filter(|(line, _, _)| *line == index) {
                highlight(
                    surface,
                    left,
                    right,
                    y,
                    column(start),
                    column(end),
                    match_style,
                );
            }
            if let Some((line_index, i)) = self.selected {
                if line_index == index {
                    if let Some(&(start, end, _)) = line.links().get(i) {
                        highlight(surface, left, right, y, start, end, link_style);
                    }
                }
            }
        }
        self.render_status(editor, area, surface, focused);
    }

    pub(super) fn render_status(
        &self,
        editor: &Editor,
        area: Rect,
        surface: &mut Surface,
        focused: bool,
    ) {
        if area.height < 2 {
            return;
        }
        let theme = &editor.theme;
        let y = area.bottom() - 1;
        let base = if focused {
            theme.get("ui.statusline")
        } else {
            theme.get("ui.statusline.inactive")
        };
        surface.set_style(Rect::new(area.x, y, area.width, 1), base);
        let badge = if focused {
            theme.get_or("ui.statusline.normal", "ui.statusline")
        } else {
            base
        };
        let (x, _) = surface.set_stringn(area.x, y, " RENDER ", area.width as usize, badge);
        let doc = editor.document(self.doc);
        let name = doc
            .map(|doc| doc.display_name().into_owned())
            .unwrap_or_default();
        let modified = doc.is_some_and(|doc| doc.is_modified());
        let left = format!(" {name}{}", if modified { " [+]" } else { "" });
        surface.set_stringn(x, y, &left, area.right().saturating_sub(x) as usize, base);
        let page = &self.laid.as_ref().unwrap().page;
        let section = page
            .section(self.reading)
            .map(|heading| format!("{}  ", heading.text))
            .unwrap_or_default();
        let position = format!("{}/{} ", self.reading + 1, page.lines.len().max(1));
        let right = format!("{section}{position}");
        let width = right.width() as u16;
        let min_x = x + left.width() as u16 + 2;
        let start = area.right().saturating_sub(width).max(min_x);
        if start < area.right() {
            surface.set_stringn(start, y, &right, (area.right() - start) as usize, base);
        }
    }
}

/// Which way `h`, `l`, `H`, `L`, `gh` and `gl` scroll a code block.
#[derive(Debug, Clone, Copy)]
pub(super) enum Sideways {
    Left,
    Right,
    HalfLeft,
    HalfRight,
    Start,
    End,
}

/// How a line of a code block that scrolls is drawn: its code from `column`, `offset` columns
/// of it scrolled out on the left, `visible` columns shown.
#[derive(Debug, Clone, Copy)]
pub(super) struct Shift {
    pub(super) column: usize,
    pub(super) offset: usize,
    pub(super) visible: usize,
}

impl Shift {
    /// Where the page's column `c` of the line is drawn, clamped to what shows.
    pub(super) fn screen(&self, c: usize) -> usize {
        if c < self.column {
            c
        } else {
            self.column
                + (c - self.column)
                    .saturating_sub(self.offset)
                    .min(self.visible)
        }
    }
}

/// Draws a line of a code block that scrolls: what is before its code as it is, its code
/// scrolled, `<` in the padding on its left when some of it is scrolled out there and `>` in the
/// last cell when more is on the right.
pub(super) fn draw_code_line(
    surface: &mut Surface,
    line: &page::Line,
    left: u16,
    right: u16,
    y: u16,
    shift: Shift,
    marker: Style,
) {
    use vortex_core::unicode::segmentation::UnicodeSegmentation;
    let Shift {
        column,
        offset,
        visible,
    } = shift;
    let mut c = 0;
    let mut code_width = 0;
    for piece in &line.pieces {
        for grapheme in piece.text.graphemes(true) {
            let w = grapheme.width();
            let at = if c < column {
                Some(c)
            } else {
                let inner = c - column;
                code_width = inner + w;
                (inner >= offset && inner + w <= offset + visible).then(|| column + inner - offset)
            };
            if let Some(at) = at {
                let x = left as usize + at;
                if x + w <= right as usize {
                    surface.set_string(x as u16, y, grapheme, piece.style);
                }
            }
            c += w;
        }
    }
    let marker_at = |at: usize, text: &str, surface: &mut Surface| {
        let x = left as usize + at;
        if x < right as usize {
            surface.set_string(x as u16, y, text, marker);
        }
    };
    if offset > 0 && code_width > 0 {
        marker_at(column - 1, "<", surface);
    }
    if code_width > offset + visible {
        marker_at(column + visible, ">", surface);
    }
}

/// Patches `style` over the columns `start..end` of the page on row `y`.
pub(super) fn highlight(
    surface: &mut Surface,
    left: u16,
    right: u16,
    y: u16,
    start: usize,
    end: usize,
    style: Style,
) {
    let x = (left as usize + start).min(right as usize) as u16;
    let to = (left as usize + end).min(right as usize) as u16;
    if to > x {
        surface.set_style(Rect::new(x, y, to - x, 1), style);
    }
}
