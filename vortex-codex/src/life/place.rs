//! What one place does: to the field or the variable that it names ([`File::used`]), or with the
//! type ([`File::roles`]).

use std::ops::Range;

use super::marks::{is_word, File, Mark, Part, What};

/// What a place does to the value that it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Does {
    /// It is declared here, with a value or without.
    Declares,
    /// It gets a value: as what it is a part of is made, or later.
    Born,
    Sets,
    /// It gets another value made of the one it has, or a part of it gets one.
    Changes,
    /// Something is called on it, or its place is handed on: that may change it.
    Lends,
    Decides,
    Reads,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    pub does: Does,
    /// Where its value goes: what gets it, and where that one's name is.
    pub into: Option<(String, usize)>,
    /// The function that the value, or its place, is given to.
    pub given: Option<String>,
    /// What is called on it: `admission.release`.
    pub called: Option<String>,
    /// Nobody takes what the call on it gives back: it was made for what it does.
    pub told: bool,
    /// The name of the method that changes it, if it is one of the language's own collections: a type
    /// of the repository may have one of the same name.
    pub method: Option<usize>,
    /// It is a part of it that changes: `name.part = value`.
    pub part: bool,
}

/// What a place does with the type that it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    /// It is the type of a field, or in it: where the field's name is, and the type as written.
    Kept(usize, String),
    /// Of a variable outside of every function: it lives as long as the program.
    Always(usize, String),
    Made,
    /// `Type::name()`
    Through(String),
    /// A function takes it, written so.
    Taken(String),
    Given,
    /// Its own methods stand here, as something (a trait: where the name of that is) or as
    /// themselves.
    Own(Option<usize>),
    /// Something is one of it: where the name of that is.
    Kind(usize),
    Named,
}

/// Whether `text` is only a way to a value: names, `.`, `&`, `*`, an empty call.
fn is_way(text: &str) -> bool {
    text.chars().all(|c| {
        is_word(c) || matches!(c, '.' | ':' | '&' | '*' | '-' | '>' | '?' | '!' | '(' | ')')
    })
}

impl File {
    fn text_of(&self, span: &Range<usize>) -> &str {
        self.text.get(span.clone()).unwrap_or_default()
    }

    /// Whether what `span` means is what the name at `at` names, and not a part of that:
    /// `a.b.name` does, `a.name.b` and `a.name[b]` don't.
    fn ends_with(&self, span: &Range<usize>, at: usize) -> bool {
        let end = at + self.name_at(at).len();
        let rest = self.text.get(end..span.end).unwrap_or_default();
        // (`a.name, error = f()`)
        let rest = rest.split(',').next().unwrap_or_default();
        !rest.contains(is_word) && !rest.contains('[')
    }

    /// Whether the name at `at` is only given to a function in `span`: `keys(name)`.
    fn is_given_in(&self, span: &Range<usize>, at: usize) -> bool {
        let mut open: Vec<bool> = Vec::new();
        let before = self.text_of(&(span.start..at));
        let mut last = ' ';
        for c in before.chars() {
            match c {
                '(' => open.push(is_word(last) || last == '>'),
                ')' => drop(open.pop()),
                _ => {}
            }
            last = c;
        }
        open.contains(&true)
    }

    /// The last name in what is written to: `c` of `a.b.c`.
    fn last_name(&self, span: &Range<usize>) -> Option<usize> {
        let text = self.text_of(span);
        let text = &text[..text.find(['[', '(']).unwrap_or(text.len())];
        let text = text.trim_end_matches(|c| !is_word(c));
        let begin = text.char_indices().rev().take_while(|&(_, c)| is_word(c));
        let begin = begin.last()?.0;
        // (`this.#name`: that is a part of it)
        let hash = usize::from(text[..begin].ends_with('#'));
        Some(span.start + begin - hash)
    }

    /// What the place at `at`, a field's or a variable's name, does to it; `None` in an import.
    pub fn used(&self, at: usize) -> Option<Use> {
        let mut found = Use {
            does: Does::Reads,
            into: None,
            given: None,
            called: None,
            told: false,
            method: None,
            part: false,
        };
        // the value itself goes on, not something made of it
        let mut whole = true;
        // it is read to find something: `list[status]`
        let mut index = false;
        let function = self.function(at).map(|function| function.span.clone());
        let around = self.around(at);
        let statement = |call: &Mark| {
            let mut around = around.iter();
            around.any(|mark| mark.what == What::Statement && mark.span == call.span)
        };
        for mark in &around {
            // (a condition around the whole function says nothing of it)
            if function
                .as_ref()
                .is_some_and(|it| mark.span.start < it.start)
            {
                break;
            }
            let name = mark.has(Part::Name, at);
            let to = mark.part(Part::To).filter(|to| to.contains(&at) && !index);
            let to = to.filter(|to| !self.is_given_in(to, at));
            let value = mark.part(Part::Value).filter(|value| value.contains(&at));
            match mark.what {
                What::Import | What::Comment => return None,
                What::Closure => break,
                What::Field | What::Variable | What::Parameter if name => {
                    found.does = Does::Declares;
                    return Some(found);
                }
                // (`list[i++]` changes `i`)
                What::Index => {
                    let changes =
                        |other: &&Mark| other.what == What::Update && other.span == mark.span;
                    index |= !around.iter().any(changes);
                }
                What::Entry if name => {
                    found.does = Does::Born;
                    return Some(found);
                }
                What::Assign | What::Update if to.is_some() => {
                    let itself = to.is_some_and(|to| self.ends_with(to, at));
                    found.does = match itself && mark.what == What::Assign {
                        true => Does::Sets,
                        false => Does::Changes,
                    };
                    let end = at + self.name_at(at).len();
                    let rest = self.text[end..].trim_start_matches(['?', '!', ')']);
                    found.part = rest.starts_with('.') || rest.starts_with("->");
                    let is_call = |call: &&&Mark| call.what == What::Call && call.span == mark.span;
                    let call = around
                        .iter()
                        .find(is_call)
                        .filter(|_| mark.what == What::Update);
                    let function = call.and_then(|call| call.part(Part::Function));
                    if let Some(function) = function.filter(|function| function.contains(&at)) {
                        found.part = false;
                        found.method = self.last_name(function);
                        found.called = Some(self.said(&(at..function.end)).replace(" .", "."));
                        found.told = statement(mark);
                    }
                    return Some(found);
                }
                What::Let if to.is_some() => {
                    found.does = Does::Declares;
                    return Some(found);
                }
                What::Lend if !index && found.does == Does::Reads => {
                    // (`&Pool { size: a.size }` lends the pool)
                    let before = value.map(|value| self.text_of(&(value.start..at)));
                    if before.is_some_and(|text| is_way(text) && !text.contains('(')) {
                        found.does = Does::Lends;
                    }
                }
                What::Call => {
                    let called = mark.part(Part::Function).filter(|it| it.contains(&at));
                    if let Some(called) = called {
                        let looks =
                            |other: &&Mark| other.what == What::Looks && other.span == mark.span;
                        let looks = around.iter().any(looks);
                        if !index && !looks && found.does == Does::Reads {
                            found.does = Does::Lends;
                            found.told = statement(mark);
                            found.called = Some(self.said(&(at..called.end)).replace(" .", "."));
                        }
                        whole &= self.ends_with(called, at);
                    } else if mark.has(Part::Arguments, at) && found.given.is_none() {
                        found.given = mark.part(Part::Function).map(|it| self.said(it));
                        // (`f(it.len())` is no word on what `len` does)
                        found.told |= found.called.is_none() && statement(mark);
                        whole = false;
                    }
                }
                What::Condition if found.does == Does::Reads && found.into.is_none() => {
                    found.does = Does::Decides;
                }
                What::Assign | What::Let | What::Entry if value.is_some() => {
                    let to = mark.part(Part::To).or(mark.part(Part::Name));
                    let copied = value.is_some_and(|value| {
                        whole && is_way(self.text_of(value)) && self.ends_with(value, at)
                    });
                    if let Some(to) = to.filter(|_| copied && found.into.is_none()) {
                        let name = self.last_name(to);
                        found.into = name.map(|name| (self.said(to), name));
                    }
                }
                _ => {}
            }
        }
        Some(found)
    }

    /// Whether the name at `at` is the head of what `span` says: `Conn` of `v1::Conn<Body>`, not of
    /// `Pool<Conn>`.
    fn is_head(&self, span: &Range<usize>, at: usize) -> bool {
        self.head(span) == Some(at)
    }

    /// What the place at `at`, a type's name, does with it. (`x = new Pool()` in a class both makes
    /// one and keeps it.)
    pub fn roles(&self, at: usize) -> Vec<Role> {
        let mut roles = Vec::new();
        let around = self.around(at);
        let own = around.iter().find(|mark| {
            let typed = mark.part(Part::Type).filter(|_| mark.what == What::Own);
            typed.is_some_and(|typed| self.is_head(typed, at))
        });
        if let Some(own) = own {
            // (where a method names its type among what it takes, that is no parameter)
            let what = own.part(Part::As).and_then(|what| self.head(what));
            return vec![Role::Own(what)];
        }
        // the type is made here, and that is all the value that is around it
        let mut made: Option<Range<usize>> = None;
        for mark in around {
            let typed = mark.part(Part::Type);
            let named = typed.filter(|typed| typed.contains(&at));
            let head = named.is_some_and(|typed| self.is_head(typed, at));
            match mark.what {
                What::Import | What::Comment => return Vec::new(),
                What::Signature => {
                    roles.push(Role::Named);
                    return roles;
                }
                What::Make if head => {
                    roles.push(Role::Made);
                    made = Some(mark.span.clone());
                }
                What::Through if head && made.is_none() => {
                    let name = mark.part(Part::Name).map(|name| self.said(name));
                    roles.push(Role::Through(name.unwrap_or_default()));
                    made = Some(mark.span.clone());
                }
                What::Field | What::Variable => {
                    let value = mark.part(Part::Value);
                    // (what it is made with isn't what it is declared as)
                    let kept = match (named, typed, value) {
                        (Some(_), ..) => true,
                        (_, None, Some(value)) => self.is_made(value, made.as_ref()),
                        _ => false,
                    };
                    let field = mark.what == What::Field;
                    let kept = kept && (field || self.function(at).is_none());
                    // (what embeds a type calls it by the type's name)
                    let name = mark.part(Part::Name).map(|name| name.start);
                    // (`Form(Type)`: the form's)
                    let form = self.around(mark.span.start).into_iter().find(|outer| {
                        outer.what == What::Field
                            && outer.has(Part::Type, at)
                            && outer.part(Part::Name).is_some()
                    });
                    let name = name.or(form.and_then(|form| Some(form.part(Part::Name)?.start)));
                    let name = name.or_else(|| self.head(typed.or(value)?));
                    if let Some(name) = name.filter(|_| kept) {
                        let text = typed.map(|typed| self.said(typed)).unwrap_or_default();
                        roles.push(match field {
                            true => Role::Kept(name, text),
                            false => Role::Always(name, text),
                        });
                    }
                    if kept || !roles.is_empty() {
                        break;
                    }
                }
                What::Kind if head => {
                    let own =
                        |mark: &&Mark| mark.what == What::Own && mark.part(Part::As).is_some();
                    let own = self.around(at).into_iter().find(own);
                    let own = own.and_then(|mark| self.head(mark.part(Part::Type)?));
                    let name = own.or_else(|| self.owner(at).map(|(_, at)| at));
                    roles.extend(name.map(Role::Kind));
                }
                What::Parameter if named.is_some() && roles.is_empty() => {
                    let text = typed.map(|typed| self.said(typed));
                    roles.push(Role::Taken(text.unwrap_or_default()));
                }
                What::Result if named.is_some() && roles.is_empty() => roles.push(Role::Given),
                _ => {}
            }
            let settled = |role: &Role| !matches!(role, Role::Made | Role::Through(_));
            if roles.iter().any(settled) {
                break;
            }
        }
        if roles.is_empty() {
            roles.push(Role::Named);
        }
        roles
    }

    /// Whether `value` is what is made at `made`, with nothing around it but `&` and the like.
    fn is_made(&self, value: &Range<usize>, made: Option<&Range<usize>>) -> bool {
        let Some(made) = made.filter(|made| value.start <= made.start && made.end <= value.end)
        else {
            return false;
        };
        let around = [value.start..made.start, made.end..value.end];
        around
            .iter()
            .all(|span| !self.text_of(span).contains(is_word))
    }
}
