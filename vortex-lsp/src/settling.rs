//! Whether a server has loaded the workspace. One that is initialized may still be loading it, and
//! answers with nothing until it has: whoever takes an empty answer for a fact (Codex) asks only a
//! server that has settled. Requests the user makes don't wait for it.
//!
//! What a server says about it, the best first:
//!
//! - `experimental/serverStatus` with `quiescent`: loaded once it is true;
//! - its work done progress: loaded once none has run for `QUIET`.
//!
//! It has settled once it has loaded, or after `MOST`: a server that never says so would be
//! waited for without end, and one that indexes in the background answers meanwhile. Until it has
//! loaded, what it finds may not be all there is ([`Settling::has_loaded`]).
//!
//! Once settled, a server stays so, and once loaded too. One that loads a project when a file of it
//! is opened works on that later, and may answer meanwhile with what it has
//! ([`Settling::is_loading_more`]): its progress says so.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::Notify;

use crate::jsonrpc;
use crate::lsp::{self, notification::Notification as _};
use crate::transport::token_key;

/// How long no progress must have run: loading has several steps, with short gaps between them.
const QUIET: Duration = Duration::from_millis(250);

/// How long a server is waited for at most.
const MOST: Duration = Duration::from_secs(60);

/// The notification that says so outright.
const STATUS: &str = "experimental/serverStatus";

#[derive(Debug, Default)]
struct State {
    settled: bool,
    loaded: bool,
    /// It couldn't be initialized.
    failed: bool,
    /// When the server was initialized, and when progress last began or ended since.
    initialized: Option<Instant>,
    changed: Option<Instant>,
    /// The progress that runs, and since when.
    running: HashMap<String, Instant>,
    /// What the server said outright.
    quiescent: Option<bool>,
}

impl State {
    /// How long until it may have loaded (nothing if it has); `None` if only a message can tell.
    fn until_loaded(&self, now: Instant) -> Option<Duration> {
        if self.loaded || self.quiescent == Some(true) {
            return Some(Duration::ZERO);
        }
        let initialized = self.initialized?;
        if self.quiescent == Some(false) || !self.running.is_empty() {
            return None;
        }
        let quiet = self.changed.map_or(initialized, |at| at.max(initialized));
        Some(QUIET.saturating_sub(now.saturating_duration_since(quiet)))
    }

    /// The same until it has settled.
    fn until_settled(&self, now: Instant) -> Option<Duration> {
        if self.settled {
            return Some(Duration::ZERO);
        }
        let loaded = self.until_loaded(now);
        let most = self
            .initialized
            .map(|at| MOST.saturating_sub(now.saturating_duration_since(at)));
        loaded.into_iter().chain(most).min()
    }

    /// The same until it has settled, or is known never to.
    fn until_known(&self, now: Instant) -> Option<Duration> {
        match self.failed {
            true => Some(Duration::ZERO),
            false => self.until_settled(now),
        }
    }

    /// The same until no progress runs that began after it had loaded: nothing if none does. One
    /// that runs for longer than `MOST` is no loading.
    fn until_no_more(&self, now: Instant) -> Option<Duration> {
        let more = self.loaded && self.quiescent.is_none();
        let left = self.running.values().filter(|_| more);
        let left = left.map(|since| MOST.saturating_sub(now.saturating_duration_since(*since)));
        Some(left.max().unwrap_or_default())
    }

    /// Keeps what has come about by `now`.
    fn pass(&mut self, now: Instant) {
        self.loaded |= self.until_loaded(now) == Some(Duration::ZERO);
        self.settled |= self.loaded || self.until_settled(now) == Some(Duration::ZERO);
    }
}

/// See the [module](self).
#[derive(Debug, Default)]
pub struct Settling {
    state: parking_lot::Mutex<State>,
    news: Notify,
}

impl Settling {
    /// The server is initialized: it loads the workspace from now on.
    pub fn initialized(&self) {
        self.initialized_at(Instant::now());
    }

    /// [`Settling::initialized`], `at` that time.
    pub fn initialized_at(&self, at: Instant) {
        self.state.lock().initialized = Some(at);
        self.news.notify_waiters();
    }

    /// The server couldn't be initialized: it answers nothing, however long one waits.
    pub fn failed(&self) {
        self.state.lock().failed = true;
        self.news.notify_waiters();
    }

    /// Whether it couldn't be initialized.
    pub fn has_failed(&self) -> bool {
        self.state.lock().failed
    }

    /// Reads a notification of the server. Returns whether it is only for this.
    pub fn read(&self, notification: &jsonrpc::Notification) -> bool {
        let status = notification.method == STATUS;
        if !status && notification.method != lsp::notification::Progress::METHOD {
            return false;
        }
        let mut state = self.state.lock();
        state.pass(Instant::now());
        if state.loaded && (status || state.quiescent.is_some()) {
            return status;
        }
        let Ok(params) = serde_json::to_value(&notification.params) else {
            return status;
        };
        if status {
            state.quiescent = params.get("quiescent").and_then(Value::as_bool);
        } else {
            let kind = params.pointer("/value/kind").and_then(Value::as_str);
            let Some(token) = params.get("token").and_then(token_key) else {
                return false;
            };
            let now = Instant::now();
            match kind {
                Some("begin") => state.running.insert(token, now),
                Some("end") => state.running.remove(&token),
                _ => return false,
            };
            state.changed = Some(now);
        }
        drop(state);
        self.news.notify_waiters();
        status
    }

    /// Whether it can be asked: it has loaded the workspace, or was waited for long enough.
    pub fn is_settled(&self) -> bool {
        let mut state = self.state.lock();
        state.pass(Instant::now());
        state.settled
    }

    /// Whether it has loaded the workspace: what it doesn't find then isn't there.
    pub fn has_loaded(&self) -> bool {
        let mut state = self.state.lock();
        state.pass(Instant::now());
        state.loaded
    }

    /// Whether it works on something since it loaded the workspace, another project of it maybe:
    /// what it doesn't find now may be there.
    pub fn is_loading_more(&self) -> bool {
        let mut state = self.state.lock();
        let now = Instant::now();
        state.pass(now);
        state.until_no_more(now) != Some(Duration::ZERO)
    }

    /// Returns once it isn't ([`Settling::is_loading_more`]).
    pub async fn loaded_more(&self) {
        self.until(State::until_no_more).await
    }

    /// Returns once the server has settled.
    pub async fn settled(&self) {
        self.until(State::until_settled).await
    }

    /// Returns once the server has settled, or couldn't be initialized.
    pub async fn known(&self) {
        self.until(State::until_known).await
    }

    /// Returns once the server has loaded the workspace.
    pub async fn loaded(&self) {
        self.until(State::until_loaded).await
    }

    async fn until(&self, left: fn(&State, Instant) -> Option<Duration>) {
        loop {
            // told of what arrives from here on, before the state is read
            let news = self.news.notified();
            tokio::pin!(news);
            news.as_mut().enable();
            let wait = {
                let mut state = self.state.lock();
                let now = Instant::now();
                state.pass(now);
                left(&state, now)
            };
            match wait {
                Some(Duration::ZERO) => return,
                Some(wait) => {
                    let _ = tokio::time::timeout(wait, news).await;
                }
                None => news.await,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn a_server_that_failed_is_not_waited_for() {
        let settling = std::sync::Arc::new(Settling::default());
        let waits = tokio::spawn({
            let settling = settling.clone();
            async move { settling.known().await }
        });
        tokio::task::yield_now().await;
        assert!(!waits.is_finished());
        settling.failed();
        waits.await.unwrap();
        assert!(settling.has_failed() && !settling.is_settled() && !settling.has_loaded());
    }

    fn says(settling: &Settling, method: &str, params: Value) -> bool {
        let notification = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        settling.read(&serde_json::from_value(notification).unwrap())
    }

    fn progress(settling: &Settling, token: &str, kind: &str) {
        let params = json!({ "token": token, "value": { "kind": kind, "title": "x" } });
        assert!(!says(settling, "$/progress", params), "the editor's too");
    }

    #[tokio::test]
    async fn a_server_without_progress_settles_soon() {
        let settling = Settling::default();
        assert!(!settling.is_settled());
        settling.initialized();
        assert!(!settling.is_settled());
        settling.settled().await;
        assert!(settling.is_settled());
    }

    #[tokio::test]
    async fn progress_is_waited_for() {
        let settling = Settling::default();
        settling.initialized();
        progress(&settling, "a", "begin");
        tokio::time::sleep(QUIET * 2).await;
        assert!(!settling.is_settled());
        // a step after the other: the gap doesn't count
        progress(&settling, "a", "end");
        progress(&settling, "b", "begin");
        assert!(!settling.is_settled());
        progress(&settling, "b", "end");
        assert!(!settling.is_settled());
        settling.settled().await;
        // it stays so
        progress(&settling, "c", "begin");
        assert!(settling.is_settled());
    }

    #[tokio::test]
    async fn what_the_server_says_outright_counts() {
        let settling = Settling::default();
        settling.initialized();
        assert!(says(&settling, STATUS, json!({ "quiescent": false })));
        tokio::time::sleep(QUIET * 2).await;
        assert!(!settling.is_settled());
        progress(&settling, "a", "begin");
        assert!(says(&settling, STATUS, json!({ "quiescent": true })));
        assert!(settling.is_settled() && settling.has_loaded());
    }

    #[tokio::test]
    async fn a_project_loaded_later_is_waited_for() {
        let settling = Settling::default();
        settling.initialized();
        settling.loaded().await;
        assert!(!settling.is_loading_more());
        progress(&settling, "a", "begin");
        assert!(settling.is_loading_more() && settling.has_loaded());
        let waited = tokio::time::timeout(QUIET, settling.loaded_more());
        assert!(waited.await.is_err());
        progress(&settling, "a", "end");
        assert!(!settling.is_loading_more());
        settling.loaded_more().await;
        // one that never ends is no loading
        progress(&settling, "b", "begin");
        let ago = Instant::now().checked_sub(MOST).unwrap();
        settling.state.lock().running.insert("b".into(), ago);
        assert!(!settling.is_loading_more());
        // a server that says outright what it does is believed
        let settling = Settling::default();
        settling.initialized();
        says(&settling, STATUS, json!({ "quiescent": true }));
        progress(&settling, "a", "begin");
        assert!(!settling.is_loading_more());
    }

    #[tokio::test]
    async fn a_server_that_keeps_loading_is_waited_for_a_minute() {
        for outright in [true, false] {
            let settling = Settling::default();
            let ago = |time: Duration| Instant::now().checked_sub(time).unwrap();
            if outright {
                says(&settling, STATUS, json!({ "quiescent": false }));
            } else {
                progress(&settling, "a", "begin");
            }
            settling.initialized_at(ago(MOST / 2));
            assert!(!settling.is_settled());
            let left = settling.state.lock().until_settled(Instant::now());
            assert!(left.is_some_and(|left| left <= MOST / 2), "{left:?}");

            settling.initialized_at(ago(MOST));
            settling.settled().await;
            assert!(settling.is_settled() && !settling.has_loaded());
            // what it says is still listened to
            if outright {
                says(&settling, STATUS, json!({ "quiescent": true }));
            } else {
                progress(&settling, "a", "end");
            }
            settling.loaded().await;
            assert!(settling.has_loaded());
        }
    }
}
