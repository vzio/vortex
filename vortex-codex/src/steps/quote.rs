//! A piece of code said in one line, as wide as there is room.
//!
//! It is the text itself, without comments and line breaks. Where it is too long, what stands
//! between brackets gives way first, the innermost first, and says so with `…`: an operator or a
//! `!` that is outside is never lost, so that a condition doesn't turn round. Only when that isn't
//! enough is its end cut off.

use std::ops::Range;

use vortex_core::unicode::width::UnicodeWidthChar;

use super::File;

/// A line made of the text of a file.
#[derive(Debug, Clone, Default)]
pub struct Quote {
    /// Each character, and where it is in the file; what stands for something left out has no place.
    signs: Vec<(char, Option<usize>)>,
    /// Its end is cut off.
    pub is_cut: bool,
}

const LEFT_OUT: char = '…';
/// So much of a long text in quotes stays.
const TEXT: usize = 12;

fn width(signs: &[(char, Option<usize>)]) -> usize {
    signs.iter().map(|(c, _)| c.width().unwrap_or(0)).sum()
}

fn closes(open: char) -> Option<char> {
    Some(match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        _ => return None,
    })
}

impl Quote {
    /// The text of `span` in `file` without what is at `out` (which becomes `…`).
    pub fn new(file: &File, span: Range<usize>, out: &[Range<usize>]) -> Self {
        let mut signs: Vec<(char, Option<usize>)> = Vec::new();
        let comments = file.comments.iter().chain(&file.types);
        let mut gone: Vec<(&Range<usize>, bool)> = comments.map(|span| (span, false)).collect();
        gone.retain(|(it, _)| span.start <= it.start && it.end <= span.end && **it != span);
        gone.extend(out.iter().map(|span| (span, true)));
        gone.sort_by_key(|(span, _)| (span.start, std::cmp::Reverse(span.end)));
        let mut gone = gone.into_iter().peekable();
        let mut skip = span.start;
        for (at, c) in file.text[span.clone()].char_indices() {
            let at = span.start + at;
            while let Some((it, says)) = gone.next_if(|(it, _)| it.start <= at) {
                if it.end > skip.max(at) {
                    skip = it.end;
                    if says {
                        signs.push((LEFT_OUT, None));
                    } else {
                        // (the sign before a type goes with it)
                        while signs.last().is_some_and(|(c, _)| *c == ' ') {
                            signs.pop();
                        }
                        if signs.last().is_some_and(|(c, _)| *c == ':') {
                            signs.pop();
                        }
                        signs.push((' ', None));
                    }
                }
            }
            if at < skip {
                continue;
            }
            // (the spaces of a text are what it says)
            let in_text = || file.texts.iter().any(|text| text.contains(&at));
            if c == ' ' && signs.last().is_some_and(|(c, _)| *c == ' ') && in_text() {
                signs.push((c, Some(at)));
                continue;
            }
            if c.is_whitespace() {
                let last = signs.last();
                if last.is_some_and(|(c, _)| *c != ' ') {
                    signs.push((' ', (c != '\n').then_some(at)));
                } else if c == '\n' {
                    if let Some(last) = signs.last_mut() {
                        last.1 = None;
                    }
                }
                continue;
            }
            signs.push((c, Some(at)));
        }
        let mut quote = Self {
            signs,
            is_cut: false,
        };
        quote.tidy();
        quote
    }

    /// Takes out what only the line breaks needed: `foo( a, b, )`.
    fn tidy(&mut self) {
        let mut signs: Vec<(char, Option<usize>)> = Vec::with_capacity(self.signs.len());
        for (at, &(c, place)) in self.signs.iter().enumerate() {
            let next = self.signs.get(at + 1).map(|it| it.0);
            let broken = c == ' ' && place.is_none();
            if broken {
                let last = signs.last().map(|it| it.0);
                let after_open = last.is_some_and(|c| matches!(c, '(' | '['));
                let before_end = next.is_some_and(|c| matches!(c, ')' | ']' | '.' | '?'));
                if after_open || before_end {
                    continue;
                }
            }
            if matches!(c, ')' | ']') {
                while signs.last().is_some_and(|(c, _)| *c == ',') {
                    signs.pop();
                }
            }
            signs.push((c, place));
        }
        while signs
            .last()
            .is_some_and(|(c, _)| matches!(c, ' ' | ';' | ','))
        {
            signs.pop();
        }
        self.signs = signs;
    }

    /// Without the brackets around all of it, and without what opens a block at its end.
    pub fn bare(mut self) -> Self {
        loop {
            while self
                .signs
                .last()
                .is_some_and(|(c, _)| matches!(c, ' ' | '{' | ':' | '?'))
            {
                self.signs.pop();
            }
            let all = self.signs.len();
            if all < 2 || self.signs[0].0 != '(' || self.end_of(0) != Some(all - 1) {
                return self;
            }
            self.signs.pop();
            self.signs.remove(0);
        }
    }

    /// `if (a)` as `if a`.
    pub fn bare_after_word(mut self) -> Self {
        let mut quote = std::mem::take(&mut self.signs);
        while quote
            .last()
            .is_some_and(|(c, _)| matches!(c, ' ' | '{' | ':'))
        {
            quote.pop();
        }
        self.signs = quote;
        let word = self
            .signs
            .iter()
            .take_while(|(c, _)| c.is_alphabetic())
            .count();
        let open = word + usize::from(self.signs.get(word).is_some_and(|it| it.0 == ' '));
        let is_open = self.signs.get(open).is_some_and(|it| it.0 == '(');
        if word > 0 && is_open && self.end_of(open) == Some(self.signs.len() - 1) {
            self.signs.pop();
            self.signs[open] = (' ', None);
            if open > word {
                self.signs.remove(open);
            }
        }
        self
    }

    /// Where the bracket that opens at `at` is closed.
    fn end_of(&self, at: usize) -> Option<usize> {
        let close = closes(self.signs[at].0)?;
        let mut deep = 0;
        let mut text = None;
        for (index, &(c, _)) in self.signs.iter().enumerate().skip(at) {
            match text {
                Some(sign) => {
                    let escaped = self.signs[index - 1].0 == '\\';
                    if c == sign && !escaped {
                        text = None;
                    }
                    continue;
                }
                None if c == '"' || c == '`' => {
                    text = Some(c);
                    continue;
                }
                None => {}
            }
            if c == self.signs[at].0 {
                deep += 1;
            } else if c == close {
                deep -= 1;
                if deep == 0 {
                    return Some(index);
                }
            }
        }
        None
    }

    pub fn width(&self) -> usize {
        width(&self.signs)
    }

    pub fn is_empty(&self) -> bool {
        self.signs.is_empty()
    }

    /// Whether what is at `at` in the file is said.
    pub fn says(&self, at: usize) -> bool {
        self.signs.iter().any(|(_, place)| *place == Some(at))
    }

    /// Whether the name at `at` in the file is said, all of it.
    pub fn names(&self, file: &File, at: usize) -> bool {
        self.says(at) && self.says(at + file.name_from(at).len().max(1) - 1)
    }

    /// Where the character at `at` of the file is, in bytes of the line.
    pub fn place(&self, at: usize) -> Option<usize> {
        let index = self
            .signs
            .iter()
            .position(|(_, place)| *place == Some(at))?;
        Some(self.signs[..index].iter().map(|(c, _)| c.len_utf8()).sum())
    }

    /// Makes it at most `room` wide.
    pub fn fit(mut self, file: &File, room: usize) -> Self {
        self.shorten_texts(file, room);
        while self.width() > room {
            if !self.leave_out(room) {
                self.cut(room);
                break;
            }
        }
        self
    }

    /// The long texts in quotes keep their beginning.
    fn shorten_texts(&mut self, file: &File, room: usize) {
        while self.width() > room {
            let of = |text: &Range<usize>| {
                let is_in = |it: &(char, Option<usize>)| it.1.is_some_and(|at| text.contains(&at));
                let from = self.signs.iter().position(is_in)?;
                let to = self.signs.iter().rposition(is_in)? + 1;
                let is_whole = !self.signs[from..to].iter().any(|(c, _)| *c == LEFT_OUT);
                (is_whole && to - from > TEXT + 4).then_some((to - from, from, to))
            };
            let first = self.signs.iter().find_map(|(_, at)| *at).unwrap_or(0);
            let last = self.signs.iter().rev().find_map(|(_, at)| *at).unwrap_or(0);
            let texts = file.texts.iter();
            let here = texts.filter(|text| first <= text.start && text.end <= last + 1);
            let Some((_, from, to)) = here.filter_map(of).max() else {
                return;
            };
            let over = self.width() - room;
            let keep = (to - from).saturating_sub(over + 2).max(TEXT);
            // (the sign that ends it stays)
            self.signs.splice(from + keep..to - 1, [(LEFT_OUT, None)]);
        }
    }

    /// Leaves out what is in one pair of brackets, or its end; `false` when nothing is left to be.
    fn leave_out(&mut self, room: usize) -> bool {
        let mut groups = Vec::new();
        for at in 0..self.signs.len() {
            if closes(self.signs[at].0).is_none() || self.in_text(at) {
                continue;
            }
            if let Some(end) = self.end_of(at) {
                groups.push((at, end));
            }
        }
        // (one or two signs aren't worth it)
        let is_long = |&(from, to): &(usize, usize)| width(&self.signs[from + 1..to]) > 3;
        groups.retain(is_long);
        let all = groups.clone();
        let is_inner = |&(from, to): &(usize, usize)| !all.iter().any(|&(a, b)| from < a && b < to);
        groups.retain(is_inner);
        let Some(&(from, to)) = groups.iter().max_by_key(|(from, to)| to - from) else {
            return false;
        };
        // its last parts go first
        let over = self.width() - room;
        let mut keep = from + 1;
        for at in (from + 1..to).rev() {
            let gone = width(&self.signs[at + 1..to]);
            if self.signs[at].0 == ',' && gone >= over + 2 && !self.in_text(at) {
                keep = at + 1;
                break;
            }
        }
        let gone = match keep > from + 1 {
            true => vec![(' ', None), (LEFT_OUT, None)],
            false => vec![(LEFT_OUT, None)],
        };
        self.signs.splice(keep..to, gone);
        true
    }

    fn in_text(&self, at: usize) -> bool {
        let mut text = None;
        for index in 0..at {
            let c = self.signs[index].0;
            match text {
                Some(sign) if c == sign && self.signs[index - 1].0 != '\\' => text = None,
                None if c == '"' || c == '`' => text = Some(c),
                _ => {}
            }
        }
        text.is_some()
    }

    fn cut(&mut self, room: usize) {
        let mut used = 0;
        let mut keep = 0;
        for (c, _) in &self.signs {
            used += c.width().unwrap_or(0);
            if used + 1 > room {
                break;
            }
            keep += 1;
        }
        self.signs.truncate(keep);
        while self.signs.last().is_some_and(|(c, _)| *c == ' ') {
            self.signs.pop();
        }
        while self.signs.last().is_some_and(|(c, _)| *c == LEFT_OUT) {
            self.signs.pop();
        }
        self.signs.push((LEFT_OUT, None));
        self.is_cut = true;
    }
}

impl std::fmt::Display for Quote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.signs.iter().try_for_each(|(c, _)| write!(f, "{c}"))
    }
}
