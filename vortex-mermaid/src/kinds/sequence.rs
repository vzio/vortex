//! Sequence diagrams: participants side by side, their lifelines, and what happens downwards.
//!
//! First the columns: how far each lifeline must be from the next for the names, messages, notes
//! and frames between them. Then the rows, in one pass down the diagram, as things to draw. Last
//! the drawing, the lifelines under everything else.

mod parse;

use parse::{Beside, Head, Item, Message, Participant, Sequence};

use crate::canvas::{Canvas, Corners, Rect, DOWN, LEFT, RIGHT, UP};
use crate::graph::{Stroke, Tip};
use crate::source::Source;
use crate::text::{self, wrap_all};
use crate::{Charset, Drawing, Error, Ink, Options};

/// Where names and texts wrap, from the widest.
const FITS: [(usize, usize); 7] = [
    (36, 60),
    (30, 44),
    (24, 34),
    (18, 26),
    (14, 20),
    (12, 15),
    (9, 11),
];
/// The fit of a diagram that is too wide in any.
const SCROLLS: (usize, usize) = (18, 24);

/// The widest line of a text that has all the room it wants.
const WIDEST: usize = 60;

/// Words up to this long aren't broken.
const WORD: usize = 16;

/// More than this is no picture any more.
const MOST: usize = 4000;

/// A diagram with more rows than this has its names at the bottom too.
const REPEATED: i32 = 36;

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    let sequence = parse::parse(source)?;
    if sequence.participants.is_empty() {
        return Err(Error::whole("an empty diagram"));
    }
    if sequence.items.len() > MOST || sequence.participants.len() > MOST / 10 {
        return Err(Error::whole(format!(
            "too large to draw: {} participants, {} messages and blocks",
            sequence.participants.len(),
            sequence.items.len()
        )));
    }
    for (name, text) in FITS {
        let plan = Plan::new(&sequence, name, text);
        if plan.width <= options.width as i32 {
            return plan.paint(options);
        }
        if plan.width > (options.width as i32).saturating_mul(6) {
            break;
        }
    }
    Plan::new(&sequence, SCROLLS.0, SCROLLS.1).paint(options)
}

/// A block and what it covers.
#[derive(Debug, Clone, Default)]
struct Block {
    /// The columns of its sides.
    left: i32,
    right: i32,
    hidden: bool,
}

/// How far to the left and the right what belongs to each participant reaches.
struct Reach(Vec<(i32, i32)>);

impl Reach {
    fn new(plan: &Plan) -> Self {
        let names = plan.x.iter().enumerate().map(|(who, x)| {
            let left = x - (plan.name_width(who) - 1) / 2;
            (left, left + plan.name_width(who) - 1)
        });
        Self(names.collect())
    }

    /// Adds what begins at the participant `first` and ends at `last`. What reaches over others is
    /// theirs.
    fn add(&mut self, first: usize, last: usize, left: i32, right: i32) {
        self.0[first].0 = self.0[first].0.min(left);
        self.0[last].1 = self.0[last].1.max(right);
    }
}

struct Plan<'a> {
    sequence: &'a Sequence,
    names: Vec<Vec<String>>,
    /// The texts of the items, wrapped, and their widths.
    texts: Vec<Vec<String>>,
    widths: Vec<i32>,
    /// The column of each lifeline.
    x: Vec<i32>,
    /// The blocks, by the item that opens them.
    blocks: Vec<Option<Block>>,
    /// The sides of the boxes around participants.
    boxes: Vec<Option<(i32, i32)>>,
    width: i32,
}

/// How far a message's loop to its own lifeline reaches, before its text.
const LOOP: i32 = 5;

impl<'a> Plan<'a> {
    fn new(sequence: &'a Sequence, name: usize, room: usize) -> Self {
        let names: Vec<Vec<String>> = sequence
            .participants
            .iter()
            .map(|participant| wrap_words(&participant.label, name))
            .collect();
        let texts: Vec<Vec<String>> = sequence
            .items
            .iter()
            .map(|item| item_text(item, room))
            .collect();
        let widths = texts.iter().map(|text| text::widest(text) as i32).collect();
        let mut plan = Self {
            sequence,
            names,
            texts,
            widths,
            x: Vec::new(),
            blocks: vec![None; sequence.items.len()],
            boxes: vec![None; sequence.boxes.len()],
            width: 0,
        };
        plan.place_columns();
        plan.widen_texts();
        plan
    }

    /// Wraps again what turned out to have more room.
    fn widen_texts(&mut self) {
        for (at, item) in self.sequence.items.iter().enumerate() {
            let room = match item {
                Item::Message(message) if message.from != message.to => {
                    self.extent(at).map_or(0, |(left, right)| {
                        let new = message.creates.map_or(0, |new| self.name_width(new) + 1);
                        right - left - 3 - new
                    })
                }
                Item::Note(Beside::Over(a, b), _) if a != b => self.x[*b] - self.x[*a] + 1,
                Item::Open("rect", _) => 0,
                Item::Open(..) => {
                    // its parts have as much
                    let Some(block) = &self.blocks[at] else {
                        continue;
                    };
                    let room = block.right - block.left - 5;
                    let mut depth = 0;
                    for (part, item) in self.sequence.items.iter().enumerate().skip(at + 1) {
                        match item {
                            Item::Open(..) => depth += 1,
                            Item::Close if depth == 0 => break,
                            Item::Close => depth -= 1,
                            Item::Part(..) if depth == 0 => {
                                self.texts[part] = item_text(item, room.max(1) as usize);
                            }
                            _ => {}
                        }
                    }
                    room
                }
                _ => 0,
            };
            if room > self.widths[at] {
                self.texts[at] = item_text(item, (room as usize).min(WIDEST));
                self.widths[at] = text::widest(&self.texts[at]) as i32;
            }
        }
    }

    fn name_width(&self, at: usize) -> i32 {
        text::widest(&self.names[at]) as i32 + 4
    }

    /// What an item covers, from the lifelines' columns: left and right.
    fn extent(&self, at: usize) -> Option<(i32, i32)> {
        let wide = self.widths[at];
        let x = &self.x;
        Some(match &self.sequence.items[at] {
            Item::Message(message) if message.from == message.to => {
                let from = x[message.from];
                (from, from + if wide > 0 { LOOP + wide } else { LOOP - 1 })
            }
            Item::Message(message) => {
                let (a, b) = (
                    x[message.from].min(x[message.to]),
                    x[message.from].max(x[message.to]),
                );
                match message.creates {
                    Some(new) => {
                        let half = self.name_width(new) / 2 + 1;
                        (a.min(x[new] - half), b.max(x[new] + half))
                    }
                    None => (a, b),
                }
            }
            Item::Note(beside, _) => {
                let rect = self.note(*beside, wide);
                (rect.0, rect.0 + rect.1 - 1)
            }
            Item::Activate(who) | Item::Deactivate(who) => (x[*who], x[*who]),
            _ => return None,
        })
    }

    /// The column and the width of a note.
    fn note(&self, beside: Beside, wide: i32) -> (i32, i32) {
        let wide = wide + 4;
        match beside {
            Beside::Left(who) => (self.x[who] - 1 - wide, wide),
            Beside::Right(who) => (self.x[who] + 2, wide),
            Beside::Over(first, last) => {
                let (a, b) = (self.x[first], self.x[last]);
                let wide = if first == last {
                    wide
                } else {
                    wide.max(b - a + 5)
                };
                (a + (b - a - wide + 1).div_euclid(2), wide)
            }
        }
    }

    fn place_columns(&mut self) {
        let count = self.sequence.participants.len();
        // the least from each lifeline to the next
        let mut gaps: Vec<i32> = (1..count)
            .map(|at| {
                let boxed = |at: usize| self.sequence.participants[at].boxed;
                let edges = if boxed(at - 1) == boxed(at) { 0 } else { 4 };
                (self.name_width(at - 1) / 2 + self.name_width(at) / 2 + 2 + edges).max(8)
            })
            .collect();
        // what spans lifelines: from, to, how much
        let mut spans: Vec<(usize, usize, i32)> = Vec::new();
        for (item, &wide) in self.sequence.items.iter().zip(&self.widths) {
            match item {
                Item::Message(message) if message.from == message.to => {
                    spans.push((message.from, message.from + 1, LOOP + wide + 2));
                }
                Item::Message(message) => {
                    let (a, b) = (message.from.min(message.to), message.from.max(message.to));
                    let mut need = wide + 3;
                    if let Some(new) = message.creates {
                        need = need.max(wide + 3 + self.name_width(new) / 2);
                    }
                    spans.push((a, b, need));
                }
                Item::Note(Beside::Right(who), _) => spans.push((*who, who + 1, wide + 8)),
                Item::Note(Beside::Left(who), _) if *who > 0 => {
                    spans.push((who - 1, *who, wide + 7))
                }
                Item::Note(Beside::Over(a, b), _) if a == b => {
                    let half = (wide + 4) / 2 + 2;
                    spans.push((*a, a + 1, half));
                    if *a > 0 {
                        spans.push((a - 1, *a, half));
                    }
                }
                Item::Note(Beside::Over(a, b), _) => spans.push((*a, *b, wide)),
                _ => {}
            }
        }
        spans.retain(|&(_, to, _)| to < count);
        spans.sort_by_key(|&(from, to, _)| (to - from, from));
        for &(from, to, need) in &spans {
            widen(&mut gaps[from..to], need);
        }
        // frames, whose sides must be beside lifelines, not on them
        for _ in 0..count + 8 {
            self.x = std::iter::once(0)
                .chain(gaps.iter().scan(0, |x, gap| {
                    *x += gap;
                    Some(*x)
                }))
                .collect();
            if !self.place_frames(&mut gaps) {
                break;
            }
        }
        // all of it starts at 0
        let mut first = i32::MAX;
        let mut last = 0;
        for at in 0..count {
            let left = self.x[at] - (self.name_width(at) - 1) / 2;
            first = first.min(left);
            last = last.max(left + self.name_width(at));
        }
        for at in 0..self.sequence.items.len() {
            if let Some((left, right)) = self.extent(at) {
                first = first.min(left);
                last = last.max(right + 1);
            }
        }
        let frames = self.blocks.iter().flatten().filter(|block| !block.hidden);
        for (left, right) in frames
            .map(|block| (block.left, block.right))
            .chain(self.boxes.iter().flatten().copied())
        {
            first = first.min(left);
            last = last.max(right + 1);
        }
        self.x.iter_mut().for_each(|x| *x -= first);
        for block in self.blocks.iter_mut().flatten() {
            block.left -= first;
            block.right -= first;
        }
        for (left, right) in self.boxes.iter_mut().flatten() {
            *left -= first;
            *right -= first;
        }
        self.width = last - first;
    }

    /// Puts the frames around what they hold. Where one is too near a lifeline that isn't in it,
    /// widens the gap there and says so.
    fn place_frames(&mut self, gaps: &mut [i32]) -> bool {
        let items = &self.sequence.items;
        struct Open {
            at: usize,
            first: usize,
            last: usize,
            left: i32,
            right: i32,
            title: i32,
        }
        let mut open: Vec<Open> = Vec::new();
        let mut blocks: Vec<Option<Block>> = vec![None; items.len()];
        let mut changed = false;
        let count = self.x.len();
        let mut reach = Reach::new(self);
        for (at, item) in items.iter().enumerate() {
            match item {
                Item::Open(word, _) => {
                    open.push(Open {
                        at,
                        first: usize::MAX,
                        last: 0,
                        left: i32::MAX,
                        right: i32::MIN,
                        title: if *word == "rect" { 0 } else { self.widths[at] },
                    });
                    continue;
                }
                Item::Part(..) => {
                    if let Some(open) = open.last_mut() {
                        open.title = open.title.max(self.widths[at]);
                    }
                    continue;
                }
                Item::Close => {
                    let Some(mut one) = open.pop() else { continue };
                    if one.first == usize::MAX {
                        // an empty block is about everybody
                        (one.first, one.last) = (0, count - 1);
                        (one.left, one.right) = (self.x[0], self.x[count - 1]);
                    }
                    let hidden = items[one.at] == Item::Open("rect", Vec::new());
                    let (mut left, mut right) = (one.left, one.right);
                    if !hidden {
                        left -= 2;
                        right += 2;
                        // the title is on the upper line
                        right = right.max(left + one.title + 5);
                        if one.first > 0 && left <= self.x[one.first - 1] + 1 {
                            gaps[one.first - 1] += self.x[one.first - 1] + 2 - left;
                            changed = true;
                        }
                        if one.last + 1 < count && right >= self.x[one.last + 1] - 1 {
                            gaps[one.last] += right + 2 - self.x[one.last + 1];
                            changed = true;
                        }
                    }
                    reach.add(one.first, one.last, left, right);
                    blocks[one.at] = Some(Block {
                        left,
                        right,
                        hidden,
                    });
                    if let Some(around) = open.last_mut() {
                        around.first = around.first.min(one.first);
                        around.last = around.last.max(one.last);
                        around.left = around.left.min(left);
                        around.right = around.right.max(right);
                    }
                    continue;
                }
                _ => {}
            }
            let Some((left, right)) = self.extent(at) else {
                continue;
            };
            let who = match item {
                Item::Message(message) => [message.from, message.to],
                Item::Note(Beside::Over(a, b), _) => [*a, *b],
                Item::Note(Beside::Left(a) | Beside::Right(a), _)
                | Item::Activate(a)
                | Item::Deactivate(a) => [*a, *a],
                _ => continue,
            };
            reach.add(who[0].min(who[1]), who[0].max(who[1]), left, right);
            let Some(one) = open.last_mut() else {
                continue;
            };
            one.left = one.left.min(left);
            one.right = one.right.max(right);
            one.first = one.first.min(who[0]).min(who[1]);
            one.last = one.last.max(who[0]).max(who[1]);
        }
        self.blocks = blocks;
        for (at, title) in self.sequence.boxes.iter().enumerate() {
            let inside = |who: &usize| self.sequence.participants[*who].boxed == Some(at);
            let first = (0..count).find(inside);
            let last = (0..count).rfind(inside);
            let (Some(first), Some(last)) = (first, last) else {
                continue;
            };
            let left = (first..=last).map(|who| reach.0[who].0).min().unwrap_or(0) - 2;
            let right = (first..=last).map(|who| reach.0[who].1).max().unwrap_or(0) + 2;
            let title = text::width(&title.join(" ")) as i32;
            let right = right.max(left + title + 5);
            self.boxes[at] = Some((left, right));
        }
        // a box and what is beside it
        for who in 1..count {
            let boxed = |who: usize| self.sequence.participants[who].boxed;
            if boxed(who - 1) == boxed(who) {
                continue;
            }
            let sides = |who: usize| boxed(who).and_then(|at| self.boxes[at]);
            let right = sides(who - 1).map_or(reach.0[who - 1].1, |(_, right)| right);
            let left = sides(who).map_or(reach.0[who].0, |(left, _)| left);
            if left < right + 2 {
                gaps[who - 1] += right + 2 - left;
                changed = true;
            }
        }
        changed
    }

    fn paint(&self, options: &Options) -> Result<Drawing, Error> {
        let mut painter = Painter {
            plan: self,
            marks: Vec::new(),
            row: 0,
            lines: vec![Lifeline::default(); self.x.len()],
            nets: self.x.len() as u32,
        };
        let title = wrap_all(&self.sequence.title, options.width.max(20));
        let mut top = 0;
        for line in &title {
            painter.write(0, top, line);
            top += 1;
        }
        painter.row = if title.is_empty() { 0 } else { top + 1 };
        painter.all();
        let height = painter.row;
        let width = self.width.max(text::widest(&title) as i32);
        let mut canvas = Canvas::new(width, height)?;
        painter.lifelines(&mut canvas);
        for mark in &painter.marks {
            mark.draw(&mut canvas, options.charset);
        }
        Ok(canvas.finish(options.charset))
    }
}

/// Wraps `text` to `room`, and to more where a word would be broken that isn't very long.
fn wrap_words(text: &[String], room: usize) -> Vec<String> {
    let words = text.iter().flat_map(|line| line.split_whitespace());
    let word = words.map(text::width).max().unwrap_or(0);
    wrap_all(text, room.max(word.min(WORD)))
}

/// What an item says, wrapped to `room`.
fn item_text(item: &Item, room: usize) -> Vec<String> {
    match item {
        Item::Message(message) => wrap_words(&message.label, room),
        Item::Note(_, text) => wrap_words(text, room),
        Item::Open(word, label) | Item::Part(word, label) => {
            let word = if *word == "par_over" { "par" } else { word };
            let label = label.join(" ");
            let said = match label.is_empty() {
                true => word.to_string(),
                false => format!("{word} [{label}]"),
            };
            wrap_words(&[said], room.max(16))
        }
        _ => Vec::new(),
    }
}

/// Widens `gaps` evenly until they are `need` together.
fn widen(gaps: &mut [i32], need: i32) {
    let missing = need - gaps.iter().sum::<i32>();
    if missing <= 0 || gaps.is_empty() {
        return;
    }
    let count = gaps.len() as i32;
    for (at, gap) in gaps.iter_mut().enumerate() {
        *gap += missing / count + i32::from((at as i32) < missing % count);
    }
}

/// Something to draw.
enum Mark {
    Text(i32, i32, String),
    Sign(i32, i32, String),
    /// A line across, from and to, and whether it joins the lifelines at its ends.
    Line(i32, i32, i32, u32, Stroke, [bool; 2]),
    /// A message's way back to its own lifeline.
    Loop(i32, i32, i32, u32, Stroke, [bool; 2]),
    Frame(Rect, Corners, u32, Stroke),
    /// A block's inner line.
    Between(i32, i32, i32, u32),
    Tip(i32, i32, Head, u8),
}

impl Mark {
    fn draw(&self, canvas: &mut Canvas, charset: Charset) {
        match *self {
            Self::Text(x, y, ref text) => {
                canvas.text((x, y), text, Ink::Text);
            }
            Self::Sign(x, y, ref text) => {
                canvas.text((x, y), text, Ink::Arrow);
            }
            Self::Line(from, to, y, net, stroke, joins) => {
                let (left, right) = (from.min(to), from.max(to));
                // the cells between the lifelines; where no tip is, the lifeline has a branch
                canvas.line((left + 1, y), (right - 1, y), net, stroke);
                let joined = if from < to {
                    joins
                } else {
                    [joins[1], joins[0]]
                };
                if joined[0] {
                    canvas.join((left + 1, y), LEFT, net, stroke);
                    canvas.tee((left, y), RIGHT);
                }
                if joined[1] {
                    canvas.join((right - 1, y), RIGHT, net, stroke);
                    canvas.tee((right, y), LEFT);
                }
            }
            Self::Loop(x, y, rows, net, stroke, joins) => {
                canvas.line((x + 1, y), (x + 3, y), net, stroke);
                canvas.line((x + 3, y), (x + 3, y + rows), net, stroke);
                canvas.line((x + 1, y + rows), (x + 3, y + rows), net, stroke);
                for (at, joined) in [(y, joins[0]), (y + rows, joins[1])] {
                    if joined {
                        canvas.join((x + 1, at), LEFT, net, stroke);
                        canvas.tee((x, at), RIGHT);
                    }
                }
            }
            Self::Frame(rect, corners, net, stroke) => canvas.rect(rect, corners, net, stroke),
            Self::Between(left, right, y, net) => {
                canvas.line((left, y), (right, y), net, Stroke::Dotted);
            }
            Self::Tip(x, y, head, to) => {
                if head.open {
                    canvas.text((x, y), if to == RIGHT { ")" } else { "(" }, Ink::Arrow);
                } else {
                    head.tip.draw(canvas, (x, y), to, charset);
                }
            }
        }
    }
}

/// A lifeline: where it is drawn, and where it is heavy, by rows.
#[derive(Debug, Clone, Default)]
struct Lifeline {
    start: Option<i32>,
    /// The row where it ended by itself.
    end: Option<i32>,
    /// The rows that a note covers: first, last.
    covered: Vec<(i32, i32)>,
    active: usize,
    /// The rows where it becomes active or not.
    turns: Vec<(i32, bool)>,
}

struct Painter<'a> {
    plan: &'a Plan<'a>,
    marks: Vec<Mark>,
    row: i32,
    lines: Vec<Lifeline>,
    nets: u32,
}

/// A block that isn't closed yet: its item, its first row, and the rows and items of its parts.
type Opened = (usize, i32, Vec<(i32, usize)>);

impl Painter<'_> {
    fn write(&mut self, x: i32, y: i32, text: &str) {
        self.marks.push(Mark::Text(x, y, text.to_string()));
    }

    fn net(&mut self) -> u32 {
        self.nets += 1;
        self.nets
    }

    /// The box of a name, its first row at `y`; `rows` high.
    fn name(&mut self, who: usize, y: i32, rows: i32) {
        let plan = self.plan;
        let participant: &Participant = &plan.sequence.participants[who];
        let wide = plan.name_width(who);
        let rect = Rect::new(plan.x[who] - (wide - 1) / 2, y, wide, rows);
        let corners = if participant.is_actor {
            Corners::Round
        } else {
            Corners::Square
        };
        let net = self.net();
        self.marks
            .push(Mark::Frame(rect, corners, net, Stroke::Light));
        let lines = &plan.names[who];
        let first = y + 1 + (rows - 2 - lines.len() as i32) / 2;
        for (nth, line) in lines.iter().enumerate() {
            let x = rect.x + (wide - text::width(line) as i32) / 2;
            self.write(x, first + nth as i32, line);
        }
    }

    fn names(&mut self, bottom: bool) {
        let plan = self.plan;
        let is_there = |who: &usize| {
            if bottom {
                self.lines[*who].start.is_some() && self.lines[*who].end.is_none()
            } else {
                !plan.sequence.participants[*who].is_created
            }
        };
        let there: Vec<usize> = (0..plan.x.len()).filter(is_there).collect();
        let rows = there
            .iter()
            .map(|&who| plan.names[who].len().max(1) as i32 + 2)
            .max()
            .unwrap_or(0);
        for who in there {
            // a box stands on its lifeline's first row, and hangs from its last
            let own = plan.names[who].len().max(1) as i32 + 2;
            if bottom {
                self.lines[who].end = Some(self.row - 1);
                self.name(who, self.row, own);
            } else {
                self.name(who, self.row + rows - own, own);
                self.lines[who].start = Some(self.row + rows);
            }
        }
        self.row += rows;
    }

    fn all(&mut self) {
        let plan = self.plan;
        let top = self.row;
        let boxed = plan.boxes.iter().any(Option::is_some);
        self.row += i32::from(boxed);
        self.names(false);
        let mut open: Vec<Opened> = Vec::new();
        for (at, item) in plan.sequence.items.iter().enumerate() {
            match item {
                Item::Message(message) => self.message(at, message),
                Item::Note(beside, _) => self.note(at, *beside),
                Item::Activate(who) => self.turn(*who, true),
                Item::Deactivate(who) => self.turn(*who, false),
                Item::Open(..) => {
                    let hidden = plan.blocks[at].as_ref().is_none_or(|block| block.hidden);
                    open.push((at, self.row, Vec::new()));
                    if !hidden {
                        self.row += plan.texts[at].len().max(1) as i32;
                    }
                }
                Item::Part(..) => {
                    if let Some((_, _, parts)) = open.last_mut() {
                        parts.push((self.row, at));
                        self.row += plan.texts[at].len().max(1) as i32;
                    }
                }
                Item::Close => {
                    if let Some((at, first, parts)) = open.pop() {
                        self.block(at, first, &parts);
                    }
                }
            }
        }
        // a last row of lifeline, so that they are seen to go on
        self.row += 1;
        if self.row - top > REPEATED {
            self.names(true);
        }
        let end = self.row;
        for line in &mut self.lines {
            line.end.get_or_insert(end - 1);
        }
        if boxed {
            self.row += 1;
            for (sides, title) in plan.boxes.iter().zip(&plan.sequence.boxes) {
                if let Some((left, right)) = *sides {
                    let net = self.net();
                    let rect = Rect::new(left, top, right - left + 1, self.row - top);
                    self.marks
                        .push(Mark::Frame(rect, Corners::Square, net, Stroke::Dotted));
                    let title = title.join(" ");
                    if !title.is_empty() {
                        self.write(left + 2, top, &format!(" {title} "));
                    }
                }
            }
        }
    }

    /// A block's frame, now that its rows are known.
    fn block(&mut self, at: usize, first: i32, parts: &[(i32, usize)]) {
        let plan = self.plan;
        let Some(block) = plan.blocks[at].clone().filter(|block| !block.hidden) else {
            return;
        };
        let net = self.net();
        let rect = Rect::new(
            block.left,
            first,
            block.right - block.left + 1,
            self.row - first + 1,
        );
        self.marks
            .push(Mark::Frame(rect, Corners::Square, net, Stroke::Light));
        for &(row, _) in parts {
            self.marks
                .push(Mark::Between(block.left, block.right, row, net));
        }
        for (row, at) in std::iter::once((first, at)).chain(parts.iter().copied()) {
            for (nth, line) in plan.texts[at].iter().enumerate() {
                self.write(block.left + 2, row + nth as i32, &format!(" {line} "));
            }
        }
        self.row += 1;
    }

    fn turn(&mut self, who: usize, on: bool) {
        let row = self.row - 1;
        let line = &mut self.lines[who];
        if on {
            line.active += 1;
            if line.active == 1 {
                line.turns.push((row, true));
            }
        } else {
            line.active = line.active.saturating_sub(1);
            if line.active == 0 {
                line.turns.push((row + 1, false));
            }
        }
    }

    /// The column where a message's text goes: in the middle, or between two lifelines near it
    /// where there is room, so that it covers none.
    fn text_column(&self, left: i32, right: i32, wide: i32) -> i32 {
        let middle = left + (right - left - wide + 1) / 2;
        let inner: Vec<i32> = self
            .plan
            .x
            .iter()
            .copied()
            .filter(|&x| x >= left && x <= right)
            .collect();
        inner
            .windows(2)
            .filter(|pair| pair[1] - pair[0] > wide + 2)
            .map(|pair| middle.clamp(pair[0] + 2, pair[1] - wide - 1))
            .min_by_key(|column| (column - middle).abs())
            .unwrap_or(middle)
    }

    fn message(&mut self, at: usize, message: &Message) {
        let plan = self.plan;
        let lines = &plan.texts[at];
        let net = self.net();
        let joins = message.heads.map(|head| head.tip == Tip::None);
        let (from, to) = (plan.x[message.from], plan.x[message.to]);
        for who in [message.from, message.to] {
            // (one named here first, after it ended, or before it is created)
            self.lines[who].start.get_or_insert(self.row);
        }
        if message.from == message.to {
            let rows = (lines.len() as i32 - 1).max(1);
            self.marks
                .push(Mark::Loop(from, self.row, rows, net, message.stroke, joins));
            for (nth, line) in lines.iter().enumerate() {
                self.write(from + LOOP, self.row + nth as i32, line);
            }
            for (head, row) in message.heads.iter().zip([self.row, self.row + rows]) {
                if head.tip != Tip::None {
                    self.marks.push(Mark::Tip(from + 1, row, *head, LEFT));
                }
                if head.circle {
                    self.marks.push(Mark::Sign(from, row, "o".to_string()));
                }
            }
            self.row += rows + 1;
        } else {
            // a box that appears is where the message ends
            let (mut near, mut far) = (from, to);
            if let Some(new) = message.creates {
                let half = (plan.name_width(new) - 1) / 2;
                let other = plan.name_width(new) - 1 - half;
                let edge = |other_end: i32| {
                    if other_end < plan.x[new] {
                        plan.x[new] - half
                    } else {
                        plan.x[new] + other
                    }
                };
                if new == message.to {
                    far = edge(from);
                } else {
                    near = edge(to);
                }
            }
            let (left, right) = (near.min(far), near.max(far));
            let wide = plan.widths[at];
            let x = self.text_column(left, right, wide);
            for (nth, line) in lines.iter().enumerate() {
                let before = (wide - text::width(line) as i32) / 2;
                let after = wide - text::width(line) as i32 - before;
                let blank = |cells: i32| " ".repeat(cells as usize + 1);
                let line = format!("{}{line}{}", blank(before), blank(after));
                self.write(x - 1, self.row + nth as i32, &line);
            }
            self.row += lines.len() as i32;
            if let Some(new) = message.creates {
                let rows = plan.names[new].len().max(1) as i32 + 2;
                let up = rows / 2;
                self.row += (up - lines.len() as i32).max(0);
                self.name(new, self.row - up, rows);
                self.lines[new].start = Some(self.row - up + rows);
            }
            self.marks
                .push(Mark::Line(near, far, self.row, net, message.stroke, joins));
            let to_right = far > near;
            for (head, x, inward) in [
                (message.heads[0], near, if to_right { 1 } else { -1 }),
                (message.heads[1], far, if to_right { -1 } else { 1 }),
            ] {
                if head.tip != Tip::None {
                    let to = if inward == 1 { LEFT } else { RIGHT };
                    self.marks.push(Mark::Tip(x + inward, self.row, head, to));
                }
                if head.circle {
                    self.marks.push(Mark::Sign(x, self.row, "o".to_string()));
                }
            }
            self.row += 1;
            if let Some(new) = message.creates {
                let rows = plan.names[new].len().max(1) as i32 + 2;
                self.row += rows - rows / 2 - 1;
            }
        }
        if let Some(who) = message.destroys {
            self.marks
                .push(Mark::Sign(plan.x[who], self.row, "x".to_string()));
            self.lines[who].end = Some(self.row);
            self.row += 1;
        }
    }

    fn note(&mut self, at: usize, beside: Beside) {
        let plan = self.plan;
        let lines = &plan.texts[at];
        let (x, wide) = plan.note(beside, plan.widths[at]);
        let rect = Rect::new(x, self.row, wide, lines.len().max(1) as i32 + 2);
        for (line, column) in self.lines.iter_mut().zip(&plan.x) {
            if (x..x + wide).contains(column) {
                line.covered.push((rect.y, rect.bottom() - 1));
            }
        }
        let net = self.net();
        self.marks
            .push(Mark::Frame(rect, Corners::Square, net, Stroke::Dotted));
        for (nth, line) in lines.iter().enumerate() {
            let x = x + (wide - text::width(line) as i32) / 2;
            self.write(x, self.row + 1 + nth as i32, line);
        }
        self.row += rect.h;
    }

    fn lifelines(&self, canvas: &mut Canvas) {
        for (who, line) in self.lines.iter().enumerate() {
            let (Some(start), Some(end)) = (line.start, line.end) else {
                continue;
            };
            let x = self.plan.x[who];
            let net = who as u32 + 1;
            let mut covered = line.covered.iter().peekable();
            let mut turns = line.turns.iter().peekable();
            let mut heavy = false;
            for row in start..=end {
                while turns
                    .next_if(|(at, _)| *at <= row)
                    .map(|(_, on)| heavy = *on)
                    .is_some()
                {}
                while covered.next_if(|(_, last)| *last < row).is_some() {}
                if covered.peek().is_some_and(|(first, _)| *first <= row) {
                    continue;
                }
                let stroke = if heavy { Stroke::Heavy } else { Stroke::Light };
                canvas.join((x, row), UP | DOWN, net, stroke);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{draw, Charset, Options};

    fn drawn(source: &str) -> String {
        let options = Options {
            width: 80,
            charset: Charset::Boxes,
        };
        match draw(source, &options) {
            Ok(drawing) => drawing.to_text(),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn messages_go_from_one_to_another() {
        let text = drawn("sequenceDiagram\nparticipant A as Ann\nA->>Bob: hello\nBob-->>A: hi");
        let row = |word: &str| text.lines().find(|line| line.contains(word)).unwrap();
        assert!(row("Ann").contains("Bob"), "{text}");
        assert!(row("hello").contains('>') || text.contains("─>"), "{text}");
        assert!(text.contains("<┄"), "{text}");
    }

    #[test]
    fn frames_have_their_kind_and_their_parts() {
        let text = drawn(
            "sequenceDiagram\nalt it works\nA->>B: one\nelse it fails\nA-xB: two\nend\n\
             loop daily\nA->>A: three\nend",
        );
        for word in ["alt", "it works", "it fails", "loop", "daily", "three"] {
            assert!(text.contains(word), "no {word} in\n{text}");
        }
    }

    #[test]
    fn numbers_start_and_step_as_said() {
        let text = drawn("sequenceDiagram\nautonumber 10 5\nA->>B: one\nB->>A: two");
        assert!(text.contains("10") && text.contains("15"), "{text}");
    }

    #[test]
    fn errors_name_their_line() {
        assert_eq!(
            drawn("sequenceDiagram\nA->>B: hi\nB-=>A: no"),
            "line 3: unknown arrow -=>"
        );
        assert!(drawn("sequenceDiagram\nloop x\nA->>B: hi").starts_with("line 2: "));
        assert!(drawn("sequenceDiagram\nA->>B: hi\nend").starts_with("line 3: "));
    }
}
