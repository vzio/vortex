//! What must hold for a function to arrive at a place in it.

use super::quote::Quote;
use super::{flow, Does, File, Step};

/// One thing that must hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Must {
    /// Where it is said in the file.
    pub at: usize,
    pub how: How,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// It is so.
    If,
    /// It isn't so, or the function would be gone.
    Not,
    /// In a round of a loop, in a case, when something failed: the text says what.
    In,
    /// It is a part of an expression that runs only when what is before it says so.
    Maybe,
    /// Something before it may have left; the text says where.
    Past,
    /// It isn't done here, but when somebody calls the function that it is in.
    Later,
}

/// `musts` in a line, the nearest first: that is what decides.
pub fn brief(musts: &[Must]) -> String {
    let one = |must: &Must| match must.how {
        How::If => format!("if {}", must.text),
        How::Not => format!("unless {}", must.text),
        How::In => must.text.clone(),
        How::Maybe => "maybe".to_string(),
        How::Past => format!("unless left at {}", must.text),
        How::Later => format!("later: {}", must.text),
    };
    let said: Vec<String> = musts.iter().rev().map(one).collect();
    said.join(", ")
}

/// What must hold to arrive at `at`, the outermost first.
pub fn way(file: &File, steps: &[Step], at: usize) -> Vec<Must> {
    let mut musts = Vec::new();
    walk(file, steps, at, &mut musts);
    musts
}

fn head(file: &File, step: &Step, index: usize) -> String {
    let part = &step.parts[index];
    let quote = Quote::new(file, part.head.text.clone(), &[]);
    let text = match step.does {
        Does::Cases => quote.bare(),
        _ => quote.bare_after_word(),
    };
    let text = text.to_string();
    let whole = text.strip_prefix("else ").unwrap_or(&text);
    let text = whole.strip_prefix("elif ").or(text.strip_prefix("elsif "));
    let text = text.or(whole.strip_prefix("elseif "));
    let text = text.or(whole.strip_prefix("if "));
    let text = text.map(str::to_string);
    text.unwrap_or_else(|| {
        Quote::new(file, part.head.text.clone(), &[])
            .bare()
            .to_string()
    })
}

/// Whether `at` is in `steps`: then `musts` has what leads there.
fn walk(file: &File, steps: &[Step], at: usize, musts: &mut Vec<Must>) -> bool {
    for step in steps {
        if let Some(index) = step.parts.iter().position(|part| {
            part.span.contains(&at)
                && !part.head.text.contains(&at)
                && !part.head.tail.contains(&at)
        }) {
            let part = &step.parts[index];
            let mut must = |how, text: String| {
                musts.push(Must {
                    at: part.span.start,
                    how,
                    text,
                })
            };
            let is_bare = part.head.text.is_empty()
                || file.text[part.head.text.clone()].trim_matches([' ', ':', '{', '\n']) == "else";
            match step.does {
                Does::If => {
                    for before in 0..index {
                        must(How::Not, head(file, step, before));
                    }
                    if !is_bare {
                        must(How::If, head(file, step, index));
                    }
                }
                Does::Cases => {
                    let of = Quote::new(file, step.span.start..step.parts[0].span.start, &[]);
                    // (with the cases before it that go on into this one)
                    let falls = step.parts[..index].iter().rev();
                    let falls = falls.take_while(|one| one.falls && !flow(file, &one.steps).ends);
                    let heads = (index - falls.count()..=index).map(|at| head(file, step, at));
                    let heads: Vec<String> = heads.collect();
                    must(How::In, format!("{}: {}", of.bare(), heads.join(" or ")));
                }
                // (its body runs before anything is asked)
                Does::Loop if matches!(head(file, step, index).trim(), "do" | "repeat") => {}
                Does::Compiled | Does::Loop => must(How::In, head(file, step, index)),
                Does::Try if index > 0 => must(How::In, head(file, step, index)),
                Does::Later => must(How::Later, head(file, step, index)),
                // (`go`, `defer`)
                Does::Beside | Does::AtEnd => {
                    let text = &file.text[step.span.clone()];
                    let word = text
                        .split(|c: char| !c.is_alphanumeric())
                        .next()
                        .unwrap_or("");
                    must(How::Later, word.to_string());
                }
                _ => {}
            }
            walk(file, &part.steps, at, musts);
            return true;
        }
        if step.span.contains(&at) {
            // (in the condition of an `else if`)
            let asked = step.parts.iter().take_while(|part| {
                step.does == Does::If && part.head.text.end <= at && part.span.start < at
            });
            for index in 0..asked.count() {
                musts.push(Must {
                    at: step.parts[index].span.start,
                    how: How::Not,
                    text: head(file, step, index),
                });
            }
            if step.does == Does::Maybe {
                musts.push(Must {
                    at: step.span.start,
                    how: How::Maybe,
                    text: String::new(),
                });
            }
            walk(file, &step.inner, at, musts);
            return true;
        }
        if step.span.start > at {
            return true;
        }
        // it is passed: what would have left the function wasn't so
        let known = musts.len();
        if step.does == Does::If {
            let ends = |part: &super::Part| flow(file, &part.steps).ends;
            let gone = step.parts.iter().take_while(|part| ends(part)).count();
            for index in 0..gone.min(step.parts.len() - usize::from(step.is_whole)) {
                musts.push(Must {
                    at: step.parts[index].span.start,
                    how: How::Not,
                    text: head(file, step, index),
                });
            }
            if gone == 0 && step.is_whole && step.parts[1..].iter().all(ends) {
                musts.push(Must {
                    at: step.parts[0].span.start,
                    how: How::If,
                    text: head(file, step, 0),
                });
            }
        }
        if known == musts.len() && step.flow(file).may {
            if let Some(exit) = exit_in(file, step) {
                musts.push(Must {
                    at: exit,
                    how: How::Past,
                    text: format!("line {}", file.line(exit) + 1),
                });
            }
        }
    }
    false
}

/// Where `step` first leaves more than itself, if it does so other than by failing.
fn exit_in(file: &File, step: &Step) -> Option<usize> {
    let is_elsewhere = matches!(
        step.does,
        Does::Later | Does::Now | Does::Beside | Does::AtEnd
    );
    if is_elsewhere {
        return None;
    }
    if step.does == Does::Exit {
        return Some(step.span.start);
    }
    let is_own = |exit: &usize| {
        let ends_inside = matches!(step.does, Does::Loop | Does::Cases);
        !(ends_inside && file.text[*exit..].starts_with("break"))
            && !(step.does == Does::Loop && file.text[*exit..].starts_with("continue"))
    };
    let mut below = step.below();
    below.find_map(|one| exit_in(file, one).filter(is_own))
}
