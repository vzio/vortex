//! The cells of a drawing: lines that join, turn and cross, text over them, and the characters
//! of both sets.
//!
//! Every line belongs to a **net**: the lines that are one line to the reader (the branches from
//! one box, a frame). In a cell where two lines of one net meet, they join (`├`, `┼`). Where two
//! nets meet, they only pass: the one going down is drawn whole and the one going across is
//! interrupted (`─│─`), so that a crossing never looks like a junction.

use unicode_segmentation::UnicodeSegmentation;

use crate::{text, Charset, Drawing, Error, Ink};

/// A line's strokes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, PartialOrd, Ord)]
pub enum Stroke {
    #[default]
    Light,
    Heavy,
    Dotted,
    /// Takes its room and isn't drawn (`~~~`).
    Hidden,
}

/// Directions out of a cell, as bits.
pub const UP: u8 = 1;
pub const RIGHT: u8 = 2;
pub const DOWN: u8 = 4;
pub const LEFT: u8 = 8;

/// The corners of a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Corners {
    #[default]
    Square,
    Round,
    /// `/` and `\`.
    Cut,
}

/// A place: the column, the row.
pub type Point = (i32, i32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub fn shifted(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Cell {
    /// The nets of the lines going across and down; 0 for none.
    across: u32,
    down: u32,
    bits: u8,
    across_stroke: Stroke,
    down_stroke: Stroke,
    round: bool,
    /// The text: 0 for none, [`CONTINUED`], a character, or with [`LONG`] an index into `long`.
    text: u32,
    ink: Ink,
}

const CONTINUED: u32 = u32::MAX;
const LONG: u32 = 1 << 31;

/// The most cells a drawing may have.
const LARGEST: i64 = 3_000_000;

pub struct Canvas {
    width: usize,
    height: usize,
    cells: Vec<Cell>,
    /// Graphemes of more than a character.
    long: Vec<String>,
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Result<Self, Error> {
        if i64::from(width.max(0)) * i64::from(height.max(0)) > LARGEST {
            return Err(Error::whole("the diagram is too large to draw"));
        }
        let (width, height) = (width.max(0) as usize, height.max(0) as usize);
        Ok(Self {
            width,
            height,
            cells: vec![Cell::default(); width * height],
            long: Vec::new(),
        })
    }

    fn at(&mut self, x: i32, y: i32) -> Option<&mut Cell> {
        debug_assert!(
            x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height,
            "outside the drawing: {x},{y} of {}x{}",
            self.width,
            self.height
        );
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return None;
        }
        self.cells.get_mut(y as usize * self.width + x as usize)
    }

    /// Adds the half lines `bits` to a cell, as part of `net`.
    pub fn join(&mut self, (x, y): Point, bits: u8, net: u32, stroke: Stroke) {
        let Some(cell) = self.at(x, y) else { return };
        cell.bits |= bits;
        if bits & (LEFT | RIGHT) != 0 {
            cell.across = net;
            cell.across_stroke = stroke;
        }
        if bits & (UP | DOWN) != 0 {
            cell.down = net;
            cell.down_stroke = stroke;
        }
    }

    /// Lets a line that ends beside the outline of a box join it: as part of the outline.
    pub fn tee(&mut self, (x, y): Point, bits: u8) {
        let Some(cell) = self.at(x, y) else { return };
        let across = bits & (LEFT | RIGHT) != 0;
        if (across && cell.down != 0) || (!across && cell.across != 0) {
            let net = if across { cell.down } else { cell.across };
            let stroke = if across {
                cell.down_stroke
            } else {
                cell.across_stroke
            };
            self.join((x, y), bits, net, stroke);
        }
    }

    /// Draws a straight line between the middles of two cells.
    pub fn line(&mut self, from: Point, to: Point, net: u32, stroke: Stroke) {
        let ((x0, y0), (x1, y1)) = (from.min(to), from.max(to));
        debug_assert!(x0 == x1 || y0 == y1, "a line is straight");
        for x in x0..x1 {
            self.join((x, y0), RIGHT, net, stroke);
            self.join((x + 1, y0), LEFT, net, stroke);
        }
        if x0 == x1 {
            for y in y0..y1 {
                self.join((x0, y), DOWN, net, stroke);
                self.join((x0, y + 1), UP, net, stroke);
            }
        }
    }

    /// Draws the outline of `rect`.
    pub fn rect(&mut self, rect: Rect, corners: Corners, net: u32, stroke: Stroke) {
        let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right() - 1, rect.bottom() - 1);
        self.line((x0, y0), (x1, y0), net, stroke);
        self.line((x0, y1), (x1, y1), net, stroke);
        self.line((x0, y0), (x0, y1), net, stroke);
        self.line((x1, y0), (x1, y1), net, stroke);
        for (at, slash) in [
            ((x0, y0), "/"),
            ((x1, y0), "\\"),
            ((x0, y1), "\\"),
            ((x1, y1), "/"),
        ] {
            match corners {
                Corners::Square => {}
                Corners::Round => {
                    if let Some(cell) = self.at(at.0, at.1) {
                        cell.round = true;
                    }
                }
                Corners::Cut => {
                    self.text(at, slash, Ink::Line);
                }
            }
        }
    }

    /// Writes `text`, over the lines there. Returns the cells it takes.
    pub fn text(&mut self, (x, y): Point, text: &str, ink: Ink) -> i32 {
        let mut at = x;
        for grapheme in text.graphemes(true) {
            let wide = text::width(grapheme) as i32;
            if wide == 0 {
                continue;
            }
            let mut chars = grapheme.chars();
            let first = chars.next().map_or(0, |c| c as u32);
            let code = if chars.next().is_none() {
                first
            } else {
                self.long.push(grapheme.to_string());
                LONG | (self.long.len() - 1) as u32
            };
            for part in 0..wide {
                if let Some(cell) = self.at(at + part, y) {
                    cell.text = if part == 0 { code } else { CONTINUED };
                    cell.ink = ink;
                }
            }
            at += wide;
        }
        at - x
    }

    /// Whether a line or text is in the cell.
    pub fn is_blank(&self, (x, y): Point) -> bool {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return true;
        }
        let cell = &self.cells[y as usize * self.width + x as usize];
        cell.text == 0 && cell.bits == 0
    }

    /// The drawing in the characters of `charset`.
    pub fn finish(self, charset: Charset) -> Drawing {
        let mut rows = Vec::with_capacity(self.height);
        let mut widest = 0;
        for cells in self.cells.chunks(self.width.max(1)) {
            let used = cells
                .iter()
                .rposition(|cell| cell.text != 0 || cell.shown())
                .map_or(0, |at| at + 1);
            widest = widest.max(used);
            let mut runs: Vec<(String, Ink)> = Vec::new();
            for cell in &cells[..used] {
                if cell.text == CONTINUED {
                    continue;
                }
                let ink = if cell.text == 0 && cell.shown() {
                    Ink::Line
                } else {
                    cell.ink
                };
                if runs.last().is_none_or(|(_, last)| *last != ink) {
                    runs.push((String::new(), ink));
                }
                let run = &mut runs.last_mut().expect("just pushed").0;
                match cell.text {
                    0 => run.push(cell.glyph(charset)),
                    text if text & LONG != 0 => run.push_str(&self.long[(text ^ LONG) as usize]),
                    text => run.push(char::from_u32(text).unwrap_or(' ')),
                }
            }
            rows.push(runs);
        }
        while rows.last().is_some_and(Vec::is_empty) {
            rows.pop();
        }
        Drawing {
            width: widest,
            rows,
        }
    }
}

impl Cell {
    fn shown(&self) -> bool {
        (self.across != 0 && self.across_stroke != Stroke::Hidden)
            || (self.down != 0 && self.down_stroke != Stroke::Hidden)
    }

    fn glyph(&self, charset: Charset) -> char {
        let across = self.across != 0 && self.across_stroke != Stroke::Hidden;
        let down = self.down != 0 && self.down_stroke != Stroke::Hidden;
        match (across, down) {
            (false, false) => ' ',
            // two nets only pass each other: the one going down is whole
            (true, true) if self.across != self.down => {
                glyph(UP | DOWN, self.down_stroke, false, charset)
            }
            (true, true) => {
                // the heavier stroke where a line meets a frame of its own net
                glyph(self.bits, self.down_stroke, self.round, charset)
            }
            (true, false) => glyph(
                self.bits & (LEFT | RIGHT),
                self.across_stroke,
                false,
                charset,
            ),
            (false, true) => glyph(self.bits & (UP | DOWN), self.down_stroke, false, charset),
        }
    }
}

/// The character of a line through a cell with `bits`.
fn glyph(bits: u8, stroke: Stroke, round: bool, charset: Charset) -> char {
    const LIGHT: [char; 16] = [
        ' ', '│', '─', '└', '│', '│', '┌', '├', '─', '┘', '─', '┴', '┐', '┤', '┬', '┼',
    ];
    const HEAVY: [char; 16] = [
        ' ', '┃', '━', '┗', '┃', '┃', '┏', '┣', '━', '┛', '━', '┻', '┓', '┫', '┳', '╋',
    ];
    let bits = bits & 15;
    let across = bits & (UP | DOWN) == 0;
    let straight = across || bits & (LEFT | RIGHT) == 0;
    if charset == Charset::Ascii {
        return match (stroke, straight, across) {
            _ if bits == 0 => ' ',
            (Stroke::Dotted, true, true) => '.',
            (Stroke::Dotted, true, false) => ':',
            (Stroke::Heavy, true, true) => '=',
            (Stroke::Heavy, true, false) => '#',
            (_, true, true) => '-',
            (_, true, false) => '|',
            _ if round && bits & UP == 0 => '.',
            _ if round && bits & DOWN == 0 => '\'',
            _ => '+',
        };
    }
    if round {
        match bits {
            3 => return '╰',
            6 => return '╭',
            9 => return '╯',
            12 => return '╮',
            _ => {}
        }
    }
    match stroke {
        Stroke::Heavy => HEAVY[bits as usize],
        Stroke::Dotted if straight && bits != 0 => {
            if across {
                '┄'
            } else {
                '┆'
            }
        }
        _ => LIGHT[bits as usize],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nets_join_and_others_pass() {
        let mut canvas = Canvas::new(7, 3).unwrap();
        canvas.line((0, 1), (6, 1), 1, Stroke::Light);
        canvas.line((2, 0), (2, 2), 2, Stroke::Light);
        canvas.line((4, 1), (4, 2), 1, Stroke::Light);
        assert_eq!(
            canvas.finish(Charset::Boxes).to_text(),
            "  │\n──│─┬──\n  │ │\n"
        );
    }

    #[test]
    fn wide_text_takes_two_cells_and_covers_lines() {
        let mut canvas = Canvas::new(6, 1).unwrap();
        canvas.line((0, 0), (5, 0), 1, Stroke::Dotted);
        assert_eq!(canvas.text((1, 0), "数据", Ink::Text), 4);
        let drawing = canvas.finish(Charset::Ascii);
        assert_eq!(drawing.to_text(), ".数据.\n");
        assert_eq!(drawing.width, 6);
    }
}
