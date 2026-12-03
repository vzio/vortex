//! Temporary documents: opened on a language server with `didOpen`, never written to disk, and
//! closed with `didClose` when dropped (a request done, its task aborted, the map or the browser
//! closed). While open, and [`HiddenDocuments::LINGER`] after, the diagnostics the server sends
//! for them are dropped (`Application`'s `publishDiagnostics`).
//!
//! Codex's map and its browser share them. They open two kinds: probes from the templates of
//! `codex-probe` (under a virtual path no file has) and real files the editor doesn't have open
//! (with their text on disk, see [`open_file`]), for the servers that answer only about open
//! documents. A file the editor has open is never opened again: its buffer is the user's.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Context as _};
use vortex_core::syntax::Loader;
use vortex_lsp::{lsp, Client, HiddenDocuments};

/// A document open on a language server for as long as this value lives.
pub struct TempDocument {
    client: Arc<Client>,
    hidden: HiddenDocuments,
    uri: lsp::Url,
}

impl TempDocument {
    /// Opens `text` at `uri` on the server (unless another task already has it open there).
    pub fn open(
        client: &Arc<Client>,
        hidden: &HiddenDocuments,
        uri: lsp::Url,
        language_id: String,
        text: &str,
    ) -> Self {
        // Listed first, so that diagnostics sent right away are dropped. Opened on the server by
        // the first of the tasks that need it at the same time, closed by the last.
        if !hidden.open(uri.clone()) {
            return Self {
                client: client.clone(),
                hidden: hidden.clone(),
                uri,
            };
        }
        client.notify::<lsp::notification::DidOpenTextDocument>(lsp::DidOpenTextDocumentParams {
            text_document: lsp::TextDocumentItem {
                uri: uri.clone(),
                language_id,
                version: 0,
                text: text.to_string(),
            },
        });
        Self {
            client: client.clone(),
            hidden: hidden.clone(),
            uri,
        }
    }
}

impl Drop for TempDocument {
    fn drop(&mut self) {
        if self.hidden.close(&self.uri) {
            self.client
                .text_document_did_close(lsp::TextDocumentIdentifier {
                    uri: self.uri.clone(),
                });
        }
    }
}

/// The language id a language server knows `path`'s language by (`language-server-language-id`,
/// else the language id), or `None` when no language matches the path.
pub fn language_id(loader: &Loader, path: &Path) -> Option<String> {
    loader.language_for_filename(path).map(|language| {
        let config = loader.language(language).config();
        config
            .language_server_language_id
            .clone()
            .unwrap_or_else(|| config.language_id.clone())
    })
}

/// Opens a real file on the server, unless the editor has it open (`open_in_editor`): then the
/// server already has the buffer, which is never touched and no document is returned. The text
/// is the file's on disk; `fallback_language_id` is sent when no language matches the path.
pub async fn open_file(
    client: &Arc<Client>,
    hidden: &HiddenDocuments,
    loader: &Loader,
    path: &Path,
    open_in_editor: bool,
    fallback_language_id: &str,
) -> anyhow::Result<(lsp::Url, Option<TempDocument>)> {
    let uri = lsp::Url::from_file_path(path).map_err(|_| anyhow!("not a file path"))?;
    if open_in_editor {
        return Ok((uri, None));
    }
    let text = tokio::fs::read_to_string(path)
        .await
        .with_context(|| format!("reading {}", path.display()))?;
    let language_id = language_id(loader, path).unwrap_or_else(|| fallback_language_id.to_string());
    let document = TempDocument::open(client, hidden, uri.clone(), language_id, &text);
    Ok((uri, Some(document)))
}

/// Waits (up to `wait`) for the server to parse a temporary document, and says whether it was
/// still to be parsed.
pub async fn parsed(hidden: &HiddenDocuments, uri: &lsp::Url, wait: Duration) -> bool {
    if hidden.is_parsed(uri) {
        return false;
    }
    let _ = tokio::time::timeout(wait, hidden.parsed(uri)).await;
    true
}
