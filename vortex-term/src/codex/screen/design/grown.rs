//! ROUGH: a function's Bibliography, grown up: who calls it and under which conditions, and what
//! it does, step by step, unfolded in place. A field's or a variable's: its life.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_view::{input::KeyEvent, keyboard::KeyCode, Editor};

use super::page::Page;
use super::said::{cut, width, Ink};
use super::{Codex, KeyResult};
use crate::codex::session::Session;
use crate::steps::ask::{self, is_test, Answer, Place, Post, Said, Target, User};
use crate::steps::read::{way, Does, File, Func, Must};
use crate::steps::story::{self, World};

struct Frame {
    id: usize,
    of: Target,
    named: bool,
    asked: bool,
    answers: HashMap<usize, Answer>,
    opened: HashSet<(usize, usize)>,
    fresh: bool,
    /// By where the call's name is: the frames opened there.
    calls: HashMap<usize, Vec<usize>>,
    /// The calls that say which functions they may lead to.
    several: HashSet<usize>,
}

#[derive(Clone, PartialEq)]
enum Act {
    None,
    Skip,
    Fold(usize, (usize, usize), bool),
    Call(usize, usize),
    /// One of those that a call may lead to.
    Into(usize, usize, usize),
    Callers,
    Caller(usize),
    Group(Does, bool),
    Place(usize),
    On(usize),
    /// A part of a type's life, how much of it is open: nothing, the first few, all.
    Part(Part, u8),
    Line(usize),
    /// A step that has to do with a field: to its life.
    Field(Arc<Path>, usize),
}

#[derive(Clone)]
struct Row {
    depth: usize,
    bits: Vec<(String, Ink)>,
    file: Arc<File>,
    line: usize,
    at: usize,
    frame: usize,
    act: Act,
    note: String,
}

enum What {
    Function,
    Life { file: Arc<File>, at: usize, places: Option<Vec<Place>>, sure: bool, shut: HashSet<Does> },
    Kind(Box<Kind>),
}

struct View {
    id: usize,
    /// A key was pressed here.
    touched: bool,
    name: String,
    what: What,
    frames: Vec<Frame>,
    users: Option<Vec<User>>,
    /// Told by a server, not only by the name.
    /// whether a server said who calls it
    sure: bool,
    /// whether it was asked for by its name, which answers at once
    named: bool,
    asked: bool,
    callers: bool,
    rows: Vec<Row>,
    row: usize,
    top: usize,
    dirty: bool,
    kinds: Arc<std::sync::OnceLock<Kinds>>,
    typed: bool,
    laid: usize,
    /// The line it was come to for.
    come: Option<usize>,
    /// Come with `u` (the callers) or `d` (the first call into the repository).
    key: Option<char>,
}

/// What the Index's focus is: a function, or something with a value.
pub struct Wanted {
    pub node: NodeId,
    pub path: PathBuf,
    pub from: usize,
    pub to: usize,
    pub name: String,
    pub function: bool,
    pub kind: bool,
    pub come: Option<usize>,
    pub column: usize,
}

#[derive(Default)]
pub struct Grown {
    node: Option<(NodeId, usize)>,
    trail: Vec<View>,
    /// The field that was looked for, in the type that is come to.
    pub field: Option<usize>,
    view: Option<View>,
    post: Post,
    world: Arc<OnceLock<World>>,
    kinds: Arc<OnceLock<Kinds>>,
    loader: Option<Arc<vortex_core::syntax::Loader>>,
    reading: bool,
    /// The repository's code files.
    files: Vec<PathBuf>,
    root: PathBuf,
    next: usize,
    pub page: Option<Page>,
    /// Where it begins: what is left of it is the Index's.
    pub left: usize,
    pub start: Option<char>,
    /// There is no such function here.
    pub missed: bool,
    height: usize,
    down: isize,
    of: Option<(usize, usize)>,
}

fn group(does: Does) -> &'static str {
    match does {
        Does::Declares => "Declared",
        Does::Born => "Made with it",
        Does::Set => "Set",
        Does::Changes => "Changed",
        Does::MayChange => "Called on it, or handed out (may change it)",
        Does::Decides => "Decides",
        Does::Reads => "Read",
        Does::Told => "Its outside name, in text",
    }
}

fn ink(ink: story::Ink) -> Ink {
    match ink {
        story::Ink::Text => Ink::Text,
        story::Ink::Here => Ink::Here,
        story::Ink::Word => Ink::Word,
        story::Ink::Out => Ink::Out,
        story::Ink::Dim | story::Ink::Said => Ink::Dim,
    }
}

fn musts(func: Option<&Arc<crate::steps::read::Func>>, at: usize) -> Vec<Must> {
    let mut out = Vec::new();
    if let Some(func) = func {
        way(&func.steps, at, &mut out, &mut 0);
    }
    out
}

/// The conditions in one row: those that hold, the nearest last; what was only passed is counted
/// (beside the code stand all of them).
fn brief(musts: &[Must], room: usize) -> String {
    let (past, held): (Vec<_>, Vec<_>) = musts.iter().partition(|must| must.word == "not");
    let count = match past.len() {
        0 => String::new(),
        1 => "unless 1 check left before".to_string(),
        n => format!("after {n} checks that could leave"),
    };
    if held.is_empty() {
        return match &past[..] {
            [] => "always".into(),
            [one] if width(&one.text) + 4 <= room => format!("not {}", one.text),
            _ => count,
        };
    }
    let mut out = count.clone();
    for (at, must) in held.iter().enumerate().rev() {
        let one = format!("{} {}", must.word, must.text);
        let next = if out == count { [one.as_str(), &count].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(" · ") } else { format!("{one}, {out}") };
        if width(&next) + if at > 0 { 3 } else { 0 } > room {
            return match out == count {
                true => cut(&one, room),
                false => format!("…, {out}"),
            };
        }
        out = next;
    }
    out
}

mod kind;
use kind::Kind;
use crate::steps::read::kinds::{self, Kinds, Part};

impl View {
    fn new(id: usize, name: String, what: What) -> View {
        View { id, touched: false, name, what, frames: Vec::new(), users: None, sure: false, named: false, asked: false, callers: false, rows: Vec::new(), row: 0, top: 0, dirty: true, kinds: Arc::default(), typed: false, laid: 0, come: None, key: None }
    }

    fn lay(&mut self, wide: usize, high: usize, world: &World, short: &dyn Fn(&Path) -> String) {
        if !self.dirty && self.laid == wide {
            return;
        }
        let was = self.rows.get(self.row).cloned();
        self.rows.clear();
        (self.dirty, self.laid) = (false, wide);
        match &self.what {
            What::Function => {
                self.lay_callers(wide, short);
                let head = self.rows[0].clone();
                self.rows.push(Row { bits: vec![("What it does".into(), Ink::Heading)], act: Act::Skip, note: String::new(), ..head });
                self.lay_frame(0, 0, wide, high.saturating_sub(4), world, short);
            }
            What::Life { .. } => self.lay_life(wide, short),
            What::Kind(_) => self.lay_kind(wide),
        }
        let first = self.rows.iter().position(|row| row.frame == 0 && !matches!(row.act, Act::Skip | Act::Callers | Act::Caller(_))).unwrap_or(0);
        if let Some(line) = self.come.take() {
            // the innermost row that says the line; opened down to it
            let near = self.rows.iter().enumerate().filter(|(_, row)| !matches!(row.act, Act::Skip | Act::Callers | Act::Caller(_)) && row.line <= line).map(|(at, _)| at).next_back();
            self.row = near.unwrap_or(first);
            if let Some(Act::Fold(frame, key, false)) = self.rows.get(self.row).map(|row| row.act.clone()) {
                if self.rows.get(self.row + 1).is_none_or(|next| next.line > line) && self.rows[self.row].line < line {
                    self.frames[frame].opened.insert(key);
                    (self.dirty, self.come) = (true, Some(line));
                }
            }
            return;
        }
        match self.key {
            Some('u') if self.users.is_some() => {
                self.key = None;
                self.row = 0;
                if self.rows.get(1).is_some_and(|row| matches!(row.act, Act::Caller(_))) {
                    self.row = 1;
                }
                return;
            }
            Some('d') => {
                if let Some(at) = self.rows.iter().position(|row| matches!(row.act, Act::Call(..))) {
                    (self.key, self.row) = (None, at);
                    return;
                }
            }
            Some('z') => self.key = None,
            _ => {}
        }
        // where it was
        self.row = match was {
            None => first,
            Some(was) => {
                let same = |row: &Row| row.frame == was.frame && row.at == was.at && std::mem::discriminant(&row.act) == std::mem::discriminant(&was.act);
                self.rows.iter().position(|row| same(row) && row.line == was.line && row.depth == was.depth)
                    .or_else(|| self.rows.iter().position(same))
                    .or_else(|| self.rows.iter().position(|row| row.frame == was.frame && row.at == was.at && row.act != Act::Skip))
                    .unwrap_or(self.row.min(self.rows.len().saturating_sub(1)))
            }
        };
    }

    /// The first call that `row` says, whose place is known.
    fn called_in(&self, row: &Row) -> Option<usize> {
        let frame = self.frames.get(row.frame)?;
        let line = frame.of.0.text[row.at..].find('\n').map_or(usize::MAX, |to| row.at + to);
        let end = self.rows.iter().filter(|other| other.frame == row.frame && other.at > row.at).map(|other| other.at).min().unwrap_or(line);
        let known = |answer: &Answer| matches!(answer, Answer::Body(_) | Answer::Named(_));
        frame.answers.iter().filter(|(at, answer)| (row.at..end.max(line)).contains(*at) && known(answer)).map(|(at, _)| *at).min()
    }

    fn lay_callers(&mut self, wide: usize, short: &dyn Fn(&Path) -> String) {
        let (file, func) = self.frames[0].of.clone();
        let row = |bits, act, note| Row { depth: 0, bits, file: file.clone(), line: func.line, at: func.name_at, frame: 0, act, note };
        let Some(users) = &self.users else {
            self.rows.push(row(vec![("Who calls it: looking…".into(), Ink::Dim)], Act::Callers, String::new()));
            return;
        };
        // a function once for each way that it takes there
        let mut names: Vec<&str> = Vec::new();
        for user in users.iter().filter(|user| !is_test(&user.file.path)) {
            let name = user.func.as_ref().map_or("(no function)", |func| func.name.as_str());
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let tests = users.iter().filter(|user| is_test(&user.file.path)).count();
        let count = users.len() - tests;
        let place = |n: usize| if n == 1 { "1 place".to_string() } else { format!("{n} places") };
        let word = match (self.sure, count) {
            (_, 0) => "Called by nobody here".to_string(),
            (true, _) => format!("Called at {}", place(count)),
            (false, _) => format!("By its name, called at {}", place(count)),
        };
        let more = if tests > 0 { format!("+{tests} in tests") } else { String::new() };
        let list = if count == 0 || self.callers { String::new() } else { format!(": {}", names.join(", ")) };
        let room = wide.saturating_sub(width(&word) + width(&more) + 1);
        self.rows.push(row(vec![(word, Ink::Heading), (cut(&list, room), Ink::Text)], Act::Callers, more));
        if !self.callers {
            return;
        }
        let long = users.iter().filter_map(|user| user.func.as_ref()).map(|func| width(&func.name)).max().unwrap_or(8).clamp(8, 24.min(wide * 2 / 5));
        for (at, user) in users.iter().enumerate() {
            let mut name = user.func.as_ref().map_or_else(|| user.file.path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned()), |func| func.name.clone());
            let same = |other: usize| users.get(other).is_some_and(|other| other.func.as_ref().map(|func| &func.name) == user.func.as_ref().map(|func| &func.name));
            if same(at + 1) || at > 0 && same(at - 1) {
                name = format!("{}:{}", cut(&name, long.saturating_sub(5)), user.line + 1);
            }
            let ways = musts(user.func.as_ref(), user.at);
            let when = if user.called { brief(&ways, wide.saturating_sub(long + 2)) } else { "handed on, not called here".into() };
            let test = if is_test(&user.file.path) { Ink::Dim } else { Ink::Name };
            let _ = short;
            self.rows.push(Row {
                depth: 0,
                bits: vec![(format!("{:<long$}  ", cut(&name, long)), test), (when, Ink::Dim)],
                file: user.file.clone(), line: user.line, at: user.at, frame: usize::MAX, act: Act::Caller(at), note: String::new(),
            });
        }
    }

    fn lay_frame(&mut self, index: usize, depth: usize, wide: usize, high: usize, world: &World, short: &dyn Fn(&Path) -> String) {
        let frame = &mut self.frames[index];
        let (file, func) = frame.of.clone();
        let high = if self.key == Some('z') { 10_000 } else { high.max(8) };
        let fresh = std::mem::take(&mut frame.fresh).then_some(if index == 0 { high } else { 12 });
        let told = story::folded(&file, &func, world, wide.saturating_sub(depth * 2).max(20), &mut frame.opened, fresh);
        if told.is_empty() {
            self.rows.push(Row { depth, bits: vec![("(nothing is written in it)".into(), Ink::Dim)], file, line: func.line, at: func.name_at, frame: index, act: Act::None, note: String::new() });
            return;
        }
        for row in told {
            let mut note = String::new();
            let act = match row.key {
                Some(key) => Act::Fold(index, key, row.open),
                None if row.name_at > 0 => match self.frames[index].answers.get(&row.name_at) {
                    Some(Answer::Body(_) | Answer::Named(_)) => Act::Call(index, row.name_at),
                    Some(Answer::Several(list)) => {
                        note = format!("one of {}", list.len());
                        Act::Call(index, row.name_at)
                    }
                    Some(Answer::Outside(name)) => {
                        note = name.clone();
                        Act::None
                    }
                    _ => Act::None,
                },
                None => self.field_in(&file, &func, row.at).unwrap_or(Act::None),
            };
            if row.passed > 0 && note.is_empty() {
                note = format!("·{}", row.passed);
            }
            let line = row.line;
            self.rows.push(Row { depth: depth + row.depth, bits: row.bits.into_iter().map(|(text, it)| (text, ink(it))).collect(), file: file.clone(), line, at: row.at, frame: index, act: act.clone(), note });
            let Act::Call(_, at) = act else { continue };
            for id in self.frames[index].calls.get(&at).cloned().unwrap_or_default() {
                self.lay_frame(id, depth + row.depth + 1, wide, high, world, short);
            }
            if self.frames[index].several.contains(&at) {
                if let Some(Answer::Several(list)) = self.frames[index].answers.get(&at) {
                    let rows: Vec<Row> = list.iter().enumerate().map(|(one, (to, of))| Row {
                        depth: depth + row.depth + 1, bits: vec![(of.name.clone(), Ink::Here), (format!("  {}:{}", short(&to.path), of.line + 1), Ink::Dim)],
                        file: to.clone(), line: of.line, at: of.name_at, frame: index, act: Act::Into(index, at, one), note: String::new(),
                    }).collect();
                    self.rows.extend(rows);
                }
            }
        }
    }

    /// The field that a step sets or reads, where it's known whose: of the function's own type, or the only one of its name.
    fn field_in(&self, file: &Arc<File>, func: &Func, at: usize) -> Option<Act> {
        let kinds = self.kinds.get()?;
        let part = |c: char| c.is_alphanumeric() || c == '_';
        let text = file.text.get(at..)?.lines().next()?;
        let own = file.owner(func.name_at);
        text.match_indices('.').find_map(|(dot, _)| {
            let name: String = text[dot + 1..].chars().take_while(|c| part(*c)).collect();
            if name.is_empty() || text[dot + 1 + name.len()..].starts_with(['(', '.', '?']) {
                return None;
            }
            let all: Vec<_> = kinds.fields.get(&name)?.iter().filter(|one| !one.3).collect();
            let mine: Vec<_> = all.iter().filter(|one| own.as_ref() == Some(&one.1)).collect();
            match (mine.as_slice(), all.as_slice()) {
                ([one], _) => Some(Act::Field(one.0.clone(), one.2)),
                ([], [one]) => Some(Act::Field(one.0.clone(), one.2)),
                _ => None,
            }
        })
    }

    fn lay_life(&mut self, wide: usize, short: &dyn Fn(&Path) -> String) {
        let What::Life { file, at, places, sure, shut } = &self.what else { return };
        let row = |bits, act, note| Row { depth: 0, bits, file: file.clone(), line: file.position(*at).0 as usize, at: *at, frame: 0, act, note };
        // (as it is declared: a tag, an attribute or a type may say who else fills it)
        let said = file.lines.get(file.position(*at).0 as usize).map_or("", |line| line.trim());
        self.rows.push(row(vec![(cut(said, 2 * wide), Ink::Dim)], Act::None, String::new()));
        let Some(places) = places else {
            self.rows.push(row(vec![("What happens to it: looking…".into(), Ink::Dim)], Act::None, String::new()));
            return;
        };
        if places.is_empty() {
            self.rows.push(row(vec![("It is named nowhere else".into(), Ink::Dim)], Act::None, String::new()));
        }
        if !sure {
            self.rows.push(row(vec![("Where its name is written: others may have the same".into(), Ink::Dim)], Act::None, String::new()));
        }
        for does in [Does::Declares, Does::Born, Does::Set, Does::Changes, Does::MayChange, Does::Decides, Does::Reads, Does::Told] {
            let mut of: Vec<(usize, &Place)> = places.iter().enumerate().filter(|(_, place)| place.used.does == does).collect();
            if of.is_empty() {
                continue;
            }
            of.sort_by_key(|(_, place)| is_test(&place.file.path));
            let open = !shut.contains(&does);
            let tests = of.iter().filter(|(_, place)| is_test(&place.file.path)).count();
            let mut head = row(vec![(format!("{}  ", group(does)), Ink::Heading), (format!("{}", of.len()), Ink::Dim)], Act::Group(does, open), if tests > 0 { format!("{tests} in tests") } else { String::new() });
            head.frame = 1 + does as usize;
            self.rows.push(head);
            if !open {
                continue;
            }
            for (index, place) in of {
                let name = place.func.as_ref().map_or_else(|| short(&place.file.path).rsplit('/').next().unwrap_or_default().to_string(), |func| func.name.clone());
                let test = if is_test(&place.file.path) { Ink::Dim } else { Ink::Name };
                let ways = musts(place.func.as_ref(), place.at);
                let when = if does == Does::Decides || ways.is_empty() { String::new() } else { format!("  {}", brief(&ways, wide / 2)) };
                let what = match &place.used.on {
                    Some((on, None)) => on.clone(),
                    _ if place.used.value.is_empty() && matches!(does, Does::Reads | Does::MayChange) => cut(place.file.lines.get(place.line).map_or("", |line| line.trim()), 60),
                    _ => place.used.value.clone(),
                };
                let name = format!("{}  ", cut(&name, wide * 2 / 5));
                let room = wide.saturating_sub(width(&name) + 2);
                let when = if width(&what) + width(&when) > room { cut(&when, room.saturating_sub(width(&what)).max(room / 3)) } else { when };
                let what = cut(&what, room.saturating_sub(width(&when)));
                self.rows.push(Row { depth: 1, bits: vec![(name, test), (what, Ink::Text), (when, Ink::Dim)], file: place.file.clone(), line: place.line, at: place.at, frame: usize::MAX, act: Act::Place(index), note: String::new() });
                if let Some((on, Some(_))) = &place.used.on {
                    self.rows.push(Row { depth: 2, bits: vec![(cut(on, wide.saturating_sub(6)), Ink::Here)], file: place.file.clone(), line: place.line, at: place.at, frame: usize::MAX - 1, act: Act::On(index), note: String::new() });
                }
            }
        }
    }

    fn step(&mut self, by: isize) {
        let last = self.rows.len().saturating_sub(1);
        let mut at = self.row.saturating_add_signed(by).min(last);
        while self.rows.get(at).is_some_and(|row| row.act == Act::Skip) {
            at = if by < 0 { at.saturating_sub(1) } else { (at + 1).min(last) };
        }
        self.row = at;
    }
}

impl Grown {
    fn frame(&mut self, of: Target) -> Frame {
        self.next += 1;
        Frame { id: self.next, of, asked: false, named: false, answers: HashMap::new(), opened: HashSet::new(), fresh: true, calls: HashMap::new(), several: HashSet::new() }
    }

    fn function(&mut self, of: Target, come: Option<usize>, key: Option<char>) -> View {
        let frame = self.frame(of);
        self.next += 1;
        let mut view = View::new(self.next, frame.of.1.name.clone(), What::Function);
        (view.come, view.key, view.callers) = (come, key, key == Some('u'));
        view.frames.push(frame);
        view
    }

    fn life(&mut self, file: Arc<File>, at: usize) -> View {
        self.next += 1;
        let part = |c: char| c.is_alphanumeric() || c == '_';
        let name: String = file.text[at..].chars().take_while(|c| part(*c)).collect();
        View::new(self.next, name, What::Life { file, at, places: None, sure: false, shut: HashSet::new() })
    }

    fn read_all(&mut self, model: &Model, editor: &Editor) {
        if self.files.is_empty() {
            self.root = model.root.clone();
            self.files = model.files().filter(|&id| matches!(model.node(id).kind, NodeKind::File { code: true, .. })).map(|id| model.root.join(model.path(id))).collect();
        }
        if !self.reading {
            self.loader = Some(editor.syn_loader.load_full());
            // (rough: every file is read once, to know which names are common)
            self.reading = true;
            let (files, loader, world, types) = (self.files.clone(), editor.syn_loader.load_full(), self.world.clone(), self.kinds.clone());
            std::thread::spawn(move || {
                let (mut counts, mut defined, mut functions, mut kinds) = (HashMap::new(), HashSet::new(), 0, Kinds::default());
                for path in files {
                    if let Some(file) = File::read(&loader, &path) {
                        kinds.add(&file);
                        functions += World::add(&mut counts, &mut defined, &file);
                    }
                }
                let _ = types.set(kinds);

                let _ = world.set(World::new(counts, defined, functions));
                vortex_event::request_redraw();
            });
        }
    }

    /// The focus's page, if it has one.
    pub fn read(&mut self, session: &Session, editor: &Editor, wanted: Option<Wanted>) {
        self.page = None;
        if let Some(model) = &session.model {
            self.read_all(model, editor);
        }
        let Some(wanted) = wanted else {
            (self.node, self.view) = (None, None);
            self.trail.clear();
            return;
        };
        let of = Some((wanted.node, if wanted.name.is_empty() { wanted.from } else { usize::MAX }));
        if self.node == of && self.field.is_none() {
            return;
        }
        self.node = of;
        self.trail.clear();
        self.view = None;
        self.missed = true;
        let key = self.start.take();
        let Some(file) = File::read(&editor.syn_loader.load(), &wanted.path).map(Arc::new) else { return };
        // a type, or one whose name the cursor of the editor is on
        if !wanted.function || wanted.name.is_empty() {
            let mut defs = file.defs();
            defs.retain(|def| wanted.name.is_empty() && def.line == wanted.from || (wanted.from..=wanted.to).contains(&def.line) && def.name == wanted.name);
            if let Some(def) = (!defs.is_empty()).then(|| defs.swap_remove(0)) {
                self.missed = false;
                self.view = Some(self.kind(file.clone(), def, key));
                if let Some(at) = self.field.take() {
                    let next = self.life(file.clone(), at);
                    self.go(next);
                }
            }
            if self.view.is_some() || wanted.kind {
                return;
            }
        }
        if wanted.function {
            let func = file.funcs.iter().filter(|func| (wanted.from..=wanted.to).contains(&func.line)).find(|func| func.name == wanted.name)
                .or_else(|| file.funcs.iter().find(|func| (wanted.from..=wanted.to).contains(&func.line)))
                .or_else(|| file.funcs.iter().filter(|func| wanted.name.is_empty() && func.line <= wanted.from && wanted.from <= func.last).max_by_key(|func| func.line)).cloned();
            if let Some(func) = func {
                self.missed = false;
                self.view = Some(self.function((file, func), wanted.come, key));
            } else if wanted.name.is_empty() {
                // on a field, or a variable of the module: its life
                let line = file.lines.get(wanted.from).cloned().unwrap_or_default();
                let part = |c: char| c.is_alphanumeric() || c == '_';
                let here = file.byte(wanted.from, wanted.column).min(file.text.len());
                if line.trim_end().ends_with(['{', ':']) || !file.text[here..].starts_with(|c: char| c.is_alphabetic() || c == '_') {
                    return;
                }
                let at = here - file.text[..here].chars().rev().take_while(|c| part(*c)).map(char::len_utf8).sum::<usize>();
                if file.used(at).is_some() {
                    self.missed = false;
                    self.view = Some(self.life(file, at));
                }
            }
        } else {
            let part = |c: char| c.is_alphanumeric() || c == '_';
            let start = file.byte(wanted.from, 0);
            let at = file.text[start..].match_indices(wanted.name.as_str()).map(|(at, _)| start + at)
                .find(|&at| !file.text[..at].chars().next_back().is_some_and(part) && !file.text[at + wanted.name.len()..].chars().next().is_some_and(part));
            if let Some(at) = at.filter(|&at| file.position(at).0 as usize <= wanted.to + 1) {
                self.view = Some(self.life(file, at));
            }
        }
    }

    pub fn kinds(&self) -> Option<&Kinds> {
        self.kinds.get()
    }

    pub fn is_on(&self) -> bool {
        self.view.is_some()
    }

    fn take(&mut self) {
        let said = self.post.lock().map(|mut post| std::mem::take(&mut *post)).unwrap_or_default();
        for one in said {
            for view in self.trail.iter_mut().chain(&mut self.view) {
                match &one {
                    Said::Call(id, at, answer) => {
                        if let Some(frame) = view.frames.iter_mut().find(|frame| frame.id == *id) {
                            // (a name in the same folder says at once where it likely goes; the server knows better, once it knows)
                            let had = frame.answers.get(at);
                            let worse = match answer {
                                Answer::Nobody => had.is_some(),
                                Answer::Named(_) => had.is_some_and(|had| !matches!(had, Answer::Nobody)),
                                _ => false,
                            };
                            if worse {
                                continue;
                            }
                            frame.answers.insert(*at, answer.clone());
                            view.dirty = true;
                        }
                    }
                    // (a server that is still reading the project knows nobody: then by the name)
                    Said::Users(id, users, told) if *id == view.id => {
                        // (a server that finds nobody may not have read everything: what the names say stays)
                        let worse = if *told { users.is_empty() && view.users.as_ref().is_some_and(|had| !had.is_empty()) } else { view.sure && view.users.as_ref().is_some_and(|had| !had.is_empty()) };
                        if !worse {
                            (view.users, view.sure) = (Some(users.clone()), *told);
                            view.dirty = true;
                        }
                    }
                    Said::Life(id, places, told) if *id == view.id => {
                        if let What::Life { places: had, sure, shut, .. } = &mut view.what {
                            // what only the text says is kept with what the server knows
                            let texts = |of: &[Place]| of.iter().filter(|place| place.used.does == Does::Told).cloned().collect::<Vec<_>>();
                            if !*told && *sure && had.as_ref().is_some_and(|had| had.len() > 1) {
                                if let Some(had) = had.as_mut().filter(|had| texts(had).is_empty()) {
                                    had.extend(texts(places));
                                    view.dirty = true;
                                }
                                continue;
                            }
                            let mut places = places.clone();
                            if *told {
                                places.extend(texts(had.as_deref().unwrap_or_default()));
                            }
                            if *told && places.len() < 2 && had.as_ref().is_some_and(|had| had.len() > 1) {
                                continue;
                            }
                            // the reads are many, and seldom what one came for
                            if places.iter().filter(|place| place.used.does == Does::Reads).count() > 12 {
                                shut.insert(Does::Reads);
                            }
                            (*had, *sure) = (Some(places), *told);
                        }
                        view.dirty = true;
                    }
                    Said::Kind(id, life, done, told) if *id == view.id => {
                        if let What::Kind(kind) = &mut view.what {
                            if (*told || !kind.told) && !life.lines.is_empty() {
                                (kind.life, kind.told) = (life.clone(), *told);
                            }
                            kind.done |= *done;
                        }
                        view.dirty = true;
                    }
                    _ => {}
                }
            }
        }
    }

    fn client(editor: &mut Editor, path: &Path) -> Result<Arc<vortex_lsp::Client>, bool> {
        if editor.document_by_path(path).is_none() {
            // (rough: the file becomes a buffer, for its server)
            let _ = editor.open(path, vortex_view::editor::Action::Load);
        }
        let id = editor.document_by_path(path).and_then(|doc| doc.language_servers().next().map(|server| server.id()));
        if let Some(client) = id.and_then(|id| editor.language_servers.get_by_id(id)) {
            return Ok(client.clone());
        }
        // whether one may still come
        let off = !editor.config().lsp.enable || editor.document_by_path(path).is_none_or(|doc| doc.language_config().is_none_or(|config| config.language_servers.is_empty()));
        Err(!off)
    }

    fn ask(&mut self, editor: &mut Editor) {
        let (root, post, files) = (self.root.clone(), self.post.clone(), self.files.clone());
        let loader = editor.syn_loader.load_full();
        let Some(view) = &mut self.view else { return };
        for frame in view.frames.iter_mut().filter(|frame| !frame.asked) {
            if !std::mem::replace(&mut frame.named, true) {
                ask::by_name(loader.clone(), frame.id, frame.of.clone(), post.clone());
            }
            match Self::client(editor, &frame.of.0.path) {
                Ok(client) => {
                    tokio::spawn(ask::lead(client, loader.clone(), root.clone(), frame.id, frame.of.clone(), post.clone()));
                }
                Err(true) => continue,
                Err(false) => {}
            }
            frame.asked = true;
        }
        if view.asked {
            return;
        }
        let (file, at) = match &view.what {
            What::Function => (view.frames[0].of.0.clone(), view.frames[0].of.1.name_at),
            What::Life { file, at, .. } => (file.clone(), *at),
            What::Kind(kind) => (kind.file.clone(), kind.def.at),
        };
        if let What::Kind(kind) = &mut view.what {
            // (rough: the types of the repository are read first; what is in it is known)
            if self.kinds.get().is_none() {
                if kind.life.lines.is_empty() {
                    kind.life = kinds::only_has(&kind.file, &kind.def);
                    view.dirty = true;
                }
                return;
            }
            if !std::mem::replace(&mut view.named, true) {
                ask::kind_written(loader.clone(), view.id, files.clone(), (kind.file.clone(), kind.def.clone()), self.kinds.clone(), false, post.clone());
            }
            let of = (kind.file.clone(), kind.def.clone());
            match Self::client(editor, &file.path) {
                Ok(client) => {
                    tokio::spawn(ask::kind(client, loader, root, view.id, of, self.kinds.clone(), post));
                }
                Err(true) => {
                    tokio::spawn(async {
                        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                        vortex_event::request_redraw();
                    });
                    return;
                }
                Err(false) => ask::kind_written(loader, view.id, files, of, self.kinds.clone(), true, post),
            }
            view.asked = true;
            return;
        }
        let field = matches!(view.what, What::Life { .. });
        // what the names tell at once, then what the server knows
        if !files.is_empty() && !std::mem::replace(&mut view.named, true) {
            ask::written(loader.clone(), view.id, files, view.name.clone(), (file.path.clone(), at), field, post.clone());
        }
        match Self::client(editor, &file.path) {
            Ok(client) if field => {
                tokio::spawn(ask::life(client, loader, root, view.id, file, at, post));
            }
            Ok(client) => {
                tokio::spawn(ask::users(client, loader, root, view.id, view.frames[0].of.clone(), post));
            }
            Err(true) => {
                tokio::spawn(async {
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    vortex_event::request_redraw();
                });
                return;
            }
            Err(false) if !view.named => return,
            Err(false) => {}
        }
        view.asked = true;
    }

    fn go(&mut self, view: View) {
        self.trail.extend(self.view.replace(view));
    }

    /// `l`. Returns whether it did something.
    fn open(&mut self) {
        let Some(view) = &mut self.view else { return };
        let Some(row) = view.rows.get(view.row).cloned() else { return };
        view.dirty = true;
        match row.act {
            Act::Fold(_, _, true) => view.step(1),
            Act::Fold(frame, key, false) => {
                view.frames[frame].opened.insert(key);
            }
            Act::Call(index, at) => {
                if view.frames[index].calls.contains_key(&at) || view.frames[index].several.contains(&at) {
                    view.step(1);
                    return;
                }
                let to = match view.frames[index].answers.get(&at) {
                    Some(Answer::Body(to) | Answer::Named(to)) => Some(to.clone()),
                    Some(Answer::Several(list)) if list.len() == 1 => list.first().cloned(),
                    Some(Answer::Several(_)) => {
                        view.frames[index].several.insert(at);
                        None
                    }
                    _ => None,
                };
                if let Some(to) = to {
                    let frame = self.frame(to);
                    if let Some(view) = &mut self.view {
                        view.frames.push(frame);
                        let id = view.frames.len() - 1;
                        view.frames[index].calls.insert(at, vec![id]);
                    }
                }
            }
            Act::Into(..) | Act::Caller(_) | Act::Place(_) => self.into(&row),
            Act::Callers => {
                if view.callers {
                    view.step(1);
                }
                view.callers = true;
            }
            Act::Group(does, open) => {
                if let (false, What::Life { shut, .. }) = (open, &mut view.what) {
                    shut.remove(&does);
                } else {
                    view.step(1);
                }
            }
            Act::On(place) => {
                let What::Life { places: Some(places), .. } = &view.what else { return };
                let Some(place) = places.get(place).cloned() else { return };
                if let Some((_, Some(at))) = place.used.on {
                    let next = self.life(place.file, at);
                    self.go(next);
                }
            }
            Act::Part(part, open) => {
                if let What::Kind(kind) = &mut view.what {
                    match open {
                        0 | 1 if kind.open(part) != 2 => drop(kind.opened.insert(part, open + 1)),
                        _ => view.step(1),
                    }
                }
            }
            Act::Line(at) => self.into_line(at, false),
            Act::Field(path, at) => {
                if let Some(file) = self.loader.clone().and_then(|loader| File::read(&loader, &path)) {
                    let next = self.life(Arc::new(file), at);
                    self.go(next);
                }
            }
            Act::None | Act::Skip => {}
        }
    }

    /// Into the function that the row names, at its line.
    fn into(&mut self, row: &Row) {
        let Some(view) = &self.view else { return };
        let target = match row.act {
            Act::Caller(at) => view.users.as_ref().and_then(|users| users.get(at)).and_then(|user| Some((user.file.clone(), user.func.clone()?, Some(user.line)))),
            Act::Place(at) => match &view.what {
                What::Life { places: Some(places), .. } => places.get(at).and_then(|place| Some((place.file.clone(), place.func.clone()?, Some(place.line)))),
                _ => None,
            },
            Act::Call(frame, at) => match view.frames[frame].answers.get(&at) {
                Some(Answer::Body(to) | Answer::Named(to)) => Some((to.0.clone(), to.1.clone(), None)),
                Some(Answer::Several(list)) => list.first().map(|to| (to.0.clone(), to.1.clone(), None)),
                _ => None,
            },
            Act::Into(frame, at, one) => match view.frames[frame].answers.get(&at) {
                Some(Answer::Several(list)) => list.get(one).map(|to| (to.0.clone(), to.1.clone(), None)),
                _ => None,
            },
            _ => None,
        };
        if let Some((file, func, line)) = target {
            let next = self.function((file, func), line, None);
            self.go(next);
        }
    }

    /// `h`: shuts what is open here, else goes to the row around, else back. False at the top.
    fn shut(&mut self) -> bool {
        let Some(view) = &mut self.view else { return false };
        let Some(row) = view.rows.get(view.row).cloned() else { return self.back() };
        view.dirty = true;
        match row.act {
            Act::Fold(frame, key, true) => {
                view.frames[frame].opened.remove(&key);
                return true;
            }
            Act::Call(frame, at) if view.frames[frame].calls.remove(&at).is_some() || view.frames[frame].several.remove(&at) => return true,
            Act::Callers if view.callers => {
                view.callers = false;
                return true;
            }
            Act::Caller(_) => {
                view.row = 0;
                return true;
            }
            Act::Part(part, open @ 1..) => {
                if let What::Kind(kind) = &mut view.what {
                    kind.opened.insert(part, open - 1);
                }
                return true;
            }
            Act::Group(does, true) => {
                if let What::Life { shut, .. } = &mut view.what {
                    shut.insert(does);
                }
                return true;
            }
            _ => {}
        }
        // (in a life, back at once: its rows aren't one inside the other)
        if row.depth > 0 && matches!(view.what, What::Function) {
            if let Some(up) = view.rows[..view.row].iter().rposition(|it| it.depth < row.depth && it.act != Act::Skip) {
                view.row = up;
                return true;
            }
        }
        self.back()
    }

    fn back(&mut self) -> bool {
        match self.trail.pop() {
            Some(view) => {
                self.view = Some(view);
                true
            }
            None => false,
        }
    }
}

impl Codex {
    /// What the focus is, for its page.
    pub(super) fn wanted(&self, model: &Model) -> Option<Wanted> {
        let node = Self::alive(model, self.place.focus);
        if let Some((file, line, come)) = self.list.deep.filter(|(file, ..)| *file == node || model.file_of(node) == Some(*file)) {
            return Some(Wanted { node, path: model.root.join(model.path(file)), from: line, to: line, name: String::new(), function: true, kind: false, come, column: self.list.column });
        }
        let of = model.node(node);
        let (callable, kind) = match of.kind {
            NodeKind::Member { callable } => (callable, false),
            NodeKind::Type => (false, true),
            _ => return None,
        };
        let span = of.span?;
        let name = of.name.split('(').next().unwrap_or(&of.name);
        let name = name.rsplit(['.', ':', ' ']).next().unwrap_or(name).to_string();
        Some(Wanted { node, path: model.root.join(model.path(node)), from: span.start.0 as usize, to: span.end.0 as usize, name, function: callable, kind, come: None, column: 0 })
    }

    pub(super) fn update_grown(&mut self, editor: &mut Editor, all: usize, high: usize, x: usize) {
        self.grown.take();
        self.grown.ask(editor);
        let root = self.grown.root.clone();
        let short = |path: &Path| path.strip_prefix(&root).unwrap_or(path).display().to_string();
        let common = World::default();
        // the path to the left where there is room for the steps and 50 columns of code
        let wide = all >= 100;
        let left = if wide && all - x >= 130 { x } else { 0 };
        let list = if wide { ((all - left) * 19 / 40).min(80) } else { all };
        let body = if wide || high < 14 { high } else { high - 7 };
        let Grown { view, world, trail, kinds, .. } = &mut self.grown;
        let Some(view) = view else { return };
        let world = world.get().unwrap_or(&common);
        for _ in 0..12 {
            view.kinds = kinds.clone();
            // (what a step sets is known once the types are)
            view.dirty |= kinds.get().is_some() != view.typed;
            view.typed = kinds.get().is_some();
            view.lay(list - 6, body, world, &short);
            if !view.dirty {
                break;
            }
        }
        let rows = body - 1;
        view.top = view.top.min(view.row.saturating_sub(2)).max((view.row + 3).saturating_sub(rows)).min(view.rows.len().saturating_sub(rows));
        let mut page = Page::default();
        let title = match &view.what {
            What::Function => {
                let (file, func) = &view.frames[0].of;
                format!("{}:{}  {} lines{}", short(&file.path), func.line + 1, func.last - func.line + 1, if func.broken { ", not all of it readable" } else { "" })
            }
            What::Life { file, at, .. } => format!("{}:{}", short(&file.path), file.position(*at).0 + 1),
            What::Kind(kind) => format!("{}:{}", short(&kind.file.path), kind.def.line + 1),
        };
        let trail: Vec<&str> = trail.iter().map(|view| view.name.as_str()).collect();
        let head = if trail.is_empty() { String::new() } else { format!("{} › ", trail.join(" › ")) };
        let end = page.put(left + 1, 0, &head, list / 2, Ink::Dim);
        let title = if matches!(view.what, What::Kind(_)) && wide { String::new() } else { title };
        let end = page.put(end, 0, &view.name, list.saturating_sub(end - left), Ink::Name);
        page.put(end + 2, 0, &title, (left + list).saturating_sub(end + 3), Ink::Dim);
        for (y, (at, row)) in view.rows.iter().enumerate().skip(view.top).take(rows).enumerate() {
            let y = y + 1;
            if at == view.row {
                page.marks.push((left, y, list - 1, true));
            }
            let mark = match &row.act {
                Act::Fold(_, _, true) | Act::Group(_, true) | Act::Part(_, 1..) => "▾",
                Act::Fold(_, _, false) | Act::Group(_, false) | Act::Part(_, 0) => "▸",
                Act::Callers if view.users.as_ref().is_none_or(Vec::is_empty) => " ",
                Act::Callers => if view.callers { "▾" } else { "▸" },
                Act::Call(frame, at) => if view.frames[*frame].calls.contains_key(at) || view.frames[*frame].several.contains(at) { "▾" } else { "▸" },
                Act::Caller(at) if view.users.as_ref().is_some_and(|users| users[*at].func.is_none()) => " ",
                Act::Line(_) | Act::Field(..) | Act::Place(_) | Act::Caller(_) | Act::Into(..) | Act::On(_) => "›",
                Act::None | Act::Skip => " ",
            };
            let mut x = left + 1 + row.depth * 2;
            if row.act != Act::Skip {
                page.put(x, y, mark, 1, Ink::Key);
                x += 2;
            }
            let end = left + list - 2;
            let note = if width(&row.note) > 0 { width(&row.note) + 1 } else { 0 };
            for (text, ink) in &row.bits {
                if x >= end {
                    break;
                }
                x = page.put(x, y, text, end - x, *ink);
            }
            if x + note <= end {
                page.right(end, y, &row.note, Ink::Key);
            }
        }
        if view.rows.len() > view.top + rows {
            page.right(left + list - 2, body - 1, &format!(" {} more ", view.rows.len() - view.top - rows), Ink::Key);
        }
        // beside, or below: the text
        let Some(row) = view.rows.get(view.row).cloned() else {
            self.grown.page = Some(page);
            return;
        };
        let of = (view.id, view.row);
        let (from, mut y, end, right) = if wide { (left + list, 0, high, all - left - list) } else { (1, body, high, all - 1) };
        let func = row.file.around(row.at).cloned();
        let (first, last) = func.as_ref().map_or((0, row.file.lines.len()), |func| (func.line, func.last + 1));
        let ways = if matches!(row.act, Act::Caller(_) | Act::Place(_) | Act::Line(_)) { musts(func.as_ref(), row.at) } else { Vec::new() };
        let title = match func.as_ref().filter(|_| row.frame == usize::MAX) {
            Some(func) => format!("{}  {}:{}", func.name, short(&row.file.path), row.line + 1),
            None => format!("{}:{}", short(&row.file.path), row.line + 1),
        };
        page.put(from, y, &title, right, Ink::Dim);
        y += 1;
        for must in ways.iter().skip(ways.len().saturating_sub(if wide { 6 } else { 1 })) {
            let x = page.put(from + 1, y, &format!("{:<6}", must.word), right, Ink::Word);
            page.put(x, y, &must.text, right.saturating_sub(8), Ink::Text);
            y += 1;
        }
        let room = end.saturating_sub(y);
        if self.grown.of != Some(of) {
            (self.grown.of, self.grown.down) = (Some(of), 0);
        }
        self.grown.height = room;
        // (a long line takes several rows)
        let most = right.saturating_sub(5).max(8);
        let tall = |line: usize| row.file.lines.get(line).map_or(1, |text| width(&text.replace('\t', "    ")).div_ceil(most.saturating_sub(4).max(4)).clamp(1, 4));
        let above = |from: usize, room: usize| {
            let (mut at, mut took) = (from, 0);
            while at > first && took + tall(at - 1) <= room {
                at -= 1;
                took += tall(at);
            }
            at
        };
        let base = above(row.line.max(first), room / 3).min(above(last, room)) as isize;
        self.grown.down = self.grown.down.clamp(first as isize - base, above(last, room) as isize - base);
        let start = (base + self.grown.down) as usize;
        let code = self.inks.code(editor, &row.file.path, &row.file.lines, first, last);
        for line in start..last {
            if y >= end {
                break;
            }
            page.right(from + 4, y, &(line + 1).to_string(), Ink::Key);
            let took = code.get(line - first).map_or(1, |text| page.wrapped(from + 5, y, text, right.saturating_sub(5), (end - y).min(4)));
            if line == row.line {
                (0..took).for_each(|more| page.marks.push((from, y + more, right, false)));
            }
            y += took;
        }
        self.grown.left = left;
        self.grown.page = Some(page);
    }

    /// The keys of a function's or a field's page; `None` for those of the Index.
    pub(super) fn grown_key(&mut self, key: KeyEvent) -> Option<KeyResult> {
        let grown = &mut self.grown;
        if !grown.is_on() {
            // (nothing to unfold yet: no menu of the editor's instead)
            return (key.code == KeyCode::Char('z') && key.modifiers.is_empty()).then_some(KeyResult::Consumed);
        }
        let view = grown.view.as_mut()?;
        // (where one only looked, `h` goes back at once; it folds only what one is in the middle of)
        let looked = !view.touched;
        view.touched |= !matches!(key.code, KeyCode::Char('h') | KeyCode::Left);
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => view.step(1),
            KeyCode::Char('k') | KeyCode::Up => view.step(-1),
            KeyCode::Char('l') | KeyCode::Right => {
                let row = view.rows.get(view.row)?;
                if let Act::Caller(at) = row.act {
                    // (called where no function is: only the text is there)
                    if view.users.as_ref().and_then(|users| users.get(at)).is_some_and(|user| user.func.is_none()) {
                        return Some(KeyResult::Open(row.file.path.clone(), Some(row.line)));
                    }
                }
                grown.open()
            }
            KeyCode::Char('h') | KeyCode::Left if looked => return grown.back().then_some(KeyResult::Consumed),
            KeyCode::Char('h') | KeyCode::Left => return grown.shut().then_some(KeyResult::Consumed),
            KeyCode::Esc => return grown.back().then_some(KeyResult::Consumed),
            KeyCode::Enter => {
                let row = view.rows.get(view.row)?;
                return Some(KeyResult::Open(row.file.path.clone(), Some(row.line)));
            }
            KeyCode::Char('u') if matches!(view.what, What::Kind(_)) => {
                view.row = view.rows.iter().position(|row| matches!(row.act, Act::Part(Part::Kept, _))).map_or(view.row, |at| (at + 1).min(view.rows.len() - 1));
            }
            KeyCode::Char('d') if matches!(view.what, What::Kind(_)) => match view.rows.get(view.row).map(|row| row.act.clone()) {
                Some(Act::Line(at)) => grown.into_line(at, true),
                _ => {
                    if let (Some(at), What::Kind(kind)) = (view.rows.iter().position(|row| matches!(row.act, Act::Part(Part::Has, _))), &mut view.what) {
                        kind.opened.insert(Part::Has, 1);
                        (view.row, view.dirty) = (at, true);
                    }
                }
            },
            KeyCode::Char('u') => {
                view.callers = true;
                (view.key, view.dirty) = (Some('u'), true);
            }
            KeyCode::Char('d') => {
                let row = view.rows.get(view.row)?.clone();
                if matches!(row.act, Act::Call(..) | Act::Into(..)) {
                    grown.into(&row);
                } else if let Some(at) = view.called_in(&row) {
                    // (`which authorize(…)?`: what the row calls)
                    grown.into(&Row { act: Act::Call(row.frame, at), ..row });
                } else if let Some(at) = (view.row..view.rows.len()).chain(0..view.row).find(|&at| matches!(view.rows[at].act, Act::Call(..))) {
                    view.row = at;
                }
            }
            KeyCode::Tab => {
                let head = |row: &Row| matches!(row.act, Act::Group(..) | Act::Part(..) | Act::Callers);
                let after = |row: &Row| row.act == Act::Skip;
                let next = (view.row + 1..view.rows.len()).find_map(|at| if head(&view.rows[at]) { Some(at) } else if after(&view.rows[at]) { Some(at + 1) } else { None });
                view.row = next.unwrap_or(0);
            }
            KeyCode::Char('z') => {
                let any = view.rows.iter().any(|row| matches!(row.act, Act::Fold(_, _, false)));
                for index in 0..view.frames.len() {
                    view.frames[index].opened.clear();
                }
                if any {
                    // (every branch, by laying it out until none is shut)
                    view.frames[0].fresh = true;
                    view.laid = 0;
                    view.key = Some('z');
                }
                view.dirty = true;
            }
            _ => return None,
        }
        vortex_event::request_redraw();
        Some(KeyResult::Consumed)
    }

    pub(super) fn grown_command(&mut self, name: &str) -> bool {
        let half = (self.grown.height / 2).max(1);
        let Some(view) = &mut self.grown.view else { return false };
        match name {
            "goto_file_start" => view.row = 0,
            "goto_last_line" | "goto_file_end" => view.row = view.rows.len().saturating_sub(1),
            "page_cursor_half_down" | "half_page_down" => self.grown.down += half as isize,
            "page_cursor_half_up" | "half_page_up" => self.grown.down -= half as isize,
            "page_down" | "page_cursor_down" => view.step(half as isize * 2),
            "page_up" | "page_cursor_up" => view.step(-(half as isize) * 2),
            _ => return false,
        }
        true
    }
}
