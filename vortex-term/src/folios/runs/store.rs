//! The results of runs, in memory for the session: per document, per block (by its
//! [`Key`]), dropped when the document closes. Never written anywhere.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use vortex_view::screen::ScreenId;
use vortex_view::Editor;

use super::blocks::{Key, Runnable};

/// How a run ended, or that it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Running {
        started: Instant,
    },
    /// Exited 0.
    Passed {
        took: Duration,
        at: String,
    },
    /// Exited with this code.
    Failed {
        code: i32,
        took: Duration,
        at: String,
    },
    /// A signal ended it (not `:folio-run-stop`): its description.
    Killed {
        signal: String,
        took: Duration,
        at: String,
    },
    /// Stopped by `:folio-run-stop`, or its terminal closed while it ran.
    Stopped,
    /// It couldn't start: why (`fish not found`).
    Error(String),
}

impl State {
    /// Whether it ended without a zero exit: the facts that uncheck a box.
    pub fn failed(&self) -> bool {
        matches!(self, State::Failed { .. } | State::Killed { .. })
    }

    pub fn passed(&self) -> bool {
        matches!(self, State::Passed { .. })
    }

    /// The text beside the block (the spinner and the elapsed time are the drawing's).
    pub fn text(&self) -> String {
        match self {
            State::Running { started } => seconds(started.elapsed()),
            State::Passed { took, at } => format!("ok {} · {at}", seconds(*took)),
            State::Failed { code, took, at } => format!("exit {code} · {} · {at}", seconds(*took)),
            State::Killed { signal, took, at } => {
                format!(
                    "signal: {} · {} · {at}",
                    signal.to_lowercase(),
                    seconds(*took)
                )
            }
            State::Stopped => "stopped".to_string(),
            State::Error(why) => format!("error: {why}"),
        }
    }
}

/// `1.2s`, `1m 05s`.
pub fn seconds(took: Duration) -> String {
    let secs = took.as_secs_f64();
    if secs < 60.0 {
        format!("{secs:.1}s")
    } else {
        let secs = took.as_secs();
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

/// A block's result: the last run's, whole or of some lines, and the last whole run's, which
/// is what its task item goes by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Result {
    pub state: State,
    /// The lines of the block it ran (from 1), when it ran some of them.
    pub lines: Option<Vec<usize>>,
    /// When it ended (for staleness); `None` while it runs.
    pub ended: Option<Instant>,
    /// The last whole run's end.
    pub whole: Option<State>,
}

impl Result {
    /// The text beside the block: `lines 2-3: ok 0.1s · 12:03` for a run of some lines.
    pub fn text(&self) -> String {
        format!("{}{}", self.prefix(), self.state.text())
    }

    /// `lines 2-3: ` for a run of some lines; empty for a whole run.
    pub fn prefix(&self) -> String {
        match &self.lines {
            Some(lines) if lines.len() == 1 => format!("line {}: ", lines[0]),
            Some(lines) => format!("lines {}: ", spans(lines)),
            None => String::new(),
        }
    }
}

/// Line numbers as spans: `2-3,5`.
fn spans(lines: &[usize]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let first = lines[i];
        let mut last = first;
        while i + 1 < lines.len() && lines[i + 1] == last + 1 {
            i += 1;
            last = lines[i];
        }
        parts.push(if first == last {
            first.to_string()
        } else {
            format!("{first}-{last}")
        });
        i += 1;
    }
    parts.join(",")
}

/// A run going on.
#[derive(Debug, Clone)]
pub struct Going {
    pub path: PathBuf,
    pub key: Key,
    pub lines: Option<Vec<usize>>,
    pub started: Instant,
    pub terminal: ScreenId,
    /// `:folio-run-stop` asked for it to stop.
    pub stopping: bool,
}

#[derive(Default)]
pub struct Runs {
    /// By document, by block.
    pub results: HashMap<PathBuf, HashMap<Key, Result>>,
    /// The runs going on, by their number.
    pub going: HashMap<u64, Going>,
    next: u64,
    /// When a file of a repository last changed (a buffer edited, saved or read again from the
    /// disk), by the repository's root: results older than that are stale.
    pub changed: HashMap<PathBuf, Instant>,
    /// Counts the changes of what is drawn, for render mode to lay a page out again.
    pub changes: u64,
}

/// The runs of an editor. The hooks on a document's change, which don't have the editor, and the
/// tasks of the runs going on hold on to them too.
#[derive(Clone, Default)]
pub struct Store(Arc<Mutex<Runs>>);

impl Store {
    /// The runs, locked for `f`.
    pub fn with<T>(&self, f: impl FnOnce(&mut Runs) -> T) -> T {
        f(&mut self.0.lock())
    }
}

/// The store of `editor`, given to it with its hooks (see [`super::register_hooks`]).
pub fn of(editor: &Editor) -> &Store {
    editor.extensions.get().expect("made with the hooks")
}

/// The runs of `editor`, locked for `f`.
pub fn with<T>(editor: &Editor, f: impl FnOnce(&mut Runs) -> T) -> T {
    of(editor).with(f)
}

/// Counts what is drawn of the runs: a page laid out for another count is laid out again. While a
/// run goes on it changes every 100 ms (the spinner, the time so far).
pub fn generation(editor: &Editor) -> u64 {
    with(editor, |runs| {
        // (since the first of them started)
        let first = runs.going.values().map(|going| going.started).min();
        let ticking = first.map_or(0, |first| (first.elapsed().as_millis() / 100) as u64 + 1);
        runs.changes.wrapping_mul(1_000_003).wrapping_add(ticking)
    })
}

impl Runs {
    /// A number for a new run.
    pub fn next_id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// The run of `key` in `path` going on, if any.
    pub fn going_of(&self, path: &Path, key: &Key) -> Option<u64> {
        self.going
            .iter()
            .find(|(_, going)| going.path == path && going.key == *key)
            .map(|(id, _)| *id)
    }

    pub fn result(&self, path: &Path, key: &Key) -> Option<&Result> {
        self.results.get(path)?.get(key)
    }

    /// Whether the result `result` of a document under `root` is older than the last change of
    /// a file of it.
    pub fn is_stale(&self, root: &Path, result: &Result) -> bool {
        match (result.ended, self.changed.get(root)) {
            (Some(ended), Some(changed)) => ended < *changed,
            _ => false,
        }
    }

    /// A run started: the block shows it running (its whole-run result stays for its task).
    pub fn started(&mut self, id: u64, going: Going) {
        self.changes += 1;
        let entry = self
            .results
            .entry(going.path.clone())
            .or_default()
            .entry(going.key.clone());
        let whole = match &entry {
            std::collections::hash_map::Entry::Occupied(found) => found.get().whole.clone(),
            std::collections::hash_map::Entry::Vacant(_) => None,
        };
        entry.insert_entry(Result {
            state: State::Running {
                started: going.started,
            },
            lines: going.lines.clone(),
            ended: None,
            whole,
        });
        self.going.insert(id, going);
    }

    /// A block's result that isn't a run (it couldn't start).
    pub fn set(&mut self, path: &Path, key: &Key, state: State, lines: Option<Vec<usize>>) {
        self.changes += 1;
        let results = self.results.entry(path.to_path_buf()).or_default();
        let whole = results.get(key).and_then(|result| result.whole.clone());
        let whole = if lines.is_none() {
            Some(state.clone())
        } else {
            whole
        };
        results.insert(
            key.clone(),
            Result {
                state,
                lines,
                ended: Some(Instant::now()),
                whole,
            },
        );
    }

    /// The run `id` ended as `state`: the result of its block, if the document still has the
    /// block. Returns the run.
    pub fn ended(&mut self, id: u64, state: State, exists: bool) -> Option<Going> {
        let going = self.going.remove(&id)?;
        self.changes += 1;
        if exists {
            self.set(&going.path, &going.key, state, going.lines.clone());
        } else if let Some(results) = self.results.get_mut(&going.path) {
            results.remove(&going.key);
        }
        Some(going)
    }

    /// The document at `path` now reads as `runnable`: the results of blocks it doesn't have
    /// any more go (editing a block's commands drops its result), but not those of runs going on.
    pub fn keep_only(&mut self, path: &Path, runnable: &Runnable) {
        let going: Vec<Key> = self
            .going
            .values()
            .filter(|going| going.path == path)
            .map(|going| going.key.clone())
            .collect();
        if let Some(results) = self.results.get_mut(path) {
            let before = results.len();
            results.retain(|key, _| going.contains(key) || runnable.find(key).is_some());
            if results.len() != before {
                self.changes += 1;
            }
        }
    }

    /// The document at `old` is at `new` now, with its results and its runs going on.
    pub fn moved(&mut self, old: &Path, new: &Path) {
        for going in self.going.values_mut().filter(|going| going.path == old) {
            going.path = new.to_path_buf();
        }
        if let Some(results) = self.results.remove(old) {
            self.changes += 1;
            self.results.insert(new.to_path_buf(), results);
        }
    }

    /// The document at `path` closed: its results go.
    pub fn closed(&mut self, path: &Path) {
        self.changes += 1;
        self.results.remove(path);
    }

    /// Whether `path` has results (the hooks do nothing for the others).
    pub fn has(&self, path: &Path) -> bool {
        self.results
            .get(path)
            .is_some_and(|results| !results.is_empty())
    }

    /// A file changed: the results of the documents of its repository are older now. A Folio
    /// document's own edits (a box ticked) don't count: they don't change the code.
    pub fn file_changed(&mut self, path: &Path) {
        if self.results.is_empty() || super::super::is_folio(path) {
            return;
        }
        let now = Instant::now();
        let roots: Vec<PathBuf> = self
            .results
            .keys()
            .filter_map(|doc| super::root_of(doc))
            .filter(|root| path.starts_with(root))
            .collect();
        for root in roots {
            self.changes += 1;
            self.changed.insert(root, now);
        }
    }
}

/// `runs: 4 ok · 1 failed`, over the results of the blocks of `runnable`; `None` when none has
/// one.
pub fn summary(runs: &Runs, path: &Path, runnable: &Runnable) -> Option<String> {
    let counts = counts(runs, path, runnable)?;
    Some(format!("runs: {counts}"))
}

/// `4 ok · 1 failed · 1 running`, over the last result of each block; `None` when none has one.
pub fn counts(runs: &Runs, path: &Path, runnable: &Runnable) -> Option<String> {
    let mut by = [0usize; 5];
    for block in &runnable.blocks {
        let Some(result) = runs.result(path, &block.key) else {
            continue;
        };
        let at = match result.state {
            State::Passed { .. } => 0,
            State::Failed { .. } | State::Killed { .. } => 1,
            State::Running { .. } => 2,
            State::Stopped => 3,
            State::Error(_) => 4,
        };
        by[at] += 1;
    }
    let names = ["ok", "failed", "running", "stopped", "not started"];
    let parts: Vec<String> = by
        .iter()
        .zip(names)
        .filter(|(n, _)| **n > 0)
        .map(|(n, name)| format!("{n} {name}"))
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_as_drawn() {
        let took = Duration::from_millis(1200);
        let at = "12:03".to_string();
        let passed = State::Passed {
            took,
            at: at.clone(),
        };
        assert_eq!(passed.text(), "ok 1.2s · 12:03");
        let failed = State::Failed {
            code: 101,
            took: Duration::from_millis(3400),
            at: at.clone(),
        };
        assert_eq!(failed.text(), "exit 101 · 3.4s · 12:03");
        assert_eq!(State::Stopped.text(), "stopped");
        assert_eq!(
            State::Error("fish not found".into()).text(),
            "error: fish not found"
        );
        let partial = Result {
            state: passed.clone(),
            lines: Some(vec![2, 3]),
            ended: None,
            whole: None,
        };
        assert_eq!(partial.text(), "lines 2-3: ok 1.2s · 12:03");
        assert_eq!(spans(&[1, 2, 3, 5, 7, 8]), "1-3,5,7-8");
        assert_eq!(seconds(Duration::from_secs(65)), "1m 05s");
    }
}
