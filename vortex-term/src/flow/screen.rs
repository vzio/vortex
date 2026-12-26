//! ROUGH: the Flow's screen.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tui::buffer::Buffer as Surface;
use vortex_view::graphics::Rect;
use vortex_view::input::KeyEvent;
use vortex_view::keyboard::{KeyCode, KeyModifiers};
use vortex_view::Editor;

use super::ask::{self, is_test, Answer, Post, Said, Target, User};
use super::run::{self, Run};
use super::steps::{leaves, way, File, Kind, Must, Part, Step};
use crate::codex::design::{cut, width, Ink, Inks, Page};
use crate::commands;

pub enum KeyResult {
    Ignored,
    Consumed,
    Close,
    Open(PathBuf, usize),
}

/// A function that is shown: the first, or one unfolded at a call of another.
struct Frame {
    of: Target,
    parent: Option<(usize, usize)>,
    asked: bool,
    ready: bool,
    answers: HashMap<usize, Answer>,
    /// By where the call starts: the frame unfolded there.
    open: HashMap<usize, usize>,
    /// The short rows shown in full.
    full: HashSet<usize>,
    /// Conditions taken as holding, or not.
    assumed: HashMap<String, (bool, usize)>,
    arms: HashMap<usize, usize>,
    note: String,
    users: Option<Vec<User>>,
}

#[derive(Clone)]
struct Row {
    frame: usize,
    depth: usize,
    /// How many functions deep, by the depth each begins at.
    bars: Vec<usize>,
    bits: Vec<(String, Ink)>,
    note: String,
    at: usize,
    line: usize,
    act: Act,
    dead: bool,
}

#[derive(Clone, PartialEq)]
enum Act {
    None,
    /// A call: where its name is, where it starts.
    Call(usize, usize),
    /// Something short that can be shown in full.
    Fold(usize),
    If(String),
    Arm(usize, usize),
}

#[derive(Clone)]
enum What {
    Into(usize, usize, Target),
    Up(User),
    At(Arc<File>, usize),
    Edit(PathBuf, usize),
}

struct Choice {
    title: String,
    items: Vec<(String, String, What)>,
    at: usize,
}

pub struct Flow {
    root: PathBuf,
    frames: Vec<Frame>,
    first: Option<usize>,
    choice: Option<Choice>,
    /// Frame and place of the cursor's row.
    row: usize,
    keep: Option<(usize, usize)>,
    top: usize,
    height: usize,
    rows: Vec<Row>,
    post: Post,
    inks: Inks,
    say: String,
    waiting_users: Option<usize>,
    message: Option<String>,
    pick: std::rc::Rc<std::cell::RefCell<Option<String>>>,
    run: Option<Run>,
    running: Option<String>,
}

fn base(condition: &str) -> (String, bool) {
    let text = condition.trim();
    if let Some(inner) = text.strip_prefix('!').filter(|inner| !inner.contains([' ', '&', '|']) || inner.starts_with('(')) {
        return (inner.to_string(), false);
    }
    if let Some(inner) = text.strip_prefix("not ") {
        return (inner.to_string(), false);
    }
    for (no, yes) in [(" != ", " == "), (" is not ", " is ")] {
        if text.matches(no).count() == 1 && !text.contains("&&") && !text.contains("||") {
            return (text.replace(no, yes), false);
        }
    }
    (text.to_string(), true)
}

/// A way out without its arrow: the row has one.
fn bare(bits: &[(String, Ink)]) -> Vec<(String, Ink)> {
    bits.iter().filter(|(text, _)| text != "← ").cloned().collect()
}

fn size(steps: &[Step]) -> usize {
    steps.iter().map(|step| 1 + step.parts.iter().map(|part| size(&part.steps)).sum::<usize>()).sum()
}

impl Frame {
    fn new(of: Target, parent: Option<(usize, usize)>, note: String) -> Frame {
        Frame { of, parent, asked: false, ready: false, answers: HashMap::new(), open: HashMap::new(), full: HashSet::new(), assumed: HashMap::new(), arms: HashMap::new(), note, users: None }
    }

    /// What is assumed of `text`, a condition at `at`: nothing, when one of its names is set
    /// between the two.
    fn known(&self, text: &str, at: usize) -> Option<bool> {
        let (value, from) = *self.assumed.get(text)?;
        let between = self.of.0.text.get(from.min(at)..from.max(at))?;
        let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '?');
        let set = |name: &str| {
            between.match_indices(name).any(|(at, _)| {
                if between[..at].chars().next_back().is_some_and(part) {
                    return false;
                }
                let rest = between[at + name.len()..].trim_start_matches(|c: char| c == ' ' || c == ',' || c == '_' || c.is_alphanumeric()).trim_start();
                let next = between[at + name.len()..].chars().next();
                !next.is_some_and(part) && (rest.starts_with(":=") || rest.starts_with('=') && !rest.starts_with("==") && !rest.starts_with("=>"))
            })
        };
        let mut names = text.split(|c: char| !part(c)).filter(|name| name.chars().next().is_some_and(char::is_alphabetic) && !matches!(*name, "nil" | "null" | "true" | "false" | "None" | "undefined"));
        (!names.any(|name| set(name) || set(name.split(['.', '?']).next().unwrap_or(name)))).then_some(value)
    }

    /// Whether the condition holds, by what is assumed.
    fn holds(&self, condition: &str, at: usize) -> Option<bool> {
        let (text, yes) = base(condition);
        if let Some(assumed) = self.known(&text, at) {
            return Some(assumed == yes);
        }
        let each = |by: &str| condition.split(by).map(base).map(|(text, yes)| self.known(&text, at).map(|it| it == yes)).collect::<Vec<_>>();
        if condition.contains(" && ") && !condition.contains("||") {
            let parts = each(" && ");
            if parts.contains(&Some(false)) {
                return Some(false);
            }
            return parts.iter().all(|it| *it == Some(true)).then_some(true);
        }
        if condition.contains(" || ") && !condition.contains("&&") {
            let parts = each(" || ");
            if parts.contains(&Some(true)) {
                return Some(true);
            }
            return parts.iter().all(|it| *it == Some(false)).then_some(false);
        }
        None
    }

    /// `a`: the condition holds, then it doesn't, then nothing is assumed of it.
    fn assume(&mut self, condition: &str, at: usize) {
        let was = self.holds(condition, at);
        let whole = base(condition);
        // (all that is said by it: `a && b` holds when both do)
        let split = |by: &str| condition.split(by).map(base).collect::<Vec<_>>();
        let (and, or) = (condition.contains(" && "), condition.contains(" || "));
        let parts = match (and, or) {
            (true, false) => split(" && "),
            (false, true) => split(" || "),
            _ => Vec::new(),
        };
        self.assumed.remove(&whole.0);
        for (text, _) in &parts {
            self.assumed.remove(text);
        }
        let now = match was {
            None => true,
            Some(true) => false,
            Some(false) => return,
        };
        self.assumed.insert(whole.0, (whole.1 == now, at));
        if now == and {
            for (text, yes) in parts {
                self.assumed.insert(text, (yes == now, at));
            }
        }
    }

    fn is_here(&self, name_at: usize) -> bool {
        matches!(self.answers.get(&name_at), Some(Answer::Body(_) | Answer::Several(_) | Answer::Named(_)))
    }
}

impl Flow {
    fn new(root: PathBuf) -> Flow {
        Flow { root, frames: Vec::new(), first: None, choice: None, row: 0, keep: None, top: 0, height: 20, rows: Vec::new(), post: Post::default(), inks: Inks::default(), say: String::new(), waiting_users: None, message: None, pick: Default::default(), run: None, running: None }
    }

    pub fn of(editor: &mut Editor, root: PathBuf, path: PathBuf, line: usize) -> Flow {
        let mut flow = Flow::new(root);
        match File::read(&editor.syn_loader.load(), &path).map(Arc::new) {
            Some(file) => flow.enter(file, line),
            None => flow.say = "Its language has no grammar here".into(),
        }
        flow
    }

    pub fn from_message(editor: &mut Editor, root: PathBuf, message: &str) -> Flow {
        let mut flow = Flow::new(root.clone());
        flow.message = Some(message.to_string());
        ask::message(editor.syn_loader.load_full(), root, message.to_string(), flow.post.clone());
        flow
    }

    /// The function around `line`, the cursor on the step there; else a choice of the file's.
    fn enter(&mut self, file: Arc<File>, line: usize) {
        let at = file.byte(line, 9999);
        let start = file.byte(line, 0);
        let func = file.around(at).or_else(|| file.around(start)).or_else(|| file.funcs.iter().filter(|func| (line..line + 40).contains(&func.line)).min_by_key(|func| func.line)).cloned();
        match func {
            Some(func) => {
                let first = func.line == line;
                self.frames.clear();
                self.frames.push(Frame::new((file, func), None, String::new()));
                (self.first, self.choice, self.run) = (Some(0), None, None);
                (self.row, self.top) = (0, 0);
                self.keep = (!first).then_some((0, at));
            }
            None => {
                let title = format!("The functions of {}", self.short(&file.path));
                let items = file.funcs.iter().map(|func| (func.name.clone(), format!("line {}, {} steps", func.line + 1, size(&func.steps)), What::At(file.clone(), func.line))).collect();
                self.choice = Some(Choice { title, items, at: 0 });
            }
        }
    }

    fn short(&self, path: &Path) -> String {
        path.strip_prefix(&self.root).unwrap_or(path).display().to_string()
    }

    pub fn status(&self) -> String {
        "flow".into()
    }

    fn push(&self, out: &mut Vec<Row>, frame: usize, depth: usize, bars: &[usize], step: &Step, bits: Vec<(String, Ink)>, act: Act) {
        out.push(Row { frame, depth, bars: bars.to_vec(), bits, note: String::new(), at: step.start, line: step.line, act, dead: false });
    }

    /// The rows of `steps`.
    fn lay(&self, out: &mut Vec<Row>, id: usize, steps: &[Step], depth: usize, bars: &[usize]) {
        let frame = &self.frames[id];
        let mut gone = false;
        let mut at = 0;
        while at < steps.len() {
            if gone {
                let left = size(&steps[at..]);
                let mut row = Row { frame: id, depth, bars: bars.to_vec(), bits: vec![(format!("⋯ {left} {} that can't run then", if left == 1 { "step" } else { "steps" }), Ink::Key)], note: String::new(), at: steps[at].start, line: steps[at].line, act: Act::None, dead: true };
                row.dead = true;
                out.push(row);
                return;
            }
            let step = &steps[at];
            let next = steps.get(at + 1);
            match step.kind {
                Kind::Call => {
                    let mut last = at;
                    let fails = next.is_some_and(|next| next.kind == Kind::Fail);
                    if fails {
                        last += 1;
                    }
                    let after = steps.get(last + 1);
                    // `return f(x)`: the call is in what leaves
                    let leaving = after.filter(|after| matches!(after.kind, Kind::Exit | Kind::Write) && after.start <= step.start && step.end <= after.end);
                    let quiet = step.parts.is_empty() && !frame.is_here(step.name_at) && !frame.open.contains_key(&step.start);
                    if quiet && !frame.full.contains(&step.start) {
                        // calls that leave the repository, on one row
                        let mut names: Vec<(String, bool)> = Vec::new();
                        let mut to = at;
                        while let Some(step) = steps.get(to) {
                            let quiet = step.kind == Kind::Call && step.parts.is_empty() && !frame.is_here(step.name_at) && !frame.open.contains_key(&step.start);
                            if step.kind == Kind::Fail {
                                if let Some(last) = names.last_mut() {
                                    last.1 = true;
                                }
                            } else if quiet {
                                let name = frame.of.0.text.get(step.start..step.end).unwrap_or_default();
                                let name = name.split(['(', '{']).next().unwrap_or_default();
                                let name = super::steps::squeeze(name);
                                let name = if name.len() > 42 || name.is_empty() { step.name.clone() } else { name };
                                names.push((name, false));
                            } else {
                                break;
                            }
                            to += 1;
                        }
                        // the row of what leaves says it already
                        if let Some(next) = steps.get(to) {
                            let mut from = steps[at..to].iter().filter(|step| step.kind == Kind::Call);
                            names.retain(|_| from.next().is_none_or(|step| step.start < next.start || !next.text.contains(&step.text)));
                        }
                        if !names.is_empty() {
                            let mut bits = Vec::new();
                            for (count, (name, fails)) in names.iter().enumerate() {
                                if count > 0 {
                                    bits.push((" · ".into(), Ink::Key));
                                }
                                bits.push((name.clone(), Ink::Dim));
                                if *fails {
                                    bits.push(("?".into(), Ink::Out));
                                }
                            }
                            self.push(out, id, depth, bars, step, bits, Act::Fold(step.start));
                        }
                        at = to;
                        continue;
                    }
                    let mut bits = Vec::new();
                    if let Some(leaving) = leaving {
                        let before = frame.of.0.text.get(leaving.start..step.start).map(super::steps::squeeze).unwrap_or_default();
                        if leaving.kind == Kind::Exit {
                            bits.push(("← ".into(), Ink::Out));
                            bits.push((format!("{before} "), Ink::Out));
                        } else {
                            bits.push(("sets ".into(), Ink::Word));
                            bits.push((format!("{before} "), Ink::Text));
                        }
                    }
                    // (the name of what is called stands out)
                    let name = format!("{}(", step.name);
                    match step.text.find(&name) {
                        Some(from) if !step.name.is_empty() => {
                            bits.push((step.text[..from].to_string(), Ink::Dim));
                            bits.push((step.name.clone(), Ink::Name));
                            bits.push((step.text[from + step.name.len()..].to_string(), Ink::Dim));
                        }
                        _ => bits.push((step.text.clone(), Ink::Text)),
                    }
                    if fails {
                        bits.push((" ?".into(), Ink::Out));
                    }
                    self.push(out, id, depth, bars, step, bits, Act::Call(step.name_at, step.start));
                    if let Some(row) = out.last_mut() {
                        row.note = match frame.answers.get(&step.name_at) {
                            Some(Answer::Several(list)) if list.len() > 1 => format!("one of {}", list.len()),
                            Some(Answer::Named(_)) => "by its name".into(),
                            _ => String::new(),
                        };
                    }
                    if let Some(&inner) = frame.open.get(&step.start) {
                        let mut bars = bars.to_vec();
                        bars.push(depth + 1);
                        let func = &self.frames[inner].of.1;
                        if func.steps.is_empty() {
                            let bits = vec![("nothing is decided, called or written in it".into(), Ink::Dim)];
                            out.push(Row { frame: inner, depth: depth + 1, bars: bars.clone(), bits, note: String::new(), at: func.start, line: func.line, act: Act::None, dead: false });
                        }
                        self.lay(out, inner, &func.steps, depth + 1, &bars);
                    }
                    for part in &step.parts {
                        self.push(out, id, depth + 1, bars, step, vec![("given to it: ".into(), Ink::Word), (part.head.clone(), Ink::Dim)], Act::None);
                        if let Some(row) = out.last_mut() {
                            row.at = part.steps.first().map_or(step.start, |first| first.start);
                            row.line = part.steps.first().map_or(step.line, |first| first.line);
                        }
                        self.lay(out, id, &part.steps, depth + 2, bars);
                    }
                    at = last + 1;
                    match leaving.map(|it| it.kind) {
                        Some(Kind::Exit) => return,
                        Some(_) => at += 1,
                        None => {}
                    }
                    continue;
                }
                Kind::Fail => {}
                Kind::Exit => self.push(out, id, depth, bars, step, vec![("← ".into(), Ink::Out), (step.text.clone(), Ink::Out)], Act::None),
                Kind::Write => {
                    let many = steps[at..].iter().take_while(|step| step.kind == Kind::Write).count();
                    if many > 2 && !frame.full.contains(&step.start) {
                        let names: Vec<&str> = steps[at..at + many].iter().map(|step| step.name.as_str()).collect();
                        let bits = vec![(format!("sets {many}: "), Ink::Word), (names.join(", "), Ink::Text)];
                        self.push(out, id, depth, bars, step, bits, Act::Fold(step.start));
                        at += many;
                        continue;
                    }
                    let to = if many > 2 { many } else { 1 };
                    for step in &steps[at..at + to] {
                        self.push(out, id, depth, bars, step, vec![("sets ".into(), Ink::Word), (step.text.clone(), Ink::Text)], Act::None);
                    }
                    at += to;
                    continue;
                }
                Kind::If => gone = self.lay_if(out, id, step, depth, bars, "if "),
                Kind::Cases => {
                    self.push(out, id, depth, bars, step, vec![("which is it? ".into(), Ink::Word), (step.text.clone(), Ink::Text)], Act::None);
                    let chosen = frame.arms.get(&step.start).copied();
                    for part in &step.parts {
                        let dead = chosen.is_some_and(|chosen| chosen != part.at);
                        self.lay_part(out, id, step, part, depth + 1, bars, dead, chosen == Some(part.at));
                        gone |= chosen == Some(part.at) && leaves(&part.steps);
                    }
                }
                Kind::Loop | Kind::Try => {
                    for part in &step.parts {
                        self.push(out, id, depth, bars, step, vec![(part.head.clone(), Ink::Word)], Act::None);
                        self.lay(out, id, &part.steps, depth + 1, bars);
                    }
                }
                Kind::Later => {
                    let head = if step.text.is_empty() { "a function, for later" } else { &step.text };
                    self.push(out, id, depth, bars, step, vec![(head.into(), Ink::Word)], Act::None);
                    for part in &step.parts {
                        self.lay(out, id, &part.steps, depth + 1, bars);
                    }
                }
            }
            at += 1;
        }
    }

    /// An arm of a choice. On one row, when it only does something short.
    #[allow(clippy::too_many_arguments)]
    fn lay_part(&self, out: &mut Vec<Row>, id: usize, step: &Step, part: &Part, depth: usize, bars: &[usize], dead: bool, chosen: bool) {
        let mut inner = Vec::new();
        self.lay(&mut inner, id, &part.steps, depth + 1, bars);
        let mut bits = vec![(part.head.clone(), if dead { Ink::Key } else { Ink::Text })];
        if chosen {
            bits.push(("  ✓ assumed".into(), Ink::Heading));
        }
        let line = part.steps.first().map_or(step.line, |first| first.line);
        let at = part.steps.first().map_or(step.start, |first| first.start);
        let single = inner.len() == 1 && !dead;
        let mut act = Act::Arm(step.start, part.at);
        let mut note = String::new();
        if let (true, Some(only)) = (single, inner.first()) {
            bits.push(("  → ".into(), Ink::Key));
            bits.extend(bare(&only.bits));
            if let Act::Call(..) = only.act {
                act = only.act.clone();
                note = only.note.clone();
            }
        }
        out.push(Row { frame: id, depth, bars: bars.to_vec(), bits, note, at, line, act, dead });
        if !single && !dead {
            out.extend(inner);
        }
    }

    /// Whether what follows can't run, by what is assumed.
    fn lay_if(&self, out: &mut Vec<Row>, id: usize, step: &Step, depth: usize, bars: &[usize], word: &str) -> bool {
        let frame = &self.frames[id];
        let holds = frame.holds(&step.text, step.start);
        let mut bits = vec![(word.to_string(), Ink::Word), (step.text.clone(), Ink::Text)];
        match holds {
            Some(true) => bits.push(("  ✓ holds".into(), Ink::Heading)),
            Some(false) => bits.push(("  ✗ doesn't hold".into(), Ink::Heading)),
            None => {}
        }
        let Some(then) = step.parts.first() else { return false };
        let mut inner = Vec::new();
        self.lay(&mut inner, id, &then.steps, depth + 1, bars);
        // a way out, on one row: `if err != nil → return err`
        let quiet = then.steps.iter().all(|step| matches!(step.kind, Kind::Call | Kind::Exit | Kind::Fail) && step.parts.is_empty() && !frame.open.contains_key(&step.start));
        let short = quiet && leaves(&then.steps) && inner.len() <= 2 && !frame.full.contains(&step.start);
        let mut row = Row { frame: id, depth, bars: bars.to_vec(), bits, note: String::new(), at: step.start, line: step.line, act: Act::If(step.text.clone()), dead: false };
        if holds == Some(false) {
            row.bits.truncate(3);
            row.dead = true;
            out.push(row);
        } else if short || inner.is_empty() {
            row.bits.push(("  → ".into(), Ink::Key));
            match inner.last() {
                Some(last) => row.bits.extend(bare(&last.bits)),
                None => row.bits.push(("only its own names".into(), Ink::Dim)),
            }
            if inner.len() > 1 {
                row.note = "+ a call".into();
            }
            out.push(row);
        } else {
            out.push(row);
            out.extend(inner);
        }
        let mut gone = holds == Some(true) && leaves(&then.steps);
        if let Some(other) = step.parts.get(1) {
            match other.steps.as_slice() {
                _ if holds == Some(true) => {
                    let bits = vec![("else".into(), Ink::Word), (format!("  ⋯ {}", size(&other.steps)), Ink::Key)];
                    out.push(Row { frame: id, depth, bars: bars.to_vec(), bits, note: String::new(), at: other.steps.first().map_or(step.start, |first| first.start), line: other.steps.first().map_or(step.line, |first| first.line), act: Act::None, dead: true });
                }
                [only] if only.kind == Kind::If => {
                    let deep = self.lay_if(out, id, only, depth, bars, "else if ");
                    gone |= holds == Some(false) && deep;
                }
                steps => {
                    let line = steps.first().map_or(step.line, |first| first.line);
                    let at = steps.first().map_or(step.start, |first| first.start);
                    let mut inner = Vec::new();
                    self.lay(&mut inner, id, steps, depth + 1, bars);
                    let mut bits = vec![("else".into(), Ink::Word)];
                    if inner.is_empty() {
                        bits.push(("  → only its own names".into(), Ink::Dim));
                    }
                    let mut act = Act::None;
                    let single = inner.len() == 1;
                    if let (true, Some(only)) = (single, inner.first()) {
                        bits.push(("  → ".into(), Ink::Key));
                        bits.extend(bare(&only.bits));
                        act = only.act.clone();
                    }
                    out.push(Row { frame: id, depth, bars: bars.to_vec(), bits, note: String::new(), at, line, act, dead: false });
                    if !single {
                        out.extend(inner);
                    }
                    gone |= holds == Some(false) && leaves(steps);
                }
            }
        }
        gone
    }

    fn take(&mut self) {
        let said: Vec<Said> = self.post.lock().map(|mut post| post.drain(..).collect()).unwrap_or_default();
        for said in said {
            match said {
                Said::Call(id, at, answer) => {
                    let row = self.rows.get(self.row).map(|row| (row.frame, row.at));
                    if let Some(frame) = self.frames.get_mut(id) {
                        frame.answers.insert(at, answer);
                    }
                    // the cursor stays where it is
                    self.keep = self.keep.or(row);
                }
                Said::Ready(id) => {
                    if let Some(frame) = self.frames.get_mut(id) {
                        frame.ready = true;
                    }
                }
                Said::Users(id, users) => {
                    if let Some(frame) = self.frames.get_mut(id) {
                        frame.users = Some(users);
                    }
                    if self.waiting_users == Some(id) {
                        self.waiting_users = None;
                        self.up();
                    }
                }
                Said::Message(found, read) => {
                    let message = self.message.clone().unwrap_or_default();
                    let title = format!("Texts that can print \"{message}\"");
                    if found.is_empty() {
                        self.say = format!("No text in {read} files fits \"{message}\"");
                    }
                    let items = found.into_iter().map(|(file, line, text)| {
                        let around = file.around(file.byte(line, 9999)).map(|func| func.name.clone()).unwrap_or_default();
                        (format!("\"{text}\""), format!("{around}  {}:{}", self.short(&file.path), line + 1), What::At(file, line))
                    }).collect();
                    let choice = Choice { title, items, at: 0 };
                    match choice.items.as_slice() {
                        [(_, _, What::At(file, line))] => self.enter(file.clone(), *line),
                        _ => self.choice = Some(choice),
                    }
                }
                Said::Run(run) => {
                    self.running = None;
                    self.say = run.error.clone().unwrap_or_default();
                    self.run = run.error.is_none().then_some(run);
                }
            }
        }
    }

    /// Asks the servers about the functions that are shown.
    fn ask(&mut self, editor: &mut Editor) {
        for id in 0..self.frames.len() {
            if self.frames[id].asked {
                continue;
            }
            let of = self.frames[id].of.clone();
            let Some(client) = Self::client(editor, &of.0.path) else {
                let off = !editor.config().lsp.enable || editor.document_by_path(&of.0.path).is_some_and(|doc| doc.language_config().is_none_or(|config| config.language_servers.is_empty()));
                if off {
                    self.frames[id].asked = true;
                    ask::by_name(editor.syn_loader.load_full(), id, of, self.post.clone());
                } else {
                    // it starts
                    tokio::spawn(async {
                        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                        vortex_event::request_redraw();
                    });
                }
                continue;
            };
            self.frames[id].asked = true;
            tokio::spawn(ask::lead(client, editor.syn_loader.load_full(), self.root.clone(), id, of, self.post.clone()));
        }
    }

    fn client(editor: &mut Editor, path: &Path) -> Option<Arc<vortex_lsp::Client>> {
        if editor.document_by_path(path).is_none() {
            // (rough: the file becomes a buffer, for its server)
            let _ = editor.open(path, vortex_view::editor::Action::Load);
        }
        let id = editor.document_by_path(path)?.language_servers().next()?.id();
        editor.language_servers.get_by_id(id).cloned()
    }

    /// What must hold to arrive at the cursor's step: by frame, from the outermost.
    fn musts(&self, frame: usize, at: usize) -> (Vec<(usize, Vec<Must>)>, usize) {
        let mut out = Vec::new();
        let mut passed = 0;
        let (mut frame, mut at) = (frame, at);
        loop {
            let mut musts = Vec::new();
            way(&self.frames[frame].of.1.steps, at, &mut musts, &mut passed);
            out.push((frame, musts));
            match self.frames[frame].parent {
                Some((parent, call)) => (frame, at) = (parent, call),
                None => break,
            }
        }
        out.reverse();
        (out, passed)
    }

    pub fn render(&mut self, editor: &mut Editor, area: Rect, surface: &mut Surface) {
        let picked = self.pick.borrow_mut().take();
        if let Some(test) = picked {
            self.running = Some(test);
            self.start_run();
        }
        self.take();
        self.ask(editor);
        surface.clear_with(area, editor.theme.get("ui.background"));
        let (w, h) = (area.width as usize, area.height as usize);
        if h < 8 || w < 40 {
            return;
        }
        let mut page = Page::default();
        let body = h - 2;
        // (y counts from the second line of the area)
        let mut keys = String::new();
        if let Some(choice) = &self.choice {
            let title = cut(&choice.title, w - 2);
            surface.set_stringn(area.x + 1, area.y, &title, w - 2, editor.theme.get("markup.heading"));
            let rows = body.saturating_sub(1);
            let top = choice.at.saturating_sub(rows.saturating_sub(3));
            for (y, (at, (text, note, _))) in choice.items.iter().enumerate().skip(top).take(rows).enumerate() {
                if at == choice.at {
                    page.marks.push((0, y + 1, w, true));
                }
                let end = page.put(2, y + 1, text, w * 3 / 5, Ink::Name);
                page.put(end + 2, y + 1, note, w.saturating_sub(end + 4), Ink::Dim);
            }
            keys = "j k  choose   l  read it   Esc  back".into();
        } else if self.first.is_some() {
            keys = self.render_flow(editor, &mut page, area, surface, w, body);
        } else if self.say.is_empty() {
            page.put(2, 1, "Reading the files…", w, Ink::Dim);
        }
        let foot = if self.say.is_empty() { &keys } else { &self.say };
        let style = if self.say.is_empty() { editor.theme.get("ui.text.inactive") } else { editor.theme.get("warning") };
        surface.set_stringn(area.x + 1, area.y + area.height - 1, &cut(foot, w - 2), w - 2, style);
        page.paint(&editor.theme, area, body, surface);
    }

    fn render_flow(&mut self, editor: &Editor, page: &mut Page, area: Rect, surface: &mut Surface, w: usize, body: usize) -> String {
        let Some(first) = self.first else { return String::new() };
        let mut rows = Vec::new();
        let func = self.frames[first].of.1.clone();
        self.lay(&mut rows, first, &func.steps, 0, &[]);
        if rows.is_empty() {
            rows.push(Row { frame: first, depth: 0, bars: Vec::new(), bits: vec![("nothing is decided, called or written in it".into(), Ink::Dim)], note: String::new(), at: func.start, line: func.line, act: Act::None, dead: false });
        }
        self.rows = rows;
        if let Some((frame, at)) = self.keep.take() {
            let found = self.rows.iter().position(|row| row.frame == frame && row.at == at);
            let near = || self.rows.iter().rposition(|row| row.frame == frame && row.at <= at);
            self.row = found.or_else(near).unwrap_or(self.row);
        }
        self.row = self.row.min(self.rows.len() - 1);
        let wide = w >= 104;
        let (left, height) = if wide { (w * 11 / 20, body) } else { (w, body.saturating_sub(8).max(6)) };
        self.height = height.saturating_sub(1);
        self.top = self.top.min(self.row.saturating_sub(2)).max((self.row + 3).saturating_sub(self.height)).min(self.rows.len().saturating_sub(1));
        // the head: the function, and where it is
        let row = self.rows[self.row].clone();
        let mut chain = vec![row.frame];
        while let Some((parent, _)) = self.frames[chain[chain.len() - 1]].parent {
            chain.push(parent);
        }
        chain.reverse();
        let theme = &editor.theme;
        let names: Vec<&str> = chain.iter().map(|&id| self.frames[id].of.1.name.as_str()).collect();
        let head = names.join(" › ");
        let (x, _) = surface.set_stringn(area.x + 1, area.y, &head, w - 2, theme.get("markup.heading"));
        let now = &self.frames[row.frame];
        let state = match (&self.running, &self.run) {
            (Some(test), _) => format!("{test} runs…"),
            (_, Some(run)) => format!("lit by {}, by any way to it: {} of {} lines, {:.1} s", run.test, run.hits.len(), run.watched, run.took.as_secs_f32()),
            _ if !now.ready => "the server is asked where the calls lead…".into(),
            _ => format!("{}:{}  {} lines, {} rows", self.short(&now.of.0.path), now.of.1.line + 1, now.of.1.last - now.of.1.line + 1, self.rows.iter().filter(|it| it.frame == row.frame).count()),
        };
        let room = (area.x + area.width).saturating_sub(x + 3) as usize;
        surface.set_stringn(x + 2, area.y, &cut(&state, room), room, theme.get("ui.text.inactive"));
        // the steps
        for (y, (at, row)) in self.rows.iter().enumerate().skip(self.top).take(self.height).enumerate() {
            let y = y + 1;
            if at == self.row {
                page.marks.push((0, y, left - 1, true));
            }
            let path = &self.frames[row.frame].of.0.path;
            let hits = self.run.as_ref().map(|run| (run, run.hits.get(&(path.clone(), row.line))));
            let unlit = hits.is_some_and(|(_, hits)| hits.is_none());
            let mut x = 2 + row.depth * 2;
            for bar in &row.bars {
                page.put(bar * 2, y, "│", 1, Ink::Folder);
            }
            let mut lit = 0;
            if let Some((_, Some(hits))) = hits {
                page.put(0, y, "●", 1, Ink::Lit);
                // (the value is the condition's, and others may stand on its line)
                let mut value = hits.iter().flatten().filter(|_| matches!(row.act, Act::If(_))).collect::<Vec<_>>();
                value.dedup();
                let mut say = value.iter().take(3).map(|it| cut(it, 14)).collect::<Vec<_>>().join(", ");
                if hits.len() > 1 {
                    say = format!("{say} ×{}", hits.len());
                }
                lit = width(say.trim());
                if !say.trim().is_empty() {
                    page.right(left - 2, y, say.trim(), Ink::Lit);
                }
            }
            let note = match &row.act {
                Act::Call(_, start) if self.frames[row.frame].open.contains_key(start) => "▾".to_string(),
                Act::Call(at, _) if self.frames[row.frame].is_here(*at) => format!("{} ▸", row.note),
                _ => row.note.clone(),
            };
            let note = note.trim();
            let end = left.saturating_sub(3 + if self.run.is_some() { lit + 1 } else if note.is_empty() { 0 } else { width(note) + 1 });
            for (text, ink) in &row.bits {
                if x + 1 >= end {
                    break;
                }
                let ink = if row.dead || unlit { Ink::Key } else { *ink };
                x = page.put(x, y, text, end - x, ink);
            }
            if self.run.is_none() {
                page.right(left - 2, y, note, Ink::Key);
            }
        }
        if self.rows.len() > self.top + self.height {
            page.right(left - 2, self.height, &format!(" +{} ", self.rows.len() - self.top - self.height), Ink::Key);
        }
        // beside, or below: what must hold to arrive here, and the text
        let (from, mut y, end, right) = if wide { (left + 1, 1, body, w - left - 2) } else { (2, height + 1, body, w - 3) };
        let (musts, passed) = self.musts(row.frame, row.at);
        let count: usize = musts.iter().map(|(_, musts)| musts.len()).sum();
        let most = if wide { body / 2 } else { 3 };
        let more = if passed > 0 { format!("  (and past {passed} other {} out)", if passed == 1 { "way" } else { "ways" }) } else { String::new() };
        page.put(from, y, if count == 0 { "Always arrives here" } else { "Arrives here only" }, right, Ink::Heading);
        let title = if count == 0 { 19 } else { 17 };
        page.put(from + title, y, &more, right.saturating_sub(title), Ink::Dim);
        y += 1;
        let mut lines: Vec<(String, &Must)> = Vec::new();
        for (id, musts) in &musts {
            for must in musts {
                lines.push((self.frames[*id].of.1.name.clone(), must));
            }
        }
        let skip = lines.len().saturating_sub(most);
        for (at, (name, must)) in lines.iter().enumerate().skip(skip) {
            let x = page.put(from, y, &format!("{:<6}", must.word), right, Ink::Word);
            let own = if musts.len() > 1 { width(name) + 2 } else { 0 };
            page.put(x, y, &must.text, right.saturating_sub(6 + own), Ink::Text);
            if own > 0 && (at == skip || lines[at - 1].0 != *name) {
                page.right(from + right, y, name, Ink::Dim);
            }
            y += 1;
        }
        if skip > 0 {
            page.right(from + right, y - most - 1, &format!("+{skip} before"), Ink::Key);
        }
        if wide {
            y += 1;
        }
        let (file, func) = &self.frames[row.frame].of;
        let room = end.saturating_sub(y);
        if room > 0 {
            let first = row.line.saturating_sub(room / 3).max(func.line).min((func.last + 1).saturating_sub(room).max(func.line));
            let code = self.inks.code(editor, &file.path, &file.lines, func.line, func.last + 1);
            for line in first..(first + room).min(func.last + 1) {
                if line == row.line {
                    page.marks.push((from.saturating_sub(1), y, right + 1, false));
                }
                page.right(from + 4, y, &(line + 1).to_string(), Ink::Key);
                if let Some(text) = code.get(line - func.line) {
                    page.styled(from + 6, y, text, 0, right.saturating_sub(6));
                }
                y += 1;
            }
        }
        // what can be done here
        let mut keys = Vec::new();
        match &row.act {
            Act::Call(_, start) if now.open.contains_key(start) => keys.push("h  fold"),
            Act::Call(at, _) if now.is_here(*at) => keys.push("l  read it here"),
            Act::Fold(_) => keys.push("l  in full"),
            Act::If(text) => {
                keys.push(match now.holds(text, row.at) {
                    None => "a  assume it holds",
                    Some(true) => "a  assume it doesn't",
                    Some(false) => "a  assume nothing",
                });
                keys.push("l  in full");
            }
            Act::Arm(..) => keys.push("a  assume this one"),
            _ => {}
        }
        keys.push("u  who calls it");
        keys.push("Enter  edit");
        if row.frame != first {
            keys.push("h  out");
        }
        keys.push(if self.run.is_some() { "r  lights off" } else { "r  light up a test" });
        keys.join("   ")
    }

    /// `u`: the function that calls the first one, around it; or a choice of them.
    fn up(&mut self) {
        let Some(first) = self.first else { return };
        let Some(users) = self.frames[first].users.clone() else { return };
        let name = self.frames[first].of.1.name.clone();
        match users.as_slice() {
            [] => self.say = format!("{name} is named nowhere else: the program comes in here, or something calls it by another name"),
            [only] if only.func.is_some() => self.go_up(only.clone()),
            _ => {
                let calls = users.iter().filter(|user| user.called).count();
                let title = format!("{name}: called at {calls} places, handed on at {}", users.len() - calls);
                // (a function once)
                let mut each: Vec<(User, usize)> = Vec::new();
                for user in users {
                    let same = |it: &&mut (User, usize)| user.func.is_some() && it.0.called == user.called && it.0.file.path == user.file.path && it.0.func.as_ref().map(|func| func.start) == user.func.as_ref().map(|func| func.start);
                    match each.iter_mut().find(same) {
                        Some((_, times)) => *times += 1,
                        None => each.push((user, 1)),
                    }
                }
                let items = each.into_iter().map(|(user, times)| {
                    let text = user.func.as_ref().map_or("(outside any function)".to_string(), |func| func.name.clone());
                    let how = if user.called { "" } else { "handed on, not called  " };
                    let test = if is_test(&user.file.path) { "  test" } else { "" };
                    let times = if times > 1 { format!("  ×{times}") } else { String::new() };
                    let note = format!("{how}{}:{}{times}{test}", self.short(&user.file.path), user.line + 1);
                    let what = if user.func.is_some() { What::Up(user) } else { What::Edit(user.file.path.clone(), user.line) };
                    (text, note, what)
                }).collect();
                self.choice = Some(Choice { title, items, at: 0 });
            }
        }
    }

    fn go_up(&mut self, user: User) {
        fn step_at(steps: &[Step], at: usize) -> Option<usize> {
            steps.iter().find_map(|step| {
                let inner = step.parts.iter().find_map(|part| step_at(&part.steps, at));
                inner.or_else(|| (step.kind == Kind::Call && step.start <= at && at < step.end).then_some(step.start))
            })
        }
        fn called_at(steps: &[Step], at: usize) -> Option<usize> {
            steps.iter().find_map(|step| if step.name_at == at { Some(step.start) } else { step.parts.iter().find_map(|part| called_at(&part.steps, at)) })
        }
        let (Some(first), Some(func)) = (self.first, user.func.clone()) else { return };
        self.choice = None;
        let new = self.frames.len();
        let start = called_at(&func.steps, user.at).or_else(|| step_at(&func.steps, user.at));
        let mut frame = Frame::new((user.file.clone(), func), None, String::new());
        let Some(start) = start else {
            // it is only named there
            self.frames.clear();
            self.frames.push(frame);
            (self.first, self.keep) = (Some(0), Some((0, user.at)));
            return;
        };
        frame.open.insert(start, first);
        self.frames.push(frame);
        self.frames[first].parent = Some((new, start));
        if !user.called {
            self.frames[first].note = "handed on here".into();
        }
        let row = self.rows.get(self.row).map(|row| (row.frame, row.at));
        self.keep = row;
        self.first = Some(new);
    }

    fn unfold(&mut self, parent: usize, start: usize, of: Target) {
        let id = self.frames.len();
        let at = of.1.steps.first().map_or(of.1.start, |step| step.start);
        self.frames.push(Frame::new(of, Some((parent, start)), String::new()));
        self.frames[parent].open.insert(start, id);
        self.keep = Some((id, at));
    }

    fn start_run(&mut self) {
        let Some((test, near)) = self.running.clone().zip(self.rows.first().map(|row| self.frames[row.frame].of.0.path.clone())) else { return };
        let Some((_, dir)) = run::tests(&self.root, &near).into_iter().find(|(name, _)| *name == test) else {
            self.running = None;
            self.say = format!("No test {test}");
            return;
        };
        fn watch(path: &Path, steps: &[Step], out: &mut Vec<run::Watch>) {
            for step in steps {
                let value = (step.kind == Kind::If && !step.text.contains(['{', '}', '('])).then(|| step.text.clone());
                match out.iter_mut().find(|(file, line, _)| file == path && *line == step.line) {
                    Some((_, _, had)) => *had = had.take().or(value),
                    None => out.push((path.to_path_buf(), step.line, value)),
                }
                for part in &step.parts {
                    watch(path, &part.steps, out);
                }
            }
        }
        let mut lines = Vec::new();
        let shown: HashSet<usize> = self.rows.iter().map(|row| row.frame).collect();
        for id in shown {
            let (file, func) = &self.frames[id].of;
            watch(&file.path, &func.steps, &mut lines);
        }
        run::start(dir, test, lines, self.post.clone());
    }

    fn move_by(&mut self, by: isize) {
        self.row = self.row.saturating_add_signed(by).min(self.rows.len().saturating_sub(1));
    }

    pub fn command(&mut self, name: &str) -> bool {
        let half = (self.height / 2).max(1) as isize;
        match name {
            "goto_file_start" | "goto_line" => self.row = 0,
            "goto_last_line" | "goto_file_end" => self.row = self.rows.len().saturating_sub(1),
            "page_cursor_half_down" => self.move_by(half),
            "page_cursor_half_up" => self.move_by(-half),
            "page_down" | "page_cursor_down" => self.move_by(half * 2),
            "page_up" | "page_cursor_up" => self.move_by(-half * 2),
            _ => return false,
        }
        true
    }

    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut commands::Context) -> KeyResult {
        if !(key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT) {
            return KeyResult::Ignored;
        }
        self.say.clear();
        if let Some(choice) = &mut self.choice {
            match key.code {
                KeyCode::Char('j') | KeyCode::Down => choice.at = (choice.at + 1).min(choice.items.len().saturating_sub(1)),
                KeyCode::Char('k') | KeyCode::Up => choice.at = choice.at.saturating_sub(1),
                KeyCode::Esc | KeyCode::Char('h' | 'q') => {
                    self.choice = None;
                    if self.first.is_none() {
                        return KeyResult::Close;
                    }
                }
                KeyCode::Enter | KeyCode::Char('l') => {
                    let Some((_, _, what)) = choice.items.get(choice.at).cloned() else { return KeyResult::Consumed };
                    self.choice = None;
                    match what {
                        What::Into(frame, start, of) => self.unfold(frame, start, of),
                        What::Up(user) => self.go_up(user),
                        What::At(file, line) => {
                            let line = file.funcs.iter().any(|func| func.line == line).then_some(line).unwrap_or(line);
                            self.enter(file, line);
                        }
                        What::Edit(path, line) => return KeyResult::Open(path, line),
                    }
                }
                _ => return KeyResult::Ignored,
            }
            return KeyResult::Consumed;
        }
        let Some(row) = self.rows.get(self.row).cloned() else {
            return if key.code == KeyCode::Esc || key.code == KeyCode::Char('q') { KeyResult::Close } else { KeyResult::Ignored };
        };
        self.keep = None;
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return KeyResult::Close,
            KeyCode::Char('j') | KeyCode::Down => self.move_by(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_by(-1),
            KeyCode::Enter => return KeyResult::Open(self.frames[row.frame].of.0.path.clone(), row.line),
            KeyCode::Char('l') => match row.act {
                Act::Call(at, start) => {
                    if self.frames[row.frame].open.contains_key(&start) {
                        self.move_by(1);
                        return KeyResult::Consumed;
                    }
                    match self.frames[row.frame].answers.get(&at).cloned() {
                        Some(Answer::Body(of) | Answer::Named(of)) => self.unfold(row.frame, start, of),
                        Some(Answer::Several(list)) => match list.as_slice() {
                            [only] => self.unfold(row.frame, start, only.clone()),
                            _ => {
                                let title = "Which one runs isn't said in the text: it is one of these".into();
                                let items = list.iter().map(|of| (of.1.name.clone(), format!("{}:{}", self.short(&of.0.path), of.1.line + 1), What::Into(row.frame, start, of.clone()))).collect();
                                self.choice = Some(Choice { title, items, at: 0 });
                            }
                        },
                        Some(Answer::Outside(name)) => self.say = format!("It is {name}'s, not this repository's"),
                        Some(Answer::Bodiless) => self.say = "It has no body here: a type, a value or a macro".into(),
                        Some(Answer::Nobody) => self.say = "The server doesn't know where it leads".into(),
                        None => self.say = "The server hasn't said yet where it leads".into(),
                    }
                }
                Act::Fold(at) => {
                    self.frames[row.frame].full.insert(at);
                }
                Act::If(_) => {
                    if !self.frames[row.frame].full.insert(row.at) {
                        self.move_by(1);
                    }
                }
                _ => self.move_by(1),
            },
            KeyCode::Char('h') => {
                let frame = &mut self.frames[row.frame];
                match row.act {
                    Act::Call(_, start) if frame.open.contains_key(&start) => {
                        frame.open.remove(&start);
                    }
                    _ if frame.full.remove(&row.at) => {}
                    _ => {
                        // the row it is under
                        let up = self.rows[..self.row].iter().rposition(|it| it.depth < row.depth);
                        self.row = up.unwrap_or(0);
                    }
                }
            }
            KeyCode::Char('a') => {
                let frame = &mut self.frames[row.frame];
                match row.act {
                    Act::If(text) => frame.assume(&text, row.at),
                    Act::Arm(step, arm) => {
                        if frame.arms.insert(step, arm) == Some(arm) {
                            frame.arms.remove(&step);
                        }
                    }
                    _ => self.say = "Only a condition can be assumed".into(),
                }
                self.keep = Some((row.frame, row.at));
            }
            KeyCode::Char('u') => {
                let Some(first) = self.first else { return KeyResult::Consumed };
                if self.frames[first].users.is_some() {
                    self.up();
                } else {
                    let of = self.frames[first].of.clone();
                    match Self::client(cx.editor, &of.0.path) {
                        Some(client) => {
                            self.waiting_users = Some(first);
                            tokio::spawn(ask::users(client, cx.editor.syn_loader.load_full(), self.root.clone(), first, of, self.post.clone()));
                        }
                        None => self.say = "Who calls it needs a language server".into(),
                    }
                }
            }
            KeyCode::Char('r') => {
                if self.run.take().is_none() {
                    let near = self.frames[row.frame].of.0.path.clone();
                    let tests = run::tests(&self.root, &near);
                    if tests.is_empty() {
                        self.say = "Only Go's tests can be lit up in this rough version".into();
                        return KeyResult::Consumed;
                    }
                    let pick = self.pick.clone();
                    let mut prompt = crate::ui::Prompt::new(
                        "light up the test:".into(),
                        None,
                        move |_, input: &str| {
                            let low = input.to_lowercase();
                            tests.iter().filter(|(name, _)| name.to_lowercase().contains(&low)).take(60).map(|(name, _)| (0.., name.clone().into())).collect()
                        },
                        move |_cx, input: &str, event| {
                            if event == crate::ui::PromptEvent::Validate && !input.is_empty() {
                                *pick.borrow_mut() = Some(input.trim().to_string());
                                vortex_event::request_redraw();
                            }
                        },
                    );
                    prompt.recalculate_completion(cx.editor);
                    cx.push_layer(Box::new(prompt));
                }
            }
            _ => return KeyResult::Ignored,
        }
        KeyResult::Consumed
    }
}
