//! Which files and folders stand aside in Codex: by their paths, as the settings say, and by git's
//! attributes.

use std::sync::Arc;

use vortex_codex::rules::Rules;
use vortex_view::Editor;

use super::super::gather::Message;
use super::Session;

/// The settings' patterns, for the model.
pub fn rules(editor: &Editor) -> Arc<Rules> {
    let config = editor.config();
    let mut lists: Vec<&[String]> = Vec::new();
    lists.push(&config.codex.tests);
    // an empty list matches nothing
    lists.retain(|list| !list.is_empty());
    // not written by hand here
    lists.push(&config.codex.generated);
    lists.push(&config.changes.lockfiles);
    Arc::new(Rules::new(&lists))
}

impl Session {
    /// Asks git's attributes which files are generated or vendored, in the background: when the
    /// first map is made, and when files of it changed.
    pub(super) fn ask_attributes(&mut self) {
        let (Some(model), Some((providers, trust, _))) = (&self.model, &self.vcs) else {
            self.attributes_pending = false;
            return;
        };
        let files: Vec<_> = model
            .files()
            .map(|file| model.root.join(model.path(file)))
            .collect();
        let (providers, trust) = (providers.clone(), *trust);
        let (root, sender) = (self.root.clone(), self.sender.clone());
        self.attributes_pending = true;
        tokio::task::spawn_blocking(move || {
            let aside = providers.set_aside(&root, trust, &files);
            let _ = sender.send(Message::Generated(aside));
            vortex_event::request_redraw();
        });
    }
}
