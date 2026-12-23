//! What packages offer from outside ([`vortex_codex::available`]): asked for a level the first
//! time the Index shows it, one task each, kept in the model for the session.

use vortex_codex::available::Asking;
use vortex_codex::lsp::Ask;
use vortex_codex::model::{Model, NodeId, NodeKind, Offering};
use vortex_view::Editor;

use super::{client_for, Message, Session};

/// A task aborted when dropped.
pub(super) struct Asked(tokio::task::JoinHandle<()>);

impl Drop for Asked {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Session {
    /// The Index shows what `id` offers (a package, or something in one): asks for it, unless it
    /// was. Once every file's imports are in, a package asked before is asked once more if the
    /// repository turned out to use more of it.
    pub fn want_offers(&mut self, editor: &Editor, id: NodeId) {
        let (weights_in, running) = (self.weights_in(), self.is_running());
        let (Some(model), Some(loader), true) = (&mut self.model, &self.loader, running) else {
            return;
        };
        let again = weights_in && matches!(model.node(id).kind, NodeKind::Dependency);
        if *model.offering(id) != Offering::NotAsked && !again {
            return;
        }
        let Some(client) = asked_by(editor, model, id) else {
            return;
        };
        let Some(holder) = model.ask_offers(id) else {
            return;
        };
        self.early.add_level(id, &client);
        let texts = editor.documents().filter_map(|doc| {
            let path = doc.path()?;
            Some((path.to_path_buf(), doc.text().clone()))
        });
        let sender = self.sender.clone();
        let asking = Asking {
            client,
            hidden: editor.language_servers.hidden_documents.clone(),
            loader: loader.clone(),
            texts: texts.collect(),
            holder,
            send: move |offers| {
                let _ = sender.send(Message::Offered(offers));
                vortex_event::request_redraw();
            },
        };
        self.offering.retain(|asked| !asked.0.is_finished());
        self.offering.push(Asked(tokio::spawn(asking.run())));
    }
}

/// The server that says what `id` offers: that of a file of the repository that imports its
/// package; one that completes if there is one, else any that answers symbols.
fn asked_by(
    editor: &Editor,
    model: &Model,
    id: NodeId,
) -> Option<std::sync::Arc<vortex_lsp::Client>> {
    let path = importer(model, id)?;
    [Ask::Completion, Ask::WorkspaceSymbols, Ask::DocumentSymbols]
        .into_iter()
        .find_map(|ask| client_for(editor, &path, ask))
}

/// A file of the repository that imports the package `id` is in.
pub fn importer(model: &Model, id: NodeId) -> Option<std::path::PathBuf> {
    let package = model.package_of(id)?;
    let mut parts = model.node(package).children.iter();
    parts.find_map(|&part| Some(model.part_place(part)?.site.as_ref()?.path.clone()))
}
