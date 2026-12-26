//! ROUGH: the short story of a function: its steps, less those that a reader can do without.
//! What is left out is counted, always. The rules name no language and no library:
//!
//! - A check of what a call returned, that only hands the failure on, is "can fail" at the call.
//! - A call whose result nobody takes was made for what it does. One whose result is taken was
//!   made to get something, and is shown where a row that is shown needs it.
//! - What the whole repository calls everywhere (a logger) tells little.
//! - What gets a value and outlives the function stays; a local name stays where a row needs it.
//! - A branch that doesn't get rows of its own says on its row what is in it, and what may be.

use std::collections::{HashMap, HashSet};

use super::read::{File, Func, Kind, Step};

/// What is known of the repository around a function.
#[derive(Default)]
pub struct World {
    /// The names of its functions.
    pub defined: HashSet<String>,
    /// Which part of its functions calls a name.
    pub share: HashMap<String, f32>,
}

impl World {
    pub fn add(counts: &mut HashMap<String, usize>, defined: &mut HashSet<String>, file: &File) -> usize {
        fn calls<'a>(steps: &'a [Step], out: &mut HashSet<&'a str>) {
            for step in steps {
                if step.kind == Kind::Call {
                    out.insert(&step.name);
                }
                step.parts.iter().for_each(|part| calls(&part.steps, out));
            }
        }
        for func in &file.funcs {
            defined.insert(func.name.clone());
            let mut names = HashSet::new();
            calls(&func.steps, &mut names);
            for name in names {
                *counts.entry(name.to_string()).or_default() += 1;
            }
        }
        file.funcs.len()
    }

    pub fn new(counts: HashMap<String, usize>, defined: HashSet<String>, functions: usize) -> World {
        let of = functions.max(1) as f32;
        World { defined, share: counts.into_iter().filter(|(_, count)| *count > 3).map(|(name, count)| (name, count as f32 / of)).collect() }
    }

    fn is_common(&self, name: &str) -> bool {
        self.share.get(name).is_some_and(|share| *share > 0.025)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ink {
    Text,
    /// A call into the repository.
    Here,
    Word,
    Out,
    Dim,
    Said,
}

pub struct Row {
    pub depth: usize,
    pub bits: Vec<(String, Ink)>,
    pub at: usize,
    pub line: usize,
    /// How many steps this row leaves out.
    pub hidden: usize,
    /// Small steps after it that have no row.
    pub passed: usize,
    /// What `l` opens here, and whether it is open.
    pub key: Option<(usize, usize)>,
    pub open: bool,
    /// Where the name of what it calls is.
    pub name_at: usize,
}

struct Item<'a> {
    step: &'a Step,
    /// What the row says, where it has no branches.
    text: String,
    after: String,
    /// `return`, `x =`: what is done with the call.
    before: String,
    weight: f32,
    branches: Vec<Branch<'a>>,
    /// Steps that are said in one word, or not at all.
    swallowed: usize,
    /// Calls whose result only goes into this text: hidden, where the text is cut.
    inner: Vec<&'a str>,
    leaves: bool,
    here: bool,
}

struct Branch<'a> {
    head: String,
    items: Vec<Item<'a>>,
    key: (usize, usize),
}

struct Teller<'a> {
    world: &'a World,
    /// The names that end with the function.
    born: HashSet<String>,
    /// Names, by the steps that need them for a decision or for what is returned.
    needed: Vec<(usize, HashSet<String>)>,
    /// Names that are handed back.
    returned: HashSet<String>,
    text: &'a str,
    /// For the folded steps: nothing is interpreted, only quoted.
    each: bool,
}

fn words(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '$').filter(|word| word.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')).map(String::from).collect()
}

fn count(steps: &[Step]) -> usize {
    steps.iter().filter(|step| step.kind != Kind::Fail).map(|step| 1 + step.parts.iter().map(|part| count(&part.steps)).sum::<usize>()).sum()
}

fn cut(text: &str, to: usize) -> String {
    if text.chars().count() <= to {
        return text.to_string();
    }
    text.chars().take(to.saturating_sub(1)).collect::<String>() + "…"
}

/// `a.b(x, y)` in at most `to` cells: what can be kept of what is given, else `a.b(…)`.
fn call(text: &str, name: &str, to: usize) -> String {
    if text.chars().count() <= to {
        return text.to_string();
    }
    // (the last of a chain: `a.on(x).on(y)` is the second `on`)
    let whole = format!("{name}(");
    let outer = |at: &usize| text[..*at].chars().fold(0i32, |deep, c| match c { '(' | '[' | '{' => deep + 1, ')' | ']' | '}' => deep - 1, _ => deep }) == 0;
    let open = text.match_indices(&whole).map(|(at, _)| at).filter(outer).last().or_else(|| text.find(&whole)).map(|at| at + name.len());
    let Some(open) = open else { return cut(text, to) };
    let mut whom = text[..open].to_string();
    if whom.chars().count() + 4 > to || whom.contains(['(', '{', '\n']) {
        let last = whom.rfind([')', '}', ' ']).map_or(0, |at| at + 1);
        // (what the chain begins with says what it is about: `new WelcomeEmail(…)`)
        let first = whom.split(['(', '[']).next().unwrap_or_default().trim_end();
        let first = if first.len() < 32 && first.len() > 2 && whom[first.len()..].starts_with('(') { format!("{first}(…)") } else { "…".to_string() };
        whom = if last > 0 { format!("{first}{}", whom[last..].trim_start()) } else { name.to_string() };
    }
    let mut out = whom + "(";
    let mut deep = 0;
    let mut from = open + 1;
    for (at, c) in text[open + 1..].char_indices() {
        match c {
            '(' | '[' | '{' => deep += 1,
            ')' | ']' | '}' if deep > 0 => deep -= 1,
            ',' if deep == 0 => {
                let part = &text[from..open + 1 + at + 1];
                if out.chars().count() + part.chars().count() + 3 > to {
                    break;
                }
                out.push_str(part);
                from = open + 1 + at + 1;
            }
            _ => {}
        }
    }
    if out.ends_with(',') {
        out.push(' ');
    }
    out + "…)"
}

fn only_leaves(steps: &[Step]) -> bool {
    steps.last().is_some_and(|step| step.kind == Kind::Exit) && steps[..steps.len() - 1].iter().all(|step| matches!(step.kind, Kind::Call | Kind::Fail | Kind::Local) && step.parts.is_empty())
}

impl<'a> Teller<'a> {
    fn common(&self, step: &Step) -> bool {
        self.world.is_common(&step.name)
    }

    fn need(&mut self, at: usize, text: &str) {
        self.needed.push((at, words(text)));
    }

    /// What decides, and what is handed back: the names in them must be explained.
    fn needs(&mut self, steps: &[Step]) {
        for step in steps {
            match step.kind {
                Kind::If | Kind::Loop | Kind::Cases => self.need(step.start, &step.text),
                Kind::Exit => {
                    self.returned.extend(words(&step.text));
                    self.need(step.start, &step.text);
                }
                Kind::Write if step.into.is_empty() => self.need(step.start, &step.text),
                Kind::Call if step.into.is_empty() && !self.world.is_common(&step.name) => self.need(step.start, &step.text),
                // (every step is shown: whatever its row names was got somewhere)
                Kind::Call | Kind::Write if self.each && !self.world.is_common(&step.name) => self.need(step.start, &step.text),
                _ => {}
            }
            step.parts.iter().for_each(|part| self.needs(&part.steps));
        }
    }

    fn is_needed(&self, step: &Step) -> bool {
        self.needed.iter().any(|(at, words)| *at > step.start && step.into.iter().any(|name| words.contains(name)))
    }

    fn items(&self, steps: &'a [Step], last: bool) -> Vec<Item<'a>> {
        let mut out: Vec<Item<'a>> = Vec::new();
        let mut inner: Vec<&'a Step> = Vec::new();
        let mut at = 0;
        while at < steps.len() {
            let step = &steps[at];
            at += 1;
            if step.kind == Kind::Fail {
                match out.last_mut() {
                    Some(item) if inner.is_empty() => item.after = " · can fail".into(),
                    _ => {}
                }
                continue;
            }
            // said by the text of the step around it
            if step.parts.is_empty() && steps[at..].iter().take_while(|next| next.head.0 <= step.end + 4000).any(|next| next.head.0 <= step.start && step.end <= next.head.1 && next.kind != Kind::Fail && (next.kind != Kind::Call || next.start < step.start || self.each && next.start == step.start && next.end > step.end)) {
                inner.push(step);
                continue;
            }
            // `return f(x => …)`, `a.b = f(…)`: one step, by what it calls
            if let (true, Some(before)) = (matches!(step.kind, Kind::Exit | Kind::Write), out.last_mut()) {
                if matches!(before.step.kind, Kind::Call | Kind::Later) && !before.branches.is_empty() && step.start <= before.step.start && before.step.end <= step.end {
                    before.before = self.text.get(step.start..before.step.start).map(super::read::squeeze).unwrap_or_default() + " ";
                    before.weight += 1.0;
                    before.leaves = step.kind == Kind::Exit;
                    continue;
                }
            }
            let end = last && at == steps.len();
            let mut item = Item { step, text: String::new(), after: String::new(), before: String::new(), weight: 0.0, branches: Vec::new(), swallowed: 0, inner: inner.drain(..).map(|step| step.name.as_str()).collect(), leaves: false, here: false };
            let branch = |part: usize, head: String, items| Branch { head, items, key: (step.start, part) };
            match step.kind {
                Kind::Call => {
                    let into = step.into.iter().filter(|name| name.as_str() != "err").map(String::as_str).collect::<Vec<_>>().join(", ");
                    item.text = if into.is_empty() { step.text.clone() } else { format!("{into} = {}", step.text) };
                    item.here = self.world.defined.contains(&step.name);
                    // (nobody takes the result: it was made for what it does)
                    let effect = into.is_empty();
                    item.weight = if effect { 3.0 } else if self.is_needed(step) { 2.5 } else { 1.0 } + if item.here { 0.7 } else { 0.0 };
                    // (a common word, said to what is handed back, is no noise)
                    let whom = step.text.split(['.', '(', '-']).next().unwrap_or_default();
                    let ours = effect && self.returned.contains(whom) && self.born.contains(whom);
                    if self.common(step) && !ours && !(self.each && self.is_needed(step)) {
                        item.weight -= 2.0;
                    }
                    if end {
                        item.weight += 1.0;
                    }
                    for (number, part) in step.parts.iter().enumerate() {
                        item.branches.push(branch(number, String::new(), self.items(&part.steps, false)));
                    }
                    if !step.parts.is_empty() {
                        item.weight = item.weight.max(2.0);
                    }
                    while steps.get(at).is_some_and(|next| next.kind == Kind::Fail) {
                        item.after = " · can fail".into();
                        at += 1;
                    }
                    // the check of what it returned
                    if let Some(next) = steps.get(at).filter(|next| next.kind == Kind::If && next.parts.len() == 1 && only_leaves(&next.parts[0].steps)) {
                        let asked = words(&next.text);
                        let tested: Vec<&String> = step.into.iter().filter(|name| asked.contains(*name)).collect();
                        let simple = !next.text.contains("&&") && !next.text.contains("||") && !next.text.contains(" or ") && !next.text.contains(" and ");
                        let body = &next.parts[0].steps;
                        let told = body.iter().any(|step| tested.iter().any(|name| words(&step.text).contains(*name)));
                        if self.each {
                            // what the check leads to, in its own words
                            let own = body.iter().any(|step| !step.parts.is_empty() || step.kind == Kind::Call && self.world.defined.contains(&step.name));
                            if let (false, true, false, 2..=4, Some(Kind::Exit)) = (tested.is_empty(), next.said.is_empty(), own, body.len(), body.last().map(|step| step.kind)) {
                                // (more than leaving: how much more; the text is beside it)
                                let word = body[body.len() - 1].text.split([' ', ';']).next().unwrap_or_default();
                                let quoted = format!(" · if {} → {word} +{}", next.text, body.len() - 1);
                                if quoted.chars().count() <= 40 {
                                    item.after = quoted;
                                    at += 1;
                                }
                            } else if let (false, true, [only]) = (tested.is_empty(), next.said.is_empty(), body.as_slice()) {
                                let quoted = format!(" · if {} → {}", next.text, only.text);
                                if only.kind == Kind::Exit && quoted.chars().count() <= 44 {
                                    item.after = quoted;
                                    at += 1;
                                }
                            }
                        } else if simple && !tested.is_empty() && told {
                            item.after = " · can fail".into();
                            item.swallowed += count(body) - 1;
                            at += 1;
                        }
                    }
                }
                Kind::Local => {
                    item.text = step.text.clone();
                    // (born empty: what fills it is shown)
                    let empty = !step.into.is_empty() && step.text.split_once('=').is_some_and(|(_, value)| value.len() < 9 || words(value).is_empty() && value.len() < 16);
                    // (a long text is a message, a question to a database: content)
                    let written = step.text.split_once('=').is_some_and(|(_, value)| value.trim_start().starts_with(['"', '`', '\'']) && value.len() > 40);
                    item.weight = if step.into.is_empty() || written { 2.4 } else if self.is_needed(step) && !empty { 2.2 } else { 1.0 };
                }
                Kind::Write => {
                    item.text = step.text.clone();
                    let root = step.name.trim_start_matches(['*', '(', '&']).split(['.', '[', '-', ')']).next().unwrap_or_default();
                    let plain = !step.name.contains(['.', '[', '*']) && !step.name.contains("->");
                    let local = self.born.contains(root) && (plain || step.name.contains('['));
                    item.weight = if !local { 3.5 } else if self.is_needed(step) { 2.3 } else if plain { 1.5 } else { 2.0 };
                }
                Kind::Exit => {
                    item.text = step.text.clone();
                    item.leaves = true;
                    let bare = !step.text.contains(' ');
                    item.weight = if bare { 2.8 } else { 3.2 };
                }
                Kind::If => {
                    let mut chain = step;
                    let whose = if step.into.is_empty() || step.text.contains(" isn't ") { String::new() } else { format!("{}: ", step.into.join(", ")) };
                    let first = format!("{whose}if");
                    let mut head = first.as_str();
                    let mut number = 0;
                    loop {
                        item.branches.push(branch(number, format!("{head} {}", chain.text), self.items(&chain.parts[0].steps, false)));
                        number += 1;
                        let Some(other) = chain.parts.get(1) else { break };
                        // (what the next condition calls stands before it)
                        let next = other.steps.last().filter(|next| next.kind == Kind::If && other.steps[..other.steps.len() - 1].iter().all(|step| step.kind == Kind::Fail || next.head.0 <= step.start && step.end <= next.head.1));
                        match next {
                            Some(next) => (chain, head) = (next, "else if"),
                            None => {
                                if !other.steps.is_empty() {
                                    item.branches.push(branch(number, "else".into(), self.items(&other.steps, false)));
                                }
                                break;
                            }
                        }
                    }
                }
                Kind::Cases => {
                    item.text = if step.text.is_empty() { "one of".into() } else { if step.text == "is compiled" { "by how it is compiled".into() } else { format!("which {}?", step.text) } };
                    if !step.into.is_empty() {
                        item.text = format!("{}: {}", step.into.join(", "), item.text);
                    }
                    for (number, part) in step.parts.iter().enumerate() {
                        item.branches.push(branch(number, part.head.clone(), self.items(&part.steps, false)));
                    }
                }
                Kind::Loop => item.branches.push(branch(0, if step.into.is_empty() { step.text.clone() } else { format!("{}: {}", step.into.join(", "), step.text) }, self.items(&step.parts[0].steps, false))),
                Kind::Try => {
                    for part in &step.parts {
                        item.branches.push(branch(part.at, if part.at == 0 { "try".into() } else { part.head.clone() }, self.items(&part.steps, false)));
                    }
                }
                Kind::Later => {
                    let head = match (step.text.is_empty(), step.into.first()) {
                        (true, Some(name)) => format!("{name}: a function"),
                        (true, None) => "a function".into(),
                        _ => step.text.clone(),
                    };
                    let items = step.parts.iter().flat_map(|part| self.items(&part.steps, false)).collect();
                    item.branches.push(branch(0, head, items));
                }
                Kind::Fail => {}
            }
            if !item.branches.is_empty() {
                let best = item.branches.iter().flat_map(|branch| &branch.items).map(|item| item.weight).fold(0.0, f32::max);
                item.weight = item.weight.max(best * 0.95);
            }
            out.push(item);
        }
        if let Some(item) = out.last_mut() {
            item.swallowed += inner.len();
        }
        out
    }
}

impl Item<'_> {
    fn size(&self) -> usize {
        1 + self.swallowed + self.inner.len() + self.branches.iter().flat_map(|branch| &branch.items).map(Item::size).sum::<usize>()
    }

    /// Its few words on the row of a branch.
    fn short(&self) -> String {
        match self.step.kind {
            Kind::Call => {
                let text = self.step.text.split('(').next().unwrap_or_default().trim_start_matches("await ").trim();
                let name = if text.is_empty() || text.chars().count() > 26 || text.contains(' ') { self.step.name.clone() } else { text.to_string() };
                // (one short thing that it is given tells which)
                let open = self.step.text.find(&format!("{}(", self.step.name)).map(|at| at + self.step.name.len() + 1);
                let given = open.map_or("", |at| self.step.text[at..].split([',', ')']).next().unwrap_or_default());
                if given.starts_with(['"', '\'', '`']) && given.chars().count() < 24 { format!("{name}({given})") } else { name }
            }
            Kind::Write | Kind::Local => {
                let value = self.step.text.split_once('=').map_or("", |(_, value)| value.trim());
                if self.step.into.is_empty() && self.step.kind == Kind::Local { return cut(&self.step.text, 34) }
                if value.is_empty() || value.chars().count() < 30 { cut(&self.step.text, 38) } else { format!("sets {}", cut(&self.step.name, 24)) }
            }
            Kind::Exit => cut(&self.step.text, 34),
            _ => String::new(),
        }
    }
}

const LEAST: f32 = 2.0;
thread_local!(static FULL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

struct Layout<'a> {
    /// How many arms of a choice are shown, where not all.
    caps: HashMap<usize, usize>,
    open: HashSet<(usize, usize)>,
    width: usize,
    least: f32,
    /// Branches of which only the heavier rows are shown.
    leasts: HashMap<(usize, usize), f32>,
    rows: Vec<Row>,
    small: usize,
    before: usize,
    /// Every step on a row of its own.
    each: bool,
    _text: &'a str,
}

/// What is in a branch, in a few words: (the words, whether it may not happen), and how many
/// steps aren't said.
fn sure_exit<'b>(items: &[&'b Item<'_>]) -> Option<&'b str> {
    let last = items.last()?;
    if last.leaves {
        return Some(&last.step.text);
    }
    let whole = match last.step.kind {
        Kind::If => last.branches.len() > 1 && last.branches.last().is_some_and(|branch| branch.head == "else"),
        // (one that may fit nothing has no last word)
        Kind::Cases => !last.step.falls && !last.branches.is_empty(),
        _ => false,
    };
    let all = whole
        && last.branches.iter().all(|branch| sure_exit(&branch.items.iter().collect::<Vec<_>>()).is_some());
    all.then_some("leaves")
}

/// Whether its steps run at another time.
fn later_only(item: &Item) -> bool {
    matches!(item.step.kind, Kind::Later | Kind::Call)
}

/// Whether something in there may leave.
fn exits(items: &[Item]) -> bool {
    items.iter().any(|item| item.leaves || !later_only(item) && item.branches.iter().any(|branch| exits(&branch.items)))
}

/// Whether something in there hands its failure on.
fn fail(items: &[&Item]) -> bool {
    items.iter().any(|item| !item.after.is_empty() || !later_only(item) && item.branches.iter().any(|branch| fail(&branch.items.iter().collect::<Vec<_>>())))
}

fn inline<'b, 'a: 'b>(items: impl IntoIterator<Item = &'b Item<'a>>, room: usize, later: bool) -> (String, usize) {
    fn gather<'b, 'a: 'b>(items: impl IntoIterator<Item = &'b Item<'a>>, maybe: bool, later: bool, out: &mut Vec<(String, f32, bool, usize)>) {
        let mut maybe = maybe;
        let mut taken: &[String] = &[];
        for item in items {
            let own = item.short();
            // (a function handed on leaves only itself)
            let own = if later && item.leaves { String::new() } else { own };
            // (what a branch is worth says nothing without its condition)
            let worth = maybe && item.step.kind == Kind::Local && item.step.into.is_empty();
            if !own.is_empty() && !worth {
                out.push((own, item.weight, maybe, 1 + item.swallowed));
            } else {
                out.push((String::new(), 0.0, maybe, 1 + item.swallowed));
            }
            let sure = matches!(item.step.kind, Kind::Try);
            for (number, branch) in item.branches.iter().enumerate() {
                let runs = item.step.kind == Kind::Later && !item.step.text.is_empty();
                gather(branch.items.iter().collect::<Vec<_>>(), maybe || !(sure && number == 0 || runs), later || matches!(item.step.kind, Kind::Later | Kind::Call), out);
            }
            out.extend(item.inner.iter().map(|_| (String::new(), 0.0, maybe, 1)));
            // (past a way out nothing is certain; that a call before it may fail goes without saying)
            let asks = item.step.kind == Kind::If && taken.iter().any(|name| words(&item.step.text).contains(name));
            if !later_only(item) && !asks && item.branches.iter().any(|branch| exits(&branch.items)) {
                maybe = true;
            }
            taken = &item.step.into;
        }
    }
    let items: Vec<&Item> = items.into_iter().collect();
    let sure = if later { None } else { sure_exit(&items) };
    // (another way out before the last one: which it is, isn't said)
    let sure = sure.map(|text| if items[..items.len() - 1].iter().any(|item| !later_only(item) && item.branches.iter().any(|branch| exits(&branch.items))) { "leaves" } else { text });
    let fails = !later && sure.is_none() && fail(&items);
    let mut all = Vec::new();
    gather(items.iter().copied().collect::<Vec<_>>(), false, later, &mut all);
    let total: usize = all.iter().map(|(_, _, _, count)| count).sum();
    let leaves = |text: &str| ["return", "throw", "raise", "break", "continue", "goto", "leaves"].iter().any(|word| text.starts_with(word));
    // whether a branch leaves is never left out: first, whatever else has room
    let certain = sure.map(|text| (0..all.len()).rev().find(|&at| !all[at].2 && leaves(&all[at].0) && text != "leaves"));
    let possible = if sure.is_none() { (0..all.len()).find(|&at| leaves(&all[at].0)) } else { None };
    let mut order: Vec<usize> = (0..all.len()).filter(|&at| all[at].1 >= LEAST).collect();
    order.sort_by(|&a, &b| {
        let rank = |at: usize| all[at].1 - if all[at].2 { 0.6 } else { 0.0 };
        rank(b).total_cmp(&rank(a)).then(a.cmp(&b))
    });
    let tail = match (certain, possible) {
        (Some(None), _) => "leaves",
        (None, None) if fails => "can fail",
        _ => "",
    };
    let say = |taken: &[usize], short: bool| {
        let mut out: Vec<String> = Vec::new();
        for &at in taken {
            let word = if short && leaves(&all[at].0) { all[at].0.split(' ').next().unwrap_or_default().to_string() } else { all[at].0.clone() };
            let text = if all[at].2 { format!("maybe {word}") } else { word };
            if !out.contains(&text) {
                out.push(text);
            }
        }
        if !tail.is_empty() {
            out.push(tail.into());
        }
        out.join(", ")
    };
    let mut taken: Vec<usize> = certain.flatten().into_iter().chain(possible).collect();
    // (its value too, if there is room beside one other thing)
    let short = say(&taken, false).chars().count() + if order.iter().any(|at| !taken.contains(at)) { 14 } else { 4 } > room;
    for at in order {
        if taken.contains(&at) {
            continue;
        }
        let mut now = taken.clone();
        now.push(at);
        now.sort_unstable();
        if say(&now, short).chars().count() + 4 <= room {
            taken = now;
        }
    }
    // (one small word is better than a number alone)
    if taken.is_empty() && tail.is_empty() {
        taken.extend((0..all.len()).filter(|&at| !all[at].0.is_empty()).max_by(|&a, &b| all[a].1.total_cmp(&all[b].1)).filter(|&at| say(&[at], short).chars().count() + 4 <= room));
    }
    let said: usize = taken.iter().map(|&at| all[at].3).sum();
    (say(&taken, short), total.saturating_sub(said))
}

/// Whether two arms are written alike.
fn same(a: &[Item], b: &[Item]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.step.kind == b.step.kind && a.step.text == b.step.text
        && a.branches.len() == b.branches.len() && a.branches.iter().zip(&b.branches).all(|(a, b)| a.head == b.head && same(&a.items, &b.items)))
}

/// Without its middle: a condition may turn round at its end.
fn middle(text: &str, to: usize) -> String {
    let long = text.chars().count();
    if long <= to || to < 20 {
        return cut(text, to);
    }
    let end = to / 3;
    // (from where a word begins: half of `!x` says the opposite)
    let tail: String = text.chars().skip(long - end).collect();
    let tail = tail.find(' ').map_or("", |at| &tail[at..]);
    let end = tail.chars().count();
    text.chars().take(to - end - 1).collect::<String>() + "…" + tail
}

impl Layout<'_> {
    fn row(&mut self, depth: usize, bits: Vec<(String, Ink)>, item: &Item, at: usize, hidden: usize) {
        self.rows.push(Row { depth, bits, at, line: item.step.line, hidden, passed: 0, key: None, open: false, name_at: if item.branches.is_empty() && item.step.kind == Kind::Call { item.step.name_at } else { 0 } });
    }

    /// The last row opens and shuts this branch.
    fn keyed(&mut self, key: (usize, usize), open: bool) {
        if let Some(row) = self.rows.last_mut() {
            (row.key, row.open) = (Some(key), open);
        }
    }

    fn lay(&mut self, items: &[Item], depth: usize, least: f32) {
        let mut dropped: Vec<&Item> = Vec::new();
        let mut at = 0;
        while at < items.len() {
            let item = &items[at];
            at += 1;
            if item.weight < least && item.weight >= LEAST {
                dropped.push(item);
                continue;
            }
            if item.weight < least {
                // counted where it is: at the row above
                self.small += item.size();
                match self.rows.last_mut() {
                    Some(row) => row.passed += item.size(),
                    None => self.before += item.size(),
                }
                continue;
            }
            let room = self.width.saturating_sub(depth * 2);
            if !item.step.said.is_empty() && item.size() > 5 {
                self.row(depth, vec![(format!("“{}”", cut(&item.step.said, room.saturating_sub(2))), Ink::Said)], item, item.step.start, 0);
            }
            if item.branches.is_empty() {
                // the same thing, over and over: on one row
                let same = |next: &&Item| next.branches.is_empty() && next.step.kind == item.step.kind && next.weight >= least && next.step.said.is_empty() && matches!(item.step.kind, Kind::Write | Kind::Call);
                let many = items[at..].iter().take_while(same).count() + 1;
                let alike = if item.step.kind == Kind::Call { items[at..].iter().take_while(same).take_while(|next| next.step.name == item.step.name).count() + 1 } else { many };
                if alike > 2 && !self.each {
                    let names: Vec<String> = items[at - 1..at - 1 + alike].iter().map(|item| if item.step.kind == Kind::Write { item.step.name.clone() } else {
                        item.step.text.split_once('(').map_or(String::new(), |(_, given)| given.trim_end_matches(')').split(',').next().unwrap_or_default().to_string())
                    }).collect();
                    let word = if item.step.kind == Kind::Write { format!("sets {alike}: ") } else { format!("{} ×{alike}: ", item.step.name) };
                    let list = cut(&names.join(", "), room.saturating_sub(word.chars().count()));
                    self.row(depth, vec![(word, Ink::Word), (list, Ink::Text)], item, item.step.start, 0);
                    at += alike - 1;
                    continue;
                }
                let after = item.after.chars().count();
                let (mark, ink) = if item.leaves { ("→ ", Ink::Out) } else if item.here { ("", Ink::Here) } else { ("", Ink::Text) };
                let space = room.saturating_sub(after + mark.chars().count());
                let text = if item.step.kind == Kind::Call {
                    let into = item.text.len() - item.step.text.len();
                    let to = space.saturating_sub(item.text[..into].chars().count());
                    format!("{}{}", &item.text[..into], call(&item.step.text, &item.step.name, to))
                } else {
                    cut(&item.text, space)
                };
                let unsaid = item.swallowed + item.inner.iter().filter(|name| !text.contains(**name)).count();
                self.small += unsaid;
                self.row(depth, vec![(format!("{mark}{text}"), ink), (item.after.clone(), Ink::Out)], item, item.step.start, 0);
                if let Some(row) = self.rows.last_mut() {
                    row.passed += unsaid;
                }
                continue;
            }
            self.small += item.swallowed;
            let depth = match item.step.kind {
                Kind::Cases => {
                    self.row(depth, vec![(cut(&item.text, room), Ink::Word)], item, item.step.start, 0);
                    depth + 1
                }
                _ => depth,
            };
            self.branches(item, depth);
        }
        if let Some(first) = dropped.first() {
            let room = self.width.saturating_sub(depth * 2 + 12);
            let (body, hidden) = inline(dropped.iter().copied(), room, false);
            let tail = if hidden == 0 { String::new() } else { format!("  +{hidden}") };
            self.row(depth, vec![("in between: ".into(), Ink::Word), (body, Ink::Text), (tail, Ink::Dim)], first, first.step.start, hidden);
        }
    }

    fn branches(&mut self, item: &Item, depth: usize) {
        let room = self.width.saturating_sub(depth * 2);
        let mut at = 0;
        let mut shown = 0;
        while at < item.branches.len() {
            let branch = &item.branches[at];
            shown += 1;
            if self.caps.get(&item.step.start).is_some_and(|cap| shown > *cap) {
                let left = &item.branches[at..];
                let hidden = left.iter().flat_map(|branch| &branch.items).map(Item::size).sum::<usize>();
                let heads: Vec<&str> = left.iter().map(|branch| branch.head.as_str()).collect();
                let word = format!("{} more: ", left.len());
                let tail = format!("  +{hidden}");
                let list = cut(&heads.join(", "), room.saturating_sub(word.chars().count() + tail.chars().count()));
                self.row(depth, vec![(word, Ink::Word), (list, Ink::Text), (tail, Ink::Dim)], item, left[0].items.first().map_or(item.step.start, |first| first.step.start), hidden);
                return;
            }
            at += 1;
            let mut head = branch.head.clone();
            if item.step.kind == Kind::Call {
                head = format!("{}{}{}", item.before, &item.text[..item.text.len() - item.step.text.len()], call(&item.step.text, &item.step.name, room * 2 / 3));
                if at == 1 && !item.after.is_empty() {
                    head = middle(&head, room.saturating_sub(item.after.chars().count())) + item.after.as_str();
                }
                if at > 1 {
                    head = if branch.head.is_empty() { "and given another function".into() } else { format!("and given {}", branch.head) };
                }
            }
            if item.step.kind == Kind::Later {
                head = format!("{}{head}", item.before);
            }
            // a try says nothing: what is in it, does
            if item.step.kind == Kind::Try && at == 1 && self.open.contains(&branch.key) {
                self.lay(&branch.items, depth, self.leasts.get(&branch.key).copied().unwrap_or(self.least));
                continue;
            }
            let start = branch.items.first().map_or(item.step.start, |first| if at > 1 { first.step.start } else { item.step.start });
            if self.open.contains(&branch.key) {
                let mark = if later_only(item) { " → later:" } else { "" };
                self.row(depth, vec![(middle(&head, room.saturating_sub(mark.len())), Ink::Word), (mark.into(), Ink::Dim)], item, start, 0);
                self.keyed(branch.key, true);
                self.lay(&branch.items, depth + 1, self.leasts.get(&branch.key).copied().unwrap_or(self.least));
                continue;
            }
            let falls = item.step.falls && !item.step.parts.get(at - 1).is_none_or(|part| part.breaks || part.steps.last().is_some_and(|step| step.kind == Kind::Exit)) && at < item.branches.len();
            // arms that do the same
            let falls = falls || item.step.falls && branch.items.is_empty() && at < item.branches.len();
            let long = head.chars().count();
            let later = matches!(item.step.kind, Kind::Later | Kind::Call);
            let (mut body, hidden) = inline(&branch.items, room.saturating_sub(long.min(room * 3 / 5) + 3 + if later { 7 } else { 0 }), later);
            if later && !body.is_empty() {
                body = format!("later: {body}");
            }
            if item.step.kind == Kind::Cases {
                let mut heads = vec![head.clone()];
                if falls && branch.items.is_empty() {
                    while item.branches.get(at).is_some_and(|next| next.items.is_empty()) {
                        heads.push(item.branches[at].head.clone());
                        at += 1;
                    }
                    self.row(depth, vec![(cut(&heads.join(", "), room.saturating_sub(16)), Ink::Word), (" ↓ as the next".into(), Ink::Dim)], item, start, 0);
                    continue;
                }
                while let Some(next) = item.branches.get(at).filter(|next| !self.open.contains(&next.key)) {
                    let other = inline(&next.items, room.saturating_sub(long.min(room * 3 / 5) + 3), false);
                    if other != (body.clone(), hidden) || self.each && !same(&next.items, &branch.items) {
                        break;
                    }
                    heads.push(next.head.clone());
                    at += 1;
                }
                head = heads.join(", ");
            }
            if branch.items.is_empty() {
                self.row(depth, vec![(middle(&head, room), Ink::Word), ("  (empty)".into(), Ink::Dim)], item, start, 0);
                continue;
            }
            let mut tail = if hidden == 0 { String::new() } else { format!("  +{hidden}") };
            if falls {
                tail += " ↓ and the next";
            }
            // no room beside the condition: under it
            let little = branch.items.iter().map(Item::size).sum::<usize>() <= 4;
            if (body.is_empty() || hidden > 0 && little) && long > room / 3 {
                let (body, hidden) = inline(&branch.items, room.saturating_sub(if later { 13 } else { 6 }), later);
                if !body.is_empty() {
                    self.row(depth, vec![(middle(&head, room), Ink::Word)], item, start, 0);
                    self.keyed(branch.key, false);
                    let tail = if hidden == 0 { String::new() } else { format!("  +{hidden}") };
                    self.row(depth + 1, vec![(if later { "→ later: " } else { "→ " }.into(), Ink::Dim), (body, Ink::Text), (tail, Ink::Dim)], item, start, hidden);
                    continue;
                }
            }
            let space = room.saturating_sub(body.chars().count() + tail.chars().count() + if body.is_empty() { 0 } else { 3 });
            let mut bits = vec![(middle(&head, space.max(room * 2 / 5)), Ink::Word)];
            let body_none = body.is_empty();
            if !body.is_empty() {
                bits.push((" → ".into(), Ink::Dim));
                bits.push((body, Ink::Text));
            }
            if later && body_none {
                bits.push((" → later:".into(), Ink::Dim));
            }
            bits.push((tail, Ink::Dim));
            self.row(depth, bits, item, start, hidden);
            self.keyed(branch.key, false);
        }
    }
}

fn born(steps: &[Step], out: &mut HashSet<String>) {
    for step in steps {
        if step.kind != Kind::Write {
            out.extend(step.into.iter().cloned());
        }
        step.parts.iter().for_each(|part| born(&part.steps, out));
    }
}

/// How many rows a function of `lines` may take.
pub fn budget(lines: usize) -> usize {
    (10 + lines.saturating_sub(30) / 7).min(38)
}

/// The story of `func`: its rows, and how many small steps aren't in it.
pub fn tell(file: &File, func: &Func, world: &World, width: usize) -> (Vec<Row>, usize) {
    let signature = file.text.get(func.start..func.steps.first().map_or(func.end, |step| step.start)).unwrap_or_default();
    let mut names = words(signature.split('{').next().unwrap_or(signature));
    born(&func.steps, &mut names);
    names.remove("self");
    names.remove("this");
    let mut teller = Teller { world, born: names, needed: Vec::new(), returned: HashSet::new(), text: &file.text, each: false };
    teller.needs(&func.steps);
    let items = teller.items(&func.steps, true);
    let _ = teller.text;
    let most = budget(func.last - func.line + 1);
    let lay = |open: &HashSet<(usize, usize)>, caps: &HashMap<usize, usize>, leasts: &HashMap<(usize, usize), f32>, least: f32| {
        let mut layout = Layout { caps: caps.clone(), leasts: leasts.clone(), open: open.clone(), width, least, rows: Vec::new(), small: 0, before: 0, each: false, _text: &file.text };
        layout.lay(&items, 0, least);
        (layout.rows, layout.small)
    };
    // so short that nothing needs to be left out
    let mut caps = HashMap::new();
    let mut leasts: HashMap<(usize, usize), f32> = HashMap::new();
    let mut whole = HashSet::new();
    fn all(items: &[Item], out: &mut HashSet<(usize, usize)>) {
        for branch in items.iter().flat_map(|item| &item.branches) {
            out.insert(branch.key);
            all(&branch.items, out);
        }
    }
    all(&items, &mut whole);
    let told = lay(&whole, &caps, &leasts, 0.0);
    if told.0.len() <= 8 || FULL.with(|full| full.get()) {
        return told;
    }
    // the branches with the most in them get rows of their own, while there is room
    let mut open = HashSet::new();
    let mut shut = HashSet::new();
    fn each<'b, 'a>(items: &'b [Item<'a>], open: &HashSet<(usize, usize)>, depth: usize, out: &mut Vec<(&'b Branch<'a>, Kind, usize)>) {
        for item in items {
            for branch in &item.branches {
                out.push((branch, item.step.kind, depth));
                if open.contains(&branch.key) {
                    each(&branch.items, open, depth + 1, out);
                }
            }
        }
    }
    loop {
        let mut all = Vec::new();
        each(&items, &open, 0, &mut all);
        let next = all.into_iter().filter(|(branch, ..)| !open.contains(&branch.key) && !shut.contains(&branch.key)).map(|(branch, kind, depth)| {
            let left = inline(&branch.items, width.saturating_sub(depth * 2 + branch.head.chars().count().min(30) + 3), false).1;
            let worth: f32 = branch.items.iter().map(|item| if item.weight >= LEAST { item.weight * (item.size() as f32).sqrt() } else { 0.0 }).sum::<f32>();
            let worth = if kind == Kind::Try { worth * 9.0 } else { worth / (1.0 + depth as f32 * 0.5) };
            (branch.key, if left == 0 { 0.0 } else { worth })
        }).filter(|(_, worth)| *worth > 0.0).max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((key, _)) = next else { break };
        open.insert(key);
        if lay(&open, &caps, &leasts, LEAST).0.len() > most {
            // a long choice in it: the first of its arms
            fn choices(items: &[Item], key: (usize, usize)) -> Option<Vec<(usize, usize)>> {
                for branch in items.iter().flat_map(|item| &item.branches) {
                    if branch.key == key {
                        return Some(branch.items.iter().filter(|item| item.step.kind == Kind::Cases && item.branches.len() > 6).map(|item| (item.step.start, item.branches.len())).collect());
                    }
                    if let Some(found) = choices(&branch.items, key) {
                        return Some(found);
                    }
                }
                None
            }
            let long = choices(&items, key).unwrap_or_default();
            let fits = [20, 14, 9, 6].into_iter().find_map(|cap| {
                let mut caps = caps.clone();
                caps.extend(long.iter().filter(|(_, arms)| *arms > cap).map(|(start, _)| (*start, cap)));
                (!long.is_empty() && lay(&open, &caps, &leasts, LEAST).0.len() <= most).then_some(caps)
            });
            match fits {
                Some(fits) => caps = fits,
                None => {
                    // else its heaviest rows, and the rest in a few words
                    let fits = [2.4, 2.8, 3.2, 3.6].into_iter().find(|least| {
                        let mut leasts = leasts.clone();
                        leasts.insert(key, *least);
                        lay(&open, &caps, &leasts, LEAST).0.len() <= most
                    });
                    match fits {
                        Some(least) => {
                            leasts.insert(key, least);
                        }
                        None => {
                            open.remove(&key);
                            shut.insert(key);
                        }
                    }
                }
            }
        }
    }
    for item in items.iter().filter(|item| item.step.kind == Kind::Cases) {
        for cap in [30, 20, 14, 9] {
            if lay(&open, &caps, &leasts, LEAST).0.len() > most && item.branches.len() > cap {
                caps.insert(item.step.start, cap);
            }
        }
    }
    let mut least = LEAST;
    let mut told = lay(&open, &caps, &leasts, least);
    while told.0.len() > most.max(12) && least < 3.4 {
        least += 0.25;
        told = lay(&open, &caps, &leasts, least);
    }
    if told.0.len() < 3 {
        told = lay(&open, &caps, &leasts, 0.9);
    }
    told
}

/// Everything the function does, folded: every step of the first level has its row, a branch is
/// one row until it is opened. With `rows`, the levels that fit in as many are open.
pub fn folded(file: &File, func: &Func, world: &World, width: usize, opened: &mut HashSet<(usize, usize)>, rows: Option<usize>) -> Vec<Row> {
    let signature = file.text.get(func.start..func.steps.first().map_or(func.end, |step| step.start)).unwrap_or_default();
    let mut names = words(signature.split('{').next().unwrap_or(signature));
    born(&func.steps, &mut names);
    names.remove("self");
    names.remove("this");
    let mut teller = Teller { world, born: names, needed: Vec::new(), returned: HashSet::new(), text: &file.text, each: true };
    teller.needs(&func.steps);
    let items = teller.items(&func.steps, true);
    let lay = |open: &HashSet<(usize, usize)>| {
        let mut layout = Layout { caps: HashMap::new(), leasts: HashMap::new(), open: open.clone(), width, least: 0.0, rows: Vec::new(), small: 0, before: 0, each: true, _text: &file.text };
        layout.lay(&items, 0, 0.0);
        layout.rows
    };
    // the branches down to a level; a `try` is none
    fn level(items: &[Item], deep: usize, out: &mut HashSet<(usize, usize)>) {
        for item in items {
            for (at, branch) in item.branches.iter().enumerate() {
                let plain = item.step.kind == Kind::Try && at == 0;
                if plain || deep > 0 {
                    out.insert(branch.key);
                    level(&branch.items, if plain { deep } else { deep - 1 }, out);
                }
            }
        }
    }
    if let Some(most) = rows {
        for deep in 0..12 {
            let mut next = HashSet::new();
            level(&items, deep, &mut next);
            if deep > 0 && lay(&next).len() > most {
                break;
            }
            *opened = next;
        }
    }
    lay(opened)
}

/// Every step, each on its row.
pub fn full(file: &File, func: &Func, world: &World, width: usize) -> Vec<Row> {
    FULL.with(|full| full.set(true));
    let told = tell(file, func, world, width);
    FULL.with(|full| full.set(false));
    told.0
}

pub fn plain(rows: &[Row]) -> String {
    rows.iter().map(|row| {
        let small = if row.passed > 0 { format!(" ·{}", row.passed) } else { String::new() };
        format!("{}{}{small}\n", "  ".repeat(row.depth), row.bits.iter().map(|(text, _)| text.as_str()).collect::<String>())
    }).collect()
}
