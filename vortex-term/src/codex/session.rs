//! What Codex knows, kept for the session: one repository's model in memory, from the first time
//! Codex opens until the editor quits, so that opening it again is instant. Nothing is written to
//! disk.
//!
//! - **Pay for what you use**: nothing exists before Codex first opens. While no Codex screen is
//!   open, the model only sits in memory: no task, no watcher, nothing per keystroke.
//! - **Leases**: each open Codex screen holds a [`Lease`]. The first starts the gathering task
//!   (and the scan the very first time, or a walk of the disk for what changed since); the last
//!   one dropped stops it, and what was asked and not answered is asked again next time.
//! - **Invalidation per file**: an edited buffer is seen by its version, when Codex opens and
//!   while it is open (each draw compares the versions of the open buffers, a handful); a file
//!   changed on disk by its modification time and size, in the walk when Codex opens. Either
//!   drops what the file said (its symbols, its edges out), asked for again when shown.
//! - **The graph and its layout** are made again from the model when updates arrived, at most
//!   every [`REBUILD`] while answers stream in, in the background (the screen draws the last
//!   map meanwhile, so nothing Codex does blocks the editor); the layout only when nodes
//!   changed (a file's symbols: files and folders never move).
//! - **Wants per screen**: the Index and the Folio each say what they want asked
//!   ([`Session::want`]); the task gets one plan for both, the Folio's items' imports first.
//!   A screen whose lease drops takes its wants with it.
//! - **The history** (the Bibliography's "Changes with") is walked in the background the first
//!   time a file's Bibliography shows it, over `editor.codex.history-commits` commits; walked
//!   again when HEAD moved since (checked when Codex opens). Only the counts are kept.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::{mpsc, watch};
use vortex_codex::coupling::Counter;
use vortex_codex::lsp::{self as asks, Ask};
use vortex_codex::model::{
    Changed, History, Load, Model, Nested, NodeId, NodeKind, RelatedState, Relation, Request, Why,
};
use vortex_codex_layout::{Facts, Graph, Layout, NodeId as GraphId};
use vortex_lsp::{settling::Settling, Client};
use vortex_view::Editor;

use super::gather::{Gather, Job, Message, Plan};

mod aside;
pub mod available;
pub mod early;
pub mod reading;

/// The least time between two rebuilds of the graph while answers stream in.
pub const REBUILD: Duration = Duration::from_millis(150);

/// The imports a plan asks for at most, nearest the cursor first: the plan is made again at
/// each rebuild, so the next ones follow, and making it costs the same on a repository of a
/// hundred thousand files as on a small one.
pub const IMPORTS_AHEAD: usize = 256;

/// The functions a plan asks the calls and callers of at most, in the order wanted: the plan is made
/// again when they are done, for the next ones, so that where the cursor goes meanwhile comes first.
pub const FUNCTIONS_AHEAD: usize = 64;

/// The history walk reports how far it is every this many commits.
const HISTORY_STEP: usize = 250;

/// The session of an editor, kept in its extensions (`editor.extensions.shared::<Kept>()`).
#[derive(Default)]
pub struct Kept(RefCell<Option<Session>>);

/// Runs `f` on the session, if Codex has opened in this editor.
pub fn with<R>(editor: &Editor, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    let kept = editor.extensions.shared_if_made::<Kept>()?;
    let mut session = kept.0.borrow_mut();
    session.as_mut().map(f)
}

/// The graph of the model, with what is made from it.
pub struct Map {
    pub graph: Graph,
    pub layout: Layout,
    pub facts: Facts,
    /// The model's nodes in the graph, and back (a field folded into its type maps to the type;
    /// the type maps back to itself).
    pub to_graph: HashMap<NodeId, GraphId>,
    pub to_model: HashMap<GraphId, NodeId>,
}

impl Map {
    fn new(model: &Model, layout: Option<Layout>) -> Self {
        let (mut graph, mut to_graph) = model.graph();
        // a layout is kept only while the graph has the same nodes (only edges arrived)
        let layout = layout
            .filter(|layout| layout.len() == graph.len())
            .unwrap_or_else(|| vortex_codex_layout::layout(&graph));
        // what packages offer is listed, and has no place on the map: the layout is without it
        model.offers_to_graph(&mut graph, &mut to_graph);
        let mut to_model = HashMap::new();
        let mut pairs: Vec<(NodeId, GraphId)> = to_graph.iter().map(|(&m, &g)| (m, g)).collect();
        pairs.sort();
        for (model_id, graph_id) in pairs {
            to_model.entry(graph_id).or_insert(model_id);
        }
        let facts = Facts::new(&graph);
        Self {
            graph,
            layout,
            facts,
            to_graph,
            to_model,
        }
    }
}

struct Task {
    handle: tokio::task::JoinHandle<()>,
    plans: watch::Sender<Arc<Plan>>,
}

impl Drop for Task {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

pub struct Session {
    pub root: PathBuf,
    /// `None` until the first scan is done.
    pub model: Option<Model>,
    pub map: Option<Map>,
    /// Counts the rebuilds of the map: drawings made from an older one are stale.
    pub version: u64,
    sender: mpsc::UnboundedSender<Message>,
    messages: mpsc::UnboundedReceiver<Message>,
    task: Option<Task>,
    leases: usize,
    /// What arrived and isn't in the map yet.
    dirty_nodes: bool,
    dirty_edges: bool,
    /// A map being made in the background (it arrives as [`Message::Built`]).
    building: bool,
    /// The least time between two rebuilds: [`REBUILD`], or more on a big repository.
    gap: Duration,
    /// The nested repositories being scanned in the background.
    expanding: HashSet<PathBuf>,
    /// The disk being walked for what changed, in the background.
    walking: bool,
    /// The first scan is running, and how far it is.
    scanning: bool,
    reading: Arc<vortex_codex::scan::Reading>,
    /// Why the repository can't be read.
    pub failed: Option<String>,
    /// What tree-sitter counted, the first time through.
    counted: reading::Counted,
    /// The names tree-sitter saw in each code file: what `s` finds in the files that nothing has
    /// been asked about yet.
    pub names: HashMap<NodeId, Vec<vortex_codex::scan::Name>>,
    /// Import sites being counted in the background.
    counting: bool,
    /// Some file may lack its import sites: the model changed since the last count.
    recount: bool,
    /// The syntax loader, from the last start of the task.
    loader: Option<Arc<vortex_core::syntax::Loader>>,
    built: Instant,
    redraw_pending: bool,
    /// The buffers' versions last seen, by path.
    versions: HashMap<PathBuf, i32>,
    /// The jobs the task has done (since it started), and when the scan started.
    pub done: HashSet<Job>,
    pub plan: Arc<Plan>,
    /// Counts the plans all done while imports remained: the screen makes a new one.
    pub planned: u64,
    pub opened: Instant,
    /// What the history walk needs: the editor's VCS providers and whether git is trusted.
    vcs: Option<(Arc<vortex_vcs::DiffProviderRegistry>, bool, usize)>,
    /// What each kind of screen wants asked ([`Owner`]), merged into one plan.
    wants: [Option<Wants>; OWNERS],
    /// Counts the times the screens must say again what they want: the task started again,
    /// or a screen's wants were dropped.
    pub restarts: u64,
    /// The Folio, from the first time it opens or something is sent to it, until the session
    /// ends (see [`super::folio`]).
    pub folio: Option<super::folio::FolioState>,
    /// Codex started the language servers of the languages the scan found ([`start_servers`]).
    pub servers_started: bool,
    /// The running servers that have loaded the workspace, last seen: one more and the screens
    /// ask again.
    ready_servers: usize,
    /// The files whose symbols came from the tags query: no server answered then.
    pub untold: HashSet<NodeId>,
    /// What servers answered that hadn't loaded the workspace.
    pub early: early::Early,
    /// The servers waited for until they have.
    settling: HashSet<vortex_lsp::LanguageServerId>,
    /// What packages offer, being asked: stopped with the gathering.
    offering: Vec<available::Asked>,
    /// The repository's Folio documents, read as text for the Index (see
    /// docs/guide/codex/folio-documents.md): when the Index first draws, again after
    /// [`folio_docs_changed`].
    pub folio_docs: Option<std::sync::Arc<crate::folios::scan::Documents>>,
}

/// Who wants something asked: the Index (or the Atlas) of a Codex screen, the Folio, or
/// `:folio-repin` for a document's diagrams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Index = 0,
    Folio = 1,
    Repin = 2,
}

const OWNERS: usize = 3;

/// Held by each open Codex screen and the Folio: the last one dropped stops the gathering. The
/// wants of its owner go with it.
pub struct Lease {
    owner: Owner,
    kept: std::rc::Weak<Kept>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        // nothing if the editor is gone
        let Some(kept) = self.kept.upgrade() else {
            return;
        };
        // a lease is never dropped while the session is borrowed (screens drop outside it);
        // if it were, the task would stop with the session instead
        let Ok(mut session) = kept.0.try_borrow_mut() else {
            return;
        };
        if let Some(session) = session.as_mut() {
            session.drop_wants(self.owner);
            session.leases = session.leases.saturating_sub(1);
            if session.leases == 0 {
                session.stop();
            }
        }
    }
}

/// A lease on the session of the repository at `root`, made (with its scan started) when
/// Codex opens on it the first time; the session of another repository is dropped.
pub fn acquire(editor: &Editor, root: &Path) -> Lease {
    acquire_for(editor, root, Owner::Index)
}

/// [`acquire`] for `owner`.
pub fn acquire_for(editor: &Editor, root: &Path, owner: Owner) -> Lease {
    let kept = editor.extensions.shared::<Kept>();
    {
        let mut cell = kept.0.borrow_mut();
        if cell.as_ref().is_none_or(|session| session.root != root) {
            *cell = Some(Session::new(root.to_path_buf()));
        }
        let session = cell.as_mut().expect("just made");
        session.leases += 1;
        if session.task.is_none() {
            session.start(editor);
        }
        session.sync(editor);
    }
    Lease {
        owner,
        kept: std::rc::Rc::downgrade(&kept),
    }
}

/// `editor.codex.start-servers`: once the scan is in, starts the language servers of the code
/// languages it found, as opening a file of each would: the server configuration of the
/// language, its roots from the file (the one nearest the repository's root) and the workspace
/// trust. In the background (a server initializes on its own; [`Session::sync`] sees it ready),
/// once per session, and only while a Codex screen draws. A server that isn't installed or
/// fails to start is logged, as for a file, and its sections say why ([`no_server`]).
pub fn start_servers(editor: &mut Editor) {
    let config = editor.config();
    if !config.codex.start_servers || !config.lsp.enable {
        return;
    }
    let (snippets, root_dirs) = (config.lsp.snippets, config.workspace_lsp_roots.clone());
    drop(config);
    let Some(files) = with(editor, |session| {
        if session.servers_started {
            return None;
        }
        let model = session.model.as_ref()?;
        session.servers_started = true;
        Some(representatives(model))
    })
    .flatten() else {
        return;
    };
    let loader = editor.syn_loader.load();
    for path in files {
        let Some(language) = loader.language_for_filename(&path) else {
            continue;
        };
        let language = loader.language(language).config().clone();
        let workspace = path
            .parent()
            .map(|dir| vortex_loader::find_workspace_in(dir).0)
            .unwrap_or_default();
        let trusted = editor
            .workspace_trust
            .query(&workspace, vortex_loader::workspace_trust::TrustQuery::Lsp)
            .is_trusted();
        if !trusted {
            continue;
        }
        for (name, started) in
            editor
                .language_servers
                .get(&language, Some(&path), &root_dirs, snippets)
        {
            match started {
                Ok(_) => {}
                Err(vortex_lsp::Error::ExecutableNotFound(err)) => {
                    log::debug!("Codex: language server not found for `{name}`: {err}");
                }
                Err(err) => {
                    log::error!("Codex: failed to start the language server `{name}`: {err}");
                }
            }
        }
    }
}

/// One code file of each language in `model`, the nearest the repository's root (the fewest
/// folders, then by path): what a language's servers are started for.
fn representatives(model: &Model) -> Vec<PathBuf> {
    let mut by_language: HashMap<&str, PathBuf> = HashMap::new();
    for file in model.files() {
        let NodeKind::File {
            language: Some(language),
            code: true,
        } = &model.node(file).kind
        else {
            continue;
        };
        if model.node(file).gone {
            continue;
        }
        let path = model.path(file);
        let key = |path: &Path| (path.components().count(), path.to_path_buf());
        by_language
            .entry(language.as_str())
            .and_modify(|best| {
                if key(&path) < key(best) {
                    *best = path.to_path_buf();
                }
            })
            .or_insert_with(|| path.to_path_buf());
    }
    let mut files: Vec<PathBuf> = by_language
        .into_values()
        .map(|path| model.root.join(path))
        .collect();
    files.sort();
    files
}

/// The repository of the session, if Codex or the Folio opened in this editor.
pub fn root(editor: &Editor) -> Option<PathBuf> {
    with(editor, |session| session.root.clone())
}

/// Folio documents may have changed (one was saved, or the disk is looked at again): the
/// Index reads them again when it next draws. Nothing while no session is open.
pub fn folio_docs_changed(editor: &Editor) {
    with(editor, |session| session.folio_docs = None);
}

/// The files on disk may have changed (the editor regained focus, a terminal was left): while a
/// screen holds the session, it walks the disk for what did, in the background.
pub fn disk_changed(editor: &Editor) {
    folio_docs_changed(editor);
    with(editor, |session| {
        if session.is_running() && !session.walking {
            session.walk();
        }
    });
}

/// Whether a screen holds the session (Codex or the Folio is open).
pub fn in_use(editor: &Editor) -> bool {
    with(editor, |session| session.leases > 0).unwrap_or(false)
}

impl Session {
    fn new(root: PathBuf) -> Self {
        let (sender, messages) = mpsc::unbounded_channel();
        Self {
            root,
            model: None,
            map: None,
            version: 0,
            sender,
            messages,
            task: None,
            leases: 0,
            dirty_nodes: false,
            dirty_edges: false,
            building: false,
            gap: REBUILD,
            expanding: HashSet::new(),
            built: Instant::now(),
            redraw_pending: false,
            versions: HashMap::new(),
            walking: false,
            scanning: false,
            reading: Default::default(),
            failed: None,
            counted: Default::default(),
            names: HashMap::new(),
            counting: false,
            recount: true,
            loader: None,
            done: HashSet::new(),
            plan: Arc::default(),
            planned: 0,
            opened: Instant::now(),
            vcs: None,
            wants: [None, None, None],
            restarts: 0,
            folio: None,
            folio_docs: None,
            offering: Vec::new(),
            servers_started: false,
            ready_servers: 0,
            early: Default::default(),
            settling: HashSet::new(),
            untold: HashSet::new(),
        }
    }

    /// Starts the gathering task, and the scan (the first time) or the walk for what changed.
    fn start(&mut self, editor: &Editor) {
        let loader = editor.syn_loader.load_full();
        self.loader = Some(loader.clone());
        let sender = self.sender.clone();
        let root = self.root.clone();
        self.opened = Instant::now();
        let trust = editor
            .workspace_trust
            .query(
                &vortex_loader::find_workspace_in(&root).0,
                vortex_loader::workspace_trust::TrustQuery::Git,
            )
            .is_trusted();
        let providers = Arc::new(editor.diff_providers.clone());
        self.vcs = Some((
            providers.clone(),
            trust,
            editor.config().codex.history_commits,
        ));
        // the history walked when Codex was open before: walked again if HEAD moved since
        if let Some(History::Done { head, .. }) = self.model.as_ref().map(Model::history) {
            let (head, sender, root) = (head.clone(), self.sender.clone(), root.clone());
            tokio::task::spawn_blocking(move || {
                if providers.head_id(&root, trust).ok().as_ref() != Some(&head) {
                    let _ = sender.send(Message::HeadMoved);
                    vortex_event::request_redraw();
                }
            });
        }
        let rules = aside::rules(editor);
        match &mut self.model {
            // closed and opened again before the first scan was done: it goes on
            None if self.scanning => {}
            None => {
                self.scanning = true;
                self.failed = None;
                self.reading = Default::default();
                let (loader, reading) = (loader.clone(), self.reading.clone());
                tokio::task::spawn_blocking(move || {
                    let tell = reading::tell();
                    let scanned = vortex_codex::scan::scan_with(&root, &loader, &reading, &tell);
                    let scanned = scanned.map(|mut model| {
                        model.set_rules(&rules);
                        Box::new(model)
                    });
                    let _ =
                        sender.send(Message::Scanned(scanned.map_err(|error| error.to_string())));
                    vortex_event::request_redraw();
                });
            }
            Some(model) => {
                self.dirty_edges |= model.set_rules(&rules);
                self.walk();
            }
        }
        let (plans, receiver) = watch::channel(Arc::new(Plan::default()));
        let gather = Gather {
            hidden: editor.language_servers.hidden_documents.clone(),
            loader,
            root: self.root.clone(),
            sender: self.sender.clone(),
            folders: Default::default(),
        };
        let handle = tokio::spawn(gather.run(receiver));
        self.done.clear();
        self.plan = Arc::default();
        self.task = Some(Task { handle, plans });
        self.restarts += 1;
    }

    /// Walks the disk for what changed since the model was made ([`Message::Changes`]).
    fn walk(&mut self) {
        let (Some(model), Some(loader)) = (self.model.clone(), self.loader.clone()) else {
            return;
        };
        self.walking = true;
        let sender = self.sender.clone();
        tokio::task::spawn_blocking(move || {
            let changes = vortex_codex::scan::changes(&model, &loader);
            let _ = sender.send(Message::Changes(changes));
            vortex_event::request_redraw();
        });
    }

    /// What the screens' wants were made for: the screens make them again when it changed
    /// (the map was made again, a plan is all done, the task started again).
    pub fn epoch(&self) -> (u64, u64) {
        (self.version, self.planned + self.restarts)
    }

    /// `owner` wants `wants` asked: the task gets a plan for it and the other screens' wants.
    pub fn want(&mut self, owner: Owner, editor: &Editor, wants: Wants) {
        self.wants[owner as usize] = Some(wants);
        let merged = merge(&self.wants);
        let Some(model) = self.model.as_mut() else {
            return;
        };
        let plan = plan(editor, model, &merged);
        self.send_plan(plan);
    }

    /// Whether `owner` wants anything.
    pub fn wants(&self, owner: Owner) -> bool {
        self.wants[owner as usize].is_some()
    }

    /// Whether the disk is being walked for what changed.
    pub fn is_walking(&self) -> bool {
        self.walking
    }

    /// What no server answered is to be asked again.
    pub fn forget_failures(&mut self) {
        if let Some(model) = &mut self.model {
            model.forget_failures();
            self.restarts += 1;
        }
    }

    /// What no server answered about `ids` is to be asked again: the person came back to them.
    pub fn forget_failures_of(&mut self, ids: &[NodeId]) {
        if let Some(model) = &mut self.model {
            if model.forget_failures_of(ids) {
                self.restarts += 1;
            }
        }
    }

    /// The files whose symbols came from the tags query are to be asked again, if their server
    /// answers now: it knows more of them, and names them as its other answers do.
    fn ask_untold(&mut self, editor: &Editor) {
        let Some(model) = &mut self.model else {
            return;
        };
        self.untold.retain(|&file| {
            let path = model.root.join(model.path(file));
            let answers = answers(editor, &path, Ask::DocumentSymbols);
            if answers {
                model.forget_symbols(file);
            }
            !answers
        });
    }

    /// `owner` wants nothing any more (its screen closed): the others say again what they want.
    pub fn drop_wants(&mut self, owner: Owner) {
        if self.wants[owner as usize].take().is_some() {
            self.restarts += 1;
        }
    }

    /// Stops the gathering task: what it was asked and didn't answer is asked again next time.
    fn stop(&mut self) {
        self.task = None;
        self.offering.clear();
        if let Some(model) = &mut self.model {
            model.reset_loading();
        }
    }

    /// What a server answered before it had loaded the workspace is asked again once it has, or
    /// once it is `gone`.
    fn forget_early(&mut self, gone: impl Fn(&Arc<Settling>) -> bool) {
        if let Some(model) = &mut self.model {
            if self.early.forget(model, gone) {
                self.dirty_edges = true;
                self.restarts += 1;
            }
        }
    }

    /// Whether the gathering runs (a Codex screen is open).
    pub fn is_running(&self) -> bool {
        self.task.is_some()
    }

    /// Invalidates the files whose buffers changed since they were last seen; a language server
    /// that became ready since makes the screens say again what they want, for it to answer.
    pub fn sync(&mut self, editor: &Editor) {
        let ready = editor
            .language_servers
            .iter_clients()
            .filter(|client| {
                let settled = client.settling().is_settled();
                // drawn again once it has, and once it has loaded: the screens ask then
                if !client.settling().has_loaded()
                    && self.is_running()
                    && self.settling.insert(client.id())
                {
                    let settling = client.settling().clone();
                    tokio::spawn(async move {
                        settling.settled().await;
                        vortex_event::request_redraw();
                        settling.loaded().await;
                        vortex_event::request_redraw();
                    });
                }
                settled
            })
            .count();
        if ready != self.ready_servers {
            self.ready_servers = ready;
            self.restarts += 1;
            self.ask_untold(editor);
        }
        if !self.early.is_empty() {
            let mut clients = editor.language_servers.iter_clients();
            let running: Vec<_> = clients.by_ref().map(|client| client.settling()).collect();
            self.forget_early(|server| !running.iter().any(|one| Arc::ptr_eq(one, server)));
        }
        let Some(model) = &mut self.model else {
            return;
        };
        for doc in editor.documents() {
            let Some(path) = doc.path() else {
                continue;
            };
            let Some(file) = model.file(path) else {
                continue;
            };
            let version = doc.version();
            let seen = self.versions.insert(path.to_path_buf(), version);
            // a buffer seen for the first time differs from the disk only if it is modified
            let changed = match seen {
                Some(seen) => seen != version,
                None => doc.is_modified(),
            };
            if changed {
                let code = matches!(model.node(file).kind, NodeKind::File { code: true, .. });
                let lines = if code {
                    vortex_codex::scan::count_lines(&doc.text().to_string())
                } else {
                    0
                };
                model.invalidate(path, Why::Edited { lines });
                self.dirty_nodes = true;
                self.recount = true;
            }
        }
    }

    /// Takes what the tasks sent; makes the map again when something changed and the last
    /// rebuild is old enough (else a redraw comes back for it).
    pub fn poll(&mut self) {
        while let Ok(message) = self.messages.try_recv() {
            match message {
                Message::Scanned(Err(error)) => {
                    self.scanning = false;
                    self.failed = Some(error);
                }
                Message::Scanned(Ok(model)) => {
                    self.scanning = false;
                    self.model = Some(*model);
                    self.dirty_nodes = true;
                    self.recount = true;
                }
                Message::Changes(changes) => {
                    self.walking = false;
                    if changes.is_empty() {
                        continue;
                    }
                    let Some(model) = &mut self.model else {
                        continue;
                    };
                    for path in &changes.nested {
                        model.add_nested(path);
                    }
                    for (path, why, stamp) in changes.files {
                        // a buffer's own changes are its version's, not the disk's
                        if matches!(why, Why::Changed { .. }) && self.versions.contains_key(&path) {
                            if let (Some(file), Some(stamp)) = (model.file(&path), stamp) {
                                model.set_stamp(file, stamp);
                            }
                            continue;
                        }
                        model.invalidate(&path, why);
                        if let (Some(file), Some(stamp)) = (model.file(&path), stamp) {
                            model.set_stamp(file, stamp);
                        }
                    }
                    self.dirty_nodes = true;
                    self.recount = true;
                }
                Message::Sites(counts) => {
                    let Some(model) = &mut self.model else {
                        continue;
                    };
                    if self.counted.done < self.counted.files {
                        let list = self.map.is_none().then_some(self.root.as_path());
                        self.counted.add(&counts, list);
                    }
                    for (path, mut counts) in counts {
                        if let Some(file) = model.file(&path) {
                            self.names.insert(file, std::mem::take(&mut counts.names));
                            model.set_counted(file, counts);
                        }
                    }
                    // a weight, not a node: the layout stays
                    self.dirty_edges = true;
                }
                Message::Counted => {
                    // what changed while counting is counted next
                    self.counting = false;
                    self.recount = true;
                }
                Message::Update(update) => {
                    let Some(model) = &mut self.model else {
                        continue;
                    };
                    match model.apply(update) {
                        Changed::Nodes => self.dirty_nodes = true,
                        Changed::Edges => self.dirty_edges = true,
                        Changed::Nothing => {}
                    }
                }
                // one of an earlier round is to be done again
                Message::Done(_, round) if round != self.plan.round => {}
                Message::Done(job, _) => {
                    if let Job::Symbols { file, server, .. } = &job {
                        if let Some(file) = self.model.as_ref().and_then(|model| model.file(file)) {
                            match server {
                                Some(_) => self.untold.remove(&file),
                                None => self.untold.insert(file),
                            };
                        }
                    }
                    self.done.insert(job);
                    // the plan holds only the next imports, and the next functions: when they are
                    // all done, the screen makes the next one (even if no answer changed the
                    // map)
                    let (answered, answerable) = self.plan.imports;
                    let all_done = |functions: bool| {
                        let mut jobs = self.plan.jobs.iter();
                        jobs.all(|job| {
                            self.done.contains(job)
                                || (functions
                                    && !matches!(job, Job::Calls { .. } | Job::Callers { .. }))
                        })
                    };
                    if (answered < answerable && all_done(false))
                        || (self.plan.more_functions && all_done(true))
                    {
                        self.planned += 1;
                    }
                }
                Message::Expanded { folder, found } => {
                    self.expanding.remove(&folder);
                    let Some(model) = &mut self.model else {
                        continue;
                    };
                    let Some(id) = model.find(&folder) else {
                        continue;
                    };
                    if model.node(id).nested != Nested::Unscanned {
                        continue;
                    }
                    model.set_scanned(id);
                    found.add_to(model);
                    self.dirty_nodes = true;
                    self.recount = true;
                }
                Message::Walking(walked) => {
                    if let Some(model) = &mut self.model {
                        if matches!(model.history(), History::Walking { .. }) {
                            model.set_history(History::Walking { walked });
                        }
                    }
                }
                Message::Walked(walked) => {
                    let Some(model) = &mut self.model else {
                        continue;
                    };
                    match *walked {
                        Ok((coupling, head, workdir)) => {
                            model.set_coupling(&coupling, &workdir);
                            model.set_history(History::Done {
                                walked: coupling.walked,
                                head,
                            });
                        }
                        Err(error) => model.set_history(History::Failed(error)),
                    }
                    self.dirty_edges = true;
                }
                Message::HeadMoved => {
                    // walked again when a file's Bibliography shows it; the counts stay meanwhile
                    if let Some(model) = &mut self.model {
                        model.set_history(History::NotAsked);
                    }
                }
                Message::Early(file, settling) => {
                    if let Some(file) = self.model.as_ref().and_then(|model| model.file(&file)) {
                        self.early.add(file, settling);
                    }
                }
                Message::Offered(offers) => {
                    if let Some(model) = &mut self.model {
                        model.set_offers(self.early.read(offers));
                        // no node of the map: its layout stays
                        self.dirty_edges = true;
                    }
                }
                Message::Built(map) => {
                    self.map = Some(*map);
                    self.version += 1;
                    self.building = false;
                    self.built = Instant::now();
                }
            }
        }
        self.forget_early(|_| false);
        self.count_sites();
        let Some(model) = &self.model else {
            return;
        };
        if !(self.dirty_nodes || self.dirty_edges) || self.building {
            return;
        }
        if self.map.is_some() && self.built.elapsed() < self.gap {
            if !self.redraw_pending {
                self.redraw_pending = true;
                let wait = self.gap - self.built.elapsed();
                tokio::spawn(async move {
                    tokio::time::sleep(wait).await;
                    vortex_event::request_redraw();
                });
            }
            return;
        }
        // made in the background from a copy of the model: the graph, its layout and its
        // facts take time on a big repository, and the screen keeps drawing the last map
        // meanwhile (the model's ids stay the same, so the screen's places stay valid)
        let layout = match (&self.map, self.dirty_nodes) {
            (Some(map), false) => Some(map.layout.clone()),
            _ => None,
        };
        let copying = Instant::now();
        let model = model.clone();
        // the copy is the editor's thread's share: rebuilds come no closer than five times it,
        // so that on a very big repository it takes at most a fifth of that thread
        self.gap = REBUILD.max(copying.elapsed() * 5);
        let sender = self.sender.clone();
        self.building = true;
        self.redraw_pending = false;
        self.dirty_nodes = false;
        self.dirty_edges = false;
        tokio::task::spawn_blocking(move || {
            let map = Map::new(&model, layout);
            let _ = sender.send(Message::Built(Box::new(map)));
            vortex_event::request_redraw();
        });
    }

    /// Counts the import sites of the code files not counted yet (all of them after the first
    /// scan, the changed ones later), in the background on half the cores: until a language
    /// server resolves the imports, they are the files' links out, and weigh in the Index.
    fn count_sites(&mut self) {
        if self.counting || !self.recount || !self.is_running() {
            return;
        }
        let (Some(model), Some(loader)) = (&self.model, &self.loader) else {
            return;
        };
        self.recount = false;
        let files = model.uncounted();
        if files.is_empty() {
            return;
        }
        self.counting = true;
        if self.counted.files == 0 {
            self.counted.files = files.len();
        }
        let loader = loader.clone();
        let sender = self.sender.clone();
        let threads = std::thread::available_parallelism()
            .map_or(1, |n| n.get() / 2)
            .max(1);
        // the counting threads are not the runtime's: the redraw needs its handle
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let send = |batch| {
                let _ = sender.send(Message::Sites(batch));
                let _runtime = runtime.enter();
                vortex_event::request_redraw();
            };
            vortex_codex::scan::count_sites(&files, &loader, threads, &send);
            let _ = sender.send(Message::Counted);
        });
    }

    /// Scans the contents of the nested repository `id` (a submodule) in the background, if
    /// they aren't yet: Codex focused it, or opens on a path inside it.
    pub fn expand(&mut self, id: NodeId, editor: &Editor) {
        let Some(model) = &self.model else {
            return;
        };
        if model.node(id).nested != Nested::Unscanned {
            return;
        }
        let folder = model.root.join(model.path(id));
        if !self.expanding.insert(folder.clone()) {
            return;
        }
        let loader = editor.syn_loader.load_full();
        let sender = self.sender.clone();
        tokio::task::spawn_blocking(move || {
            let found = vortex_codex::scan::scan_folder(&folder, &loader);
            let _ = sender.send(Message::Expanded { folder, found });
            vortex_event::request_redraw();
        });
    }

    /// Walks the history for the Bibliography's "Changes with", in the background, if it isn't
    /// walked yet: a file's Bibliography shows it.
    pub fn want_history(&mut self) {
        let (Some(model), Some((providers, trust, most))) = (&mut self.model, &self.vcs) else {
            return;
        };
        if *model.history() != History::NotAsked {
            return;
        }
        if *most == 0 {
            model.set_history(History::Failed("off".to_string()));
            return;
        }
        model.set_history(History::Walking { walked: 0 });
        let (providers, trust, most) = (providers.clone(), *trust, *most);
        let (sender, root) = (self.sender.clone(), self.root.clone());
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let mut counter = Counter::default();
            let walked = providers.for_each_commit_files(&root, trust, most, |files| {
                counter.add(&files);
                if counter.walked % HISTORY_STEP == 0 {
                    let _ = sender.send(Message::Walking(counter.walked));
                    let _runtime = runtime.enter();
                    vortex_event::request_redraw();
                }
                // the session is gone (another repository): nobody waits
                !sender.is_closed()
            });
            let walked = walked
                .map(|(head, workdir)| (counter.coupling(), head, workdir))
                .map_err(|error| error.to_string());
            let _ = sender.send(Message::Walked(Box::new(walked)));
            let _runtime = runtime.enter();
            vortex_event::request_redraw();
        });
    }

    /// Sends the task a new plan, if it differs from the last one. The relations the last plan
    /// asked and the new one doesn't, not all answered, are forgotten (their requests stop):
    /// asked again when shown.
    pub fn send_plan(&mut self, plan: Plan) {
        if plan == *self.plan {
            return;
        }
        if plan.round != self.plan.round {
            self.done.clear();
        }
        if let Some(model) = &mut self.model {
            for job in &self.plan.jobs {
                if let Job::Related {
                    symbol, relation, ..
                } = job
                {
                    if !self.done.contains(job) && !plan.jobs.contains(job) {
                        model.drop_related(*symbol, *relation);
                    }
                }
            }
        }
        let plan = Arc::new(plan);
        self.plan = plan.clone();
        if let Some(task) = &self.task {
            let _ = task.plans.send(plan);
        }
    }

    /// The code files read so far for the names in them, and how many there are, until all are.
    pub fn names_read(&self) -> Option<(usize, usize)> {
        (self.counting || self.recount).then_some((self.counted.done, self.counted.files))
    }

    /// Whether the weights are all in: every file's import sites counted, and the imports of
    /// every file a server can answer resolved, so every file's importers are known.
    pub fn weights_in(&self) -> bool {
        let (answered, answerable) = self.plan.imports;
        !self.counting && !self.recount && answered >= answerable
    }

    /// Whether a server answered every import that one can, and the map has it all.
    pub fn all_imports_answered(&self) -> bool {
        self.plan.imports.0 > 0 && self.weights_in() && self.maps_behind() == 0
    }

    /// Whether everything that orders the Index is in.
    pub fn order_in(&self) -> bool {
        let pending = [
            // every file's sites and importers
            !self.weights_in(),
        ];
        !pending.contains(&true)
    }

    /// Whether the plan still has a job, not done, for a file under `under` (a path on disk):
    /// its facts are not all in yet.
    /// Calls and callers don't weigh: only symbols and imports count.
    pub fn pending_under(&self, under: &Path) -> bool {
        self.plan.jobs.iter().any(|job| {
            matches!(job, Job::Symbols { .. } | Job::Imports { .. })
                && job.file().starts_with(under)
                && !self.done.contains(job)
        })
    }

    /// Whether the plan has a job for `job`'s request not done yet (asked and not answered).
    pub fn is_pending(&self, matches: impl Fn(&Job) -> bool) -> bool {
        self.plan
            .jobs
            .iter()
            .any(|job| matches(job) && !self.done.contains(job))
    }

    /// How many maps from now hold everything that arrived: one for a rebuild under way (it
    /// has what arrived before it started), one more for what arrived since (the next rebuild).
    pub fn maps_behind(&self) -> u64 {
        u64::from(self.building) + u64::from(self.dirty_nodes || self.dirty_edges)
    }

    /// How many of the plan's jobs of each kind are done: `(symbols, calls, callers,
    /// imports)`, each as `(done, total)`; the imports over the whole repository (the files a
    /// server can answer).
    pub fn progress(&self) -> [(usize, usize); 4] {
        let mut counts = [(0, 0); 4];
        for job in &self.plan.jobs {
            let index = match job {
                Job::Symbols { .. } => 0,
                Job::Calls { .. } => 1,
                Job::Callers { .. } | Job::Related { .. } => 2,
                // counted over the whole repository: the plan holds only the next few
                Job::Imports { .. } => continue,
            };
            counts[index].1 += 1;
            counts[index].0 += self.done.contains(job) as usize;
        }
        counts[3] = self.plan.imports;
        counts
    }
}

/// What a screen wants asked, in its order; [`plan`] turns it into jobs.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Wants {
    /// Files whose symbols to show (the focus's first, then the drawn ones nearest the cursor).
    pub symbols: Vec<NodeId>,
    /// Functions whose calls (callees) to show, in order (the cursor's first, then the ones on
    /// screen nearest it).
    pub calls: Vec<NodeId>,
    /// Functions whose callers to show, in the same order: asked only for what is shown.
    pub callers: Vec<NodeId>,
    /// Files whose imports to show, nearest the cursor first.
    pub imports: Vec<NodeId>,
    /// The relations of symbols the Bibliography shows (the focus's and the cursor's).
    pub related: Vec<(NodeId, Relation)>,
}

impl Wants {
    /// Adds what `other` wants and this doesn't, after its own.
    pub fn extend(&mut self, other: Wants) {
        fn join<T: Clone + Eq + std::hash::Hash>(list: &mut Vec<T>, more: Vec<T>) {
            if list.is_empty() {
                *list = more;
                return;
            }
            let mut seen: HashSet<T> = list.iter().cloned().collect();
            list.extend(more.into_iter().filter(|item| seen.insert(item.clone())));
        }
        join(&mut self.symbols, other.symbols);
        join(&mut self.calls, other.calls);
        join(&mut self.callers, other.callers);
        join(&mut self.imports, other.imports);
        join(&mut self.related, other.related);
    }

    /// What it asks of a language server: of what, and the request.
    pub fn asks(&self) -> impl Iterator<Item = (NodeId, Ask)> + '_ {
        let functions = self.calls.iter().chain(&self.callers);
        let imports = self.imports.iter().map(|&file| (file, Ask::Definition));
        let related = self.related.iter();
        functions
            .map(|&function| (function, Ask::CallHierarchy))
            .chain(imports)
            .chain(related.map(|&(symbol, relation)| (symbol, ask_of(relation))))
    }
}

/// The wants of all owners as one: the Index's symbols, calls, callers and relations first (it
/// follows the cursor), then the others'; the others' imports first (a few files), then the
/// Index's (every file of the repository, in the background).
fn merge(wants: &[Option<Wants>; OWNERS]) -> Wants {
    let mut all = Wants::default();
    for wants in wants.iter().flatten() {
        all.extend(Wants {
            imports: Vec::new(),
            ..wants.clone()
        });
    }
    for wants in wants.iter().rev().flatten() {
        all.extend(Wants {
            imports: wants.imports.clone(),
            ..Wants::default()
        });
    }
    all
}

/// The server request that answers `relation`.
pub fn ask_of(relation: Relation) -> Ask {
    match relation {
        Relation::Implementations => Ask::Implementation,
        Relation::Definition => Ask::Definition,
        Relation::TypeDefinition => Ask::TypeDefinition,
        Relation::References => Ask::References,
    }
}

/// Whether a running server answers `ask` for the file at `path` (its language's servers).
pub fn answers(editor: &Editor, path: &Path, ask: Ask) -> bool {
    server_for(editor, path, ask, &mut Vec::new()).is_some()
}

/// Why no running server answers what was asked for the file at `path` (`what`: `imports`,
/// `calls`), on the first line, and what to do about it on the next ones: a note of the Index,
/// or one line ([`vortex_codex_layout::index::one_line`]) for an error. `started` says Codex
/// already started the language's servers: opening a file wouldn't help.
pub fn no_server(editor: &Editor, started: bool, path: &Path, what: &str) -> String {
    if !editor.config().lsp.enable {
        return format!("no server for {what}\nlanguage servers are off\n(lsp.enable)");
    }
    let loader = editor.syn_loader.load();
    let Some(language) = loader.language_for_filename(path) else {
        return format!("no server for {what}\nno language for this file");
    };
    let config = loader.language(language).config().clone();
    let lang = &config.language_id;
    let health = format!("see vx --health {lang}");
    if config.language_servers.is_empty() {
        return format!("no {lang} server configured\n{health}");
    }
    let running: Vec<Arc<Client>> = config
        .language_servers
        .iter()
        .flat_map(|features| {
            editor
                .language_servers
                .iter_clients()
                .filter(|client| client.name() == features.name)
                .cloned()
                .collect::<Vec<_>>()
        })
        .collect();
    if let Some(client) = running.iter().find(|client| is_ready(client)) {
        return format!("{} doesn't answer {what}", client.name());
    }
    if let Some(client) = running.first() {
        return format!("starting {}...", client.name());
    }
    let workspace = path
        .parent()
        .map(|dir| vortex_loader::find_workspace_in(dir).0)
        .unwrap_or_default();
    let trusted = editor
        .workspace_trust
        .query(&workspace, vortex_loader::workspace_trust::TrustQuery::Lsp)
        .is_trusted();
    if !trusted {
        return format!("no {lang} server\nthe workspace isn't trusted\nsee :workspace-trust");
    }
    if started {
        return format!("no {lang} server running\n{health}");
    }
    let open = match path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) => format!("a .{ext} file"),
        None => path.file_name().map_or("a file".to_string(), |name| {
            name.to_string_lossy().into_owned()
        }),
    };
    format!("no {lang} server running\nopen {open}, or\n{health}")
}

/// Whether a server for the file at `path` may still answer: one is starting, or is to be started
/// (`started` says Codex did that already).
pub fn is_starting(editor: &Editor, started: bool, path: &Path) -> bool {
    let config = editor.config();
    if !config.lsp.enable {
        return false;
    }
    let loader = editor.syn_loader.load();
    let Some(language) = loader.language_for_filename(path) else {
        return false;
    };
    let servers = &loader.language(language).config().language_servers;
    if !started && config.codex.start_servers && !servers.is_empty() {
        return true;
    }
    servers.iter().any(|features| {
        let mut clients = editor.language_servers.iter_clients();
        clients.any(|client| client.name() == features.name && !is_ready(client))
    })
}

/// Whether the language of the file at `path` has servers, and none of them is ready.
pub fn is_down(editor: &Editor, path: &Path) -> bool {
    let loader = editor.syn_loader.load();
    let Some(language) = loader.language_for_filename(path) else {
        return false;
    };
    let servers = &loader.language(language).config().language_servers;
    let ready = |name: &str| {
        let mut clients = editor.language_servers.iter_clients();
        clients.any(|client| client.name() == name && is_ready(client))
    };
    !servers.is_empty() && !servers.iter().any(|features| ready(&features.name))
}

/// Whether `client` can be asked: before it has loaded the workspace it answers with nothing,
/// which would be taken for a fact.
fn is_ready(client: &Client) -> bool {
    client.is_initialized() && client.settling().is_settled()
}

/// The first running server that answers `ask` for files of `path`'s language.
pub fn client_for(editor: &Editor, path: &Path, ask: Ask) -> Option<Arc<Client>> {
    let mut servers = Vec::new();
    let index = server_for(editor, path, ask, &mut servers)?;
    servers.into_iter().nth(index)
}

/// The servers running that answer `ask` for files of `path`'s language, the first one.
fn server_for(
    editor: &Editor,
    path: &Path,
    ask: Ask,
    servers: &mut Vec<Arc<Client>>,
) -> Option<usize> {
    let loader = editor.syn_loader.load();
    let language = loader.language_for_filename(path)?;
    let config = loader.language(language).config().clone();
    let client = config.language_servers.iter().find_map(|features| {
        editor
            .language_servers
            .iter_clients()
            .find(|client| {
                client.name() == features.name && is_ready(client) && asks::supports(client, ask)
            })
            .cloned()
    })?;
    match servers.iter().position(|known| known.id() == client.id()) {
        Some(index) => Some(index),
        None => {
            servers.push(client);
            Some(servers.len() - 1)
        }
    }
}

/// The plan for `wants`: each file's requests not answered yet, marked asked (the generation
/// they must answer for), with the server to ask (none for symbols: the tags query).
pub fn plan(editor: &Editor, model: &mut Model, wants: &Wants) -> Plan {
    let mut plan = Plan {
        round: model.round(),
        ..Plan::default()
    };
    let root = model.root.clone();
    let mut by_language: HashMap<(Option<String>, u8), Option<usize>> = HashMap::new();
    let mut server = |model: &Model, file: NodeId, ask: Ask, servers: &mut Vec<Arc<Client>>| {
        let language = match &model.node(file).kind {
            NodeKind::File { language, .. } => language.clone(),
            _ => None,
        };
        let key = (language, ask as u8);
        *by_language
            .entry(key)
            .or_insert_with(|| server_for(editor, &root.join(model.path(file)), ask, servers))
    };
    // a request still to answer: its generation, asking for it if nobody did
    let pending = |model: &mut Model, file: NodeId, request: Request| -> Option<u64> {
        let state = model.state(file)?;
        let load = match request {
            Request::Symbols => &state.symbols,
            Request::Imports => &state.imports,
            Request::Calls | Request::Callers => &state.calls,
        };
        match load {
            Load::NotAsked => Some(model.ask(file, request)),
            Load::Loading => Some(state.generation),
            Load::Ready { .. } | Load::Failed(_) => None,
        }
    };
    let code = |model: &Model, file: NodeId| {
        matches!(model.node(file).kind, NodeKind::File { code: true, .. })
    };
    let mut symbols = Vec::new();
    // the files answered callers wait for (their symbols bind them), after the focus's
    let waiting = model.callers_waiting();
    let wanted: Vec<NodeId> = wants
        .symbols
        .iter()
        .take(1)
        .chain(waiting.iter())
        .chain(wants.symbols.iter().skip(1))
        .copied()
        .collect();
    for &file in &wanted {
        if !code(model, file) {
            continue;
        }
        let server = server(model, file, Ask::DocumentSymbols, &mut plan.servers);
        if let Some(generation) = pending(model, file, Request::Symbols) {
            symbols.push(Job::Symbols {
                file: root.join(model.path(file)),
                generation,
                server,
            });
        }
    }
    // a function's calls and callers: its file's symbols known (the names' places), a
    // server that answers the call hierarchy
    let mut function_job = |model: &Model, function: NodeId, servers: &mut Vec<Arc<Client>>| {
        let file = model.file_of(function)?;
        let ready = model
            .state(file)
            .is_some_and(|state| matches!(state.symbols, Load::Ready { .. }));
        if !ready {
            return None;
        }
        let server = server(model, file, Ask::CallHierarchy, servers)?;
        let generation = model.state(file).map_or(0, |state| state.generation);
        Some((
            root.join(model.path(file)),
            generation,
            model.symbol_path(function)?,
            server,
        ))
    };
    let mut calls = Vec::new();
    for &function in &wants.calls {
        if model.calls_answered(function) {
            continue;
        }
        if calls.len() >= FUNCTIONS_AHEAD {
            plan.more_functions = true;
            break;
        }
        if let Some((file, generation, function, server)) =
            function_job(model, function, &mut plan.servers)
        {
            calls.push(Job::Calls {
                file,
                generation,
                function,
                server,
            });
        }
    }
    let mut callers = Vec::new();
    for &function in &wants.callers {
        if model.callers_answered(function) {
            continue;
        }
        if callers.len() >= FUNCTIONS_AHEAD {
            plan.more_functions = true;
            break;
        }
        if let Some((file, generation, function, server)) =
            function_job(model, function, &mut plan.servers)
        {
            callers.push(Job::Callers {
                file,
                generation,
                function,
                server,
            });
        }
    }
    let mut related = Vec::new();
    for &(symbol, relation) in &wants.related {
        let Some(file) = model.file_of(symbol) else {
            continue;
        };
        let ready = model
            .state(file)
            .is_some_and(|state| matches!(state.symbols, Load::Ready { .. }));
        if !ready {
            continue;
        }
        let Some(server) = server(model, file, ask_of(relation), &mut plan.servers) else {
            continue;
        };
        match model.related_state(symbol, relation) {
            RelatedState::NotAsked => model.ask_related(symbol, relation),
            RelatedState::Loading { .. } => {}
            RelatedState::Ready | RelatedState::Failed(_) => continue,
        }
        let (Some(path), Some(state)) = (model.symbol_path(symbol), model.state(file)) else {
            continue;
        };
        related.push(Job::Related {
            file: root.join(model.path(file)),
            generation: state.generation,
            symbol,
            path,
            relation,
            server,
        });
    }
    let mut imports = Vec::new();
    let (mut answered, mut answerable) = (0, 0);
    for &file in &wants.imports {
        if !code(model, file) {
            continue;
        }
        let Some(server) = server(model, file, Ask::Definition, &mut plan.servers) else {
            continue;
        };
        answerable += 1;
        let asked = model.state(file).map(|state| &state.imports);
        if matches!(asked, Some(Load::Ready { .. } | Load::Failed(_))) {
            answered += 1;
            continue;
        }
        if imports.len() >= IMPORTS_AHEAD {
            continue;
        }
        if let Some(generation) = pending(model, file, Request::Imports) {
            imports.push(Job::Imports {
                file: root.join(model.path(file)),
                generation,
                server,
            });
        }
    }
    plan.imports = (answered, answerable);
    // the focus's symbols, the Bibliography's relations, the callers and calls on screen (each
    // function's two together, nearest the cursor first), the drawn files' symbols, the imports
    let mut symbols = symbols.into_iter();
    plan.jobs.extend(symbols.next());
    plan.jobs.extend(related);
    let (mut callers, mut calls) = (callers.into_iter(), calls.into_iter());
    loop {
        let (caller, call) = (callers.next(), calls.next());
        if caller.is_none() && call.is_none() {
            break;
        }
        plan.jobs.extend(caller);
        plan.jobs.extend(call);
    }
    plan.jobs.extend(symbols);
    plan.jobs.extend(imports);
    for doc in editor.documents() {
        if let Some(path) = doc.path() {
            if path.starts_with(&root) {
                plan.texts.insert(path.to_path_buf(), doc.text().clone());
            }
        }
    }
    plan
}
