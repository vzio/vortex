//! Codex's gathering task (this fork): one task per session while a Codex screen is open, fed
//! a plan of jobs in the order the screen needs them, answering each with an [`Update`].
//!
//! - **The plan** comes through a `watch` channel: the screen makes it again when what it shows
//!   changes (the focus, the cursor, the zoom, new nodes), and the task always takes the first
//!   job of the latest plan it hasn't done. A job is a file's symbols, its imports, or the
//!   calls or the callers of one function; it carries the generation its answer must have (an
//!   older one is dropped by the model).
//! - **Capability decides, never the language**: each job names the language server to ask
//!   (the screen picked one that is running and answers that request); a file's symbols with no
//!   such server come from its tags query. No server is ever started.
//! - **Texts**: an open buffer's text (the server has it open already), else the file's text
//!   from disk, opened on the server as a temporary document for the time of the request.
//! - The task ends when the session drops it (the last Codex screen closed): its requests are
//!   cancelled and its documents closed.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use tokio::sync::{mpsc::UnboundedSender, watch};
use vortex_codex::documents::{language_id, TempDocument};
use vortex_codex::lsp as asks;
use vortex_codex::model::{Caller, EdgeKind, Request, Source, Symbol, Update};
use vortex_core::syntax::Loader;
use vortex_core::Rope;
use vortex_lsp::{lsp, Client, HiddenDocuments, LanguageServerId, OffsetEncoding};

/// One thing to ask.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Job {
    /// A file's symbols: from `server`, or from its tags query when there is none.
    Symbols {
        file: PathBuf,
        generation: u64,
        server: Option<usize>,
    },
    /// The calls of the function whose symbol path (`Type > method`) is `function`.
    Calls {
        file: PathBuf,
        generation: u64,
        function: String,
        server: usize,
    },
    Imports {
        file: PathBuf,
        generation: u64,
        server: usize,
    },
    /// The callers of the function whose symbol path is `function`.
    Callers {
        file: PathBuf,
        generation: u64,
        function: String,
        server: usize,
    },
}

impl Job {
    /// The file the job asks about.
    pub fn file(&self) -> &Path {
        match self {
            Job::Symbols { file, .. }
            | Job::Calls { file, .. }
            | Job::Imports { file, .. }
            | Job::Callers { file, .. } => file,
        }
    }
}

/// The jobs in the order the screen wants them, with what they need.
#[derive(Clone, Default)]
pub struct Plan {
    pub jobs: Vec<Job>,
    /// The language servers the jobs name, by index.
    pub servers: Vec<Arc<Client>>,
    /// The texts of the buffers open in the editor, by path.
    pub texts: HashMap<PathBuf, Rope>,
    /// The files whose imports are answered, of the files whose imports a server can answer:
    /// the plan holds only the next few (see [`super::session::IMPORTS_AHEAD`]).
    pub imports: (usize, usize),
}

impl PartialEq for Plan {
    fn eq(&self, other: &Self) -> bool {
        self.jobs == other.jobs
            && self.servers.len() == other.servers.len()
            && self
                .servers
                .iter()
                .zip(&other.servers)
                .all(|(a, b)| a.id() == b.id())
    }
}

/// What the session's tasks send it.
pub enum Message {
    /// The repository, scanned (the first time Codex opens on it).
    Scanned(Box<vortex_codex::model::Model>),
    /// What changed on disk since the model was made (each time Codex opens again).
    Changes(vortex_codex::scan::Changes),
    /// The contents of a repository inside this one (a submodule), scanned when focused.
    Expanded {
        folder: PathBuf,
        found: vortex_codex::scan::Found,
    },
    Update(Update),
    /// Import sites counted by tree-sitter, by file (a batch of the background count).
    Sites(Vec<(PathBuf, u32)>),
    /// The background count of import sites is done.
    Counted,
    /// A job is done (answered, failed or dropped): for the header's counts.
    Done(Job),
    /// The map, made again from the model in the background.
    Built(Box<super::session::Map>),
}

pub struct Gather {
    pub hidden: HiddenDocuments,
    pub loader: Arc<Loader>,
    pub root: PathBuf,
    pub sender: UnboundedSender<Message>,
}

impl Gather {
    fn send(&self, message: Message) {
        let _ = self.sender.send(message);
        vortex_event::request_redraw();
    }

    fn config(
        &self,
        path: &Path,
    ) -> Option<Arc<vortex_core::syntax::config::LanguageConfiguration>> {
        let language = self.loader.language_for_filename(path)?;
        Some(self.loader.language(language).config().clone())
    }

    /// The text of `path`: the buffer's, or the file's from disk.
    async fn text(&self, path: &Path, texts: &HashMap<PathBuf, Rope>) -> Option<Rope> {
        if let Some(text) = texts.get(path) {
            return Some(text.clone());
        }
        let text = tokio::fs::read_to_string(path).await.ok()?;
        Some(Rope::from(text.as_str()))
    }

    /// The file's document on the server: none to open when the editor has the buffer.
    fn document(
        &self,
        client: &Arc<Client>,
        path: &Path,
        text: &Rope,
        texts: &HashMap<PathBuf, Rope>,
    ) -> Option<(lsp::Url, Option<TempDocument>)> {
        let uri = lsp::Url::from_file_path(path).ok()?;
        if texts.contains_key(path) {
            return Some((uri, None));
        }
        let language = language_id(&self.loader, path).unwrap_or_default();
        let document = TempDocument::open(
            client,
            &self.hidden,
            uri.clone(),
            language,
            &text.to_string(),
        );
        Some((uri, Some(document)))
    }

    /// The symbols of `path` with their visibility: the server's, or the tags query's.
    async fn symbols(
        &self,
        client: Option<&Arc<Client>>,
        path: &Path,
        texts: &HashMap<PathBuf, Rope>,
    ) -> anyhow::Result<Vec<Symbol>> {
        let Some(text) = self.text(path, texts).await else {
            anyhow::bail!("unreadable");
        };
        let encoding = client.map_or(OffsetEncoding::Utf8, |client| client.offset_encoding());
        let sites = vortex_codex::syntax::sites(&self.loader, path, &text, encoding);
        let Some(client) = client else {
            return Ok(sites.map(|sites| sites.definitions).unwrap_or_default());
        };
        let Some((uri, _document)) = self.document(client, path, &text, texts) else {
            anyhow::bail!("not a file");
        };
        let mut symbols = asks::document_symbols(client, &uri).await?;
        if let Some(public) = sites.as_ref().and_then(|sites| sites.public.as_ref()) {
            vortex_codex::syntax::mark_public(&mut symbols, public);
        }
        Ok(symbols)
    }

    /// The symbol of the function at `function` (`Type > method`) in `file`, with its name's
    /// place: from the symbols this task got, else asked again (they came from an earlier
    /// task).
    async fn function(
        &self,
        client: &Arc<Client>,
        file: &Path,
        generation: u64,
        function: &str,
        plan: &Plan,
        symbols_of: &mut HashMap<(PathBuf, u64), Vec<Symbol>>,
    ) -> Option<Symbol> {
        let key = (file.to_path_buf(), generation);
        if !symbols_of.contains_key(&key) {
            let symbols = self.symbols(Some(client), file, &plan.texts).await.ok()?;
            symbols_of.insert(key.clone(), symbols);
        }
        find(&symbols_of[&key], function).cloned()
    }

    async fn run_job(
        &self,
        job: &Job,
        plan: &Plan,
        symbols_of: &mut HashMap<(PathBuf, u64), Vec<Symbol>>,
    ) {
        let start = Instant::now();
        match job {
            Job::Symbols {
                file,
                generation,
                server,
            } => {
                let client = server.and_then(|index| plan.servers.get(index));
                let update = match self.symbols(client, file, &plan.texts).await {
                    Ok(symbols) => {
                        symbols_of.insert((file.clone(), *generation), symbols.clone());
                        Update::Symbols {
                            file: file.clone(),
                            generation: *generation,
                            symbols,
                            took: start.elapsed(),
                        }
                    }
                    Err(error) => Update::Failed {
                        file: file.clone(),
                        generation: *generation,
                        request: Request::Symbols,
                        error: error.to_string(),
                    },
                };
                self.send(Message::Update(update));
            }
            Job::Calls {
                file,
                generation,
                function,
                server,
            } => {
                let Some(client) = plan.servers.get(*server) else {
                    return;
                };
                let Some(symbol) = self
                    .function(client, file, *generation, function, plan, symbols_of)
                    .await
                else {
                    return;
                };
                let (Some(text), Some(config)) =
                    (self.text(file, &plan.texts).await, self.config(file))
                else {
                    return;
                };
                let Some((uri, _document)) = self.document(client, file, &text, &plan.texts) else {
                    return;
                };
                let sites = vortex_codex::syntax::sites(
                    &self.loader,
                    file,
                    &text,
                    client.offset_encoding(),
                )
                .unwrap_or_default();
                let alone = Symbol {
                    children: Vec::new(),
                    ..symbol
                };
                let update = match asks::calls(
                    client,
                    &self.root,
                    &uri,
                    std::slice::from_ref(&alone),
                    &sites.calls,
                    &config.roots,
                )
                .await
                {
                    Ok(found) => Update::Calls {
                        file: file.clone(),
                        generation: *generation,
                        function: alone.name_at,
                        found,
                        took: start.elapsed(),
                    },
                    Err(error) => Update::Failed {
                        file: file.clone(),
                        generation: *generation,
                        request: Request::Calls,
                        error: error.to_string(),
                    },
                };
                self.send(Message::Update(update));
            }
            Job::Callers {
                file,
                generation,
                function,
                server,
            } => {
                let Some(client) = plan.servers.get(*server) else {
                    return;
                };
                let Some(symbol) = self
                    .function(client, file, *generation, function, plan, symbols_of)
                    .await
                else {
                    return;
                };
                let Some(text) = self.text(file, &plan.texts).await else {
                    return;
                };
                let Some((uri, _document)) = self.document(client, file, &text, &plan.texts) else {
                    return;
                };
                let (callers, error) = match asks::incoming_calls(client, &uri, symbol.name_at)
                    .await
                {
                    Ok(found) => {
                        let callers = found
                            .into_iter()
                            .filter_map(|(location, count)| {
                                let path = location.uri.to_file_path().ok()?;
                                // the repository's callers only: others are no place of it
                                path.starts_with(&self.root).then_some(Caller {
                                    path,
                                    at: (location.range.start.line, location.range.start.character),
                                    count,
                                })
                            })
                            .collect();
                        (callers, None)
                    }
                    Err(error) => (Vec::new(), Some(error.to_string())),
                };
                self.send(Message::Update(Update::Callers {
                    file: file.clone(),
                    generation: *generation,
                    function: symbol.name_at,
                    callers,
                    error,
                    took: start.elapsed(),
                }));
            }
            Job::Imports {
                file,
                generation,
                server,
            } => {
                let Some(client) = plan.servers.get(*server) else {
                    return;
                };
                let (Some(text), Some(config)) =
                    (self.text(file, &plan.texts).await, self.config(file))
                else {
                    return;
                };
                let Some(sites) = vortex_codex::syntax::sites(
                    &self.loader,
                    file,
                    &text,
                    client.offset_encoding(),
                ) else {
                    return;
                };
                let found = if sites.imports.is_empty() {
                    Ok(Vec::new())
                } else {
                    let Some((uri, _document)) = self.document(client, file, &text, &plan.texts)
                    else {
                        return;
                    };
                    asks::imports(client, &self.root, &uri, &sites.imports, &config.roots).await
                };
                let update = match found {
                    Ok(found) => Update::Edges {
                        file: file.clone(),
                        generation: *generation,
                        request: Request::Imports,
                        kind: EdgeKind::Imports,
                        source: Source::Definition,
                        found,
                        took: start.elapsed(),
                    },
                    Err(error) => Update::Failed {
                        file: file.clone(),
                        generation: *generation,
                        request: Request::Imports,
                        error: error.to_string(),
                    },
                };
                self.send(Message::Update(update));
            }
        }
    }

    /// Runs the first job of the latest plan not done yet, again and again; waits for another
    /// plan when all are done. Ends when the plan's sender is gone.
    pub async fn run(self, mut plans: watch::Receiver<Arc<Plan>>) {
        let mut done: HashSet<Job> = HashSet::new();
        let mut symbols_of = HashMap::new();
        // the plan being worked through, and where in it the jobs before are all done (a plan
        // holds every file's imports: tens of thousands of jobs on a big repository)
        let mut plan = Arc::new(Plan::default());
        let mut from = 0;
        // each server's request count after our last job on it
        let mut ours: HashMap<LanguageServerId, u64> = HashMap::new();
        loop {
            if plans.has_changed().unwrap_or(false) {
                plan = plans.borrow_and_update().clone();
                from = 0;
            }
            let next = plan.jobs[from..]
                .iter()
                .position(|job| !done.contains(job))
                .map(|offset| from + offset);
            let Some(index) = next else {
                if plans.changed().await.is_err() {
                    return;
                }
                // `changed` marks the new plan seen: take it here
                plan = plans.borrow_and_update().clone();
                from = 0;
                continue;
            };
            from = index;
            let job = plan.jobs[index].clone();
            // imports are background work: they wait while the editor asks the same server
            // (the user's own requests), then take the plan again, which may have changed
            if let Job::Imports { server, .. } = &job {
                if let Some(client) = plan.servers.get(*server) {
                    if let Some(&last) = ours.get(&client.id()) {
                        if client.requests_sent() != last {
                            yield_to_others(client).await;
                            ours.insert(client.id(), client.requests_sent());
                            continue;
                        }
                    }
                }
            }
            log::debug!("codex: {job:?}");
            self.run_job(&job, &plan, &mut symbols_of).await;
            let server = match &job {
                Job::Imports { server, .. }
                | Job::Calls { server, .. }
                | Job::Callers { server, .. } => Some(*server),
                Job::Symbols { server, .. } => *server,
            };
            if let Some(client) = server.and_then(|server| plan.servers.get(server)) {
                ours.insert(client.id(), client.requests_sent());
            }
            done.insert(job.clone());
            self.send(Message::Done(job));
        }
    }
}

/// How long a server must have had no request but ours before background work goes on.
const QUIET: std::time::Duration = std::time::Duration::from_millis(250);

/// Waits until `client` has sent no request for [`QUIET`]: the editor's own requests (the
/// user's completion, hover, go to definition...) go first.
async fn yield_to_others(client: &Client) {
    let mut seen = client.requests_sent();
    loop {
        tokio::time::sleep(QUIET).await;
        let now = client.requests_sent();
        if now == seen {
            return;
        }
        seen = now;
    }
}

/// The symbol at `path` (`Type > method`) in `symbols`.
fn find<'a>(symbols: &'a [Symbol], path: &str) -> Option<&'a Symbol> {
    let mut names = path.split(" > ");
    let mut level = symbols;
    let mut found = None;
    for name in names.by_ref() {
        let symbol = level.iter().find(|symbol| symbol.name == name)?;
        level = &symbol.children;
        found = Some(symbol);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use vortex_codex::model::Span;

    fn symbol(name: &str, children: Vec<Symbol>) -> Symbol {
        Symbol {
            name: name.into(),
            container: !children.is_empty(),
            callable: children.is_empty(),
            span: Span::default(),
            name_at: (0, 0),
            detail: None,
            public: None,
            children,
        }
    }

    #[test]
    fn functions_are_found_by_their_path() {
        let symbols = vec![
            symbol("run", vec![]),
            symbol("Shape", vec![symbol("area", vec![]), symbol("run", vec![])]),
        ];
        assert_eq!(find(&symbols, "run").unwrap().children.len(), 0);
        assert_eq!(find(&symbols, "Shape > area").unwrap().name, "area");
        assert!(find(&symbols, "Shape > nothing").is_none());
    }
}
