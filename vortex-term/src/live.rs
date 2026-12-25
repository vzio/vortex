//! Views that update while the working tree changes: one watch on the repository, shared by the
//! views that show it and by watch mode, which stops when the last of them closes.
//!
//! The watch only says *that* something changed: each view keeps a [`Live`] and, when it renders
//! and sees a change, rebuilds what it shows, in the background with [`Pending`] when that is
//! slow (`git status`).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use vortex_view::watcher::{WatchConfig, Watcher};
use vortex_view::Editor;

use crate::job;

/// Quiet time after the last file event before the views refresh.
const DEBOUNCE: Duration = Duration::from_millis(200);

/// Longest time the views wait for a refresh while the files go on changing.
const MAX_WAIT: Duration = Duration::from_secs(1);

/// Sees a batch of changed paths on the watcher's thread; what it returns runs on the main
/// thread, see [`RepoWatch::start_tapped`].
pub type Tap = Box<dyn Fn(&[PathBuf]) -> Box<dyn FnOnce(&mut Editor) + Send> + Send + Sync>;

/// The taps of a watch, in the order they came. Each is there for as long as its owner keeps it.
type Taps = Arc<Mutex<Vec<Weak<Tap>>>>;

/// A watch and the tap put on it, both kept while this is.
pub struct Tapped {
    _watch: Arc<RepoWatch>,
    _tap: Arc<Tap>,
}

/// The watches of an editor that something holds.
#[derive(Default)]
struct Watches(RefCell<Vec<Weak<RepoWatch>>>);

/// How many watches there are now.
#[cfg(feature = "integration")]
pub fn watching(editor: &Editor) -> usize {
    let watches = editor.extensions.shared::<Watches>();
    let watches = watches.0.borrow();
    watches.iter().filter(|w| w.strong_count() > 0).count()
}

/// A watch on the working tree of a repository (what git doesn't ignore, nested repositories left
/// out), on its `HEAD` and on its index. Shared with [`Arc`]: it stops when the last view holding
/// it is dropped.
///
/// Starting it never walks the tree on the caller's thread (see [`Watcher::spawn`]): a change
/// made before the whole tree is watched comes in the first batch, so the views don't wait for
/// the watch to be ready.
pub struct RepoWatch {
    /// Counts the batches of changes. Bumped on the main thread, after the open buffers of the
    /// changed files were checked, so a view that refreshes sees reloaded buffers.
    generation: Arc<AtomicU64>,
    taps: Taps,
    work_dir: PathBuf,
    git_dir: PathBuf,
    /// The last one watches the tree as it was when a view last asked for the watch. One before
    /// it stays until its last batch is out, see [`Self::renew`].
    watchers: Mutex<Vec<Watcher>>,
    /// One batch is read at a time, or that of two watchers could be told in the wrong order.
    batch: Arc<Mutex<()>>,
}

impl RepoWatch {
    /// Like [`Self::start`], with a `tap` that sees each batch of changed paths first, on the
    /// watcher's thread, and returns what to do on the main thread once the open buffers of the
    /// changed files were checked (watch mode reads the changed files there).
    pub fn start_tapped(editor: &Editor, cwd: &Path, tap: Tap) -> Option<Tapped> {
        let watch = Self::start(editor, cwd)?;
        let tap = Arc::new(tap);
        watch.taps.lock().push(Arc::downgrade(&tap));
        Some(Tapped {
            _watch: watch,
            _tap: tap,
        })
    }

    /// Watches the repository `cwd` is in, with the watch on it if there is one, which then
    /// watches the tree as it is now. `None` when it isn't in one, or it can't be watched
    /// (logged): the views then just don't update.
    pub fn start(editor: &Editor, cwd: &Path) -> Option<Arc<RepoWatch>> {
        let trust_full = editor
            .workspace_trust
            .query(
                &vortex_loader::find_workspace_in(cwd).0,
                vortex_loader::workspace_trust::TrustQuery::Git,
            )
            .is_trusted();
        let state = editor
            .diff_providers
            .repo_state(cwd, trust_full)
            .map_err(|err| log::debug!("no repository to watch: {err}"))
            .ok()?;
        // canonical, like the paths of the documents the changed files are compared with
        let work_dir = vortex_stdx::path::canonicalize(state.work_dir);
        let git_dir = vortex_stdx::path::canonicalize(state.git_dir);

        let watches = editor.extensions.shared::<Watches>();
        let mut watches = watches.0.borrow_mut();
        watches.retain(|watch| watch.strong_count() > 0);
        let same = |watch: &Arc<RepoWatch>| watch.work_dir == work_dir && watch.git_dir == git_dir;
        if let Some(watch) = watches.iter().filter_map(Weak::upgrade).find(same) {
            watch.renew();
            return Some(watch);
        }

        let watch = RepoWatch {
            generation: Arc::default(),
            taps: Taps::default(),
            work_dir,
            git_dir,
            watchers: Mutex::default(),
            batch: Arc::default(),
        };
        let watcher = watch
            .watcher()
            .map_err(|err| log::warn!("can't watch {}: {err}", cwd.display()))
            .ok()?;
        watch.watchers.lock().push(watcher);
        let watch = Arc::new(watch);
        watches.push(Arc::downgrade(&watch));
        Some(watch)
    }

    /// Watches the tree as it is now, for a new view: since the watch began, a directory may no
    /// longer be ignored, or the repository may have been made again in the same place.
    fn renew(self: &Arc<Self>) {
        match self.watcher() {
            Ok(watcher) => self.watchers.lock().push(watcher),
            // the one there is goes on
            Err(err) => {
                log::warn!("can't watch {} again: {err}", self.work_dir.display());
                return;
            }
        }
        let watch = Arc::downgrade(self);
        tokio::spawn(async move {
            // a change made just before is still on its way in the old one
            tokio::time::sleep(DEBOUNCE + MAX_WAIT).await;
            let old = watch.upgrade().map(|watch| watch.watchers.lock().remove(0));
            // (it waits for its thread)
            tokio::task::spawn_blocking(move || drop(old));
        });
    }

    fn watcher(&self) -> anyhow::Result<Watcher> {
        let git_dir = &self.git_dir;
        let mut config = WatchConfig::new(self.work_dir.clone());
        config.debounce = DEBOUNCE;
        config.max_wait = MAX_WAIT;
        // `HEAD` and `index` are in the git dir; `logs/HEAD` changes on every commit, even when
        // only the branch ref moves
        config.extra = [git_dir.clone(), git_dir.join("logs")]
            .into_iter()
            .filter(|dir| dir.is_dir())
            .collect();

        let bump = self.generation.clone();
        // the job queue belongs to the runtime (one per test in integration tests), which the
        // watcher's thread isn't part of
        let runtime = tokio::runtime::Handle::current();
        let head_dir = git_dir.clone();
        let on_change = self.taps.clone();
        let batch = self.batch.clone();
        Watcher::spawn(config, move |paths| {
            let _one = batch.lock();
            let bump = bump.clone();
            // `HEAD`, the index, a ref: a commit, a checkout or a reset may have moved `HEAD`
            let git_changed = paths.iter().any(|path| path.starts_with(&head_dir));
            let taps: Vec<_> = {
                let mut taps = on_change.lock();
                taps.retain(|tap| tap.strong_count() > 0);
                taps.iter().filter_map(Weak::upgrade).collect()
            };
            let then: Vec<_> = taps.iter().map(|tap| tap(&paths)).collect();
            let _runtime = runtime.enter();
            job::dispatch_blocking(move |editor, _| {
                // the same rule as when switching buffers: reload the unmodified ones, warn
                // about the others
                crate::handlers::disk::check_paths(editor, &paths);
                // a merge, rebase or cherry-pick may have started or ended
                crate::handlers::conflicts::refresh(editor);
                // the base of git's gutter is the file at `HEAD`
                if git_changed {
                    crate::handlers::diff_base::refresh_all(editor);
                }
                for then in then {
                    then(editor);
                }
                bump.fetch_add(1, Ordering::Relaxed);
                vortex_event::request_redraw();
            });
        })
    }
}

/// A view's handle on a [`RepoWatch`]: tells whether the tree changed since the view last
/// asked. Cloning it gives another view its own handle on the same watch.
#[derive(Clone)]
pub struct Live {
    watch: Arc<RepoWatch>,
    seen: u64,
}

impl Live {
    pub fn new(watch: Arc<RepoWatch>) -> Self {
        let seen = watch.generation.load(Ordering::Relaxed);
        Self { watch, seen }
    }

    /// Whether the tree changed since the last call (or since this handle was made).
    pub fn changed(&mut self) -> bool {
        let generation = self.watch.generation.load(Ordering::Relaxed);
        std::mem::replace(&mut self.seen, generation) != generation
    }
}

/// How long a view waits for what it asked the disk for, before it is drawn without it: what a
/// disk answers at once is there in the first frame, and a slow one doesn't hold the next key.
pub const GLANCE: Duration = Duration::from_millis(5);

/// The result of the latest job run in the background for a view, for it to take when it
/// renders. A job that finishes after a newer one is dropped.
pub struct Pending<T> {
    jobs: Arc<(Mutex<Jobs<T>>, Condvar)>,
}

struct Jobs<T> {
    /// The number of the latest job started.
    started: u64,
    /// The number of the latest job whose result was kept.
    done: u64,
    /// The number of the job a view waits for: it takes the result without a redraw.
    waited: u64,
    result: Option<T>,
}

impl<T> Default for Pending<T> {
    fn default() -> Self {
        Self {
            jobs: Arc::new((
                Mutex::new(Jobs {
                    started: 0,
                    done: 0,
                    waited: 0,
                    result: None,
                }),
                Condvar::new(),
            )),
        }
    }
}

impl<T: Send + 'static> Pending<T> {
    /// Runs `job` on a blocking thread, then redraws so that the view takes the result.
    pub fn run(&self, job: impl FnOnce() -> T + Send + 'static) {
        self.start(job, false);
    }

    /// Like [`Self::run`], and waits for the result for at most [`GLANCE`].
    pub fn glance(&self, job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        self.start(job, true);
        let (jobs, finished) = &*self.jobs;
        let mut jobs = jobs.lock();
        finished.wait_while_for(&mut jobs, |jobs| jobs.done < jobs.started, GLANCE);
        jobs.waited = 0;
        jobs.result.take()
    }

    fn start(&self, job: impl FnOnce() -> T + Send + 'static, waited: bool) {
        let shared = self.jobs.clone();
        let number = {
            let mut jobs = self.jobs.0.lock();
            jobs.started += 1;
            if waited {
                jobs.waited = jobs.started;
            }
            jobs.started
        };
        tokio::task::spawn_blocking(move || {
            let result = job();
            let (jobs, finished) = &*shared;
            let mut jobs = jobs.lock();
            if number > jobs.done {
                jobs.done = number;
                jobs.result = Some(result);
            }
            let waited = jobs.waited == number;
            drop(jobs);
            finished.notify_all();
            if !waited {
                vortex_event::request_redraw();
            }
        });
    }

    /// Whether a job that was started hasn't finished.
    pub fn is_running(&self) -> bool {
        let jobs = self.jobs.0.lock();
        jobs.done < jobs.started
    }

    /// The result of the latest job that finished, once.
    pub fn take(&self) -> Option<T> {
        self.jobs.0.lock().result.take()
    }
}
