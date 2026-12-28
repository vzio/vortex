//! What a file does with types and values: the marks that its language's `lives.scm` puts on its
//! syntax tree, and what they say of one place.
//!
//! A mark is a part of the text with a meaning (an assignment, the declaration of a field, a
//! condition) and its named parts (what is assigned to, the value). A place, where a server or a
//! search found a name, means what the marks around it say, the innermost first. No language and no
//! kind of node is named here: what a grammar has to offer is in the query.

use std::ops::Range;
use std::path::{Path, PathBuf};

use vortex_core::syntax::{Loader, QueryMatchIterEvent};
use vortex_core::{Rope, Syntax};
use vortex_lsp::OffsetEncoding;

use vortex_codex_layout::SymbolKind;

use crate::model::Symbol;

/// What a mark says of its text. (Of two marks on the same text, the first here is the inner one.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum What {
    Import,
    Comment,
    /// The type of a function: it names what it takes, and keeps nothing.
    Signature,
    /// A type is made: by a literal, or by its own name called.
    Make,
    /// A function of a type is called on the type: `Type::new()`.
    Through,
    Index,
    Lend,
    Update,
    Assign,
    Let,
    Entry,
    Call,
    Statement,
    Condition,
    Return,
    Parameter,
    Result,
    /// How a method takes the thing that it is a method of.
    Own,
    Me,
    /// Its call uses that thing up.
    UsesUp,
    Kind,
    Field,
    Variable,
    Outside,
    /// The values of the type under it are copied: nothing uses one up.
    Copied,
    /// What the language runs when one goes.
    End,
    Closure,
    /// A call that only looks, or waits: whatever it is called on stays as it is.
    Looks,
    /// The function that fills one that is being made.
    Constructor,
    /// A type is made in its own words for itself: `Self {}`, `cls()`.
    MakeSelf,
    /// A function gives back one of the type that it is of, in those words.
    GivesSelf,
    /// The name of the module or the package that the file is a part of.
    Module,
    /// A text: where an outside name can stand.
    Text,
}

impl What {
    fn of(capture: &str) -> Option<Self> {
        Some(match capture {
            "import" => Self::Import,
            "comment" => Self::Comment,
            "signature" => Self::Signature,
            "make" => Self::Make,
            "make.through" => Self::Through,
            "index" => Self::Index,
            "lend" => Self::Lend,
            "update" => Self::Update,
            "assign" => Self::Assign,
            "let" => Self::Let,
            "entry" => Self::Entry,
            "call" => Self::Call,
            "statement" => Self::Statement,
            "condition" => Self::Condition,
            "return" => Self::Return,
            "parameter" => Self::Parameter,
            "result" => Self::Result,
            "own" => Self::Own,
            "self" => Self::Me,
            "uses-up" => Self::UsesUp,
            "kind" => Self::Kind,
            "field" => Self::Field,
            "variable" => Self::Variable,
            "outside" => Self::Outside,
            "copied" => Self::Copied,
            "end" => Self::End,
            "closure" => Self::Closure,
            "looks" => Self::Looks,
            "constructor" => Self::Constructor,
            "make.self" => Self::MakeSelf,
            "result.self" => Self::GivesSelf,
            "module" => Self::Module,
            "text" => Self::Text,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Name,
    Type,
    To,
    Value,
    Function,
    Arguments,
    As,
}

impl Part {
    fn of(capture: &str) -> Option<Self> {
        Some(match capture {
            "name" => Self::Name,
            "type" => Self::Type,
            "to" => Self::To,
            "value" => Self::Value,
            "function" => Self::Function,
            "arguments" => Self::Arguments,
            "as" => Self::As,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub what: What,
    pub span: Range<usize>,
    parts: Vec<(Part, Range<usize>)>,
}

impl Mark {
    pub fn part(&self, part: Part) -> Option<&Range<usize>> {
        let mut parts = self.parts.iter();
        parts.find(|(of, _)| *of == part).map(|(_, span)| span)
    }

    /// Whether the text at `at` is in its `part`.
    pub fn has(&self, part: Part, at: usize) -> bool {
        self.part(part).is_some_and(|span| span.contains(&at))
    }
}

/// A definition of the file, as its tags query tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    pub name: String,
    pub what: SymbolKind,
    pub callable: bool,
    pub at: usize,
    pub span: Range<usize>,
    /// The definition that it is in, an index into the file's.
    pub within: Option<usize>,
}

impl Definition {
    /// Whether it is a type. (One of the forms of an enum is a part of it.)
    fn is_type(&self) -> bool {
        self.what.has_members()
    }
}

/// A file read for what it does.
#[derive(Debug, Default)]
pub struct File {
    pub path: PathBuf,
    pub text: String,
    /// Where each line begins.
    lines: Vec<usize>,
    /// By where they begin.
    marks: Vec<Mark>,
    /// By where they begin: one that is in another comes after it.
    pub definitions: Vec<Definition>,
    tests: Vec<Range<usize>>,
    /// All of it is a test, an example, or written by a tool.
    pub aside: bool,
    /// What the language's query can say at all.
    says: Vec<What>,
}

/// How long a line is that is told whole.
const CHAIN: usize = 60;

pub(super) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// `text` in one line.
pub(super) fn squeeze(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ")
}

impl File {
    /// Reads `text`, the file at `path`; `None` when its language doesn't tell what is done in it.
    pub fn read(loader: &Loader, path: &Path, text: &Rope, aside: bool) -> Option<Self> {
        let language = loader.language_for_filename(path)?;
        let query = loader.lives_query(language)?;
        let says = query.captures().filter_map(|(_, name)| What::of(name));
        let says = says.collect();
        let syntax = Syntax::new(text.slice(..), language, loader).ok()?;
        let mut marks = Vec::new();
        let mut matches = syntax.lives(text.slice(..), loader);
        while let Some(event) = matches.next() {
            let QueryMatchIterEvent::Match(found) = event else {
                continue;
            };
            let Some(query) = loader.lives_query(matches.current_language()) else {
                continue;
            };
            let mut whole = Vec::new();
            let mut parts: Vec<(Part, Range<usize>)> = Vec::new();
            for node in found.nodes.iter() {
                let range = node.node.byte_range();
                let range = range.start as usize..range.end as usize;
                let capture = query.capture_name(node.capture);
                if let Some(what) = What::of(capture) {
                    whole.push((what, range));
                } else if let Some(part) = Part::of(capture) {
                    match parts.iter_mut().find(|(of, _)| *of == part) {
                        // (one that several nodes make up)
                        Some((_, span)) => span.end = span.end.max(range.end),
                        None => parts.push((part, range)),
                    }
                }
            }
            marks.extend(whole.into_iter().map(|(what, span)| Mark {
                what,
                span,
                parts: parts.clone(),
            }));
        }
        drop(matches);
        marks.sort_by_key(|mark| (mark.span.start, std::cmp::Reverse(mark.span.end), mark.what));
        marks.dedup();
        let mut file = Self {
            path: path.to_path_buf(),
            lines: Vec::new(),
            text: text.to_string(),
            marks,
            definitions: Vec::new(),
            tests: Vec::new(),
            aside,
            says,
        };
        let breaks = file.text.match_indices('\n').map(|(at, _)| at + 1);
        file.lines = std::iter::once(0).chain(breaks).collect();
        if loader.tag_query(language).is_some() {
            let sites = crate::syntax::sites_in(loader, &syntax, text, OffsetEncoding::Utf8);
            file.define(&sites.definitions, None);
            let spans = sites.tests.iter();
            file.tests = spans
                .map(|span| file.byte(span.start)..file.byte(span.end))
                .collect();
        }
        Some(file)
    }

    fn define(&mut self, symbols: &[Symbol], within: Option<usize>) {
        for symbol in symbols {
            let here = self.definitions.len();
            self.definitions.push(Definition {
                name: symbol.name.clone(),
                what: symbol.what,
                callable: symbol.callable,
                at: self.byte(symbol.name_at),
                span: self.byte(symbol.span.start)..self.byte(symbol.span.end),
                within,
            });
            self.define(&symbol.children, Some(here));
        }
    }

    /// Whether the language can tell `what`: that nothing says it means something then.
    pub fn says(&self, what: What) -> bool {
        self.says.contains(&what)
    }

    /// The byte at a line and a column in bytes.
    pub fn byte(&self, (line, column): (u32, u32)) -> usize {
        let start = self.lines.get(line as usize).copied();
        (start.unwrap_or(self.text.len()) + column as usize).min(self.text.len())
    }

    /// The line and the column in bytes of a byte.
    pub fn place(&self, at: usize) -> (u32, u32) {
        let line = self.lines.partition_point(|&start| start <= at) - 1;
        (line as u32, (at - self.lines[line]) as u32)
    }

    /// The byte at a place as a server counts its columns.
    pub fn byte_in(&self, (line, column): (u32, u32), encoding: OffsetEncoding) -> usize {
        let start = self.byte((line, 0));
        let mut left = column as usize;
        for (at, c) in self.text[start..].char_indices() {
            if left == 0 || c == '\n' {
                return start + at;
            }
            left = left.saturating_sub(units(c, encoding));
        }
        self.text.len()
    }

    /// A byte's place as a server counts its columns.
    pub fn place_in(&self, at: usize, encoding: OffsetEncoding) -> (u32, u32) {
        let (line, column) = self.place(at);
        let before = &self.text[at - column as usize..at];
        let column: usize = before.chars().map(|c| units(c, encoding)).sum();
        (line, column as u32)
    }

    /// The module that the file says it is a part of, if its language has such words.
    pub fn module(&self) -> Option<&str> {
        let mark = self.marks.iter().find(|mark| mark.what == What::Module)?;
        let name = self.text.get(mark.span.clone())?;
        name.rsplit(|c| !is_word(c)).next()
    }

    /// The line of code that `at` is in, with those that go on from it: a chain of calls written
    /// one under the other is one.
    pub fn line_at(&self, at: usize) -> String {
        let line = |line: usize| {
            let start = *self.lines.get(line)?;
            let end = self.lines.get(line + 1).copied();
            Some(self.text[start..end.unwrap_or(self.text.len())].trim())
        };
        let goes_on = |text: &str| text.starts_with('.') && !text.starts_with("..");
        let mut first = self.place(at).0 as usize;
        let last = first;
        let mut said = line(first).unwrap_or_default().to_string();
        while goes_on(&said) && first > 0 && said.len() < CHAIN {
            first -= 1;
            said = format!("{}{said}", line(first).unwrap_or_default());
        }
        let mut next = last + 1;
        while let Some(text) = line(next).filter(|text| goes_on(text) && said.len() < CHAIN) {
            said += text;
            next += 1;
        }
        said
    }

    /// The name that begins at `at`.
    pub fn name_at(&self, at: usize) -> &str {
        let rest = self.text.get(at..).unwrap_or_default();
        // (`#name` is one, too)
        let begin = usize::from(rest.starts_with('#'));
        let end = rest[begin..].find(|c| !is_word(c));
        &rest[..end.map_or(rest.len(), |end| begin + end)]
    }

    /// Where `name` is written in the text, whole.
    pub fn written<'a>(&'a self, name: &'a str) -> impl Iterator<Item = usize> + 'a {
        let found = self.text.match_indices(name).map(|(at, _)| at);
        let before = |at: usize| self.text[..at].chars().next_back();
        let after = move |at: usize| self.text[at + name.len()..].chars().next();
        found.filter(move |&at| {
            !name.is_empty() && !before(at).is_some_and(is_word) && !after(at).is_some_and(is_word)
        })
    }

    /// `span` in one line.
    pub fn said(&self, span: &Range<usize>) -> String {
        squeeze(self.text.get(span.clone()).unwrap_or_default())
    }

    /// Whether what is named at `at` is called there, or a function defined.
    pub fn is_called(&self, at: usize) -> bool {
        let end = at + self.name_at(at).len();
        let called = |mark: &Mark| {
            let function = mark
                .part(Part::Function)
                .filter(|_| mark.what == What::Call);
            function.is_some_and(|function| {
                function.contains(&at) && !self.text[end..function.end].contains(is_word)
            })
        };
        self.around(at).into_iter().any(called) || self.definitions.iter().any(|it| it.at == at)
    }

    /// The marks around `at`, the innermost first.
    pub fn around(&self, at: usize) -> Vec<&Mark> {
        let begun = self.marks.partition_point(|mark| mark.span.start <= at);
        let around = self.marks[..begun].iter();
        let mut around: Vec<&Mark> = around.filter(|mark| at < mark.span.end).collect();
        around.sort_by_key(|mark| (mark.span.len(), mark.what));
        around
    }

    /// The marks of a kind in `span`, in their order.
    pub fn marks_in(&self, what: What, span: &Range<usize>) -> impl Iterator<Item = &Mark> {
        let from = self
            .marks
            .partition_point(|mark| mark.span.start < span.start);
        let end = span.end;
        let marks = self.marks[from..].iter();
        marks
            .take_while(move |mark| mark.span.start < end)
            .filter(move |mark| mark.what == what && mark.span.end <= end)
    }

    /// The outside names written over what is at `at`: in the lines before it that hold no other
    /// declaration.
    pub fn outside_over(&self, at: usize) -> Vec<&Mark> {
        let begun = self.marks.partition_point(|mark| mark.span.start <= at);
        let before = self.marks[..begun].iter().rev();
        let mut before = before.filter(|mark| mark.span.end <= at);
        let mut found = Vec::new();
        for mark in &mut before {
            match mark.what {
                What::Outside => found.push(mark),
                What::Text | What::Comment => {}
                _ => break,
            }
        }
        found
    }

    /// The innermost function around `at`, if any.
    pub fn function(&self, at: usize) -> Option<&Definition> {
        self.innermost(at, |definition| definition.callable)
    }

    fn innermost(&self, at: usize, is: impl Fn(&Definition) -> bool) -> Option<&Definition> {
        let begun = self.definitions.partition_point(|it| it.span.start <= at);
        let around = self.definitions[..begun].iter().rev();
        let mut around = around.filter(|it| it.span.contains(&at) && is(it));
        around.next()
    }

    /// The type around `at`: that whose declaration it is in, or that whose methods stand there. Its
    /// name, and where that is written.
    pub fn owner(&self, at: usize) -> Option<(&str, usize)> {
        let own = self
            .around(at)
            .into_iter()
            .find(|mark| mark.what == What::Own);
        let own = own.and_then(|mark| Some((mark.span.start, self.head(mark.part(Part::Type)?)?)));
        let within = self.innermost(at, Definition::is_type);
        // (a form of an enum is a type to some queries)
        let within = within.map(|of| {
            let outer = of.within.map(|outer| &self.definitions[outer]);
            outer.filter(|it| it.what == SymbolKind::Enum).unwrap_or(of)
        });
        match (own, within) {
            (Some((start, at)), of) if of.is_none_or(|of| of.span.start < start) => {
                Some((self.name_at(at), at))
            }
            (_, Some(of)) => Some((&of.name, of.at)),
            (_, None) => None,
        }
    }

    /// Whether the name at `at` is that of a type declared there.
    pub fn is_type_at(&self, at: usize) -> bool {
        let mut definitions = self.definitions.iter();
        definitions.any(|it| it.at == at && it.is_type())
    }

    /// Whether what a server says is declared at `at` is read as one here, too. (A syntax tree
    /// has holes where its grammar doesn't know the code.)
    pub fn declares(&self, at: usize) -> bool {
        super::defines(self, at)
    }

    /// Where the name of the type is that `span` says: `Connector` in `&mut v1::Connector<C>`.
    pub fn head(&self, span: &Range<usize>) -> Option<usize> {
        let text = self.text.get(span.clone())?;
        let text = &text[..text[1..]
            .find(['<', '[', '('])
            .map_or(text.len(), |at| at + 1)];
        let text = text.trim_end_matches(|c| !is_word(c));
        let begin = text.rfind(|c| !is_word(c)).map_or(0, |at| {
            at + text[at..].chars().next().map_or(0, char::len_utf8)
        });
        (begin < text.len()).then_some(span.start + begin)
    }

    /// Whether `at` is in a test, or in a file that stands aside.
    pub fn is_aside(&self, at: usize) -> bool {
        self.aside || self.tests.iter().any(|test| test.contains(&at))
    }
}

pub(crate) fn units(c: char, encoding: OffsetEncoding) -> usize {
    match encoding {
        OffsetEncoding::Utf8 => c.len_utf8(),
        OffsetEncoding::Utf16 => c.len_utf16(),
        OffsetEncoding::Utf32 => 1,
    }
}
