//! What the Atlas is drawn from: made when it is opened, in the background, and never before.
//!
//! - **Nothing until then**: a session has no layout, no weights and no visibility of a symbol until
//!   an Atlas on the screen asks ([`Session::atlas`]).
//! - **Whoever looks holds a watcher** (an `Arc`): once nobody does, the work under way stops at its
//!   next step.
//! - **What is drawn is a [`Drawn`]**: a map of the repository with the places and the weights made
//!   from it. While a newer one is being made, the last one stays on the screen. Off the screen,
//!   nothing newer is made: it is when the Atlas is opened again.
//! - **The places stay** until the last Codex closes, so that the Atlas opens at once again. They are
//!   made again only for a graph of another shape ([`vortex_codex_layout::shape`]); until then its
//!   nodes stand where they stood.
//! - **What is public** is read from the files whose cards are drawn, after they are drawn.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use tokio::sync::mpsc::UnboundedSender;
use vortex_codex::lsp::Ask;
use vortex_codex::model::{Model, NodeId};
use vortex_codex_layout::{layout_while, shape, Layout, NodeId as GraphId, Public, Weights};
use vortex_core::syntax::Loader;
use vortex_core::Rope;
use vortex_lsp::OffsetEncoding;
use vortex_view::Editor;

use super::{client_for, Map, Session};
use crate::codex::gather::Message;

/// A map with all that its cards are placed by.
pub struct Drawn {
    pub map: Arc<Map>,
    /// The version of the session's map that it is.
    version: u64,
    places: Places,
    /// Around the repository.
    pub weights: Weights,
}

impl Drawn {
    pub fn layout(&self) -> &Layout {
        &self.places.layout
    }
}

#[derive(Clone)]
struct Places {
    layout: Arc<Layout>,
    /// The shape of the graph that they were made for.
    shape: u64,
    /// What each place is of.
    nodes: Arc<[Option<NodeId>]>,
}

/// What a job has made.
pub(crate) enum Made {
    /// `last` unless better places are still being made.
    Drawn {
        job: u64,
        drawn: Box<Drawn>,
        last: bool,
    },
    /// Nobody looked any more.
    Stopped { job: u64 },
    /// The public symbols of files.
    Public(Vec<Read>),
}

/// The public ones among the symbols of a file; `None` where its language doesn't say.
pub(crate) struct Read {
    file: NodeId,
    symbols: Vec<NodeId>,
    public: Option<HashSet<NodeId>>,
}

#[derive(Default)]
pub struct Atlas {
    drawn: Option<Arc<Drawn>>,
    places: Option<Places>,
    /// What is known to be public, and the same in the graph that is drawn.
    read: HashMap<NodeId, Read>,
    public: Public,
    reading: HashSet<NodeId>,
    /// The job under way, and who it is for.
    job: Option<(u64, Weak<()>)>,
    jobs: u64,
    /// Who looked last.
    watcher: Weak<()>,
    /// Counts what changes the picture.
    changes: u64,
    laid_out: Arc<AtomicUsize>,
}

impl Atlas {
    /// How many times places were made, for tests.
    pub fn laid_out(&self) -> usize {
        self.laid_out.load(Ordering::Relaxed)
    }

    /// Whether anything is kept for the Atlas, for tests.
    pub fn keeps_any(&self) -> bool {
        self.drawn.is_some() || self.places.is_some() || !self.read.is_empty()
    }

    /// What was drawn last, for tests.
    pub fn drawn(&self) -> Option<&Arc<Drawn>> {
        self.drawn.as_ref()
    }

    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub fn public(&self) -> &Public {
        &self.public
    }

    /// The last Codex closed.
    pub(super) fn let_go(&mut self) {
        *self = Self {
            jobs: self.jobs,
            changes: self.changes + 1,
            laid_out: std::mem::take(&mut self.laid_out),
            ..Self::default()
        };
    }

    /// The session has a newer map: the one drawn is of use only while somebody looks at it.
    pub(super) fn has_aged(&mut self) {
        if self.watcher.strong_count() == 0 {
            self.drawn = None;
        }
    }

    fn begin(
        &mut self,
        map: Arc<Map>,
        version: u64,
        watcher: &Arc<()>,
        sender: UnboundedSender<Message>,
    ) {
        self.jobs += 1;
        let job = self.jobs;
        let watcher = Arc::downgrade(watcher);
        self.job = Some((job, watcher.clone()));
        let (places, blank) = (self.places.clone(), self.drawn.is_none());
        let laid_out = self.laid_out.clone();
        tokio::task::spawn_blocking(move || {
            let goes_on = || watcher.strong_count() > 0;
            let send = |made| {
                let _ = sender.send(Message::Atlas(made));
                vortex_event::request_redraw();
            };
            let drawn = |layout, shape, weights| {
                let nodes = 0..map.graph.len() as u32;
                let nodes = nodes.map(|id| map.to_model.get(&GraphId(id)).copied());
                Box::new(Drawn {
                    map: map.clone(),
                    version,
                    places: Places {
                        layout,
                        shape,
                        nodes: nodes.collect(),
                    },
                    weights,
                })
            };
            let weights = Weights::by_links(&map.graph);
            let shape = shape(&map.graph);
            if let Some(places) = places {
                let same = places.shape == shape;
                if same || blank {
                    let layout = match same {
                        true => places.layout,
                        false => Arc::new(carried(&places, &map)),
                    };
                    let drawn = drawn(layout, shape, weights.clone());
                    send(Made::Drawn {
                        job,
                        drawn,
                        last: same,
                    });
                }
                if same {
                    return;
                }
            }
            if goes_on() {
                laid_out.fetch_add(1, Ordering::Relaxed);
            }
            send(match layout_while(&map.graph, &goes_on) {
                Some(layout) => Made::Drawn {
                    job,
                    drawn: drawn(Arc::new(layout), shape, weights),
                    last: true,
                },
                None => Made::Stopped { job },
            });
        });
    }

    /// Takes what a job made. `version` is that of the session's map.
    pub(super) fn take(&mut self, made: Made, model: Option<&Model>, version: u64) {
        let ours = |job: u64, of: &Option<(u64, Weak<()>)>| {
            of.as_ref().is_some_and(|(current, _)| *current == job)
        };
        match made {
            Made::Drawn { job, drawn, last } if ours(job, &self.job) => {
                if last {
                    self.job = None;
                    self.places = Some(drawn.places.clone());
                }
                if self.watcher.strong_count() > 0 || drawn.version == version {
                    self.drawn = Some(Arc::from(drawn));
                    self.show_public(model);
                }
            }
            Made::Stopped { job } if ours(job, &self.job) => self.job = None,
            // (of a job that another one took over from)
            Made::Drawn { .. } | Made::Stopped { .. } => {}
            Made::Public(read) => {
                let read = read
                    .into_iter()
                    .filter(|read| self.reading.remove(&read.file));
                let read: Vec<Read> = read.collect();
                self.read
                    .extend(read.into_iter().map(|read| (read.file, read)));
                self.show_public(model);
            }
        }
    }

    /// Says what is known to be public in the ids of the graph that is drawn.
    fn show_public(&mut self, model: Option<&Model>) {
        self.changes += 1;
        self.public.files.clear();
        let (Some(drawn), Some(model)) = (&self.drawn, model) else {
            return;
        };
        // (a file told again has other symbols: it is read again)
        self.read
            .retain(|&file, read| model.symbols(file) == read.symbols);
        let id = |node: &NodeId| drawn.map.to_graph.get(node).copied();
        for (file, read) in &self.read {
            if let Some(file) = id(file) {
                let public = read.public.as_ref();
                let public = public.map(|public| public.iter().filter_map(id).collect());
                self.public.files.insert(file, public);
            }
        }
    }
}

/// The places of `map`'s nodes as they were in `places`.
fn carried(places: &Places, map: &Map) -> Layout {
    let nodes = places.nodes.iter().enumerate();
    let nodes = nodes.filter_map(|(at, node)| Some(((*node)?, GraphId(at as u32))));
    let was: HashMap<NodeId, GraphId> = nodes.collect();
    let was = |id| was.get(map.to_model.get(&id)?).copied();
    places.layout.carried(map.graph.len(), was)
}

/// A file to read for what is public in it.
struct ToRead {
    file: NodeId,
    path: PathBuf,
    open: Option<Rope>,
    /// How its symbols' places are counted.
    encoding: OffsetEncoding,
    symbols: Vec<(NodeId, Option<(u32, u32)>)>,
}

impl ToRead {
    fn read(self, loader: &Loader) -> Read {
        let on_disk = || Some(Rope::from(std::fs::read_to_string(&self.path).ok()?));
        let text = self.open.clone().or_else(on_disk);
        let sites = text
            .and_then(|text| vortex_codex::syntax::sites(loader, &self.path, &text, self.encoding));
        let public = sites.and_then(|sites| sites.public).map(|public| {
            let named = |at: &Option<(u32, u32)>| at.is_some_and(|at| public.contains(&at));
            let symbols = self.symbols.iter().filter(|(_, at)| named(at));
            symbols.map(|&(symbol, _)| symbol).collect()
        });
        Read {
            file: self.file,
            symbols: self.symbols.into_iter().map(|(symbol, _)| symbol).collect(),
            public,
        }
    }
}

impl Session {
    /// The Atlas, for the screen that holds `watcher` and draws it now: the last that was made. A
    /// newer one is on its way if there is anything newer.
    pub fn atlas(&mut self, watcher: &Arc<()>) -> Option<Arc<Drawn>> {
        self.atlas.watcher = Arc::downgrade(watcher);
        let map = self.map.as_ref()?;
        let drawn = self.atlas.drawn.clone();
        let is_new = |drawn: &Arc<Drawn>| drawn.version == self.version;
        let job = self.atlas.job.as_ref();
        let is_busy = job.is_some_and(|(_, watcher)| watcher.strong_count() > 0);
        if !drawn.as_ref().is_some_and(is_new) && !is_busy {
            let (map, sender) = (map.clone(), self.sender.clone());
            self.atlas.begin(map, self.version, watcher, sender);
        }
        drawn
    }

    /// Reads what is public in `files` (of the graph that is drawn), in the background.
    pub fn read_public(&mut self, editor: &Editor, files: &[GraphId]) {
        let (Some(model), Some(drawn)) = (&self.model, &self.atlas.drawn) else {
            return;
        };
        let mut wanted = Vec::new();
        for file in files.iter().filter_map(|id| drawn.map.to_model.get(id)) {
            let symbols = model.symbols(*file);
            if symbols.is_empty() || !self.atlas.reading.insert(*file) {
                continue;
            }
            let path = model.root.join(model.path(*file));
            wanted.push(ToRead {
                file: *file,
                open: open_text(editor, &path),
                encoding: self.encoding_of(editor, *file, &path),
                path,
                symbols: symbols
                    .into_iter()
                    .map(|symbol| (symbol, model.node(symbol).name_at))
                    .collect(),
            });
        }
        if wanted.is_empty() {
            return;
        }
        let (loader, sender) = (editor.syn_loader.load_full(), self.sender.clone());
        tokio::task::spawn_blocking(move || {
            let read = wanted.into_iter().map(|file| file.read(&loader));
            let _ = sender.send(Message::Atlas(Made::Public(read.collect())));
            vortex_event::request_redraw();
        });
    }

    fn encoding_of(&self, editor: &Editor, file: NodeId, path: &Path) -> OffsetEncoding {
        let told = (!self.untold.contains(&file))
            .then(|| client_for(editor, path, Ask::DocumentSymbols))
            .flatten();
        told.map_or(OffsetEncoding::Utf8, |client| client.offset_encoding())
    }
}

fn open_text(editor: &Editor, path: &Path) -> Option<Rope> {
    let doc = editor.document_by_path(path)?;
    Some(doc.text().clone())
}
