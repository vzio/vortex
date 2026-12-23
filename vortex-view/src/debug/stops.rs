//! Which thread stopped when, and the stop whose frames are being loaded. An answer to a
//! `continue` or a step can come after the thread stopped again, or after another thread did:
//! it only says something about the threads that haven't stopped since the request.

use std::collections::HashMap;

use vortex_dap::registry::DebugAdapterId;

use super::spectator::ThreadKey;

/// A moment in the order of the stops: the number of stops before it.
pub type Moment = u64;

/// A stop whose threads and frames are on their way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loading {
    /// Which stop it is.
    pub stop: Moment,
    pub session: DebugAdapterId,
    /// The thread that stopped, when the adapter named it.
    pub key: Option<ThreadKey>,
    /// It ends a step or a line of playback: another thread's breakpoint goes before it.
    pub step: bool,
}

/// The order of the stops.
#[derive(Debug, Default)]
pub struct Stops {
    count: Moment,
    threads: HashMap<ThreadKey, Moment>,
    /// The last stop of every thread of a session at once.
    sessions: HashMap<DebugAdapterId, Moment>,
    /// When the last request that runs each thread went out, until the thread stops or the
    /// adapter says it runs.
    sent: HashMap<ThreadKey, Moment>,
    loading: Option<Loading>,
    /// The thread whose step was on its way when another thread's stop ended playback: where it
    /// arrives doesn't take the view from that stop.
    pub interrupted: Option<ThreadKey>,
}

impl Stops {
    /// Now: kept with a request, to know at its answer who stopped since.
    pub fn now(&self) -> Moment {
        self.count
    }

    /// `key` stopped, or the whole session with `all`.
    pub fn stopped(&mut self, session: DebugAdapterId, key: Option<ThreadKey>, all: bool) {
        self.count += 1;
        if let Some(key) = key {
            self.threads.insert(key, self.count);
            self.sent.remove(&key);
        }
        if all || key.is_none() {
            self.sessions.insert(session, self.count);
        }
    }

    /// Whether `key` stopped after `moment`.
    pub fn stopped_since(&self, key: ThreadKey, moment: Moment) -> bool {
        let thread = self.threads.get(&key).copied().unwrap_or(0);
        let session = self.sessions.get(&key.session).copied().unwrap_or(0);
        thread.max(session) > moment
    }

    /// A request that runs `key` goes out now.
    pub fn sending(&mut self, key: ThreadKey) -> Moment {
        self.sent.insert(key, self.count);
        self.count
    }

    /// The adapter says `key` runs, and every other thread with it: whether `other` does. One
    /// that stopped after the request went out doesn't: the event is about that request.
    pub fn runs_with(&self, key: ThreadKey, other: ThreadKey) -> bool {
        self.sent
            .get(&key)
            .is_none_or(|sent| !self.stopped_since(other, *sent))
    }

    /// The adapter said `key` runs.
    pub fn sent_is_known(&mut self, key: ThreadKey) {
        self.sent.remove(&key);
    }

    /// The frames of the last stop start loading.
    pub fn load(&mut self, session: DebugAdapterId, key: Option<ThreadKey>, step: bool) -> Loading {
        let loading = Loading {
            stop: self.count,
            session,
            key,
            step,
        };
        self.loading = Some(loading);
        loading
    }

    /// The stop being loaded.
    pub fn loading(&self) -> Option<Loading> {
        self.loading
    }

    /// The frames of `loading` are here: whether they still count (no later stop took its place,
    /// and its thread didn't go on).
    pub fn loaded(&mut self, loading: Loading) -> bool {
        self.loading
            .take_if(|current| *current == loading)
            .is_some()
    }

    /// The threads for which `resumed` holds run again. Returns whether a stop that was being
    /// loaded is gone with it.
    pub fn resumed(&mut self, resumed: impl Fn(ThreadKey) -> bool) -> bool {
        self.loading
            .take_if(|loading| loading.key.is_some_and(resumed))
            .is_some()
    }

    /// `key` ended.
    pub fn exited(&mut self, key: ThreadKey) {
        self.threads.remove(&key);
        self.sent.remove(&key);
        self.interrupted.take_if(|thread| *thread == key);
    }

    /// `session` ended.
    pub fn session_ended(&mut self, session: DebugAdapterId) {
        self.threads.retain(|key, _| key.session != session);
        self.sent.retain(|key, _| key.session != session);
        self.sessions.remove(&session);
        self.loading.take_if(|loading| loading.session == session);
        self.interrupted.take_if(|key| key.session == session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(thread: i64) -> ThreadKey {
        ThreadKey {
            session: DebugAdapterId::default(),
            thread: serde_json::from_value(serde_json::json!(thread)).unwrap(),
        }
    }

    #[test]
    fn an_answer_says_nothing_about_a_thread_that_stopped_since() {
        let session = DebugAdapterId::default();
        let mut stops = Stops::default();
        stops.stopped(session, Some(key(1)), false);
        let sent = stops.now();
        assert!(!stops.stopped_since(key(1), sent));
        stops.stopped(session, Some(key(2)), false);
        assert!(!stops.stopped_since(key(1), sent), "only thread 2 did");
        assert!(stops.stopped_since(key(2), sent));
        // a stop of the whole session
        let sent = stops.now();
        stops.stopped(session, Some(key(2)), true);
        assert!(stops.stopped_since(key(1), sent));
        assert!(stops.stopped_since(key(3), sent));
    }

    #[test]
    fn an_event_says_nothing_about_a_thread_that_stopped_since_its_request() {
        let session = DebugAdapterId::default();
        let mut stops = Stops::default();
        stops.stopped(session, Some(key(2)), false);
        stops.sending(key(1));
        assert!(stops.runs_with(key(1), key(2)), "it stopped before");
        stops.stopped(session, Some(key(2)), false);
        assert!(!stops.runs_with(key(1), key(2)));
        assert!(stops.runs_with(key(1), key(3)));
        // the adapter runs it by itself: there is no request to compare with
        stops.sent_is_known(key(1));
        assert!(stops.runs_with(key(1), key(2)));
    }

    #[test]
    fn a_stop_being_loaded_goes_with_its_own_thread_only() {
        let session = DebugAdapterId::default();
        let mut stops = Stops::default();
        stops.stopped(session, Some(key(2)), false);
        let loading = stops.load(session, Some(key(2)), false);
        assert!(!stops.resumed(|thread| thread == key(1)));
        assert_eq!(stops.loading(), Some(loading));
        assert!(stops.loaded(loading));
        assert!(!stops.loaded(loading), "once");

        let loading = stops.load(session, Some(key(2)), false);
        assert!(stops.resumed(|thread| thread == key(2)));
        assert!(!stops.loaded(loading));
    }
}
