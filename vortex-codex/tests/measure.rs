//! Measures what a language server gives Codex and what it costs, on a real repository (not a
//! test: it is ignored, and needs the server on `PATH` and the repository on disk). It asks
//! through `vortex_codex::lsp`, the map's own requests, on the editor's LSP client.
//!
//! ```sh
//! CODEX_MEASURE_REPO=/path/to/repo CODEX_MEASURE_LANGUAGE=rust \
//!   cargo test -p vortex-codex --release --test measure -- --ignored --nocapture
//! ```
//!
//! Optional: `CODEX_MEASURE_FILES` (files sampled for the per-request numbers, default 150),
//! `CODEX_MEASURE_ALL` (files whose imports are all resolved, to time the whole repository's
//! folder graph, default 1500; more files are extrapolated), `CODEX_MEASURE_FOCUS` (the file whose
//! functions and folder are timed as levels; default the sampled file with the most functions),
//! `CODEX_MEASURE_CONCURRENCY` (requests in flight for the level totals, default 8),
//! `CODEX_MEASURE_READY` (seconds to wait for indexing, default 900), `CODEX_MEASURE_REFERENCES`
//! (references and type hierarchies asked in the sample, each, default 30),
//! `CODEX_MEASURE_BUDGET` (seconds the sample may take before it stops, default 600; requests
//! time out after the server's `timeout`, 20 s by default, and count as failed),
//! `CODEX_MEASURE_OUT` (a
//! JSON report), `CODEX_MEASURE_CONFIG` (TOML merged over the built-in `languages.toml`),
//! `CODEX_MEASURE_GRAPH` (writes the map's graph in the layout crate's text format: every file's
//! imports resolved, and the symbols and calls of the files `CODEX_MEASURE_GRAPH_FOCUS` lists,
//! comma-separated; the snapshots' fixture is made this way).
//!
//! Steps: scan the repository (files and lines); start the language's first server; wait until it
//! is ready (initialized, then no work-done progress running for 3 s, after the first file is
//! open); then, on a deterministic sample of the files, time `documentSymbol`, go-to-definition of
//! every import the tags query finds, `prepareCallHierarchy` + `outgoingCalls` per function,
//! `references` and type hierarchy for a few symbols; then the levels' totals: the whole
//! repository's imports (the folder graph), one folder's (its file graph), one file's calls (its
//! function graph); then the layout. Memory is the resident size of the server's process tree;
//! the session cache's is `Model::memory` (`memory_*_kb` in the layout report, and the graph's).

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use futures_util::{stream, StreamExt};
use parking_lot::Mutex;
use serde_json::{json, Value};
use vortex_codex::lsp::{self as asks, Ask};
use vortex_codex::model::{Model, NodeKind, Symbol, Target};
use vortex_codex::{scan, syntax};
use vortex_core::syntax::Loader;
use vortex_core::Rope;
use vortex_lsp::{jsonrpc, lsp, Call, Client};

fn env<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

/// Latencies of one kind of request.
#[derive(Default)]
struct Times {
    ms: Vec<f64>,
    failed: usize,
}

impl Times {
    fn add(&mut self, took: Duration) {
        self.ms.push(took.as_secs_f64() * 1000.0);
    }

    fn summary(&self) -> Value {
        let mut ms = self.ms.clone();
        ms.sort_by(f64::total_cmp);
        let at = |q: f64| {
            if ms.is_empty() {
                0.0
            } else {
                ms[((ms.len() - 1) as f64 * q).round() as usize]
            }
        };
        let total: f64 = ms.iter().sum();
        json!({
            "count": ms.len(),
            "failed": self.failed,
            "median_ms": round(at(0.5)),
            "p90_ms": round(at(0.9)),
            "p99_ms": round(at(0.99)),
            "max_ms": round(at(1.0)),
            "total_ms": round(total),
        })
    }
}

fn round(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// The work-done progress the server reports, to tell when it is ready.
#[derive(Default)]
struct Progress {
    active: HashSet<String>,
    last: Option<Instant>,
    begun: usize,
    titles: Vec<String>,
}

fn token(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Answers what the server asks (configuration, progress tokens, registrations) as the editor
/// does, and records its progress.
fn pump(registry: &mut vortex_lsp::Registry, client: Arc<Client>, progress: Arc<Mutex<Progress>>) {
    let mut incoming = std::mem::take(&mut registry.incoming);
    tokio::spawn(async move {
        while let Some((_, call)) = incoming.next().await {
            match call {
                Call::MethodCall(call) => {
                    let params: Value = serde_json::to_value(&call.params).unwrap_or(Value::Null);
                    let result = match call.method.as_str() {
                        "workspace/configuration" => {
                            let items = params["items"].as_array().cloned().unwrap_or_default();
                            Value::Array(
                                items
                                    .iter()
                                    .map(|item| {
                                        let mut config = client.config().unwrap_or(Value::Null);
                                        if let Some(section) = item["section"].as_str() {
                                            for part in section.split('.').filter(|p| !p.is_empty())
                                            {
                                                config = config
                                                    .get(part)
                                                    .cloned()
                                                    .unwrap_or(Value::Null);
                                            }
                                        }
                                        config
                                    })
                                    .collect(),
                            )
                        }
                        "workspace/workspaceFolders" => json!([{
                            "uri": lsp::Url::from_directory_path(std::env::current_dir().unwrap()).unwrap(),
                            "name": "repo",
                        }]),
                        _ => Value::Null,
                    };
                    let _ = client.reply(call.id, Ok(result));
                }
                Call::Notification(notification) if notification.method == "$/progress" => {
                    let params: Value =
                        serde_json::to_value(&notification.params).unwrap_or(Value::Null);
                    let token = token(&params["token"]);
                    let mut progress = progress.lock();
                    progress.last = Some(Instant::now());
                    match params["value"]["kind"].as_str() {
                        Some("begin") => {
                            progress.begun += 1;
                            if let Some(title) = params["value"]["title"].as_str() {
                                if !progress.titles.iter().any(|t| t == title) {
                                    progress.titles.push(title.to_string());
                                }
                            }
                            progress.active.insert(token);
                        }
                        Some("end") => {
                            progress.active.remove(&token);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    });
}

/// The resident memory of `pid` and its descendants, in MB.
fn tree_rss(pid: u32) -> f64 {
    let mut children: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut rss: BTreeMap<u32, u64> = BTreeMap::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Ok(id) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(status) = std::fs::read_to_string(entry.path().join("status")) else {
            continue;
        };
        let field = |name: &str| {
            status
                .lines()
                .find(|line| line.starts_with(name))
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse::<u64>().ok())
        };
        if let Some(parent) = field("PPid:") {
            children.entry(parent as u32).or_default().push(id);
        }
        rss.insert(id, field("VmRSS:").unwrap_or(0));
    }
    let mut total = 0;
    let mut stack = vec![pid];
    while let Some(id) = stack.pop() {
        total += rss.get(&id).copied().unwrap_or(0);
        stack.extend(children.get(&id).into_iter().flatten());
    }
    total as f64 / 1024.0
}

/// The language server's process: our child (the client spawns it) running `command`.
fn server_pid(command: &str) -> Option<u32> {
    let me = std::process::id();
    let name = Path::new(command)
        .file_name()?
        .to_string_lossy()
        .into_owned();
    for entry in std::fs::read_dir("/proc").ok()?.flatten() {
        let Ok(id) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let status = std::fs::read_to_string(entry.path().join("status")).unwrap_or_default();
        let parent = status
            .lines()
            .find(|line| line.starts_with("PPid:"))
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse::<u32>().ok());
        let cmdline = std::fs::read_to_string(entry.path().join("cmdline")).unwrap_or_default();
        if parent == Some(me) && cmdline.contains(&name) {
            return Some(id);
        }
    }
    None
}

struct Opened {
    uri: lsp::Url,
}

fn open(client: &Client, path: &Path, language_id: &str) -> Option<(Opened, Rope)> {
    let text = std::fs::read_to_string(path).ok()?;
    let rope = Rope::from(text.as_str());
    let uri = lsp::Url::from_file_path(path).ok()?;
    client.text_document_did_open(uri.clone(), 0, &rope, language_id.to_string());
    Some((Opened { uri }, rope))
}

fn close(client: &Client, opened: Opened) {
    client.text_document_did_close(lsp::TextDocumentIdentifier { uri: opened.uri });
}

fn count_symbols(symbols: &[Symbol], callables: &mut usize, containers: &mut usize) -> usize {
    symbols
        .iter()
        .map(|symbol| {
            *callables += symbol.callable as usize;
            *containers += (symbol.container && !symbol.children.is_empty()) as usize;
            1 + count_symbols(&symbol.children, callables, containers)
        })
        .sum()
}

fn flatten<'a>(symbols: &'a [Symbol], out: &mut Vec<&'a Symbol>) {
    for symbol in symbols {
        out.push(symbol);
        flatten(&symbol.children, out);
    }
}

/// The loader: the built-in `languages.toml`, the measurement's overlay merged over it.
fn loader() -> Loader {
    let mut config = vortex_loader::config::default_lang_config();
    // flycheck (`cargo check` on save) is not Codex's cost, and writes a target directory
    let mut overlay: toml::Value =
        toml::from_str("[language-server.rust-analyzer.config]\ncheckOnSave = false\n").unwrap();
    if let Ok(extra) = std::env::var("CODEX_MEASURE_CONFIG") {
        let extra: toml::Value = toml::from_str(&extra).expect("CODEX_MEASURE_CONFIG");
        overlay = vortex_loader::merge_toml_values(overlay, extra, 3);
    }
    config = vortex_loader::merge_toml_values(config, overlay, 3);
    Loader::new(config.try_into().expect("languages.toml")).expect("loader")
}

/// How fast the import passes go: files at a time, and the time after which no file is started.
#[derive(Clone, Copy)]
struct Pace {
    concurrency: usize,
    budget: Duration,
}

/// Resolves the imports of `files`, `pace.concurrency` files at a time; the import latencies,
/// the sites, where they resolved to, and how many files were done within the budget.
async fn resolve_imports(
    client: &Client,
    loader: &Loader,
    root: &Path,
    files: &[PathBuf],
    language_id: &str,
    roots: asks::Roots<'_>,
    Pace {
        concurrency,
        budget,
    }: Pace,
) -> (Times, usize, usize, usize, HashSet<String>, usize) {
    let encoding = client.offset_encoding();
    let start = Instant::now();
    // files are started until the budget is spent
    let results: Vec<(Times, usize, usize, usize, Vec<String>)> = stream::iter(files.iter())
        .take_while(|_| std::future::ready(start.elapsed() < budget))
        .map(|path| async move {
            let mut times = Times::default();
            let (mut sites_count, mut in_repo, mut outside) = (0, 0, 0);
            let mut dependencies = Vec::new();
            let Some((opened, rope)) = open(client, path, language_id) else {
                return (times, 0, 0, 0, dependencies);
            };
            let sites = syntax::sites(loader, path, &rope, encoding).unwrap_or_default();
            sites_count += sites.imports.len();
            for site in &sites.imports {
                let start = Instant::now();
                match asks::definition(client, &opened.uri, site.at).await {
                    Ok(locations) => {
                        times.add(start.elapsed());
                        match locations
                            .iter()
                            .find_map(|location| asks::target(root, location, roots, None))
                        {
                            Some(Target::File { .. }) => in_repo += 1,
                            Some(Target::Dependency { name, .. }) => {
                                outside += 1;
                                dependencies.push(name);
                            }
                            None => {}
                        }
                    }
                    Err(_) => times.failed += 1,
                }
            }
            close(client, opened);
            (times, sites_count, in_repo, outside, dependencies)
        })
        .buffer_unordered(concurrency.max(1))
        .collect()
        .await;
    let done = results.len();
    let mut all = Times::default();
    let (mut sites, mut in_repo, mut outside) = (0, 0, 0);
    let mut dependencies = HashSet::new();
    for (times, s, i, o, deps) in results {
        all.ms.extend(times.ms);
        all.failed += times.failed;
        sites += s;
        in_repo += i;
        outside += o;
        dependencies.extend(deps);
    }
    (all, sites, in_repo, outside, dependencies, done)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn measure() {
    let Ok(repo) = std::env::var("CODEX_MEASURE_REPO") else {
        eprintln!("CODEX_MEASURE_REPO is not set: nothing measured");
        return;
    };
    let language: String = env("CODEX_MEASURE_LANGUAGE", "rust".to_string());
    let sample_size: usize = env("CODEX_MEASURE_FILES", 150);
    let all_limit: usize = env("CODEX_MEASURE_ALL", 1500);
    let concurrency: usize = env("CODEX_MEASURE_CONCURRENCY", 8);
    let ready_limit = Duration::from_secs(env("CODEX_MEASURE_READY", 900));
    let reference_limit: usize = env("CODEX_MEASURE_REFERENCES", 30);
    let sample_budget = Duration::from_secs(env("CODEX_MEASURE_BUDGET", 600));
    let pace = Pace {
        concurrency,
        budget: sample_budget,
    };
    let root = std::fs::canonicalize(&repo).expect("repository");
    std::env::set_current_dir(&root).expect("cd into the repository");
    let mut report = serde_json::Map::new();
    report.insert("repo".into(), json!(root.display().to_string()));
    report.insert("language".into(), json!(language));

    // 1. the repository at once
    let loader = Arc::new(ArcSwap::from_pointee(loader()));
    let start = Instant::now();
    let model = scan::scan(&root, &loader.load());
    let scanned = start.elapsed();
    // again, with the grammars and tags queries the first walk compiled: what opening Codex
    // costs once the editor has used these languages
    let start = Instant::now();
    let _ = scan::scan(&root, &loader.load());
    let warm = start.elapsed();
    let files: Vec<PathBuf> = model
        .files()
        .filter(|&id| {
            matches!(&model.node(id).kind, NodeKind::File { language: Some(l), code: true } if *l == language)
        })
        .map(|id| root.join(model.path(id)))
        .collect();
    let lines: u64 = model.files().map(|id| model.node(id).lines as u64).sum();
    println!(
        "SCAN {} files ({} of {language}), {lines} lines of code, {} ms ({} ms warm)",
        model.files().count(),
        files.len(),
        scanned.as_millis(),
        warm.as_millis()
    );
    report.insert(
        "scan".into(),
        json!({"files": model.files().count(), "language_files": files.len(), "lines": lines, "ms": scanned.as_millis(), "warm_ms": warm.as_millis()}),
    );
    assert!(!files.is_empty(), "no {language} files");

    // 2. the server, until it is ready
    let lang = loader
        .load()
        .language_for_name(language.clone())
        .expect("language");
    let config = loader.load().language(lang).config().clone();
    let language_id = config
        .language_server_language_id
        .clone()
        .unwrap_or_else(|| config.language_id.clone());
    let folders = asks::Folders::default();
    let roots = asks::Roots {
        markers: &config.roots,
        folders: &folders,
    };
    let mut registry = vortex_lsp::Registry::new(loader.clone());
    let started = Instant::now();
    let (name, client) = registry
        .get(&config, Some(&files[0]), &[], false)
        .next()
        .expect("a language server for the language");
    let client = client.expect("the server starts");
    let command = loader.load().language_server_configs()[&name]
        .command
        .clone();
    let progress = Arc::new(Mutex::new(Progress::default()));
    pump(&mut registry, client.clone(), progress.clone());
    while !client.is_initialized() {
        assert!(
            started.elapsed() < ready_limit,
            "the server never initialized"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let initialized = started.elapsed();
    let pid = server_pid(&command);
    println!(
        "SERVER {name} ({command}), pid {pid:?}, initialized in {} ms",
        initialized.as_millis()
    );

    // the focus: the file timed as levels
    let focus_env = std::env::var("CODEX_MEASURE_FOCUS")
        .ok()
        .map(|focus| root.join(focus));
    let sample: Vec<PathBuf> = {
        let step = (files.len() as f64 / sample_size.max(1) as f64).max(1.0);
        let mut sample: Vec<PathBuf> = (0..sample_size.min(files.len()))
            .map(|index| files[((index as f64 * step) as usize).min(files.len() - 1)].clone())
            .collect();
        sample.dedup();
        sample
    };
    // open a file (servers that load projects lazily start now), and wait for quiet
    let first = focus_env.clone().unwrap_or_else(|| sample[0].clone());
    let (opened, _) = open(&client, &first, &language_id).expect("open a file");
    let mut first_answer = None;
    let ready = loop {
        let elapsed = started.elapsed();
        if first_answer.is_none() {
            let ask = Instant::now();
            if let Ok(symbols) = asks::document_symbols(&client, &opened.uri).await {
                if !symbols.is_empty() {
                    first_answer = Some((elapsed, ask.elapsed()));
                }
            }
        }
        let quiet = {
            let progress = progress.lock();
            progress.active.is_empty()
                && progress
                    .last
                    .is_none_or(|last| last.elapsed() > Duration::from_secs(3))
        };
        if (quiet && first_answer.is_some() && elapsed > initialized + Duration::from_secs(3))
            || elapsed > ready_limit
        {
            break elapsed;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    close(&client, opened);
    let memory_ready = pid.map(tree_rss).unwrap_or(0.0);
    let titles = progress.lock().titles.clone();
    println!(
        "READY in {} ms (first symbols at {:?} ms), {memory_ready:.0} MB, progress: {titles:?}",
        ready.as_millis(),
        first_answer.map(|(at, _)| at.as_millis())
    );
    let supports: BTreeMap<&str, bool> = [
        ("documentSymbol", Ask::DocumentSymbols),
        ("definition", Ask::Definition),
        ("callHierarchy", Ask::CallHierarchy),
        ("references", Ask::References),
        ("typeHierarchy", Ask::TypeHierarchy),
    ]
    .into_iter()
    .map(|(name, ask)| (name, asks::supports(&client, ask)))
    .collect();
    println!("SUPPORTS {supports:?}");
    report.insert(
        "server".into(),
        json!({
            "name": name,
            "command": command,
            "initialized_ms": initialized.as_millis(),
            "ready_ms": ready.as_millis(),
            "first_symbols_ms": first_answer.map(|(at, _)| at.as_millis()),
            "memory_ready_mb": round(memory_ready),
            "progress": titles,
            "supports": supports,
        }),
    );

    // 3. per request, on the sample
    let encoding = client.offset_encoding();
    let mut symbols_times = Times::default();
    let mut import_times = Times::default();
    let mut call_times = Times::default();
    let mut reference_times = Times::default();
    let mut hierarchy_times = Times::default();
    let (mut import_sites, mut imports_in_repo, mut imports_outside, mut imports_unresolved) =
        (0, 0, 0, 0);
    let (mut functions, mut call_sites, mut calls_resolved, mut functions_incomplete) =
        (0, 0, 0, 0);
    let (mut hierarchy_items, mut supertypes, mut subtypes) = (0, 0, 0);
    let mut reference_count = 0;
    let mut most_functions: Option<(usize, PathBuf)> = None;
    let mut symbol_count = 0;
    let sample_start = Instant::now();
    // references and type hierarchy are slow on big repositories (tsserver answers one request at
    // a time): a few in all, not a few per file; and the sample stops at its time budget
    let (mut references_left, mut hierarchies_left) = (reference_limit, reference_limit);
    let mut sampled = 0;
    for (index, path) in sample.iter().enumerate() {
        if sample_start.elapsed() > sample_budget {
            println!("SAMPLE stopped at its budget after {index} files");
            break;
        }
        if index % 10 == 0 {
            println!(
                "SAMPLE {index}/{} at {} s",
                sample.len(),
                sample_start.elapsed().as_secs()
            );
        }
        sampled += 1;
        let Some((opened, rope)) = open(&client, path, &language_id) else {
            continue;
        };
        let start = Instant::now();
        let symbols = match asks::document_symbols(&client, &opened.uri).await {
            Ok(symbols) => {
                symbols_times.add(start.elapsed());
                symbols
            }
            Err(_) => {
                symbols_times.failed += 1;
                Vec::new()
            }
        };
        let (mut callables, mut containers) = (0, 0);
        symbol_count += count_symbols(&symbols, &mut callables, &mut containers);
        if most_functions
            .as_ref()
            .is_none_or(|(most, _)| callables > *most)
        {
            most_functions = Some((callables, path.clone()));
        }
        let sites = syntax::sites(&loader.load(), path, &rope, encoding).unwrap_or_default();
        if supports["definition"] {
            for site in &sites.imports {
                import_sites += 1;
                let start = Instant::now();
                match asks::definition(&client, &opened.uri, site.at).await {
                    Ok(locations) => {
                        import_times.add(start.elapsed());
                        match locations
                            .iter()
                            .find_map(|location| asks::target(&root, location, roots, None))
                        {
                            Some(Target::File { .. }) => imports_in_repo += 1,
                            Some(Target::Dependency { .. }) => imports_outside += 1,
                            None => imports_unresolved += 1,
                        }
                    }
                    Err(_) => import_times.failed += 1,
                }
            }
        }
        let mut flat = Vec::new();
        flatten(&symbols, &mut flat);
        if supports["callHierarchy"] {
            for function in flat.iter().filter(|symbol| symbol.callable).take(25) {
                functions += 1;
                let start = Instant::now();
                match asks::outgoing_calls(&client, &opened.uri, function.name_at).await {
                    Ok(calls) => {
                        call_times.add(start.elapsed());
                        let resolved: u32 = calls.iter().map(|(_, count)| count).sum();
                        let sites_in = sites
                            .calls
                            .iter()
                            .filter(|site| function.span.contains(site.at.0, site.at.1))
                            .count() as u32;
                        call_sites += sites_in;
                        calls_resolved += resolved.min(sites_in);
                        functions_incomplete += (sites_in > resolved) as usize;
                    }
                    Err(_) => call_times.failed += 1,
                }
            }
        }
        if supports["references"] {
            let take = references_left.min(3);
            references_left -= take;
            for symbol in flat.iter().take(take) {
                let start = Instant::now();
                match asks::references(&client, &opened.uri, symbol.name_at).await {
                    Ok(found) => {
                        reference_times.add(start.elapsed());
                        reference_count += found.len();
                    }
                    Err(_) => reference_times.failed += 1,
                }
            }
        }
        if supports["typeHierarchy"] {
            let take = hierarchies_left.min(3);
            hierarchies_left -= take;
            for symbol in flat.iter().filter(|symbol| !symbol.callable).take(take) {
                let start = Instant::now();
                match asks::type_hierarchy(&client, &opened.uri, symbol.name_at).await {
                    Ok(found) => {
                        hierarchy_times.add(start.elapsed());
                        if let Some((up, down)) = found {
                            hierarchy_items += 1;
                            supertypes += up.len();
                            subtypes += down.len();
                        }
                    }
                    Err(_) => hierarchy_times.failed += 1,
                }
            }
        }
        close(&client, opened);
    }
    let sample_took = sample_start.elapsed();
    let memory_sample = pid.map(tree_rss).unwrap_or(0.0);
    let requests = json!({
        "files": sampled,
        "symbols": symbol_count,
        "took_ms": sample_took.as_millis(),
        "documentSymbol": symbols_times.summary(),
        "definition_of_import": import_times.summary(),
        "imports": {"sites": import_sites, "in_repo": imports_in_repo, "outside": imports_outside, "unresolved": imports_unresolved},
        "outgoingCalls": call_times.summary(),
        "calls": {"functions": functions, "call_sites": call_sites, "resolved": calls_resolved, "functions_with_unresolved_sites": functions_incomplete},
        "references": reference_times.summary(),
        "references_found": reference_count,
        "typeHierarchy": hierarchy_times.summary(),
        "type_hierarchy": {"items": hierarchy_items, "supertypes": supertypes, "subtypes": subtypes},
        "memory_mb": round(memory_sample),
    });
    println!(
        "REQUESTS {}",
        serde_json::to_string_pretty(&requests).unwrap()
    );
    report.insert("requests".into(), requests);

    // 4. the levels
    let focus = focus_env.unwrap_or_else(|| {
        most_functions
            .map(|(_, path)| path)
            .unwrap_or(sample[0].clone())
    });
    let mut levels = serde_json::Map::new();
    // one file's functions: its symbols, then every function's calls
    if let Some((opened, rope)) = open(&client, &focus, &language_id) {
        let start = Instant::now();
        let symbols = asks::document_symbols(&client, &opened.uri)
            .await
            .unwrap_or_default();
        let sites = syntax::sites(&loader.load(), &focus, &rope, encoding).unwrap_or_default();
        let mut flat = Vec::new();
        flatten(&symbols, &mut flat);
        let callables: Vec<&Symbol> = flat.into_iter().filter(|symbol| symbol.callable).collect();
        let calls: Vec<usize> = stream::iter(callables.iter())
            .map(|function| {
                let client = &client;
                let uri = &opened.uri;
                async move {
                    asks::outgoing_calls(client, uri, function.name_at)
                        .await
                        .map(|calls| calls.len())
                        .unwrap_or(0)
                }
            })
            .buffer_unordered(concurrency)
            .collect()
            .await;
        let took = start.elapsed();
        let _ = sites;
        levels.insert(
            "file_functions".into(),
            json!({"file": focus.strip_prefix(&root).unwrap_or(&focus).display().to_string(), "functions": callables.len(), "calls": calls.iter().sum::<usize>(), "ms": took.as_millis()}),
        );
        close(&client, opened);
    }
    // one folder's files: every import of the focus's folder resolved
    let folder = focus.parent().unwrap_or(&root).to_path_buf();
    let folder_files: Vec<PathBuf> = files
        .iter()
        .filter(|path| path.parent() == Some(folder.as_path()))
        .cloned()
        .collect();
    let start = Instant::now();
    let (times, sites, in_repo, outside, _, _) = resolve_imports(
        &client,
        &loader.load(),
        &root,
        &folder_files,
        &language_id,
        roots,
        pace,
    )
    .await;
    levels.insert(
        "folder_files".into(),
        json!({"folder": folder.strip_prefix(&root).unwrap_or(&folder).display().to_string(), "files": folder_files.len(), "imports": sites, "in_repo": in_repo, "outside": outside, "ms": start.elapsed().as_millis(), "definition": times.summary()}),
    );
    // the whole repository's folder graph: every import resolved (or a sample, extrapolated)
    let measured: Vec<PathBuf> = if files.len() <= all_limit {
        files.clone()
    } else {
        let step = files.len() as f64 / all_limit as f64;
        (0..all_limit)
            .map(|index| files[(index as f64 * step) as usize].clone())
            .collect()
    };
    let start = Instant::now();
    let (times, sites, in_repo, outside, dependencies, done) = resolve_imports(
        &client,
        &loader.load(),
        &root,
        &measured,
        &language_id,
        roots,
        pace,
    )
    .await;
    let took = start.elapsed();
    let extrapolated = took.as_secs_f64() * files.len() as f64 / done.max(1) as f64;
    levels.insert(
        "repo_folders".into(),
        json!({
            "files": files.len(),
            "measured_files": done,
            "imports": sites,
            "in_repo": in_repo,
            "outside": outside,
            "dependencies": dependencies.len(),
            "ms": took.as_millis(),
            "extrapolated_s": round(extrapolated),
            "definition": times.summary(),
        }),
    );
    let memory_end = pid.map(tree_rss).unwrap_or(0.0);
    levels.insert("memory_end_mb".into(), json!(round(memory_end)));
    println!(
        "LEVELS {}",
        serde_json::to_string_pretty(&Value::Object(levels.clone())).unwrap()
    );
    report.insert("levels".into(), Value::Object(levels));

    // 5. the layout of the whole repository (files and lines), and of its tags skeletons
    let start = Instant::now();
    let (graph, _) = model.graph();
    let built = start.elapsed();
    let start = Instant::now();
    let layout = vortex_codex_layout::layout(&graph);
    let laid = start.elapsed();
    let mut skeleton = Model::clone(&model);
    let start = Instant::now();
    let mut skeleton_symbols = 0;
    for path in &files {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let rope = Rope::from(text.as_str());
        if let Some(sites) = syntax::sites(&loader.load(), path, &rope, encoding) {
            let id = skeleton.file(path).unwrap();
            let generation = skeleton.ask(id, vortex_codex::model::Request::Symbols);
            let mut flat = Vec::new();
            flatten(&sites.definitions, &mut flat);
            skeleton_symbols += flat.len();
            skeleton.apply(vortex_codex::model::Update::Symbols {
                file: path.clone(),
                generation,
                symbols: sites.definitions,
                took: Duration::ZERO,
            });
        }
    }
    let tagged = start.elapsed();
    let (full, _) = skeleton.graph();
    let start = Instant::now();
    let full_layout = vortex_codex_layout::layout(&full);
    let full_laid = start.elapsed();
    let focus_id = full
        .find(
            &focus
                .strip_prefix(&root)
                .unwrap_or(&focus)
                .to_string_lossy(),
        )
        .unwrap_or(vortex_codex_layout::Graph::ROOT);
    let mut renders = serde_json::Map::new();
    let facts = vortex_codex_layout::Facts::new(&full);
    // the Atlas from the repository down to the focus file, one view per level
    let levels: Vec<_> = full.ancestors(focus_id).collect();
    for level in levels.into_iter().rev() {
        let start = Instant::now();
        let view = vortex_codex_layout::View::expanded(&full_layout, level, 200, 60);
        let drawing = vortex_codex_layout::render(&full, &full_layout, &facts, &view);
        renders.insert(
            format!("depth {}", full.depth(level)),
            json!({"ms": round(start.elapsed().as_secs_f64() * 1000.0), "cards": drawing.placement.cards.len()}),
        );
    }
    let layout_report = json!({
        "graph_nodes": graph.len(),
        "graph_ms": built.as_millis(),
        "layout_ms": round(laid.as_secs_f64() * 1000.0),
        "world_radius": round(layout.fit_radius(vortex_codex_layout::Graph::ROOT)),
        "tags_skeleton_ms": tagged.as_millis(),
        "skeleton_symbols": skeleton_symbols,
        "with_symbols_nodes": full.len(),
        "with_symbols_layout_ms": round(full_laid.as_secs_f64() * 1000.0),
        "render_200x60": renders,
        "memory_scan_kb": model.memory() / 1024,
        "memory_with_symbols_kb": skeleton.memory() / 1024,
    });
    println!(
        "LAYOUT {}",
        serde_json::to_string_pretty(&layout_report).unwrap()
    );
    report.insert("layout".into(), layout_report);

    // 6. the graph, for the snapshots
    if let Ok(out) = std::env::var("CODEX_MEASURE_GRAPH") {
        use vortex_codex::model::{EdgeKind, Request, Source, Update};
        let start = Instant::now();
        let mut model = Model::clone(&model);
        let loaded = loader.load();
        let mut imports: Vec<(PathBuf, Vec<vortex_codex::model::Found>)> =
            stream::iter(files.iter())
                .map(|path| {
                    let (client, loaded, root, language_id) =
                        (&client, &loaded, &root, &language_id);
                    async move {
                        let (opened, rope) = open(client, path, language_id)?;
                        let sites = syntax::sites(loaded, path, &rope, encoding);
                        let found = match sites {
                            Some(sites) => {
                                asks::imports(client, root, &opened.uri, &sites.imports, roots)
                                    .await
                                    .ok()
                            }
                            None => None,
                        };
                        close(client, opened);
                        Some((path.clone(), found?))
                    }
                })
                .buffer_unordered(concurrency)
                .filter_map(|found| async move { found })
                .collect()
                .await;
        imports.sort_by(|a, b| a.0.cmp(&b.0));
        for (path, found) in imports {
            let id = model.file(&path).expect("a scanned file");
            let generation = model.ask(id, Request::Imports);
            model.apply(Update::Edges {
                file: path,
                generation,
                request: Request::Imports,
                kind: EdgeKind::Imports,
                source: Source::Definition,
                found,
                took: Duration::ZERO,
            });
        }
        let foci = std::env::var("CODEX_MEASURE_GRAPH_FOCUS").unwrap_or_default();
        for focus in foci.split(',').filter(|focus| !focus.is_empty()) {
            let path = root.join(focus);
            let Some((opened, rope)) = open(&client, &path, &language_id) else {
                panic!("no focus file {focus}");
            };
            let symbols = asks::document_symbols(&client, &opened.uri)
                .await
                .unwrap_or_default();
            let sites = syntax::sites(&loaded, &path, &rope, encoding).unwrap_or_default();
            let calls = asks::calls(&client, &root, &opened.uri, &symbols, &sites.calls, roots)
                .await
                .unwrap_or_default();
            close(&client, opened);
            let id = model.file(&path).expect("a scanned file");
            let generation = model.ask(id, Request::Symbols);
            model.ask(id, Request::Calls);
            model.apply(Update::Symbols {
                file: path.clone(),
                generation,
                symbols,
                took: Duration::ZERO,
            });
            model.apply(Update::Edges {
                file: path,
                generation,
                request: Request::Calls,
                kind: EdgeKind::Calls,
                source: Source::CallHierarchy,
                found: calls,
                took: Duration::ZERO,
            });
        }
        std::fs::write(&out, model.graph().0.to_text()).expect("write the graph");
        println!(
            "GRAPH written to {out} in {} ms, the model {} KB (every import, the foci's calls)",
            start.elapsed().as_millis(),
            model.memory() / 1024
        );
    }

    if let Ok(out) = std::env::var("CODEX_MEASURE_OUT") {
        std::fs::write(
            &out,
            serde_json::to_string_pretty(&Value::Object(report)).unwrap(),
        )
        .expect("write the report");
        println!("REPORT written to {out}");
    }
    let _ = jsonrpc::Id::Null;
}
