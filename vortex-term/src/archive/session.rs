//! The history an editor has read, kept in memory while an Archive is open and for [`KEEP`]
//! after: opening it again in that time reads nothing. Nothing is written to disk.
//!
//! Each open Archive holds a [`Lease`]. The last one dropped stops the reading, and what was read
//! goes with it when it wasn't all; a whole history is dropped after [`KEEP`]. Opened again, it
//! is read again if HEAD has moved, which is asked in the background.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Weak;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use vortex_codex::archive::{Age, Commits, History};
use vortex_codex_layout::Layout;
use vortex_view::Editor;

use super::load::{self, Loader, Message};
use crate::job;

/// How long a history nobody looks at stays in memory.
pub const KEEP: Duration = Duration::from_secs(10 * 60);

/// Kept in the editor's extensions.
#[derive(Default)]
pub struct Kept(RefCell<Vec<Session>>);

/// How far the reading is.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Start,
    /// So many commits were found.
    Finding(usize),
    /// The commits are known, not yet what each one changed.
    Reading,
    Done,
    Failed(String),
}

/// What was read of a history.
#[derive(Default)]
pub struct Past {
    pub stage: Stage,
    pub commits: Commits,
    pub history: History,
    pub layout: Option<Arc<Layout>>,
    /// It begins where a shallow clone was cut.
    pub cut: bool,
    /// How many digits of an id are shown.
    pub short: usize,
    /// Counts the parts that arrived.
    pub version: u64,
}

impl Past {
    /// HEAD.
    pub fn newest(&self) -> Option<Age> {
        (self.commits.len() as Age).checked_sub(1)
    }

    pub fn is_read(&self, age: Age) -> bool {
        age < self.history.read()
    }

    pub fn short_hex(&self, age: Age) -> String {
        let mut hex = self.commits.hex(age);
        hex.truncate(self.short);
        hex
    }

    fn take(&mut self, message: Message) {
        match message {
            Message::Found(count) => self.stage = Stage::Finding(count),
            Message::Commits(commits, cut, short) => {
                self.commits = commits;
                self.cut = cut;
                self.short = short;
                self.stage = Stage::Reading;
            }
            Message::Part(part, layout) => {
                self.history.add(&self.commits, part);
                self.layout = layout.or(self.layout.take());
                self.version += 1;
            }
            Message::Done => self.stage = Stage::Done,
            Message::Failed(why) => self.stage = Stage::Failed(why),
            Message::Moved => {}
        }
    }
}

pub struct Session {
    pub root: PathBuf,
    pub past: Past,
    /// Counts the times it was read from the start.
    pub generation: u64,
    trust_full: bool,
    sender: UnboundedSender<Message>,
    messages: UnboundedReceiver<Message>,
    /// While it reads.
    loader: Option<Loader>,
    leases: usize,
    /// The end of [`KEEP`], while nobody looks.
    expiry: Option<tokio::task::AbortHandle>,
}

impl Session {
    fn new(root: &Path, trust_full: bool) -> Self {
        let (sender, messages) = mpsc::unbounded_channel();
        let mut session = Self {
            root: root.to_path_buf(),
            past: Past::default(),
            generation: 0,
            trust_full,
            sender,
            messages,
            loader: None,
            leases: 0,
            expiry: None,
        };
        session.read();
        session
    }

    /// Reads the history from the start.
    fn read(&mut self) {
        // (what an earlier reading still sends goes nowhere)
        (self.sender, self.messages) = mpsc::unbounded_channel();
        self.past = Past::default();
        self.generation += 1;
        self.loader = Some(load::start(
            self.root.clone(),
            self.trust_full,
            self.sender.clone(),
        ));
    }

    /// Takes in what arrived.
    pub fn poll(&mut self) {
        while let Ok(message) = self.messages.try_recv() {
            if matches!(message, Message::Moved) {
                return self.read();
            }
            self.past.take(message);
        }
        if matches!(self.past.stage, Stage::Done | Stage::Failed(_)) {
            self.loader = None;
        }
    }

    /// Whether it still reads (for tests).
    pub fn reading(&self) -> bool {
        self.loader.is_some()
    }

    /// Asks in the background whether HEAD is still the last commit read.
    fn check_head(&self, editor: &Editor) {
        let Some(newest) = self.past.newest() else {
            return;
        };
        let (read, root, trust) = (
            self.past.commits.hex(newest),
            self.root.clone(),
            self.trust_full,
        );
        let (providers, sender) = (editor.diff_providers.clone(), self.sender.clone());
        tokio::task::spawn_blocking(move || {
            let head = providers.head_id(&root, trust);
            if head.is_ok_and(|head| head != read) && sender.send(Message::Moved).is_ok() {
                vortex_event::request_redraw();
            }
        });
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(expiry) = self.expiry.take() {
            expiry.abort();
        }
    }
}

/// Runs `f` on the history of the repository at `root`, if it is in memory.
pub fn with<R>(editor: &Editor, root: &Path, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    let kept = editor.extensions.shared_if_made::<Kept>()?;
    let mut sessions = kept.0.borrow_mut();
    let session = sessions.iter_mut().find(|session| session.root == root)?;
    Some(f(session))
}

/// Held by each open Archive.
pub struct Lease {
    root: PathBuf,
    kept: Weak<Kept>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        // nothing if the editor is gone
        let Some(kept) = self.kept.upgrade() else {
            return;
        };
        let Ok(mut sessions) = kept.0.try_borrow_mut() else {
            return;
        };
        let Some(at) = sessions.iter().position(|it| it.root == self.root) else {
            return;
        };
        let session = &mut sessions[at];
        session.leases = session.leases.saturating_sub(1);
        if session.leases > 0 {
            return;
        }
        session.poll();
        if session.past.stage != Stage::Done {
            sessions.remove(at);
            return;
        }
        let root = self.root.clone();
        // (the editor may be closing, without a runtime any more)
        session.expiry = tokio::runtime::Handle::try_current().ok().map(|runtime| {
            let expire = runtime.spawn(async move {
                tokio::time::sleep(KEEP).await;
                job::dispatch(move |editor, _| expire(editor, &root)).await;
            });
            expire.abort_handle()
        });
    }
}

/// Drops the history of the repository at `root`, if nobody looks at it.
pub fn expire(editor: &Editor, root: &Path) {
    if let Some(kept) = editor.extensions.shared_if_made::<Kept>() {
        let mut sessions = kept.0.borrow_mut();
        sessions.retain(|session| session.root != root || session.leases > 0);
    }
}

/// A lease on the history of the repository at `root`, whose reading starts now unless it is in
/// memory.
pub fn acquire(editor: &Editor, root: &Path) -> Lease {
    let kept = editor.extensions.shared::<Kept>();
    let mut sessions = kept.0.borrow_mut();
    let at = sessions.iter().position(|session| session.root == root);
    let at = at.unwrap_or_else(|| {
        let trust_full = crate::commands::git_log::trust_full(editor, root);
        sessions.push(Session::new(root, trust_full));
        sessions.len() - 1
    });
    let session = &mut sessions[at];
    if let Some(expiry) = session.expiry.take() {
        expiry.abort();
        session.check_head(editor);
    }
    session.leases += 1;
    drop(sessions);
    Lease {
        root: root.to_path_buf(),
        kept: std::rc::Rc::downgrade(&kept),
    }
}
