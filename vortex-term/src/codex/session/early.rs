//! What a server answered before it had loaded the workspace: it was waited for long enough
//! ([`vortex_lsp::settling`]), and may have found less than there is. Nothing it didn't find is
//! taken for a fact, and all of it is asked again once the server has loaded.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use vortex_codex::model::{Model, NodeId, Offering, Offers};
use vortex_lsp::{settling::Settling, Client};

/// Why an empty answer of such a server fails.
pub const LOADING: &str = "the server is still loading the workspace";

/// What to ask again, with the servers that answered.
#[derive(Default)]
pub struct Early {
    files: HashMap<NodeId, Vec<Arc<Settling>>>,
    /// What packages offer, level by level.
    levels: Vec<(NodeId, Arc<Settling>)>,
}

impl Early {
    /// Whether something about `file` is to be asked again.
    pub fn has(&self, file: NodeId) -> bool {
        self.files.contains_key(&file)
    }

    pub(super) fn add(&mut self, file: NodeId, settling: Arc<Settling>) {
        let servers = self.files.entry(file).or_default();
        if !servers.iter().any(|known| Arc::ptr_eq(known, &settling)) {
            servers.push(settling);
        }
    }

    /// `client` is asked what `holder` offers.
    pub(super) fn add_level(&mut self, holder: NodeId, client: &Client) {
        if !client.settling().has_loaded() {
            self.levels.push((holder, client.settling().clone()));
        }
    }

    /// What `offers` says: that nothing is there only if its server can know.
    pub(super) fn read(&self, mut offers: Offers) -> Offers {
        let early = self.levels.iter().any(|(id, _)| *id == offers.holder);
        if early && offers.state == Offering::Ready && offers.offers.is_empty() {
            offers.state = Offering::Failed("loading...".to_string());
        }
        offers
    }

    pub(super) fn is_empty(&self) -> bool {
        self.files.is_empty() && self.levels.is_empty()
    }

    /// Forgets what the servers answered that have loaded since, or that `gone` says run no more.
    /// Returns whether there was any.
    pub(super) fn forget(
        &mut self,
        model: &mut Model,
        gone: impl Fn(&Arc<Settling>) -> bool,
    ) -> bool {
        if self.is_empty() {
            return false;
        }
        let over = |server: &Arc<Settling>| server.has_loaded() || gone(server);
        let mut files = HashSet::new();
        self.files.retain(|&file, servers| {
            let over = servers.iter().any(&over);
            if over && !model.node(file).gone {
                files.insert(file);
            }
            !over
        });
        if !files.is_empty() {
            model.forget_answers(&files);
        }
        let before = self.levels.len();
        self.levels.retain(|(holder, server)| {
            // one still being answered is forgotten after its last answer
            let over = over(server) && *model.offering(*holder) != Offering::Loading;
            if over {
                model.forget_offers(*holder);
            }
            !over
        });
        !files.is_empty() || self.levels.len() < before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_server_that_is_gone_is_not_waited_for() {
        let mut model = Model::new("/repo".into());
        let file = model.add_file(Path::new("a.rs"), None, true, 3);
        let mut early = Early::default();
        early.add(file, Arc::new(Settling::default()));
        assert!(!early.forget(&mut model, |_| false));
        assert!(early.has(file));
        assert!(early.forget(&mut model, |_| true));
        assert!(!early.has(file) && early.is_empty());
    }
}
