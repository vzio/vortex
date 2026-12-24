//! The walk of the history: one for all that Codex counts in it, in the background.

use vortex_codex::coupling::Counter;
use vortex_codex::model::History;

use super::super::gather::Message;
use super::Session;

/// The history walk reports how far it is every this many commits.
const HISTORY_STEP: usize = 250;

impl Session {
    /// Walks the history for the Bibliography's "Changes with", in the background, if it isn't
    /// walked yet: a file's Bibliography shows it.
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
        let (providers, trust, most) = (providers.clone(), *trust, *most);
        let (sender, root) = (self.sender.clone(), self.root.clone());
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let mut counter = Counter::default();
            let walked = providers.for_each_commit_files(&root, trust, most, |files| {
                counter.add(&files);
                if counter.walked % HISTORY_STEP == 0 {
                    let _ = sender.send(Message::Walking(counter.walked));
                    let _runtime = runtime.enter();
                    vortex_event::request_redraw();
                }
                // the session is gone (another repository): nobody waits
                !sender.is_closed()
            });
            let walked = walked
                .map(|(head, workdir)| (counter.coupling(), head, workdir))
                .map_err(|error| error.to_string());
            let _ = sender.send(Message::Walked(Box::new(walked)));
            let _runtime = runtime.enter();
            vortex_event::request_redraw();
        });
    }
}
