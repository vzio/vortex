//! ROUGH: the life of a type: what is in it, where one is made, what keeps it, who uses it and
//! for what, what changes it, and what is said about its end. Read off the kinds of the syntax
//! tree's nodes and the places a server names; no language is named here.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{has, squeeze, Does, File, Func, Tree};

#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub at: usize,
    pub line: usize,
    /// Its type, as it is written.
    pub text: String,
    /// The names in it.
    pub names: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Def {
    pub name: String,
    pub at: usize,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub fields: Vec<Field>,
    /// What its head says that it is one of.
    pub is: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Role {
    /// The type of a field: whose, its name, where that is, how it is written.
    Kept(String, String, usize, String),
    /// Of a variable of the module: it lives as long as the program.
    Always(String, usize, String),
    Born,
    /// `Type::name(…)`
    Through(String),
    /// A function takes it, written so.
    Takes(String),
    Gives,
    /// The head of its own methods; with what it is one of.
    Own(Option<String>),
    /// Something is one of it.
    Is(String),
    Named,
}

fn is_def(node: &Tree) -> bool {
    has(&node.kind, &["struct", "class", "enum", "interface", "union", "trait", "record", "type_spec"])
        && !has(&node.kind, &["list", "body", "expression", "initializer", "variant", "literal", "constant", "heritage", "bounds", "pattern", "parent"])
        && node.field("name").is_some()
}

fn is_field(node: &Tree) -> bool {
    has(&node.kind, &["field_declaration", "field_definition", "property_signature", "property_declaration", "enum_variant", "enum_constant"]) && !node.kind.ends_with("_list")
}

fn deep_name(node: &Tree) -> Option<&Tree> {
    if let Some(name) = node.field("name").or_else(|| node.field("property")) {
        return Some(name);
    }
    let mut at = node.field("declarator")?;
    while let Some(next) = at.field("declarator").or_else(|| at.field("name")) {
        at = next;
    }
    Some(at)
}

/// (`func(*Conn) error`: names what it takes, and keeps nothing)
fn is_signature(kind: &str) -> bool {
    has(kind, &["function_type", "func_type", "function_signature", "bounded_type_fn"])
}

fn type_names(tree: &Tree, text: &str, out: &mut Vec<String>) {
    if is_signature(&tree.kind) {
        return;
    }
    if tree.kids.is_empty() && (tree.kind.contains("type_identifier") || tree.kind == "identifier") {
        out.push(text[tree.start..tree.end].to_string());
    }
    tree.kids.iter().for_each(|kid| type_names(kid, text, out));
}

fn each<'a>(tree: &'a Tree, see: &mut dyn FnMut(&'a Tree) -> bool) {
    if see(tree) {
        tree.kids.iter().for_each(|kid| each(kid, see));
    }
}

impl File {
    fn said(&self, tree: &Tree) -> String {
        squeeze(self.text.get(tree.start..tree.end).unwrap_or_default())
    }

    fn typed(&self, node: &Tree) -> (String, Vec<String>) {
        let of = node.field("type").or_else(|| node.kids.iter().find(|kid| kid.named && has(&kid.kind, &["_list", "type"])));
        let (mut text, mut names) = (String::new(), Vec::new());
        if let Some(of) = of {
            text = self.said(of).trim_start_matches(':').trim().to_string();
            type_names(of, &self.text, &mut names);
        } else if let Some(value) = node.field("value") {
            // (`private x = new X()`)
            text = self.said(value);
            if let Some(made) = value.field("constructor").or_else(|| value.field("function")) {
                type_names(made, &self.text, &mut names);
            }
        }
        (text, names)
    }

    pub fn defs(&self) -> Vec<Def> {
        let mut out = Vec::new();
        each(&self.tree, &mut |node| {
            if is_def(node) {
                let name = node.field("name").unwrap_or(node);
                let mut fields: Vec<Field> = Vec::new();
                for kid in &node.kids {
                    each(kid, &mut |part| {
                        if is_def(part) || part.is_function() && !part.is_anonymous() && !has(&part.kind, &["constructor", "method"]) && !part.kind.contains("function_definition") {
                            return false;
                        }
                        let given = part.kind.contains("parameter") && part.kids.iter().any(|kid| kid.kind.contains("accessibility"));
                        if part.kind.starts_with("ordered_field") {
                            // (`struct Permit(Arc<Limits>)`)
                            for (index, of) in part.kids.iter().filter(|kid| kid.field == Some("type")).enumerate() {
                                let mut names = Vec::new();
                                type_names(of, &self.text, &mut names);
                                fields.push(Field { name: index.to_string(), at: of.start, line: of.line, text: self.said(of), names });
                            }
                            return false;
                        }
                        if is_field(part) || given {
                            let (text, names) = self.typed(part);
                            let named: Vec<&Tree> = part.kids.iter().filter(|kid| kid.field == Some("name")).collect();
                            let named = if named.is_empty() { deep_name(part).or_else(|| part.field("pattern")).into_iter().collect() } else { named };
                            match named.is_empty() {
                                // (what is put into it whole has its type's name)
                                true => fields.push(Field { name: names.last().cloned().unwrap_or_default(), at: part.field("type").map_or(part.start, |of| of.end.saturating_sub(names.last().map_or(0, String::len))), line: part.line, text, names }),
                                false => fields.extend(named.into_iter().map(|name| Field { name: self.said(name), at: name.start, line: name.line, text: text.clone(), names: names.clone() })),
                            }
                            return false;
                        }
                        // `self.x = X(…)` where fields aren't declared
                        if part.kind.starts_with("assignment") {
                            if let (Some(left), Some(right)) = (part.field("left"), part.field("right")) {
                                let whole = self.said(left);
                                if let Some(name) = whole.strip_prefix("self.").or_else(|| whole.strip_prefix("this.")) {
                                    if !name.contains(['.', '[', '(']) && !fields.iter().any(|field| field.name == name) {
                                        let mut names = Vec::new();
                                        if let Some(made) = right.field("function").or_else(|| right.field("constructor")) {
                                            type_names(made, &self.text, &mut names);
                                        }
                                        fields.push(Field { name: name.to_string(), at: left.end - name.len(), line: left.line, text: self.said(right), names });
                                    }
                                }
                            }
                        }
                        true
                    });
                }
                let mut is = Vec::new();
                node.kids.iter().filter(|kid| has(&kid.kind, &["heritage", "superclass", "interfaces", "argument_list"])).for_each(|kid| type_names(kid, &self.text, &mut is));
                out.push(Def { name: self.said(name), at: name.start, line: name.line, start: node.start, end: node.end, fields, is });
            }
            true
        });
        out
    }

    pub fn def_at(&self, at: usize) -> Option<String> {
        self.defs().into_iter().find(|def| def.at == at).map(|def| def.name)
    }

    /// The type that the method around `at` is one of.
    pub fn owner(&self, at: usize) -> Option<String> {
        self.owner_at(at).map(|(name, _)| name)
    }

    /// Its name, and where that is written.
    pub fn owner_at(&self, at: usize) -> Option<(String, usize)> {
        let mut path = Vec::new();
        self.tree.path_to(at, &mut path);
        path.iter().rev().find_map(|node| {
            let of = node.field("receiver").filter(|_| node.is_function()).or_else(|| node.field("type").filter(|_| node.kind.starts_with("impl")));
            if let Some(of) = of {
                // (`(c *Conn)`, `Connector<C>`, `v1::Connector`)
                let of = of.kids.iter().find_map(|kid| kid.field("type")).filter(|_| node.field("receiver").is_some()).unwrap_or(of);
                let mut of = of;
                loop {
                    let next = of.field("name").or_else(|| of.field("type")).or_else(|| of.kids.iter().find(|kid| kid.named && has(&kid.kind, &["type"])));
                    match next {
                        Some(next) if !of.kids.is_empty() => of = next,
                        _ => return Some((self.said(of), of.start)),
                    }
                }
            }
            is_def(node).then(|| node.field("name").map(|name| (self.said(name), name.start))).flatten()
        })
    }

    pub fn is_tested(&self, at: usize) -> bool {
        let mut path = Vec::new();
        self.tree.path_to(at, &mut path);
        path.windows(2).any(|pair| {
            let (node, kid) = (pair[0], pair[1]);
            let here = node.kids.iter().position(|one| one.start == kid.start && one.end == kid.end).unwrap_or(0);
            node.kids[..here].iter().rev().take_while(|one| has(&one.kind, &["attribute", "comment"])).any(|one| one.kind.contains("attribute") && self.said(one).contains("test"))
        })
    }

    fn whole(&self, func: &Func) -> Option<&Tree> {
        let mut path = Vec::new();
        self.tree.path_to(func.name_at, &mut path);
        path.into_iter().find(|node| node.start == func.start && node.end == func.end && node.is_function())
    }

    /// What the function gives back, as it is written.
    pub fn gives(&self, func: &Func) -> String {
        self.whole(func).and_then(|node| node.field("return_type").or_else(|| node.field("result"))).map(|of| self.said(of)).unwrap_or_default()
    }

    /// How a method takes the thing it is a method of: `&mut self`, `c *Conn`.
    pub fn takes(&self, func: &Func) -> Option<String> {
        let node = self.whole(func)?;
        if let Some(of) = node.field("receiver") {
            return Some(self.said(of).trim_matches(['(', ')']).to_string());
        }
        node.field("parameters")?.kids.iter().find(|kid| kid.kind.contains("self") || self.said(kid).starts_with("self:") || kid.kind == "identifier" && self.said(kid) == "self").map(|kid| self.said(kid))
    }

    pub fn role(&self, at: usize) -> Option<Role> {
        let mut path = Vec::new();
        self.tree.path_to(at, &mut path);
        if path.iter().any(|node| has(&node.kind, &["import", "use_declaration", "package_clause", "comment", "export_clause"])) {
            return None;
        }
        if path.iter().any(|node| node.kind.ends_with("pattern")) || path.iter().skip_while(|node| !(is_field(node) || node.kind.contains("parameter"))).any(|node| is_signature(&node.kind)) {
            return Some(Role::Named);
        }
        for up in (0..path.len().saturating_sub(1)).rev() {
            let (node, kid) = (path[up], path[up + 1]);
            let above = up.checked_sub(1).map(|up| path[up]);
            if has(&node.kind, &["struct_expression", "composite_literal", "new_expression", "object_creation"]) {
                let own = self.said(kid);
                let own = own.split('<').next().unwrap_or_default().rsplit(['.', ':', '&']).next().unwrap_or_default().split('[').next().unwrap_or_default().to_string();
                if matches!(kid.field, Some("name" | "type" | "constructor")) && !own.is_empty() && self.text[at..].starts_with(&own) {
                    return Some(Role::Born);
                }
                return Some(Role::Named);
            }
            if node.kind.starts_with("scoped") && node.field("name").is_some_and(|name| name.start > kid.start) && above.is_some_and(|above| above.kind.contains("call")) {
                return Some(Role::Through(node.field("name").map(|name| self.said(name)).unwrap_or_default()));
            }
            if node.kind.contains("call") && !node.kind.contains("type") {
                return Some(if kid.field == Some("function") && kid.kids.is_empty() { Role::Born } else { Role::Named });
            }
            let given = node.kind.contains("parameter") && node.kids.iter().any(|kid| kid.kind.contains("accessibility"));
            if node.kind.starts_with("ordered_field") && !path[..up].iter().any(|node| node.kind.contains("variant")) {
                let owner = path[..up].iter().rev().find(|node| is_def(node)).and_then(|node| node.field("name")).map(|name| self.said(name))?;
                let index = node.kids.iter().filter(|kid| kid.field == Some("type")).position(|one| one.start == kid.start)?;
                return Some(Role::Kept(owner, index.to_string(), kid.start, self.said(kid)));
            }
            if is_field(node) || given {
                let owner = path[..up].iter().rev().find(|node| is_def(node)).and_then(|node| node.field("name")).map(|name| self.said(name))?;
                let (text, names) = self.typed(node);
                let name = deep_name(node).or_else(|| node.field("pattern"));
                if name.is_some_and(|name| name.start <= at && at < name.end) {
                    return None;
                }
                let (name, at) = name.map_or_else(|| (names.last().cloned().unwrap_or_default(), at), |name| (self.said(name), name.start));
                return Some(Role::Kept(owner, name, at, text));
            }
            if node.kind.starts_with("impl") {
                let of = |field: &str| node.field(field).map(|of| self.said(of));
                return match kid.field {
                    Some("type") => Some(Role::Own(of("trait"))),
                    Some("trait") if !path[up..].iter().any(|node| node.kind == "type_arguments") => Some(Role::Is(of("type").unwrap_or_default())),
                    _ => Some(Role::Named),
                };
            }
            if has(&node.kind, &["heritage", "superclass", "super_interfaces", "extends", "implements"]) || is_def(node) && kid.kind == "argument_list" {
                return Some(Role::Is(path[..=up].iter().rev().find(|node| is_def(node)).and_then(|node| node.field("name")).map(|name| self.said(name)).unwrap_or_default()));
            }
            if node.field("name").is_some() && has(&node.kind, &["function", "method", "constructor"]) {
                return Some(match kid.field {
                    Some("receiver") => Role::Own(None),
                    Some("parameters") => Role::Takes(path.iter().skip(up + 2).find(|node| node.kind.contains("parameter")).and_then(|node| node.field("type")).map(|of| self.said(of).trim_start_matches(':').trim().to_string()).unwrap_or_default()),
                    Some("return_type" | "result" | "type") => Role::Gives,
                    _ => Role::Named,
                });
            }
            if has(&node.kind, &["static_item", "const_item", "var_spec", "variable_declarator"]) && kid.field == Some("type") && !path[..up].iter().any(|node| node.is_function()) {
                let name = node.field("name")?;
                return Some(Role::Always(self.said(name), name.start, node.field("type").map(|of| self.said(of)).unwrap_or_default()));
            }
        }
        Some(Role::Named)
    }

    /// What the type named at `at` is given to: `Service` of `Service<Proxy>`, which of its types, and all of it.
    fn given_to(&self, at: usize) -> Option<(String, usize, String)> {
        let mut path = Vec::new();
        self.tree.path_to(at, &mut path);
        let up = path.iter().position(|node| node.kind == "type_arguments")?;
        let index = path[up].kids.iter().filter(|kid| kid.named).position(|kid| path.get(up + 1).is_some_and(|one| one.start == kid.start))?;
        let whole = path[..up].last()?;
        let name = self.text.get(whole.start..path[up].start)?.trim_end_matches(':').rsplit(['.', ':']).next()?.trim().to_string();
        Some((name, index, self.said(whole)))
    }

    /// Whether a field of `def` holds what is given as its type `index`.
    fn holds_given(&self, def: &Def, index: usize) -> bool {
        let head = self.text.get(def.at + def.name.len()..def.end).unwrap_or_default();
        let Some(open) = head.strip_prefix(['<', '[']) else { return false };
        let to = open.find(['>', ']', '{']).unwrap_or(0);
        let Some(name) = open[..to].split(',').nth(index).map(|one| one.split([':', ' ']).find(|part| !part.is_empty()).unwrap_or_default().to_string()) else { return false };
        !name.is_empty() && def.fields.iter().any(|field| !field.text.contains("Phantom") && (field.names.contains(&name) || field.text.split(|c: char| !c.is_alphanumeric() && c != '_').any(|part| part == name)))
    }

    /// Where one is made by a word for its own type (`Self { … }`), in the functions of `name`.
    fn own_births(&self, mine: &dyn Fn(usize) -> bool) -> Vec<usize> {
        let mut out = Vec::new();
        each(&self.tree, &mut |node| {
            if node.kind == "struct_expression" {
                if let Some(of) = node.field("name").filter(|of| self.said(of) == "Self") {
                    if self.owner_at(of.start).is_some_and(|(_, at)| mine(at)) {
                        out.push(of.start);
                    }
                }
            }
            true
        });
        out
    }

    /// The fields that a method calls something on, whatever it does with the answer.
    fn asked(&self, func: &Func, me: &str, fields: &[Field]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let Some(body) = self.whole(func).and_then(|node| node.field("body")) else { return out };
        each(body, &mut |node| {
            if has(&node.kind, &["call", "invocation"]) {
                // (`take_slot(&self.open, max)`)
                for given in node.field("arguments").into_iter().flat_map(|of| &of.kids).filter(|kid| kid.kind.starts_with("reference") || kid.kind.starts_with("unary")) {
                    let text = self.said(given);
                    if let Some(field) = text.trim_start_matches(['&', ' ']).strip_prefix(me).and_then(|rest| rest.strip_prefix('.')) {
                        if fields.iter().any(|one| one.name == field) && !out.contains(&field.to_string()) {
                            out.push(field.to_string());
                        }
                    }
                }
                let text = self.said(node.field("function").unwrap_or(node)).replace("?.", ".").replace(' ', "");
                if let Some(rest) = text.strip_prefix(me).and_then(|rest| rest.strip_prefix('.')) {
                    let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
                    let call = rest[end..].trim_start_matches('.').split('(').next().unwrap_or_default();
                    if rest[end..].starts_with('.') && !matches!(call, "clone" | "len" | "is_empty" | "as_ref" | "is_some" | "is_none" | "iter" | "Lock" | "Unlock" | "RLock" | "RUnlock") && fields.iter().any(|field| field.name == rest[..end]) && !out.contains(&rest[..end].to_string()) {
                        out.push(rest[..end].to_string());
                    }
                }
            }
            true
        });
        out
    }

    /// In a method: the calls on what is in it whose result nobody takes, so that they were made
    /// for what they do. The field and the call.
    fn told(&self, func: &Func, me: &str, fields: &[Field]) -> Vec<(String, String, usize)> {
        let mut out = Vec::new();
        let Some(body) = self.whole(func).and_then(|node| node.field("body")) else { return out };
        each(body, &mut |node| {
            if node.kind == "expression_statement" {
                let Some(mut call) = node.kids.iter().find(|kid| kid.named) else { return true };
                // (`….await`, `…?`, `_ = …` don't take it)
                while has(&call.kind, &["await", "try_expression"]) {
                    let Some(kid) = call.kids.iter().find(|kid| kid.named) else { return true };
                    call = kid;
                }
                if !has(&call.kind, &["call", "invocation"]) {
                    return true;
                }
                let text = self.said(call.field("function").unwrap_or(call));
                let text = text.replace("?.", ".").replace(' ', "");
                let rest = text.strip_prefix(me).and_then(|rest| rest.strip_prefix('.')).unwrap_or(&text);
                let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
                if (rest.len() < text.len() || me == "this") && rest[end..].starts_with('.') {
                    if let Some(field) = fields.iter().find(|field| field.name == rest[..end]) {
                        let call = rest[end + 1..].split('(').next().unwrap_or_default();
                        let last = rest.split('(').next().map_or(call, |_| call);
                        let low = call.to_lowercase();
                        // a lock is no change, and a line of a log isn't either
                        let quiet = ["lock", "unlock", "rlock", "runlock", "wait"].contains(&low.as_str()) || ["info", "debug", "warn", "error", "trace"].iter().any(|word| low.trim_end_matches(['f', 'w', 'n', 'l', 'i', 'g']).starts_with(word.trim_end_matches(['g'])) && low.len() < 9);
                        if !quiet {
                            out.push((field.name.clone(), last.to_string(), node.start));
                        }
                    }
                }
            }
            true
        });
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    Has,
    Born,
    Kept,
    Used,
    Changed,
    Replaced,
    Ended,
    Is,
    Named,
    Tests,
}

#[derive(Clone)]
pub struct Line {
    pub part: Part,
    pub name: String,
    pub note: String,
    pub file: Arc<File>,
    pub at: usize,
    /// The type that one goes on to: its name.
    pub to: Option<String>,
}

/// What its declaration says, before anything else is read.
pub fn only_has(file: &Arc<File>, def: &Def) -> Life {
    Life { lines: def.fields.iter().map(|field| Line { part: Part::Has, name: field.name.clone(), note: field.text.clone(), file: file.clone(), at: field.at, to: None }).collect(), ..Life::default() }
}

#[derive(Clone, Default)]
pub struct Life {
    pub lines: Vec<Line>,
    /// Places in tests and examples, which aren't among the lines.
    pub tests: usize,
    /// Methods that only it calls itself.
    pub inside: usize,
    /// Places that only name it.
    pub named: usize,
    /// Whether some field of it is set after it is made: `None` where that wasn't asked.
    pub set: bool,
}

/// Every type of the files, by name.
#[derive(Default)]
pub struct Kinds {
    pub of: HashMap<String, Vec<(Arc<Path>, Def, bool)>>,
    /// By the name of a type, the fields that have it: whose, which, how it is written, tests or not.
    pub keepers: HashMap<String, Vec<(String, String, String, bool)>>,
    pub methods: HashMap<String, usize>,
    /// By the name of a field: whose it is, where, and whether that is in tests.
    pub fields: HashMap<String, Vec<(Arc<Path>, String, usize, bool)>>,
}

pub fn is_aside(file: &File, at: usize) -> bool {
    super::is_test(&file.path) || file.path.components().any(|part| matches!(part.as_os_str().to_str(), Some("examples" | "example" | "benches" | "fixtures"))) || file.is_tested(at)
}

impl Kinds {
    pub fn add(&mut self, file: &File) {
        for func in &file.funcs {
            if let Some(owner) = file.owner(func.name_at) {
                *self.methods.entry(owner).or_default() += 1;
            }
        }
        for def in file.defs() {
            let aside = is_aside(file, def.at);
            for field in &def.fields {
                self.fields.entry(field.name.clone()).or_default().push((file.path.as_path().into(), def.name.clone(), field.at, aside));
                for name in field.names.iter().collect::<HashSet<_>>() {
                    self.keepers.entry(name.clone()).or_default().push((def.name.clone(), field.name.clone(), field.text.clone(), aside));
                }
            }
            self.of.entry(def.name.clone()).or_default().push((file.path.as_path().into(), def, aside));
        }
    }

    /// The name, with its module where several have it.
    pub fn called(&self, name: &str, file: &File) -> String {
        if self.of.get(name).map_or(0, |of| of.iter().filter(|of| !of.2).count()) < 2 {
            return name.to_string();
        }
        let mut parts = file.path.iter().rev().filter_map(|part| part.to_str()).map(|part| part.split('.').next().unwrap_or(part));
        let stem = parts.find(|part| !matches!(*part, "mod" | "lib" | "index" | "main" | "src")).unwrap_or_default();
        format!("{stem}::{name}")
    }

    /// The types that hold the most, straight or through what they keep, and that something does.
    pub fn holders(&self) -> Vec<(String, usize, usize)> {
        let mut down: HashMap<&str, HashSet<&str>> = HashMap::new();
        for (name, keepers) in &self.keepers {
            if self.of.contains_key(name) {
                for keeper in keepers.iter().filter(|keeper| !keeper.3 && keeper.0 != *name) {
                    down.entry(keeper.0.as_str()).or_default().insert(name.as_str());
                }
            }
        }
        let mut out = Vec::new();
        for (name, of) in &self.of {
            if of.iter().all(|of| of.2) {
                continue;
            }
            let mut all: HashSet<&str> = HashSet::new();
            let mut next = vec![name.as_str()];
            while let Some(one) = next.pop() {
                for more in down.get(one).into_iter().flatten() {
                    if all.insert(more) {
                        next.push(more);
                    }
                }
            }
            let methods = self.methods.get(name).copied().unwrap_or(0);
            out.push((name.clone(), all.len(), methods));
        }
        out.sort_by_key(|(name, all, methods)| (std::cmp::Reverse(all * (*methods).min(12)), name.clone()));
        out
    }

    /// The types that the most depends on: kept by many, straight or through what keeps them.
    pub fn first(&self) -> Vec<(String, usize, usize)> {
        let mut out: Vec<(String, usize, usize)> = Vec::new();
        for (name, of) in &self.of {
            if of.iter().all(|of| of.2) {
                continue;
            }
            let straight = |name: &str| self.keepers.get(name).into_iter().flatten().filter(|keeper| !keeper.3 && keeper.0 != name).map(|keeper| keeper.0.clone()).collect::<HashSet<_>>();
            let own = straight(name);
            let (mut all, mut next) = (own.clone(), own.iter().cloned().collect::<Vec<_>>());
            while let Some(one) = next.pop() {
                for more in straight(&one) {
                    if all.insert(more.clone()) {
                        next.push(more);
                    }
                }
            }
            out.push((name.clone(), own.len(), all.len()));
        }
        out.sort_by_key(|(name, own, all)| (std::cmp::Reverse(own * 4 + all), name.clone()));
        out
    }
}

pub type Spot = (PathBuf, usize);

/// What a server said about where things are named. What isn't known yet is asked for.
#[derive(Default)]
pub struct Known {
    pub places: HashMap<Spot, Vec<(Arc<File>, usize)>>,
    pub missing: Vec<Spot>,
    /// The types that this one is one of, where the server finds them without a word in the code.
    pub above: Option<HashMap<Spot, Vec<(Arc<File>, usize)>>>,
    pub missing_above: Vec<Spot>,
    /// Where the name at a place is defined.
    pub defined: HashMap<Spot, Vec<(Arc<File>, usize)>>,
    pub missing_defined: Vec<Spot>,
    pub files: HashMap<PathBuf, Arc<File>>,
    pub loader: Option<Arc<vortex_core::syntax::Loader>>,
}

impl Known {
    /// Whether the call at `at` names the method at `of` itself, and not one that it is the body of.
    fn names(&mut self, place: &File, at: usize, of: &File, own: usize) -> bool {
        let spot = (place.path.clone(), at);
        match self.defined.get(&spot) {
            Some(places) => places.iter().any(|(file, at)| file.path == of.path && *at == own),
            None => {
                self.missing_defined.push(spot);
                true
            }
        }
    }

    pub fn file(&mut self, path: &Path) -> Option<Arc<File>> {
        if let Some(file) = self.files.get(path) {
            return Some(file.clone());
        }
        let file = Arc::new(File::read(self.loader.as_ref()?, path)?);
        self.files.insert(path.to_path_buf(), file.clone());
        Some(file)
    }

    fn is(&mut self, file: &File, at: usize) -> Vec<(Arc<File>, usize)> {
        let spot = (file.path.clone(), at);
        let Some(above) = &self.above else { return Vec::new() };
        match above.get(&spot) {
            Some(places) => places.clone(),
            None => {
                self.missing_above.push(spot);
                Vec::new()
            }
        }
    }

    fn of(&mut self, file: &File, at: usize) -> Vec<(Arc<File>, usize)> {
        let spot = (file.path.clone(), at);
        match self.places.get(&spot) {
            Some(places) => places.clone(),
            None => {
                if !self.missing.contains(&spot) {
                    self.missing.push(spot);
                }
                Vec::new()
            }
        }
    }
}

/// What keeps it as something it is one of (`Arc<dyn HealthCheck>`), by that one's name.
fn kinds_as(kinds: &Kinds, known: &mut Known, what: &str, own: &str, lines: &mut Vec<Line>) {
    let what = what.split(['<', '(']).next().unwrap_or(what).rsplit([':', '.']).next().unwrap_or(what).trim();
    if kinds.of.get(what).map_or(0, Vec::len) != 1 {
        return;
    }
    for (owner, field, _, aside) in kinds.keepers.get(what).into_iter().flatten() {
        let Some((path, def, _)) = kinds.of.get(owner).into_iter().flatten().find(|(_, def, _)| def.fields.iter().any(|one| one.name == *field && one.names.iter().any(|name| name == what))) else { continue };
        let Some(one) = def.fields.iter().find(|one| one.name == *field) else { continue };
        let Some(file) = known.file(path) else { continue };
        if *aside || owner == own || lines.iter().any(|line| line.part == Part::Kept && line.at == one.at && line.file.path == file.path) {
            continue;
        }
        lines.push(Line { part: Part::Kept, name: format!("{}.{field}", kinds.called(owner, &file)), note: if what == own { format!("{}  by its name only", one.text) } else { format!("as {what}: {}", one.text) }, file: file.clone(), at: one.at, to: Some(owner.clone()) });
    }
}

/// Who keeps the type `name` of `file`, and who keeps that one, up to one that nothing keeps.
fn above(kinds: &Kinds, known: &mut Known, file: &Arc<File>, name: &str, own: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut seen = vec![(name.to_string(), file.path.clone())];
    let mut at = kinds.of.get(name).into_iter().flatten().find(|(of, ..)| **of == *file.path).map(|(_, def, _)| (file.clone(), def.at));
    while let Some((of, def_at)) = at.take() {
        let mut keep: Vec<(String, Arc<File>)> = Vec::new();
        for (place, spot) in known.of(&of, def_at) {
            if let Some(Role::Kept(owner, ..)) = place.role(spot) {
                if !is_aside(&place, spot) && !seen.contains(&(owner.clone(), place.path.clone())) && (owner != own || owner == name) && !keep.iter().any(|(one, file)| *one == owner && file.path == place.path) {
                    keep.push((owner, place));
                }
            }
        }
        if keep.is_empty() || out.len() > 3 {
            break;
        }
        let names: Vec<String> = keep.iter().take(3).map(|(owner, place)| kinds.called(owner, place)).collect();
        out.push(format!("{}{}", names.join(", "), if keep.len() > 3 { format!(" +{}", keep.len() - 3) } else { String::new() }));
        if let [(owner, place)] = keep.as_slice() {
            seen.push((owner.clone(), place.path.clone()));
            at = kinds.of.get(owner).into_iter().flatten().find(|(of, ..)| **of == *place.path).map(|(_, def, _)| (place.clone(), def.at));
        }
    }
    out.join(" ← ")
}

fn changed_none(lines: &[Line]) -> bool {
    !lines.iter().any(|line| line.part == Part::Changed)
}

/// Whether the line at `at` is a call of `to`, and what is named there its first argument.
fn first_given(file: &File, to: &str, at: usize) -> bool {
    let start = file.text[..at].rfind('\n').map_or(0, |at| at + 1);
    file.text[start..at].trim_start().strip_prefix(to).is_some_and(|rest| rest.starts_with('(') && !rest.contains(','))
}

/// The last call of `.lock().unwrap().insert(…)`, where all is said of the thing itself.
fn done_to(rest: &str) -> Option<&str> {
    let mut rest = rest.strip_prefix(|c| matches!(c, '.' | '?' | '!'))?.trim_start_matches('.');
    loop {
        let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_')?;
        let name = &rest[..end];
        if !rest[end..].starts_with('(') {
            return None;
        }
        let mut deep = 0;
        let close = rest[end..].char_indices().find(|(_, c)| {
            deep += match c {
                '(' => 1,
                ')' => -1,
                _ => 0,
            };
            deep == 0
        })?.0 + end + 1;
        match rest[close..].trim_start().trim_start_matches('?').strip_prefix('.') {
            Some(more) if !more.trim_start().starts_with("await") && matches!(name, "lock" | "unwrap" | "write" | "as_mut" | "borrow_mut" | "get_mut" | "expect") => rest = more.trim_start(),
            _ => return Some(name),
        }
    }
}

/// The life of `def`. To be made again while `known` misses something. `owned`: the server tells
/// what is used up, so a value ends with what keeps it.
pub fn life(file: &Arc<File>, def: &Def, kinds: &Kinds, known: &mut Known, owned: bool) -> Life {
    let mut out = Life::default();
    let line = |part, name: String, note: String, file: &Arc<File>, at: usize, to: Option<String>| Line { part, name, note, file: file.clone(), at, to };
    let who = |file: &Arc<File>, at: usize| -> (String, Option<String>) {
        let owner = file.owner(at);
        let func = file.around(at).map(|func| func.name.clone());
        match (owner, func) {
            (Some(owner), Some(func)) => (format!("{}.{func}", kinds.called(&owner, file)), Some(owner)),
            (Some(owner), None) => (kinds.called(&owner, file), Some(owner)),
            (None, Some(func)) => (func, None),
            (None, None) => (file.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(), None),
        }
    };
    let mut lines: Vec<Line> = Vec::new();
    for field in &def.fields {
        let to = field.names.iter().rev().find(|name| kinds.of.contains_key(*name) && **name != def.name).cloned();
        lines.push(line(Part::Has, field.name.clone(), field.text.clone(), file, field.at, to));
    }
    for what in &def.is {
        kinds_as(kinds, known, what, &def.name, &mut lines);
    }
    for (place, at) in known.is(file, def.at) {
        // (a server's answer: what this is one of)
        let Some(what) = place.def_at(at) else { continue };
        for (of, spot) in known.of(&place, at) {
            if is_aside(&of, spot) {
                continue;
            }
            if let Some(Role::Kept(owner, field, field_at, text)) = of.role(spot) {
                if !lines.iter().any(|line| line.part == Part::Kept && line.at == field_at && line.file.path == of.path) {
                    lines.push(line(Part::Kept, format!("{}.{field}", kinds.called(&owner, &of)), format!("as {what}: {text}"), &of, field_at, Some(owner)));
                }
            }
        }
    }
    // the places of the type itself
    let mut makers: Vec<(Arc<File>, Arc<Func>)> = Vec::new();
    let mut births: Vec<(Arc<File>, usize)> = Vec::new();
    let mut takers: Vec<(String, String, Arc<File>, usize)> = Vec::new();
    let mut keepers: Vec<(Arc<File>, usize, String)> = Vec::new();
    let mut files: Vec<Arc<File>> = vec![file.clone()];
    let maker = |makers: &mut Vec<(Arc<File>, Arc<Func>)>, file: &Arc<File>, func: &Arc<Func>| {
        if !makers.iter().any(|(of, one)| of.path == file.path && one.name_at == func.name_at) {
            makers.push((file.clone(), func.clone()));
        }
    };
    let mut through: Vec<(Arc<File>, usize, String)> = Vec::new();
    // where its name stands at the head of its own methods
    let mut heads: HashSet<Spot> = HashSet::from([(file.path.clone(), def.at)]);
    for (place, at) in known.of(file, def.at) {
        if place.path == file.path && at == def.at {
            continue;
        }
        if !files.iter().any(|one| one.path == place.path) {
            files.push(place.clone());
        }
        let Some(role) = place.role(at) else { continue };
        if matches!(role, Role::Own(_)) {
            heads.insert((place.path.clone(), at));
        }
        if is_aside(&place, at) {
            out.tests += 1;
            let (name, _) = who(&place, at);
            lines.push(line(Part::Tests, name, String::new(), &place, at, None));
            continue;
        }
        // (what the grammar can't read is no birth)
        let role = if matches!(role, Role::Born | Role::Through(_)) && place.around(at).is_some_and(|func| func.broken) { Role::Named } else { role };
        // (`-> Service<Proxy>`: the field that keeps it is declared for any type)
        if matches!(role, Role::Named | Role::Gives | Role::Takes(_)) {
            let holder = place.given_to(at).and_then(|(name, index, text)| {
                // (a trait or an alias of the same name holds nothing)
                let mut with = kinds.of.get(&name).filter(|_| name != def.name)?.iter().filter(|one| !one.1.fields.is_empty() && !one.2);
                let (path, one, _) = with.next().filter(|_| with.next().is_none())?;
                known.file(path)?.holds_given(one, index).then_some((name, text))
            });
            if let Some((name, text)) = holder {
                if !lines.iter().any(|line| line.part == Part::Kept && line.to.as_ref() == Some(&name)) {
                    let up = kinds.of[&name].iter().find(|one| !one.1.fields.is_empty()).unwrap_or(&kinds.of[&name][0]).clone();
                    let up = known.file(&up.0).map(|file| above(kinds, known, &file, &name, &def.name)).unwrap_or_default();
                    let note = if up.is_empty() { format!("as {text}") } else { format!("as {text}  ← {up}") };
                    lines.push(line(Part::Kept, name.clone(), note, &place, at, Some(name)));
                }
            }
        }
        match role.clone() {
            Role::Kept(owner, field, field_at, text) => {
                let name = kinds.called(&owner, &place);
                let mut note = if text == def.name { String::new() } else { text };
                let up = above(kinds, known, &place, &owner, &def.name);
                if !up.is_empty() {
                    note = format!("{note}{}← {up}", if note.is_empty() { "" } else { "  " });
                }
                if !lines.iter().any(|line| line.part == Part::Kept && line.file.path == place.path && line.at == field_at) {
                    lines.push(line(Part::Kept, format!("{name}.{field}"), note, &place, field_at, Some(owner)));
                    keepers.push((place.clone(), field_at, name));
                }
            }
            Role::Always(name, name_at, text) => lines.push(line(Part::Kept, name, format!("{text}  as long as the program"), &place, name_at, None)),
            Role::Born => births.push((place.clone(), at)),
            Role::Through(name) => through.push((place.clone(), at, name)),
            Role::Takes(text) => {
                let (name, _) = who(&place, at);
                takers.push((name, text, place.clone(), at));
            }
            Role::Is(name) if !name.is_empty() && name != def.name => lines.push(line(Part::Is, name.clone(), String::new(), &place, at, Some(name))),
            Role::Own(Some(what)) => {
                kinds_as(kinds, known, &what, &def.name, &mut lines);
                // ROUGH: which of them a language runs at the end belongs into its query file
                if matches!(what.as_str(), "Drop") {
                    lines.push(line(Part::Ended, "its own clean-up".into(), format!("{what} for it"), &place, at, None));
                }
            }
            Role::Named | Role::Gives => {
                out.named += 1;
                let (name, _) = who(&place, at);
                lines.push(line(Part::Named, name, if role == Role::Gives { "gives one back".into() } else { String::new() }, &place, at, None));
            }
            Role::Own(None) | Role::Is(_) => {}
        }
    }
    let mine = |file: &File, at: usize| file.owner_at(at).is_some_and(|(_, at)| heads.contains(&(file.path.clone(), at)));
    let own: Vec<(Arc<File>, Arc<Func>)> = files.iter().flat_map(|file| file.funcs.iter().map(move |func| (file.clone(), func.clone())))
        .filter(|(file, func)| mine(file, func.name_at) && !is_aside(file, func.name_at) && file.around(func.name_at).is_some_and(|inner| inner.name_at == func.name_at)).collect();
    for file in &files {
        births.extend(file.own_births(&|at| heads.contains(&(file.path.clone(), at))).into_iter().filter(|&at| !is_aside(file, at)).map(|at| (file.clone(), at)));
    }
    let part = |c: char| c.is_alphanumeric() || c == '_';
    let gives = |file: &File, func: &Func| {
        let text = file.gives(func);
        let own = mine(file, func.name_at);
        text.split(|c| !part(c)).any(|word| word == def.name || own && word == "Self") || own && has(&func.name, &["constructor", "__init__"]) && func.name.len() < 12
    };
    for (place, at) in &births {
        match place.around(*at) {
            Some(func) if gives(place, func) => maker(&mut makers, place, func),
            _ => {
                let (name, to) = who(place, *at);
                lines.push(line(Part::Born, name, String::new(), place, *at, to));
            }
        }
    }
    for (place, at, name) in through {
        match own.iter().find(|(_, func)| func.name == name) {
            Some((of, func)) if of.takes(func).is_none() && gives(of, func) => maker(&mut makers, of, func),
            Some(_) => {}
            // (made by what the language wrote itself, `default()`)
            None => {
                let (who, to) = who(&place, at);
                lines.push(line(Part::Born, who, format!("{}::{name}", def.name), &place, at, to));
            }
        }
    }
    // who calls the makers; one that gives it on is a maker too
    let mut at = 0;
    while at < makers.len().min(12) {
        let (of, func) = makers[at].clone();
        at += 1;
        for (place, called) in known.of(&of, func.name_at) {
            if place.path == of.path && called == func.name_at || place.is_called(called) != Some(true) {
                continue;
            }
            if is_aside(&place, called) {
                out.tests += 1;
                continue;
            }
            match place.around(called) {
                Some(next) if next.name_at == func.name_at => {}
                Some(next) if gives(&place, next) => maker(&mut makers, &place, next),
                _ => {
                    let (name, to) = who(&place, called);
                    lines.push(line(Part::Born, name, format!("by {}", func.name), &place, called, to));
                }
            }
        }
    }
    if !lines.iter().any(|line| line.part == Part::Born) && !makers.is_empty() {
        let names: Vec<&str> = makers.iter().map(|(_, func)| func.name.as_str()).collect();
        lines.push(line(Part::Born, names.join(", "), if out.tests > 0 { "called by tests only" } else { "no call here" }.into(), &makers[0].0, makers[0].1.name_at, None));
    }
    // (a server doesn't know the code that this build leaves out)
    kinds_as(kinds, known, &def.name, &def.name, &mut lines);
    let is_maker = |func: &Func, file: &File| makers.iter().any(|(of, one)| of.path == file.path && one.name_at == func.name_at);
    // its methods: who calls them, and what they do to it
    let mut asked: Vec<(String, Vec<String>)> = Vec::new();
    let mut changed: Vec<(String, Vec<String>, Arc<File>, usize)> = Vec::new();
    for (of, func) in &own {
        if is_maker(func, of) {
            continue;
        }
        if lines.iter().any(|line| line.part == Part::Ended && line.file.path == of.path && func.start >= line.at && func.start < line.at + 80) {
            continue;
        }
        let mut users: Vec<String> = Vec::new();
        // (a server may count every call of an interface's method)
        let through: Vec<(Arc<File>, usize)> = known.is(of, func.name_at);
        let loose = known.above.is_some();
        let mut maybe = 0;
        let mut inside = false;
        let mut tested = false;
        for (place, at) in known.of(of, func.name_at) {
            if place.path == of.path && at == func.name_at {
                continue;
            }
            if loose && !is_aside(&place, at) && !known.names(&place, at, of, func.name_at) {
                maybe += 1;
                continue;
            }
            if is_aside(&place, at) {
                out.tests += 1;
                tested = true;
                continue;
            }
            let owner = place.owner(at);
            if mine(&place, at) {
                inside = true;
                continue;
            }
            let name = match &owner {
                Some(owner) => kinds.called(owner, &place),
                None => who(&place, at).0,
            };
            if !users.contains(&name) {
                users.push(name);
            }
        }
        if maybe > 0 {
            let names: Vec<String> = through.iter().filter_map(|(file, at)| file.owner(*at)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
            users.push(format!("{}{maybe} call{} through {}", if users.is_empty() { "" } else { "and maybe " }, if maybe == 1 { "" } else { "s" }, if names.is_empty() { "one of its interfaces".to_string() } else { names.join(", ") }));
        }
        match users.is_empty() {
            false => lines.push(line(Part::Used, func.name.clone(), format!("by {}", users.join(", ")), of, func.name_at, None)),
            true if inside => {
                out.inside += 1;
                lines.push(line(Part::Used, func.name.clone(), "only itself".into(), of, func.name_at, None));
            }
            true => lines.push(line(Part::Used, func.name.clone(), if tested { "only tests" } else { "no call by name here" }.into(), of, func.name_at, None)),
        }
        let me = of.takes(func).unwrap_or_else(|| "this".into());
        let me = me.split(|c| !part(c)).find(|word| !word.is_empty() && *word != "mut").unwrap_or("this").to_string();
        let mut told: Vec<String> = Vec::new();
        for (field, call, _) in of.told(func, &me, &def.fields) {
            let one = format!("{field}.{call}(…)");
            if !told.contains(&one) {
                told.push(one);
            }
        }
        let asks = of.asked(func, &me, &def.fields);
        if told.is_empty() && !asks.is_empty() {
            asked.push((func.name.clone(), asks));
        }
        if !told.is_empty() {
            changed.push((func.name.clone(), told, of.clone(), func.name_at));
        }
    }
    let mut handed: Vec<String> = Vec::new();
    for (name, text, place, at) in &takers {
        if own.iter().any(|(of, func)| of.path == place.path && func.start <= *at && *at < func.end) || handed.contains(name) {
            continue;
        }
        handed.push(name.clone());
        lines.push(line(Part::Used, format!("handed to {name}"), text.clone(), place, *at, None));
    }
    // who sets what is in it
    let mut sets: Vec<(String, Vec<String>, Arc<File>, usize)> = Vec::new();
    for field in def.fields.iter().take(40) {
        for (place, at) in known.of(file, field.at) {
            let Some(used) = place.used(at) else { continue };
            // (handed to somebody who may change it: `delete(x.all, key)`; a call on it is said below)
            let text = place.lines.get(place.position(at).0 as usize).map_or("", |line| line.trim());
            // (a call whose result nobody takes was made for what it does)
            let place_of = place.clone();
            // of something that is shared, and that is handed on whole
            let rest = place.text[at..].trim_start_matches(part);
            let shared = field.text.contains(['*', '[']) || has(&field.text, &["chan", "Map", "Set", "List"]);
            let told = !owned && shared && rest.starts_with([',', ')']) && used.on.as_ref().and_then(|on| on.0.strip_prefix("given to ")).is_some_and(|to| first_given(&place_of, to, at));
            let handed = told || used.does == Does::MayChange && !place.text[at..].trim_start_matches(part).trim_start_matches(['?', '!']).trim_start().starts_with(['.', '-']) && (!place.text[at..].trim_start_matches(part).starts_with('[') || text.ends_with(");") && !text.contains('='));
            if !handed && !matches!(used.does, Does::Set | Does::Changes) {
                continue;
            }
            if is_aside(&place, at) {
                out.tests += 1;
                continue;
            }
            if place.around(at).is_some_and(|func| is_maker(func, &place)) {
                continue;
            }
            out.set |= !handed;
            let inside = mine(&place, at);
            let name = if inside { place.around(at).map(|func| func.name.clone()).unwrap_or_default() } else { who(&place, at).0 };
            let said = if told { format!("; {}", text.trim_end_matches(';')) } else if handed { format!("; hands on {}, may change it", field.name) } else { field.name.clone() };
            match sets.iter_mut().find(|(one, ..)| *one == name) {
                Some((_, all, ..)) if all.contains(&said) => {}
                Some((_, all, ..)) => all.push(said),
                None => sets.push((name, vec![said], place.clone(), at)),
            }
        }
    }
    asked.retain(|(name, _)| !sets.iter().any(|(one, ..)| one == name));
    for (name, told, place, at) in changed {
        let told = told.join(", ");
        match sets.iter_mut().find(|(one, ..)| *one == name) {
            Some((_, all, ..)) => all.push(format!("; {told}")),
            None => sets.push((name, vec![format!("; {told}")], place, at)),
        }
    }
    sets.sort_by_key(|(_, _, place, at)| (place.path != file.path, place.path.clone(), *at));
    for (name, all, place, at) in sets {
        let (calls, own): (Vec<String>, Vec<String>) = all.into_iter().partition(|one| one.starts_with("; "));
        let mut note = if own.is_empty() { String::new() } else { format!("sets {}", own.join(", ")) };
        for call in calls {
            note = if note.is_empty() { call[2..].to_string() } else { format!("{note}{call}") };
        }
        lines.push(line(Part::Changed, name, note, &place, at, None));
    }
    if changed_none(&lines) && asked.is_empty() && !def.fields.is_empty() {
        lines.push(line(Part::Changed, "none seen".into(), "what it holds may still change".into(), file, def.at, None));
    }
    if !asked.is_empty() {
        let mut all: Vec<String> = asked.iter().flat_map(|(_, fields)| fields.clone()).collect();
        all.sort();
        all.dedup();
        lines.push(line(Part::Changed, "maybe also".into(), format!("{}: uses {}, which may change", asked.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(", "), all.join(", ")), file, def.at, None));
    }
    // the field that keeps it gets another one
    for (place, field_at, _) in keepers.iter().take(20) {
        for (at_file, at) in known.of(place, *field_at) {
            let text = at_file.lines.get(at_file.position(at).0 as usize).map_or("", |line| line.trim()).to_string();
            let Some(used) = at_file.used(at) else { continue };
            let place_of = at_file.clone();
            // set, or a statement that calls something on it (`all.remove(key);`, `delete(all, key)`)
            let rest = at_file.text[at..].trim_start_matches(part);
            let call = rest.starts_with([',', ')']) && !owned && used.on.as_ref().and_then(|on| on.0.strip_prefix("given to ")).is_some_and(|to| first_given(&place_of, to, at))
                || done_to(rest).is_some_and(|call| ["remove", "insert", "push", "pop", "take", "clear", "drain", "delete", "add", "set", "append", "replace", "retain", "store", "swap", "send"].iter().any(|verb| call.starts_with(verb)));
            if (call || matches!(used.does, Does::Set | Does::Changes)) && !is_aside(&at_file, at) {
                let func = at_file.around(at);
                if func.is_some_and(|func| has(&func.name, &["constructor", "__init__"])) {
                    continue;
                }
                let (name, to) = who(&at_file, at);
                lines.push(line(Part::Replaced, name, text, &at_file, at, to));
            }
        }
    }
    if owned {
        // ROUGH: belongs into the language's query file
        let copied = file.text[..def.start].lines().rev().take_while(|line| line.trim_start().starts_with(['#', '/', ')'])).any(|line| line.contains("Copy"));
        for (of, func) in &own {
            if of.takes(func).is_some_and(|how| matches!(how.as_str(), "self" | "mut self")) && !copied {
                lines.push(line(Part::Ended, func.name.clone(), "uses it up".into(), of, func.name_at, None));
            }
        }
    }
    if owned && !lines.iter().any(|line| line.part == Part::Ended) && lines.iter().any(|line| line.part == Part::Kept) {
        lines.push(line(Part::Ended, "no clean-up of its own".into(), "with what keeps it".into(), file, def.at, None));
    }
    lines.sort_by_key(|line| (line.part, matches!(line.part, Part::Born | Part::Kept).then(|| (line.file.path.clone(), line.at)), line.part == Part::Used && line.note == "only itself", line.part == Part::Used && matches!(line.note.as_str(), "only tests" | "no call by name here")));
    out.lines = lines;
    out
}
