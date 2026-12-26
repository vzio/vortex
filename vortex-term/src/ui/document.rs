use std::cmp::min;

use tui::buffer::Buffer as Surface;
use vortex_core::doc_formatter::{
    DocumentFormatter, FormattedGrapheme, GraphemeSource, TextFormat,
};
use vortex_core::graphemes::Grapheme;
use vortex_core::str_utils::char_to_byte_idx;
use vortex_core::syntax::{self, HighlightEvent, Highlighter, OverlayHighlights};
use vortex_core::text_annotations::TextAnnotations;
use vortex_core::unicode::width::UnicodeWidthStr;
use vortex_core::{visual_offset_from_block, LineEnding, Position, RopeSlice};
use vortex_stdx::rope::RopeSliceExt;
use vortex_view::editor::{WhitespaceConfig, WhitespaceRenderValue};
use vortex_view::graphics::Rect;
use vortex_view::theme::Style;
use vortex_view::view::ViewPosition;
use vortex_view::{Document, Theme};

use crate::ui::text_decorations::DecorationManager;

#[derive(Debug, PartialEq, Eq, Copy, Clone)]
pub struct LinePos {
    /// Indicates whether the given visual line
    /// is the first visual line of the given document line
    pub first_visual_line: bool,
    /// The line index of the document line that contains the given visual line
    pub doc_line: usize,
    /// Vertical offset from the top of the inner view area
    pub visual_line: u16,
    /// Indicates whether the given visual line is the last visual line of the document line,
    /// i.e. it is not continued by soft wrapping on the next visual line or cut off by the
    /// end of the viewport
    pub is_last_visual_line: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn render_document(
    surface: &mut Surface,
    viewport: Rect,
    doc: &Document,
    offset: ViewPosition,
    doc_annotations: &TextAnnotations,
    syntax_highlighter: Option<Highlighter<'_>>,
    overlay_highlights: Vec<syntax::OverlayHighlights>,
    theme: &Theme,
    decorations: DecorationManager,
) {
    let mut renderer = TextRenderer::new(
        surface,
        doc,
        theme,
        Position::new(offset.vertical_offset, offset.horizontal_offset),
        viewport,
    );
    render_text(
        &mut renderer,
        doc.text().slice(..),
        offset.anchor,
        &doc.text_format(viewport.width, Some(theme)),
        doc_annotations,
        syntax_highlighter,
        overlay_highlights,
        theme,
        decorations,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_text(
    renderer: &mut TextRenderer,
    text: RopeSlice<'_>,
    anchor: usize,
    text_fmt: &TextFormat,
    text_annotations: &TextAnnotations,
    syntax_highlighter: Option<Highlighter<'_>>,
    overlay_highlights: Vec<syntax::OverlayHighlights>,
    theme: &Theme,
    mut decorations: DecorationManager,
) {
    let row_off = visual_offset_from_block(text, anchor, anchor, text_fmt, text_annotations)
        .0
        .row;

    let mut formatter =
        DocumentFormatter::new_at_prev_checkpoint(text, text_fmt, text_annotations, anchor);
    let mut syntax_highlighter =
        SyntaxHighlighter::new(syntax_highlighter, text, theme, renderer.text_style);
    let mut overlay_highlighter = OverlayHighlighter::new(overlay_highlights, theme);

    let mut last_line_pos = LinePos {
        first_visual_line: false,
        doc_line: usize::MAX,
        visual_line: u16::MAX,
        is_last_visual_line: true,
    };
    let mut last_line_end = 0;
    let mut is_in_indent_area = true;
    let mut last_line_indent_level = 0;
    let mut reached_view_top = false;

    loop {
        // the text of a long line that isn't in the window
        let next = formatter.next_visual_pos();
        if next.row < row_off {
            formatter.skip_plain(usize::MAX, usize::MAX);
        } else if (next.row - row_off) as u16 == last_line_pos.visual_line && !is_in_indent_area {
            let start = renderer.offset.col;
            let is_after = next.col >= start + renderer.viewport.width as usize;
            if next.col < start || is_after {
                let end = if is_after { usize::MAX } else { start };
                if formatter.skip_plain(decorations.next_anchor(), end) {
                    last_line_end = formatter.next_visual_pos().col;
                }
            }
        }
        let Some(mut grapheme) = formatter.next() else {
            break;
        };

        // skip any graphemes on visual lines before the block start
        if grapheme.visual_pos.row < row_off {
            continue;
        }
        grapheme.visual_pos.row -= row_off;
        if !reached_view_top {
            decorations.prepare_for_rendering(grapheme.char_idx);
            reached_view_top = true;
        }

        // if the end of the viewport is reached stop rendering
        if grapheme.visual_pos.row as u16 >= renderer.viewport.height + renderer.offset.row as u16 {
            // the last line is continued below the viewport
            if grapheme.line_idx == last_line_pos.doc_line {
                last_line_pos.is_last_visual_line = false;
            }
            break;
        }

        // apply decorations before rendering a new line
        if grapheme.visual_pos.row as u16 != last_line_pos.visual_line {
            if grapheme.line_idx == last_line_pos.doc_line {
                last_line_pos.is_last_visual_line = false;
            }
            // we initiate doc_line with usize::MAX because no file
            // can reach that size (memory allocations are limited to isize::MAX)
            // initially there is no "previous" line (so doc_line is set to usize::MAX)
            // in that case we don't need to draw indent guides/virtual text
            if last_line_pos.doc_line != usize::MAX {
                // draw indent guides for the last line
                renderer.draw_indent_guides(last_line_indent_level, last_line_pos.visual_line);
                is_in_indent_area = true;
                decorations.render_virtual_lines(renderer, last_line_pos, last_line_end)
            }
            // with selective soft wrap only the lines that don't wrap are scrolled sideways:
            // everything drawn on this visual line (the text, the cursor, the decorations, the
            // ghost text below it) uses its offset
            renderer
                .set_col_offset(text_fmt.col_offset(grapheme.line_idx, renderer.horizontal_offset));
            last_line_pos = LinePos {
                first_visual_line: grapheme.line_idx != last_line_pos.doc_line,
                doc_line: grapheme.line_idx,
                visual_line: grapheme.visual_pos.row as u16,
                is_last_visual_line: true,
            };
            decorations.decorate_line(renderer, last_line_pos);
        }

        // acquire the correct grapheme style
        while grapheme.char_idx >= syntax_highlighter.pos {
            syntax_highlighter.advance();
        }
        while grapheme.char_idx >= overlay_highlighter.pos {
            overlay_highlighter.advance();
        }

        let grapheme_style = if let GraphemeSource::VirtualText { highlight } = grapheme.source {
            let mut style = renderer.text_style;
            if let Some(highlight) = highlight {
                style = style.patch(theme.highlight(highlight));
            }
            GraphemeStyle {
                syntax_style: style,
                overlay_style: Style::default(),
            }
        } else {
            GraphemeStyle {
                syntax_style: syntax_highlighter.style,
                overlay_style: overlay_highlighter.style,
            }
        };
        decorations.decorate_grapheme(renderer, &grapheme);

        let virt = grapheme.is_virtual();
        let grapheme_width = renderer.draw_grapheme(
            &grapheme,
            grapheme_style,
            virt,
            &mut last_line_indent_level,
            &mut is_in_indent_area,
            grapheme.visual_pos,
        );
        last_line_end = grapheme.visual_pos.col + grapheme_width;
    }

    renderer.draw_indent_guides(last_line_indent_level, last_line_pos.visual_line);
    decorations.render_virtual_lines(renderer, last_line_pos, last_line_end);
    decorations.finish_rendering(renderer);
}

#[derive(Debug)]
pub struct TextRenderer<'a> {
    surface: &'a mut Surface,
    pub text_style: Style,
    pub whitespace_style: Style,
    pub indent_guide_char: String,
    pub indent_guide_style: Style,
    pub newline: String,
    /// The glyph of a line break in a CRLF file, and of a carriage return that isn't part of a
    /// line break.
    pub crlf: String,
    pub cr: String,
    pub nbsp: String,
    pub nnbsp: String,
    pub space: String,
    /// A tab's glyph and padding for each width a tab can have (index 0 for width 1).
    pub tabs: Vec<String>,
    /// The first characters of the tabs' glyphs, when tabs are shown.
    tab_heads: Vec<char>,
    pub virtual_tab: String,
    pub indent_width: u16,
    pub starting_indent: usize,
    pub draw_indent_guides: bool,
    pub viewport: Rect,
    /// The vertical offset, and the sideways offset of the visual line being drawn: the view's
    /// `horizontal_offset`, or 0 on a line that wraps (selective soft wrap).
    pub offset: Position,
    /// The view's sideways offset, shared by the lines that don't wrap.
    pub horizontal_offset: usize,
    indent_guide_skip_levels: usize,
}

pub struct GraphemeStyle {
    syntax_style: Style,
    overlay_style: Style,
}

impl<'a> TextRenderer<'a> {
    pub fn new(
        surface: &'a mut Surface,
        doc: &Document,
        theme: &Theme,
        offset: Position,
        viewport: Rect,
    ) -> TextRenderer<'a> {
        let editor_config = doc.config.load();
        let WhitespaceConfig {
            render: ws_render,
            characters: ws_chars,
        } = &editor_config.whitespace;

        // a terminal's lines draw no whitespace
        let draws = doc.draws_whitespace();
        let glyph = |value: WhitespaceRenderValue, glyph: &str| {
            if draws && value == WhitespaceRenderValue::All {
                glyph.to_owned()
            } else {
                " ".to_owned()
            }
        };

        let tab_width = doc.tab_width();
        let tabs: Vec<String> = (1..=tab_width.max(1))
            .map(|width| {
                if !draws || ws_render.tab() != WhitespaceRenderValue::All {
                    return " ".repeat(width);
                }
                // the glyph, then the padding to the tab's width; a tab too narrow for the glyph
                // (`\t` in 1 cell would read as a stray `\`) draws an arrow
                let glyph_width = ws_chars.tab.width();
                let (glyph, glyph_width) = if glyph_width <= width {
                    (ws_chars.tab.as_str(), glyph_width)
                } else {
                    ("→", 1)
                };
                let mut tab = glyph.to_owned();
                for _ in glyph_width..width {
                    tab.push_str(&ws_chars.tabpad);
                }
                tab
            })
            .collect();
        let tab_heads = if draws && ws_render.tab() == WhitespaceRenderValue::All {
            let glyphs = tabs.iter().filter_map(|tab| tab.chars().next());
            glyphs.filter(|&head| head != ' ').collect()
        } else {
            Vec::new()
        };
        let virtual_tab = " ".repeat(tab_width);
        let newline = glyph(ws_render.newline(), &ws_chars.newline);
        let crlf = glyph(ws_render.newline(), &ws_chars.crlf);
        let cr = glyph(ws_render.newline(), &ws_chars.cr);
        let space = glyph(ws_render.space(), &ws_chars.space);
        let nbsp = glyph(ws_render.nbsp(), &ws_chars.nbsp);
        let nnbsp = glyph(ws_render.nnbsp(), &ws_chars.nnbsp);

        let text_style = theme.get("ui.text");

        let indent_width = doc.indent_style.indent_width(tab_width) as u16;

        TextRenderer {
            surface,
            indent_guide_char: editor_config.indent_guides.character.into(),
            newline,
            crlf,
            cr,
            nbsp,
            nnbsp,
            space,
            tabs,
            tab_heads,
            virtual_tab,
            whitespace_style: theme.get("ui.virtual.whitespace"),
            indent_width,
            starting_indent: starting_indent(
                offset.col,
                indent_width,
                editor_config.indent_guides.skip_levels as usize,
            ),
            indent_guide_skip_levels: editor_config.indent_guides.skip_levels as usize,
            horizontal_offset: offset.col,
            indent_guide_style: text_style.patch(
                theme
                    .try_get("ui.virtual.indent-guide")
                    .unwrap_or_else(|| theme.get("ui.virtual.whitespace")),
            ),
            text_style,
            draw_indent_guides: editor_config.indent_guides.render,
            viewport,
            offset,
        }
    }
    /// ROUGH: a mark in the first column of the gutter.
    pub fn gutter(&mut self, x: u16, y: u16, mark: char, style: Style) {
        if (y as usize) < self.offset.row || x == 0 {
            return;
        }
        let y = y - self.offset.row as u16 + self.viewport.y;
        let width = x.min(8);
        self.surface.set_string(x - width.min(x), y, &mark.to_string(), style);
    }

    /// Sets the sideways offset of the visual line about to be drawn.
    pub fn set_col_offset(&mut self, col: usize) {
        if col != self.offset.col {
            self.offset.col = col;
            self.starting_indent =
                starting_indent(col, self.indent_width, self.indent_guide_skip_levels);
        }
    }

    /// Draws a single `grapheme` at the current render position with a specified `style`.
    pub fn draw_decoration_grapheme(
        &mut self,
        grapheme: Grapheme,
        mut style: Style,
        mut row: u16,
        col: u16,
    ) -> bool {
        if (row as usize) < self.offset.row
            || row >= self.viewport.height
            || col >= self.viewport.width
        {
            return false;
        }
        row -= self.offset.row as u16;
        // TODO is it correct to apply the whitspace style to all unicode white spaces?
        if grapheme.is_whitespace() {
            style = style.patch(self.whitespace_style);
        }

        let grapheme = match grapheme {
            Grapheme::Tab { width } => {
                let grapheme_tab_width = char_to_byte_idx(&self.virtual_tab, width);
                &self.virtual_tab[..grapheme_tab_width]
            }
            Grapheme::Other { ref g } if g == "\u{00A0}" => " ",
            Grapheme::Other { ref g } => g,
            Grapheme::Newline { .. } | Grapheme::CarriageReturn { .. } => " ",
        };

        self.surface.set_string(
            self.viewport.x + col,
            self.viewport.y + row,
            grapheme,
            style,
        );
        true
    }

    /// Draws a single `grapheme` at the current render position with a specified `style`.
    pub fn draw_grapheme(
        &mut self,
        grapheme: &FormattedGrapheme,
        grapheme_style: GraphemeStyle,
        is_virtual: bool,
        last_indent_level: &mut usize,
        is_in_indent_area: &mut bool,
        mut position: Position,
    ) -> usize {
        if position.row < self.offset.row {
            return 0;
        }
        position.row -= self.offset.row;
        let cut_off_start = self.offset.col.saturating_sub(position.col);
        let is_whitespace = grapheme.is_whitespace();

        // TODO is it correct to apply the whitespace style to all unicode white spaces?
        let mut style = grapheme_style.syntax_style;
        if is_whitespace {
            style = style.patch(self.whitespace_style);
        }
        style = style.patch(grapheme_style.overlay_style);

        let width = grapheme.width();
        let mut is_tab = false;
        let mut is_glyph = false;
        let space = if is_virtual { " " } else { &self.space };
        let nbsp = if is_virtual { " " } else { &self.nbsp };
        let nnbsp = if is_virtual { " " } else { &self.nnbsp };
        let grapheme = match grapheme.raw {
            Grapheme::Tab { width } if is_virtual => {
                is_tab = true;
                let grapheme_tab_width = char_to_byte_idx(&self.virtual_tab, width);
                &self.virtual_tab[..grapheme_tab_width]
            }
            Grapheme::Tab { width } => {
                is_tab = true;
                &self.tabs[width.clamp(1, self.tabs.len()) - 1]
            }
            // a line break's glyph takes the cells the layout gave it
            Grapheme::Newline { ending, .. } => {
                is_glyph = true;
                match ending {
                    LineEnding::Crlf => &self.crlf,
                    #[cfg(feature = "unicode-lines")]
                    LineEnding::CR => &self.cr,
                    _ => &self.newline,
                }
            }
            Grapheme::CarriageReturn { .. } => {
                is_glyph = true;
                &self.cr
            }
            // TODO special rendering for other whitespaces?
            Grapheme::Other { ref g } if g == " " && !grapheme.source.is_eof() => space,
            Grapheme::Other { ref g } if g == "\u{00A0}" => nbsp,
            Grapheme::Other { ref g } if g == "\u{202F}" => nnbsp,
            Grapheme::Other { ref g } => g,
        };

        let in_bounds = self.column_in_bounds(position.col, width);

        if in_bounds {
            let x = self.viewport.x + (position.col - self.offset.col) as u16;
            let y = self.viewport.y + position.row as u16;
            if is_tab {
                // A tab expands to `width` single-column cells; writing them
                // individually keeps background styles (selection, cursorline)
                // across the whole tab and avoids the redraw diff clipping
                // `render-whitespace` pads. A single `set_grapheme` would pack
                // them into one wide cell and leave the rest unstyled.
                self.surface.set_tab(x, y, grapheme, style);
            } else if is_glyph {
                // every cell of the glyph gets the style (a cursor or a selection on the break
                // covers all of it)
                self.surface
                    .set_style(Rect::new(x, y, width as u16, 1), style);
                self.surface.set_stringn(x, y, grapheme, width, style);
            } else {
                self.surface.set_grapheme(x, y, grapheme, width, style);
            }
        } else if cut_off_start != 0 && cut_off_start < width {
            // partially on screen
            let rect = Rect::new(
                self.viewport.x,
                self.viewport.y + position.row as u16,
                (width - cut_off_start) as u16,
                1,
            );
            self.surface.set_style(rect, style);
        }
        if *is_in_indent_area && !is_whitespace {
            *last_indent_level = position.col;
            *is_in_indent_area = false;
        }

        width
    }

    pub fn column_in_bounds(&self, colum: usize, width: usize) -> bool {
        self.offset.col <= colum && colum + width <= self.offset.col + self.viewport.width as usize
    }

    /// Overlay indentation guides ontop of a rendered line
    /// The indentation level is computed in `draw_lines`.
    /// Therefore this function must always be called afterwards.
    pub fn draw_indent_guides(&mut self, indent_level: usize, mut row: u16) {
        if !self.draw_indent_guides || self.offset.row > row as usize {
            return;
        }
        row -= self.offset.row as u16;

        // Don't draw indent guides outside of view
        let end_indent = min(
            indent_level,
            // Add indent_width - 1 to round up, since the first visible
            // indent might be a bit after offset.col
            self.offset.col + self.viewport.width as usize + (self.indent_width as usize - 1),
        ) / self.indent_width as usize;

        for i in self.starting_indent..end_indent {
            let x = (self.viewport.x as usize + (i * self.indent_width as usize) - self.offset.col)
                as u16;
            let y = self.viewport.y + row;
            debug_assert!(self.surface.in_bounds(x, y));
            // a tab's glyph marks the level itself: a guide over it would leave half of it
            let tab = self.surface.get(x, y).is_some_and(|cell| {
                let head = cell.symbol.as_str().chars().next();
                head.is_some_and(|head| self.tab_heads.contains(&head))
            });
            if !tab {
                self.surface
                    .set_string(x, y, &self.indent_guide_char, self.indent_guide_style);
            }
        }
    }

    pub fn set_string(&mut self, x: u16, y: u16, string: &str, style: Style) {
        if (y as usize) < self.offset.row {
            return;
        }
        let y = y - self.offset.row as u16;
        self.surface
            .set_string(x, y + self.viewport.y, string, style)
    }

    pub fn set_stringn(&mut self, x: u16, y: u16, string: &str, width: usize, style: Style) {
        if (y as usize) < self.offset.row {
            return;
        }
        let y = y - self.offset.row as u16;
        self.surface
            .set_stringn(x, y + self.viewport.y, string, width, style);
    }

    /// Sets the style of an area **within the text viewport* this accounts
    /// both for the renderers vertical offset and its viewport
    pub fn set_style(&mut self, mut area: Rect, style: Style) {
        let offset = self.offset.row as u16;
        if area.y < offset {
            area.height = area.height.saturating_sub(offset - area.y);
            area.y = offset;
        }
        area.y = area.y - offset + self.viewport.y;
        self.surface.set_style(area, style);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_string_truncated(
        &mut self,
        x: u16,
        y: u16,
        string: &str,
        width: usize,
        style: impl Fn(usize) -> Style, // Map a grapheme's string offset to a style
        ellipsis: bool,
        truncate_start: bool,
    ) -> (u16, u16) {
        if (y as usize) < self.offset.row {
            return (x, y);
        }
        let y = y - self.offset.row as u16;
        self.surface.set_string_truncated(
            x,
            y + self.viewport.y,
            string,
            width,
            style,
            ellipsis,
            truncate_start,
        )
    }
}

/// The first indent guide drawn, for a view scrolled `col` columns sideways.
fn starting_indent(col: usize, indent_width: u16, skip_levels: usize) -> usize {
    col / indent_width as usize + !col.is_multiple_of(indent_width as usize) as usize + skip_levels
}

struct SyntaxHighlighter<'h, 'r, 't> {
    inner: Option<Highlighter<'h>>,
    text: RopeSlice<'r>,
    /// The character index of the next highlight event, or `usize::MAX` if the highlighter is
    /// finished.
    pos: usize,
    theme: &'t Theme,
    text_style: Style,
    style: Style,
}

impl<'h, 'r, 't> SyntaxHighlighter<'h, 'r, 't> {
    fn new(
        inner: Option<Highlighter<'h>>,
        text: RopeSlice<'r>,
        theme: &'t Theme,
        text_style: Style,
    ) -> Self {
        let mut highlighter = Self {
            inner,
            text,
            pos: 0,
            theme,
            style: text_style,
            text_style,
        };
        highlighter.update_pos();
        highlighter
    }

    fn update_pos(&mut self) {
        self.pos = self
            .inner
            .as_ref()
            .and_then(|highlighter| {
                let next_byte_idx = highlighter.next_event_offset();
                (next_byte_idx != u32::MAX).then(|| {
                    // Move the byte index to the nearest character boundary (rounding up) and
                    // convert it to a character index.
                    self.text
                        .byte_to_char(self.text.ceil_char_boundary(next_byte_idx as usize))
                })
            })
            .unwrap_or(usize::MAX);
    }

    fn advance(&mut self) {
        let Some(highlighter) = self.inner.as_mut() else {
            return;
        };

        let (event, highlights) = highlighter.advance();
        let base = match event {
            HighlightEvent::Refresh => self.text_style,
            HighlightEvent::Push => self.style,
        };

        self.style = highlights.fold(base, |acc, highlight| {
            acc.patch(self.theme.highlight(highlight))
        });
        self.update_pos();
    }
}

struct OverlayHighlighter<'t> {
    inner: syntax::OverlayHighlighter,
    pos: usize,
    theme: &'t Theme,
    style: Style,
}

impl<'t> OverlayHighlighter<'t> {
    fn new(overlays: Vec<OverlayHighlights>, theme: &'t Theme) -> Self {
        let inner = syntax::OverlayHighlighter::new(overlays);
        let mut highlighter = Self {
            inner,
            pos: 0,
            theme,
            style: Style::default(),
        };
        highlighter.update_pos();
        highlighter
    }

    fn update_pos(&mut self) {
        self.pos = self.inner.next_event_offset();
    }

    fn advance(&mut self) {
        let (event, highlights) = self.inner.advance();
        let base = match event {
            HighlightEvent::Refresh => Style::default(),
            HighlightEvent::Push => self.style,
        };

        self.style = highlights.fold(base, |acc, highlight| {
            acc.patch(self.theme.highlight(highlight))
        });
        self.update_pos();
    }
}

#[cfg(test)]
mod drawing_cost;
