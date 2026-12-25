//! The syntax trees of large texts, which take longer to make than a frame: they are made in the
//! background once the text is on screen, which is drawn without them until then
//! ([`vortex_view::Document::is_unparsed`]). A text edited meanwhile is parsed again.

use std::time::Duration;

use vortex_core::Syntax;
use vortex_view::{Document, DocumentId, Editor};

use crate::events::BeforeFrame;
use crate::job;

/// How large a text is parsed at all, in bytes: a syntax tree takes many times the memory of its
/// text.
const LARGEST: usize = 32 * 1024 * 1024;

/// How long a parser may take.
const TIMEOUT: Duration = Duration::from_secs(20);

fn shown_unparsed(editor: &Editor) -> impl Iterator<Item = DocumentId> + '_ {
    let ids = editor.tree.views().map(|(view, _)| view.doc);
    ids.filter(|id| editor.document(*id).is_some_and(Document::is_unparsed))
}

/// Whether a text on screen has no syntax tree yet.
pub fn any(editor: &Editor) -> bool {
    shown_unparsed(editor).next().is_some()
}

pub fn before_frame(event: &mut BeforeFrame) {
    let docs: Vec<DocumentId> = shown_unparsed(event.editor).collect();
    for id in docs {
        start(event.editor, id);
    }
}

fn start(editor: &mut Editor, id: DocumentId) {
    let loader = editor.syn_loader.load_full();
    let Some(doc) = editor.document_mut(id) else {
        return;
    };
    doc.set_unparsed(false);
    let Some(language) = doc.language_config().map(|config| config.language()) else {
        return;
    };
    let has_long_lines = doc.has_long_lines();
    let text = doc.text().clone();
    let version = doc.version();
    if has_long_lines {
        return without_highlighting(editor, id, "has lines too long to highlight");
    }
    if text.len_bytes() > LARGEST {
        return without_highlighting(editor, id, TOO_LARGE);
    }
    tokio::task::spawn_blocking(move || {
        let syntax = Syntax::new_within(TIMEOUT, text.slice(..), language, &loader);
        job::dispatch_blocking(move |editor, _| {
            let Some(doc) = editor.document_mut(id) else {
                return;
            };
            if doc.language_config().map(|config| config.language()) != Some(language) {
                return;
            }
            match syntax {
                Ok(syntax) if doc.version() == version => doc.syntax = Some(syntax),
                Ok(_) => doc.set_unparsed(true),
                Err(vortex_core::syntax::HighlighterError::Timeout) => {
                    without_highlighting(editor, id, TOO_LARGE)
                }
                Err(err) => log::warn!("no syntax for '{}': {err}", doc.display_name()),
            }
            vortex_event::request_redraw();
        });
    });
}

const TOO_LARGE: &str = "is too large to highlight";

fn without_highlighting(editor: &mut Editor, id: DocumentId, why: &str) {
    if let Some(doc) = editor.document(id) {
        let message = format!("{} {why}", doc.display_name());
        editor.set_warning(message);
    }
}
