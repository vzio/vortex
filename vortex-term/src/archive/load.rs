//! Reads the history in the background, once, from the first commit to HEAD.
//!
//! - **The commits first**, without what they changed: that is quick (a quarter of a second for
//!   50,000), and the graph is whole at once.
//! - **Then what each one changed**, the oldest first and as fast as the cores allow, but one
//!   left to the editor. It is handed over in parts, so that it plays meanwhile.
//! - **The places of the files** need the paths there ever were, which are known only at the
//!   end, seconds away in a large repository. So the first part waits for all of them or for
//!   [`FIRST`], whichever comes first, with the files of HEAD read ahead beside what was read;
//!   those are laid out together. A path that comes later takes the free room nearest to its
//!   folder ([`Layout::extend`]), and nothing that has a place ever moves.
//! - **It stops** when the last Archive closes before it is done.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::mpsc::UnboundedSender;
use vortex_codex::archive::{Change, Collector, Commits, Part, PathKind, Paths, Size};
use vortex_codex_layout::{Layout, NodeId};
use vortex_vcs::archive::{PathChange, PathKind as Entry, Reader, Version};

/// How long the first part waits for the whole history, at most.
const FIRST: Duration = Duration::from_millis(500);
/// The time between the parts after it.
const STEP: Duration = Duration::from_millis(50);
/// The commits read between two reports.
const REPORT: usize = 8192;

/// What the reading sends.
pub enum Message {
    /// So many commits were found.
    Found(usize),
    /// All of them, whether the history is cut (a shallow clone), and the digits an id is shown
    /// with.
    Commits(Commits, bool, usize),
    /// What the next commits changed, and the places, when there are new ones.
    Part(Part, Option<Arc<Layout>>),
    Done,
    Failed(String),
    /// HEAD isn't where it was when the history was read.
    Moved,
}

/// The reading under way: it stops when this is dropped.
pub struct Loader(Arc<AtomicBool>);

impl Drop for Loader {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Where the messages go, until the reading is told to stop.
struct Out {
    stop: Arc<AtomicBool>,
    sender: UnboundedSender<Message>,
}

impl Out {
    fn send(&self, message: Message) {
        if !self.stopped() && self.sender.send(message).is_ok() {
            vortex_event::request_redraw();
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Starts reading the history of the repository at `root`.
pub fn start(root: PathBuf, trust_full: bool, sender: UnboundedSender<Message>) -> Loader {
    let stop = Arc::new(AtomicBool::new(false));
    let out = Out {
        stop: stop.clone(),
        sender,
    };
    tokio::task::spawn_blocking(move || match read(&root, trust_full, &out) {
        Ok(()) => out.send(Message::Done),
        Err(error) => out.send(Message::Failed(format!("{error:#}"))),
    });
    Loader(stop)
}

fn read(root: &Path, trust_full: bool, out: &Out) -> anyhow::Result<()> {
    let reader = Reader::open(root, trust_full)?;
    let mut collector = Collector::default();
    let cut = reader.for_each_commit(|commit| {
        let time = (commit.time, commit.offset);
        collector.add(
            commit.id,
            commit.parents,
            time,
            commit.author,
            commit.summary,
        );
        if collector.len() % REPORT == 0 {
            out.send(Message::Found(collector.len()));
        }
        !out.stopped()
    })?;
    if out.stopped() {
        return Ok(());
    }
    let commits = collector.finish();
    let ids: Vec<_> = (0..commits.len() as u32)
        .map(|age| {
            (
                *commits.id(age),
                commits.base(age).map(|at| *commits.id(at)),
            )
        })
        .collect();
    out.send(Message::Commits(commits, cut, reader.short()));
    let Some(&(head, _)) = ids.last() else {
        return Ok(());
    };

    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let mut places = Places {
        paths: Paths::new(&name),
        sent: 0,
        layout: None,
    };
    let mut part = Part::default();
    let (start, mut last) = (Instant::now(), Instant::now());
    let mut failed = None;
    reader.for_each_change(&ids, (cores - 1).clamp(1, 8), |changes| {
        gather(changes, &mut places.paths, &mut part);
        let first = places.layout.is_none();
        let due = match first {
            true => start.elapsed() >= FIRST,
            false => last.elapsed() >= STEP,
        };
        if due {
            if first {
                let ahead = reader.for_each_change(&[(head, None)], 1, |files| {
                    for file in files {
                        if let Some(there) = &file.after {
                            let node = places.paths.node(&file.path, kind(there));
                            part.at_head.push((node, size(there)));
                        }
                    }
                    true
                });
                if let Err(error) = ahead {
                    failed = Some(error);
                    return false;
                }
            }
            places.send(std::mem::take(&mut part), out);
            last = Instant::now();
        }
        !out.stopped()
    })?;
    if let Some(error) = failed {
        return Err(error);
    }
    places.send(part, out);
    Ok(())
}

/// The nodes and their places, and how many of them were sent.
struct Places {
    paths: Paths,
    sent: usize,
    layout: Option<Arc<Layout>>,
}

impl Places {
    fn send(&mut self, mut part: Part, out: &Out) {
        if out.stopped() {
            return;
        }
        part.nodes = self.paths.since(self.sent).to_vec();
        self.sent = self.paths.len();
        let new = !part.nodes.is_empty() || self.layout.is_none();
        if new {
            self.layout = Some(Arc::new(self.paths.places(self.layout.as_deref())));
        }
        out.send(Message::Part(part, self.layout.clone().filter(|_| new)));
    }
}

fn kind(version: &Version) -> PathKind {
    match version.kind {
        Entry::File => PathKind::File,
        Entry::Submodule => PathKind::Submodule,
    }
}

fn size(version: &Version) -> Size {
    version.size.map_or(Size::UNKNOWN, Size::of)
}

/// Adds what a commit changed to `part`.
fn gather(changes: &[PathChange], paths: &mut Paths, part: &mut Part) {
    let commit = part.counts.len() as u32;
    let first = part.changes.len();
    // what was added and deleted whole, by its contents
    let (mut added, mut deleted) = (HashMap::<_, Vec<_>>::new(), Vec::new());
    for change in changes {
        let mut push = |before: Option<&Version>, after: Option<&Version>| {
            let Some(there) = after.or(before) else {
                return;
            };
            let node = paths.node(&change.path, kind(there));
            let [old, new] = [before, after].map(|side| side.map_or(Size::ABSENT, size));
            part.changes.push(Change::new(node, old, new));
            // (every empty file is the same one)
            if there.kind == Entry::File && there.size != Some(0) {
                match (before, after) {
                    (None, _) => added.entry(there.blob).or_default().push((node, change)),
                    (_, None) => deleted.push((there.blob, node, change)),
                    _ => {}
                }
            }
        };
        match (&change.before, &change.after) {
            // a file that became a submodule, or back: two marks at one path
            (Some(before), Some(after)) if before.kind != after.kind => {
                push(Some(before), None);
                push(None, Some(after));
            }
            (before, after) => push(before.as_ref(), after.as_ref()),
        }
    }
    part.counts.push((part.changes.len() - first) as u32);
    let name = |change: &PathChange| change.path.rsplit('/').next().map(str::to_string);
    for (blob, from, old) in deleted {
        let Some(there) = added.get_mut(&blob).filter(|there| !there.is_empty()) else {
            continue;
        };
        // the one that kept its name, before any other
        let at = (there.iter())
            .position(|(_, new)| name(new) == name(old))
            .unwrap_or(0);
        let (to, _): (NodeId, _) = there.remove(at);
        part.moves.push((commit, from, to));
    }
}
