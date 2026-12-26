//! ROUGH: one run of the program, on a thread: up to a moment, taking notes on the way, and then
//! (B and C) staying there for questions.
use super::dap::*;
use super::Rough;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

/// A place in memory whose writes are of interest.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub expr: String,
    pub data_id: String,
    pub ty: String,
    /// The function whose call owns it, and that call's stack pointer (a local variable).
    pub owner: Option<(String, String)>,
}

/// A moment that another run finds again.
#[derive(Debug, Clone, PartialEq)]
pub enum Moment {
    /// The end of the run: its crash, its exit, or your pause.
    End,
    Output(usize),
    Write(Spec, usize),
    Line(PathBuf, usize, usize),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Rec {
    Line(PathBuf, usize),
    Writes(Spec),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Line,
    Write { old: String, new: String },
    Output(String),
    End(String),
}

#[derive(Debug, Clone)]
pub struct Row {
    pub kind: Kind,
    pub n: usize,
    pub thread: usize,
    pub frames: Vec<Fr>,
    pub text: String,
}

impl Row {
    pub fn top(&self) -> Option<&Fr> {
        self.frames.first()
    }
}

pub struct Plan {
    pub launch: Launch,
    pub breaks: Vec<(PathBuf, usize)>,
    pub until: Moment,
    pub record: Vec<Rec>,
    pub live: bool,
    pub exprs: Vec<String>,
    /// What was done at the stops after `until` in the first run, done again by itself:
    /// each with the breakpoints of then.
    pub replay: std::collections::VecDeque<(&'static str, Vec<(PathBuf, usize)>)>,
    /// The breakpoints once it is there.
    pub after: Option<Vec<(PathBuf, usize)>>,
    /// Notes where the program prints.
    pub prints: bool,
}

const MAX_ROWS: usize = 3000;

#[derive(Clone)]
pub struct Ui(pub u64);
impl Ui {
    pub fn up(&self, f: impl FnOnce(&mut Rough, &mut vortex_view::Editor) + Send + 'static) {
        let gen = self.0;
        crate::job::dispatch_blocking(move |editor, _| {
            let Some(mut rough) = editor.extensions.remove::<Rough>() else { return };
            if rough.gen == gen {
                f(&mut rough, editor);
            }
            editor.extensions.insert(rough);
        });
    }
}

pub fn spawn(plan: Plan, ui: Ui) -> Sender<In> {
    let (tx, rx) = channel();
    let tx2 = tx.clone();
    let runtime = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        let _guard = runtime.enter();
        match Dap::start(&plan.launch, tx2, rx) {
            Err(err) => ui.up(move |r, _| r.ended(format!("couldn't start: {err}"))),
            Ok(dap) => Run { dap, plan, ui, rows: Vec::new(), names: Vec::new(), known: Vec::new(), ids: Vec::new(), funcs: Vec::new(), counts: [0; 2], last: Vec::new(), sent: Instant::now(), total: 0, outputs: 0 }.go(),
        }
    });
    tx
}

struct Run {
    dap: Dap,
    plan: Plan,
    ui: Ui,
    rows: Vec<Row>,
    names: Vec<u64>,
    known: Vec<PathBuf>,
    ids: Vec<(u64, PathBuf, usize)>,
    funcs: Vec<(u64, Role)>,
    /// how often the moment's place was reached; how many rows were seen
    counts: [usize; 2],
    last: Vec<String>,
    sent: Instant,
    total: usize,
    outputs: usize,
}

#[derive(Clone, PartialEq, Debug)]
enum Role {
    Print,
    /// A call that owns the memory of the spec with this index began.
    Entry(usize),
}

impl Run {
    fn specs(&self) -> Vec<Spec> {
        let mut specs = Vec::new();
        if let Moment::Write(spec, _) = &self.plan.until {
            specs.push(spec.clone());
        }
        for rec in &self.plan.record {
            if let Rec::Writes(spec) = rec {
                specs.push(spec.clone());
            }
        }
        specs
    }

    fn breaks(&mut self) {
        let mut all = self.plan.breaks.clone();
        for rec in &self.plan.record {
            if let Rec::Line(p, l) = rec { all.push((p.clone(), *l)); }
        }
        if let Moment::Line(p, l, _) = &self.plan.until { all.push((p.clone(), *l)); }
        all.sort();
        all.dedup();
        self.ids = self.dap.set_breaks(&all, &mut self.known);
        let wanted = all.len();
        let got = self.ids.len();
        if got < wanted {
            self.ui.up(move |r, _| r.note = format!("{} of {wanted} lines have no code (or the program was built elsewhere)", wanted - got));
        }
    }

    fn go(mut self) {
        let ui = self.ui.clone();
        self.dap.on_output = Box::new(move |text| ui.up(move |r, _| r.printed(text)));
        self.breaks();
        let specs = self.specs();
        let mut roles = Vec::new();
        if self.plan.prints || matches!(self.plan.until, Moment::Output(_)) { roles.push(Role::Print); }
        for (i, spec) in specs.iter().enumerate() {
            if spec.owner.is_some() { roles.push(Role::Entry(i)); }
        }
        if !roles.is_empty() {
            let asked: Vec<Value> = roles.iter().map(|role| match role {
                Role::Print => json!({"name":"write","condition":"$rdi == 1"}),
                Role::Entry(i) => json!({"name": specs[*i].owner.as_ref().unwrap().0}),
            }).collect();
            if let Ok(body) = self.dap.req("setFunctionBreakpoints", json!({"breakpoints": asked})) {
                for (b, role) in body["breakpoints"].as_array().into_iter().flatten().zip(roles) {
                    self.funcs.push((b["id"].as_u64().unwrap_or(0), role));
                }
            }
        }
        if !specs.is_empty() {
            let asked: Vec<Value> = specs.iter().map(|s| json!({"dataId": s.data_id, "accessType":"write"})).collect();
            match self.dap.req("setDataBreakpoints", json!({"breakpoints": asked})) {
                Ok(body) if body["breakpoints"].as_array().is_some_and(|b| b.iter().all(|b| b["verified"] == true)) => {}
                Ok(body) => { let m = body["breakpoints"][0]["message"].as_str().unwrap_or("refused").to_string(); self.ui.up(move |r, _| r.note = format!("the debugger can't watch it: {m}")); }
                Err(err) => self.ui.up(move |r, _| r.note = format!("the debugger can't watch memory: {err}")),
            }
        }
        self.last = vec![String::from("?"); specs.len()];
        let _ = self.dap.req("configurationDone", json!({}));
        self.wait();
        let rows = std::mem::take(&mut self.rows);
        if !rows.is_empty() { self.ui.up(move |r, _| r.rows.extend(rows)); }
    }

    fn wait(&mut self) {
        let mut pausing = false;
        loop {
            let Some(event) = self.dap.event(&["stopped", "terminated", "exited"], None) else {
                if self.dap.dead {
                    self.flush();
                    self.ui.up(|r, _| r.ended("the debugger ended".into()));
                    return;
                }
                while let Some(cmd) = self.dap.cmds.pop_front() {
                    match cmd {
                        Cmd::Quit => return,
                        Cmd::Pause => {
                            pausing = true;
                            let id = self.dap.req("threads", json!({})).ok().and_then(|t| t["threads"][0]["id"].as_u64()).unwrap_or(0);
                            let _ = self.dap.send("pause", json!({"threadId": id}));
                        }
                        Cmd::Breaks(b) => { self.plan.breaks = b; self.breaks(); }
                        _ => {}
                    }
                }
                continue;
            };
            if event["event"] != "stopped" {
                let code = if event["event"] == "exited" { event["body"]["exitCode"].as_i64() } else { None };
                let code = code.or_else(|| self.dap.event(&["exited"], Some(Duration::from_millis(150))).and_then(|e| e["body"]["exitCode"].as_i64()));
                self.flush();
                let text = match code { Some(0) => "the program ended".to_string(), Some(c) => format!("the program ended with code {c}"), None => "the program ended".into() };
                self.ui.up(move |r, _| r.ended(text));
                return;
            }
            // every thread that stopped at once
            let all = self.dap.req("threads", json!({})).unwrap_or_default();
            for id in all["threads"].as_array().into_iter().flatten().filter_map(|t| t["id"].as_u64()) {
                if !self.names.contains(&id) { self.names.push(id); }
            }
            let mut events = vec![event];
            let mut i = 0;
            while i < self.dap.events.len() {
                if self.dap.events[i]["event"] == "stopped" { events.push(self.dap.events.remove(i).unwrap()); } else { i += 1; }
            }
            let mut arrived: Option<(u64, String)> = None;
            for e in &events {
                let body = &e["body"];
                let thread = body["threadId"].as_u64().unwrap_or(0);
                if !self.names.contains(&thread) { self.names.push(thread); }
                let description = body["description"].as_str().unwrap_or("").to_string();
                if let Some(k) = description.strip_prefix("watchpoint ").and_then(|k| k.parse::<usize>().ok()) {
                    if self.written(k - 1, thread) { arrived = Some((thread, "this write".into())); }
                } else if let Some(ids) = body["hitBreakpointIds"].as_array().filter(|_| body["reason"] == "breakpoint" || body["reason"] == "function breakpoint" || body["reason"] == "step") {
                    for id in ids.iter().filter_map(Value::as_u64) {
                        if let Some(why) = self.hit(id, thread) { arrived = Some((thread, why)); }
                    }
                } else if body["reason"] == "step" {
                    arrived = arrived.or(Some((thread, "step".into())));
                } else if body["reason"] == "breakpoint" {
                } else if pausing {
                    arrived = Some((thread, "paused".into()));
                } else {
                    arrived = Some((thread, body["text"].as_str().filter(|t| !t.is_empty()).map(str::to_owned).unwrap_or(description)));
                }
            }
            let first = events[0]["body"]["threadId"].as_u64().unwrap_or(0);
            match arrived {
                None => {
                    if self.sent.elapsed() > Duration::from_millis(120) { self.flush(); }
                    // a command that came meanwhile (stop!)
                    if self.dap.cmds.iter().any(|c| matches!(c, Cmd::Quit)) { return; }
                    if self.dap.cmds.iter().any(|c| matches!(c, Cmd::Pause)) {
                        self.dap.cmds.clear();
                        if !self.arrive(first, "paused".into()) { return; }
                    }
                    let _ = self.dap.req("continue", json!({"threadId": first}));
                }
                Some((thread, why)) => {
                    pausing = false;
                    if !self.arrive(thread, why) { return; }
                }
            }
        }
    }

    fn flush(&mut self) {
        self.sent = Instant::now();
        let rows = std::mem::take(&mut self.rows);
        self.ui.up(move |r, _| r.rows.extend(rows));
    }

    fn frames(&mut self, thread: u64, vars: bool) -> Vec<Fr> {
        let mut frames = self.dap.frames(thread, 14);
        let own = frames.iter().position(|f| f.own).unwrap_or(0);
        frames.drain(..own.min(frames.len()));
        if vars {
            if let Some(top) = frames.first_mut() {
                let mut extra = Vec::new();
                for expr in self.plan.exprs.clone() {
                    if let Some(v) = self.dap.eval(&expr, top.id, 2) { extra.push(v); }
                }
                self.dap.load_vars(top, 2);
                if let Some(v) = top.vars.as_mut() { v.retain(|v| !extra.iter().any(|e: &Val| e.name == v.name)); extra.append(v); *v = extra; }
            }
        }
        frames
    }

    fn row(&mut self, kind: Kind, thread: u64, frames: Vec<Fr>, n: usize) {
        let text = match frames.first() { Some(f) => match &f.path { Some(p) => self.dap.line_text(&p.clone(), f.line).trim().to_string(), None => String::new() }, None => String::new() };
        let number = self.names.iter().position(|t| *t == thread).unwrap_or(0) + 1;
        self.total += 1;
        if self.total == MAX_ROWS { self.ui.up(|r, _| r.note = format!("only the first {MAX_ROWS} are kept")); }
        if self.total < MAX_ROWS { self.rows.push(Row { kind, n, thread: number, frames, text }); }
    }

    /// A breakpoint was hit: a line to note, the moment to reach, yours, or an owner's call.
    fn hit(&mut self, id: u64, thread: u64) -> Option<String> {
        if let Some((_, role)) = self.funcs.iter().find(|(i, _)| *i == id).cloned() {
            match role {
                Role::Print => {
                    self.outputs += 1;
                    if self.plan.prints {
                        let n = self.outputs;
                        self.rows.push(Row { kind: Kind::Output(String::new()), n, thread: 0, frames: vec![], text: String::new() });
                    }
                    if self.plan.until == Moment::Output(self.outputs) { return Some("it prints this".into()); }
                }
                Role::Entry(i) => {
                    let spec = self.specs()[i].clone();
                    let frames = self.dap.frames(thread, 1);
                    let sp = frames.first().and_then(|f| self.dap.req("evaluate", json!({"expression":"(unsigned long)$rsp","frameId":f.id,"context":"watch"})).ok()).and_then(|b| b["result"].as_str().map(str::to_owned));
                    if sp.as_deref() == Some(spec.owner.as_ref().unwrap().1.as_str()) {
                        // the memory belongs to this call from here on
                        let moment = matches!(&self.plan.until, Moment::Write(s, _) if *s == spec);
                        if !(moment && i == 0) {
                            self.rows.clear();
                            self.ui.up(|r, _| r.rows.clear());
                            self.total = 0;
                        }
                        self.last[i] = "?".into();
                    }
                }
            }
            return None;
        }
        let (_, path, line) = self.ids.iter().find(|(i, ..)| *i == id).cloned()?;
        if self.plan.record.contains(&Rec::Line(path.clone(), line)) {
            let frames = self.frames(thread, true);
            self.counts[1] += 1;
            self.row(Kind::Line, thread, frames, self.counts[1]);
        }
        if let Moment::Line(p, l, n) = &self.plan.until {
            if *p == path && *l == line {
                self.counts[0] += 1;
                if self.counts[0] == *n { return Some(format!("this line, time {n}")); }
            }
        }
        self.plan.breaks.contains(&(path, line)).then(|| "breakpoint".to_string())
    }

    /// The memory of the spec `k` was written. Whether that is the moment to reach.
    fn written(&mut self, k: usize, thread: u64) -> bool {
        let specs = self.specs();
        let Some(spec) = specs.get(k).cloned() else { return false };
        let mut frames = self.frames(thread, false);
        // the memory of a local belongs to other calls at other times: those aren't writes of it
        if let Some((name, _)) = &spec.owner {
            if !frames.iter().any(|f| f.raw["name"].as_str().unwrap_or("").split('(').next() == Some(name.as_str())) {
                self.last[k] = "?".into();
                return false;
            }
        }
        // the debugger stops after the write, maybe on the next line
        let mut at = (None, 0);
        if let Some(raw) = self.dap.frames(thread, 1).first() {
            if raw.own {
                if let Ok(body) = self.dap.req("evaluate", json!({"expression":"`image lookup -a $pc-1","frameId":raw.id,"context":"repl"})) {
                    let text = body["result"].as_str().unwrap_or("");
                    if let Some(line) = text.rsplit(" at ").next().and_then(|t| t.split(':').nth(1)).and_then(|l| l.trim().parse::<usize>().ok()) { at = (raw.path.clone(), line); }
                }
            }
        }
        if let (Some(_), Some(top)) = (&at.0, frames.first_mut()) { top.line = at.1; top.raw["line"] = json!(at.1); }
        let address = spec.data_id.split('/').next().unwrap_or("0").to_string();
        let size = spec.data_id.split('/').nth(1).unwrap_or("8").to_string();
        let plain = match size.as_str() { "1" => "char", "2" => "short", "4" => "int", _ => "long" };
        let mut new = None;
        if let Some(f) = self.dap.frames(thread, 1).first() {
            for ty in [spec.ty.as_str(), plain] {
                if ty.is_empty() || ty.contains("::") || ty.starts_with("*") { continue; }
                new = self.dap.eval(&format!("*({ty} *)0x{address}"), f.id, 1).map(|v| v.text);
                if new.is_some() { break; }
            }
        }
        let new = new.unwrap_or("?".into());
        let old = std::mem::replace(&mut self.last[k], new.clone());
        let moment = matches!(&self.plan.until, Moment::Write(s, _) if *s == spec) && k == 0;
        let mut here = false;
        if moment {
            self.counts[0] += 1;
            here = matches!(&self.plan.until, Moment::Write(_, n) if *n == self.counts[0]);
        }
        if self.plan.record.contains(&Rec::Writes(spec)) && (!moment || specs.len() == 1) {
            self.counts[1] += 1;
            let n = self.counts[1];
            self.row(Kind::Write { old, new }, thread, frames, n);
        }
        here
    }

    /// Stands at a stop: shows it, and answers until the program goes on. `false`: the run is over.
    fn arrive(&mut self, thread: u64, why: String) -> bool {
        self.flush();
        // a step into code that isn't yours goes back out
        if why == "step" {
            let frames = self.dap.frames(thread, 3);
            if frames.first().is_some_and(|f| !f.own) && frames.iter().skip(1).any(|f| f.own) {
                let _ = self.dap.req("stepOut", json!({"threadId": thread}));
                return true;
            }
        }
        if why != "paused" && !why.starts_with("signal") {
            if let Some((how, breaks)) = self.plan.replay.pop_front() {
                if self.plan.breaks != breaks { self.plan.breaks = breaks; self.breaks(); }
                let _ = self.dap.req(how, json!({"threadId": thread}));
                return true;
            }
        }
        if let Some(after) = self.plan.after.take() { if after != self.plan.breaks { self.plan.breaks = after; self.breaks(); } }
        let mut stop = self.dap.stop(&why, Some(thread), false);
        for t in &mut stop.threads { t.number = self.names.iter().position(|n| *n == t.id).unwrap_or(0) + 1; }
        let main = stop.threads.iter().map(|t| t.id).min().unwrap_or(0);
        if why == "paused" {
            // nobody's stop in particular: the first thread's
            stop.thread = stop.threads.iter().position(|t| t.id == main).unwrap_or(0);
        }
        for t in 0..stop.threads.len() {
            let own = stop.threads[t].own();
            if t == stop.thread || stop.threads.len() < 12 {
                if let Some(f) = stop.threads[t].frames.get_mut(own) { self.dap.load_vars(f, 2); }
            }
        }
        let show = stop.clone();
        let live = self.plan.live;
        self.ui.up(move |r, editor| r.stopped(editor, show, live));
        if !live { return false; }
        loop {
            let Some(cmd) = self.dap.cmds.pop_front() else {
                let _ = self.dap.event(&["terminated"], None);
                if self.dap.dead { self.ui.up(|r, _| r.ended("the debugger ended".into())); return false; }
                continue;
            };
            let id = stop.threads.get(stop.thread).map_or(thread, |t| t.id);
            match cmd {
                Cmd::Quit => return false,
                Cmd::Pause => {}
                Cmd::Breaks(b) => { self.plan.breaks = b; self.breaks(); }
                Cmd::Frame(t, f) => {
                    stop.thread = t;
                    if let Some(frame) = stop.threads.get_mut(t).and_then(|t| t.frames.get_mut(f)) {
                        self.dap.load_vars(frame, 2);
                        let vars = frame.vars.clone();
                        self.ui.up(move |r, editor| r.loaded(editor, t, f, vars));
                        self.dap_frame(f);
                    }
                }
                Cmd::Open(expr) => {
                    let frame = self.frame(&stop);
                    let v = frame.and_then(|f| self.dap.eval(&expr, f, 4));
                    self.ui.up(move |r, _| r.opened(expr, v));
                }
                Cmd::WhoWrote(expr) => {
                    let frame = self.frame(&stop);
                    let spec = frame.ok_or("no frame".to_string()).and_then(|f| self.spec(&expr, f, &stop));
                    self.ui.up(move |r, editor| r.ask_writes(editor, expr, spec));
                }
                Cmd::RunTo(path, line) => {
                    let mut all = self.plan.breaks.clone();
                    all.push((path.clone(), line));
                    let old = std::mem::replace(&mut self.plan.breaks, all);
                    self.breaks();
                    self.plan.breaks = old;
                    self.ids.iter_mut().for_each(|_| ());
                    self.plan.breaks.push((path, line));
                    let _ = self.dap.req("continue", json!({"threadId": id}));
                    return true;
                }
                Cmd::Resume(how) => {
                    self.ui.up(|r, _| r.running());
                    if let Err(err) = self.dap.req(how, json!({"threadId": id})) {
                        self.ui.up(move |r, _| r.note = err);
                    }
                    return true;
                }
            }
        }
    }

    fn dap_frame(&mut self, _f: usize) {}

    fn frame(&self, stop: &Stop) -> Option<u64> {
        let t = stop.threads.get(stop.thread)?;
        let at = super::SELECTED.load(std::sync::atomic::Ordering::Relaxed);
        t.frames.get(at).or(t.frames.first()).map(|f| f.id)
    }

    /// Where `expr` lives, and who owns that memory.
    fn spec(&mut self, expr: &str, frame: u64, stop: &Stop) -> Result<Spec, String> {
        for form in [expr.to_string(), expr.replace('.', "->")] {
            let Ok(value) = self.dap.req("evaluate", json!({"expression": form, "frameId": frame, "context":"watch"})) else { continue };
            if value["result"].as_str().unwrap_or("").contains("error:") { continue; }
            let ty = value["type"].as_str().unwrap_or("").to_string();
            let Ok(info) = self.dap.req("dataBreakpointInfo", json!({"name": format!("&({form})"), "frameId": frame})) else { continue };
            let Some(id) = info["dataId"].as_str() else { return Err(info["description"].as_str().unwrap_or("it isn't in memory").to_string()) };
            let size = self.dap.req("evaluate", json!({"expression": format!("(int)sizeof({form})"), "frameId": frame, "context":"watch"})).ok()
                .and_then(|b| b["result"].as_str().and_then(|s| s.parse::<usize>().ok())).unwrap_or(8);
            if ![1, 2, 4, 8].contains(&size) {
                return Err(format!("`{expr}` is {size} bytes: ask about one of its fields (8 bytes at most)"));
            }
            let address = id.split('/').next().unwrap_or("0").to_string();
            let mut owner = None;
            // on this stack: the innermost call whose frame holds it
            let at = u64::from_str_radix(&address, 16).unwrap_or(0);
            let frames = stop.threads.get(stop.thread).map(|t| t.frames.clone()).unwrap_or_default();
            let mut below = 0u64;
            for f in &frames {
                let sp = self.dap.req("evaluate", json!({"expression":"(unsigned long)$rsp","frameId":f.id,"context":"watch"})).ok().and_then(|b| b["result"].as_str().and_then(|s| s.parse::<u64>().ok())).unwrap_or(0);
                if below > 0 && at >= below && at < sp { break; }
                if f.own { owner = Some((f.raw["name"].as_str().unwrap_or("").split('(').next().unwrap_or("").to_string(), sp.to_string())); } else { owner = None; }
                below = sp;
                if at < sp { owner = None; break; }
            }
            let on_stack = frames.first().is_some_and(|_| at > 0x7ff0_0000_0000);
            return Ok(Spec { expr: expr.to_string(), data_id: format!("{address}/{size}"), ty, owner: owner.filter(|_| on_stack) });
        }
        Err(format!("`{expr}` has no value here"))
    }
}
