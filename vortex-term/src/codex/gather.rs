//! Codex's gathering task: one task per session while a Codex screen is open, fed a plan of jobs in
//! the order the screen needs them, answering each with an [`Update`].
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
//! - **The Bibliography's relations** of a symbol (implementations, definitions, references)
//!   are jobs too. References stream in (the server's partial results) and run beside the other
//!   jobs, one at a time: a references job no longer in the plan is cancelled.
//! - **Names**: what a function's server may have left out of its callers is looked for by its
//!   name ([`named`]), for the page that is open.
//! - The task ends when the session drops it (the last Codex screen closed): its requests are
//!   cancelled and its documents closed.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use tokio::sync::{mpsc::UnboundedSender, watch};
use vortex_codex::documents::{language_id, TempDocument};
use vortex_codex::lsp as asks;
use vortex_codex::model::{
    Asked, Caller, EdgeKind, NodeId, Place, Relation, Request, Source, Symbol, Target, Update,
};
use vortex_core::syntax::{config::RootMarkers, Loader};
use vortex_core::Rope;
use vortex_lsp::{
    lsp, settling::Settling, Client, HiddenDocuments, LanguageServerId, OffsetEncoding,
};

use super::session::early::LOADING;

pub mod does;
mod files;
pub mod life;
mod named;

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
    /// One relation of the symbol `symbol` (in the model) whose symbol path is `path`.
    Related {
        file: PathBuf,
        generation: u64,
        symbol: NodeId,
        path: String,
        relation: Relation,
        server: usize,
    },
    /// The calls that have the name of the function `name` (on `lines`, its name at `at`) and
    /// that its server doesn't tell of; all of them when there is no server ([`named`]).
    Named {
        file: PathBuf,
        generation: u64,
        at: (u32, u32),
        lines: (u32, u32),
        name: String,
        /// The calls that are known: the rest is asked one by one.
        told: Vec<(PathBuf, u32)>,
        server: Option<usize>,
    },
    /// The life of the type, the field or the variable whose name is at `at` ([`life`]).
    Life {
        file: PathBuf,
        generation: u64,
        at: (u32, u32),
        /// Its symbol path.
        name: String,
        is_type: bool,
        server: Option<usize>,
    },
    /// What the function `name` at `at` does ([`does`]).
    Does {
        file: PathBuf,
        generation: u64,
        at: (u32, u32),
        name: String,
        server: Option<usize>,
        /// The names of how many files are known: with more, more calls lead somewhere.
        names: usize,
    },
    /// What the call whose name is at byte `at` leads to.
    Opens {
        file: PathBuf,
        generation: u64,
        at: usize,
        server: Option<usize>,
    },
    /// When `sites` call the function `name` at `at`.
    Ways {
        file: PathBuf,
        generation: u64,
        at: (u32, u32),
        name: String,
        sites: Vec<does::Site>,
    },
}

impl Job {
    /// The file the job asks about.
    pub fn file(&self) -> &Path {
        match self {
            Job::Symbols { file, .. }
            | Job::Calls { file, .. }
            | Job::Imports { file, .. }
            | Job::Callers { file, .. }
            | Job::Related { file, .. }
            | Job::Named { file, .. }
            | Job::Life { file, .. }
            | Job::Does { file, .. }
            | Job::Opens { file, .. }
            | Job::Ways { file, .. } => file,
        }
    }

    /// The file's generation its answer is for.
    fn generation(&self) -> u64 {
        match self {
            Job::Symbols { generation, .. }
            | Job::Calls { generation, .. }
            | Job::Imports { generation, .. }
            | Job::Callers { generation, .. }
            | Job::Related { generation, .. }
            | Job::Named { generation, .. }
            | Job::Life { generation, .. }
            | Job::Does { generation, .. }
            | Job::Opens { generation, .. }
            | Job::Ways { generation, .. } => *generation,
        }
    }

    /// The server it asks, if any.
    fn server(&self) -> Option<usize> {
        match self {
            Job::Imports { server, .. }
            | Job::Calls { server, .. }
            | Job::Callers { server, .. }
            | Job::Related { server, .. } => Some(*server),
            Job::Symbols { server, .. }
            | Job::Named { server, .. }
            | Job::Life { server, .. }
            | Job::Does { server, .. }
            | Job::Opens { server, .. } => *server,
            Job::Ways { .. } => None,
        }
    }

    /// Runs beside the other jobs (it streams, and may take long).
    fn is_streamed(&self) -> bool {
        matches!(
            self,
            Job::Named { .. }
                | Job::Life { .. }
                | Job::Does { .. }
                | Job::Opens { .. }
                | Job::Ways { .. }
                | Job::Related {
                    relation: Relation::References,
                    ..
                }
        )
    }
}

/// A task aborted when dropped: the references in flight end with the gathering task.
struct Running(Job, tokio::task::JoinHandle<()>);

impl Drop for Running {
    fn drop(&mut self) {
        self.1.abort();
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
    /// The files a [`Job::Named`] or a [`Job::Life`] looks in: those of its symbol's server (or
    /// language).
    pub files: Arc<[PathBuf]>,
    /// Those of them that are tests, examples or generated.
    pub aside: Arc<HashSet<PathBuf>>,
    /// The names that more than one type of the repository has.
    pub twins: Arc<HashSet<Box<str>>>,
    /// Where the functions of the repository are, by their names.
    pub functions: Arc<does::Defined>,
    /// The files whose imports are answered, of the files whose imports a server can answer:
    /// the plan holds only the next few (see [`super::session::IMPORTS_AHEAD`]).
    pub imports: (usize, usize),
    /// Functions wait for the next plan: this one holds only the first few of those whose calls
    /// or callers are asked (see [`super::session::FUNCTIONS_AHEAD`]).
    pub more_functions: bool,
    /// See [`vortex_codex::model::Model::round`]: in a new one, what was asked may be again.
    pub round: u64,
}

impl PartialEq for Plan {
    fn eq(&self, other: &Self) -> bool {
        self.jobs == other.jobs
            && self.round == other.round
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
    /// The repository, scanned (the first time Codex opens on it), or why it can't be read.
    Scanned(Result<Box<vortex_codex::model::Model>, String>),
    /// What changed on disk since the model was made (each time Codex opens again).
    Changes(vortex_codex::scan::Changes),
    /// The contents of a repository inside this one (a submodule), scanned when focused.
    Expanded {
        folder: PathBuf,
        found: vortex_codex::scan::Found,
    },
    Update(Update),
    /// What is told of the life of what is named at `at`.
    Life {
        file: PathBuf,
        generation: u64,
        at: (u32, u32),
        told: life::Told,
    },
    /// What the function at `at` does.
    Does {
        file: PathBuf,
        generation: u64,
        at: (u32, u32),
        told: does::Told,
    },
    /// What the call at byte `at` leads to, and how many more there are.
    Opened {
        file: PathBuf,
        generation: u64,
        at: usize,
        to: Vec<does::Opened>,
        more: usize,
    },
    /// When each of `sites` calls the function at `at`.
    Ways {
        file: PathBuf,
        at: (u32, u32),
        sites: Vec<does::Site>,
        ways: Vec<String>,
    },
    /// The server that answers next about this file hasn't loaded the workspace (see
    /// [`super::session::early`]).
    Early(PathBuf, Arc<Settling>),
    /// Import sites and symbols counted by tree-sitter, by file (a batch of the background
    /// count).
    Sites(Vec<(PathBuf, vortex_codex::scan::Counts)>),
    /// The background count of import sites is done.
    Counted,
    /// A job of a plan of this round is done (answered, failed or dropped): for the header's
    /// counts.
    Done(Job, u64),
    /// What a level of a package offers, so far (see [`vortex_codex::available`]).
    Offered(vortex_codex::model::Offers),
    /// The files that git's attributes call generated or vendored.
    Generated(Vec<PathBuf>),
    /// The map, made again from the model in the background.
    Built(Box<super::session::Map>),
    /// What the Atlas is drawn from.
    Atlas(super::session::atlas::Made),
    /// The history walk is this many commits in.
    Walking(usize),
    /// The history walk is past the last 90 days, with its paths' working tree: what weighs is in.
    Recent(Box<(vortex_codex::recent::Recent, PathBuf)>),
    /// The history walk is done, or why there is no history.
    Walked(Box<Result<super::session::Walked, String>>),
    /// HEAD moved since the history was walked.
    HeadMoved,
}

pub struct Gather {
    pub hidden: HiddenDocuments,
    pub loader: Arc<Loader>,
    pub root: PathBuf,
    pub sender: UnboundedSender<Message>,
    /// The packages' folders looked at, for the names of dependencies.
    pub folders: asks::Folders,
    /// The files read for the lives of types.
    pub files: files::Files<vortex_codex::life::File>,
    /// Those read for what their functions do.
    pub steps: files::Files<vortex_codex::steps::File>,
}

impl Gather {
    fn roots<'a>(&'a self, markers: &'a RootMarkers) -> asks::Roots<'a> {
        let folders = &self.folders;
        asks::Roots { markers, folders }
    }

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
        let early = !client.settling().has_loaded();
        let mut symbols = asks::document_symbols(client, &uri).await?;
        if symbols.is_empty() && client.settling().is_loading_more() {
            client.settling().loaded_more().await;
            symbols = asks::document_symbols(client, &uri).await?;
        }
        if early && symbols.is_empty() {
            symbols = sites.map(|sites| sites.definitions).unwrap_or_default();
            anyhow::ensure!(!symbols.is_empty(), LOADING);
            return Ok(symbols);
        }
        if let Some(sites) = &sites {
            sites.mark(&mut symbols);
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

    /// Runs `job` and sends what came of it: that nothing answers, too.
    async fn run_job(
        &self,
        job: &Job,
        plan: &Plan,
        symbols_of: &mut HashMap<(PathBuf, u64), Vec<Symbol>>,
    ) {
        let client = job.server().and_then(|server| plan.servers.get(server));
        let early = client.filter(|client| !client.settling().has_loaded());
        if let Some(client) = early {
            let settling = client.settling().clone();
            self.send(Message::Early(job.file().to_path_buf(), settling));
        }
        let mut attempt = Attempt {
            early: early.is_some(),
            loading: client.map(|client| (client.settling(), false.into())),
        };
        let mut asked = self.ask(job, plan, &attempt, symbols_of).await;
        if let (Some(client), true) = (client, attempt.postponed()) {
            // open meanwhile, for the server to keep its project
            let text = self.text(job.file(), &plan.texts).await;
            let _open = text.map(|text| self.document(client, job.file(), &text, &plan.texts));
            client.settling().loaded_more().await;
            attempt.loading = None;
            asked = self.ask(job, plan, &attempt, symbols_of).await;
        }
        if asked.is_none() {
            self.unanswered(job, "unreadable".to_string());
        }
    }

    /// Sends what came of `job`: nothing found is no answer when its server hadn't loaded the
    /// workspace yet, and nothing is sent when it loads another project: it is asked again.
    fn answer(&self, job: &Job, attempt: &Attempt<'_>, update: Update) {
        if !matches!(update, Update::Symbols { .. }) && attempt.postpone() {
            return;
        }
        match attempt.early && is_empty(&update) {
            true => self.unanswered(job, LOADING.to_string()),
            false => self.send(Message::Update(update)),
        }
    }

    /// Says that nothing answers `job`.
    fn unanswered(&self, job: &Job, error: String) {
        let (path, asked) = match job {
            Job::Symbols { .. } | Job::Imports { .. } => {
                let request = match job {
                    Job::Symbols { .. } => Request::Symbols,
                    _ => Request::Imports,
                };
                self.send(Message::Update(Update::Failed {
                    file: job.file().to_path_buf(),
                    generation: job.generation(),
                    request,
                    error,
                }));
                return;
            }
            Job::Calls { function, .. } => (function, Asked::Calls),
            Job::Callers { function, .. } => (function, Asked::Callers),
            Job::Related { path, relation, .. } => (path, Asked::Related(*relation)),
            Job::Named { name, .. } => (name, Asked::Related(Relation::Named)),
            Job::Life { name, .. } => (name, Asked::Related(Relation::Life)),
            // (they always say something)
            Job::Does { .. } | Job::Opens { .. } | Job::Ways { .. } => return,
        };
        self.send(Message::Update(Update::Unanswered {
            file: job.file().to_path_buf(),
            generation: job.generation(),
            path: path.clone(),
            asked,
            error,
        }));
    }

    /// Runs `job`; `None` when what it is about can't be read.
    async fn ask(
        &self,
        job: &Job,
        plan: &Plan,
        attempt: &Attempt<'_>,
        symbols_of: &mut HashMap<(PathBuf, u64), Vec<Symbol>>,
    ) -> Option<()> {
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
                self.answer(job, attempt, update);
            }
            Job::Calls {
                file,
                generation,
                function,
                server,
            } => {
                let client = plan.servers.get(*server)?;
                let symbol = self
                    .function(client, file, *generation, function, plan, symbols_of)
                    .await?;
                let (Some(text), Some(config)) =
                    (self.text(file, &plan.texts).await, self.config(file))
                else {
                    return None;
                };
                let (uri, _document) = self.document(client, file, &text, &plan.texts)?;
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
                    self.roots(&config.roots),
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
                    Err(error) => {
                        self.unanswered(job, error.to_string());
                        return Some(());
                    }
                };
                self.answer(job, attempt, update);
            }
            Job::Callers {
                file,
                generation,
                function,
                server,
            } => {
                let client = plan.servers.get(*server)?;
                let symbol = self
                    .function(client, file, *generation, function, plan, symbols_of)
                    .await?;
                let text = self.text(file, &plan.texts).await?;
                let (uri, _document) = self.document(client, file, &text, &plan.texts)?;
                let (callers, error) = match asks::incoming_calls(client, &uri, symbol.name_at)
                    .await
                {
                    Ok(found) => {
                        let callers = found
                            .into_iter()
                            .filter_map(|(location, sites)| {
                                let path = location.uri.to_file_path().ok()?;
                                // the repository's callers only: others are no place of it
                                path.starts_with(&self.root).then_some(Caller {
                                    path,
                                    at: (location.range.start.line, location.range.start.character),
                                    sites,
                                })
                            })
                            .collect();
                        (callers, None)
                    }
                    Err(error) => (Vec::new(), Some(error.to_string())),
                };
                self.answer(
                    job,
                    attempt,
                    Update::Callers {
                        file: file.clone(),
                        generation: *generation,
                        function: symbol.name_at,
                        callers,
                        more: false,
                        error,
                        took: start.elapsed(),
                    },
                );
            }
            Job::Imports {
                file,
                generation,
                server,
            } => {
                let client = plan.servers.get(*server)?;
                let (Some(text), Some(config)) =
                    (self.text(file, &plan.texts).await, self.config(file))
                else {
                    return None;
                };
                // a language without a query has none to find
                let sites = vortex_codex::syntax::sites(
                    &self.loader,
                    file,
                    &text,
                    client.offset_encoding(),
                )
                .unwrap_or_default();
                let found = if sites.imports.is_empty() {
                    Ok(Vec::new())
                } else {
                    let (uri, _document) = self.document(client, file, &text, &plan.texts)?;
                    asks::imports(
                        client,
                        &self.root,
                        &uri,
                        &sites.imports,
                        self.roots(&config.roots),
                    )
                    .await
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
                self.answer(job, attempt, update);
            }
            Job::Related {
                file,
                generation,
                path,
                relation,
                server,
                ..
            } => {
                let client = plan.servers.get(*server)?;
                let symbol = self
                    .function(client, file, *generation, path, plan, symbols_of)
                    .await?;
                let text = self.text(file, &plan.texts).await?;
                let (uri, _document) = self.document(client, file, &text, &plan.texts)?;
                let at = symbol.name_at;
                let answer = match relation {
                    Relation::Implementations => asks::implementations(client, &uri, at).await,
                    Relation::Definition => asks::definition(client, &uri, at).await,
                    Relation::TypeDefinition => asks::type_definition(client, &uri, at).await,
                    Relation::References => {
                        self.references(client, &uri, job, at, attempt).await;
                        return Some(());
                    }
                    // (a job of its own)
                    Relation::Named | Relation::Life => return None,
                };
                let (places, outside, error) = match answer {
                    Ok(locations) => {
                        let (places, outside) = self.split(file, *relation, locations);
                        (places, outside, None)
                    }
                    Err(error) => (Vec::new(), Vec::new(), Some(error.to_string())),
                };
                self.answer(
                    job,
                    attempt,
                    Update::Related {
                        file: file.clone(),
                        generation: *generation,
                        symbol: at,
                        relation: *relation,
                        places,
                        outside,
                        first: true,
                        done: true,
                        error,
                    },
                );
            }
            Job::Named { .. } => return self.named(job, plan, attempt).await,
            Job::Life { .. } => return self.life(job, plan, attempt).await,
            Job::Does { .. } => return self.does(job, plan, attempt).await,
            Job::Opens { .. } => return self.opens(job, plan).await,
            Job::Ways { .. } => return self.ways(job, plan).await,
        }
        Some(())
    }

    /// The places of an answer in the repository, and (for a definition) the parts of packages
    /// outside it.
    fn split(
        &self,
        file: &Path,
        relation: Relation,
        locations: Vec<lsp::Location>,
    ) -> (Vec<Place>, Vec<Target>) {
        let config = self.config(file);
        let roots = config.as_ref().map(|config| self.roots(&config.roots));
        let (mut places, mut outside) = (Vec::new(), Vec::new());
        for location in locations {
            let Ok(path) = location.uri.to_file_path() else {
                continue;
            };
            let at = (location.range.start.line, location.range.start.character);
            if path.starts_with(&self.root) {
                places.push(Place { path, at });
            } else if matches!(relation, Relation::Definition | Relation::TypeDefinition) {
                if let Some(target) =
                    roots.and_then(|roots| asks::target(&self.root, &location, roots, None))
                {
                    outside.push(target);
                }
            }
        }
        (places, outside)
    }

    /// The references to the symbol whose name is at `at`, each batch of the server's partial
    /// results sent as it comes.
    async fn references(
        &self,
        client: &Arc<Client>,
        uri: &lsp::Url,
        job: &Job,
        at: (u32, u32),
        attempt: &Attempt<'_>,
    ) {
        let (file, generation) = (job.file(), job.generation());
        let relation = Relation::References;
        let (mut first, mut any) = (true, false);
        let result = asks::references_streamed(client, uri, at, |locations| {
            let (places, _) = self.split(file, relation, locations);
            if (places.is_empty() && !first) || attempt.postpone() {
                return;
            }
            any |= !places.is_empty();
            self.send(Message::Update(Update::Related {
                file: file.to_path_buf(),
                generation,
                symbol: at,
                relation,
                places,
                outside: Vec::new(),
                first: std::mem::take(&mut first),
                done: false,
                error: None,
            }));
        })
        .await;
        if attempt.postpone() {
            return;
        }
        if attempt.early && !any {
            self.unanswered(job, LOADING.to_string());
            return;
        }
        self.send(Message::Update(Update::Related {
            file: file.to_path_buf(),
            generation,
            symbol: at,
            relation,
            places: Vec::new(),
            outside: Vec::new(),
            first,
            done: true,
            error: result.err().map(|error| error.to_string()),
        }));
    }

    /// Runs the first job of the latest plan not done yet, again and again; waits for another
    /// plan when all are done. Ends when the plan's sender is gone.
    pub async fn run(self, mut plans: watch::Receiver<Arc<Plan>>) {
        let gather = Arc::new(self);
        let mut done: HashSet<Job> = HashSet::new();
        // the streamed jobs in flight, beside the others
        let mut running: Vec<Running> = Vec::new();
        let mut symbols_of = HashMap::new();
        // the plan being worked through, and where in it the jobs before are all done (a plan
        // holds every file's imports: tens of thousands of jobs on a big repository)
        let mut plan = Arc::new(Plan::default());
        let mut from = 0;
        // each server's request count after our last job on it
        let mut ours: HashMap<LanguageServerId, u64> = HashMap::new();
        loop {
            if plans.has_changed().unwrap_or(false) {
                let next = plans.borrow_and_update().clone();
                if next.round != plan.round {
                    done.clear();
                    running.clear();
                }
                plan = next;
                from = 0;
            }
            // those in flight: done when finished, cancelled when no longer planned
            running.retain(|Running(job, handle)| {
                if handle.is_finished() {
                    done.insert(job.clone());
                    return false;
                }
                plan.jobs.contains(job)
            });
            let in_flight = |job: &Job| running.iter().any(|Running(one, _)| one == job);
            let next = plan.jobs[from..]
                .iter()
                .position(|job| !done.contains(job) && !in_flight(job))
                .map(|offset| from + offset);
            let Some(index) = next else {
                if plans.changed().await.is_err() {
                    return;
                }
                // `changed` marks the new plan seen: the loop takes it
                plans.mark_changed();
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
            if job.is_streamed() {
                // of the relations one is asked at a time: the one before is cancelled
                let is_relation = |job: &Job| matches!(job, Job::Related { .. });
                running.retain(|Running(one, _)| !(is_relation(one) && is_relation(&job)));
                let (gather, plan, streamed) = (gather.clone(), plan.clone(), job.clone());
                let handle = tokio::spawn(async move {
                    gather.run_job(&streamed, &plan, &mut HashMap::new()).await;
                    gather.send(Message::Done(streamed, plan.round));
                });
                running.push(Running(job, handle));
                continue;
            }
            gather.run_job(&job, &plan, &mut symbols_of).await;
            if let Some(client) = job.server().and_then(|server| plan.servers.get(server)) {
                ours.insert(client.id(), client.requests_sent());
            }
            done.insert(job.clone());
            gather.send(Message::Done(job, plan.round));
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

/// One time that a job is asked.
struct Attempt<'a> {
    /// Its server hadn't loaded the workspace when it was asked.
    early: bool,
    /// The server, while the job can be asked once more, and whether it is to be: the server
    /// loaded another project while it answered, and may have found less than there is.
    loading: Option<(&'a Arc<Settling>, AtomicBool)>,
}

impl Attempt<'_> {
    /// Whether what was answered now is to be asked again.
    fn postpone(&self) -> bool {
        match &self.loading {
            Some((server, again)) if !self.early && server.is_loading_more() => {
                again.store(true, Ordering::Relaxed);
                true
            }
            _ => self.postponed(),
        }
    }

    fn postponed(&self) -> bool {
        let loading = self.loading.as_ref();
        loading.is_some_and(|(_, again)| again.load(Ordering::Relaxed))
    }
}

/// Whether `update` says that there is nothing, though there was something to ask for.
fn is_empty(update: &Update) -> bool {
    match update {
        Update::Edges { found, .. } => {
            !found.is_empty() && found.iter().all(|found| found.count == 0)
        }
        Update::Calls { found, .. } => found.iter().all(|found| found.count == 0),
        Update::Callers { callers, .. } => callers.is_empty(),
        Update::Related {
            places, outside, ..
        } => places.is_empty() && outside.is_empty(),
        // see `Gather::symbols`
        Update::Symbols { .. } | Update::Failed { .. } | Update::Unanswered { .. } => false,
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
            what: Default::default(),
            container: !children.is_empty(),
            callable: children.is_empty(),
            span: Span::default(),
            name_at: (0, 0),
            children,
            ..Symbol::default()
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
