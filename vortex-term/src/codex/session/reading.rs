//! What Codex has read so far of a repository it opens for the first time, for the screens that
//! show it meanwhile ([`super::super::opening`]). Only counts of what was read: a number without
//! an end is one whose end nobody knows yet.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use vortex_codex::model::{Load, Model, NodeId};
use vortex_codex::scan::{Counts, Reading};
use vortex_view::Editor;

use super::Session;

/// The least time between two redraws that say how far the scan is.
const TOLD: Duration = Duration::from_millis(80);

/// What tree-sitter counted, the first time through the repository.
#[derive(Debug, Clone, Default)]
pub struct Counted {
    /// The files to count, and those counted.
    pub files: usize,
    pub done: usize,
    pub symbols: usize,
    pub imports: usize,
    /// The files counted while there is no map yet, by their paths in the repository, and the
    /// symbols of each.
    pub listed: Vec<(PathBuf, u32)>,
}

impl Counted {
    /// Adds a `batch` up; its files are listed too, when `list` has the repository's root.
    pub fn add(&mut self, batch: &[(PathBuf, Counts)], list: Option<&Path>) {
        for (path, counts) in batch {
            self.done += 1;
            self.symbols += counts.symbols as usize;
            self.imports += counts.imports as usize;
            if let Some(root) = list {
                let path = path.strip_prefix(root).unwrap_or(path);
                self.listed.push((path.to_path_buf(), counts.symbols));
            }
        }
    }
}

/// How far the reading is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Loading {
    /// The files read, and how many there are, once that is known; until then, those found.
    pub files: (usize, Option<usize>),
    /// The symbols found, and in how many files of how many, once there is a list of them.
    pub symbols: usize,
    pub symbols_in: Option<(usize, usize)>,
    /// The imports that a language server resolved, and all that were found: whether those are
    /// all there are is known once [`Self::symbols_in`] is complete, both are counted together.
    pub imports: (usize, usize),
    /// A language server that isn't ready yet, and what it does.
    pub waiting_for: Option<String>,
}

impl Loading {
    /// Whether every file was counted, so that the imports have an end.
    pub fn all_counted(&self) -> bool {
        self.symbols_in.is_some_and(|(done, files)| done >= files)
    }
}

impl Session {
    /// How far the reading is, for a screen that shows it.
    pub fn loading(&self, editor: &Editor) -> Loading {
        let reading = &self.reading;
        let files = match reading.files() {
            Some(files) => (reading.read(), Some(files.len())),
            None => (reading.found(), None),
        };
        let counted = &self.counted;
        // (no job done, none is resolved: going through the files would hold up the frame that
        // has the Index)
        let model = self.model.as_ref().filter(|_| !self.done.is_empty());
        let resolved = model.map_or(0, resolved).min(counted.imports);
        Loading {
            files,
            symbols: counted.symbols,
            symbols_in: (counted.files > 0).then_some((counted.done, counted.files)),
            imports: (resolved, counted.imports),
            waiting_for: waiting_for(editor),
        }
    }

    /// The files whose symbols were counted before there was a map, and how many they have.
    pub fn counted(&self) -> &[(PathBuf, u32)] {
        &self.counted.listed
    }

    /// What the scan and the count say of themselves, file by file.
    pub fn reading(&self) -> &Arc<Reading> {
        &self.reading
    }
}

/// The import sites of the files whose imports a server answered.
fn resolved(model: &Model) -> usize {
    let answered = |file: &NodeId| {
        let state = model.state(*file).map(|state| &state.imports);
        matches!(state, Some(Load::Ready { .. }))
    };
    let answered = model.files().filter(answered);
    answered
        .map(|file| model.node(file).sites.unwrap_or(0) as usize)
        .sum()
}

/// The first language server that can't be asked yet.
fn waiting_for(editor: &Editor) -> Option<String> {
    let mut clients = editor.language_servers.iter_clients();
    let client = clients.find(|client| {
        let settling = client.settling();
        !settling.is_settled() && !settling.has_failed()
    })?;
    Some(match client.is_initialized() {
        true => format!("{} is loading the workspace", client.name()),
        false => format!("{} is starting", client.name()),
    })
}

/// Asks for a redraw while the scan goes on, not more often than every [`TOLD`]: called after
/// each file, on the scan's thread.
pub(super) fn tell() -> impl Fn() {
    let last = Cell::new(Instant::now());
    move || {
        if last.get().elapsed() >= TOLD {
            last.set(Instant::now());
            vortex_event::request_redraw();
        }
    }
}
