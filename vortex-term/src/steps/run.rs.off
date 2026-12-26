//! ROUGH: what ran. The program isn't changed: a debugger is asked to note, at the lines of the
//! steps that are shown, that it was there, and what the condition was. It knows only Go's
//! tests: a rough version.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::ask::{post, Post, Said};

/// A line to watch: its file, its number (from 0), and what to say the value of.
pub type Watch = (PathBuf, usize, Option<String>);

#[derive(Default, Clone)]
pub struct Run {
    pub test: String,
    pub error: Option<String>,
    /// How often the program was at the line, and the values it had there.
    pub hits: HashMap<(PathBuf, usize), Vec<Option<String>>>,
    /// The lines the debugger could watch.
    pub watched: usize,
    pub took: Duration,
}

/// Go's tests under `root`: the name and the folder.
pub fn tests(root: &Path, near: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for entry in ignore::WalkBuilder::new(root).build().flatten() {
        if entry.path().to_string_lossy().ends_with("_test.go") {
            for line in std::fs::read_to_string(entry.path()).unwrap_or_default().lines() {
                if let Some((name, _)) = line.strip_prefix("func Test").and_then(|rest| rest.split_once('(')) {
                    out.push((format!("Test{name}"), entry.path().parent().unwrap_or(root).to_path_buf()));
                }
            }
        }
    }
    out.sort_by_key(|(name, dir)| (Some(dir.as_path()) != near.parent(), name.clone()));
    out
}

struct Link {
    out: TcpStream,
    from: BufReader<TcpStream>,
    seq: u64,
}

impl Link {
    fn send(&mut self, command: &str, arguments: Value) -> Option<u64> {
        self.seq += 1;
        let text = json!({"seq": self.seq, "type": "request", "command": command, "arguments": arguments}).to_string();
        write!(self.out, "Content-Length: {}\r\n\r\n{text}", text.len()).ok()?;
        Some(self.seq)
    }

    fn read(&mut self) -> Option<Value> {
        let mut size = 0;
        loop {
            let mut line = String::new();
            if self.from.read_line(&mut line).ok()? == 0 {
                return None;
            }
            match line.trim() {
                "" => break,
                line => size = line.split_once(": ").and_then(|(_, size)| size.parse().ok()).unwrap_or(size),
            }
        }
        let mut text = vec![0; size];
        self.from.read_exact(&mut text).ok()?;
        serde_json::from_slice(&text).ok()
    }

    fn until(&mut self, is: impl Fn(&Value) -> bool) -> Option<Value> {
        loop {
            let message = self.read()?;
            if is(&message) {
                return Some(message);
            }
            if message["success"] == false {
                return Some(message);
            }
        }
    }
}

pub fn start(dir: PathBuf, test: String, watch: Vec<Watch>, to: Post) {
    std::thread::spawn(move || {
        let from = Instant::now();
        let port = 40000 + std::process::id() % 9000;
        let child = Command::new("dlv").args(["dap", &format!("--listen=127.0.0.1:{port}")]).current_dir(&dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(_) => {
                return post(&to, Said::Run(Run { test, error: Some("dlv, the debugger of Go, isn't installed".into()), ..Run::default() }));
            }
        };
        let mut run = follow(port, &dir, &test, &watch).unwrap_or_else(|| Run { error: Some("the debugger went away".into()), ..Run::default() });
        let _ = child.kill();
        let _ = child.wait();
        // (the debugger leaves the program that it built)
        let _ = std::fs::remove_file(built(port));
        run.test = test;
        run.took = from.elapsed();
        post(&to, Said::Run(run));
    });
}

/// Where the test is built: not in the repository.
fn built(port: u32) -> PathBuf {
    std::env::temp_dir().join(format!("vortex-flow-{port}.test"))
}

fn follow(port: u32, dir: &Path, test: &str, watch: &[Watch]) -> Option<Run> {
    let mut run = Run::default();
    let stream = (0..50).find_map(|_| {
        std::thread::sleep(Duration::from_millis(100));
        TcpStream::connect(("127.0.0.1", port as u16)).ok()
    })?;
    stream.set_read_timeout(Some(Duration::from_secs(120))).ok()?;
    let mut link = Link { out: stream.try_clone().ok()?, from: BufReader::new(stream), seq: 0 };
    let id = link.send("initialize", json!({"adapterID": "go", "linesStartAt1": true, "columnsStartAt1": true}))?;
    link.until(|it| it["request_seq"] == id)?;
    link.send("launch", json!({"mode": "test", "program": dir, "args": ["-test.run", format!("^{test}$"), "-test.count=1"], "stopOnEntry": false, "output": built(port)}))?;
    let started = link.until(|it| it["event"] == "initialized")?;
    if started["success"] == false {
        run.error = Some(started["body"]["error"]["format"].as_str().unwrap_or("it doesn't build").lines().next().unwrap_or_default().to_string());
        return Some(run);
    }
    let mut files: HashMap<&PathBuf, Vec<Value>> = HashMap::new();
    for (at, (path, line, value)) in watch.iter().enumerate() {
        let value = value.as_ref().map(|value| format!("{{{value}}}")).unwrap_or_default();
        files.entry(path).or_default().push(json!({"line": line + 1, "logMessage": format!("@@{at}@{value}")}));
    }
    for (path, points) in files {
        let id = link.send("setBreakpoints", json!({"source": {"path": path}, "breakpoints": points}))?;
        let answer = link.until(|it| it["request_seq"] == id)?;
        run.watched += answer["body"]["breakpoints"].as_array().map_or(0, |points| points.iter().filter(|point| point["verified"] == true).count());
    }
    link.send("configurationDone", json!({}))?;
    while let Some(message) = link.read() {
        if message["event"] == "terminated" {
            break;
        }
        if message["event"] == "stopped" {
            link.send("continue", json!({"threadId": message["body"]["threadId"]}))?;
        }
        let Some(text) = message["body"]["output"].as_str().filter(|_| message["event"] == "output") else { continue };
        let Some((at, value)) = text.split_once("@@").and_then(|(_, rest)| rest.split_once('@')) else { continue };
        let Some((path, line, _)) = at.parse::<usize>().ok().and_then(|at| watch.get(at)) else { continue };
        let value = value.lines().next().unwrap_or_default();
        let value = (!value.is_empty() && !value.starts_with("{eval err")).then(|| value.to_string());
        let hits = run.hits.entry((path.clone(), *line)).or_default();
        if hits.len() < 1000 {
            hits.push(value);
        }
    }
    Some(run)
}
