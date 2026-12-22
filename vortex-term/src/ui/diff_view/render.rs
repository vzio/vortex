//! Drawing a diff: the colors of the changes, the cells of a row, the layout of a line's characters, and the key help.

use std::ops::Range;
use std::path::Path;

use tui::buffer::Buffer as Surface;
use vortex_core::syntax::{self, HighlightEvent};
use vortex_core::unicode::width::UnicodeWidthChar;
use vortex_core::{RopeSlice, Syntax};
use vortex_view::graphics::{Color, Modifier, Rect, Style};
use vortex_view::Theme;

use super::{rows::RowKind, DiffView, Side};

/// Syntax highlights each line of `text`, using the language of `path`.
pub(super) fn highlight(
    text: &str,
    lines: &[Range<usize>],
    path: &Path,
    loader: &syntax::Loader,
    theme: &Theme,
) -> Vec<Vec<(Range<usize>, Style)>> {
    let mut result = vec![Vec::new(); lines.len()];
    let slice = RopeSlice::from(text);
    let Some(syntax) = loader
        .language_for_filename(path)
        .or_else(|| loader.language_for_shebang(slice))
        .and_then(|language| Syntax::new(slice, language, loader).ok())
    else {
        return result;
    };

    let mut highlighter = syntax.highlighter(slice, loader, ..);
    let mut stack = Vec::new();
    let len = text.len() as u32;
    let mut pos = 0;
    let mut line = 0;
    while pos < len {
        if pos == highlighter.next_event_offset() {
            let (event, highlights) = highlighter.advance();
            if event == HighlightEvent::Refresh {
                stack.clear();
            }
            stack.extend(highlights);
        }
        let start = pos;
        pos = highlighter.next_event_offset().min(len);
        if pos < start {
            log::error!(
                "diff view: highlighter moved backwards in {}",
                path.display()
            );
            break;
        }
        if pos == start || stack.is_empty() {
            continue;
        }

        let style = stack.iter().fold(Style::default(), |acc, highlight| {
            acc.patch(theme.highlight(*highlight))
        });
        let (start, end) = (start as usize, pos as usize);
        while line + 1 < lines.len() && lines[line + 1].start <= start {
            line += 1;
        }
        let mut current = line;
        while current < lines.len() && lines[current].start < end {
            let range = &lines[current];
            let overlap = start.max(range.start)..end.min(range.end);
            if !overlap.is_empty() {
                result[current].push((
                    overlap.start - range.start..overlap.end - range.start,
                    style,
                ));
            }
            current += 1;
        }
    }
    result
}

/// Mixes `color` over `background`, if both are true colors.
pub(crate) fn blend(background: Option<Color>, color: Option<Color>, alpha: f32) -> Option<Color> {
    match (background?, color?) {
        (Color::Rgb(br, bg, bb), Color::Rgb(r, g, b)) => {
            let mix = |back: u8, front: u8| {
                (back as f32 + (front as f32 - back as f32) * alpha).round() as u8
            };
            Some(Color::Rgb(mix(br, r), mix(bg, g), mix(bb, b)))
        }
        _ => None,
    }
}

pub(super) struct Palette {
    pub(super) background: Style,
    pub(super) text: Style,
    pub(super) line_number: Style,
    pub(super) filler: Style,
    pub(super) separator: Style,
    pub(super) title: Style,
    /// Line, word and sign styles for removed lines (left) and added lines (right).
    pub(super) minus: ChangeStyle,
    pub(super) plus: ChangeStyle,
    /// The same, quieter, for the hunks that are staged.
    pub(super) minus_staged: ChangeStyle,
    pub(super) plus_staged: ChangeStyle,
    /// The marks on the separator next to staged and partly staged hunks.
    pub(super) staged: Style,
    pub(super) partly_staged: Style,
    pub(super) warning: Style,
}

pub(super) struct ChangeStyle {
    pub(super) line: Style,
    pub(super) word: Style,
    pub(super) sign: Style,
}

impl ChangeStyle {
    /// `alpha` is how much of the color of the change the background of a line takes.
    pub(super) fn new(
        theme: &Theme,
        scope: &str,
        background: Option<Color>,
        alpha: f32,
    ) -> ChangeStyle {
        let color = theme.get(scope).fg;
        let sign = Style::default().fg(color.unwrap_or(Color::Reset));
        match (
            blend(background, color, alpha),
            blend(background, color, alpha * 8.0 / 3.0),
        ) {
            (Some(line), Some(word)) => ChangeStyle {
                line: Style::default().bg(line),
                word: Style::default().bg(word),
                sign,
            },
            // without true colors there is nothing to blend: color the text instead
            _ => ChangeStyle {
                line: Style::default(),
                word: sign.add_modifier(Modifier::REVERSED),
                sign,
            },
        }
    }
}

impl Palette {
    pub(super) fn new(theme: &Theme) -> Palette {
        let background = theme.get("ui.background");
        Palette {
            background,
            text: theme.get("ui.text"),
            line_number: theme.get("ui.linenr"),
            filler: theme.get("ui.virtual.whitespace"),
            separator: theme.get("ui.window"),
            title: theme.get("ui.statusline").add_modifier(Modifier::BOLD),
            minus: ChangeStyle::new(theme, "diff.minus", background.bg, 0.15),
            plus: ChangeStyle::new(theme, "diff.plus", background.bg, 0.15),
            minus_staged: ChangeStyle::new(theme, "diff.minus", background.bg, 0.06),
            plus_staged: ChangeStyle::new(theme, "diff.plus", background.bg, 0.06),
            staged: Style::default()
                .fg(theme.get("diff.plus").fg.unwrap_or(Color::Reset))
                .add_modifier(Modifier::BOLD),
            partly_staged: Style::default()
                .fg(theme.get("diff.delta").fg.unwrap_or(Color::Reset))
                .add_modifier(Modifier::BOLD),
            warning: theme.get("warning"),
        }
    }
}
impl DiffView {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_cell(
        &self,
        surface: &mut Surface,
        area: Rect,
        y: u16,
        skip: usize,
        height: u16,
        side: &Side,
        line: Option<usize>,
        kind: RowKind,
        words: &[Range<usize>],
        is_left: bool,
        is_current: bool,
        staged: bool,
        number_width: usize,
        palette: &Palette,
    ) {
        let Some(line) = line else {
            let filler = "╱".repeat(area.width as usize);
            for y in y..y + height {
                surface.set_stringn(area.x, y, &filler, area.width as usize, palette.filler);
            }
            return;
        };

        let change = match (kind, is_left, staged) {
            (RowKind::Equal, _, _) => None,
            (_, true, false) => Some(&palette.minus),
            (_, false, false) => Some(&palette.plus),
            (_, true, true) => Some(&palette.minus_staged),
            (_, false, true) => Some(&palette.plus_staged),
        };
        let line_style = change.map_or(Style::default(), |change| change.line);
        surface.set_style(Rect::new(area.x, y, area.width, height), line_style);

        let sign = match change {
            None => ' ',
            Some(_) if is_left => '-',
            Some(_) => '+',
        };
        let gutter = format!("{:>number_width$} ", line + 1);
        let sign_x = area.x + gutter.len() as u16;
        // the line number and the sign only on the first screen line of a wrapped line
        if skip == 0 {
            surface.set_stringn(
                area.x,
                y,
                &gutter,
                area.width as usize,
                match change {
                    Some(change) if is_current => change.sign.add_modifier(Modifier::BOLD),
                    _ => palette.line_number,
                }
                .patch(line_style),
            );
            if sign_x < area.right() {
                let sign_style = change.map_or(palette.line_number, |change| change.sign);
                surface.set_stringn(
                    sign_x,
                    y,
                    &sign.to_string(),
                    1,
                    sign_style.patch(line_style),
                );
            }
        }

        let text_x = sign_x + 2;
        if text_x >= area.right() {
            return;
        }
        let text_width = (area.right() - text_x) as usize;
        let base = palette.text.patch(line_style);
        let word_style = change.map_or(Style::default(), |change| change.word);
        let highlights = &side.highlights[line];
        let mut next_highlight = 0;
        let (wrap, hscroll) = match self.wrap {
            true => (Some(text_width), 0),
            false => (None, self.hscroll),
        };
        layout(
            side.line(line),
            self.tab_width,
            wrap,
            |byte, symbol, width, row, col| {
                if row >= skip + height as usize || col >= hscroll + text_width {
                    return false;
                }
                // only draw characters that are fully inside the scrolled window
                if row < skip || col < hscroll || col + width > hscroll + text_width {
                    return true;
                }
                while next_highlight < highlights.len() && highlights[next_highlight].0.end <= byte
                {
                    next_highlight += 1;
                }
                let mut style = base;
                if let Some((range, highlight)) = highlights.get(next_highlight) {
                    if range.contains(&byte) {
                        style = style.patch(*highlight);
                    }
                }
                if words.iter().any(|range| range.contains(&byte)) {
                    style = style.patch(word_style);
                }
                let x = text_x + (col - hscroll) as u16;
                surface.set_stringn(x, y + (row - skip) as u16, symbol, width, style);
                true
            },
        );
    }
}

/// Lays out the characters of `line` on screen, wrapping at `wrap` columns if set, and calls
/// `draw` with the byte offset of each one, what to draw (tabs become spaces), its width and its
/// screen line and column from the start of the line, until it returns `false`. Returns the screen
/// lines taken and the width of the last one.
pub(super) fn layout(
    line: &str,
    tab_width: usize,
    wrap: Option<usize>,
    mut draw: impl FnMut(usize, &str, usize, usize, usize) -> bool,
) -> (usize, usize) {
    let mut row = 0;
    let mut col = 0;
    let mut buf = [0; 4];
    let mut tab = String::new();
    for (byte, c) in line.char_indices() {
        let width = |col: usize| match c {
            '\t' => tab_width - col % tab_width,
            c => c.width().unwrap_or(0),
        };
        let mut char_width = width(col);
        if char_width == 0 {
            continue;
        }
        if let Some(wrap) = wrap {
            if col > 0 && col + char_width > wrap {
                row += 1;
                col = 0;
                char_width = width(0);
            }
            if c == '\t' {
                char_width = char_width.min(wrap);
            }
        }
        let symbol = if c == '\t' {
            tab.clear();
            tab.extend(std::iter::repeat_n(' ', char_width));
            tab.as_str()
        } else {
            c.encode_utf8(&mut buf)
        };
        if !draw(byte, symbol, char_width, row, col) {
            break;
        }
        col += char_width;
    }
    (row + 1, col)
}

/// The keys of the diff, for the key help overlay (`?`).
pub(super) fn key_help() -> crate::ui::keyhelp::KeyHelp {
    crate::ui::keyhelp::KeyHelp::new(
        "Diff",
        &[
            (
                "hunks",
                vec![
                    ("n N, ]c [c", "next, previous hunk (or file)"),
                    ("s u r", "stage, unstage, revert the hunk"),
                    ("S U R", "stage, unstage, revert the file"),
                    ("Enter", "open the file at the hunk"),
                    ("< >", "the file as it was before, after"),
                    ("y", "yank the hunk's file:lines"),
                ],
            ),
            (
                "scroll",
                vec![
                    ("j k, C-d C-u, C-f C-b", "scroll"),
                    ("gg ge, G", "top, bottom"),
                    ("h l, 0", "sideways, back to the start"),
                    ("gh gl", "all the way to the start, end"),
                    ("w", "wrap long lines"),
                ],
            ),
            (
                "view",
                vec![
                    ("t", "side by side or stacked"),
                    ("q Esc", "close, back to the list"),
                    ("ga", "close, kept in the window's history"),
                    ("?", "these keys"),
                ],
            ),
        ],
    )
}
