//! ROUGH: three other designs of the debugger, to be tried and thrown away.
//! A: print without printing. B: the stop in the code. C: backwards from what is wrong.
//! D: B's stop, which can be asked about before (C's `w`, A's table under `a`): what came out of trying the three.
//!
//! What is fake: a debug adapter client of its own, for `lldb-dap` only and with x86-64's `$rsp`; `libstdbuf` is
//! preloaded so that the program's lines come in order; the program is the newest one in the project with debug
//! information; no attach, no terminal of its own for the program, no settings. "Before" is the program run again.
mod dap;
mod run;

use dap::*;
use run::*;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::time::Instant;

use tui::buffer::Buffer as Surface;
use vortex_core::{Position, Selection};
use vortex_view::graphics::{Modifier, Rect, Style};
use vortex_view::input::Event;
use vortex_view::keyboard::{KeyCode, KeyModifiers};
use vortex_view::{current_ref, Document, Editor, Theme};

use crate::events::{BeforeInput, LineEnds};
use crate::ui::document::{LinePos, TextRenderer};
use crate::ui::text_decorations::Decoration;

// Process-wide: (rough) the frame chosen, for the run's thread
static SELECTED: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Design { A, B, C, D }

/// The design this branch shows. `VX_ROUGH=a|b|c|d` shows another, `VX_ROUGH=today` the debugger of `main`.
const DESIGN: Design = Design::A;

pub fn design() -> Option<Design> {
    match std::env::var("VX_ROUGH").as_deref() {
        Ok("a") => Some(Design::A),
        Ok("b") => Some(Design::B),
        Ok("c") => Some(Design::C),
        Ok("d") => Some(Design::D),
        Ok("today") => None,
        _ => Some(DESIGN),
    }
}

#[derive(Default, Clone, PartialEq, Debug)]
enum Status { #[default] Idle, Running, Stopped, Ended(String) }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask { Run, Eval, Wrote, Column, Filter }

struct Prompt { ask: Ask, text: String, fresh: bool }

/// What the list under the text shows.
#[derive(Clone, PartialEq, Debug)]
enum List { None, Output, Threads, Value(String, Option<Val>), Rows, Writes(String), Times(PathBuf, usize) }

pub struct Rough {
    pub gen: u64,
    pub on: bool,
    pub note: String,
    pub rows: Vec<Row>,
    design: Design,
    command: String,
    prompt: Option<Prompt>,
    status: Status,
    since: Instant,
    tx: Option<Sender<In>>,
    breaks: Vec<(PathBuf, usize)>,
    exprs: Vec<String>,
    stop: Option<Stop>,
    before: HashMap<(String, String), String>,
    thread: usize,
    frame: usize,
    list: List,
    focus: bool,
    sel: usize,
    col: usize,
    filter: String,
    output: String,
    moment: Moment,
    trail: Vec<(Moment, String)>,
    inline: Option<(PathBuf, BTreeMap<usize, String>, usize)>,
    prefix: bool,
    last_spec: Option<Spec>,
    /// D: what was done at the stops of this run, to do it again
    steps: Steps,
    pending: std::collections::VecDeque<&'static str>,
    back: Vec<(Moment, Steps)>,
    lines: Option<(PathBuf, usize)>,
}
type Steps = std::collections::VecDeque<(&'static str, Vec<(PathBuf, usize)>)>;

impl Default for Rough {
    fn default() -> Self {
        Self { gen: 0, on: false, note: String::new(), rows: vec![], design: design().unwrap_or(Design::B), command: String::new(), prompt: None, status: Status::Idle, since: Instant::now(), tx: None, breaks: vec![], exprs: vec![], stop: None, before: HashMap::new(), thread: 0, frame: 0, list: List::None, focus: false, sel: 0, col: 0, filter: String::new(), output: String::new(), moment: Moment::End, trail: vec![], inline: None, prefix: false, last_spec: None, steps: Steps::new(), pending: Default::default(), back: vec![], lines: None }
    }
}

pub fn toggle(editor: &mut Editor) {
    let r = editor.extensions.get_or_default::<Rough>();
    if r.on { r.on = false } else { r.on = true; r.note.clear(); }
}

pub fn is_on(editor: &Editor) -> bool {
    editor.extensions.get::<Rough>().is_some_and(|r| r.on)
}

fn with(editor: &mut Editor, f: impl FnOnce(&mut Rough, &mut Editor)) {
    let mut r = editor.extensions.remove::<Rough>().unwrap_or_default();
    f(&mut r, editor);
    editor.extensions.insert(r);
}

// ---------------------------------------------------------------- what the run's thread says

impl Rough {
    /// The table of notes is up.
    fn tab(&self) -> bool { self.design == Design::A || (self.design == Design::D && self.list == List::Rows) }

    pub fn printed(&mut self, text: String) {
        self.output.push_str(&text);
        if self.design == Design::A {
            for line in text.lines() {
                self.rows.push(Row { kind: Kind::Output(line.to_string()), n: 0, thread: 0, frames: vec![], text: String::new() });
            }
        }
    }
    pub fn running(&mut self) {
        self.status = Status::Running;
        self.since = Instant::now();
        self.inline = None;
        // what was seen at the last stop isn't so any more
        if let Some(f) = self.stop.take().as_ref().and_then(|s| s.threads.get(s.thread)).and_then(|t| t.frames.get(t.own())) {
            self.before = f.vars.iter().flatten().map(|v| ((f.func.clone(), v.name.clone()), v.text.clone())).collect();
        }
        if matches!(self.list, List::Threads | List::Value(..)) { self.list = List::None; self.focus = false; }
    }
    pub fn ended(&mut self, why: String) {
        if self.tab() {
            self.rows.push(Row { kind: Kind::End(why.clone()), n: 0, thread: 0, frames: vec![], text: String::new() });
        }
        self.status = Status::Ended(why);
        self.stop = None;
        self.inline = None;
        self.tx = None;
        self.finished();
        self.pending.clear();
        if self.design == Design::D && matches!(self.list, List::Rows | List::Writes(_)) { self.sel = self.rows.iter().rposition(|r| !matches!(r.kind, Kind::Output(_) | Kind::End(_))).unwrap_or(0); self.focus = true; }
        else if matches!(self.design, Design::B | Design::D) && !self.output.is_empty() { self.list = List::Output; self.focus = self.design == Design::D; self.sel = usize::MAX; }
    }
    /// The run is where it should be: its rows are complete.
    fn finished(&mut self) {
        match self.design {
            Design::A => { self.list = List::Rows; self.focus = true; self.sel = 0; }
            Design::C => {
                if matches!(self.list, List::Writes(_) | List::Times(..)) { self.sel = self.rows.len().saturating_sub(1); self.focus = true; }
                else if self.stop.is_none() || self.moment == Moment::End { self.list = List::Output; self.focus = true; self.sel = usize::MAX; }
            }
            Design::B | Design::D => {}
        }
    }
    pub fn stopped(&mut self, editor: &mut Editor, stop: Stop, live: bool) {
        // steps typed ahead
        if live && !stop.why.starts_with("signal") { if let Some(how) = self.pending.pop_front() { self.stop = Some(stop); self.status = Status::Stopped; self.resume(how); return; } }
        self.pending.clear();
        self.thread = stop.thread;
        let th = stop.threads.get(stop.thread);
        self.frame = th.map_or(0, |t| t.own());
        SELECTED.store(self.frame, Ordering::Relaxed);
        self.status = if live { Status::Stopped } else { Status::Ended(format!("the run stopped: {}", stop.why)) };
        if self.tab() {
            // a crash or your stop: every thread is a row
            for (i, t) in stop.threads.iter().enumerate() {
                let mut frames = t.frames.clone();
                frames.drain(..t.own());
                let inside = t.frames.first().map(|f| f.func.clone()).unwrap_or_default();
                let why = if i == stop.thread { stop.why.clone() } else { "was here".into() };
                let text = if t.own() > 0 { format!("{why}, in {inside}") } else { why };
                self.rows.push(Row { kind: Kind::End(text), n: 0, thread: t.number.max(i + 1), frames, text: String::new() });
            }
        }
        if self.moment == Moment::End && self.design == Design::C && self.list == List::None { self.list = List::None; }
        self.stop = Some(stop);
        if self.design == Design::C && matches!(self.list, List::Output | List::Threads | List::Value(..)) { self.list = List::None; self.focus = false; }
        if self.design == Design::B && !matches!(self.list, List::Output | List::Threads) { self.list = List::None; self.focus = false; }
        if self.design == Design::D {
            match self.list {
                List::Rows => self.focus = true,
                List::Writes(_) => { self.sel = self.rows.len().saturating_sub(1); self.focus = true; }
                List::Output if !self.focus => {}
                _ => { self.list = List::None; self.focus = false; }
            }
        }
        if self.design != Design::B { self.finished_at_stop(); }
        if self.tab() { self.sel = self.rows.len().saturating_sub(1); self.show_row(editor); } else { self.show_frame(editor); }
        if self.stop.as_ref().is_some_and(|s| s.why == "paused" && s.threads.len() > 1) && !self.tab() { self.list = List::Threads; self.focus = true; self.sel = self.thread; }
    }
    fn finished_at_stop(&mut self) {
        match self.design {
            Design::A => { self.list = List::Rows; self.focus = true; }
            Design::C => if matches!(self.list, List::Writes(_) | List::Times(..)) { self.sel = self.rows.len().saturating_sub(1); self.focus = true; }
            Design::B | Design::D => {}
        }
    }
    pub fn loaded(&mut self, editor: &mut Editor, t: usize, f: usize, vars: Option<Vec<Val>>) {
        if let Some(frame) = self.stop.as_mut().and_then(|s| s.threads.get_mut(t)).and_then(|t| t.frames.get_mut(f)) { frame.vars = vars; }
        if (self.thread, self.frame) == (t, f) { self.show_frame(editor); }
    }
    pub fn opened(&mut self, expr: String, value: Option<Val>) {
        self.list = List::Value(expr, value);
        self.sel = 0;
        self.focus = true;
    }
    pub fn ask_writes(&mut self, _editor: &mut Editor, expr: String, spec: Result<Spec, String>) {
        match spec {
            Err(err) => self.note = err,
            Ok(spec) => {
                let until = self.moment.clone();
                self.last_spec = Some(spec.clone());
                if self.design == Design::D { self.back.push((until.clone(), self.steps.clone())); }
                self.start(until, vec![Rec::Writes(spec)], true);
                self.list = List::Writes(expr);
            }
        }
    }

    fn frame_now(&self) -> Option<&Fr> {
        self.stop.as_ref()?.threads.get(self.thread)?.frames.get(self.frame)
    }

    fn show_frame(&mut self, editor: &mut Editor) {
        let Some(f) = self.frame_now().cloned() else { return };
        jump(editor, &f);
        let before = if matches!(self.design, Design::B | Design::D) { Some(&self.before) } else { None };
        self.inline = place(&f, before, editor);
    }

    fn show_row(&mut self, editor: &mut Editor) {
        let Some(row) = self.shown_rows().get(self.sel).and_then(|i| self.rows.get(*i)) else { return };
        match row.top().cloned() {
            Some(f) => { jump(editor, &f); self.inline = place(&f, None, editor); }
            None => self.inline = None,
        }
    }

    fn send(&self, cmd: Cmd) {
        if let Some(tx) = &self.tx { let _ = tx.send(In::Cmd(cmd)); }
    }

    fn launch(&self) -> Launch {
        let root = vortex_loader::find_workspace().0;
        let mut words = split(&self.command);
        let program = if words.is_empty() { String::new() } else { words.remove(0) };
        Launch { command: "lldb-dap".into(), program: root.join(program), args: words, root }
    }

    fn start(&mut self, until: Moment, record: Vec<Rec>, live: bool) {
        self.send(Cmd::Quit);
        self.gen += 1;
        self.rows.clear();
        self.output.clear();
        self.note.clear();
        self.stop = None;
        self.sel = if self.tab() { usize::MAX } else { 0 };
        self.pending.clear();
        self.moment = until.clone();
        self.running();
        let (mut breaks, mut replay, mut after) = (if self.design == Design::B { self.breaks.clone() } else { vec![] }, Steps::new(), None);
        let prints = self.design == Design::D && record.iter().any(|r| matches!(r, Rec::Line(..)));
        if self.design == Design::D && live {
            // the first run began with the breakpoints of its first step
            replay = self.steps.clone();
            if until == Moment::End { breaks = replay.front().map_or(self.breaks.clone(), |s| s.1.clone()); }
            after = Some(self.breaks.clone());
        }
        let plan = Plan { launch: self.launch(), breaks, until, record, live, exprs: self.exprs.clone(), replay, after, prints };
        self.tx = Some(spawn(plan, Ui(self.gen)));
    }

    fn run_all(&mut self) {
        match self.design {
            Design::A => { let rec = self.breaks.iter().map(|(p, l)| Rec::Line(p.clone(), *l)).collect(); self.list = List::Rows; self.filter.clear(); self.start(Moment::End, rec, false) }
            Design::B => { self.list = List::None; self.before.clear(); self.start(Moment::End, vec![], true) }
            Design::C => { self.trail.clear(); self.list = List::None; self.start(Moment::End, vec![], true) }
            Design::D => { self.list = List::None; self.focus = false; self.before.clear(); self.steps.clear(); self.back.clear(); self.start(Moment::End, vec![], true) }
        }
    }

    fn go_to(&mut self, moment: Moment, name: String) {
        let from = self.moment.clone();
        self.steps.clear();
        let label = self.place_label();
        self.trail.push((from, label));
        let _ = name;
        self.list = List::None;
        self.focus = false;
        self.start(moment, vec![], true);
    }

    fn place_label(&self) -> String {
        self.frame_now().map(|f| format!("{}:{}", f.func, f.line)).unwrap_or("the end".into())
    }

    fn shown_rows(&self) -> Vec<usize> {
        let f = self.filter.trim();
        self.rows.iter().enumerate().filter(|(_, r)| f.is_empty() || matches(r, f)).map(|(i, _)| i).collect()
    }

    fn output_lines(&self) -> Vec<String> { self.output.lines().map(str::to_owned).collect() }

    fn count(&self) -> usize {
        match &self.list {
            List::None => 0,
            List::Output => self.output_lines().len(),
            List::Threads => self.stop.as_ref().map_or(0, |s| s.threads.len()),
            List::Value(_, v) => v.as_ref().map_or(1, |v| tree(v, 0).len()),
            List::Rows => self.shown_rows().len(),
            List::Writes(_) | List::Times(..) => self.rows.len(),
        }
    }

    // ------------------------------------------------------------ keys

    fn key(&mut self, editor: &mut Editor, code: KeyCode, mods: KeyModifiers) -> bool {
        if self.prompt.is_some() { return self.prompt_key(editor, code, mods); }
        if mods.contains(KeyModifiers::CONTROL) { return false; }
        let KeyCode::Char(c) = code else {
            match code {
                KeyCode::Esc => {
                    if self.list != List::None && self.design != Design::A { self.list = List::None; self.focus = false; }
                    else if self.focus { self.focus = false; }
                    else { self.send(Cmd::Quit); self.gen += 1; self.tx = None; self.stop = None; self.inline = None; self.status = Status::Idle; self.on = false; }
                    return true;
                }
                KeyCode::Tab => { self.focus = !self.focus && self.count() > 0; return true; }
                KeyCode::Down | KeyCode::Up if self.focus => { self.step(editor, if code == KeyCode::Down { 1 } else { -1 }); return true; }
                KeyCode::Enter => { self.enter(editor); return true; }
                _ => return false,
            }
        };
        if self.prefix { self.prefix = false; return false; }
        // moving in the list
        if self.focus {
            match c {
                'j' => { self.step(editor, 1); return true; }
                'k' => { self.step(editor, -1); return true; }
                'G' => { self.sel = usize::MAX; self.step(editor, 0); return true; }
                'g' => { self.sel = 0; self.step(editor, 0); return true; }
                'h' if self.tab() => { self.col = self.col.saturating_sub(1); return true; }
                'l' if self.tab() => { self.col += 1; return true; }
                'n' | 'N' if self.tab() => { self.next_change(editor, c == 'n'); return true; }
                '/' if self.tab() => { self.prompt = Some(Prompt { ask: Ask::Filter, text: String::new(), fresh: true }); return true; }
                'x' if self.design == Design::D && self.list == List::Rows => { self.prompt = Some(Prompt { ask: Ask::Column, text: String::new(), fresh: true }); return true; }
                _ => {}
            }
        }
        if matches!(c, 'g' | 'z' | 'm' | '[' | ']' | 'f' | 't' | 'F' | 'T' | ' ' | '"') && !(c == 't' && self.design != Design::A) { self.prefix = c != 't' || self.design == Design::A; return false; }
        if c == 'r' {
            if self.status == Status::Running && self.design == Design::A { self.send(Cmd::Pause); return true; }
            if self.command.is_empty() { self.command = guess(editor).map(|p| format!("{p} ")).unwrap_or_default(); self.prompt = Some(Prompt { ask: Ask::Run, text: self.command.clone(), fresh: false }); }
            else { self.run_all(); }
            return true;
        }
        if c == 'R' { self.prompt = Some(Prompt { ask: Ask::Run, text: self.command.clone(), fresh: false }); return true; }
        match self.design { Design::A => self.key_a(editor, c), Design::B => self.key_b(editor, c), Design::C => self.key_c(editor, c), Design::D => self.key_d(editor, c) }
    }

    fn here(&self, editor: &Editor) -> Option<(PathBuf, usize)> {
        let (view, doc) = current_ref!(editor);
        let text = doc.text().slice(..);
        Some((doc.path()?.to_path_buf(), doc.selection(view.id).primary().cursor_line(text) + 1))
    }

    fn toggle_line(&mut self, at: (PathBuf, usize)) {
        if let Some(i) = self.breaks.iter().position(|b| *b == at) { self.breaks.remove(i); } else { self.breaks.push(at); }
        self.breaks.sort();
    }

    fn key_a(&mut self, editor: &mut Editor, c: char) -> bool {
        match c {
            'p' => if let Some(at) = self.here(editor) { self.toggle_line(at); }
            'P' => if let Some((path, line)) = self.here(editor) {
                let (_, doc) = current_ref!(editor);
                let lines: Vec<String> = doc.text().lines().map(|l| l.to_string()).collect();
                let (from, to) = function_of(&lines, line);
                let has = self.breaks.iter().any(|(p, l)| *p == path && (from..=to).contains(l));
                if has { self.breaks.retain(|(p, l)| !(*p == path && (from..=to).contains(l))); }
                else { for l in from..=to { let t = lines[l - 1].trim(); if !t.is_empty() && t.contains(|c: char| c.is_alphanumeric()) && !t.starts_with("//") && l > from { self.breaks.push((path.clone(), l)); } } self.breaks.sort(); }
            }
            'x' => self.prompt = Some(Prompt { ask: Ask::Column, text: String::new(), fresh: true }),
            'c' => if self.status == Status::Running { self.send(Cmd::Pause) },
            _ => return false,
        }
        true
    }

    fn resume(&mut self, how: &'static str) {
        if self.status == Status::Stopped {
            if self.design == Design::D { self.steps.push_back((how, self.breaks.clone())); if matches!(self.list, List::Writes(_) | List::Rows) { self.list = List::None; self.focus = false; } self.status = Status::Running; self.since = Instant::now(); }
            self.send(Cmd::Resume(how));
        } else { self.note = if self.tx.is_none() { "nothing runs: r runs it".into() } else { "it is running: c pauses it".into() }; }
    }

    fn move_frame(&mut self, editor: &mut Editor, up: bool) {
        let Some(t) = self.stop.as_ref().and_then(|s| s.threads.get(self.thread)) else { return };
        let mut f = self.frame as isize;
        loop {
            f += if up { 1 } else { -1 };
            if f < 0 || f as usize >= t.frames.len() { self.note = if up { "nobody called this".into() } else { "this is the innermost call".into() }; return; }
            if t.frames[f as usize].own { break; }
        }
        self.select(editor, self.thread, f as usize);
    }

    fn select(&mut self, editor: &mut Editor, thread: usize, frame: usize) {
        self.thread = thread;
        self.frame = frame;
        SELECTED.store(frame, Ordering::Relaxed);
        self.show_frame(editor);
        self.send(Cmd::Frame(thread, frame));
    }

    fn common(&mut self, editor: &mut Editor, c: char) -> bool {
        match c {
            'c' => if self.status == Status::Running { self.send(Cmd::Pause) } else { self.resume("continue") },
            'u' => self.move_frame(editor, true),
            'U' => self.move_frame(editor, false),
            't' => { if self.stop.is_some() { self.list = List::Threads; self.focus = true; self.sel = self.thread; } }
            'p' => { self.list = List::Output; self.focus = true; self.sel = usize::MAX; }
            'x' => if self.stop.is_some() { self.prompt = Some(Prompt { ask: Ask::Eval, text: String::new(), fresh: true }) } else { self.note = "nothing is stopped: r runs it".into() },
            _ => return false,
        }
        true
    }

    fn key_b(&mut self, editor: &mut Editor, c: char) -> bool {
        match c {
            'd' => if let Some(at) = self.here(editor) { self.toggle_line(at); self.send(Cmd::Breaks(self.breaks.clone())); }
            '.' => self.resume("next"),
            'i' => self.resume("stepIn"),
            'o' => self.resume("stepOut"),
            _ => return self.common(editor, c),
        }
        true
    }

    /// Line `at`, each time it ran, in the whole run.
    fn times(&mut self, at: (PathBuf, usize)) {
        self.lines = Some(at.clone());
        self.list = List::Rows;
        self.filter.clear();
        self.col = 0;
        self.start(Moment::End, vec![Rec::Line(at.0, at.1)], false);
    }

    fn key_d(&mut self, editor: &mut Editor, c: char) -> bool {
        if self.status == Status::Running && self.since.elapsed().as_millis() < 700 {
            // typed ahead
            if let Some(how) = match c { '.' => Some("next"), 'i' => Some("stepIn"), 'o' => Some("stepOut"), 'c' => Some("continue"), _ => None } { self.pending.push_back(how); return true; }
        }
        match c {
            'a' => if let Some(at) = self.here(editor) {
                if self.command.is_empty() { self.note = "r runs it first".into(); return true; }
                self.exprs.clear();
                self.back.push((self.moment.clone(), self.steps.clone()));
                self.times(at);
            }
            'w' => {
                if self.stop.is_none() || self.status != Status::Stopped { self.note = "at a stop: who wrote the value under the cursor".into(); return true; }
                let expr = match &self.list { List::Value(e, v) if self.focus => tree_expr(e, v.as_ref(), self.sel), _ => under_cursor(editor) };
                match expr { Some(e) => { self.note = format!("looking for who wrote {e}"); self.send(Cmd::WhoWrote(e)); } None => self.note = "no value on this line".into() }
            }
            '<' => if let Some((moment, steps)) = self.back.pop() { self.list = List::None; self.focus = false; self.steps = steps; self.start(moment, vec![], true); } else { self.note = "this is where you began".into(); },
            _ => return self.key_b(editor, c),
        }
        true
    }

    fn key_c(&mut self, editor: &mut Editor, c: char) -> bool {
        match c {
            'w' => {
                if self.stop.is_none() { self.note = "go to a moment first: a line it printed, or a line it ran (a)".into(); return true; }
                let expr = match &self.list { List::Value(e, v) if self.focus => tree_expr(e, v.as_ref(), self.sel), _ => under_cursor(editor) };
                match expr { Some(e) => { self.note = format!("looking for who wrote {e}"); self.send(Cmd::WhoWrote(e)); } None => self.prompt = Some(Prompt { ask: Ask::Wrote, text: String::new(), fresh: true }) }
            }
            'W' => self.prompt = Some(Prompt { ask: Ask::Wrote, text: String::new(), fresh: true }),
            'a' => if let Some((path, line)) = self.here(editor) {
                if self.command.is_empty() { self.command = guess(editor).unwrap_or_default(); }
                let until = self.moment.clone();
                self.list = List::Times(path.clone(), line);
                self.start(until, vec![Rec::Line(path, line)], true);
            }
            'o' => if let Some((moment, _)) = self.trail.pop() { self.list = List::None; self.start(moment, vec![], true); } else { self.note = "this is where you began".into(); },
            _ => return self.common(editor, c),
        }
        true
    }

    fn enter(&mut self, editor: &mut Editor) {
        if self.focus {
            let n = self.count();
            if n == 0 { return; }
            let sel = self.sel.min(n - 1);
            match self.list.clone() {
                List::Threads => { let f = self.stop.as_ref().map_or(0, |s| s.threads[sel].own()); self.select(editor, sel, f); self.list = List::None; self.focus = false; }
                List::Output if self.design == Design::D => { self.back.push((self.moment.clone(), self.steps.clone())); self.go_to(Moment::Output(sel + 1), String::new()); }
                List::Rows if self.design == Design::D => {
                    let Some(i) = self.shown_rows().get(sel).copied() else { return };
                    let row = self.rows[i].clone();
                    let moment = match row.kind {
                        Kind::Output(_) => Moment::Output(row.n),
                        Kind::Line => { let Some((p, l)) = self.lines.clone() else { return }; Moment::Line(p, l, row.n) }
                        _ => Moment::End,
                    };
                    self.back.push((self.moment.clone(), self.steps.clone()));
                    self.go_to(moment, String::new());
                }
                List::Output if self.design == Design::C => { self.trail.clear(); self.moment = Moment::End; self.go_to(Moment::Output(sel + 1), String::new()); }
                List::Writes(_) | List::Times(..) => {
                    let row = self.rows[sel].clone();
                    if self.design == Design::D { self.back.push((self.moment.clone(), self.steps.clone())); }
                    let moment = match &self.list {
                        List::Times(p, l) => Moment::Line(p.clone(), *l, row.n),
                        _ => { let Some(spec) = self.last_spec.clone() else { return }; Moment::Write(spec, row.n) }
                    };
                    self.go_to(moment, String::new());
                }
                List::Value(e, v) => if let Some(e) = tree_expr(&e, v.as_ref(), sel) { self.send(Cmd::Open(e)); },
                List::Rows => { let rows = self.shown_rows(); if let (Some(name), Some(row)) = (self.columns(&rows).get(self.col).cloned(), rows.get(sel)) {
                    let v = self.rows[*row].top().and_then(|f| f.vars.as_ref()).and_then(|v| v.iter().find(|v| v.name == name).cloned());
                    self.note = v.map(|v| tree(&v, 0).join("  ")).unwrap_or_default();
                } }
                _ => {}
            }
            return;
        }
        if self.stop.is_some() && self.design != Design::A {
            match under_cursor(editor) { Some(e) => self.send(Cmd::Open(e)), None => self.note = "no name under the cursor".into() }
        }
    }

    fn step(&mut self, editor: &mut Editor, by: isize) {
        let n = self.count();
        if n == 0 { return; }
        self.sel = (self.sel.min(n - 1) as isize + by).clamp(0, n as isize - 1) as usize;
        match self.list {
            List::Rows => self.show_row(editor),
            List::Writes(_) | List::Times(..) => if let Some(f) = self.rows.get(self.sel).and_then(|r| r.top()).cloned() { jump(editor, &f); }
            List::Threads => if let Some(f) = self.stop.as_ref().and_then(|s| s.threads.get(self.sel)).and_then(|t| t.frames.get(t.own())).cloned() { jump(editor, &f); self.inline = place(&f, None, editor); }
            _ => {}
        }
    }

    fn next_change(&mut self, editor: &mut Editor, forward: bool) {
        let rows = self.shown_rows();
        let Some(name) = self.columns(&rows).get(self.col).cloned() else { return };
        let cell = |i: usize| self.rows[rows[i]].top().and_then(|f| f.vars.as_ref()).and_then(|v| v.iter().find(|v| v.name == name)).map(|v| v.text.clone());
        let mut i = self.sel;
        let mut now = cell(i);
        loop {
            if forward { i += 1 } else if i == 0 { return } else { i -= 1 }
            if i >= rows.len() { self.note = format!("{name} doesn't change after this"); return; }
            let v = cell(i);
            if v.is_some() && now.is_some() && v != now { break; }
            if v.is_some() { now = v; }
        }
        self.sel = i;
        self.show_row(editor);
    }

    fn columns(&self, rows: &[usize]) -> Vec<String> {
        let func = rows.get(self.sel).and_then(|i| self.rows[*i].top()).map(|f| f.func.clone());
        let func = func.or_else(|| rows.iter().find_map(|i| self.rows[*i].top().map(|f| f.func.clone())));
        let mut names: Vec<String> = self.exprs.clone();
        for i in rows.iter().take(600) {
            let Some(f) = self.rows[*i].top().filter(|f| Some(&f.func) == func.as_ref()) else { continue };
            for v in f.vars.iter().flatten() { if !names.contains(&v.name) { names.push(v.name.clone()); } }
        }
        names
    }

    fn prompt_key(&mut self, editor: &mut Editor, code: KeyCode, mods: KeyModifiers) -> bool {
        let p = self.prompt.as_mut().unwrap();
        match code {
            KeyCode::Esc => { self.prompt = None; }
            KeyCode::Backspace => { p.text.pop(); }
            KeyCode::Char('u') if mods.contains(KeyModifiers::CONTROL) => p.text.clear(),
            KeyCode::Char(c) if !mods.contains(KeyModifiers::CONTROL) => p.text.push(c),
            KeyCode::Enter => {
                let Prompt { ask, text, .. } = self.prompt.take().unwrap();
                let text = text.trim().to_string();
                match ask {
                    Ask::Run => { if !text.is_empty() { self.command = text; self.run_all(); } }
                    Ask::Eval => if !text.is_empty() { self.send(Cmd::Open(text)) },
                    Ask::Wrote => if !text.is_empty() { self.note = format!("looking for who wrote {text}"); self.send(Cmd::WhoWrote(text)) },
                    Ask::Column => if !text.is_empty() { if let Some(i) = self.exprs.iter().position(|e| *e == text) { self.exprs.remove(i); } else { self.exprs.push(text); } self.note = "r runs it again with this column".into(); if self.design == Design::D { if let Some(at) = self.lines.clone() { let f = std::mem::take(&mut self.filter); self.times(at); self.filter = f; } } },
                    Ask::Filter => { self.filter = text; self.sel = 0; self.show_row(editor); }
                }
            }
            _ => {}
        }
        true
    }
}

fn matches(row: &Row, filter: &str) -> bool {
    if let Some((name, value)) = filter.split_once('=') {
        return row.top().and_then(|f| f.vars.as_ref()).is_some_and(|v| v.iter().any(|v| v.name == name.trim() && v.text.contains(value.trim())));
    }
    row.top().is_some_and(|f| f.func.contains(filter) || f.vars.iter().flatten().any(|v| v.text.contains(filter)))
        || matches!(&row.kind, Kind::Output(t) if t.contains(filter)) || row.text.contains(filter)
}

fn split(line: &str) -> Vec<String> { line.split_whitespace().map(str::to_owned).collect() }

/// The newest program with debug information in the project.
fn guess(editor: &Editor) -> Option<String> {
    let root = vortex_loader::find_workspace().0;
    let stem = { let (_, doc) = current_ref!(editor); doc.path().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()) };
    let mut best: Option<(bool, std::time::SystemTime, PathBuf)> = None;
    fn walk(dir: &Path, depth: usize, f: &mut impl FnMut(PathBuf)) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(ty) = e.file_type() else { continue };
            if ty.is_dir() { if depth < 5 && !name.starts_with('.') && !matches!(name.as_str(), "deps" | "build" | "incremental" | "node_modules") { walk(&e.path(), depth + 1, f); } }
            else if ty.is_file() { f(e.path()); }
        }
    }
    walk(&root, 0, &mut |path| {
        use std::os::unix::fs::PermissionsExt;
        let Ok(meta) = path.metadata() else { return };
        if meta.permissions().mode() & 0o111 == 0 { return; }
        let Ok(bytes) = std::fs::read(&path) else { return };
        if !bytes.starts_with(b"\x7fELF") || !bytes.windows(11).any(|w| w == b".debug_info") { return; }
        let same = path.file_name().map(|n| n.to_string_lossy().into_owned()) == stem;
        let key = (same, meta.modified().unwrap(), path);
        if best.as_ref().is_none_or(|b| (key.0, key.1) > (b.0, b.1)) { best = Some(key); }
    });
    best.map(|(_, _, p)| format!("./{}", p.strip_prefix(&root).unwrap_or(&p).display()))
}

fn jump(editor: &mut Editor, f: &Fr) {
    if !f.own { return; }
    let (view, doc) = current_ref!(editor);
    if doc.path() == f.path.as_deref() {
        let text = doc.text().slice(..);
        let line = f.line.saturating_sub(1).min(text.len_lines().saturating_sub(1));
        let start = text.line_to_char(line);
        let at = start + text.line(line).chars().take_while(|c| c.is_whitespace() && *c != '\n').count();
        let top = text.char_to_line(doc.view_offset(view.id).anchor.min(text.len_chars()));
        let height = view.inner_height();
        let id = view.id;
        let (view, doc) = vortex_view::current!(editor);
        doc.set_selection(id, Selection::point(at));
        if line < top + 3 || line + 4 > top + height { vortex_view::align_view(doc, view, vortex_view::Align::Center); }
        return;
    }
    if let Ok(frame) = serde_json::from_value::<vortex_dap::StackFrame>(f.raw.clone()) { vortex_view::handlers::dap::jump_to_stack_frame(editor, &frame); }
}

fn function_of(lines: &[String], line: usize) -> (usize, usize) {
    let mut from = line.min(lines.len()).max(1);
    let head = |l: &str| { let t = l.trim_start(); let indent = l.len() - t.len(); (l.contains("fn ") && l.contains('(')) || (indent == 0 && l.contains('(') && !t.starts_with(['#', '/', '*'])) };
    while from > 1 && !head(&lines[from - 1]) { from -= 1; }
    let indent = lines[from - 1].len() - lines[from - 1].trim_start().len();
    let mut to = from + 1;
    while to < lines.len() && !(lines[to - 1].trim_start().starts_with('}') && lines[to - 1].len() - lines[to - 1].trim_start().len() == indent) { to += 1; }
    (from, to.min(lines.len()))
}

/// Each value at the last line up to the stop that names it; the line of the stop has all of its own.
fn place(f: &Fr, before: Option<&HashMap<(String, String), String>>, editor: &Editor) -> Option<(PathBuf, BTreeMap<usize, String>, usize)> {
    let path = f.path.clone().filter(|_| f.own)?;
    let (_, doc) = current_ref!(editor);
    if doc.path() != Some(&path) { return None; }
    let lines: Vec<String> = doc.text().lines().map(|l| l.to_string()).collect();
    let mut out: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    out.insert(f.line, vec![]);
    let (from, _) = function_of(&lines, f.line);
    let words = |l: &str| -> Vec<String> { l.split("//").next().unwrap_or("").split("/*").next().unwrap_or("").split(|c: char| !(c.is_alphanumeric() || c == '_')).map(str::to_owned).collect() };
    let here = expressions(lines.get(f.line - 1).map_or("", |l| l));
    for v in f.vars.iter().flatten() {
        let mut text = format!("{} = {}", v.name, v.text);
        if let Some(old) = before.and_then(|b| b.get(&(f.func.clone(), v.name.clone()))).filter(|old| **old != v.text) { text.push_str(&format!(" (was {})", cut(old, 24))); }
        let base = v.name.clone();
        let simple = base.chars().all(|c| c.is_alphanumeric() || c == '_');
        if here.contains(&base) || (simple && words(&lines[f.line - 1]).contains(&base)) || !simple { out.entry(f.line).or_default().push(text); continue; }
        if let Some(l) = (from..f.line).rev().find(|l| words(&lines[l - 1]).contains(&base)) { out.entry(l).or_default().push(text); }
        else { out.entry(from).or_default().push(text); }
    }
    Some((path, out.into_iter().map(|(l, v)| (l, v.join("   "))).collect(), f.line))
}

/// The value the cursor is on, or the first one after it on the line, or the first of the line.
fn under_cursor(editor: &Editor) -> Option<String> {
    let (view, doc) = current_ref!(editor);
    let text = doc.text().slice(..);
    let at = doc.selection(view.id).primary().cursor(text);
    let line = text.char_to_line(at);
    let c: Vec<char> = text.line(line).chars().collect();
    let from = at - text.line_to_char(line);
    (from..c.len()).chain(0..from).find_map(|i| value_at(&c, i, i == from))
}

fn value_at(c: &[char], i: usize, inside: bool) -> Option<String> {
    let ident = |ch: char| ch.is_alphanumeric() || ch == '_';
    if !ident(c[i]) || (!inside && i > 0 && ident(c[i - 1])) { return None; }
    if c[..i].iter().filter(|c| **c == '"').count() % 2 == 1 { return None; }
    let mut end = i;
    while end < c.len() && ident(c[end]) { end += 1; }
    if !inside { loop {
        if c.get(end) == Some(&'.') && c.get(end + 1).is_some_and(|x| ident(*x)) { end += 1; }
        else if c.get(end) == Some(&'-') && c.get(end + 1) == Some(&'>') { end += 2; }
        else { break; }
        while end < c.len() && ident(c[end]) { end += 1; }
    } }
    if c.get(end) == Some(&'(') || c.get(end) == Some(&'!') && c.get(end + 1) == Some(&'(') || c.get(end) == Some(&':') && c.get(end + 1) == Some(&':') { return None; }
    let mut start = i;
    loop {
        while start > 0 && ident(c[start - 1]) { start -= 1; }
        if start > 0 && c[start - 1] == '.' && start > 1 && (ident(c[start - 2]) || c[start - 2] == ']') { start -= 1; }
        else if start > 1 && c[start - 1] == '>' && c[start - 2] == '-' { start -= 2; }
        else { break; }
        if start > 0 && c[start - 1] == ']' { while start > 0 && c[start - 1] != '[' { start -= 1; } start = start.saturating_sub(1); }
    }
    let word: String = c[start..end].iter().collect();
    const WORDS: &[&str] = &["if", "while", "for", "return", "const", "struct", "int", "char", "unsigned", "long", "static", "void", "let", "mut", "fn", "else", "match", "size_t", "auto", "sizeof", "loop", "in", "as", "pub", "use", "self", "break", "continue", "true", "false", "NULL", "nullptr"];
    (!word.chars().next()?.is_numeric() && (word == "self" || !WORDS.contains(&word.as_str()))).then_some(word)
}

/// A value opened: a line for each part.
fn tree(v: &Val, depth: usize) -> Vec<String> {
    let mut out = vec![format!("{}{} = {}", "  ".repeat(depth), v.name, v.text)];
    let skip = v.kids.len() == 1 && v.kids[0].name.starts_with('*');
    for kid in if skip { &v.kids[0].kids } else { &v.kids } { if out.len() < 200 { out.extend(tree(kid, depth + 1)); } }
    out
}

/// The expression of a line of [`tree`].
fn tree_expr(root: &str, v: Option<&Val>, sel: usize) -> Option<String> {
    fn go(v: &Val, expr: String, pointer: bool, left: &mut usize) -> Option<String> {
        if *left == 0 { return Some(expr); }
        *left -= 1;
        let skip = v.kids.len() == 1 && v.kids[0].name.starts_with('*');
        let _ = pointer;
        let arrow = v.text.starts_with('→');
        for kid in if skip { &v.kids[0].kids } else { &v.kids } {
            let e = if kid.name.starts_with('[') { format!("{expr}{}", kid.name) } else { format!("{expr}{}{}", if arrow { "->" } else { "." }, kid.name) };
            if let Some(e) = go(kid, e, arrow, left) { return Some(e); }
        }
        None
    }
    let mut left = sel;
    go(v?, root.to_string(), false, &mut left)
}

// ---------------------------------------------------------------- hooks

pub(crate) fn before_input(event: &mut BeforeInput) {
    if event.taken || event.compositor.layer_count() > 1 { return; }
    let Event::Key(key) = event.input else { return };
    if event.editor.mode() == vortex_view::document::Mode::Insert { return; }
    let (code, mods) = (key.code, key.modifiers);
    let mut taken = false;
    with(event.editor, |r, editor| {
        if code != KeyCode::Char('?') && r.prompt.is_none() { r.note.clear(); }
        taken = r.key(editor, code, mods);
    });
    event.taken = taken;
}

struct Inline { values: BTreeMap<usize, String>, at: Option<usize>, marks: Vec<usize>, width: u16, dim: Style, here: Style, mark: char }

pub(crate) fn line_ends(event: &mut LineEnds) {
    let Some(r) = event.editor.extensions.get::<Rough>() else { return };
    let Some(path) = event.doc.path() else { return };
    let marks: Vec<usize> = r.breaks.iter().filter(|(p, _)| p == path).map(|(_, l)| *l).collect();
    let (values, at) = match &r.inline { Some((p, v, at)) if p == path => (v.clone(), Some(*at)), _ => (BTreeMap::new(), None) };
    let theme = &event.editor.theme;
    let dim = theme.get("ui.virtual.inlay-hint");
    let here = theme.get("warning").add_modifier(Modifier::BOLD);
    event.decorations.add_decoration(Inline { values, at, marks, width: 0, dim, here, mark: if r.design == Design::A { '◆' } else { '●' } });
}

impl Decoration for Inline {
    fn render_virt_lines(&mut self, renderer: &mut TextRenderer, pos: LinePos, off: Position) -> Position {
        let line = pos.doc_line + 1;
        let _ = self.width;
        if pos.first_visual_line {
            let x = renderer.viewport.x;
            let y = pos.visual_line;
            let mut mark = None;
            if self.marks.contains(&line) { mark = Some(self.mark); }
            if self.at == Some(line) { mark = Some('▶'); }
            if let Some(m) = mark { let style = self.here; renderer.gutter(x, y, m, style); }
        }
        if !pos.is_last_visual_line { return Position::new(0, 0); }
        let Some(text) = self.values.get(&line).filter(|t| !t.is_empty()) else { return Position::new(0, 0) };
        let start = off.col + 2;
        let Some(start) = start.checked_sub(renderer.offset.col) else { return Position::new(0, 0) };
        let room = (renderer.viewport.width as usize).saturating_sub(start);
        if room < 6 { return Position::new(0, 0); }
        let style = if self.at == Some(line) { self.here } else { self.dim };
        let text = format!("│ {text}");
        renderer.set_string_truncated(renderer.viewport.x + start as u16, pos.visual_line, &text, room, |_| style, true, false);
        Position::new(0, 0)
    }
}

/// The rows under the text.
pub fn height(editor: &Editor, area: Rect) -> u16 {
    let Some(r) = editor.extensions.get::<Rough>().filter(|r| r.on) else { return 0 };
    let list = match r.list { List::None => 0, _ => (r.count() as u16 + r.heads()).min(if area.height > 30 { area.height * 2 / 5 } else { area.height * 5 / 12 }) };
    list + 1 + r.key_rows(area.width).len() as u16 + r.wrapped(editor, area.width).len() as u16
}

impl Rough {
    fn heads(&self) -> u16 { u16::from(matches!(self.list, List::Rows | List::Writes(_) | List::Times(..))) }

    /// The values of the stop's line, when they don't fit beside it.
    fn wrapped(&self, editor: &Editor, width: u16) -> Vec<String> {
        let Some((path, values, at)) = &self.inline else { return vec![] };
        let (_, doc) = current_ref!(editor);
        if doc.path() != Some(path) { return vec![]; }
        let Some(text) = values.get(at).filter(|t| !t.is_empty()) else { return vec![] };
        let line = doc.text().get_line(at - 1).map_or(0, |l| l.to_string().trim_end().chars().count());
        if line + text.chars().count() + 12 <= width as usize { return vec![]; }
        let mut rows = vec![String::new()];
        for part in text.split("   ") {
            let last = rows.last_mut().unwrap();
            if last.chars().count() + part.chars().count() + 4 > width as usize && !last.is_empty() { rows.push(String::new()); }
            let last = rows.last_mut().unwrap();
            if !last.is_empty() { last.push_str("   "); }
            last.push_str(part);
        }
        rows.truncate(3);
        rows
    }

    fn status_text(&self) -> String {
        let what = match &self.status {
            Status::Idle => match self.design { Design::A => format!("{} line{} marked", self.breaks.len(), if self.breaks.len() == 1 { "" } else { "s" }), Design::B | Design::D => "nothing runs".into(), Design::C => "nothing ran yet".into() },
            Status::Running => match (&self.list, self.design) { (List::Writes(e), Design::C | Design::D) => format!("running it again, noting who writes {e}"), (List::Times(_, l), Design::C) => format!("running it again, noting each time of line {l}"), (List::Rows, Design::D) => format!("running it again, noting each time of line {}", self.lines.as_ref().map_or(0, |l| l.1)), (_, Design::A) => format!("running · {} notes", self.rows.len()), _ => "running".into() },
            Status::Stopped => self.stop.as_ref().map(|s| s.why.clone()).unwrap_or_default(),
            Status::Ended(why) => why.clone(),
        };
        let mut text = what;
        if let Some(t) = self.stop.as_ref().and_then(|s| s.threads.get(self.thread)).filter(|_| !self.tab()) {
            let own: Vec<String> = t.frames.iter().enumerate().filter(|(_, f)| f.own).map(|(i, f)| if i == self.frame { format!("[{}:{}]", f.func, f.line) } else { format!("{}:{}", f.func, f.line) }).collect();
            let inside = if t.own() > 0 && self.frame == t.own() { format!(" › {}", t.frames[0].func) } else { String::new() };
            text = format!("{text} · {}{inside}", own.into_iter().rev().collect::<Vec<_>>().join(" › "));
            let n = self.stop.as_ref().map_or(0, |s| s.threads.len());
            if n > 1 { text = format!("{text} · thread {} of {n}", self.thread + 1); }
        }
        if self.status == Status::Idle || !self.command.is_empty() && self.stop.is_none() { text = format!("{text} · {}", if self.command.is_empty() { "r runs the program" } else { &self.command }); }
        text
    }

    fn key_rows(&self, width: u16) -> Vec<String> {
        if self.prompt.is_some() { return vec![String::new()]; }
        let mut rows = vec![String::new()];
        for part in self.keys_text().split("  ") {
            let last = rows.last().unwrap();
            if !last.is_empty() && last.chars().count() + part.chars().count() + 4 > width as usize { rows.push(String::new()); }
            let last = rows.last_mut().unwrap();
            if !last.is_empty() { last.push_str("  "); }
            last.push_str(part);
        }
        rows
    }

    fn keys_text(&self) -> String {
        let running = self.status == Status::Running;
        let stopped = self.status == Status::Stopped;
        match self.design {
            Design::A if self.focus => "j k row  h l column  n N next change  / filter  ret whole value  tab code  r run again  esc".into(),
            Design::A if running => "r stop it here".into(),
            Design::A => "p note this line  P this function  x add an expression  r run  R other arguments  tab notes  esc leave".into(),
            Design::D if self.focus => match self.list {
                List::Rows => "j k row  h l column  n N next change  / filter  x expression  ret go to that time  < back  esc close".into(),
                List::Output => "j k line  ret go to when it printed this  esc close".into(),
                List::Writes(_) => "j k look  ret go to this moment  < back  esc close".into(),
                List::Value(..) => "j k move  ret open  w who wrote it  esc close".into(),
                _ => "j k thread  ret go there  esc close".into() },
            Design::D if running => "c stop it here  esc leave".into(),
            Design::D if stopped => ". next  i into  o out  c go on  u U caller, back  a all times of this line  w who wrote it  ret open value  x expression  t threads  p printed  < back  d breakpoint  r again".into(),
            Design::D => "d breakpoint  r run  a all times of this line  R other arguments  p printed  esc leave".into(),
            Design::B if self.focus => "j k move  ret open  esc close  ·  . i o c go on".into(),
            Design::B if running => "c pause  d breakpoint  p printed  esc leave".into(),
            Design::B if stopped => ". next  i into  o out  c go on  u U caller, back  ret open value  x expression  t threads  p printed  d breakpoint  r again  esc".into(),
            Design::B => "d breakpoint  r run  R other arguments  p printed  esc leave".into(),
            Design::C if self.focus => match self.list { List::Output => "j k line  ret go to when it printed this  esc close".into(), List::Value(..) => "j k move  ret open  w who wrote it  esc close".into(), List::Threads => "j k thread  ret go there  esc close".into(), _ => "j k look  ret go to this moment  esc close".into() },
            Design::C if running => "c stop it here  esc leave".into(),
            Design::C if stopped => "w who wrote it  a all times of this line  u U caller, back  ret open value  x expression  o moment before  t threads  p printed  r from the end  esc".into(),
            Design::C => "r run to its end  a all times of this line  R other arguments  p printed  esc leave".into(),
        }
    }

    fn list_rows(&self, width: usize) -> (Option<String>, Vec<String>) {
        match &self.list {
            List::None => (None, vec![]),
            List::Output => (None, self.output_lines()),
            List::Threads => (None, self.stop.iter().flat_map(|s| s.threads.iter().enumerate()).map(|(i, t)| {
                let own: Vec<String> = t.frames.iter().filter(|f| f.own).take(4).map(|f| format!("{}:{}", f.func, f.line)).collect();
                let inside = if t.own() > 0 { format!("in {} from ", t.frames[0].func.trim_start_matches('_')) } else { String::new() };
                let args = t.frames.get(t.own()).and_then(|f| f.vars.as_ref()).map(|v| v.iter().take(2).map(|v| format!("{}={}", v.name, cut(&v.text, 24))).collect::<Vec<_>>().join(" ")).unwrap_or_default();
                format!("{} {inside}{}   {args}", i + 1, own.join(" ‹ "))
            }).collect()),
            List::Value(e, v) => (None, match v { Some(v) => tree(v, 0), None => vec![format!("{e}: no value here")] }),
            List::Writes(e) => (Some(format!(" {:>4}  {:<34} {:<24} line", "time", format!("{e}: old ⇒ new"), "in")), self.rows.iter().map(|r| {
                let (old, new) = match &r.kind { Kind::Write { old, new } => (old.as_str(), new.as_str()), _ => ("", "") };
                format!("{:>4}  {:<34} {:<24} {}", r.n, format!("{} ⇒ {}", cut(old, 15), cut(new, 24)), cut(&self.chain(r), 24), r.text)
            }).collect()),
            List::Times(_, l) => (Some(format!(" {:>4}  line {l}", "time")), self.rows.iter().map(|r| {
                let vars: Vec<String> = r.top().and_then(|f| f.vars.as_ref()).into_iter().flatten().take(8).map(|v| format!("{} = {}", v.name, cut(&v.text, 28))).collect();
                format!("{:>4}  {}  ‹ {}", r.n, vars.join("  "), self.chain(r))
            }).collect()),
            List::Rows => self.table(width),
        }
    }

    fn chain(&self, r: &Row) -> String { r.frames.iter().filter(|f| f.own).take(3).map(|f| format!("{}:{}", f.func, f.line)).collect::<Vec<_>>().join(" ‹ ") }

    fn table(&self, width: usize) -> (Option<String>, Vec<String>) {
        let rows = self.shown_rows();
        let columns = self.columns(&rows);
        let threads = self.rows.iter().any(|r| r.thread > 1);
        let get = |i: usize, name: &str| self.rows[i].top().and_then(|f| f.vars.as_ref()).and_then(|v| v.iter().find(|v| v.name == name)).map(|v| v.text.as_str());
        let sel = self.sel.min(rows.len().saturating_sub(1));
        let around = sel.saturating_sub(60)..(sel + 60).min(rows.len());
        let widths: Vec<usize> = columns.iter().map(|c| rows[around.clone()].iter().filter_map(|i| get(*i, c)).map(|t| t.chars().count()).max().unwrap_or(0).clamp(1, 26).max(c.chars().count() + 2)).collect();
        let first = self.col.min(columns.len().saturating_sub(1));
        // the columns from the left, scrolled so the chosen one shows
        let lead = if threads { 26 } else { 22 };
        let mut from = 0;
        while from < first && widths[from..=first].iter().map(|w| w + 2).sum::<usize>() + lead > width { from += 1; }
        let mut head = format!(" {:<w$}", "time  where", w = lead - 1);
        for (i, c) in columns.iter().enumerate().skip(from) { let name = if i == first { format!("[{c}]") } else { c.clone() }; head.push_str(&format!("{:<w$}  ", name, w = widths[i])); }
        let mut last: HashMap<(usize, String, &str), String> = HashMap::new();
        let mut out = Vec::new();
        for i in &rows {
            let r = &self.rows[*i];
            let t = if threads { format!("T{:<2} ", r.thread) } else { String::new() };
            let mut line = match &r.kind {
                Kind::Output(text) => { let text = if r.n > 0 { self.output.lines().nth(r.n - 1).unwrap_or("").to_string() } else { text.clone() }; out.push(format!("      prints  {text}")); continue; }
                Kind::End(text) => format!("  end {t}{text}  {}", self.chain(r)),
                _ => format!("{:>4}  {t}{:<14}  ", r.n, r.top().map(|f| format!("{}:{}", cut(&f.func, 10), f.line)).unwrap_or_default()),
            };
            if matches!(r.kind, Kind::Line) {
                for (c, w) in columns.iter().zip(&widths).skip(from) {
                    let v = get(*i, c).unwrap_or("");
                    let key = (r.thread, r.top().map(|f| f.func.clone()).unwrap_or_default(), c.as_str());
                    let same = !v.is_empty() && last.get(&key).is_some_and(|l| l == v);
                    if !v.is_empty() { last.insert(key, v.to_string()); }
                    let shown = if same && *i != rows[self.sel.min(rows.len() - 1)] { "·".to_string() } else { cut(v, *w) };
                    line.push_str(&format!("{:<w$}  ", shown, w = *w));
                }
            }
            out.push(line);
        }
        (Some(head), out)
    }
}

pub fn draw(editor: &Editor, area: Rect, surface: &mut Surface) {
    let Some(r) = editor.extensions.get::<Rough>() else { return };
    let theme: &Theme = &editor.theme;
    let base = theme.get("ui.statusline");
    let text = theme.get("ui.text");
    let dim = theme.get("ui.text.inactive");
    let chosen = theme.get("ui.menu.selected");
    let bold = theme.get("warning").add_modifier(Modifier::BOLD);
    let w = area.width as usize;
    let mut y = area.y;
    let put = |surface: &mut Surface, y: u16, s: &str, style: Style| { surface.set_style(Rect::new(area.x, y, area.width, 1), style); surface.set_stringn(area.x, y, s, w, style); };
    for row in r.wrapped(editor, area.width) { put(surface, y, &format!(" ▶ {row}"), bold); y += 1; }
    let status = if r.note.is_empty() { r.status_text() } else { format!("{} · {}", r.note, r.status_text()) };
    let status = if status.chars().count() + 2 > w && r.stop.is_some() && r.note.is_empty() {
        // the outer calls give way
        let keep: String = status.chars().rev().take(w.saturating_sub(24)).collect::<Vec<_>>().into_iter().rev().collect();
        format!("{}…{}", status.chars().take(18).collect::<String>(), keep)
    } else { status };
    put(surface, y, &format!(" {status}"), base);
    y += 1;
    let keys = r.key_rows(area.width);
    let bottom = area.bottom() - keys.len() as u16;
    let (head, rows) = r.list_rows(w);
    if let Some(head) = head { put(surface, y, &head, dim); y += 1; }
    let room = bottom.saturating_sub(y) as usize;
    let sel = r.sel.min(rows.len().saturating_sub(1));
    let from = if sel >= room { (sel + 1 + room / 3).min(rows.len()).saturating_sub(room) } else { 0 };
    for (i, row) in rows.iter().enumerate().skip(from).take(room) {
        let here = i == sel && r.focus;
        put(surface, y, &format!("{}{row}", if here { ">" } else { " " }), if here { chosen } else { text });
        y += 1;
    }
    match &r.prompt {
        Some(p) => {
            let label = match p.ask { Ask::Run => "run: ", Ask::Eval => "value of: ", Ask::Wrote => "who wrote: ", Ask::Column => "expression: ", Ask::Filter => "only rows with (text, or name=text): " };
            put(surface, bottom, &format!(" {label}{}▏", p.text), bold);
        }
        None => for (i, row) in keys.iter().enumerate() { put(surface, bottom + i as u16, &format!(" {row}"), dim); },
    }
}
#[allow(unused)]
fn unused(_: &Document) {}
