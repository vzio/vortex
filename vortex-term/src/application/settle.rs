//! When the editor of an integration test has settled, for the test to look at it.
//!
//! The tests' idle timeout is short, as most keys start nothing. What does start something (a
//! frame that was asked for, a job, work on a blocking thread, a task a new editor doesn't have: a
//! language server, Codex gathering) gets the time of the default timeout before the editor counts
//! as idle.
//!
//! The frames of an animation don't count: a test that presses a key sees the animation in the
//! middle, as a user does, and not when it is over.

use std::time::{Duration, Instant};

use tokio::runtime::Handle;
use vortex_view::Editor;

use crate::job::Jobs;

impl super::Application {
    /// For a test: the tasks alive now are at rest, and only the ones that what comes next starts
    /// make the editor busy. Without it, a task that stays (a shell, a debug adapter, the diff of
    /// a document) makes every later key wait out the whole of the longer timeout. Jobs, work on
    /// blocking threads and frames that were asked for are waited for as before.
    pub fn settle_from_here(&mut self) {
        self.settling.own_tasks = Handle::current().metrics().num_alive_tasks();
    }
}

pub(super) struct Settling {
    last_event: Instant,
    /// The last event but the redraws: a spinner asks for them as long as it turns.
    last_change: Instant,
    /// The tasks a new editor has.
    own_tasks: usize,
}

impl Settling {
    pub(super) fn new() -> Self {
        Self {
            last_event: Instant::now(),
            last_change: Instant::now(),
            own_tasks: Handle::current().metrics().num_alive_tasks(),
        }
    }

    pub(super) fn redrawn(&mut self) {
        self.last_event = Instant::now();
    }

    pub(super) fn changed(&mut self) {
        self.last_event = Instant::now();
        self.last_change = self.last_event;
    }

    /// Whether an idle moment comes too early.
    pub(super) fn is_busy(&self, editor: &Editor, jobs: &Jobs) -> bool {
        const LIMIT: Duration = Duration::from_millis(250);
        // (the timer runs out once more)
        let limit = LIMIT.saturating_sub(editor.config().idle_timeout);
        let runtime = Handle::current().metrics();
        let busy = editor.needs_redraw
            || runtime.num_alive_tasks() > self.own_tasks
            || runtime.num_blocking_threads() > runtime.num_idle_blocking_threads()
            || runtime.blocking_queue_depth() > 0
            || !jobs.wait_futures.is_empty();
        busy && self.last_event.elapsed() < limit && self.last_change.elapsed() < 2 * LIMIT
    }
}
