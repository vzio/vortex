//! The steps in rows, of which each closed one says what is in it.
//!
//! Nothing chooses for the reader: every step has its row, or is counted in the closed row that it
//! is in (`+4`). A closed row names what matters in it as far as there is room: first the ways out
//! and the calls into the repository, then what is changed and called elsewhere, and last the small
//! helpers on a value. That is told by where a call leads and by its form, not by its name.
//!
//! - `maybe`: it depends on something more than what the row says.
//! - `later`: it is in a function that is only handed on here.
//! - `can fail`: something in there ends the function when it fails.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use vortex_core::unicode::width::UnicodeWidthStr;

use super::quote::Quote;
use super::{flow, is_word, Does, File, Function, Part, Step};

/// A function on the page: the page's own, or one that a call was opened to.
#[derive(Debug, Clone)]
pub struct Frame {
    pub file: Arc<File>,
    pub function: usize,
    /// Only its name says that it is this one that is called.
    pub by_name: bool,
}

impl Frame {
    pub fn function(&self) -> &Function {
        &self.file.functions[self.function]
    }
}

/// What a row opens and closes, in a frame: the span of a step or of a part.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    pub frame: usize,
    pub span: Range<usize>,
}

/// The state of a page.
#[derive(Default)]
pub struct Page {
    pub frames: Vec<Frame>,
    pub open: HashSet<Key>,
    /// By the frame and the place of the name of a call: the frames that it was opened to.
    pub called: HashMap<(usize, usize), Vec<usize>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    /// `if`, `for`, `maybe`, `later`: what decides.
    Word,
    /// A way out.
    Out,
    /// The name of something of the repository.
    Here,
    /// What was left out, and how much.
    Dim,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fold {
    /// There is nothing more to it.
    Whole,
    Closed,
    Open,
}

#[derive(Debug, Clone)]
pub struct Row {
    pub depth: usize,
    pub text: String,
    pub inks: Vec<(Range<usize>, Ink)>,
    pub frame: usize,
    /// Where it begins in its file.
    pub at: usize,
    pub fold: Fold,
    /// What opens it; for a call into the repository, `calls` does.
    pub key: Key,
    /// Its opening shows what this call leads to: the place of its name.
    pub opens_call: Option<usize>,
    /// The first call into the repository that it says: the place of its name.
    pub calls: Option<usize>,
    /// How many steps it only counts.
    pub more: usize,
    /// How many steps there are in it.
    pub steps: usize,
    pub is_cut: bool,
}

/// Whether the call whose name is at a place of a file leads into the repository.
pub type Leads<'a> = &'a dyn Fn(&File, usize) -> bool;

struct Teller<'a> {
    page: &'a Page,
    leads: Leads<'a>,
    width: usize,
    rows: Vec<Row>,
}

/// The rows of `page`, each at most `width` wide with what its depth takes.
pub fn rows(page: &Page, width: usize, leads: Leads) -> Vec<Row> {
    let mut teller = Teller {
        page,
        leads,
        width,
        rows: Vec::new(),
    };
    if !page.frames.is_empty() {
        teller.frame(0, 0);
    }
    teller.rows
}

/// So many rows are something to read.
const ENOUGH: usize = 12;

/// Opens a page that says nearly nothing as it is: while most of the steps are in one closed row,
/// that one is opened.
pub fn begin(page: &mut Page, width: usize, leads: Leads) {
    loop {
        let rows = rows(page, width, leads);
        let all: usize = page.frames[0]
            .function()
            .steps
            .iter()
            .map(Step::count)
            .sum();
        let closed = rows
            .iter()
            .filter(|row| row.fold == Fold::Closed && row.opens_call.is_none());
        let Some(most) = closed.max_by_key(|row| row.steps) else {
            return;
        };
        // (nearly all of it is in there, or the most of a page with room for more)
        let is_all = most.steps * 5 >= all * 4;
        let is_most = most.steps * 2 >= all && rows.len() < ENOUGH;
        if !(is_all || is_most) || most.steps < 4 {
            return;
        }
        page.open.insert(most.key.clone());
    }
}

/// How many columns a level of rows takes.
pub const DEEP: usize = 2;
/// A row has at least so much room, however deep it is.
const LEAST: usize = 16;
/// A closed row leaves so much room to what is in it.
const SUMMARY: usize = 16;
/// So long a function in a line of code is quoted with it.
const SHORT: usize = 40;

/// Something that a closed row can name.
struct Item {
    at: usize,
    text: String,
    /// The same in fewer words, where there is no room.
    short: Option<String>,
    /// The step that it is of.
    span: Range<usize>,
    /// The step whose item says it, as long as that isn't short.
    quoted_by: Option<Range<usize>>,
    ink: Option<Ink>,
    rank: usize,
    is_maybe: bool,
    is_later: bool,
    /// The steps that naming it says.
    says: usize,
}

/// A line that is being written.
#[derive(Default)]
struct Line {
    text: String,
    inks: Vec<(Range<usize>, Ink)>,
}

impl Line {
    fn push(&mut self, text: &str, ink: Option<Ink>) {
        let from = self.text.len();
        self.text += text;
        self.inks
            .extend(ink.map(|ink| (from..self.text.len(), ink)));
    }

    fn width(&self) -> usize {
        self.text.width()
    }
}

impl<'a> Teller<'a> {
    fn frame(&mut self, frame: usize, depth: usize) {
        let page = self.page;
        let function = page.frames[frame].function();
        if function.is_broken {
            let text = "the grammar can't read it".to_string();
            return self.said(frame, depth, function.name_at, text);
        }
        self.lay(&function.steps, frame, depth);
        if let Some(&(at, word)) = function.unread.first() {
            let file = &page.frames[frame].file;
            let more = match function.unread.len() - 1 {
                0 => String::new(),
                more => format!(", and {more} more"),
            };
            let text = format!("not read: `{word}` in line {}{more}", file.line(at) + 1);
            self.said(frame, depth, at, text);
        }
    }

    /// A row that is no step.
    fn said(&mut self, frame: usize, depth: usize, at: usize, text: String) {
        self.rows.push(Row {
            depth,
            inks: vec![(0..text.len(), Ink::Dim)],
            text,
            frame,
            at,
            fold: Fold::Whole,
            key: Key {
                frame,
                span: at..at,
            },
            opens_call: None,
            calls: None,
            more: 0,
            steps: 0,
            is_cut: false,
        });
    }

    fn file(&self, frame: usize) -> &'a File {
        &self.page.frames[frame].file
    }

    fn room(&self, depth: usize) -> usize {
        self.width.saturating_sub(depth * DEEP).max(LEAST)
    }

    fn lay(&mut self, steps: &[Step], frame: usize, depth: usize) {
        for step in steps {
            match step.does {
                Does::Cases => self.cases(step, frame, depth),
                Does::Maybe => self.lay_inner(&step.inner, frame, depth, true),
                Does::Fail => {}
                _ if step.parts.is_empty() => self.statement(step, frame, depth, false),
                _ => self.parts(step, frame, depth),
            }
        }
    }

    /// What is in a statement, in the order in which it happens: what a call is given before it,
    /// the functions that are handed to it after it.
    fn lay_inner(&mut self, steps: &[Step], frame: usize, depth: usize, maybe: bool) {
        for step in steps {
            match step.does {
                Does::Call => {
                    let is_later = |step: &&Step| state(step.does).1;
                    for one in step.inner.iter().filter(|one| !is_later(one)) {
                        self.lay_inner(std::slice::from_ref(one), frame, depth, maybe);
                    }
                    self.call(step, frame, depth, maybe);
                    for one in step.inner.iter().filter(is_later) {
                        self.lay(std::slice::from_ref(one), frame, depth);
                    }
                }
                Does::Maybe => self.lay_inner(&step.inner, frame, depth, true),
                Does::Exit | Does::Set | Does::New | Does::Value if step.parts.is_empty() => {
                    self.statement(step, frame, depth, maybe);
                }
                _ => self.lay(std::slice::from_ref(step), frame, depth),
            }
        }
    }

    fn key(&self, frame: usize, span: &Range<usize>) -> Key {
        Key {
            frame,
            span: span.clone(),
        }
    }

    /// The bodies in `steps` that a line can't quote.
    fn bodies(&self, file: &File, steps: &[Step], out: &mut Vec<Range<usize>>) {
        for step in steps {
            self.bodies(file, &step.inner, out);
            if step.does == Does::Cases {
                if let (Some(first), Some(last)) = (step.parts.first(), step.parts.last()) {
                    out.push(first.span.start..last.span.end);
                }
                continue;
            }
            for part in &step.parts {
                let body = part.head.text.end.max(part.span.start)..part.span.end;
                let text = &file.text[body.clone()];
                let plain = |step: &Step| {
                    step.parts.is_empty()
                        && matches!(
                            step.does,
                            Does::Call | Does::Value | Does::Maybe | Does::Fail | Does::Around
                        )
                };
                let is_short = text.len() <= SHORT && !text.contains('\n');
                if !is_short || !part.steps.iter().all(plain) {
                    out.push(body);
                } else {
                    self.bodies(file, &part.steps, out);
                }
            }
        }
    }

    /// How many of `steps` a line doesn't say.
    fn unsaid(&self, file: &File, quote: &Quote, steps: &[Step]) -> usize {
        let one = |step: &Step| {
            let is_said = match step.does {
                Does::Call => quote.names(file, step.name_at(file)),
                _ => quote.says(step.span.start),
            };
            let parts = step.parts.iter();
            let parts: usize = parts
                .map(|part| self.unsaid(file, quote, &part.steps))
                .sum();
            usize::from(step.is_step() && !is_said) + self.unsaid(file, quote, &step.inner) + parts
        };
        steps.iter().map(one).sum()
    }

    /// The calls in `steps`, in the order of the text; those of functions handed on apart.
    fn calls<'b>(steps: &'b [Step], now: &mut Vec<&'b Step>, later: &mut Vec<&'b Step>) {
        for step in steps {
            if step.does == Does::Call {
                now.push(step);
            }
            Self::calls(&step.inner, now, later);
            for part in &step.parts {
                match step.does {
                    Does::Later | Does::Beside | Does::AtEnd => {
                        let mut more = Vec::new();
                        Self::calls(&part.steps, later, &mut more);
                        later.append(&mut more);
                    }
                    _ => Self::calls(&part.steps, now, later),
                }
            }
        }
    }

    /// A row that quotes a step: an assignment, a call, a `return`.
    fn statement(&mut self, step: &Step, frame: usize, depth: usize, maybe: bool) {
        let mut own = std::slice::from_ref(step);
        if step.does != Does::Call {
            own = &step.inner;
        }
        let mut out = Vec::new();
        let file = self.file(frame);
        self.bodies(file, own, &mut out);
        self.quoted(step, own, out, (frame, depth), (maybe, false));
    }

    /// A row for a call that is a part of a statement.
    fn call(&mut self, step: &Step, frame: usize, depth: usize, maybe: bool) {
        let file = self.file(frame);
        let mut out = Vec::new();
        self.bodies(file, &step.inner, &mut out);
        // what it is called on has a row of its own
        let is_before = |one: &Step| one.does == Does::Call && one.span.start == step.span.start;
        let before = step.inner.iter().filter(|one| is_before(one));
        out.extend(before.map(|one| one.span.clone()));
        let mut own = step.clone();
        own.inner.retain(|one| !is_before(one));
        let own = std::slice::from_ref(&own);
        self.quoted(step, own, out, (frame, depth), (maybe, true));
    }

    fn quoted(
        &mut self,
        step: &Step,
        own: &[Step],
        out: Vec<Range<usize>>,
        (frame, depth): (usize, usize),
        // whether it isn't sure that it happens, and whether it is a part of a statement
        (maybe, is_part): (bool, bool),
    ) {
        let file = self.file(frame);
        let mut line = Line::default();
        if maybe {
            line.push("maybe ", Some(Ink::Word));
        }
        if step.does == Does::Value {
            line.push("→ ", Some(Ink::Out));
        }
        let quote = Quote::new(file, step.span.clone(), &out);
        let room = self.room(depth).saturating_sub(line.width());
        // what it can't say is counted behind it: the room for that is needed only then
        let mut said = quote.clone().fit(file, room);
        let fails = |quote: &Quote| Self::fails_unsaid(quote, own);
        let mut more = self.unsaid(file, &said, own);
        if more > 0 || fails(&said) {
            let less = 5 + if fails(&said) { 11 } else { 0 };
            let least = match own.iter().any(Self::has_parts) {
                true => room.saturating_sub(SUMMARY),
                false => room.saturating_sub(less),
            };
            said = quote.fit(file, least);
            more = self.unsaid(file, &said, own);
        }
        let from = line.text.len();
        let text = said.to_string();
        match step.does {
            Does::Exit => {
                let end = text.find(|c: char| !is_word(c)).unwrap_or(text.len());
                line.push(&text[..end], Some(Ink::Out));
                line.push(&text[end..], None);
            }
            _ => line.push(&text, None),
        }
        let (mut now, mut later) = (Vec::new(), Vec::new());
        Self::calls(own, &mut now, &mut later);
        let here = |step: &&&Step| (self.leads)(file, step.name_at(file));
        let led: Vec<usize> = now.iter().filter(here).map(|it| it.name_at(file)).collect();
        let led_later = later.iter().any(|it| here(&it));
        for call in now.iter().chain(&later).filter(here) {
            let at = call.name_at(file);
            if let Some(place) = said.place(at) {
                let name = file.text[at..call.called.end].len();
                let place = from + place;
                let end = (place + name).min(line.text.len());
                if line.text.is_char_boundary(end) {
                    line.inks.push((place..end, Ink::Here));
                }
            }
        }
        // what is in the one thing with steps of its own that is in it
        let mut inside = Vec::new();
        Self::structures(own, &mut inside);
        let only = match inside[..] {
            [one] if !is_part => Some(one),
            _ => None,
        };
        let steps_in = only.map_or(0, |one| {
            let parts = one.parts.iter();
            parts
                .map(|part| self.unsaid(file, &said, &part.steps))
                .sum()
        });
        if let Some(one) = only.filter(|_| steps_in > 0) {
            let groups = one
                .parts
                .iter()
                .map(|part| (&part.steps[..], state(one.does)));
            let left = room.saturating_sub(line.width() + 3);
            let (named, unnamed) = self.named(file, groups.collect(), left);
            if !named.text.is_empty() && !self.page.open.contains(&self.key(frame, &step.span)) {
                self.append(&mut line, named, " → ");
                more = more - steps_in + unnamed;
            }
        } else if Self::fails_unsaid(&said, own)
            && !self.page.open.contains(&self.key(frame, &step.span))
        {
            line.push("  can fail", Some(Ink::Word));
        }
        let is_open = self.page.open.contains(&self.key(frame, &step.span));
        if more > 0 && !is_open {
            line.push(&format!("  +{more}"), Some(Ink::Dim));
        }
        // a row for a call in a statement leads to what is called and to nothing else
        let opens_call = match (is_part || own.len() == 1 && std::ptr::eq(step, &own[0]))
            && step.does == Does::Call
        {
            true if is_part || more == 0 && led.len() == 1 && !led_later => {
                let at = step.name_at(file);
                (self.leads)(file, at).then_some(at)
            }
            _ => (more == 0 && led.len() == 1 && !led_later).then(|| led[0]),
        };
        let is_more =
            !is_part && opens_call.is_none() && (more > 0 || !led.is_empty() || led_later);
        let key = self.key(frame, &step.span);
        let fold = match opens_call {
            Some(at) if self.page.called.contains_key(&(frame, at)) => Fold::Open,
            Some(_) => Fold::Closed,
            None if !is_more => Fold::Whole,
            None if self.page.open.contains(&key) => Fold::Open,
            None => Fold::Closed,
        };
        self.rows.push(Row {
            depth,
            text: line.text,
            inks: line.inks,
            frame,
            at: match (step.does, is_part) {
                (Does::Call, true) => step.name_at(file),
                _ => step.span.start,
            },
            fold,
            key,
            opens_call,
            calls: opens_call.or(led.first().copied()),
            more,
            steps: step.count(),
            is_cut: said.is_cut,
        });
        if fold != Fold::Open {
            return;
        }
        match opens_call {
            Some(at) => {
                for &to in &self.page.called[&(frame, at)] {
                    self.into(to, depth + 1, self.page.called[&(frame, at)].len() > 1);
                }
            }
            // (it has the one thing in its own words)
            None => {
                match only.filter(|_| led.is_empty() && self.unsaid_apart(file, &said, own) == 0) {
                    Some(one) if one.does == Does::Cases => {
                        for part in &one.parts {
                            self.part(one, part, frame, depth + 1);
                        }
                    }
                    Some(one) => self.lay(std::slice::from_ref(one), frame, depth + 1),
                    None => self.lay_inner(own, frame, depth + 1, false),
                }
            }
        }
    }

    fn has_parts(step: &Step) -> bool {
        !step.parts.is_empty() || step.inner.iter().any(Self::has_parts)
    }

    /// The steps with parts that are in statements, the outermost of each.
    fn structures<'b>(steps: &'b [Step], out: &mut Vec<&'b Step>) {
        for step in steps {
            match step.parts.is_empty() {
                true => Self::structures(&step.inner, out),
                false => out.push(step),
            }
        }
    }

    /// How many steps a line doesn't say of those that aren't in something with parts.
    fn unsaid_apart(&self, file: &File, quote: &Quote, steps: &[Step]) -> usize {
        let of = steps
            .iter()
            .filter(|step| step.parts.is_empty())
            .map(|step| {
                let is_said = match step.does {
                    Does::Call => quote.names(file, step.name_at(file)),
                    _ => quote.says(step.span.start),
                };
                usize::from(step.is_step() && !is_said)
                    + self.unsaid_apart(file, quote, &step.inner)
            });
        of.sum()
    }

    /// The steps of what a call was opened to; each under its name when there are several.
    fn into(&mut self, frame: usize, depth: usize, one_of_several: bool) {
        let to = &self.page.frames[frame];
        let mut depth = depth;
        if one_of_several || to.by_name {
            let path = to
                .file
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            let line = to.file.line(to.function().name_at) + 1;
            let how = if to.by_name { "by name: " } else { "" };
            let text = format!("{how}{}  {path}:{line}", to.function().name);
            let at = to.function().name_at;
            self.said(frame, depth, at, text);
            depth += 1;
        }
        let before = self.rows.len();
        self.frame(frame, depth);
        if self.rows.len() == before {
            let at = to.function().name_at;
            self.said(frame, depth, at, "does nothing".to_string());
        }
    }

    /// Whether something in `steps` can end the function without the line showing it.
    fn fails_unsaid(quote: &Quote, steps: &[Step]) -> bool {
        steps.iter().any(|step| match step.does {
            Does::Fail => !quote.says(step.span.start),
            Does::Later | Does::Now | Does::Beside | Does::AtEnd => false,
            _ => {
                Self::fails_unsaid(quote, &step.inner)
                    || step
                        .parts
                        .iter()
                        .any(|part| Self::fails_unsaid(quote, &part.steps))
            }
        })
    }

    /// The words that `part` begins with, in at most `room`.
    fn head(&self, file: &File, step: &Step, part: &Part, room: usize) -> (Line, Quote) {
        let mut line = Line::default();
        let head = &part.head;
        let mut out = Vec::new();
        self.bodies(file, &step.inner, &mut out);
        let mut quote = Quote::new(file, head.text.clone(), &out);
        quote = match step.does {
            Does::Cases => quote.bare(),
            Does::If if !head.word.is_empty() && !head.word.starts_with("else") => quote.bare(),
            Does::Later => quote,
            _ => quote.bare_after_word(),
        };
        let word = match (step.does, head.word.as_str()) {
            (Does::If, word) if word.ends_with(" if") || word == "if" => {
                quote = quote.bare();
                word
            }
            (Does::Block, "") if quote.is_empty() => "{ … }",
            (_, word) => word,
        };
        if !word.is_empty() {
            line.push(word, Some(Ink::Word));
            if !quote.is_empty() {
                line.push(" ", None);
            }
        }
        let quote = quote.fit(file, room.saturating_sub(line.width()));
        let text = quote.to_string();
        // the word that the text itself begins with
        let begins = line.text.is_empty() || line.text.starts_with("else");
        let end = text.find(|c: char| !is_word(c)).unwrap_or(text.len());
        if begins && !matches!(step.does, Does::Cases | Does::Later) {
            line.push(&text[..end], Some(Ink::Word));
            line.push(&text[end..], None);
        } else {
            line.push(&text, None);
        }
        if !head.tail.is_empty() {
            let tail = Quote::new(file, head.tail.clone(), &[]);
            let tail = tail
                .bare_after_word()
                .fit(file, room.saturating_sub(line.width() + 3).max(8));
            line.push(&format!(" … {tail}"), None);
        }
        (line, quote)
    }

    /// `match`, `switch`: a row for the whole, and under it one for each case.
    fn cases(&mut self, step: &Step, frame: usize, depth: usize) {
        let file = self.file(frame);
        let room = self.room(depth);
        let first = step
            .parts
            .first()
            .map_or(step.span.end, |part| part.span.start);
        let mut bodies = Vec::new();
        self.bodies(file, &step.inner, &mut bodies);
        let of = Quote::new(file, step.span.start..first, &bodies).bare_after_word();
        let key = self.key(frame, &step.span);
        let is_open = self.page.open.contains(&key);
        let quote = of.fit(file, if is_open { room } else { room * 3 / 5 });
        let text = quote.to_string();
        let mut line = Line::default();
        let end = text.find(|c: char| !is_word(c)).unwrap_or(text.len());
        line.push(&text[..end], Some(Ink::Word));
        line.push(&text[end..], None);
        let cases = match step.parts.len() {
            1 => "  1 case".to_string(),
            cases => format!("  {cases} cases"),
        };
        line.push(&cases, Some(Ink::Dim));
        let mut more = 0;
        if !is_open {
            let groups = step
                .parts
                .iter()
                .map(|part| (&part.steps[..], (true, false)));
            let left = room.saturating_sub(line.width() + 3);
            let (named, unnamed) = self.named(file, groups.collect(), left);
            more = unnamed + self.unsaid(file, &quote, &step.inner);
            if !named.text.is_empty() {
                self.append(&mut line, named, " → ");
            }
            if more > 0 {
                line.push(&format!("  +{more}"), Some(Ink::Dim));
            }
        }
        let (mut now, mut later) = (Vec::new(), Vec::new());
        Self::calls(std::slice::from_ref(step), &mut now, &mut later);
        let mut all = now.iter().chain(&later).map(|it| it.name_at(file));
        self.rows.push(Row {
            depth,
            text: line.text,
            inks: line.inks,
            frame,
            at: step.span.start,
            fold: if is_open { Fold::Open } else { Fold::Closed },
            key,
            opens_call: None,
            calls: all.find(|&at| (self.leads)(file, at)),
            more,
            steps: step.count(),
            is_cut: quote.is_cut,
        });
        if is_open {
            let is_apart = |one: &&Step| {
                !step
                    .parts
                    .iter()
                    .any(|part| part.span.contains(&one.span.start))
            };
            let firsts: Vec<Step> = step.inner.iter().filter(is_apart).cloned().collect();
            if self.unsaid(file, &quote, &firsts) > 0 {
                self.lay_inner(&firsts, frame, depth + 1, false);
            }
            for part in &step.parts {
                self.part(step, part, frame, depth + 1);
            }
        }
    }

    /// `if`, `for`, `try`, a function handed on: a row for each part.
    fn parts(&mut self, step: &Step, frame: usize, depth: usize) {
        for part in &step.parts {
            self.part(step, part, frame, depth);
        }
    }

    fn part(&mut self, step: &Step, part: &Part, frame: usize, depth: usize) {
        let file = self.file(frame);
        let room = self.room(depth);
        let in_head = |one: &&Step| {
            let (text, tail) = (&part.head.text, &part.head.tail);
            text.contains(&one.span.start) || tail.contains(&one.span.start)
        };
        let firsts: Vec<Step> = step.inner.iter().filter(in_head).cloned().collect();
        let steps: usize = part.steps.iter().chain(&firsts).map(Step::count).sum();
        let key = self.key(frame, &part.span);
        let is_open = self.page.open.contains(&key);
        let least = if steps == 0 || is_open {
            room
        } else {
            room.saturating_sub(SUMMARY)
        };
        let (whole, _) = self.head(file, step, part, usize::MAX);
        let (mut line, quote) = self.head(file, step, part, least.min(room));
        let mut is_cut = quote.is_cut;
        let (mut now, mut later) = (Vec::new(), Vec::new());
        Self::calls(&firsts, &mut now, &mut later);
        Self::calls(&part.steps, &mut now, &mut later);
        let here = |step: &&&Step| (self.leads)(file, step.name_at(file));
        let calls = now
            .iter()
            .chain(&later)
            .find(here)
            .map(|it| it.name_at(file));
        let leads = calls.is_some();
        let mut more = 0;
        let mut fold = if is_open { Fold::Open } else { Fold::Closed };
        let mut opens_call = None;
        if part.steps.is_empty() && firsts.is_empty() {
            fold = Fold::Whole;
            self.worth(&mut line, file, step, part, room);
        } else if !is_open {
            // all of it, where that is short
            let mut all = Line::default();
            let is_short = self.inline(file, step, part, &mut all);
            let fits = whole.width() + 3 + all.width() <= room;
            let unsaid = self.unsaid(file, &quote, &firsts);
            if is_short && fits && unsaid == 0 {
                line = whole;
                is_cut = false;
                let between = match step.does {
                    Does::Beside | Does::AtEnd => " ",
                    _ => " → ",
                };
                match part.steps.is_empty() {
                    true => self.worth(&mut line, file, step, part, room),
                    false => self.append(&mut line, all, between),
                }
                let mut led = now.iter().chain(&later).filter(here);
                // (nothing more is in it than the one call that it says)
                opens_call = calls.filter(|_| led.next().is_some() && led.next().is_none());
                fold = match opens_call {
                    Some(at) if self.page.called.contains_key(&(frame, at)) => Fold::Open,
                    None if !leads => Fold::Whole,
                    _ => Fold::Closed,
                };
            } else {
                let left = room.saturating_sub(line.width() + 3);
                let groups = vec![(&part.steps[..], (false, step.does == Does::Later))];
                let (named, unnamed) = self.named(file, groups, left);
                more = unnamed + unsaid;
                if !named.text.is_empty() {
                    self.append(&mut line, named, " → ");
                }
                if more > 0 {
                    line.push(&format!("  +{more}"), Some(Ink::Dim));
                }
            }
        }
        let at = match step.does {
            // (`else` begins behind the brace)
            _ if part.head.text.is_empty() => part.span.start,
            _ => part.head.text.start,
        };
        self.rows.push(Row {
            depth,
            text: line.text,
            inks: line.inks,
            frame,
            at,
            fold,
            key,
            opens_call,
            calls,
            more,
            steps,
            is_cut,
        });
        if let Some(at) = opens_call {
            let to = self.page.called.get(&(frame, at));
            for &one in to.into_iter().flatten() {
                self.into(one, depth + 1, to.is_some_and(|to| to.len() > 1));
            }
        } else if fold == Fold::Open {
            // (what the head says has no row of its own, but for what leads somewhere)
            let is_worth = |step: &Step| {
                let (mut now, mut later) = (Vec::new(), Vec::new());
                Self::calls(std::slice::from_ref(step), &mut now, &mut later);
                now.iter().chain(&later).any(|it| here(&it))
                    || self.unsaid(file, &quote, std::slice::from_ref(step)) > 0
            };
            let worth = firsts.iter().filter(|step| is_worth(step)).cloned();
            // (`do … while` asks after it did)
            let of_each = Self::after_each(file, step, part);
            let is_tail = |step: &Step| {
                part.head.tail.contains(&step.span.start) || of_each.contains(&step.span.start)
            };
            let (tail, head): (Vec<Step>, Vec<Step>) = worth.partition(is_tail);
            self.lay_inner(&head, frame, depth + 1, false);
            self.lay(&part.steps, frame, depth + 1);
            self.lay_inner(&tail, frame, depth + 1, false);
        }
    }

    /// Says of a part without steps what it is worth, or that it does nothing.
    fn worth(&self, line: &mut Line, file: &File, step: &Step, part: &Part, room: usize) {
        if matches!(
            step.does,
            Does::If | Does::Cases | Does::Loop | Does::Later | Does::Try
        ) {
            let left = room.saturating_sub(line.width() + 3);
            let value = Self::value(file, part);
            let (does, ink) = match value.is_empty() {
                true if part.falls => ("goes on into the next".to_string(), Some(Ink::Dim)),
                true => ("nothing".to_string(), Some(Ink::Dim)),
                false => (value.fit(file, left).to_string(), None),
            };
            if does.width() <= left {
                line.push(" → ", Some(Ink::Dim));
                line.push(&does, ink);
            }
        }
    }

    /// What a part without steps is worth: `else { -1 }`.
    fn value(file: &File, part: &Part) -> Quote {
        let body = part.head.text.end.max(part.span.start)..part.span.end;
        let text = &file.text[body.clone()];
        let own = text.trim_start_matches(|c: char| c.is_whitespace() || "{:=>-".contains(c));
        let from = body.end - own.len();
        // (a `-` that stands before a number is a part of it)
        let from = match text[..from - body.start].ends_with('-') {
            true => from - 1,
            false => from,
        };
        let own =
            file.text[from..body.end].trim_end_matches(|c: char| c.is_whitespace() || c == '}');
        let quote = Quote::new(file, from..from + own.len(), &[]);
        match quote.to_string().contains(|c| is_word(c) || c == '"') {
            true => quote,
            false => Quote::default(),
        }
    }

    /// Of a loop that begins `for (first; while; then)`, where `then` is: it comes after the body.
    fn after_each(file: &File, step: &Step, part: &Part) -> Range<usize> {
        let head = part.head.text.clone();
        let mut ends = file.text[head.clone()].rmatch_indices(';');
        match (step.does, ends.next(), ends.next()) {
            (Does::Loop, Some((last, _)), Some(_)) => head.start + last..head.end,
            _ => 0..0,
        }
    }

    fn append(&self, line: &mut Line, more: Line, between: &str) {
        line.push(between, Some(Ink::Dim));
        let from = line.text.len();
        line.text += &more.text;
        let inks = more.inks.into_iter();
        line.inks
            .extend(inks.map(|(span, ink)| (span.start + from..span.end + from, ink)));
    }

    /// Says all that `part` does; `false` when that isn't short.
    fn inline(&self, file: &File, step: &Step, part: &Part, line: &mut Line) -> bool {
        const FEW: usize = 2;
        if part.steps.len() > FEW || part.steps.iter().any(|one| !one.parts.is_empty()) {
            return false;
        }
        if step.does == Does::Later {
            line.push("later: ", Some(Ink::Word));
        }
        for (index, one) in part.steps.iter().enumerate() {
            let mut out = Vec::new();
            self.bodies(file, &one.inner, &mut out);
            if !out.is_empty() || matches!(one.does, Does::Maybe | Does::Fail) {
                return false;
            }
            if index > 0 {
                line.push(", ", None);
            }
            let quote = Quote::new(file, one.span.clone(), &[]);
            let from = line.text.len();
            let text = quote.to_string();
            let end = match one.does {
                Does::Exit => text.find(|c: char| !is_word(c)).unwrap_or(text.len()),
                _ => 0,
            };
            line.push(&text[..end], (end > 0).then_some(Ink::Out));
            line.push(&text[end..], None);
            let (mut now, mut later) = (Vec::new(), Vec::new());
            Self::calls(std::slice::from_ref(one), &mut now, &mut later);
            for call in now.iter().chain(&later) {
                let at = call.name_at(file);
                if let Some(place) = quote.place(at).filter(|_| (self.leads)(file, at)) {
                    let end = place + call.called.end - at;
                    line.inks.push((from + place..from + end, Ink::Here));
                }
            }
        }
        true
    }

    /// Names what matters most in `groups` of steps (each with whether it is sure that they run, and
    /// that they run here) in at most `room`, and how many steps that leaves out.
    fn named(
        &self,
        file: &File,
        groups: Vec<(&[Step], (bool, bool))>,
        room: usize,
    ) -> (Line, usize) {
        let mut items = Vec::new();
        let mut all = 0;
        for (steps, state) in groups {
            self.items(file, steps, state, 0, &mut items);
            all += steps.iter().map(Step::count).sum::<usize>();
        }
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|&index| (items[index].rank, index));
        let mut chosen: Vec<(usize, bool)> = Vec::new();
        let tell = |chosen: &[(usize, bool)]| {
            let mut line = Line::default();
            let mut was_later = false;
            for (index, &(at, is_short)) in chosen.iter().enumerate() {
                let item: &Item = &items[at];
                if index > 0 {
                    line.push(", ", None);
                }
                if item.is_later && !was_later {
                    line.push("later: ", Some(Ink::Word));
                } else if was_later && !item.is_later {
                    line.push("then ", Some(Ink::Word));
                }
                was_later = item.is_later;
                if item.is_maybe {
                    line.push("maybe ", Some(Ink::Word));
                }
                let text = item.short.as_ref().filter(|_| is_short);
                line.push(text.unwrap_or(&item.text), item.ink);
            }
            line
        };
        let left_out = |chosen: &[(usize, bool)]| {
            let says = |&(at, is_short): &(usize, bool)| match is_short {
                true => 1,
                false => items[at].says,
            };
            all.saturating_sub(chosen.iter().map(says).sum::<usize>())
        };
        for index in order {
            let same = |&(at, _): &(usize, bool)| {
                let (a, b) = (&items[at], &items[index]);
                (&a.text, a.is_maybe, a.is_later) == (&b.text, b.is_maybe, b.is_later)
            };
            let is_said = |&(at, is_short): &(usize, bool)| {
                !is_short && items[index].quoted_by.as_ref() == Some(&items[at].span)
            };
            if chosen.iter().any(|one| same(one) || is_said(one)) {
                continue;
            }
            for is_short in [false, true] {
                let mut next = chosen.clone();
                next.push((index, is_short));
                next.sort_by_key(|&(at, _)| (items[at].at, at));
                let more = match left_out(&next) {
                    0 => 0,
                    more => format!("  +{more}").len(),
                };
                if tell(&next).width() + more <= room {
                    chosen = next;
                    break;
                }
                if items[index].short.is_none() {
                    break;
                }
            }
        }
        (tell(&chosen), left_out(&chosen))
    }

    /// What `steps` have to be named by a closed row.
    fn items(
        &self,
        file: &File,
        steps: &[Step],
        (maybe, later): (bool, bool),
        deep: usize,
        out: &mut Vec<Item>,
    ) {
        let mut maybe = maybe;
        for step in steps {
            let at = match step.does {
                Does::Call => step.name_at(file),
                _ => step.span.start,
            };
            let mut item = |text: String, ink, rank: usize, says| {
                let words = || text.chars().take_while(|&c| is_word(c)).collect::<String>();
                let is_exit = step.does == Does::Exit && text.contains(' ');
                out.push(Item {
                    at,
                    short: is_exit.then(|| format!("{} …", words())),
                    text,
                    ink,
                    rank: rank * 8 + deep.min(7) + if later { 8 } else { 0 },
                    is_maybe: maybe,
                    is_later: later,
                    says,
                    span: step.span.clone(),
                    quoted_by: None,
                });
            };
            let quoted = |most: usize| {
                let mut bodies = Vec::new();
                self.bodies(file, &step.inner, &mut bodies);
                let quote = Quote::new(file, step.span.clone(), &bodies).fit(file, most);
                // (one whose end is cut off isn't said)
                let says = usize::from(step.is_step() && !quote.is_cut)
                    + step.inner.iter().map(Step::count).sum::<usize>()
                    - self.unsaid(file, &quote, &step.inner);
                (quote, says)
            };
            // what a quote says needs no naming
            let mut said = None;
            match step.does {
                Does::Exit => {
                    let (quote, says) = quoted(26);
                    item(quote.to_string(), Some(Ink::Out), 0, says);
                    said = Some(quote);
                }
                Does::Set => {
                    let (quote, says) = quoted(24);
                    item(quote.to_string(), None, 2, says);
                    said = Some(quote);
                }
                // (what it calls says more)
                Does::Value if step.inner.iter().any(|one| one.span == step.span) => {}
                Does::Value => {
                    let (quote, says) = quoted(20);
                    item(quote.to_string(), None, 3, says);
                    said = Some(quote);
                }
                Does::Fail => item("can fail".into(), Some(Ink::Word), 1, 0),
                Does::Call => {
                    let name_at = step.name_at(file);
                    let is_here = (self.leads)(file, name_at);
                    let called = &file.text[step.called.clone()];
                    let mut text: String = called.split_whitespace().collect();
                    if text.width() > 22 || text.contains(['(', '[', '{', '"']) {
                        let name = file.text[name_at..].chars();
                        text = name.take_while(|&c| is_word(c)).collect();
                    }
                    if file.text[step.called.end..].starts_with('!') {
                        text.push('!');
                    }
                    // small helpers on a value: they get nothing, and somebody takes the result;
                    // or they go on from another call
                    let goes_on = step.inner.first().is_some_and(|one| {
                        one.does == Does::Call && one.span.start == step.span.start
                    });
                    let given = &file.text[step.called.end..step.span.end];
                    let given =
                        given.trim_matches(|c: char| c.is_whitespace() || "()!?".contains(c));
                    let is_method = step.called.start < name_at;
                    let rank = match () {
                        _ if is_here => 0,
                        _ if deep_in_statement(deep) && is_method && given.is_empty() => 4,
                        _ if goes_on => 4,
                        _ => 2,
                    };
                    item(text, is_here.then_some(Ink::Here), rank, 1);
                }
                _ => {}
            }
            // what is in it
            let inner = match step.does {
                Does::Around => deep,
                _ => deep + IN_STATEMENT,
            };
            let is_maybe = maybe || step.does == Does::Maybe;
            let from = out.len();
            self.items(file, &step.inner, (is_maybe, later), inner, out);
            if let Some(said) = said {
                let mut inside = out.split_off(from);
                inside.retain(|item| item.ink == Some(Ink::Here) || !said.says(item.at));
                for item in inside.iter_mut().filter(|item| said.says(item.at)) {
                    item.quoted_by = Some(step.span.clone());
                }
                out.append(&mut inside);
            }
            for part in &step.parts {
                let (may, after) = state(step.does);
                let state = match step.does {
                    Does::Later => (may, after),
                    _ => (maybe || may, later || after),
                };
                self.items(file, &part.steps, state, deep + 1, out);
            }
            // after a way out that may have been taken, nothing is certain
            maybe |= flow(file, std::slice::from_ref(step)).may && !only_fails(step);
        }
    }
}

/// Of the parts of a step: whether it isn't sure that one runs, and whether it does so later.
fn state(does: Does) -> (bool, bool) {
    match does {
        Does::Later | Does::Beside | Does::AtEnd => (false, true),
        Does::Block | Does::Now => (false, false),
        _ => (true, false),
    }
}

/// How much deeper than its statement something in it is.
const IN_STATEMENT: usize = 1;

fn deep_in_statement(deep: usize) -> bool {
    !deep.is_multiple_of(8)
}

/// Whether `step` can leave the function only by failing: `can fail` says that.
fn only_fails(step: &Step) -> bool {
    let is_exit = |step: &Step| step.does == Does::Exit;
    fn any(step: &Step, is: &dyn Fn(&Step) -> bool) -> bool {
        is(step)
            || step.below().any(|one| {
                !matches!(
                    one.does,
                    Does::Later | Does::Now | Does::Beside | Does::AtEnd
                ) && any(one, is)
            })
    }
    !any(step, &is_exit)
}
