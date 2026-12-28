//! The steps of a file's functions, from the marks of its language's `steps.scm`.
//!
//! A mark is a part of the text with a meaning, and its named parts. The marks that are in another
//! are steps in it: what a branch or a loop does, which calls a statement makes.

use std::ops::Range;
use std::path::Path;

use vortex_core::syntax::{Loader, QueryMatchIterEvent};
use vortex_core::{Rope, Syntax};

use super::{Does, File, Function, Head, Part, Step};

/// What a mark says of its text. (Of two marks on the same text, the first here is the outer one.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum What {
    Definition,
    Else,
    Case,
    Compiled,
    Maybe,
    Around,
    Value,
    Now,
    Function,
    Beside,
    AtEnd,
    Block,
    Exit,
    Set,
    New,
    Fail,
    Loop,
    If,
    Cases,
    Try,
    Call,
    Comment,
    Text,
    Type,
}

#[derive(Debug, Clone, Copy, Default)]
struct Kind {
    what: Option<What>,
    /// `@case.falls`, `@cases.whole`.
    more: bool,
}

fn kind(capture: &str) -> Kind {
    let more = capture.contains('.');
    let what = Some(match capture {
        "function" => What::Function,
        "now" => What::Now,
        "statement" => What::Around,
        "beside" => What::Beside,
        "at-end" => What::AtEnd,
        "else" => What::Else,
        "compiled" => What::Compiled,
        "block" => What::Block,
        "case" | "case.falls" => What::Case,
        "exit" => What::Exit,
        "set" => What::Set,
        "new" => What::New,
        "maybe" => What::Maybe,
        "result" => What::Value,
        "fail" => What::Fail,
        "loop" => What::Loop,
        "if" => What::If,
        "cases" | "cases.whole" => What::Cases,
        "try" => What::Try,
        "call" => What::Call,
        "definition" => What::Definition,
        "comment" => What::Comment,
        "text" => What::Text,
        "type" => What::Type,
        _ => return Kind::default(),
    });
    Kind { what, more }
}

#[derive(Debug, Clone, Default)]
struct Pieces {
    name: Option<Range<usize>>,
    body: Option<Range<usize>>,
    condition: Option<Range<usize>>,
    pattern: Option<Range<usize>>,
    called: Option<Range<usize>>,
}

#[derive(Debug)]
struct Node {
    what: What,
    more: bool,
    span: Range<usize>,
    pieces: Pieces,
    kids: Vec<Node>,
}

/// The words of languages that a step must stand for.
const WORDS: &[&str] = &[
    "if", "elif", "elsif", "unless", "guard", "for", "while", "loop", "do", "repeat", "until",
    "return", "throw", "raise", "break", "continue", "goto", "switch", "match", "select", "when",
    "catch", "except", "finally", "defer", "errdefer", "go", "+=", "-=", "*=", "/=", "%=", "|=",
    "&=", "^=", "<<=", ">>=", "||=", "&&=", "??=", "++", "--",
];

impl File {
    /// Reads `text`, the file at `path`; `None` when its language doesn't tell the steps.
    pub fn read(loader: &Loader, path: &Path, text: &Rope) -> Option<Self> {
        let language = loader.language_for_filename(path)?;
        loader.steps_query(language)?;
        let syntax = Syntax::new(text.slice(..), language, loader).ok()?;
        let mut file = Self {
            path: path.to_path_buf(),
            text: text.to_string(),
            ..Self::default()
        };
        let breaks = file.text.match_indices('\n').map(|(at, _)| at + 1);
        file.lines = std::iter::once(0).chain(breaks).collect();
        let mut marks = Vec::new();
        let mut matches = syntax.steps(text.slice(..), loader);
        while let Some(event) = matches.next() {
            let QueryMatchIterEvent::Match(found) = event else {
                continue;
            };
            let Some(query) = loader.steps_query(matches.current_language()) else {
                continue;
            };
            let mut whole = Vec::new();
            let mut pieces = Pieces::default();
            for node in found.nodes.iter() {
                let range = node.node.byte_range();
                let range = range.start as usize..range.end as usize;
                let capture = query.capture_name(node.capture);
                let piece = match capture {
                    "name" => &mut pieces.name,
                    "body" => &mut pieces.body,
                    "condition" => &mut pieces.condition,
                    "pattern" => &mut pieces.pattern,
                    "called" => &mut pieces.called,
                    _ => {
                        let kind = kind(capture);
                        whole.extend(kind.what.map(|what| (what, kind.more, range)));
                        continue;
                    }
                };
                // (one that several nodes make up)
                match piece {
                    Some(piece) => {
                        piece.start = piece.start.min(range.start);
                        piece.end = piece.end.max(range.end);
                    }
                    None => *piece = Some(range),
                }
            }
            for (what, more, mut span) in whole {
                // (what an attribute says holds for what stands after it)
                if let (What::Compiled, Some(body)) = (what, &pieces.body) {
                    span.end = span.end.max(body.end);
                }
                match what {
                    What::Comment => file.comments.push(span),
                    What::Text => file.texts.push(span),
                    What::Type => file.types.push(span),
                    _ => marks.push(Node {
                        what,
                        more,
                        span,
                        pieces: pieces.clone(),
                        kids: Vec::new(),
                    }),
                }
            }
        }
        drop(matches);
        for spans in [&mut file.comments, &mut file.texts, &mut file.types] {
            spans.sort_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
            spans.dedup();
        }
        let (words, broken) = words(&syntax);
        let definitions = marks.iter().filter(|mark| mark.what == What::Definition);
        file.definitions = definitions.map(|mark| mark.span.clone()).collect();
        let nodes = nested(marks);
        file.define(&nodes, &words, &broken);
        file.functions.sort_by_key(|it| it.span.start);
        Some(file)
    }

    fn define(&mut self, nodes: &[Node], words: &[(usize, &'static str)], broken: &[usize]) {
        for node in nodes {
            if let (What::Function, Some(name), Some(body)) =
                (node.what, &node.pieces.name, &node.pieces.body)
            {
                let steps = self.steps(&node.kids, body);
                let words = words_in(words, body);
                let is_defined = |at: usize| {
                    let mut within = self.definitions.iter();
                    within.any(|it| body.start <= it.start && it.contains(&at))
                };
                let unread = words
                    .iter()
                    .filter(|(at, word)| !self.is_read(&steps, *at, word) && !is_defined(*at));
                self.functions.push(Function {
                    name: self.text[name.clone()].to_string(),
                    name_at: name.start,
                    span: node.span.clone(),
                    body: body.clone(),
                    unread: unread.copied().collect(),
                    is_broken: broken.iter().any(|at| node.span.contains(at)),
                    steps,
                });
            }
            self.define(&node.kids, words, broken);
        }
    }

    /// The steps that `nodes` say, of those in `range`.
    fn steps(&self, nodes: &[Node], range: &Range<usize>) -> Vec<Step> {
        let mut steps = Vec::new();
        for node in nodes {
            if range.start <= node.span.start && node.span.end <= range.end {
                self.step(node, &mut steps);
            } else if node.span.start <= range.start && range.end <= node.span.end {
                // (the function whose body it is, called where it is written)
                steps.append(&mut self.steps(&node.kids, range));
            }
        }
        steps
    }

    /// The steps of `node` outside of `parts`.
    fn inner(&self, node: &Node, parts: &[Part]) -> Vec<Step> {
        let mut steps = Vec::new();
        for kid in &node.kids {
            if matches!(kid.what, What::Else | What::Case) {
                continue;
            }
            let is_in =
                |part: &Part| part.span.start <= kid.span.start && kid.span.end <= part.span.end;
            let in_head = |part: &Part| {
                part.head.text.start <= kid.span.start && kid.span.end <= part.head.text.end
                    || part.head.tail.start <= kid.span.start && kid.span.end <= part.head.tail.end
            };
            let is_around = |part: &Part| {
                let body = part.head.text.end.max(part.span.start)..part.span.end;
                kid.span.start < body.start && body.end <= kid.span.end && !body.is_empty()
            };
            if matches!(kid.what, What::Now | What::Call | What::Function)
                && parts.iter().any(is_around)
            {
                steps.append(&mut self.inner(kid, parts));
            } else if !parts.iter().any(|part| is_in(part) && !in_head(part)) {
                self.step(kid, &mut steps);
            }
        }
        steps
    }

    fn step(&self, node: &Node, out: &mut Vec<Step>) {
        let mut step = Step {
            does: Does::Call,
            span: node.span.clone(),
            called: 0..0,
            inner: Vec::new(),
            parts: Vec::new(),
            is_whole: false,
        };
        step.does = match node.what {
            What::Call => Does::Call,
            What::Exit => Does::Exit,
            What::Set => Does::Set,
            What::New => Does::New,
            What::Value => Does::Value,
            What::If => Does::If,
            What::Cases => Does::Cases,
            What::Loop => Does::Loop,
            What::Try => Does::Try,
            What::Block => Does::Block,
            What::Compiled => Does::Compiled,
            What::Function => Does::Later,
            What::Now => Does::Now,
            What::Around => Does::Around,
            What::Beside => Does::Beside,
            What::AtEnd => Does::AtEnd,
            What::Fail => Does::Fail,
            What::Maybe => Does::Maybe,
            // (alone, it is a part of nothing that is known: what it does is still told)
            What::Else | What::Case => Does::Block,
            What::Definition | What::Comment | What::Text | What::Type => return,
        };
        match step.does {
            Does::Call => {
                step.called = node.pieces.called.clone().unwrap_or(node.span.clone());
                step.inner = self.inner(node, &[]);
            }
            // (it is in the place of what it is a part of)
            Does::Maybe | Does::Fail => {
                step.inner = self.inner(node, &[]);
                if step.does == Does::Maybe && step.inner.is_empty() {
                    return;
                }
                if step.does == Does::Fail {
                    out.append(&mut step.inner);
                    step.span.start = step.span.end - 1;
                }
            }
            Does::Exit | Does::Set | Does::New => step.inner = self.inner(node, &[]),
            Does::Value | Does::Around => {
                step.inner = self.inner(node, &[]);
                if step.does == Does::Around {
                    let text = &self.text[step.span.clone()];
                    step.span.end = step.span.start + text.trim_end_matches([';', ' ', '\n']).len();
                    if step.inner.is_empty() {
                        return;
                    }
                }
                // (what is only one other thing is that thing)
                let is_same = |one: &Step| {
                    one.span == step.span && (step.does == Does::Around || !one.parts.is_empty())
                };
                if step.inner.len() == 1 && is_same(&step.inner[0]) {
                    out.append(&mut step.inner);
                    return;
                }
            }
            Does::Cases => {
                step.is_whole = node.more;
                for kid in node.kids.iter().filter(|kid| kid.what == What::Case) {
                    let (part, mut heads) = self.part(kid);
                    step.parts.push(part);
                    step.inner.append(&mut heads);
                }
                let mut own = self.inner(node, &step.parts);
                own.append(&mut step.inner);
                step.inner = own;
            }
            Does::Later => {
                let (mut part, heads) = self.part(node);
                step.inner = heads;
                if let Some(name) = &node.pieces.name {
                    // (a function that has its own name says it in its head)
                    if !(part.head.text.start <= name.start && name.end <= part.head.text.end) {
                        part.head.word = format!("{}:", &self.text[name.clone()]);
                    }
                }
                step.parts.push(part);
            }
            _ => {
                step.parts.push(self.part(node).0);
                self.others(node, &mut step);
                let mut own = self.inner(node, &step.parts);
                own.append(&mut step.inner);
                step.inner = own;
            }
        }
        // a name for a function says it in the function's head: `const read = async () =>`
        if matches!(step.does, Does::New | Does::Set) && step.inner.len() == 1 {
            let rest = |one: &Step| self.text[one.span.end..step.span.end].trim_matches([';', ' ']);
            if step.inner[0].does == Does::Later && rest(&step.inner[0]).is_empty() {
                let mut inner = step.inner.remove(0);
                inner.span = step.span;
                inner.parts[0].span.start = inner.span.start;
                inner.parts[0].head.text.start = inner.span.start;
                inner.parts[0].head.word.clear();
                out.push(inner);
                return;
            }
        }
        out.push(step);
    }

    /// `node` as a part of a step: its own first one, a case, an `else`; and what happens in the
    /// words that it begins with.
    fn part(&self, node: &Node) -> (Part, Vec<Step>) {
        let span = node.span.clone();
        let mut head = Head {
            word: String::new(),
            text: span.start..span.end,
            tail: 0..0,
        };
        let body = match (&node.pieces.body, &node.pieces.pattern) {
            (Some(body), _) => body.clone(),
            (None, Some(pattern)) => pattern.end..span.end,
            (None, None) if node.what == What::Case => {
                let text = &self.text[span.clone()];
                let after = text.find(':').map_or(span.end, |at| span.start + at + 1);
                after..span.end
            }
            (None, None) => span.clone(),
        };
        head.text.end = match &node.pieces.pattern {
            Some(pattern) => pattern.end,
            None => body.start,
        };
        match (&node.pieces.condition, node.what) {
            (Some(condition), What::Loop) if condition.start >= body.end => {
                head.tail = body.end..condition.end;
            }
            (Some(condition), What::If) => {
                head.word = "if".into();
                head.text = condition.clone();
            }
            _ => {}
        }
        if head.text.is_empty() && node.what == What::Else {
            head.word = "else".into();
        }
        let steps = self.steps(&node.kids, &body);
        let mut heads = Vec::new();
        for range in [span.start..body.start, body.end..span.end] {
            // (the parts that come after are no part of it, and are read as what they are)
            let own = |kid: &&Node| {
                kid.what != What::Else || kid.span.start < range.start || range.end < kid.span.end
            };
            for kid in node.kids.iter().filter(own) {
                heads.append(&mut self.steps(std::slice::from_ref(kid), &range));
            }
        }
        let part = Part {
            // (`body if condition`: what it says it begins with stands after it)
            span: span.start.min(head.text.start)..body.end.max(head.text.end),
            head,
            steps,
            falls: node.what == What::Case && node.more,
        };
        (part, heads)
    }

    /// The other parts of `node`: `else if`, `else`, `catch`, `finally`.
    fn others(&self, node: &Node, step: &mut Step) {
        let own = step.parts[0].span.clone();
        for kid in node.kids.iter().filter(|kid| kid.what == What::Else) {
            if own.start < kid.span.start && kid.span.end <= own.end {
                continue;
            }
            let (part, mut heads) = self.part(kid);
            step.inner.append(&mut heads);
            // `else if`: its parts are parts of this one
            let head = self.text[part.head.text.clone()].trim();
            let only = matches!(head, "" | "else") && part.steps.len() == 1;
            let begins = |one: &Step| {
                let between = self.text.get(part.head.text.end..one.span.start);
                between.is_none_or(|text| text.trim().is_empty())
            };
            let is_same =
                |one: &Step| one.does == step.does && matches!(one.does, Does::If | Does::Compiled);
            if only && is_same(&part.steps[0]) && begins(&part.steps[0]) {
                let mut next = part.steps.into_iter().next().unwrap();
                if step.does == Does::If {
                    next.parts[0].head.word = match next.parts[0].head.word.is_empty() {
                        true => "else".into(),
                        false => format!("else {}", next.parts[0].head.word),
                    };
                }
                step.inner.append(&mut next.inner);
                step.is_whole = next.is_whole;
                step.parts.append(&mut next.parts);
                continue;
            }
            let is_else = matches!(head, "" | "else" | "else:" | "#else");
            step.is_whole |= is_else;
            step.parts.push(part);
        }
        if matches!(step.does, Does::Try) {
            // (it runs to its end, or something of it fails)
            step.is_whole = step.parts.len() > 1;
        }
    }

    /// Whether a step stands for the `word` at `at`.
    fn is_read(&self, steps: &[Step], at: usize, word: &str) -> bool {
        let fits: &[Does] = match word {
            "if" | "elif" | "elsif" | "unless" | "guard" => {
                &[Does::If, Does::Compiled, Does::Cases, Does::Loop]
            }
            // (`do … catch`, and a block that is handed on)
            "do" => &[Does::Loop, Does::Try, Does::Block, Does::Later, Does::Now],
            "for" | "while" | "loop" | "repeat" | "until" => &[Does::Loop],
            "return" | "throw" | "raise" | "break" | "continue" | "goto" => &[Does::Exit],
            "switch" | "match" | "select" => &[Does::Cases],
            // (also the filter of a `catch`)
            "when" => &[Does::Cases, Does::Try],
            "catch" | "except" | "finally" => &[Does::Try],
            "defer" | "errdefer" => &[Does::AtEnd],
            "go" => &[Does::Beside],
            _ => &[Does::Set, Does::Loop, Does::Later],
        };
        // (the guard of a pattern that is given to a macro: `matches!(it, Some(n) if n > 1)`)
        fn in_macro(file: &File, step: &Step, at: usize) -> bool {
            let is_macro = || file.text[step.called.end..].starts_with('!');
            step.does == Does::Call && step.span.contains(&at) && is_macro()
                || step.below().any(|one| in_macro(file, one, at))
        }
        let step = self.stands_for(steps, at);
        step.is_some_and(|step| fits.contains(&step.does))
            || word == "if" && steps.iter().any(|step| in_macro(self, step, at))
    }

    /// The innermost step that `at` is a part of the own words of.
    pub(super) fn stands_for<'a>(&self, steps: &'a [Step], at: usize) -> Option<&'a Step> {
        let step = steps.iter().find(|step| {
            step.span.contains(&at) || step.parts.iter().any(|part| part.span.contains(&at))
        })?;
        if let Some(inner) = self.stands_for(&step.inner, at) {
            return Some(inner);
        }
        for part in &step.parts {
            let in_head = part.head.text.contains(&at) || part.head.tail.contains(&at);
            if part.span.contains(&at) && !in_head {
                let begin = part.head.text.end.max(part.span.start);
                // (`} while`, `do` stand outside of the head)
                if at >= begin {
                    return self.stands_for(&part.steps, at);
                }
            }
        }
        Some(step)
    }
}

/// `marks` as a tree: the ones that are in another are its kids.
fn nested(mut marks: Vec<Node>) -> Vec<Node> {
    marks.sort_by_key(|mark| (mark.span.start, std::cmp::Reverse(mark.span.end), mark.what));
    marks.dedup_by(|b, a| {
        a.what == b.what && a.span == b.span && {
            // (one that a more precise pattern found again)
            let of = |node: &Node| {
                u8::from(node.pieces.body.is_some()) + u8::from(node.pieces.name.is_some())
            };
            if of(b) > of(a) {
                a.pieces = std::mem::take(&mut b.pieces);
            }
            a.more |= b.more;
            true
        }
    });
    let mut open: Vec<Node> = Vec::new();
    let mut roots = Vec::new();
    let close = |open: &mut Vec<Node>, roots: &mut Vec<Node>| {
        if let Some(last) = open.pop() {
            match open.last_mut() {
                Some(outer) => outer.kids.push(last),
                None => roots.push(last),
            }
        }
    };
    for mark in marks {
        while open
            .last()
            .is_some_and(|last| last.span.end <= mark.span.start || last.span.end < mark.span.end)
        {
            close(&mut open, &mut roots);
        }
        open.push(mark);
    }
    while !open.is_empty() {
        close(&mut open, &mut roots);
    }
    roots
}

/// The words of the language that a step must stand for, and where the grammar failed.
fn words(syntax: &Syntax) -> (Vec<(usize, &'static str)>, Vec<usize>) {
    let mut words = Vec::new();
    let mut broken = Vec::new();
    let root = syntax.tree().root_node();
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        let at = node.start_byte() as usize;
        if node.kind() == "ERROR" || node.is_missing() {
            broken.push(at);
        }
        if !node.is_named() && node.child_count() == 0 {
            let word = WORDS.iter().find(|word| **word == node.kind());
            // (one that is a name here, one that gives a value and goes on, a part of a query)
            let is_other = node.parent().is_some_and(|around| {
                let kind = around.kind();
                kind.ends_with("identifier") || kind.contains("yield") || kind == "select_clause"
            });
            let word = word.filter(|_| !is_other);
            words.extend(word.map(|word| (at, *word)));
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return (words, broken);
            }
        }
    }
}

fn words_in<'a>(
    words: &'a [(usize, &'static str)],
    span: &Range<usize>,
) -> &'a [(usize, &'static str)] {
    let from = words.partition_point(|(at, _)| *at < span.start);
    let to = words.partition_point(|(at, _)| *at < span.end);
    &words[from..to]
}
