//! ROUGH: what a function does, step by step, read off its syntax tree. It names no language: the
//! grammars name the parts of a node themselves (`condition`, `consequence`, `body`, …), and use
//! the same names for the same thing.

#[path = "read/kinds.rs"]
pub mod kinds;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use vortex_core::syntax::{Loader, Syntax};
use vortex_core::Rope;

/// A node of the tree, with the field it is of its parent.
pub struct Tree {
    pub kind: String,
    field: Option<&'static str>,
    named: bool,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    kids: Vec<Tree>,
}

const FIELDS: &[&str] = &[
    "condition", "consequence", "alternative", "body", "value", "pattern", "function", "macro", "constructor", "left",
    "right", "name", "declarator", "handler", "subject", "initializer", "type", "communication", "field", "property", "operator", "arguments", "key", "object", "operand", "argument", "increment",
    "receiver", "trait", "return_type", "result", "parameters",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Call,
    /// `return`, `throw`, `break`, …
    Exit,
    /// Something gets a value that had one already, or that others see.
    Write,
    /// A new name in the function gets its first value.
    Local,
    If,
    Cases,
    Loop,
    Try,
    /// A function handed on: it runs when somebody calls it.
    Later,
    /// What came before may end the function here (`?`).
    Fail,
}

pub struct Part {
    pub head: String,
    /// 0: the condition holds, 1: it doesn't; else the arm's number.
    pub at: usize,
    pub steps: Vec<Step>,
    /// It ended with a `break` of the choice, which isn't among the steps.
    pub breaks: bool,
}

pub struct Step {
    pub kind: Kind,
    pub text: String,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    /// The name of what is called, where a server is asked.
    pub name: String,
    pub name_at: usize,
    pub parts: Vec<Part>,
    /// The names that get the result.
    pub into: Vec<String>,
    /// What `text` covers: a call in a condition is said by the condition.
    pub head: (usize, usize),
    /// The author's words above it.
    pub said: String,
    /// An arm of it that doesn't leave goes on into the next.
    pub falls: bool,
}

pub struct Func {
    pub path: PathBuf,
    pub name: String,
    pub name_at: usize,
    /// The first line and the last.
    pub line: usize,
    pub last: usize,
    pub start: usize,
    pub end: usize,
    pub steps: Vec<Step>,
    /// The words of the language (a line, `for`) of which no step was made: what isn't known is said.
    pub unread: Vec<(usize, String)>,
    /// The grammar couldn't read all of it.
    pub broken: bool,
}

pub struct File {
    pub path: PathBuf,
    pub text: String,
    pub lines: Vec<String>,
    pub funcs: Vec<Arc<Func>>,
    tree: Tree,
}

fn starts(kind: &str, with: &[&str]) -> bool {
    with.iter().any(|with| kind.starts_with(with))
}

fn has(kind: &str, any: &[&str]) -> bool {
    any.iter().any(|any| kind.contains(any))
}

pub fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Tree {
    fn read(cursor: &mut vortex_core::tree_sitter::TreeCursor, line_of: &dyn Fn(usize) -> usize) -> Tree {
        let node = cursor.node();
        let range = node.byte_range();
        let field = cursor.field_name().and_then(|name| FIELDS.iter().copied().find(|field| *field == name));
        let mut tree = Tree {
            kind: node.kind().to_string(),
            field,
            named: node.is_named(),
            start: range.start as usize,
            end: range.end as usize,
            line: line_of(range.start as usize),
            kids: Vec::new(),
        };
        if cursor.goto_first_child() {
            loop {
                tree.kids.push(Tree::read(cursor, line_of));
                if !cursor.goto_next_sibling() {
                    break;
                }
            }
            cursor.goto_parent();
        }
        tree
    }

    fn field(&self, name: &str) -> Option<&Tree> {
        self.kids.iter().find(|kid| kid.field == Some(name))
    }

    fn is_function(&self) -> bool {
        has(&self.kind, &["function", "method", "closure", "lambda", "arrow", "func_literal"])
            && !has(&self.kind, &["type", "signature", "call", "modifiers"])
            && !self.kind.ends_with("declarator")
            && self.field("body").is_some()
    }

    fn is_broken(&self) -> bool {
        self.kind == "ERROR" || self.kids.iter().any(Tree::is_broken)
    }

    fn is_anonymous(&self) -> bool {
        has(&self.kind, &["closure", "lambda", "arrow", "func_literal", "function_expression"])
    }

    /// The names of the innermost call or place at `at`.
    fn path_to<'a>(&'a self, at: usize, out: &mut Vec<&'a Tree>) {
        out.push(self);
        if let Some(kid) = self.kids.iter().find(|kid| kid.start <= at && at < kid.end) {
            kid.path_to(at, out);
        }
    }
}

struct Reader<'a> {
    text: &'a str,
}

impl Reader<'_> {
    fn text(&self, tree: &Tree) -> String {
        squeeze(self.text.get(tree.start..tree.end).unwrap_or_default())
    }

    fn step(&self, kind: Kind, tree: &Tree, text: String) -> Step {
        Step { kind, text, line: tree.line, start: tree.start, end: tree.end, name: String::new(), name_at: 0, parts: Vec::new(), into: Vec::new(), head: (tree.start, tree.end), said: String::new(), falls: false }
    }

    /// The steps of `kids`, each with the comment above it.
    fn each(&self, kids: &[Tree], out: &mut Vec<Step>) {
        let mut said = String::new();
        let mut before = usize::MAX;
        // what stands under `#[cfg(…)]` is there only in some builds
        let mut only: Option<String> = None;
        for kid in kids {
            if kid.kind.contains("attribute") {
                let text = squeeze(self.text.get(kid.start..kid.end).unwrap_or_default());
                if text.contains("cfg(") {
                    only = Some(text);
                }
                continue;
            }
            if kid.kind.contains("comment") {
                // (not one behind a line of code)
                if before != kid.line {
                    if !said.is_empty() {
                        said.push(' ');
                    }
                    said.push_str(&words(self.text.get(kid.start..kid.end).unwrap_or_default()));
                }
                continue;
            }
            let from = out.len();
            self.steps(kid, out);
            if let Some(head) = only.take_if(|_| kid.named) {
                if out.len() > from {
                    let steps = out.split_off(from);
                    let mut step = self.step(Kind::Cases, kid, "is compiled".into());
                    step.head = (kid.start, kid.start);
                    step.parts.push(Part { head, at: 0, steps, breaks: true });
                    out.push(step);
                }
            }
            before = kid.line + self.text.get(kid.start..kid.end).map_or(0, |text| text.trim_end().matches('\n').count());
            if kid.named {
                if let (true, Some(last)) = (out.len() > from, out.last_mut()) {
                    last.said = first_sentence(&said);
                }
                said.clear();
            }
        }
    }

    fn block(&self, tree: &Tree) -> Vec<Step> {
        let mut out = Vec::new();
        if tree.named && has(&tree.kind, &["block", "body", "clause"]) {
            self.each(&tree.kids, &mut out);
        } else {
            self.steps(tree, &mut out);
        }
        // (the last word of a block may be its value: a name says nothing by itself)
        let last = tree.kids.iter().rfind(|kid| kid.named && !kid.kind.contains("comment"));
        match last {
            _ if out.is_empty() => self.value(tree, &mut out),
            Some(last) if tree.named && has(&tree.kind, &["block"]) && !has(&last.kind, &["statement", "declaration", "item"]) && out.last().is_some_and(|step| step.end <= last.start) => self.value(last, &mut out),
            _ => {}
        }
        out
    }

    /// What a branch is worth, where that is all it says.
    fn value(&self, tree: &Tree, out: &mut Vec<Step>) {
        let block = has(&tree.kind, &["block", "body", "clause"]);
        let mut kids = tree.kids.iter().filter(|kid| kid.named && !kid.kind.contains("comment"));
        let only = if block { kids.next().filter(|_| kids.next().is_none()) } else { Some(tree).filter(|tree| tree.named) };
        if let Some(only) = only.filter(|only| !has(&only.kind, &["pass", "empty", "statement_block"]) || only.kind == "expression_statement") {
            let text = self.text(only).trim_end_matches(';').to_string();
            if !text.is_empty() && text != "{}" && text != "()" {
                let mut step = self.step(Kind::Local, only, text.clone());
                step.name = text;
                out.push(step);
            }
        }
    }

    fn steps(&self, tree: &Tree, out: &mut Vec<Step>) {
        let kind = tree.kind.as_str();
        if !tree.named || kind.contains("comment") {
            return;
        }
        if tree.is_function() {
            let mut step = self.step(Kind::Later, tree, String::new());
            step.into = tree.field("name").map(|it| names(&self.text(it))).unwrap_or_default();
            let steps = tree.field("body").map(|body| self.block(body)).unwrap_or_default();
            step.parts.push(Part { head: String::new(), at: 0, steps, breaks: false });
            out.push(step);
            return;
        }
        let (condition, then, other) = (tree.field("condition"), tree.field("consequence"), tree.field("alternative"));
        // what the compiler decides
        if starts(kind, &["preproc_if"]) {
            let first = |tree: &Tree| squeeze(self.text.get(tree.start..tree.end).unwrap_or_default().lines().next().unwrap_or_default());
            let mut step = self.step(Kind::Cases, tree, "is compiled".into());
            step.head = (tree.start, tree.start);
            let mut now = Some(tree);
            while let Some(part) = now {
                let next = part.field("alternative");
                let mut steps = Vec::new();
                for kid in part.kids.iter().filter(|kid| kid.field.is_none() && kid.named && next.is_none_or(|next| next.start != kid.start)) {
                    self.steps(kid, &mut steps);
                }
                step.parts.push(Part { head: first(part), at: step.parts.len(), steps, breaks: true });
                now = next;
            }
            if step.parts.iter().all(|part| part.steps.is_empty()) {
                return;
            }
            out.push(step);
            return;
        }
        let bare = |text: String| match text.strip_prefix('(').and_then(|text| text.strip_suffix(')')) {
            Some(inner) if inner.chars().try_fold(0i32, |deep, c| match c {
                '(' => Some(deep + 1),
                ')' => (deep > 0).then_some(deep - 1),
                _ => Some(deep),
            }).is_some() => inner.trim().to_string(),
            _ => text,
        };
        if starts(kind, &["for_", "while_", "loop_", "do_"]) || kind.contains("_for_") {
            if let Some(body) = tree.field("body") {
                for kid in tree.kids.iter().filter(|kid| kid.start != body.start) {
                    self.steps(kid, out);
                }
                let mut head = self.text.get(tree.start..body.start).unwrap_or_default().to_string();
                for kid in tree.kids.iter().filter(|kid| kid.kind.contains("comment") && kid.end <= body.start) {
                    head = head.replace(self.text.get(kid.start..kid.end).unwrap_or_default(), "");
                }
                let mut head = squeeze(&head);
                if head.is_empty() || head == "do" {
                    head = format!("do … while {}", condition.map(|it| bare(self.text(it))).unwrap_or_default());
                }
                let mut step = self.step(Kind::Loop, tree, head.clone());
                step.head = (tree.start, body.start);
                step.parts.push(Part { head, at: 0, steps: self.block(body), breaks: false });
                out.push(step);
                return;
            }
        }
        if let (Some(condition), Some(then)) = (condition, then) {
            if let Some(first) = tree.field("initializer") {
                self.steps(first, out);
            }
            self.steps(condition, out);
            let text = bare(self.text(condition));
            let mut step = self.step(Kind::If, tree, text.clone());
            step.head = (condition.start, condition.end);
            step.parts.push(Part { head: text, at: 0, steps: self.block(then), breaks: false });
            // (some grammars list every `elif` and the `else` side by side)
            let others: Vec<&Tree> = tree.kids.iter().filter(|kid| kid.field == Some("alternative")).collect();
            if others.len() > 1 || others.iter().any(|other| other.kind.contains("clause") && other.field("condition").is_some()) {
                let mut rest: Option<Vec<Step>> = None;
                for other in others.iter().rev() {
                    let steps = match (other.field("condition"), other.field("consequence")) {
                        (Some(condition), Some(then)) => {
                            let mut steps = Vec::new();
                            self.steps(condition, &mut steps);
                            let text = bare(self.text(condition));
                            let mut step = self.step(Kind::If, other, text.clone());
                            step.head = (condition.start, condition.end);
                            step.parts.push(Part { head: text, at: 0, steps: self.block(then), breaks: false });
                            if let Some(rest) = rest.take() {
                                step.parts.push(Part { head: "else".into(), at: 1, steps: rest, breaks: false });
                            }
                            steps.push(step);
                            steps
                        }
                        _ => self.block(other),
                    };
                    rest = Some(steps);
                }
                step.parts.push(Part { head: "else".into(), at: 1, steps: rest.unwrap_or_default(), breaks: false });
            } else if let Some(other) = other {
                step.parts.push(Part { head: "else".into(), at: 1, steps: self.block(other), breaks: false });
            }
            // (`a ? b : c`, where there is nothing more to it)
            if has(kind, &["ternary", "conditional_expression"]) && step.parts.iter().all(|part| part.steps.iter().all(|step| step.kind == Kind::Local)) && step.parts.iter().all(|part| part.steps.iter().all(|step| matches!(step.kind, Kind::Call | Kind::Local) && step.parts.is_empty())) {
                for part in &mut step.parts {
                    out.extend(part.steps.drain(..).filter(|step| step.kind == Kind::Call));
                }
                return;
            }
            out.push(step);
            return;
        }
        if let (Some(other), None, None) = (other, condition, then) {
            let (pattern, value) = (tree.field("pattern"), tree.field("value"));
            if let Some(value) = value {
                self.steps(value, out);
            }
            let text = match (pattern, value) {
                (Some(pattern), Some(value)) => format!("{} isn't {}", self.text(value), self.text(pattern)),
                _ => "otherwise".into(),
            };
            let mut step = self.step(Kind::If, tree, text.clone());
            step.head = (tree.start, other.start);
            step.into = pattern.map(|it| names(&self.text(it))).unwrap_or_default();
            step.parts.push(Part { head: text, at: 0, steps: self.block(other), breaks: false });
            out.push(step);
            return;
        }
        if starts(kind, &["match_", "switch_", "select_", "expression_switch", "type_switch"]) && !has(kind, &["arm", "case", "body", "block", "pattern", "default"]) {
            let value = tree.field("value").or(condition).or_else(|| tree.field("subject"));
            if let Some(value) = value {
                self.steps(value, out);
            }
            let body = tree.field("body").unwrap_or(tree);
            let mut step = self.step(Kind::Cases, tree, value.map(|it| bare(self.text(it))).unwrap_or_default());
            step.head = value.map_or((tree.start, tree.start), |it| (it.start, it.end));
            for arm in body.kids.iter().filter(|arm| arm.named && (has(&arm.kind, &["case", "default", "group", "rule"]) || arm.kind.ends_with("arm"))) {
                let pattern = arm.field("pattern").or_else(|| arm.field("value")).or_else(|| arm.field("type")).or_else(|| arm.field("communication")).or_else(|| arm.kids.iter().rfind(|kid| kid.kind.ends_with("label")));
                let mut steps = Vec::new();
                let from = arm.kids.iter().rposition(|kid| pattern.is_some_and(|it| kid.start == it.start || it.field.is_some() && kid.field == it.field)).map_or(0, |at| at + 1);
                self.each(&arm.kids[from..], &mut steps);
                if steps.is_empty() {
                    if let Some(value) = arm.field("value").filter(|it| Some(it.start) != pattern.map(|it| it.start)) {
                        self.value(value, &mut steps);
                    }
                }
                let head = pattern.map_or("otherwise".into(), |it| {
                    let last = arm.kids.iter().rfind(|kid| it.field.is_some() && kid.field == it.field).unwrap_or(it);
                    squeeze(self.text.get(it.start..last.end).unwrap_or_default())
                });
                let head = if head == "default" { "otherwise".into() } else { head.strip_prefix("case ").unwrap_or(&head).to_string() };
                step.parts.push(Part { head, at: step.parts.len(), steps, breaks: false });
            }
            // where an arm ends with `break`, one without it goes on into the next
            step.falls = matches!(kind, "switch_statement" | "switch_expression") && !body.kids.iter().any(|arm| arm.kind.contains("rule"));
            if step.falls {
                for part in &mut step.parts {
                    if part.steps.last().is_some_and(|step| step.kind == Kind::Exit && step.text == "break") {
                        part.steps.pop();
                        part.breaks = true;
                    }
                }
            }
            out.push(step);
            return;
        }
        if kind == "try_statement" {
            let mut step = self.step(Kind::Try, tree, "try".into());
            if let Some(body) = tree.field("body") {
                step.parts.push(Part { head: "try".into(), at: 0, steps: self.block(body), breaks: false });
            }
            for kid in tree.kids.iter().filter(|kid| kid.named && has(&kid.kind, &["catch", "except", "finally", "else"])) {
                let head = if kid.kind.contains("finally") { "in any case" } else if kid.kind.contains("else") { "if nothing failed" } else { "if that fails" };
                step.parts.push(Part { head: head.into(), at: step.parts.len(), steps: self.block(kid), breaks: false });
            }
            out.push(step);
            return;
        }
        if kind == "try_expression" {
            for kid in &tree.kids {
                self.steps(kid, out);
            }
            out.push(self.step(Kind::Fail, tree, String::new()));
            return;
        }
        if starts(kind, &["return_", "throw_", "raise_", "break_", "continue_", "goto_"]) {
            for kid in &tree.kids {
                self.steps(kid, out);
            }
            out.push(self.step(Kind::Exit, tree, self.text(tree).trim_end_matches(';').to_string()));
            return;
        }
        let target = tree.field("left").or_else(|| tree.field("pattern")).or_else(|| tree.field("name")).or_else(|| tree.field("declarator"));
        let value = tree.field("right").or_else(|| tree.field("value"));
        let declares = has(kind, &["declarat", "var_spec", "const_spec"]) && !kind.contains("function");
        let named = target.map(|it| self.text(it)).unwrap_or_default();
        let python = kind == "assignment" && !has(&named, &[".", "["]);
        if let (true, Some(target), Some(value)) = (declares || python, target, value) {
            let from = out.len();
            self.steps(value, out);
            let into = names(&named);
            // (the call that is the whole value; else what comes before it is said by the value)
            let end = |step: &Step| step.end + self.text.get(step.end..value.end).map_or(0, |rest| rest.len() - rest.trim_start_matches([' ', '?', ')', '!', ';', '\n']).len());
            let start = |step: &Step| self.text.get(value.start..step.start).map_or(0, |before| before.trim_start_matches(['(', '&', '*', ' ']).trim_start_matches("await").trim_start_matches("yield").trim_matches([' ', '(']).len());
            let whole = out[from..].iter().rposition(|step| step.kind != Kind::Fail).map(|at| at + from).filter(|&at| matches!(out[at].kind, Kind::Call | Kind::Later | Kind::Cases | Kind::If | Kind::Loop) && end(&out[at]) >= value.end && start(&out[at]) == 0);
            match whole {
                Some(at) => out[at].into = into,
                None => {
                    let mut step = self.step(Kind::Local, tree, format!("{named} = {}", self.text(value)));
                    step.into = into;
                    step.name = named;
                    step.head = (target.start, tree.end);
                    out.push(step);
                }
            }
            return;
        }
        if let (true, Some(left)) = (kind.contains("assign"), tree.field("left")) {
            if let Some(right) = tree.field("right") {
                self.steps(right, out);
            }
            let name = self.text(left);
            // (a grammar that has one word for giving a name and changing it says only the rest)
            if has(&name, &[".", "[", "->", "*"]) || kind.ends_with("expression") || kind.ends_with("expr") || kind.ends_with("statement") || kind.contains("augmented") {
                let mut step = self.step(Kind::Write, tree, self.text(tree).trim_end_matches(';').to_string());
                step.name = name.clone();
                if !has(&name, &[".", "[", "->", "*"]) {
                    step.into = names(&name);
                }
                out.push(step);
            }
            return;
        }
        if has(kind, &["update_expression", "inc_statement", "dec_statement"]) {
            let mut step = self.step(Kind::Write, tree, self.text(tree).trim_end_matches(';').to_string());
            step.name = step.text.trim_matches(['+', '-']).to_string();
            step.into = names(&step.name);
            out.push(step);
            return;
        }
        let called = tree.field("function").filter(|_| kind.contains("call")).or_else(|| tree.field("macro")).or_else(|| tree.field("constructor"))
            .or_else(|| tree.field("arguments").filter(|_| !has(kind, &["type", "annotation", "constant", "declar"])).and_then(|_| tree.field("name").or_else(|| tree.field("type"))));
        if let Some(called) = called {
            if !called.kind.ends_with("identifier") {
                for kid in &called.kids {
                    self.steps(kid, out);
                }
            }
            let mut given = Vec::new();
            for kid in tree.kids.iter().filter(|kid| kid.start != called.start) {
                self.steps(kid, &mut given);
            }
            let (given, before): (Vec<_>, Vec<_>) = given.into_iter().partition(|step| step.kind == Kind::Later && step.text.is_empty());
            out.extend(before);
            // (one that is only an expression is said by the call)
            let (given, short): (Vec<_>, Vec<_>) = given.into_iter().partition(|step| {
                let text = self.text.get(step.start..step.end).unwrap_or_default();
                text.trim_end().ends_with('}') && !text.contains("=> {{") || text.len() > 70 || text.contains('\n')
                    // (one of several by name, `{ sql: () => … }`)
                    || self.text.get(..step.start).is_some_and(|before| before.trim_end().ends_with(':') && !before.trim_end().ends_with("::"))
            });
            for step in short {
                out.extend(step.parts.into_iter().flat_map(|part| part.steps).filter(|step| step.kind == Kind::Call));
            }
            // (its last name: `b` of `a.b()`)
            let mut last = called;
            while let Some(next) = last.field("field").or_else(|| last.field("property")).or_else(|| last.field("name")).or_else(|| last.field("function")) {
                last = next;
            }
            let mut step = self.step(Kind::Call, tree, self.text(tree));
            step.line = self.text.get(..last.start).map_or(tree.line, |before| tree.line + before[tree.start..].matches('\n').count());
            step.name = self.text(last);
            step.name_at = last.start;
            for given in given {
                // (the head of the function: what it takes)
                let head = self.text.get(given.start..given.end).unwrap_or_default();
                let head = squeeze(head.split(['{', '\n']).next().unwrap_or_default());
                step.text = step.text.replace(&squeeze(self.text.get(given.start..given.end).unwrap_or_default()), "…");
                let steps = given.parts.into_iter().flat_map(|part| part.steps).collect();
                step.parts.push(Part { head, at: step.parts.len(), steps, breaks: false });
            }
            out.push(step);
            return;
        }
        if starts(kind, &["yield"]) {
            for kid in &tree.kids {
                self.steps(kid, out);
            }
            let mut step = self.step(Kind::Call, tree, self.text(tree).trim_end_matches(';').to_string());
            step.name = "yield".into();
            out.push(step);
            return;
        }
        if starts(kind, &["defer_", "go_statement"]) {
            let mut steps = Vec::new();
            for kid in &tree.kids {
                self.steps(kid, &mut steps);
            }
            let head = if kind.starts_with("defer") { "at the end" } else { "beside it" };
            let mut step = self.step(Kind::Later, tree, head.into());
            step.parts.push(Part { head: head.into(), at: 0, steps, breaks: false });
            out.push(step);
            return;
        }
        self.each(&tree.kids, out);
    }

    /// Every `if`, `for`, `return`, `+=` below `tree` that no step stands for.
    fn unread(&self, tree: &Tree, steps: &[Step], out: &mut Vec<(usize, String)>) {
        if !tree.named {
            let word = tree.kind.as_str();
            let fits: &[Kind] = match word {
                "if" | "elif" | "unless" => &[Kind::If, Kind::Cases],
                "for" | "while" | "loop" | "do" => &[Kind::Loop],
                "return" | "throw" | "raise" | "break" | "continue" | "goto" => &[Kind::Exit],
                "switch" | "match" | "select" => &[Kind::Cases],
                "+=" | "-=" | "*=" | "/=" | "|=" | "&=" | "||=" | "&&=" | "??=" | "++" | "--" => &[Kind::Write, Kind::Loop, Kind::Exit],
                _ => return,
            };
            fn covers(step: &Step, at: usize, fits: &[Kind], text: &str) -> bool {
                let write = fits[0] == Kind::Write;
                let near = |from: usize| from <= at && (write || text.get(from..at).is_some_and(|before| before.len() < 24 && !before.contains(';')));
                let own = fits.contains(&step.kind) && near(step.start) && (!write || at < step.head.1.max(step.head.0 + 1));
                // (its own text says it: a short function handed on, a condition, a value)
                let quoted = step.head.0 <= at && at < step.head.1 && step.parts.is_empty();
                let broke = step.kind == Kind::Cases && fits.contains(&Kind::Exit) && step.falls && step.start <= at && at < step.end;
                own || quoted || broke || step.parts.iter().any(|part| part.steps.iter().any(|step| covers(step, at, fits, text)))
            }
            if !steps.iter().any(|step| covers(step, tree.start, fits, self.text)) {
                out.push((tree.line, word.to_string()));
            }
            return;
        }
        // (a comprehension and a pattern's guard are said by the text around them)
        if has(&tree.kind, &["comprehension", "generator", "for_in_clause", "if_clause", "guard", "type", "match_pattern", "impl_item"]) {
            return;
        }
        for kid in tree.kids.iter().filter(|kid| !(tree.kind.starts_with("do_") && kid.kind == "while")) {
            self.unread(kid, steps, out);
        }
    }

    fn functions(&self, path: &Path, tree: &Tree, parent: Option<&Tree>, out: &mut Vec<Arc<Func>>) {
        if tree.is_function() {
            let named = tree.field("name").or_else(|| {
                let mut at = tree.field("declarator")?;
                while let Some(next) = at.field("declarator") {
                    at = next;
                }
                Some(at)
            });
            let named = named.or_else(|| parent.filter(|_| tree.is_anonymous()).and_then(|it| it.field("name")));
            if let Some(name) = named {
                let steps = tree.field("body").map(|body| self.block(body)).unwrap_or_default();
                let mut unread = Vec::new();
                if let Some(body) = tree.field("body") {
                    self.unread(body, &steps, &mut unread);
                }
                out.push(Arc::new(Func {
                    unread,
                    path: path.to_path_buf(),
                    name: self.text(name),
                    name_at: name.start,
                    line: tree.line,
                    last: tree.line + self.text.get(tree.start..tree.end).map_or(0, |text| text.matches('\n').count()),
                    start: tree.start,
                    end: tree.end,
                    steps,
                    broken: tree.is_broken(),
                }));
            }
        }
        for kid in &tree.kids {
            self.functions(path, kid, Some(tree), out);
        }
    }
}

/// The words of a comment, without its signs.
pub fn words(comment: &str) -> String {
    squeeze(&comment.lines().map(|line| line.trim().trim_start_matches(['/', '*', '#', '!', '-', ';', '"', '\'']).trim_end_matches(['/', '*', '"', '\'']).trim()).collect::<Vec<_>>().join(" "))
}

/// The first sentence, where it is one: words, and no code that somebody switched off.
pub fn first_sentence(words: &str) -> String {
    let end = words.match_indices(". ").map(|(at, _)| at).find(|&at| !["e.g", "i.e", "etc", "vs"].iter().any(|short| words[..at].ends_with(short))).unwrap_or(words.len());
    let text = words[..end].trim_end_matches(['.', ':']).trim();
    let code = text.ends_with([';', '{', '}', ',']) || has(text, &["(); ", " = ", "==", "&&", "->", "@ts-", "eslint", "nolint", "TODO", "FIXME", "clippy", "noqa", "---", "===", "http"]);
    let plain = text.split(' ').filter(|word| word.chars().all(|c| c.is_alphabetic() || matches!(c, '\'' | ',' | '-' | '`' | '.' | '(' | ')'))).count();
    let all = text.split(' ').count();
    if code || all < 2 || plain * 3 < all * 2 { String::new() } else { text.to_string() }
}

/// The names in `a, b`, `(a, mut b)`, `{ a: b }`.
pub fn names(text: &str) -> Vec<String> {
    let mut all: Vec<String> = text.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '$').filter(|name| name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')).filter(|name| !matches!(*name, "_" | "mut" | "ref" | "Some" | "Ok" | "Err" | "const" | "let" | "var")).map(String::from).collect();
    all.dedup();
    all
}

impl File {
    pub fn read(loader: &Loader, path: &Path) -> Option<File> {
        let text = std::fs::read_to_string(path).ok()?;
        if text.len() > 1_500_000 {
            return None;
        }
        let rope = Rope::from(text.as_str());
        let language = loader.language_for_filename(path)?;
        let syntax = Syntax::new(rope.slice(..), language, loader).ok()?;
        let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
        let line_of = |at: usize| starts.partition_point(|&start| start <= at) - 1;
        let root = syntax.tree().root_node();
        let tree = Tree::read(&mut root.walk(), &line_of);
        let mut funcs = Vec::new();
        Reader { text: &text }.functions(path, &tree, None, &mut funcs);
        Some(File { path: path.to_path_buf(), lines: text.lines().map(|line| line.replace('\t', "    ")).collect(), text, funcs, tree })
    }

    /// The innermost function with a name around `at`.
    pub fn around(&self, at: usize) -> Option<&Arc<Func>> {
        self.funcs.iter().filter(|func| func.start <= at && at < func.end).min_by_key(|func| func.end - func.start)
    }

    pub fn byte(&self, line: usize, character: usize) -> usize {
        let mut start = 0;
        for (at, text) in self.text.split_inclusive('\n').enumerate() {
            if at == line {
                let mut units = 0;
                for (byte, c) in text.char_indices() {
                    if units >= character {
                        return start + byte;
                    }
                    units += c.len_utf16();
                }
                return start + text.trim_end().len();
            }
            start += text.len();
        }
        start
    }

    /// Whether the name at `at` is called there, or handed on.
    pub fn is_called(&self, at: usize) -> Option<bool> {
        let mut path = Vec::new();
        self.tree.path_to(at, &mut path);
        if path.iter().any(|node| has(&node.kind, &["import", "use_declaration", "package_clause"])) {
            return None;
        }
        let deep = path.len();
        for up in (0..deep.saturating_sub(1)).rev() {
            let (node, kid) = (path[up], path[up + 1]);
            if matches!(kid.field, Some("function" | "macro" | "constructor")) {
                return Some(true);
            }
            if !matches!(kid.field, Some("field" | "property" | "name")) && !node.kind.ends_with("identifier") {
                break;
            }
        }
        Some(false)
    }

    /// The position of `at` as servers count.
    pub fn position(&self, at: usize) -> (u32, u32) {
        let before = self.text.get(..at).unwrap_or_default();
        let line = before.matches('\n').count();
        let start = before.rfind('\n').map_or(0, |at| at + 1);
        (line as u32, before[start..].encode_utf16().count() as u32)
    }
}

/// Whether these steps end the function, or the round of its loop, for certain.
pub fn leaves(steps: &[Step]) -> bool {
    for step in steps.iter().rev() {
        match step.kind {
            Kind::Exit => return true,
            Kind::If if step.parts.len() == 2 => return step.parts.iter().all(|part| leaves(&part.steps)),
            Kind::Call | Kind::Write | Kind::Fail | Kind::Later => {}
            _ => return false,
        }
    }
    false
}

/// A thing that must hold for the program to arrive at a place.
#[derive(Debug, Clone)]
pub struct Must {
    pub line: usize,
    pub word: &'static str,
    pub text: String,
}

/// What must hold to arrive at `at`, and how many other ways out were passed.
pub fn way(steps: &[Step], at: usize, out: &mut Vec<Must>, passed: &mut usize) -> bool {
    fn exits(steps: &[Step]) -> usize {
        steps.iter().map(|step| match step.kind {
            Kind::Exit | Kind::Fail => 1,
            Kind::Later | Kind::Call => 0,
            _ => step.parts.iter().map(|part| exits(&part.steps)).sum(),
        }).sum()
    }
    for step in steps {
        for part in &step.parts {
            let (mut inner, mut more) = (Vec::new(), 0);
            if way(&part.steps, at, &mut inner, &mut more) {
                let must = |word, text: &str| Must { line: step.line, word, text: text.to_string() };
                match step.kind {
                    Kind::If if part.at == 0 => out.push(must("if", &step.text)),
                    Kind::If => out.push(must("not", &step.text)),
                    Kind::Cases => out.push(must("if", &format!("{} is {}", step.text, part.head))),
                    Kind::Loop => out.push(must("in", &part.head)),
                    Kind::Try if part.at > 0 => out.push(must("if", if part.head == "in any case" { "(in any case)" } else { "the try before it failed" })),
                    Kind::Call => out.push(must("later", &format!("{} runs the function it is given", step.name))),
                    Kind::Later => out.push(must("later", if step.text.is_empty() { "in a function that is handed on here" } else { &step.text })),
                    _ => {}
                }
                out.append(&mut inner);
                *passed += more;
                return true;
            }
        }
        if step.start <= at && at < step.end && !matches!(step.kind, Kind::Fail | Kind::Later) {
            return true;
        }
        if step.start > at {
            // between two steps
            return true;
        }
        match step.kind {
            Kind::If => {
                let gone: Vec<bool> = step.parts.iter().map(|part| leaves(&part.steps)).collect();
                match gone.as_slice() {
                    [true] | [true, false] => out.push(Must { line: step.line, word: "not", text: step.text.clone() }),
                    [false, true] => out.push(Must { line: step.line, word: "if", text: step.text.clone() }),
                    _ => {}
                }
                *passed += step.parts.iter().zip(&gone).map(|(part, gone)| exits(&part.steps).saturating_sub(usize::from(*gone))).sum::<usize>();
            }
            Kind::Cases => {
                let left: Vec<&str> = step.parts.iter().filter(|part| !leaves(&part.steps)).map(|part| part.head.as_str()).collect();
                if left.len() < step.parts.len() && !left.is_empty() {
                    out.push(Must { line: step.line, word: "if", text: format!("{} is {}", step.text, left.join(" or ")) });
                }
                *passed += step.parts.iter().filter(|part| !leaves(&part.steps)).map(|part| exits(&part.steps)).sum::<usize>();
            }
            Kind::Fail => *passed += 1,
            Kind::Loop | Kind::Try => *passed += step.parts.iter().map(|part| exits(&part.steps)).sum::<usize>(),
            _ => {}
        }
    }
    false
}

/// What a place does to the field or the variable that it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Does {
    /// Where it is declared.
    Declares,
    /// The thing it is a part of is made here.
    Born,
    Set,
    /// It had a value, and gets another made of it, or a part of it does.
    Changes,
    /// A method is called on it, or its place is handed on: the text can't say more.
    MayChange,
    Decides,
    Reads,
    /// Its name for the world outside, in a text: `"parsing_error_count"`.
    Told,
}

#[derive(Debug, Clone)]
pub struct Use {
    pub does: Does,
    /// The value that it gets.
    pub value: String,
    /// Where its value goes on: the words, and the place of the name that has it then.
    pub on: Option<(String, Option<usize>)>,
}

impl File {
    fn squeezed(&self, tree: &Tree) -> String {
        squeeze(self.text.get(tree.start..tree.end).unwrap_or_default())
    }

    /// The last name in a place that is written to: `a.b.c` is `c`.
    fn last_name(tree: &Tree) -> Option<usize> {
        if tree.kids.is_empty() {
            return tree.kind.ends_with("identifier").then_some(tree.start);
        }
        tree.kids.iter().rev().filter(|kid| kid.named && !has(&kid.kind, &["argument", "type"])).find_map(Self::last_name)
    }

    pub fn used(&self, at: usize) -> Option<Use> {
        let mut path = Vec::new();
        self.tree.path_to(at, &mut path);
        if path.iter().any(|node| has(&node.kind, &["import", "use_declaration", "package_clause", "comment"])) {
            return None;
        }
        let of = |does, value: String| Some(Use { does, value, on: None });
        // from the name to the whole of `a.b.name`; and on, where it is only a part of what is meant
        let mut up = path.len() - 1;
        let mut inner = false;
        let access = |node: &Tree| has(&node.kind, &["field_expression", "member_expression", "selector_expression", "attribute", "field_access", "subscript", "index_expression", "parenthesized", "non_null", "pointer_expression", "scoped_identifier", "unary_expression", "expression_list", "pattern_list"]);
        while up > 0 {
            let (node, kid) = (path[up - 1], path[up]);
            if node.kind == "unary_expression" || node.kind == "pointer_expression" {
                let text = self.text.get(node.start..kid.start).unwrap_or_default();
                if text.trim() == "&" {
                    return of(Does::MayChange, String::new());
                }
                if text.trim() != "*" {
                    break;
                }
            }
            if !access(node) {
                break;
            }
            if has(&node.kind, &["field_", "member_", "selector_", "attribute", "subscript", "index_"]) && !matches!(kid.field, Some("field" | "property" | "attribute" | "name")) {
                // (`list[status]`: only read, to find something)
                let first = node.kids.iter().find(|kid| kid.named).is_some_and(|first| first.start == kid.start);
                if !first {
                    break;
                }
                inner = true;
            }
            up -= 1;
        }
        let whole = path[up];
        if up == 0 {
            return of(Does::Reads, String::new());
        }
        let (node, kid) = (path[up - 1], path[up]);
        let right = |node: &Tree| node.field("right").or_else(|| node.field("value")).map(|value| self.squeezed(value)).unwrap_or_default();
        let first = node.kids.iter().find(|kid| kid.named).is_some_and(|first| first.start == kid.start);
        if has(&node.kind, &["assignment", "assign"]) && (kid.field == Some("left") || kid.field.is_none() && first) {
            let sign = node.field("operator").map(|it| self.squeezed(it)).or_else(|| node.kids.iter().find(|kid| !kid.named).map(|it| self.squeezed(it))).unwrap_or_default();
            let more = has(&node.kind, &["augmented", "compound"]) || sign.len() > 1 && sign != ":=";
            let value = right(node);
            let does = if more || inner { Does::Changes } else { Does::Set };
            return of(does, if more { format!("{sign} {value}") } else { format!("= {value}") });
        }
        if has(&node.kind, &["update_expression", "inc_statement", "dec_statement"]) {
            return of(Does::Changes, self.squeezed(node));
        }
        if node.kind.starts_with("reference_expression") && node.kids.iter().any(|kid| kid.kind.contains("mutable")) {
            return of(Does::MayChange, String::new());
        }
        if has(&node.kind, &["call", "invocation"]) && matches!(kid.field, Some("function" | "object")) && inner {
            return of(Does::MayChange, self.squeezed(node));
        }
        // `Row { status: x }`
        let mut key = up;
        while key > 1 && has(&path[key - 1].kind, &["literal_element", "designator"]) {
            key -= 1;
        }
        let (pair, own) = (path[key - 1], path[key]);
        if has(&pair.kind, &["shorthand_field_initializer", "shorthand_property_identifier"]) || own.kind == "shorthand_property_identifier" {
            return of(Does::Born, String::new());
        }
        if has(&pair.kind, &["field_initializer", "keyed_element", "initializer_pair", "keyword_argument"]) || pair.kind == "pair" {
            let first = pair.kids.iter().find(|kid| kid.named).is_some_and(|first| first.start == own.start);
            if first {
                return of(Does::Born, pair.kids.iter().rev().find(|kid| kid.named).filter(|value| value.start != own.start).map(|value| format!("= {}", self.squeezed(value))).unwrap_or_default());
            }
        }
        if has(&node.kind, &["field_declaration", "declarator", "var_spec", "const_spec", "static_item", "const_item", "property_signature", "public_field", "field_definition", "variable_declaration", "short_var", "let_declaration", "required_parameter", "parameter"])
            && matches!(kid.field, Some("name" | "declarator" | "pattern" | "left")) {
            let value = right(node);
            return of(Does::Declares, if value.is_empty() { value } else { format!("= {value}") });
        }
        // what it is read for: up to the statement
        let mut direct = true;
        let mut on = None;
        for up in (0..up).rev() {
            let (node, kid) = (path[up], path[up + 1]);
            if node.is_function() || has(&node.kind, &["block", "body"]) && !node.kind.contains("literal") {
                break;
            }
            // (what an arm gives isn't what it is chosen by)
            let choice = has(&node.kind, &["switch", "match", "case"]) && matches!(kid.field, Some("value" | "condition" | "subject")) && !(node.kind == "match_arm" && kid.field == Some("value"));
            if kid.field == Some("condition") || choice || node.kind.contains("match_pattern") {
                return Some(Use { does: Does::Decides, value: self.squeezed(kid), on });
            }
            if on.is_some() {
                continue;
            }
            if has(&node.kind, &["assignment", "assign", "short_var"]) && kid.field == Some("right") {
                let to = node.field("left")?;
                on = Some((if direct { format!("copied into {}", self.squeezed(to)) } else { format!("goes into {}", self.squeezed(to)) }, Self::last_name(to)));
            } else if has(&node.kind, &["declarator", "let_declaration", "var_spec", "local_variable"]) && matches!(kid.field, Some("value" | "initializer")) || node.kind == "let_declaration" && kid.field == Some("value") {
                let to = node.field("name").or_else(|| node.field("pattern")).or_else(|| node.field("declarator"))?;
                on = Some((format!("{} {}", if direct { "copied into" } else { "goes into" }, self.squeezed(to)), Self::last_name(to)));
            } else if has(&node.kind, &["field_initializer", "keyed_element", "initializer_pair", "keyword_argument"]) || node.kind == "pair" {
                let to = node.kids.iter().find(|kid| kid.named)?;
                if to.start != kid.start {
                    on = Some((format!("{} {}", if direct { "copied into" } else { "goes into" }, self.squeezed(to)), Self::last_name(to)));
                }
            } else if node.kind.contains("return") {
                on = Some((if direct { "handed back".into() } else { "goes into what is handed back".into() }, None));
            } else if has(&node.kind, &["argument"]) {
                if let Some(call) = up.checked_sub(1).map(|up| path[up]) {
                    let name = call.field("function").or_else(|| call.field("name")).or_else(|| call.field("macro")).or_else(|| call.field("constructor"));
                    if let Some(name) = name {
                        // (`Some(x)`, `int(x)` hand it on as it is)
                        on = Some((format!("given to {}", self.squeezed(name).chars().take(40).collect::<String>()), None));
                    }
                }
            } else if !has(&node.kind, &["expression_list", "parenthesized", "reference", "literal_element", "await", "try_expression", "as_expression", "type_cast", "unary", "pointer"]) {
                direct = false;
            }
        }
        let _ = whole;
        Some(Use { does: Does::Reads, value: String::new(), on })
    }
}

pub fn is_test(path: &Path) -> bool {
    path.to_string_lossy().to_lowercase().split(['/', '.', '_', '-']).any(|part| matches!(part, "test" | "tests" | "spec" | "testdata" | "mock" | "mocks"))
}
