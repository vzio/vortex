//! The walk of the history: one for all that Codex counts in it, in the background.

use std::path::PathBuf;

use vortex_codex::coupling::{Counter, Coupling};
use vortex_codex::model::History;
use vortex_codex::recent::Recent;

use super::super::gather::Message;
use super::Session;

/// The history walk reports how far it is every this many commits.
const HISTORY_STEP: usize = 250;

/// What the walk counted, once it is done.
pub struct Walked {
    pub coupling: Coupling,
    pub recent: Recent,
    /// HEAD's id, and the working tree that the paths are relative to.
    pub head: String,
    pub workdir: PathBuf,
    /// There may be older commits.
    pub cut: bool,
}

impl Session {
    /// Walks the history in the background, if it isn't walked yet, for what changes often (it
    /// weighs), when each file last changed, and the Bibliography's "Changes with". The last 90
    /// days come first, and are sent as soon as they are in: the order of the Index waits for
    /// them, and for nothing older.
    pub fn want_history(&mut self) {
        let (Some(model), Some((providers, trust, most))) = (&mut self.model, &self.vcs) else {
            return;
        };
        if *model.history() != History::NotAsked {
            return;
        }
        if *most == 0 {
            model.set_history(History::Failed("off".to_string()));
            return;
        }
        model.set_history(History::Walking { walked: 0 });
        self.recent_pending = true;
        let whole = model.files().count();
        let (providers, trust, most) = (providers.clone(), *trust, *most);
        let (sender, root) = (self.sender.clone(), self.root.clone());
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let mut counter = Counter::default();
            let mut recent = Recent::default();
            let mut in_window = true;
            let walked = providers.for_each_commit_files(&root, trust, most, |commit| {
                counter.add(&commit.files);
                let counted = recent.add(&commit.files, commit.time, commit.newest, whole);
                if in_window && !counted {
                    in_window = false;
                    let recent = Box::new((recent.clone(), commit.workdir.to_path_buf()));
                    let _ = sender.send(Message::Recent(recent));
                    let _runtime = runtime.enter();
                    vortex_event::request_redraw();
                }
                if counter.walked % HISTORY_STEP == 0 {
                    let _ = sender.send(Message::Walking(counter.walked));
                    let _runtime = runtime.enter();
                    vortex_event::request_redraw();
                }
                // the session is gone (another repository): nobody waits
                !sender.is_closed()
            });
            let walked = walked
                .map(|walked| Walked {
                    coupling: counter.coupling(),
                    recent,
                    head: walked.head,
                    workdir: walked.workdir,
                    cut: walked.cut,
                })
                .map_err(|error| error.to_string());
            let _ = sender.send(Message::Walked(Box::new(walked)));
            let _runtime = runtime.enter();
            vortex_event::request_redraw();
        });
    }
}
