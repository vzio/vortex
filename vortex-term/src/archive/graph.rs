//! The commit graph's pane: a window of rows of [`vortex_codex_layout::commits`], drawn.

use tui::buffer::Buffer as Surface;
use vortex_codex::archive::Age;
use vortex_codex_layout::commits::marks;
use vortex_view::graphics::{Modifier, Rect, Style};
use vortex_view::Theme;

use super::session::Past;

/// The narrowest a pane says the commits' subjects in: below, it is a strip of lines.
const SUBJECTS: u16 = 24;
/// The widest pane, and the widest strip.
const WIDEST: u16 = 60;
const STRIP: u16 = 8;
/// The least the map keeps beside the subjects, and beside the strip.
const MAP: u16 = 48;
const MAP_ALONE: u16 = 30;

/// How wide the pane is in a screen `width` wide: none, a strip, or with subjects.
pub fn width(width: u16) -> u16 {
    let wide = (width * 2 / 5).min(width.saturating_sub(MAP)).min(WIDEST);
    match wide {
        _ if wide >= SUBJECTS => wide,
        _ if width >= MAP_ALONE + STRIP => STRIP,
        _ => 0,
    }
}

/// Draws the rows from `top` on, `at` the one of the cursor, or of the play.
pub fn draw(
    past: &Past,
    top: u32,
    at: Option<Age>,
    focused: bool,
    theme: &Theme,
    area: Rect,
    surface: &mut Surface,
) {
    let commits = &past.commits;
    let (text, dim) = (theme.get("ui.text"), theme.get("ui.text.inactive"));
    let rows = top..(top + u32::from(area.height)).min(commits.len() as u32);
    let drawn: Vec<_> = rows
        .map(|row| {
            let age = commits.turned(row);
            (age, marks(commits.row(age)))
        })
        .collect();
    // the subjects are in one column, past the lines of the rows in sight
    let strip = area.width < SUBJECTS;
    let most = if strip { area.width } else { area.width / 2 };
    let widest = drawn.iter().map(|(_, marks)| marks.len()).max();
    let lines = (widest.unwrap_or(0) as u16).min(most);
    for (y, (age, marks)) in (area.y..).zip(drawn) {
        let selected = at == Some(age);
        let main = commits.on_main(age);
        for (x, mark) in (area.x..area.x + lines).zip(&marks) {
            let style = match mark.lane {
                Some(0) => text,
                Some(lane) => theme.codex_tint(lane as usize - 1),
                None => continue,
            };
            let style = match mark.commit {
                true => style.add_modifier(Modifier::BOLD),
                false => style,
            };
            surface[(x, y)].set_char(mark.ch).set_style(style);
        }
        // a commit on a line farther out than there is room for stands at the edge
        let own = marks.iter().position(|mark| mark.commit).unwrap_or(0) as u16;
        if own >= lines && lines > 0 {
            let edge = &mut surface[(area.x + lines - 1, y)];
            edge.set_char(marks[own as usize].ch).set_style(dim);
        }
        if !strip {
            let mut x = area.x + lines + 1;
            let end = area.x + area.width;
            let bold = match selected {
                true => Style::default().add_modifier(Modifier::BOLD),
                false => Style::default(),
            };
            let hash = past.short_hex(age);
            surface.set_stringn(x, y, &hash, end.saturating_sub(x) as usize, dim.patch(bold));
            x += hash.len() as u16 + 1;
            let style = if main { text } else { dim }.patch(bold);
            let room = end.saturating_sub(x) as usize;
            surface.set_stringn(x, y, commits.summary(age), room, style);
        }
        if selected {
            let row = Rect::new(area.x, y, area.width, 1);
            let style = match focused {
                true => theme.codex_cursor(),
                false => Style::default().add_modifier(Modifier::BOLD),
            };
            surface.set_style(row, style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::width;

    #[test]
    fn the_graph_gives_way_before_the_map() {
        let widths = [200, 150, 100, 80, 72, 71, 40, 38, 37, 20].map(|all| (all, width(all)));
        assert_eq!(
            widths,
            [
                (200, 60),
                (150, 60),
                (100, 40),
                (80, 32),
                (72, 24),
                (71, 8),
                (40, 8),
                (38, 8),
                (37, 0),
                (20, 0),
            ]
        );
    }
}
