//! What functions do ([`vortex_codex::steps`]), as it was told, what the calls that were opened lead
//! to, and when a function's callers call it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use vortex_codex::lsp::Ask;
use vortex_codex::model::{EdgeKind, Load, Model, NodeId, NodeKind};
use vortex_codex_layout::SymbolKind;
use vortex_view::Editor;

use super::plan::{bare, Wants};
use super::servers::server_for;
use super::Session;
use crate::codex::gather::does::{Defined, Opened, Site, Told, SEVERAL};
use crate::codex::gather::{Job, Plan};

/// How many of each are kept.
const KEPT: usize = 64;
/// The most callers whose way to a function is told.
const CALLERS: usize = 60;

/// A function: its file, and the place of its name.
type At = (PathBuf, (u32, u32));
/// A call: its file, and the byte of its name.
pub type Call = (PathBuf, usize);

/// What a call was opened to, and how many more there are.
#[derive(Debug, Clone, Default)]
pub struct To {
    pub functions: Vec<Opened>,
    pub more: usize,
}

#[derive(Default)]
pub(super) struct Known {
    /// Counts the changes of the files that something was told of.
    changes: u64,
    /// With the model's round and the names known when it was asked.
    told: Vec<(At, (u64, usize), Told)>,
    opened: Vec<(Call, u64, To)>,
    ways: Vec<(At, Vec<Site>, Vec<String>)>,
    /// Where functions are defined, with the model's round and of how many files' names that is.
    functions: Option<((u64, usize), Arc<Defined>)>,
}

/// Puts `new` at the end of `known`, in the place of the one that `is` finds.
fn keep<T>(known: &mut Vec<T>, new: T, is: impl Fn(&T) -> bool) {
    known.retain(|one| !is(one));
    if known.len() >= KEPT {
        known.remove(0);
    }
    known.push(new);
}

fn at_of(model: &Model, id: NodeId) -> Option<At> {
    let file = model.file_of(id)?;
    Some((model.root.join(model.path(file)), model.node(id).name_at?))
}

impl Session {
    /// Whether what `id`, a function, does is told step by step: its language has a query for it.
    pub fn tells_steps(&self, model: &Model, id: NodeId) -> bool {
        let node = model.node(id);
        let is_one = matches!(node.kind, NodeKind::Member { callable: true }) && !node.gone;
        let Some(file) = model.file_of(id).filter(|_| is_one) else {
            return false;
        };
        let Some(loader) = &self.loader else {
            return false;
        };
        let language = loader.language_for_filename(&model.path(file));
        let has_query = language.is_some_and(|language| loader.steps_query(language).is_some());
        // (a declaration has no steps: what is known of it is where it is implemented)
        has_query
            && self
                .steps_of(model, id)
                .is_none_or(|told| told.function.is_some())
    }

    pub fn steps_of(&self, model: &Model, id: NodeId) -> Option<&Told> {
        let at = at_of(model, id)?;
        let mut told = self.steps.told.iter();
        told.find(|(known, ..)| *known == at)
            .map(|(_, _, told)| told)
    }

    pub fn opened(&self, call: &Call) -> Option<&To> {
        let mut opened = self.steps.opened.iter();
        opened
            .find(|(known, ..)| known == call)
            .map(|(_, _, to)| to)
    }

    /// Counts the changes of the files that something was told of: what was opened of them is of
    /// another text.
    pub fn steps_changed(&self) -> u64 {
        self.steps.changes
    }

    /// When each caller of `id` calls it.
    pub fn ways_to(&self, model: &Model, id: NodeId) -> Vec<(NodeId, String)> {
        let known = at_of(model, id).and_then(|at| {
            let mut ways = self.steps.ways.iter();
            ways.find(|(known, ..)| *known == at)
        });
        let Some((_, sites, ways)) = known else {
            return Vec::new();
        };
        let callers = Self::callers(model, id);
        let mut said = Vec::new();
        for (caller, site) in callers {
            let at = sites.iter().position(|known| *known == site);
            if let Some(way) = at.map(|at| &ways[at]).filter(|way| !way.is_empty()) {
                said.push((caller, way.clone()));
            }
        }
        said
    }

    fn callers(model: &Model, id: NodeId) -> Vec<(NodeId, Site)> {
        let callers = model.callers_of(id).into_iter().take(CALLERS);
        let site = |caller: NodeId| {
            let span = model.node(caller).span?;
            let file = model.file_of(caller)?;
            let site = Site {
                path: model.root.join(model.path(file)),
                lines: (span.start.0, span.end.0),
                calls: model.sites_of(caller, id, EdgeKind::Calls),
            };
            Some((caller, site))
        };
        callers.filter_map(site).collect()
    }

    /// Where the function `name` is, if the repository has only one of it.
    pub fn named_once(&self, name: &str) -> Option<(PathBuf, (u32, u32))> {
        let model = self.model.as_ref()?;
        let mut found = self.names.iter().flat_map(|(&file, names)| {
            let functions = names.iter().filter(|one| {
                *one.name == *name && matches!(one.what, SymbolKind::Function | SymbolKind::Method)
            });
            functions.map(move |one| (file, one.at))
        });
        let (file, at) = found.next()?;
        found
            .next()
            .is_none()
            .then(|| (model.root.join(model.path(file)), at))
    }

    /// How many files' names are known; 0 while they are being read.
    fn names_known(&self) -> usize {
        match self.names_read() {
            Some(_) => 0,
            None => self.names.len(),
        }
    }

    /// Where the functions of the repository are, read again when more names were.
    fn functions(&mut self) -> Arc<Defined> {
        let round = self.model.as_ref().map_or(0, |model| model.round());
        let read = (round, self.names.len());
        if let Some((of, functions)) = &self.steps.functions {
            if *of == read {
                return functions.clone();
            }
        }
        let mut functions: HashMap<Box<str>, Vec<PathBuf>> = HashMap::new();
        if let Some(model) = &self.model {
            for (&file, names) in &self.names {
                let mut seen = HashSet::new();
                for name in names.iter() {
                    let is_one = matches!(name.what, SymbolKind::Function | SymbolKind::Method);
                    if !is_one || !seen.insert(&name.name) {
                        continue;
                    }
                    let files = functions.entry(name.name.clone()).or_default();
                    // (one more than are ever told says that there are too many)
                    if files.len() <= SEVERAL {
                        files.push(model.root.join(model.path(file)));
                    }
                }
            }
        }
        for files in functions.values_mut() {
            files.sort();
        }
        let functions = Arc::new(functions);
        self.steps.functions = Some((read, functions.clone()));
        functions
    }

    /// Adds to `plan` what tells the steps that are wanted and not known.
    pub(super) fn plan_steps(&mut self, editor: &Editor, wants: &Wants, plan: &mut Plan) {
        let names = self.names_known();
        let Some(model) = &self.model else {
            return;
        };
        let generation = |path: &Path| {
            let state = model.file(path).and_then(|file| model.state(file));
            state.map_or(0, |state| state.generation)
        };
        let mut jobs = Vec::new();
        for &id in &wants.does {
            let Some((file, at)) = at_of(model, id) else {
                continue;
            };
            let state = model.file_of(id).and_then(|file| model.state(file));
            if !state.is_some_and(|state| matches!(state.symbols, Load::Ready { .. })) {
                continue;
            }
            let asked = (model.round(), names);
            let is_known = self.steps.told.iter().any(|(known, of, told)| {
                *known == (file.clone(), at) && *of == asked && told.leads.is_some()
            });
            if !is_known {
                jobs.push(Job::Does {
                    generation: generation(&file),
                    at,
                    name: bare(&model.node(id).name).to_string(),
                    server: server_for(editor, &file, Ask::Definition, &mut plan.servers),
                    names,
                    file,
                });
            }
        }
        for (file, at) in &wants.opens {
            let known = self.opened(&(file.clone(), *at));
            if known.is_none() {
                jobs.push(Job::Opens {
                    file: file.clone(),
                    generation: generation(file),
                    at: *at,
                    server: server_for(editor, file, Ask::Definition, &mut plan.servers),
                });
            }
        }
        for &id in &wants.ways {
            let Some((file, at)) = at_of(model, id) else {
                continue;
            };
            let sites: Vec<Site> = Self::callers(model, id)
                .into_iter()
                .map(|it| it.1)
                .collect();
            let mut ways = self.steps.ways.iter();
            let known = ways.any(|(known, of, _)| *known == (file.clone(), at) && *of == sites);
            if !known && !sites.is_empty() {
                jobs.push(Job::Ways {
                    generation: generation(&file),
                    at,
                    name: bare(&model.node(id).name).to_string(),
                    sites,
                    file,
                });
            }
        }
        if jobs.is_empty() {
            return;
        }
        // (after the symbols of the page's file)
        let from = plan.jobs.len().min(1);
        plan.jobs.splice(from..from, jobs);
        plan.functions = self.functions();
    }

    fn is_current(&self, file: &Path, generation: u64) -> bool {
        let model = self.model.as_ref();
        let state = model.and_then(|model| model.state(model.file(file)?));
        state.map_or(0, |state| state.generation) == generation
    }

    pub(super) fn told_steps(&mut self, at: At, generation: u64, mut told: Told) {
        if !self.is_current(&at.0, generation) {
            return;
        }
        let round = self.model.as_ref().map_or(0, |model| model.round());
        let names = self.names_known();
        let mut known = self.steps.told.iter();
        let known = known.find(|(known, ..)| *known == at);
        if let (None, Some((_, _, known))) = (&told.leads, known) {
            // (asked again: what was known stays until it is told)
            let text = |told: &Told| told.file.as_ref().map(|file| file.text.clone());
            if text(known) == text(&told) {
                told.leads.clone_from(&known.leads);
            }
        }
        let new = (at.clone(), (round, names), told);
        keep(&mut self.steps.told, new, |(known, ..)| *known == at);
    }

    pub(super) fn told_opened(&mut self, call: Call, generation: u64, to: To) {
        if self.is_current(&call.0, generation) {
            let new = (call.clone(), generation, to);
            keep(&mut self.steps.opened, new, |(known, ..)| *known == call);
        }
    }

    pub(super) fn told_ways(&mut self, at: At, sites: Vec<Site>, ways: Vec<String>) {
        let new = (at.clone(), sites, ways);
        keep(&mut self.steps.ways, new, |(known, ..)| *known == at);
    }
}

impl Known {
    /// What is told of `file` is of a text that it had.
    pub(super) fn forget(&mut self, file: &Path) {
        let before = (self.opened.len(), self.told.len());
        self.opened.retain(|((of, _), _, to)| {
            of != file && to.functions.iter().all(|one| one.file.path != file)
        });
        self.told.retain(|((of, _), ..)| of != file);
        if before != (self.opened.len(), self.told.len()) {
            self.changes += 1;
        }
    }
}
