//! How the Index's columns are painted.

use tui::buffer::Buffer as Surface;
use vortex_codex_layout::index::{Paint, Role};
use vortex_view::graphics::{Modifier, Rect, Style};
use vortex_view::Theme;

use super::Codex;

impl Codex {
    /// The part of the screen `area` that the columns are in: below the header and the band.
    pub(super) fn columns_area(&self, area: Rect) -> Rect {
        let height = self.index().map_or(0, |index| index.sheet.height as u16);
        let last = area.bottom().saturating_sub(1);
        let y = last.saturating_sub(height).max(area.y + 1);
        Rect::new(area.x, y, area.width, last - y)
    }

    /// Draws the last Index into the screen `area`: the band, the columns, what is beside.
    pub(super) fn paint_index(&mut self, theme: &Theme, area: Rect, surface: &mut Surface) {
        let columns = self.columns_area(area);
        let band = Rect::new(area.x, area.y + 1, area.width, columns.y - area.y - 1);
        self.beside.paint_band(theme, band, surface);
        self.paint_columns(theme, columns, surface);
        let room = self.index().and_then(|index| index.beside);
        let room = room.map_or(Rect::default(), |room| {
            let x = area.x + room.x as u16 + 1;
            Rect::new(x, columns.y, area.right() - x, columns.height)
        });
        self.beside.paint(theme, room, surface);
    }

    fn paint_columns(&self, theme: &Theme, area: Rect, surface: &mut Surface) {
        let Some((_, _, index)) = &self.index else {
            return;
        };
        let cursor = theme.codex_cursor();
        let way = theme.get("ui.cursorline");
        // the cursor's item, and the focus in the path
        let mut marks = Vec::new();
        for column in &index.columns {
            let Some(rect) = column.marked.and_then(|marked| column.rect(marked)) else {
                continue;
            };
            let mark = match column.role {
                Role::Middle => Some(cursor),
                Role::Crumbs => way.bg.map(|bg| Style::default().bg(bg)),
            };
            marks.push((rect, mark));
        }
        let sheet = &index.sheet;
        for y in 0..sheet.height.min(area.height as usize) {
            for x in 0..sheet.width.min(area.width as usize) {
                let glyph = sheet.get(x, y);
                let mark = marks
                    .iter()
                    .find(|(rect, _)| rect.contains(x as i32, y as i32))
                    .and_then(|(_, mark)| *mark);
                if glyph.ch == ' ' && mark.is_none() {
                    continue;
                }
                let mut style = Self::paint_style(theme, glyph.paint);
                if let Some(mark) = mark {
                    style = style.patch(mark);
                }
                let at = (area.x + x as u16, area.y + y as u16);
                surface[at].set_char(glyph.ch).set_style(style);
            }
        }
    }

    fn paint_style(theme: &Theme, paint: Paint) -> Style {
        match paint {
            Paint::Blank => theme.get("ui.background"),
            Paint::Marker => theme.get("ui.text.inactive"),
            Paint::Number => theme.get("ui.linenr"),
            Paint::Folder => theme.get("ui.text.directory"),
            Paint::Name => theme.get("ui.text"),
            Paint::Text => theme.get("ui.text.inactive"),
            Paint::Heading => theme
                .get("ui.text")
                .patch(Style::default().add_modifier(Modifier::BOLD)),
            Paint::Aside => theme.codex_aside(),
            Paint::Folio => theme.codex_folio(),
            Paint::Word => theme.get("keyword.control"),
            Paint::Exit => theme.get("keyword.control.return"),
            Paint::Link => theme.get("function"),
        }
    }

    /// The style of a cell of the Index, for tests.
    pub fn index_cell_style(&self, theme: &Theme, paint: Paint) -> Style {
        Self::paint_style(theme, paint)
    }
}
