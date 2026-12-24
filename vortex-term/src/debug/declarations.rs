//! The declarations of a name in a function, as the language server says: which place of the name
//! belongs to which one, and what each place does with it.
//!
//! Every place where the name stands is asked for with `textDocument/documentHighlight` and
//! `textDocument/definition`, until each belongs to a declaration: one pair of requests when the
//! name isn't shadowed, and one more for each other declaration.

use std::ops::Range;

use futures_util::future::OptionFuture;
use vortex_core::syntax::config::LanguageServerFeature;
use vortex_event::{cancelable_future, TaskHandle};
use vortex_lsp::{lsp, util, OffsetEncoding};
use vortex_view::{Document, DocumentId, Editor};

use super::names;
use crate::job;

/// Declarations of one name looked at in a function, at most.
const MAX: usize = 8;

/// What a place in the code does with the variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Declared,
    Written,
    Read,
    /// The server doesn't say which.
    Used,
}

/// One declaration of the name, and its places.
#[derive(Debug, Clone, Default)]
pub struct Declaration {
    /// The declaration's place in the file, once it is known.
    pub at: Option<usize>,
    /// Its 0-based line.
    pub line: Option<usize>,
    /// It is in another file.
    pub elsewhere: bool,
    pub places: Vec<(Range<usize>, Kind)>,
}

type Done = Box<dyn FnOnce(&mut Editor, Vec<Declaration>) + Send>;

/// What is asked, and what the server said so far.
struct Asking {
    doc: DocumentId,
    version: i32,
    found: Vec<Declaration>,
    /// The places that belong to no declaration yet.
    left: Vec<usize>,
    done: Done,
}

/// Finds the declarations of `name` in the function around `line`, the one of the place at or
/// before `near` first, and gives them to `done`: none without a server that can tell. Dropped
/// when `handle` is cancelled, or the document changes.
pub fn find(
    editor: &mut Editor,
    doc: DocumentId,
    name: &str,
    line: usize,
    near: usize,
    handle: TaskHandle,
    done: impl FnOnce(&mut Editor, Vec<Declaration>) + Send + 'static,
) {
    let Some(document) = editor.document(doc) else {
        return;
    };
    let lines = names::function_around(document, line).unwrap_or(0..document.text().len_lines());
    let (mut left, after): (Vec<_>, Vec<_>) = names::occurrences(document, name, lines)
        .into_iter()
        .partition(|at| *at <= near);
    left.reverse();
    left.extend(after);
    let asking = Asking {
        doc,
        version: document.version(),
        found: Vec::new(),
        left,
        done: Box::new(done),
    };
    ask(editor, asking, handle);
}

fn ask(editor: &mut Editor, mut asking: Asking, handle: TaskHandle) {
    let Some(doc) = editor
        .document(asking.doc)
        .filter(|doc| doc.version() == asking.version)
    else {
        return;
    };
    let server = doc
        .language_servers_with_feature(LanguageServerFeature::DocumentHighlight)
        .next();
    let at = asking.left.first().copied();
    let (Some(at), Some(server), true) = (at, server, asking.found.len() < MAX) else {
        (asking.done)(editor, asking.found);
        return;
    };
    let encoding = server.offset_encoding();
    let position = util::pos_to_lsp_pos(doc.text(), at, encoding);
    let highlights = server.text_document_document_highlight(doc.identifier(), position, None);
    let highlights = OptionFuture::from(highlights);
    let definition = OptionFuture::from(server.goto_definition(doc.identifier(), position, None));
    tokio::spawn(async move {
        let answers = async { tokio::join!(highlights, definition) };
        let Some((highlights, definition)) = cancelable_future(answers, &handle).await else {
            return;
        };
        let highlights = highlights.and_then(Result::ok).flatten();
        let definition = definition.and_then(Result::ok).flatten();
        job::dispatch(move |editor, _| {
            let Some(doc) = editor.document(asking.doc) else {
                return;
            };
            if handle.is_canceled() || doc.version() != asking.version {
                return;
            }
            let found = declaration(doc, encoding, highlights, definition);
            asking
                .left
                .retain(|place| *place != at && !found.holds(*place));
            if !found.places.is_empty() {
                asking.found.push(found);
            }
            ask(editor, asking, handle);
        })
        .await;
    });
}

impl Declaration {
    /// Whether the place at `at` is one of its places.
    pub fn holds(&self, at: usize) -> bool {
        self.places.iter().any(|(range, _)| range.contains(&at))
    }
}

/// What the server said about the name at `at`.
fn declaration(
    doc: &Document,
    encoding: OffsetEncoding,
    highlights: Option<Vec<lsp::DocumentHighlight>>,
    definition: Option<lsp::GotoDefinitionResponse>,
) -> Declaration {
    let text = doc.text();
    let mut places: Vec<(Range<usize>, Kind)> = highlights
        .into_iter()
        .flatten()
        .filter_map(|highlight| {
            let range = util::lsp_range_to_range(text, highlight.range, encoding)?;
            let kind = match highlight.kind {
                Some(lsp::DocumentHighlightKind::WRITE) => Kind::Written,
                Some(lsp::DocumentHighlightKind::READ) => Kind::Read,
                _ => Kind::Used,
            };
            Some((range.from()..range.to(), kind))
        })
        .collect();
    places.sort_by_key(|(range, _)| (range.start, range.end));
    places.dedup_by(|(later, _), (range, _)| later.start < range.end);

    let place = match definition {
        Some(lsp::GotoDefinitionResponse::Scalar(place)) => Some((place.uri, place.range)),
        Some(lsp::GotoDefinitionResponse::Array(places)) => places
            .into_iter()
            .next()
            .map(|place| (place.uri, place.range)),
        Some(lsp::GotoDefinitionResponse::Link(links)) => links
            .into_iter()
            .next()
            .map(|link| (link.target_uri, link.target_selection_range)),
        None => None,
    };
    let mut elsewhere = false;
    let here = place
        .filter(|(uri, _)| {
            let here = uri.to_file_path().ok().as_deref() == doc.path();
            elsewhere = !here;
            here
        })
        .and_then(|(_, range)| util::lsp_range_to_range(text, range, encoding));
    let mut declared = None;
    if let Some(range) = here {
        // a server may give the whole declaration: the name in it is the first place it holds
        let inside = |(place, _): &&mut (Range<usize>, Kind)| {
            place.start >= range.from() && place.start < range.to().max(range.from() + 1)
        };
        let any = !places.is_empty();
        match places.iter_mut().find(inside) {
            Some(place) => {
                place.1 = Kind::Declared;
                declared = Some(place.0.start);
            }
            // (nothing at all, without highlights)
            None => declared = any.then(|| range.from()),
        }
    }
    Declaration {
        at: declared,
        line: declared.map(|at| text.char_to_line(at)),
        elsewhere,
        places,
    }
}

/// Where each declaration is, with the lines it holds for.
pub type Scopes = Vec<(usize, Range<usize>)>;

/// The declarations whose place is known, each with the lines it holds for: its block, or with
/// `function` the whole function.
pub fn scopes(doc: &Document, found: &[Declaration], function: bool) -> Scopes {
    found
        .iter()
        .filter_map(|declaration| {
            let at = declaration.at?;
            Some((at, names::scope_of(doc, at, function)))
        })
        .collect()
}

/// The index in `found` of the declaration the name means on `line`, and the scopes that say so.
/// `None` when that isn't known.
pub fn meant(doc: &Document, found: &[Declaration], line: usize) -> Option<(usize, Scopes)> {
    if found.len() == 1 {
        return Some((0, scopes(doc, found, false)));
    }
    if found.iter().any(|declaration| declaration.at.is_none()) {
        return None;
    }
    // a language without blocks declares for the whole function
    [false, true].into_iter().find_map(|function| {
        let scopes = scopes(doc, found, function);
        Some((seen_from(&scopes, line)?, scopes))
    })
}

/// The index of the declaration seen from `line`, of the ones at `at`, each with its scope: the
/// last one before the line whose block the line is in, else the first one after it.
pub fn seen_from(declared: &[(usize, Range<usize>)], line: usize) -> Option<usize> {
    let holds = |(_, scope): &(usize, Range<usize>)| scope.contains(&line);
    let before = declared
        .iter()
        .enumerate()
        .filter(|(_, declaration)| holds(declaration) && declaration.1.start < line)
        .max_by_key(|(_, (at, _))| *at);
    let on = declared
        .iter()
        .enumerate()
        .filter(|(_, declaration)| holds(declaration) && declaration.1.start == line)
        .min_by_key(|(_, (at, _))| *at);
    before.or(on).map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::seen_from;

    #[test]
    fn the_nearest_declaration_whose_block_holds_the_line_is_seen() {
        // x on line 1 for 1..20, shadowed on 5 for 5..10, and again on 12 for 12..20
        let declared = [(10, 1..20), (50, 5..10), (120, 12..20)];
        assert_eq!(seen_from(&declared, 3), Some(0));
        assert_eq!(seen_from(&declared, 7), Some(1));
        assert_eq!(seen_from(&declared, 11), Some(0));
        assert_eq!(seen_from(&declared, 15), Some(2));
        // on its own line, the one before is still the one seen
        assert_eq!(seen_from(&declared, 5), Some(0));
        assert_eq!(seen_from(&declared, 1), Some(0));
        assert_eq!(seen_from(&declared, 30), None);
    }
}
