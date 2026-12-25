//! A language server with nothing to say but plenty of it, or slow to say it: the xtask binary run
//! as `bench-editor-lsp MODE`.
//!
//! `fast` answers at once and publishes 5,000 diagnostics; `slow` answers `initialize` at once and
//! everything else after ten seconds; `never` answers `initialize` only; `noinit` nothing at all.

use std::{
    io::{self, BufRead, Write},
    thread,
    time::Duration,
};

use serde_json::{json, Value};

use crate::DynError;

const DIAGNOSTICS: usize = 5_000;
const SLOW: Duration = Duration::from_secs(10);

fn send(message: &Value) {
    let body = message.to_string();
    let mut out = io::stdout().lock();
    let _ = write!(out, "Content-Length: {}\r\n\r\n{body}", body.len());
    let _ = out.flush();
}

fn read(input: &mut impl BufRead) -> Option<Value> {
    let mut length = 0;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if let Some(value) = line.strip_prefix("Content-Length:") {
            length = value.trim().parse().ok()?;
        } else if line.trim().is_empty() {
            break;
        }
    }
    let mut body = vec![0; length];
    input.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn range(line: u64, from: u64, to: u64) -> Value {
    json!({"start": {"line": line, "character": from}, "end": {"line": line, "character": to}})
}

fn publish(uri: &str) {
    let diagnostics: Vec<Value> = (0..DIAGNOSTICS as u64)
        .map(|n| {
            json!({
                "range": range(n * 4 + 1, 0, 3),
                "severity": n % 4 + 1,
                "source": "bench",
                "message": format!("benchdiag {n} is not what was expected here"),
            })
        })
        .collect();
    send(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": {"uri": uri, "diagnostics": diagnostics},
    }));
}

fn result(method: &str, params: &Value) -> Value {
    let uri = &params["textDocument"]["uri"];
    match method {
        "initialize" => json!({"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": 2,
            "hoverProvider": true,
            "definitionProvider": true,
            "completionProvider": {"triggerCharacters": ["."]},
            "inlayHintProvider": true,
            "documentFormattingProvider": true,
        }}),
        "textDocument/hover" => json!({"contents": "BENCHHOVER"}),
        "textDocument/definition" => json!({"uri": uri, "range": range(500, 0, 0)}),
        "textDocument/completion" => (0..200)
            .map(|n| json!({"label": format!("benchitem{n}")}))
            .collect(),
        "textDocument/inlayHint" => {
            let line = |end: &str| params["range"][end]["line"].as_u64().unwrap_or(0);
            (line("start")..line("end").min(line("start") + 5_000))
                .map(|line| json!({"position": {"line": line, "character": 0}, "label": "hint:"}))
                .collect()
        }
        "textDocument/formatting" => json!([]),
        _ => Value::Null,
    }
}

pub fn serve(mode: &str) -> Result<(), DynError> {
    let mut input = io::stdin().lock();
    // the end of the input ends the process, answers still waiting and all
    while let Some(message) = read(&mut input) {
        let method = message["method"].as_str().unwrap_or("").to_string();
        if method == "exit" {
            break;
        }
        let params = message["params"].clone();
        let Some(id) = message.get("id").cloned() else {
            let opened = matches!(
                method.as_str(),
                "textDocument/didOpen" | "textDocument/didChange"
            );
            if opened && mode == "fast" {
                publish(params["textDocument"]["uri"].as_str().unwrap_or(""));
            }
            continue;
        };
        // an answer to a request of ours, of which there are none
        if method.is_empty() {
            continue;
        }
        let initialize = method == "initialize";
        if mode == "noinit" || (mode == "never" && !initialize) {
            continue;
        }
        let answer = json!({"jsonrpc": "2.0", "id": id, "result": result(&method, &params)});
        if mode == "slow" && !initialize {
            thread::spawn(move || {
                thread::sleep(SLOW);
                send(&answer);
            });
        } else {
            send(&answer);
        }
    }
    Ok(())
}
