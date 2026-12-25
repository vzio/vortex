//! Drawing the picker: its prompt, list and the frame around the preview.

use crate::compositor::{Component, Context};
use nucleo::Config;
use tui::{
    buffer::Buffer as Surface,
    layout::Constraint,
    text::{Span, Spans},
    widgets::{Block, BorderType, Cell, Row, Table},
};

use tui::widgets::Widget;

use vortex_core::unicode::width::UnicodeWidthStr;

use std::{borrow::Cow, sync::Arc};

use vortex_core::{fuzzy::MATCHER, unicode::segmentation::UnicodeSegmentation};
use vortex_view::{graphics::Rect, theme::Style};

use super::{rows::rows_of, Picker};

impl<T: 'static + Send + Sync, D: 'static + Send + Sync> Picker<T, D> {
    pub(super) fn render_picker(&mut self, area: Rect, surface: &mut Surface, cx: &mut Context) {
        let status = self.matcher.tick(10);
        self.retired.free(&self.matcher);
        self.update_order();
        if status.changed {
            self.cursor = self.cursor.min(self.rows().count().saturating_sub(1));
        }
        self.update_dividers();
        let (matched_count, item_count) = self.counts();
        let snapshot = self.matcher.snapshot();
        let rows_of_items = rows_of(&self.matcher, &self.order);

        let text_style = cx.editor.theme.get("ui.text");
        let selected = cx.editor.theme.get("ui.text.focus");
        let highlight_style = cx.editor.theme.picker_match();

        // -- Render the frame:
        // clear area
        let background = cx.editor.theme.get("ui.background");
        surface.clear_with(area, background);

        const BLOCK: Block<'_> = Block::bordered();

        // calculate the inner area inside the box
        let inner = BLOCK.inner(area);

        BLOCK.render(area, surface);

        // -- Render the input bar:

        let count = format!(
            "{}{}/{}",
            if status.running || self.matcher.active_injectors() > 0 {
                "(running) "
            } else {
                ""
            },
            matched_count,
            item_count,
        );

        let area = inner.clip_left(1).with_height(1);
        // the info before the count: the rest of the row once the prompt has room for what is typed
        // and some more, cut if it doesn't fit
        let info = self.info.as_deref().map(|info| {
            let typed =
                vortex_core::unicode::width::UnicodeWidthStr::width(self.prompt.line().as_str())
                    as u16;
            let prompt = typed + 2 + Self::PROMPT_ROOM;
            let room = area
                .width
                .saturating_sub(count.len() as u16 + 3)
                .saturating_sub(prompt);
            crate::ui::modebar::cut(info, room)
        });
        let info_width = info.as_deref().map_or(0, |info| {
            vortex_core::unicode::width::UnicodeWidthStr::width(info) as u16 + 2
        });
        let line_area = area.clip_right(count.len() as u16 + 1 + info_width);

        // render the prompt first since it will clear its background
        self.prompt.render(line_area, surface, cx);

        surface.set_stringn(
            (area.x + area.width).saturating_sub(count.len() as u16 + 1),
            area.y,
            &count,
            (count.len()).min(area.width as usize),
            text_style,
        );
        if let Some(info) = info.filter(|info| !info.is_empty()) {
            let style = cx
                .editor
                .theme
                .try_get("ui.picker.info")
                .or_else(|| cx.editor.theme.try_get("ui.text.inactive"))
                .unwrap_or(text_style);
            surface.set_stringn(
                (area.x + area.width).saturating_sub(count.len() as u16 + info_width),
                area.y,
                &info,
                info_width as usize,
                style,
            );
        }

        // -- Separator
        let sep_style = cx.editor.theme.get("ui.background.separator");
        let borders = BorderType::line_symbols(BorderType::Plain);
        for x in inner.left()..inner.right() {
            if let Some(cell) = surface.get_mut(x, inner.y + 1) {
                cell.set_symbol(borders.horizontal).set_style(sep_style);
            }
        }

        // -- Render the contents:
        // subtract area of prompt from top
        let inner = inner.clip_top(2);
        let rows = inner.height.saturating_sub(self.header_height()) as u32;
        let offset = self.cursor - (self.cursor % std::cmp::max(1, rows));
        let cursor = self.cursor.saturating_sub(offset);
        let end = offset.saturating_add(rows).min(rows_of_items.count());
        let mut indices = Vec::new();
        let mut matcher = MATCHER.lock();
        matcher.config = Config::DEFAULT;
        if self.file_fn.is_some() {
            matcher.config.set_match_paths()
        }

        let options = rows_of_items.range(offset..end).map(|item| {
            let is_divider = self
                .dividers
                .as_ref()
                .is_some_and(|dividers| dividers.title(item.data, &self.editor_data).is_some());
            if is_divider {
                return Row::new(self.columns.iter().map(|_| Cell::default()));
            }
            let mut widths = self.widths.iter_mut();
            let mut matcher_index = 0;

            Row::new(self.columns.iter().map(|column| {
                if column.hidden {
                    return Cell::default();
                }

                let Some(Constraint::Length(max_width)) = widths.next() else {
                    unreachable!();
                };
                let mut cell = column.format(item.data, &self.editor_data);
                let width = if column.filter {
                    let matched = snapshot.pattern().column_pattern(matcher_index).indices(
                        item.matcher_columns[matcher_index].slice(..),
                        &mut matcher,
                        &mut indices,
                    );
                    // a preferred item may not match the query
                    if matched.is_none() {
                        indices.clear();
                    }
                    indices.sort_unstable();
                    indices.dedup();
                    let mut indices = indices.drain(..);
                    let mut next_highlight_idx = indices.next().unwrap_or(u32::MAX);
                    let mut span_list = Vec::new();
                    let mut current_span = String::new();
                    let mut current_style = Style::default();
                    let mut grapheme_idx = 0u32;
                    let mut width = 0;

                    let spans: &[Span] =
                        cell.content.lines.first().map_or(&[], |it| it.0.as_slice());
                    for span in spans {
                        // this looks like a bug on first glance, we are iterating
                        // graphemes but treating them as char indices. The reason that
                        // this is correct is that nucleo will only ever consider the first char
                        // of a grapheme (and discard the rest of the grapheme) so the indices
                        // returned by nucleo are essentially grapheme indecies
                        for grapheme in span.content.graphemes(true) {
                            let style = if grapheme_idx == next_highlight_idx {
                                next_highlight_idx = indices.next().unwrap_or(u32::MAX);
                                span.style.patch(highlight_style)
                            } else {
                                span.style
                            };
                            if style != current_style {
                                if !current_span.is_empty() {
                                    span_list.push(Span::styled(current_span, current_style))
                                }
                                current_span = String::new();
                                current_style = style;
                            }
                            current_span.push_str(grapheme);
                            grapheme_idx += 1;
                        }
                        width += span.width();
                    }

                    span_list.push(Span::styled(current_span, current_style));
                    cell = Cell::from(Spans::from(span_list));
                    matcher_index += 1;
                    width
                } else {
                    cell.content
                        .lines
                        .first()
                        .map(|line| line.width())
                        .unwrap_or_default()
                };

                if width as u16 > *max_width {
                    *max_width = width as u16;
                }

                cell
            }))
        });

        let mut table = Table::new(options)
            .style(text_style)
            .highlight_style(selected)
            .highlight_symbol(" > ")
            .column_spacing(1)
            .widths(&self.widths);

        // -- Header
        if self.header && self.columns.len() > 1 {
            let active_column = self.query.active_column(self.prompt.position());
            let header_style = cx.editor.theme.get("ui.picker.header");
            let header_column_style = cx.editor.theme.get("ui.picker.header.column");

            table = table.header(
                Row::new(self.columns.iter().map(|column| {
                    if column.hidden {
                        Cell::default()
                    } else {
                        let style =
                            if active_column.is_some_and(|name| Arc::ptr_eq(name, &column.name)) {
                                cx.editor.theme.get("ui.picker.header.column.active")
                            } else {
                                header_column_style
                            };

                        Cell::from(Span::styled(Cow::from(&*column.name), style))
                    }
                }))
                .style(header_style),
            );
        }

        use tui::widgets::TableState;

        table.render_table(
            inner,
            surface,
            &mut TableState {
                offset: 0,
                selected: Some(cursor as usize),
            },
            self.truncate_start,
        );

        // -- Marked rows and dividers, over the table:
        if self.marked.is_some() || self.dividers.is_some() {
            let marked_style = cx.editor.theme.get("ui.selection");
            let divider_style = cx
                .editor
                .theme
                .try_get_exact("ui.picker.divider")
                .or_else(|| cx.editor.theme.try_get_exact("ui.text.inactive"))
                .unwrap_or_else(|| cx.editor.theme.get("comment"));
            let first_row = inner.y + self.header_height();
            for (i, item) in rows_of_items.range(offset..end).enumerate() {
                let row = Rect::new(inner.x, first_row + i as u16, inner.width, 1);
                if row.bottom() > inner.bottom() {
                    break;
                }
                if let Some(title) = self
                    .dividers
                    .as_ref()
                    .and_then(|dividers| dividers.title(item.data, &self.editor_data))
                {
                    let width = row.width as usize;
                    let used = 4 + title.width();
                    // a divider the cursor stops on, under it, has the cursor's marker
                    let under_cursor = i as u32 == cursor;
                    let start = if under_cursor { " > " } else { "── " };
                    let rule = "─".repeat(width.saturating_sub(used));
                    let line = format!("{start}{title} {rule}");
                    let own = self
                        .dividers
                        .as_ref()
                        .and_then(|dividers| dividers.style_fn.as_ref())
                        .and_then(|style| style(item.data, &self.editor_data, &cx.editor.theme))
                        .unwrap_or_default();
                    let style = if under_cursor {
                        text_style.patch(divider_style).patch(own).patch(selected)
                    } else {
                        text_style.patch(divider_style).patch(own)
                    };
                    surface.clear_with(row, text_style);
                    surface.set_stringn(row.x, row.y, &line, width, style);
                } else if i as u32 != cursor && self.marked.as_ref().is_some_and(|f| f(item.data)) {
                    surface.set_style(row, marked_style);
                }
            }
        }
    }
}
