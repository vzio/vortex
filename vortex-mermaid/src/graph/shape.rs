//! What a box looks like, what stands beside it, and the ends of lines.

use super::{layered::Room, Fit, Node};
use crate::canvas::{Canvas, Corners, Point, Rect, Stroke, DOWN, LEFT, RIGHT, UP};
use crate::text::{self, wrap_all};
use crate::{Charset, Ink};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    #[default]
    Rect,
    Round,
    Stadium,
    Circle,
    DoubleCircle,
    Subroutine,
    Cylinder,
    Diamond,
    Hexagon,
    /// `>text]`.
    Flag,
    LeanRight,
    LeanLeft,
    /// `[/text\]`, `[\text/]`.
    Trapezoid,
    TrapezoidDown,
    /// Text without a box.
    Text,
    /// A fork or a join: a bar across the flow.
    Bar,
    /// A note, dotted.
    Note,
}

impl Shape {
    fn corners(self) -> Corners {
        match self {
            Self::Round | Self::Stadium | Self::Circle | Self::DoubleCircle | Self::Cylinder => {
                Corners::Round
            }
            Self::Diamond | Self::Hexagon => Corners::Cut,
            _ => Corners::Square,
        }
    }

    /// What its sides are instead of a line.
    fn sides(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Self::Stadium | Self::Circle => ("(", ")"),
            Self::DoubleCircle => ("((", "))"),
            Self::Hexagon => ("{", "}"),
            Self::Flag => ("}", ""),
            Self::LeanRight => ("/", "/"),
            Self::LeanLeft => ("\\", "\\"),
            Self::Trapezoid => ("/", "\\"),
            Self::TrapezoidDown => ("\\", "/"),
            _ => return None,
        })
    }
}

/// The end of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord, Hash)]
pub enum Tip {
    #[default]
    None,
    Arrow,
    Circle,
    Cross,
    /// Inheritance.
    Triangle,
    /// Composition.
    Diamond,
    Lollipop,
    /// The ends of entities' relations.
    One,
    ZeroOne,
    Many,
    ZeroMany,
}

impl Tip {
    pub fn room(self, sideways: bool) -> Room {
        let (along, wide) = match self {
            Self::None => (0, false),
            Self::Arrow | Self::Circle | Self::Cross | Self::Diamond => (1, false),
            Self::Lollipop if sideways => (2, false),
            Self::Lollipop => (1, false),
            Self::Triangle if sideways => (2, false),
            Self::Triangle => (1, true),
            Self::One | Self::ZeroOne | Self::Many | Self::ZeroMany => (2, !sideways),
        };
        Room { along, wide }
    }

    /// Draws the tip of a line whose last cell is `at`, towards the box in the direction `to`.
    pub fn draw(self, canvas: &mut Canvas, (x, y): Point, to: u8, charset: Charset) {
        let ascii = charset == Charset::Ascii;
        let ink = Ink::Arrow;
        let one = match (self, to) {
            (Self::None, _) => return,
            (Self::Arrow, UP) => "^",
            (Self::Arrow, DOWN) => "v",
            (Self::Arrow, LEFT) => "<",
            (Self::Arrow, _) => ">",
            (Self::Circle, _) => "o",
            (Self::Cross, _) => "x",
            (Self::Diamond, _) => "*",
            (Self::Lollipop, UP | DOWN) => "O",
            _ => "",
        };
        if !one.is_empty() {
            canvas.text((x, y), one, ink);
            return;
        }
        if matches!(to, LEFT | RIGHT) {
            let bar = if ascii { "|" } else { "│" };
            // from the box out
            let parts = match (self, to) {
                (Self::Triangle, LEFT) => ["<", "|"],
                (Self::Triangle, _) => [">", "|"],
                (Self::Lollipop, LEFT) => ["(", ")"],
                (Self::Lollipop, _) => [")", "("],
                (Self::One, _) => [bar, bar],
                (Self::ZeroOne, _) => [bar, "o"],
                (Self::Many, LEFT) => ["}", bar],
                (Self::Many, _) => ["{", bar],
                (_, LEFT) => ["}", "o"],
                (..) => ["{", "o"],
            };
            let out = if to == LEFT { 1 } else { -1 };
            canvas.text((x, y), parts[0], ink);
            canvas.text((x + out, y), parts[1], ink);
            return;
        }
        let bar = if ascii { "-+-" } else { "─┼─" };
        let foot = match (to == UP, ascii) {
            (true, false) => "\\│/",
            (true, true) => "\\|/",
            (false, false) => "/│\\",
            (false, true) => "/|\\",
        };
        let out = if to == UP { 1 } else { -1 };
        match self {
            Self::Triangle => {
                canvas.text((x - 1, y), if to == UP { "/_\\" } else { "\\_/" }, ink);
            }
            _ => {
                let near = match self {
                    Self::Many | Self::ZeroMany => foot,
                    _ => bar,
                };
                canvas.text((x - 1, y), near, ink);
                match self {
                    Self::ZeroOne | Self::ZeroMany => canvas.text((x, y + out), "o", ink),
                    _ => canvas.text((x - 1, y + out), bar, ink),
                };
            }
        }
    }
}

/// A line from a node to itself: its stroke, tips and label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loop {
    pub stroke: Stroke,
    pub tips: [Tip; 2],
    pub label: Vec<String>,
}

/// A box measured: its text wrapped, its size, and the room of what stands beside it.
#[derive(Debug, Clone, Default)]
pub struct Measured {
    /// The whole room.
    pub w: i32,
    pub h: i32,
    /// The box in it.
    pub body: Rect,
    shape: Shape,
    sections: Vec<(Vec<String>, bool)>,
    notes: Vec<Vec<String>>,
    loops: Vec<Loop>,
    /// Notes and loops are below the box, not to its right.
    below: bool,
}

const LOOP_ROWS: i32 = 3;

impl Measured {
    pub fn node(node: &Node, loops: Vec<Loop>, fit: Fit, sideways: bool) -> Self {
        let mut sections: Vec<(Vec<String>, bool)> = Vec::new();
        for section in &node.sections {
            let mut lines = Vec::new();
            for line in &section.lines {
                if !section.left {
                    lines.extend(text::wrap(line, fit.text));
                    continue;
                }
                // what a member goes on with is set in
                let room = fit.text.max(16) + 8;
                let mut parts = text::wrap(line, room).into_iter();
                lines.extend(parts.next());
                let rest = parts.collect::<Vec<_>>().join(" ");
                if !rest.is_empty() {
                    let more = text::wrap(&rest, room - 2);
                    lines.extend(more.into_iter().map(|line| format!("  {line}")));
                }
            }
            sections.push((lines, section.left));
        }
        let shape = node.shape;
        let inner = sections
            .iter()
            .map(|(lines, _)| text::widest(lines))
            .max()
            .unwrap_or(0) as i32;
        let rows: i32 = sections
            .iter()
            .map(|(lines, _)| lines.len().max(1) as i32)
            .sum::<i32>()
            + (sections.len() as i32 - 1).max(0);
        let (mut w, mut h) = match shape {
            Shape::Text => (inner.max(1), rows.max(1)),
            Shape::Bar if sideways => (1, 3),
            Shape::Bar => (7, 1),
            _ => {
                let side = shape.sides().map_or(1, |(left, _)| left.len() as i32);
                let side = side + i32::from(shape == Shape::Subroutine);
                let lid = i32::from(shape == Shape::Cylinder);
                (inner + 2 + 2 * side, rows.max(1) + 2 + lid)
            }
        };
        if !sideways && !loops.is_empty() {
            h = h.max(LOOP_ROWS * loops.len() as i32 + 2);
        }
        if sideways && !loops.is_empty() {
            w = w.max(6 * loops.len() as i32 + 1);
        }
        let mut measured = Self {
            w,
            h,
            body: Rect::new(0, 0, w, h),
            shape,
            sections,
            notes: node
                .notes
                .iter()
                .map(|note| wrap_all(note, fit.text))
                .collect(),
            loops,
            below: sideways,
        };
        measured.add_beside(fit);
        measured
    }

    /// The room of a group's frame with its notes.
    pub fn frame(w: i32, h: i32, notes: &[Vec<String>], fit: Fit, sideways: bool) -> Self {
        let mut measured = Self {
            w,
            h,
            body: Rect::new(0, 0, w, h),
            notes: notes.iter().map(|note| wrap_all(note, fit.text)).collect(),
            below: sideways,
            ..Self::default()
        };
        measured.add_beside(fit);
        measured
    }

    fn add_beside(&mut self, fit: Fit) {
        for one in &mut self.loops {
            one.label = wrap_all(&one.label, fit.label);
        }
        let label = self
            .loops
            .iter()
            .map(|one| text::widest(&one.label) as i32)
            .max();
        if self.below {
            // each loop is under the box, its label under it
            if let Some(label) = label {
                self.w = self
                    .w
                    .max(
                        self.loops
                            .iter()
                            .map(|one| 2.max(text::widest(&one.label) as i32) + 5)
                            .sum::<i32>(),
                    )
                    .max(label);
                self.h += 2 + self
                    .loops
                    .iter()
                    .map(|one| one.label.len() as i32)
                    .max()
                    .unwrap_or(0);
            }
            for note in &self.notes {
                self.w = self.w.max(text::widest(note) as i32 + 4);
                self.h += note.len() as i32 + 3;
            }
        } else {
            if let Some(label) = label {
                self.w += 3 + if label > 0 { label + 1 } else { 0 };
                let rows = self
                    .loops
                    .iter()
                    .map(|one| one.label.len() as i32)
                    .max()
                    .unwrap_or(0);
                // (labels of more rows than a loop has reach down)
                self.h = self
                    .h
                    .max(1 + LOOP_ROWS * self.loops.len() as i32 + (rows - 1).max(0));
            }
            if !self.notes.is_empty() {
                let widest = self
                    .notes
                    .iter()
                    .map(|note| text::widest(note) as i32)
                    .max();
                self.w += 3 + widest.unwrap_or(0) + 4;
                let rows: i32 = self.notes.iter().map(|note| note.len() as i32 + 2).sum();
                self.h = self.h.max(rows);
            }
        }
    }

    /// Where lines may leave the body across the flow, corners left out.
    pub fn ports(&self, sideways: bool) -> (i32, i32) {
        let body = &self.body;
        let corner = i32::from(!matches!(self.shape, Shape::Text | Shape::Bar));
        if sideways {
            // (nothing meets the lid of a cylinder)
            let lid = i32::from(self.shape == Shape::Cylinder);
            (body.y + corner + lid, body.bottom() - corner)
        } else {
            (body.x + corner, body.right() - corner)
        }
    }

    /// Whether a line that leaves the box joins its outline.
    pub fn joins(&self) -> bool {
        !matches!(self.shape, Shape::Text | Shape::Bar)
    }

    /// Draws the node at `(x, y)`, its box wider or higher by `grown`.
    pub fn draw(
        &self,
        canvas: &mut Canvas,
        (x, y): Point,
        grown: i32,
        nets: &mut u32,
        charset: Charset,
    ) {
        let mut body = self.body.shifted(x, y);
        if self.below {
            body.h += grown;
        } else {
            body.w += grown;
        }
        *nets += 1;
        let net = *nets;
        match self.shape {
            Shape::Text => {}
            Shape::Bar => {
                if self.below {
                    canvas.line(
                        (body.x, body.y),
                        (body.x, body.bottom() - 1),
                        net,
                        Stroke::Heavy,
                    );
                } else {
                    canvas.line(
                        (body.x, body.y),
                        (body.right() - 1, body.y),
                        net,
                        Stroke::Heavy,
                    );
                }
                self.draw_beside(canvas, body, (x, y), nets, charset);
                return;
            }
            shape => {
                let stroke = if shape == Shape::Note {
                    Stroke::Dotted
                } else {
                    Stroke::Light
                };
                canvas.rect(body, shape.corners(), net, stroke);
                if let Some((left, right)) = shape.sides() {
                    for row in body.y + 1..body.bottom() - 1 {
                        canvas.text((body.x, row), left, Ink::Line);
                        canvas.text((body.right() - right.len() as i32, row), right, Ink::Line);
                    }
                }
                if shape == Shape::Subroutine {
                    for x in [body.x + 1, body.right() - 2] {
                        canvas.line((x, body.y), (x, body.bottom() - 1), net, stroke);
                    }
                }
                if shape == Shape::Cylinder {
                    let row = body.y + 1;
                    canvas.line((body.x, row), (body.right() - 1, row), net, stroke);
                }
            }
        }
        // the text, in the middle of the rows there are
        let rows: i32 = self
            .sections
            .iter()
            .map(|(lines, _)| lines.len().max(1) as i32)
            .sum::<i32>()
            + (self.sections.len() as i32 - 1).max(0);
        let edge = i32::from(self.shape != Shape::Text);
        let lid = i32::from(self.shape == Shape::Cylinder);
        let room = body.h - 2 * edge - lid;
        let mut row = body.y + edge + lid + (room - rows).max(0) / 2;
        for (nth, (lines, left)) in self.sections.iter().enumerate() {
            if nth > 0 {
                canvas.line((body.x, row), (body.right() - 1, row), net, Stroke::Light);
                row += 1;
            }
            for line in lines {
                let x = if *left {
                    body.x + 2
                } else {
                    body.x + (body.w - text::width(line) as i32) / 2
                };
                canvas.text((x, row), line, Ink::Text);
                row += 1;
            }
            row += i32::from(lines.is_empty());
        }
        self.draw_beside(canvas, body, (x, y), nets, charset);
    }

    /// Draws the notes and the loops of the box `body`, whose room starts at `(x, y)`.
    pub fn draw_beside(
        &self,
        canvas: &mut Canvas,
        body: Rect,
        (x, y): Point,
        nets: &mut u32,
        charset: Charset,
    ) {
        let mut right = body.right();
        let mut bottom = body.bottom();
        let label = self
            .loops
            .iter()
            .map(|one| text::widest(&one.label) as i32)
            .max();
        let mut column = x + 2;
        for (nth, one) in self.loops.iter().enumerate() {
            *nets += 1;
            let net = *nets;
            if self.below {
                let widest = text::widest(&one.label) as i32;
                let (from, to) = (column + 2, column);
                canvas.line((from, bottom), (from, bottom + 1), net, one.stroke);
                canvas.line((to, bottom + 1), (from, bottom + 1), net, one.stroke);
                canvas.line((to, bottom), (to, bottom + 1), net, one.stroke);
                for (at, tip) in [(from, one.tips[0]), (to, one.tips[1])] {
                    match tip {
                        Tip::None => canvas.join((at, bottom), UP, net, one.stroke),
                        tip => simple(tip).draw(canvas, (at, bottom), UP, charset),
                    }
                }
                for (row, line) in one.label.iter().enumerate() {
                    canvas.text((column, bottom + 2 + row as i32), line, Ink::Text);
                }
                column += 5 + widest.max(2);
            } else {
                let row = body.y + 1 + LOOP_ROWS * nth as i32;
                canvas.line((right, row), (right + 2, row), net, one.stroke);
                canvas.line((right + 2, row), (right + 2, row + 2), net, one.stroke);
                canvas.line((right, row + 2), (right + 2, row + 2), net, one.stroke);
                for (at, tip) in [(row, one.tips[0]), (row + 2, one.tips[1])] {
                    match tip {
                        Tip::None => canvas.join((right, at), LEFT, net, one.stroke),
                        tip => simple(tip).draw(canvas, (right, at), LEFT, charset),
                    }
                }
                let first = row + if one.label.len() > 1 { 0 } else { 1 };
                for (at, line) in one.label.iter().enumerate() {
                    canvas.text((right + 4, first + at as i32), line, Ink::Text);
                }
            }
        }
        if let Some(label) = label {
            if self.below {
                bottom += 2 + self
                    .loops
                    .iter()
                    .map(|one| one.label.len() as i32)
                    .max()
                    .unwrap_or(0);
            } else {
                right += 3 + if label > 0 { label + 1 } else { 0 };
            }
        }
        let mut row = y;
        for note in &self.notes {
            let size = (text::widest(note) as i32 + 4, note.len() as i32 + 2);
            *nets += 2;
            let net = *nets;
            let rect = if self.below {
                canvas.line((x + 2, bottom), (x + 2, bottom), net - 1, Stroke::Dotted);
                canvas.join((x + 2, bottom), UP | DOWN, net - 1, Stroke::Dotted);
                bottom += 1 + size.1;
                Rect::new(x, bottom - size.1, size.0, size.1)
            } else {
                let at = (row + 1).min(body.bottom() - 1);
                // (one that starts below the box is under the note before it)
                if at >= row {
                    canvas.line((right, at), (right + 2, at), net - 1, Stroke::Dotted);
                    canvas.join((right, at), LEFT, net - 1, Stroke::Dotted);
                    canvas.join((right + 2, at), RIGHT, net - 1, Stroke::Dotted);
                }
                row += size.1;
                Rect::new(right + 3, row - size.1, size.0, size.1)
            };
            canvas.rect(rect, Corners::Square, net, Stroke::Dotted);
            for (nth, line) in note.iter().enumerate() {
                canvas.text((rect.x + 2, rect.y + 1 + nth as i32), line, Ink::Text);
            }
        }
    }
}

/// A tip of one cell, for a loop.
fn simple(tip: Tip) -> Tip {
    match tip {
        Tip::Triangle => Tip::Arrow,
        Tip::One | Tip::ZeroOne => Tip::Circle,
        Tip::Many | Tip::ZeroMany => Tip::Arrow,
        tip => tip,
    }
}
