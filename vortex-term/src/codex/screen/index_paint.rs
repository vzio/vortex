//! How the Index is painted: its columns, the minimap in its room, and the fade between two
//! pictures of the minimap.

use tui::buffer::Buffer as Surface;
use vortex_codex_layout::index::{Paint, Role};
use vortex_codex_layout::minimap::{Minimap, Tone};
use vortex_view::graphics::{Modifier, Rect, Style};

use super::{animate, Codex};

impl Codex {
    /// Draws the last Index into `area` (below the header row), and the minimap in its room.
    pub(super) fn paint_index(
        &self,
        theme: &vortex_view::Theme,
        area: Rect,
        height: usize,
        surface: &mut Surface,
    ) {
        let Some((_, _, index)) = &self.index else {
            return;
        };
        let cursor = theme.codex_cursor();
        let way = theme.get("ui.cursorline");
        // the cursor's item, and the focus in the breadcrumbs
        let mut marks = Vec::new();
        for column in &index.columns {
            let Some(rect) = column.marked.and_then(|marked| column.rect(marked)) else {
                continue;
            };
            let bg = match column.role {
                Role::Middle => cursor.bg,
                Role::Crumbs => way.bg,
                Role::Right => continue,
            };
            marks.push((rect, bg));
        }
        let sheet = &index.sheet;
        for y in 0..sheet.height.min(height) {
            for x in 0..sheet.width.min(area.width as usize) {
                let glyph = sheet.get(x, y);
                let bg = marks
                    .iter()
                    .find(|(rect, _)| rect.contains(x as i32, y as i32))
                    .and_then(|(_, bg)| *bg);
                if glyph.ch == ' ' && bg.is_none() {
                    continue;
                }
                let mut style = Self::paint_style(theme, glyph.paint);
                if bg.is_some() {
                    style = style.patch(Style {
                        bg,
                        ..Default::default()
                    });
                }
                let at = (area.x + x as u16, area.y + 1 + y as u16);
                surface[at].set_char(glyph.ch).set_style(style);
            }
        }
        if let (Some(room), Some((_, page))) = (index.minimap, &self.folio_map) {
            // a document's first diagram
            let sheet = &page.sheet;
            for y in 0..sheet.height.min(height).min(room.h.max(0) as usize) {
                for x in 0..sheet.width.min(room.w.max(0) as usize) {
                    let mark = sheet.get(x, y);
                    let column = room.x as usize + x;
                    if mark.ch == ' ' || column >= area.width as usize {
                        continue;
                    }
                    let style = crate::codex::folio::ink_style(theme, mark.ink);
                    let at = (area.x + column as u16, area.y + 1 + y as u16);
                    surface[at].set_char(mark.ch).set_style(style);
                }
            }
            return;
        }
        let (Some(room), Some(cache)) = (index.minimap, &self.minimap_cache) else {
            return;
        };
        let drawn = match &self.minimap_frame {
            Some((_, frame)) => frame,
            None => &cache.map,
        };
        let now = animate::now();
        let fade = self
            .minimap_fade
            .as_ref()
            .map(|fade| (&fade.from, fade.progress(now)));
        let background = theme.get("ui.background").bg;
        // a cell's character and style, if it draws something
        let look = |map: &Minimap, x: usize, y: usize| {
            if x >= map.width || y >= map.height {
                return None;
            }
            let cell = map.get(x, y);
            if cell.tone == Tone::Blank {
                return None;
            }
            let mut style = self.minimap_style(theme, cell.tone, cell.group);
            if cell.tone == Tone::Hovered {
                style = style.patch(Style {
                    bg: cursor.bg,
                    ..Default::default()
                });
            }
            Some((cell.ch, style))
        };
        for y in 0..drawn.height.min(height).min(room.h.max(0) as usize) {
            for x in 0..drawn.width.min(room.w.max(0) as usize) {
                let column = room.x as usize + x;
                if column >= area.width as usize {
                    continue;
                }
                let new = look(drawn, x, y);
                let shown = match fade {
                    None => new,
                    Some((from, progress)) => {
                        cross_fade(look(from, x, y), new, progress, background)
                    }
                };
                let Some((ch, style)) = shown else {
                    continue;
                };
                let at = (area.x + column as u16, area.y + 1 + y as u16);
                surface[at].set_char(ch).set_style(style);
            }
        }
    }

    /// A minimap cell's style: structure dimmed but for the hovered item and its chain (tinted
    /// by top folder when tints are on); relations in their own hue.
    fn minimap_style(&self, theme: &vortex_view::Theme, tone: Tone, group: u16) -> Style {
        let tint = (self.tint && group > 0).then(|| theme.codex_tint(group as usize - 1));
        let dim = Style::default().add_modifier(Modifier::DIM);
        let bold = Style::default().add_modifier(Modifier::BOLD);
        let inactive = theme.get("ui.text.inactive");
        match tone {
            Tone::Blank => theme.get("ui.background"),
            Tone::Dim => tint.unwrap_or(inactive).patch(dim),
            Tone::DimLine => theme.get("ui.virtual.indent-guide").patch(dim),
            Tone::Lit => tint.unwrap_or_else(|| theme.get("ui.text")),
            Tone::LitLine => tint.unwrap_or_else(|| theme.get("ui.text")),
            Tone::Hovered => theme.get("markup.heading").patch(bold),
            Tone::Relation => theme.codex_relation(),
            Tone::Node => theme.get("ui.text"),
            Tone::Place | Tone::More => inactive,
            Tone::Caption => inactive.patch(bold),
        }
    }

    fn paint_style(theme: &vortex_view::Theme, paint: Paint) -> Style {
        match paint {
            Paint::Blank => theme.get("ui.background"),
            Paint::Border | Paint::Mark | Paint::Marker => theme.get("ui.text.inactive"),
            Paint::Number => theme.get("ui.linenr"),
            Paint::Folder => theme.get("ui.text.directory"),
            Paint::Name => theme.get("ui.text"),
            Paint::Text => theme.get("ui.text.inactive"),
            Paint::Heading => theme
                .get("ui.text")
                .patch(Style::default().add_modifier(Modifier::BOLD)),
            Paint::Separator => theme.get("ui.window"),
            Paint::Aside => theme.codex_aside(),
            Paint::Folio => theme.codex_folio(),
        }
    }

    /// The style of a cell of the Index, for tests.
    pub fn index_cell_style(&self, theme: &vortex_view::Theme, paint: Paint) -> Style {
        Self::paint_style(theme, paint)
    }

    /// The style of a cell of the minimap, for tests.
    pub fn minimap_cell_style(&self, theme: &vortex_view::Theme, tone: Tone, group: u16) -> Style {
        self.minimap_style(theme, tone, group)
    }
}

/// A cell of the minimap's cross-fade at `progress` (0 to 1) from `old` to `new`: each
/// picture's brightness goes linearly (the old one's down, the new one's up) toward the
/// background; where both draw, the brighter shows. Colors that can't be mixed (not true
/// colors, or no background color) go in two steps instead: dimmed below half, plain above.
fn cross_fade(
    old: Option<(char, Style)>,
    new: Option<(char, Style)>,
    progress: f64,
    background: Option<vortex_view::graphics::Color>,
) -> Option<(char, Style)> {
    let progress = progress.clamp(0.0, 1.0);
    let ((ch, style), alpha) = match (old, new) {
        (Some(old), Some(_)) if progress < 0.5 => (old, 1.0 - progress),
        (_, Some(new)) => (new, progress),
        (Some(old), None) => (old, 1.0 - progress),
        (None, None) => return None,
    };
    // not there at all yet, or any more
    (alpha > 0.0).then(|| (ch, faded(style, alpha, background)))
}

/// `style` at `alpha` over the background (1: as it is).
fn faded(style: Style, alpha: f64, background: Option<vortex_view::graphics::Color>) -> Style {
    use crate::ui::diff_view::blend;
    let alpha = alpha as f32;
    let fg = blend(background, style.fg, alpha);
    let bg = style.bg.and_then(|bg| blend(background, Some(bg), alpha));
    if fg.is_some() && (style.bg.is_none() || bg.is_some()) {
        return Style { fg, bg, ..style };
    }
    // no true colors to mix: dimmed, without its own background, while faint
    if alpha < 0.5 {
        return Style {
            bg: None,
            ..style.add_modifier(Modifier::DIM)
        };
    }
    style
}

#[cfg(test)]
mod tests {
    use super::{cross_fade, faded};
    use vortex_view::graphics::{Color, Modifier, Style};

    const BACK: Option<Color> = Some(Color::Rgb(0, 0, 0));

    fn cell(r: u8) -> Option<(char, Style)> {
        Some(('x', Style::default().fg(Color::Rgb(r, r, r))))
    }

    fn fg(shown: Option<(char, Style)>) -> Option<Color> {
        shown.and_then(|(_, style)| style.fg)
    }

    #[test]
    fn the_old_picture_dims_out_as_the_new_one_dims_in() {
        // where only one draws, its brightness follows the fade
        assert_eq!(
            fg(cross_fade(cell(200), None, 0.0, BACK)),
            Some(Color::Rgb(200, 200, 200))
        );
        assert_eq!(
            fg(cross_fade(cell(200), None, 0.25, BACK)),
            Some(Color::Rgb(150, 150, 150))
        );
        assert_eq!(cross_fade(cell(200), None, 1.0, BACK), None);
        assert_eq!(cross_fade(None, cell(200), 0.0, BACK), None);
        assert_eq!(
            fg(cross_fade(None, cell(200), 0.75, BACK)),
            Some(Color::Rgb(150, 150, 150))
        );
        assert_eq!(
            fg(cross_fade(None, cell(200), 1.0, BACK)),
            Some(Color::Rgb(200, 200, 200))
        );
        // where both draw, the brighter: the old one until halfway, then the new one
        let both = |progress| {
            cross_fade(
                Some(('o', Style::default().fg(Color::Rgb(200, 200, 200)))),
                Some(('n', Style::default().fg(Color::Rgb(200, 200, 200)))),
                progress,
                BACK,
            )
            .map(|(ch, _)| ch)
        };
        assert_eq!(both(0.4), Some('o'));
        assert_eq!(both(0.5), Some('n'));
    }

    #[test]
    fn colors_that_dont_mix_go_dim_then_plain() {
        let named = Style::default().fg(Color::Red).bg(Color::Blue);
        let faint = faded(named, 0.3, BACK);
        assert!(faint.add_modifier.contains(Modifier::DIM));
        assert_eq!((faint.fg, faint.bg), (Some(Color::Red), None));
        assert_eq!(faded(named, 0.7, BACK), named);
        // no background color to mix toward: the same
        let rgb = Style::default().fg(Color::Rgb(9, 9, 9));
        assert!(faded(rgb, 0.3, None).add_modifier.contains(Modifier::DIM));
    }
}
