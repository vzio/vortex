//! ROUGH: a blocking client for lldb-dap, on a thread of its own, and what one stop holds.
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

pub enum In {
    Msg(Value),
    Cmd(Cmd),
    Eof,
}

#[derive(Debug, Clone)]
pub enum Cmd {
    Resume(&'static str),
    RunTo(PathBuf, usize),
    Pause,
    Breaks(Vec<(PathBuf, usize)>),
    /// thread index, frame index: load its variables
    Frame(usize, usize),
    Open(String),
    WhoWrote(String),
    Quit,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Val {
    pub name: String,
    pub text: String,
    pub kids: Vec<Val>,
}

#[derive(Debug, Clone, Default)]
pub struct Fr {
    pub id: u64,
    pub func: String,
    pub path: Option<PathBuf>,
    pub line: usize,
    pub own: bool,
    pub vars: Option<Vec<Val>>,
    pub raw: Value,
}

#[derive(Debug, Clone, Default)]
pub struct Th {
    pub id: u64,
    pub name: String,
    pub frames: Vec<Fr>,
    pub number: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Stop {
    pub why: String,
    pub threads: Vec<Th>,
    pub thread: usize,
}

impl Th {
    pub fn own(&self) -> usize {
        self.frames.iter().position(|f| f.own).unwrap_or(0)
    }
}

pub struct Dap {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<In>,
    seq: u64,
    pub events: VecDeque<Value>,
    pub cmds: VecDeque<Cmd>,
    pub root: PathBuf,
    pub files: HashMap<PathBuf, Vec<String>>,
    pub on_output: Box<dyn FnMut(String) + Send>,
    pub dead: bool,
}

impl Drop for Dap {
    fn drop(&mut self) {
        let _ = self.send("disconnect", json!({"terminateDebuggee": true}));
        std::thread::sleep(Duration::from_millis(60));
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct Launch {
    pub command: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub root: PathBuf,
}

impl Dap {
    pub fn start(launch: &Launch, tx: Sender<In>, rx: Receiver<In>) -> Result<Dap, String> {
        let mut child = Command::new(&launch.command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{}: {e}", launch.command))?;
        let stdin = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || {
            loop {
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    if out.read_line(&mut line).unwrap_or(0) == 0 {
                        let _ = tx.send(In::Eof);
                        return;
                    }
                    if let Some(n) = line.strip_prefix("Content-Length:") {
                        len = n.trim().parse().unwrap_or(0);
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                }
                let mut body = vec![0; len];
                if out.read_exact(&mut body).is_err() {
                    let _ = tx.send(In::Eof);
                    return;
                }
                if let Ok(v) = serde_json::from_slice(&body) {
                    if tx.send(In::Msg(v)).is_err() {
                        return;
                    }
                }
            }
        });
        let mut dap = Dap {
            child,
            stdin,
            rx,
            seq: 0,
            events: VecDeque::new(),
            cmds: VecDeque::new(),
            root: launch.root.clone(),
            files: HashMap::new(),
            on_output: Box::new(|_| {}),
            dead: false,
        };
        dap.req("initialize", json!({"adapterID":"vx","linesStartAt1":true,"columnsStartAt1":true,"pathFormat":"path"}))?;
        // FAKE: libstdbuf makes the program write a line at a time, so its output comes in order
        let mut env = Vec::new();
        for lib in ["/usr/libexec/coreutils/libstdbuf.so", "/usr/lib/coreutils/libstdbuf.so"] {
            if std::path::Path::new(lib).exists() {
                env = vec![format!("LD_PRELOAD={lib}"), "_STDBUF_O=L".to_string()];
                break;
            }
        }
        dap.send(
            "launch",
            json!({"program": launch.program, "args": launch.args, "cwd": launch.root, "env": env}),
        )?;
        dap.event(&["initialized"], Some(Duration::from_secs(20)))
            .ok_or("the adapter didn't start the program")?;
        Ok(dap)
    }

    pub fn send(&mut self, command: &str, arguments: Value) -> Result<u64, String> {
        self.seq += 1;
        let body = json!({"seq": self.seq, "type":"request","command":command,"arguments":arguments})
            .to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{}", body.len(), body)
            .and_then(|_| self.stdin.flush())
            .map_err(|e| e.to_string())?;
        Ok(self.seq)
    }

    fn take(&mut self, input: In) -> Option<Value> {
        match input {
            In::Cmd(cmd) => self.cmds.push_back(cmd),
            In::Eof => self.dead = true,
            In::Msg(v) => match v["type"].as_str() {
                Some("response") => return Some(v),
                Some("event") if v["event"] == "output" => {
                    let kind = v["body"]["category"].as_str().unwrap_or("");
                    if kind == "stdout" || kind == "stderr" {
                        (self.on_output)(v["body"]["output"].as_str().unwrap_or("").to_string());
                    }
                }
                Some("event") => self.events.push_back(v),
                _ => {}
            },
        }
        None
    }

    pub fn req(&mut self, command: &str, arguments: Value) -> Result<Value, String> {
        let seq = self.send(command, arguments)?;
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end && !self.dead {
            let Ok(input) = self.rx.recv_timeout(Duration::from_millis(200)) else {
                continue;
            };
            if let Some(v) = self.take(input) {
                if v["request_seq"] == seq {
                    if v["success"] == true {
                        return Ok(v["body"].clone());
                    }
                    let message = v["body"]["error"]["format"]
                        .as_str()
                        .or(v["message"].as_str())
                        .unwrap_or("failed");
                    return Err(message.lines().next().unwrap_or("").to_string());
                }
            }
        }
        Err(format!("no answer to {command}"))
    }

    /// The next event with one of `names`; `None` when time is up, the adapter died or a command
    /// came in.
    pub fn event(&mut self, names: &[&str], within: Option<Duration>) -> Option<Value> {
        let end = within.map(|w| Instant::now() + w);
        loop {
            while let Some(v) = self.events.pop_front() {
                if names.iter().any(|n| v["event"] == *n) {
                    return Some(v);
                }
            }
            if self.dead || (!self.cmds.is_empty() && within.is_none()) {
                return None;
            }
            if end.is_some_and(|end| Instant::now() > end) {
                return None;
            }
            if let Ok(input) = self.rx.recv_timeout(Duration::from_millis(100)) {
                self.take(input);
            }
        }
    }

    pub fn line_text(&mut self, path: &PathBuf, line: usize) -> String {
        self.files
            .entry(path.clone())
            .or_insert_with(|| {
                std::fs::read_to_string(path)
                    .unwrap_or_default()
                    .lines()
                    .map(str::to_owned)
                    .collect()
            })
            .get(line.saturating_sub(1))
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_breaks(&mut self, breaks: &[(PathBuf, usize)], known: &mut Vec<PathBuf>) -> Vec<(u64, PathBuf, usize)> {
        for (path, _) in breaks {
            if !known.contains(path) {
                known.push(path.clone());
            }
        }
        let mut ids = Vec::new();
        for path in known.clone() {
            let lines: Vec<usize> = breaks.iter().filter(|(p, _)| *p == path).map(|(_, l)| *l).collect();
            let asked: Vec<Value> = lines.iter().map(|l| json!({"line": l})).collect();
            if let Ok(body) = self.req("setBreakpoints", json!({"source":{"path":path},"breakpoints":asked})) {
                for (b, line) in body["breakpoints"].as_array().into_iter().flatten().zip(&lines) {
                    if b["verified"] == true {
                        ids.push((b["id"].as_u64().unwrap_or(0), path.clone(), b["line"].as_u64().unwrap_or(*line as u64) as usize));
                    }
                }
            }
        }
        ids
    }

    fn own_path(&self, path: &std::path::Path) -> bool {
        path.starts_with(&self.root) && path.exists()
    }

    pub fn frames(&mut self, thread: u64, levels: usize) -> Vec<Fr> {
        let Ok(body) = self.req("stackTrace", json!({"threadId":thread,"startFrame":0,"levels":levels})) else {
            return Vec::new();
        };
        body["stackFrames"].as_array().into_iter().flatten().map(|f| {
            let path = f["source"]["path"].as_str().map(PathBuf::from);
            let func = f["name"].as_str().unwrap_or("?");
            Fr {
                id: f["id"].as_u64().unwrap_or(0),
                func: short_func(func),
                own: path.as_deref().is_some_and(|p| self.own_path(p)),
                path,
                line: f["line"].as_u64().unwrap_or(0) as usize,
                vars: None,
                raw: f.clone(),
            }
        }).collect()
    }

    pub fn stop(&mut self, why: &str, thread: Option<u64>, only: bool) -> Stop {
        let list = self.req("threads", json!({})).unwrap_or_default();
        let mut stop = Stop { why: why.to_string(), ..Default::default() };
        for t in list["threads"].as_array().into_iter().flatten() {
            let id = t["id"].as_u64().unwrap_or(0);
            if only && Some(id) != thread {
                continue;
            }
            let frames = self.frames(id, 40);
            if Some(id) == thread {
                stop.thread = stop.threads.len();
            }
            stop.threads.push(Th { id, name: t["name"].as_str().unwrap_or("").to_string(), frames, number: 0 });
        }
        stop
    }

    pub fn load_vars(&mut self, frame: &mut Fr, depth: usize) {
        if frame.vars.is_some() {
            return;
        }
        let mut vars = Vec::new();
        if let Ok(scopes) = self.req("scopes", json!({"frameId": frame.id})) {
            for scope in scopes["scopes"].as_array().into_iter().flatten() {
                let name = scope["name"].as_str().unwrap_or("").to_lowercase();
                if name.contains("local") || name.contains("arg") {
                    let r = scope["variablesReference"].as_u64().unwrap_or(0);
                    vars = self.kids(r, depth, 60);
                }
            }
        }
        // what the line itself says: `c->window`, `q->lock`, `slots[at]`, globals
        if let Some(path) = frame.path.clone().filter(|_| frame.own) {
            let text = self.line_text(&path, frame.line);
            let mut extra = Vec::new();
            for expr in expressions(&text) {
                if vars.iter().chain(&extra).any(|v: &Val| v.name == expr) {
                    continue;
                }
                if let Some(v) = self.eval(&expr, frame.id, 1) {
                    extra.push(v);
                }
            }
            extra.append(&mut vars);
            vars = extra;
        }
        frame.vars = Some(vars);
    }

    pub fn eval(&mut self, expr: &str, frame: u64, depth: usize) -> Option<Val> {
        // Rust's `self.len` is C++'s `self->len` to lldb
        for form in [expr.to_string(), expr.replace('.', "->")] {
            if let Ok(body) = self.req("evaluate", json!({"expression": form, "frameId": frame, "context": "watch"})) {
                let result = body["result"].as_str().unwrap_or("");
                if result.is_empty() || result.starts_with("error:") || result.contains("<error") {
                    continue;
                }
                let r = body["variablesReference"].as_u64().unwrap_or(0);
                return Some(self.val(expr.to_string(), result, r, depth));
            }
        }
        None
    }

    fn val(&mut self, name: String, value: &str, reference: u64, depth: usize) -> Val {
        let kids = if reference > 0 && depth > 0 && !is_null(value) { self.kids(reference, depth - 1, 24) } else { Vec::new() };
        let name = if name == "<null>" { "(unnamed)".to_string() } else { name };
        Val { name, text: summary(value, &kids), kids }
    }

    fn kids(&mut self, reference: u64, depth: usize, max: usize) -> Vec<Val> {
        if reference == 0 {
            return Vec::new();
        }
        let Ok(body) = self.req("variables", json!({"variablesReference": reference, "start":0, "count": max})) else {
            return Vec::new();
        };
        let items: Vec<(String, String, u64)> = body["variables"].as_array().into_iter().flatten().take(max).map(|v| (
            v["name"].as_str().unwrap_or("").to_string(),
            v["value"].as_str().unwrap_or("").to_string(),
            v["variablesReference"].as_u64().unwrap_or(0),
        )).collect();
        items.into_iter()
            .filter(|(n, ..)| !n.starts_with("$__") && !n.starts_with("[raw"))
            .map(|(n, v, r)| self.val(n, &v, r, depth)).collect()
    }
}

fn is_null(value: &str) -> bool {
    value.starts_with("0x") && value.trim_start_matches("0x").split(' ').next().is_some_and(|h| h.chars().all(|c| c == '0'))
}

fn short_func(name: &str) -> String {
    // `w::Ring::push::h0123` -> `Ring::push`
    let name = name.split('(').next().unwrap_or(name);
    let mut parts: Vec<&str> = name.split("::").collect();
    if parts.last().is_some_and(|p| p.len() == 17 && p.starts_with('h')) {
        parts.pop();
    }
    if parts.len() > 2 {
        parts = parts.split_off(parts.len() - 2);
    }
    parts.join("::")
}

/// One line for a value: `{3, 5, 8}`, `{key "disk", value "10"}`, `→ {..}` for a pointer.
fn summary(value: &str, kids: &[Val]) -> String {
    let value = value.trim();
    if is_null(value) {
        return "NULL".into();
    }
    let pointer = value.starts_with("0x");
    let quoted = value.find('"').map(|at| clean(&value[at..]));
    if let Some(text) = quoted {
        return text;
    }
    let opaque = value.contains(" @ 0x") || pointer || value.starts_with("size=") || value.is_empty();
    if !opaque {
        return cut(value, 40);
    }
    let short = |v: &str| v.trim_start_matches("0x").trim_start_matches('0').chars().rev().take(5).collect::<Vec<_>>().into_iter().rev().collect::<String>();
    let at = if pointer { format!("→{}", short(value)) } else { String::new() };
    if kids.is_empty() || (kids.len() == 1 && kids[0].name.starts_with('*') && kids[0].text.starts_with('→')) {
        return if pointer { at } else { cut(value, 30) };
    }
    if kids.len() == 1 && kids[0].name.starts_with('*') {
        return format!("{at} {}", cut(&kids[0].text, 60));
    }
    let array = kids[0].name.starts_with('[');
    if kids.iter().all(|k| k.name.starts_with('_')) {
        return if pointer { at } else { "{…}".into() };
    }
    let mut parts = Vec::new();
    for kid in kids.iter().take(if array { 24 } else { 9 }) {
        let text = cut(&kid.text, 26);
        let text = if text.starts_with('→') { text.split(' ').next().unwrap_or("→").to_string() } else { text };
        parts.push(if array { text } else { format!("{} {}", kid.name, text) });
    }
    if kids.len() > parts.len() {
        parts.push("…".into());
    }
    let body = format!("{{{}}}", parts.join(", "));
    if at.is_empty() { body } else { format!("{at} {body}") }
}

fn clean(text: &str) -> String {
    let inner = text.trim_start_matches('"');
    let end = inner.find("\\0").or(inner.rfind('"')).unwrap_or(inner.len());
    format!("\"{}\"", cut(&inner[..end], 40))
}

pub fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max { return text.to_string(); }
    text.chars().take(max - 1).chain(['…']).collect()
}

const WORDS: &[&str] = &["if","for","while","return","int","char","unsigned","struct","const","else","let","mut","fn","sizeof","static","void","NULL","long","size_t","self","true","false","break","continue","switch","case"];

/// The names on a line, and the paths through them: `it->prev->next`, `self.slots`, `ids[i]`.
pub fn expressions(line: &str) -> Vec<String> {
    let code = line.split("//").next().unwrap_or("").split("/*").next().unwrap_or("");
    let c: Vec<char> = code.chars().collect();
    let ident = |ch: char| ch.is_alphanumeric() || ch == '_';
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    let mut quoted = false;
    while i < c.len() {
        if c[i] == '"' && (i == 0 || c[i - 1] != '\\') { quoted = !quoted; i += 1; continue; }
        if quoted || !(c[i].is_alphabetic() || c[i] == '_') { i += 1; while i < c.len() && i > 0 && ident(c[i]) && ident(c[i-1]) { i += 1; } continue; }
        let start = i;
        while i < c.len() && ident(c[i]) { i += 1; }
        let mut whole = i;
        loop {
            let sep = if i < c.len() && c[i] == '.' { 1 } else if i + 1 < c.len() && c[i] == '-' && c[i + 1] == '>' { 2 } else { 0 };
            if sep > 0 && i + sep < c.len() && (c[i + sep].is_alphabetic() || c[i + sep] == '_') {
                i += sep;
                while i < c.len() && ident(c[i]) { i += 1; }
                if i < c.len() && c[i] == '(' { break; }
                whole = i;
            } else if i < c.len() && c[i] == '[' {
                let Some(close) = c[i..].iter().position(|ch| *ch == ']') else { break };
                if c[i + 1..i + close].iter().any(|ch| *ch == '(' || *ch == '[' || *ch == '\'') { break; }
                i += close + 1;
                whole = i;
            } else { break; }
        }
        let text: String = c[start..whole].iter().collect();
        if !WORDS.contains(&text.as_str()) && !(whole < c.len() && c[whole] == '(') && !out.contains(&text) && (text.contains(['.', '>', '[']) || !text.chars().all(|ch| ch.is_uppercase() || ch == '_')) {
            out.push(text);
        }
        i = i.max(whole);
    }
    out
}
