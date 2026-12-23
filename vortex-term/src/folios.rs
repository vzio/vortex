//! Folio documents (see docs/guide/codex/folio-documents.md): Folios you keep, as Markdown files in
//! the repository's `.vortex/folios/`, mixing your text, live `file:lines` snippets and Folio
//! diagrams, pinned to the commit they describe.
//!
//! - [`mod@doc`]: what Codex adds to Markdown in such a file: the pin, snippets, references, diagram
//!   blocks (the block's own format is `vortex_codex_layout::block`).
//! - [`pin`]: the pin, the snippets read at it and their lines mapped to today.
//! - [`diagram`]: a diagram block and the Folio it draws, compared with today's facts; what the
//!   Folio window does, written back.
//! - [`show`]: what render mode draws for them.
//! - [`export`]: plain Markdown, the diagrams as Mermaid.
//! - [`scan`]: the documents of a repository, read for Codex's Index.
//! - [`commands`]: `:folio-save`, `:folio-open`, `:folio-new`, `:folio-export`, `:folio-load`, and
//!   the pin set on `:w`.
//! - [`repin`]: `:folio-repin`, and the facts it waits for.
//!
//! Nothing here runs until a Folio document is opened, rendered or listed, and nothing is written
//! but a document on its save and an export on `:folio-export`.

pub mod commands;
pub mod diagram;
pub mod doc;
pub mod export;
pub mod pin;
pub mod repin;
pub mod runs;
pub mod scan;
pub mod show;

use std::path::{Path, PathBuf};

use vortex_view::events::DocumentPathDidChange;
use vortex_view::Document;

/// Where a repository keeps its Folio documents, from its root.
pub const DIR: &str = ".vortex/folios";

/// A document has another file now: what Folio documents have (the marks and the wrapping of their
/// blocks, their runs, their place in Codex) follows it.
pub(crate) fn path_changed(event: &mut DocumentPathDidChange) {
    let Some(doc) = event.editor.document(event.doc) else {
        return;
    };
    let was = event.old_path.as_deref().is_some_and(is_folio);
    if !was && !is_folio_doc(doc) {
        return;
    }
    let path = doc.path().map(Path::to_path_buf);
    crate::codex::session::folio_docs_changed(event.editor);
    if let Some(path) = path {
        crate::codex::folio::document_moved(event.editor, event.doc, &path);
    }
    runs::path_changed(event);
}

/// Whether `path` is a Folio document: a Markdown file under a `.vortex/folios/` folder. Codex's
/// additions (diagram blocks, snippets, references) are recognised there only; elsewhere a
/// ```` ```codex ```` block is just a code block.
pub fn is_folio(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "md")
        && !scan::is_export(path)
        && pin::root_of(path).is_some()
}

/// Whether `doc` is a Folio document.
pub fn is_folio_doc(doc: &Document) -> bool {
    doc.path().is_some_and(is_folio)
}

/// The folder of a repository's Folio documents.
pub fn dir(root: &Path) -> PathBuf {
    root.join(DIR)
}

/// A document's name: its path under the folder, without `.md` (`auth-flow`, `deep/notes`).
pub fn name_of(path: &Path) -> String {
    let root = pin::root_of(path);
    let relative = root
        .as_ref()
        .and_then(|root| path.strip_prefix(dir(root)).ok())
        .unwrap_or(path);
    relative
        .with_extension("")
        .to_string_lossy()
        .replace('\\', "/")
}
