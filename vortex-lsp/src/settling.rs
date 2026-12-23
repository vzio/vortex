//! Whether a server has loaded the workspace. One that is initialized may still be loading it, and
//! answers with nothing until it has: whoever takes an empty answer for a fact (Codex) asks only a
//! server that has settled. Requests the user makes don't wait for it.
//!
//! What a server says about it, the best first:
//!
//! - `experimental/serverStatus` with `quiescent`: settled once it is true;
//! - its work done progress: settled once none has run for [`QUIET`], or after [`MOST`] (a server
//!   that indexes in the background answers meanwhile).
//!
//! Once settled, a server stays so.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::Notify;

use crate::jsonrpc;
use crate::lsp::{self, notification::Notification as _};
use crate::transport::token_key;

/// How long no progress must have run: loading has several steps, with short gaps between them.
const QUIET: Duration = Duration::from_millis(250);

/// How long progress is waited for at most.
const MOST: Duration = Duration::from_secs(60);

/// The notification that says so outright.
const STATUS: &str = "experimental/serverStatus";

#[derive(Debug, Default)]
struct State {
    settled: bool,
    /// When the server was initialized, and when progress last began or ended since.
    initialized: Option<Instant>,
    changed: Option<Instant>,
    running: HashSet<String>,
    /// What the server said outright.
    quiescent: Option<bool>,
}

impl State {
    /// How long until it may have settled (nothing if it has); `None` if only a message can tell.
    fn wait(&self, now: Instant) -> Option<Duration> {
        if self.settled || self.quiescent == Some(true) {
            return Some(Duration::ZERO);
        }
        let since = |at: Instant| now.saturating_duration_since(at);
        let initialized = since(self.initialized?);
        if self.quiescent == Some(false) {
            return None;
        }
        let most = MOST.saturating_sub(initialized);
        if !self.running.is_empty() {
            return Some(most);
        }
        let quiet = self.changed.map_or(initialized, since).min(initialized);
        Some(QUIET.saturating_sub(quiet).min(most))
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
        self.state.lock().initialized = Some(Instant::now());
        self.news.notify_waiters();
    }

    /// Reads a notification of the server. Returns whether it is only for this.
    pub fn read(&self, notification: &jsonrpc::Notification) -> bool {
        let status = notification.method == STATUS;
        if !status && notification.method != lsp::notification::Progress::METHOD {
            return false;
        }
        let mut state = self.state.lock();
        if state.settled {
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
            match kind {
                Some("begin") => state.running.insert(token),
                Some("end") => state.running.remove(&token),
                _ => return false,
            };
            state.changed = Some(Instant::now());
        }
        drop(state);
        self.news.notify_waiters();
        status
    }

    pub fn is_settled(&self) -> bool {
        let mut state = self.state.lock();
        state.settled |= state.wait(Instant::now()) == Some(Duration::ZERO);
        state.settled
    }

    /// Returns once the server has settled.
    pub async fn settled(&self) {
        loop {
            // told of what arrives from here on, before the state is read
            let news = self.news.notified();
            tokio::pin!(news);
            news.as_mut().enable();
            if self.is_settled() {
                return;
            }
            let wait = self.state.lock().wait(Instant::now());
            match wait {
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
        assert!(settling.is_settled());
    }
}
