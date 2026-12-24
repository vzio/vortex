//! The documents of the editor: opening, creating, saving and closing them, moving the files
//! they stand for, and finding them.

use crate::{
    document::{DocumentOpenError, FileRead, FileReader},
    events::{DocumentDidClose, DocumentDidOpen, DocumentPathDidChange},
    Document, DocumentId, View, ViewId,
};
use vortex_loader::workspace_trust::TrustQuery;
use vortex_vcs::DiffProviderRegistry;

use std::{
    fs,
    io::{self, stdin},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Error;

use vortex_core::{
    diagnostic::DiagnosticProvider, syntax::config::LanguageServerFeature, syntax::PARSED_AT_ONCE,
    Selection,
};
use vortex_lsp::lsp;
use vortex_stdx::path::canonicalize;

use super::{Action, CloseError, Diagnostics, Editor};
use arc_swap::{access::DynAccess, ArcSwap};

/// Reads a text file and what git has of it, on any thread: all that opening it waits for the disk
/// for.
pub struct Opener {
    path: PathBuf,
    reader: FileReader,
    diff_providers: DiffProviderRegistry,
    trust_full: bool,
}

/// What an [`Opener`] read.
pub struct OpenedFile {
    path: PathBuf,
    file: FileRead,
    diff_base: Option<Vec<u8>>,
    head: Option<Arc<ArcSwap<Box<str>>>>,
}

impl Opener {
    pub fn read(self) -> Result<OpenedFile, DocumentOpenError> {
        let file = self.reader.read(&self.path, None)?;
        let (path, trust_full) = (self.path, self.trust_full);
        Ok(OpenedFile {
            diff_base: self.diff_providers.get_diff_base(&path, trust_full),
            head: self.diff_providers.get_current_head_name(&path, trust_full),
            file,
            path,
        })
    }
}

impl Editor {
    /// moves/renames a path, invoking any event handlers (currently only lsp)
    /// and calling `set_doc_path` if the file is open in the editor
    pub fn move_path(&mut self, old_path: &Path, new_path: &Path) -> io::Result<()> {
        let new_path = canonicalize(new_path);
        // sanity check
        if old_path == new_path {
            return Ok(());
        }
        let is_dir = old_path.is_dir();
        let language_servers: Vec<_> = self
            .language_servers
            .iter_clients()
            .filter(|client| client.is_initialized())
            .cloned()
            .collect();
        for language_server in language_servers {
            let Some(request) = language_server.will_rename(old_path, &new_path, is_dir) else {
                continue;
            };
            let edit = match vortex_lsp::block_on(request) {
                Ok(edit) => edit.unwrap_or_default(),
                Err(err) => {
                    log::error!("invalid willRename response: {err:?}");
                    continue;
                }
            };
            if let Err(err) = self.apply_workspace_edit(language_server.offset_encoding(), &edit) {
                log::error!("failed to apply workspace edit: {err:?}")
            }
        }

        if old_path.exists() {
            fs::rename(old_path, &new_path)?;
        }

        if let Some(doc) = self.document_by_path(old_path) {
            self.set_doc_path(doc.id(), &new_path);
        }
        let is_dir = new_path.is_dir();
        for ls in self.language_servers.iter_clients() {
            // A new language server might have been started in `set_doc_path` and won't
            // be initialized yet. Skip the `did_rename` notification for this server.
            if !ls.is_initialized() {
                continue;
            }
            ls.did_rename(old_path, &new_path, is_dir);
        }
        self.language_servers
            .file_event_handler
            .file_changed(old_path.to_owned());
        self.language_servers
            .file_event_handler
            .file_changed(new_path);
        Ok(())
    }

    pub fn create_path(&mut self, path: &Path, is_dir: bool) -> io::Result<()> {
        let path = canonicalize(path);
        let language_servers: Vec<_> = self
            .language_servers
            .iter_clients()
            .filter(|client| client.is_initialized())
            .cloned()
            .collect();
        for language_server in language_servers {
            let Some(request) = language_server.will_create(&path, is_dir) else {
                continue;
            };
            let edit = match vortex_lsp::block_on(request) {
                Ok(edit) => edit.unwrap_or_default(),
                Err(err) => {
                    log::error!("invalid willCreate response: {err:?}");
                    continue;
                }
            };
            if let Err(err) = self.apply_workspace_edit(language_server.offset_encoding(), &edit) {
                log::error!("failed to apply workspace edit: {err:?}")
            }
        }

        if let Some(dir) = path.parent() {
            if !dir.is_dir() {
                fs::create_dir_all(dir)?;
            }
        }
        if is_dir {
            fs::create_dir(&path)?;
        } else {
            fs::write(&path, [])?;
        }

        for ls in self.language_servers.iter_clients() {
            if !ls.is_initialized() {
                continue;
            }
            ls.did_create(&path, is_dir);
        }
        self.language_servers.file_event_handler.file_changed(path);
        Ok(())
    }

    pub fn delete_path(&mut self, path: &Path, recursive: bool) -> io::Result<()> {
        let path = canonicalize(path);
        let is_dir = path.is_dir();
        let language_servers: Vec<_> = self
            .language_servers
            .iter_clients()
            .filter(|client| client.is_initialized())
            .cloned()
            .collect();
        for language_server in language_servers {
            let Some(request) = language_server.will_delete(&path, is_dir) else {
                continue;
            };
            let edit = match vortex_lsp::block_on(request) {
                Ok(edit) => edit.unwrap_or_default(),
                Err(err) => {
                    log::error!("invalid willDelete response: {err:?}");
                    continue;
                }
            };
            if let Err(err) = self.apply_workspace_edit(language_server.offset_encoding(), &edit) {
                log::error!("failed to apply workspace edit: {err:?}")
            }
        }

        if is_dir {
            if recursive {
                fs::remove_dir_all(&path)?;
            } else {
                fs::remove_dir(&path)?;
            }
        } else {
            fs::remove_file(&path)?;
        }

        for ls in self.language_servers.iter_clients() {
            if !ls.is_initialized() {
                continue;
            }
            ls.did_delete(&path, is_dir);
        }
        self.language_servers.file_event_handler.file_changed(path);
        Ok(())
    }

    pub fn set_doc_path(&mut self, doc_id: DocumentId, path: &Path) {
        let doc = doc_mut!(self, &doc_id);
        let old_path = doc.path().map(Path::to_path_buf);

        if let Some(old_path) = &old_path {
            // sanity check, should not occur but some callers (like an LSP) may
            // create bogus calls
            if old_path == path {
                return;
            }
            // if we are open in LSPs send did_close notification
            for language_server in doc.language_servers() {
                language_server.text_document_did_close(doc.identifier());
            }
        }
        // we need to clear the list of language servers here so that
        // refresh_doc_language/refresh_language_servers doesn't resend
        // text_document_did_close. Since we called `text_document_did_close`
        // we have fully unregistered this document from its LS
        doc.language_servers.clear();
        doc.set_path(Some(path));
        doc.detect_editor_config();
        self.refresh_doc_language(doc_id);
        vortex_event::dispatch(DocumentPathDidChange {
            editor: self,
            doc: doc_id,
            old_path,
        });
    }

    pub fn refresh_doc_language(&mut self, doc_id: DocumentId) {
        let loader = self.syn_loader.load();
        let doc = doc_mut!(self, &doc_id);
        doc.detect_language(&loader);
        doc.detect_editor_config();
        doc.detect_indent_and_line_ending();
        self.refresh_language_servers(doc_id);
        let doc = doc_mut!(self, &doc_id);
        let diagnostics = Editor::doc_diagnostics(&self.language_servers, &self.diagnostics, doc);
        doc.replace_diagnostics(diagnostics, &[], None);
        doc.reset_all_inlay_hints();
    }

    /// Generate an id for a new document and register it.
    pub(crate) fn new_document(&mut self, mut doc: Document) -> DocumentId {
        let id = self.next_document_id;
        // Safety: adding 1 from 1 is fine, practically impossible to reach usize max
        self.next_document_id =
            DocumentId(unsafe { NonZeroUsize::new_unchecked(self.next_document_id.0.get() + 1) });
        doc.id = id;
        let path = doc.path().map(Path::to_path_buf);
        self.documents.insert(id, doc);
        if let Some(path) = path {
            self.adopt_closed_bookmarks(id, &path);
        }

        self.saving.open(id);

        id
    }

    pub fn new_file_from_document(&mut self, action: Action, doc: Document) -> DocumentId {
        let id = self.new_document(doc);
        self.switch(id, action);
        id
    }

    pub fn new_file(&mut self, action: Action) -> DocumentId {
        self.new_file_from_document(
            action,
            Document::default(self.config.clone(), self.syn_loader.clone()),
        )
    }

    pub fn new_file_from_stdin(&mut self, action: Action) -> Result<DocumentId, Error> {
        let (stdin, encoding, has_bom) = crate::document::read_to_string(&mut stdin(), None)?;
        let doc = Document::from(
            vortex_core::Rope::default(),
            Some((encoding, has_bom)),
            self.config.clone(),
            self.syn_loader.clone(),
        );
        let doc_id = self.new_file_from_document(action, doc);
        let doc = doc_mut!(self, &doc_id);
        let view = view_mut!(self);
        doc.ensure_view_init(view.id);
        let transaction =
            vortex_core::Transaction::insert(doc.text(), doc.selection(view.id), stdin.into())
                .with_selection(Selection::point(0));
        doc.apply(&transaction, view.id);
        doc.append_changes_to_history(view);
        Ok(doc_id)
    }

    pub fn document_id_by_path(&self, path: &Path) -> Option<DocumentId> {
        self.document_by_path(path).map(|doc| doc.id)
    }

    /// Opens the file at `path`, in the window `action` says.
    ///
    /// A binary file is shown in the hex view, a screen ([`crate::hex::HexView`]) over the window
    /// the file would open in (`Replace`: the window [`Self::switch`] would use; the split
    /// actions: a split of the current buffer, which the screen covers), and never becomes a
    /// document. The result is then the document the covered window still shows under the
    /// screen (a new scratch buffer when there was no window): a caller that moves the cursor
    /// afterwards moves the hidden text window's, which is harmless. `Action::Load` fails for a
    /// binary file: it has no window to load in.
    pub fn open(&mut self, path: &Path, action: Action) -> Result<DocumentId, DocumentOpenError> {
        let path = vortex_stdx::path::canonicalize(path);
        let id = self.document_id_by_path(&path);

        let id = if let Some(id) = id {
            id
        } else {
            // a binary file opens in the hex view, without being read
            if crate::hex::file_is_binary(&path) {
                return self.open_binary(&path, action);
            }
            let read = self.opener(path).read()?;
            self.add_read(read)
        };

        self.switch(id, action);

        Ok(id)
    }

    /// What opening the text file at `path`, which is canonical, reads from the disk.
    pub fn opener(&self, path: PathBuf) -> Opener {
        Opener {
            reader: FileReader::new(&self.config()),
            trust_full: self
                .workspace_trust
                .query_for_file(&path, TrustQuery::Git)
                .is_trusted(),
            diff_providers: self.diff_providers.clone(),
            path,
        }
    }

    /// Opens a file that was read, as [`Self::open`] does.
    pub fn open_read(&mut self, read: OpenedFile, action: Action) -> DocumentId {
        let id = match self.document_id_by_path(&read.path) {
            Some(id) => id,
            None => self.add_read(read),
        };
        self.switch(id, action);
        id
    }

    /// The document of a file that was read, which no window shows yet.
    fn add_read(&mut self, read: OpenedFile) -> DocumentId {
        let mut doc = Document::from_read(
            &read.path,
            read.file,
            true,
            self.config.clone(),
            self.syn_loader.clone(),
        );
        let diagnostics = Editor::doc_diagnostics(&self.language_servers, &self.diagnostics, &doc);
        doc.replace_diagnostics(diagnostics, &[], None);
        if let Some(diff_base) = read.diff_base {
            doc.set_diff_base(diff_base);
        }
        doc.set_version_control_head(read.head);

        let id = self.new_document(doc);
        self.launch_language_servers(id);

        vortex_event::dispatch(DocumentDidOpen {
            editor: self,
            doc: id,
        });

        id
    }

    pub fn close_document(&mut self, doc_id: DocumentId, force: bool) -> Result<(), CloseError> {
        let doc = match self.documents.get(&doc_id) {
            Some(doc) => doc,
            None => return Err(CloseError::DoesNotExist),
        };
        if !force && doc.is_modified() {
            return Err(CloseError::BufferModified(doc.display_name().into_owned()));
        }

        // This will also disallow any follow-up writes
        self.saving.close(doc_id);
        self.keep_closed_bookmarks(doc_id);

        enum Action {
            Close(ViewId),
            ReplaceDoc(ViewId, DocumentId),
        }

        // the windows parked under a cover too
        let actions: Vec<Action> = self
            .tree
            .all_views_mut()
            .filter_map(|view| {
                view.remove_document(&doc_id);

                if view.doc == doc_id {
                    // something was previously open in the view, switch to previous doc
                    if let Some(prev_doc) = view.docs_access_history.pop() {
                        Some(Action::ReplaceDoc(view.id, prev_doc))
                    } else {
                        // only the document that is being closed was in the view, close it
                        Some(Action::Close(view.id))
                    }
                } else {
                    None
                }
            })
            .collect();

        for action in actions {
            match action {
                Action::Close(view_id) => {
                    self.close_window(view_id);
                }
                Action::ReplaceDoc(view_id, doc_id) => {
                    self.replace_document_in_view(view_id, doc_id);
                }
            }
        }

        // closing a window above may have closed the document already (a screen's lines)
        let Some(mut doc) = self.documents.remove(&doc_id) else {
            return Ok(());
        };

        // the last text window, kept parked while screens are shown, shows another buffer, or a new
        // one
        let stale: Vec<ViewId> = self
            .tree
            .all_views()
            .filter(|view| view.doc == doc_id)
            .map(|view| view.id)
            .collect();

        // If the document we removed was visible in all views, we will have no more views. We don't
        // want to close the editor just for a simple buffer close, so we need to create a new view
        // containing either an existing document, or a brand new document.
        let no_windows = self.tree.windows().next().is_none();
        if no_windows || !stale.is_empty() {
            let doc_id = self
                .documents
                .iter()
                .filter(|(_, doc)| doc.lines_of().is_none())
                .map(|(&doc_id, _)| doc_id)
                .next()
                .unwrap_or_else(|| {
                    self.new_document(Document::default(
                        self.config.clone(),
                        self.syn_loader.clone(),
                    ))
                });
            for view in stale {
                self.replace_document_in_view(view, doc_id);
            }
            if no_windows {
                let view = View::new(doc_id, self.config().gutters.clone());
                let view_id = self.tree.insert(view);
                let doc = doc_mut!(self, &doc_id);
                doc.ensure_view_init(view_id);
                doc.mark_as_focused();
            }
        }

        // the buffer a terminal's command line was edited in: back to that terminal
        if let Some(terminal) = self.terminals.edits.remove(&doc_id) {
            if self.terminals.is_terminal(terminal) {
                self.show_screen(terminal);
            }
        }
        // a `vx` in a terminal waited on it (`git commit`): back to that terminal
        if let Some(terminal) = self.terminals.document_closed(doc_id) {
            self.show_screen(terminal);
        }

        self._refresh();

        // (freeing a large text takes longer than a frame: this is the last to hold it)
        let large = doc.text().len_bytes() > PARSED_AT_ONCE;
        let held = large.then(|| (doc.text().clone(), doc.syntax.take()));

        vortex_event::dispatch(DocumentDidClose { editor: self, doc });

        if let Some(held) = held {
            std::thread::spawn(move || drop(held));
        }

        Ok(())
    }

    pub fn save<P: Into<PathBuf>>(
        &mut self,
        doc_id: DocumentId,
        path: Option<P>,
        force: bool,
    ) -> anyhow::Result<()> {
        // convert a channel of futures to pipe into main queue one by one
        // via stream.then() ? then push into main future

        let path = path.map(|path| path.into());
        let doc = doc_mut!(self, &doc_id);
        let doc_save_future = doc.save(path, force)?;

        // When a file is written to, notify the file event handler.
        // Note: This can be removed once proper file watching is implemented.
        let handler = self.language_servers.file_event_handler.clone();
        let future = async move {
            let res = doc_save_future.await;
            if let Ok(event) = &res {
                handler.file_changed(event.path.clone());
            }
            res
        };

        self.saving.send(doc_id, Box::pin(future))
    }

    #[inline]
    pub fn document(&self, id: DocumentId) -> Option<&Document> {
        self.documents.get(&id)
    }

    #[inline]
    pub fn document_mut(&mut self, id: DocumentId) -> Option<&mut Document> {
        self.documents.get_mut(&id)
    }

    #[inline]
    pub fn documents(&self) -> impl Iterator<Item = &Document> {
        self.documents.values()
    }

    #[inline]
    pub fn documents_mut(&mut self) -> impl Iterator<Item = &mut Document> {
        self.documents.values_mut()
    }

    pub fn document_by_path<P: AsRef<Path>>(&self, path: P) -> Option<&Document> {
        self.documents()
            .find(|doc| doc.path().is_some_and(|p| p == path.as_ref()))
    }

    pub fn document_by_path_mut<P: AsRef<Path>>(&mut self, path: P) -> Option<&mut Document> {
        self.documents_mut()
            .find(|doc| doc.path().is_some_and(|p| p == path.as_ref()))
    }

    /// Returns all supported diagnostics for the document
    pub fn doc_diagnostics<'a>(
        language_servers: &'a vortex_lsp::Registry,
        diagnostics: &'a Diagnostics,
        document: &Document,
    ) -> impl Iterator<Item = vortex_core::Diagnostic> + 'a {
        Editor::doc_diagnostics_with_filter(language_servers, diagnostics, document, |_, _| true)
    }

    /// Returns all supported diagnostics for the document
    /// filtered by `filter` which is invocated with the raw `lsp::Diagnostic` and the language server id it came from
    pub fn doc_diagnostics_with_filter<'a>(
        language_servers: &'a vortex_lsp::Registry,
        diagnostics: &'a Diagnostics,
        document: &Document,
        filter: impl Fn(&lsp::Diagnostic, &DiagnosticProvider) -> bool + 'a,
    ) -> impl Iterator<Item = vortex_core::Diagnostic> + 'a {
        let text = document.text().clone();
        let language_config = document.language.clone();
        document
            .uri()
            .and_then(|uri| diagnostics.get(&uri))
            .map(|diags| {
                diags.iter().filter_map(move |(diagnostic, provider)| {
                    let server_id = provider.language_server_id()?;
                    let ls = language_servers.get_by_id(server_id)?;
                    language_config
                        .as_ref()
                        .and_then(|c| {
                            c.language_servers.iter().find(|features| {
                                features.name == ls.name()
                                    && features.has_feature(LanguageServerFeature::Diagnostics)
                            })
                        })
                        .and_then(|_| {
                            if filter(diagnostic, provider) {
                                Document::lsp_diagnostic_to_diagnostic(
                                    &text,
                                    language_config.as_deref(),
                                    diagnostic,
                                    provider.clone(),
                                    ls.offset_encoding(),
                                )
                            } else {
                                None
                            }
                        })
                })
            })
            .into_iter()
            .flatten()
    }
}
