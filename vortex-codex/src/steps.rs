//! What a function does: its steps in the order of its text, with what they depend on, read off
//! the syntax tree by the marks that its language's `steps.scm` puts there.
//!
//! - [`read`] makes the steps of a file's functions, and says which words of the language (`if`,
//!   `return`) became none.
//! - [`rows`] tells them in rows, closed and open. A row quotes the code ([`quote`]) and never
//!   says it in words of its own; what a closed row leaves out it counts.
//! - [`way`] tells what must hold for a function to arrive at a place in it.
//!
//! No language and no kind of node is named here: a language without a query has no steps.

pub mod quote;
pub mod read;
pub mod rows;
pub mod way;

#[cfg(test)]
mod tests;

use std::ops::Range;
use std::path::PathBuf;

use vortex_lsp::OffsetEncoding;

use crate::life::units;

/// What a step is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Does {
    /// Something is called.
    Call,
    /// The function, a round of a loop or a case is left: `return`, `throw`, `break`.
    Exit,
    /// Something that is there already gets a value.
    Set,
    /// A name of the function's own gets its first value.
    New,
    /// What a function or a block is worth, when its last words say only that.
    Value,
    /// One part for each condition, and one for `else`.
    If,
    /// One part for each case.
    Cases,
    Loop,
    /// What is tried, then what happens if it fails, then what happens in any case.
    Try,
    /// Its part runs here, with something held or changed meanwhile: `with`, `unsafe`, a block.
    Block,
    /// Its parts are there only in some builds.
    Compiled,
    /// A function: its part runs when somebody calls it.
    Later,
    /// A function that is called where it is written: its part runs here.
    Now,
    /// It runs beside what comes next.
    Beside,
    /// It runs when the function ends.
    AtEnd,
    /// When what is before it failed, the function ends here (`?`).
    Fail,
    /// A part of an expression that runs only when what is before it says so: `a && b()`.
    Maybe,
    /// More words around what is in it: `await send();`.
    Around,
}

/// A piece of a step that has steps of its own: a branch, a case, the body of a loop.
#[derive(Debug, Clone)]
pub struct Part {
    pub span: Range<usize>,
    /// What the text says before it: `if a > b`, `case 3`, `|event|`.
    pub head: Head,
    pub steps: Vec<Step>,
    /// Without an end of its own it goes on into the next one.
    pub falls: bool,
}

/// The words that a part begins with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// What comes before the text: `if`, where the text has only the condition; the name of what a
    /// function is handed to.
    pub word: String,
    pub text: Range<usize>,
    /// What the text says after the part: `while (more)`.
    pub tail: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct Step {
    pub does: Does,
    pub span: Range<usize>,
    /// Of a call, what is called: `list.push`.
    pub called: Range<usize>,
    /// What happens in its own words, before it or as a part of it, in the order of the text.
    pub inner: Vec<Step>,
    pub parts: Vec<Part>,
    /// One of its parts always runs.
    pub is_whole: bool,
}

impl Step {
    /// Of a call, where the last name of what is called begins: where a server is asked.
    pub fn name_at(&self, file: &File) -> usize {
        let text = &file.text[self.called.clone()];
        let end = text.trim_end_matches(|c| !is_word(c)).len();
        let start = text[..end].rfind(|c| !is_word(c));
        let start = start.map_or(0, |at| {
            at + text[at..].chars().next().map_or(1, char::len_utf8)
        });
        self.called.start + start
    }

    /// All the steps in it, and in its parts.
    pub fn below(&self) -> impl Iterator<Item = &Step> {
        let parts = self.parts.iter().flat_map(|part| &part.steps);
        self.inner.iter().chain(parts)
    }

    /// Whether it is a step itself, and doesn't only say something of the ones in it.
    pub fn is_step(&self) -> bool {
        match self.does {
            Does::Maybe | Does::Fail | Does::Around => false,
            Does::Value => self.inner.is_empty(),
            _ => true,
        }
    }

    /// How many steps there are in it, with itself.
    pub fn count(&self) -> usize {
        usize::from(self.is_step()) + self.below().map(Step::count).sum::<usize>()
    }
}

/// Whether steps leave the block that they are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flow {
    /// Always, at the latest at their end.
    pub ends: bool,
    /// Perhaps, on the way.
    pub may: bool,
}

/// The flow of steps one after the other.
pub fn flow(file: &File, steps: &[Step]) -> Flow {
    let mut all = Flow::default();
    for step in steps {
        let one = step.flow(file);
        all.may |= one.may;
        if one.ends {
            all.ends = true;
            break;
        }
    }
    all
}

/// Whether something in `step` leaves `around`; `in_loop` when it is in a loop of it.
fn leaves(file: &File, around: &Step, step: &Step, in_loop: bool) -> bool {
    match step.does {
        Does::Later | Does::Now | Does::Beside | Does::AtEnd => return false,
        Does::Fail => return true,
        Does::Exit if step.is_inner_exit(file) => return !in_loop,
        Does::Exit => {
            let label = step.label(file);
            if label.is_none_or(|at| at + LABEL < around.span.start) {
                return true;
            }
        }
        _ => {}
    }
    let in_loop = in_loop || step.does == Does::Loop;
    step.below().any(|one| leaves(file, around, one, in_loop))
}

/// How far before a step its label may stand.
const LABEL: usize = 40;

impl Step {
    pub fn flow(&self, file: &File) -> Flow {
        let flow = self.exits(file);
        // (`break :found it` goes on after what it names)
        if (flow.may || flow.ends) && !leaves(file, self, self, false) {
            return Flow::default();
        }
        flow
    }

    fn exits(&self, file: &File) -> Flow {
        let mut all = flow(file, &self.inner);
        let parts = || self.parts.iter().map(|part| flow(file, &part.steps));
        let some = |flow: Flow| flow.ends || flow.may;
        match self.does {
            Does::Exit => all.ends = true,
            Does::Fail => all.may = true,
            Does::Later | Does::Now | Does::Beside | Does::AtEnd => return Flow::default(),
            Does::Maybe => {
                return Flow {
                    ends: false,
                    may: some(all),
                }
            }
            Does::Block => {
                for part in parts() {
                    all.ends |= part.ends;
                    all.may |= part.may;
                }
            }
            Does::Loop => {
                // (a `break` leaves the loop only)
                let out = self.parts.iter().any(|part| leaves_loop(file, &part.steps));
                all.may |= out;
            }
            Does::Cases => {
                let falls = self.parts.iter().any(|part| part.falls);
                let out = self.parts.iter().filter(|part| match falls {
                    true => leaves_cases(file, &part.steps),
                    false => some(flow(file, &part.steps)),
                });
                let ends = !falls && self.is_whole && parts().all(|part| part.ends);
                all.may |= out.count() > 0;
                all.ends |= ends && !self.parts.is_empty();
            }
            _ if !self.parts.is_empty() => {
                all.ends |= self.is_whole && parts().all(|part| part.ends);
                all.may |= parts().any(some);
            }
            _ => {}
        }
        all
    }

    /// Of a `break` or `continue` that names what it leaves, where that begins.
    fn label(&self, file: &File) -> Option<usize> {
        let text = &file.text[self.span.clone()];
        let rest = text.strip_prefix("break");
        let rest = rest.or(text.strip_prefix("continue"))?;
        let name = rest.trim_start_matches([' ', ':', '@', '\'']);
        let name = &name[..name.find(|c| !is_word(c)).unwrap_or(name.len())];
        if name.is_empty() {
            return None;
        }
        let before = &file.text[..self.span.start];
        let labels = before.match_indices(name).filter(|(at, _)| {
            let begins = !before[..*at].ends_with(is_word);
            begins && before[at + name.len()..].starts_with([':', '@'])
        });
        labels.last().map(|(at, _)| at)
    }

    /// Of an exit, whether it leaves only a loop or a case.
    pub fn is_inner_exit(&self, file: &File) -> bool {
        let text = &file.text[self.span.clone()];
        let word: String = text.chars().take_while(|&c| is_word(c)).collect();
        // (with a label it may leave more)
        matches!(
            word.as_str(),
            "break" | "continue" | "fallthrough" | "next" | "redo"
        ) && text[word.len()..].trim_matches([' ', ';']).is_empty()
    }
}

/// Whether one of `steps`, in a loop, leaves more than the loop.
fn leaves_loop(file: &File, steps: &[Step]) -> bool {
    steps.iter().any(|step| match step.does {
        Does::Exit => !step.is_inner_exit(file) || leaves_loop(file, &step.inner),
        Does::Fail => true,
        Does::Later | Does::Now | Does::Beside | Does::AtEnd => false,
        _ => {
            leaves_loop(file, &step.inner)
                || step.parts.iter().any(|part| leaves_loop(file, &part.steps))
        }
    })
}

/// Whether one of `steps`, in a case that a `break` ends, leaves more than the cases.
fn leaves_cases(file: &File, steps: &[Step]) -> bool {
    steps.iter().any(|step| match step.does {
        Does::Exit => {
            let text = &file.text[step.span.clone()];
            !(text.starts_with("break") && step.is_inner_exit(file))
        }
        Does::Fail => true,
        Does::Later | Does::Now | Does::Beside | Does::AtEnd => false,
        Does::Loop | Does::Cases => step.flow(file).may,
        _ => {
            leaves_cases(file, &step.inner)
                || step
                    .parts
                    .iter()
                    .any(|part| leaves_cases(file, &part.steps))
        }
    })
}

/// A function with its steps.
#[derive(Debug)]
pub struct Function {
    pub name: String,
    pub name_at: usize,
    pub span: Range<usize>,
    pub body: Range<usize>,
    pub steps: Vec<Step>,
    /// The words of the language (`for`, `return`) that no step stands for, and where they are.
    pub unread: Vec<(usize, &'static str)>,
    /// The grammar can't read all of it.
    pub is_broken: bool,
}

/// A file with the steps of its functions.
#[derive(Debug, Default)]
pub struct File {
    pub path: PathBuf,
    pub text: String,
    /// Where each line begins.
    lines: Vec<usize>,
    /// By where they begin.
    pub functions: Vec<Function>,
    /// The spans of its comments and of its texts, in order.
    comments: Vec<Range<usize>>,
    texts: Vec<Range<usize>>,
    /// What is defined and does nothing where it stands: a type in a function.
    definitions: Vec<Range<usize>>,
    /// The types that a new name is given.
    types: Vec<Range<usize>>,
}

impl File {
    /// The line of a byte, from 0.
    pub fn line(&self, at: usize) -> usize {
        self.lines.partition_point(|&start| start <= at) - 1
    }

    /// Where a line begins.
    pub fn line_start(&self, line: usize) -> usize {
        self.lines.get(line).copied().unwrap_or(self.text.len())
    }

    /// The innermost function with a name that is around `at`.
    pub fn function_at(&self, at: usize) -> Option<usize> {
        let around = |function: &&Function| function.span.contains(&at);
        let functions = self.functions.iter();
        let inner = functions.filter(around).min_by_key(|it| it.span.len())?;
        let same = |it: &Function| std::ptr::eq(it, inner);
        self.functions.iter().position(same)
    }

    /// The function `name` whose name is on `line`.
    pub fn function_on(&self, line: u32, name: &str) -> Option<usize> {
        let on = |it: &&Function| self.line(it.name_at) == line as usize;
        let functions = || self.functions.iter().filter(on);
        // (some servers name a method with its type, or its parameters)
        let one = functions()
            .find(|it| it.name == name)
            .or_else(|| functions().next())?;
        let mut all = self.functions.iter();
        all.position(|it| std::ptr::eq(it, one))
    }

    /// The word that begins at `at`.
    pub fn name_from(&self, at: usize) -> &str {
        let text = self.text.get(at..).unwrap_or_default();
        let end = text.find(|c| !is_word(c)).unwrap_or(text.len());
        &text[..end]
    }

    /// A byte's place as a server counts its columns.
    pub fn place_in(&self, at: usize, encoding: OffsetEncoding) -> (u32, u32) {
        let line = self.line(at);
        let before = self.text.get(self.lines[line]..at).unwrap_or_default();
        let column: usize = before.chars().map(|c| units(c, encoding)).sum();
        (line as u32, column as u32)
    }
}

pub(crate) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}
