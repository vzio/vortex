//! What tree-sitter says of a file, from its `tags.scm` query (data, never per-language code):
//!
//! - **definitions**, nested by their ranges: the file's skeleton before (or without) its
//!   document symbols;
//! - **`@import`**: the names a file imports, where a language server's go-to-definition tells
//!   which file (or package) they come from;
//! - **`@reference.call`**: call sites, to count the calls a call hierarchy didn't resolve.

use std::path::Path;

use vortex_core::syntax::{Loader, QueryMatchIterEvent};
use vortex_core::{Rope, Syntax};
use vortex_lsp::{util::pos_to_lsp_pos, OffsetEncoding};

use crate::model::{Span, Symbol};

/// A place tree-sitter found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    /// Where to ask a server about it (inside quotes, for an imported path).
    pub at: (u32, u32),
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sites {
    pub definitions: Vec<Symbol>,
    pub imports: Vec<Site>,
    pub calls: Vec<Site>,
}

struct Definition {
    name: String,
    kind: String,
    range: std::ops::Range<u32>,
    span: Span,
    name_at: (u32, u32),
}

/// The sites of `text`, the file at `path`; `None` when its language has no tags query.
pub fn sites(loader: &Loader, path: &Path, text: &Rope, encoding: OffsetEncoding) -> Option<Sites> {
    let language = loader.language_for_filename(path)?;
    loader.tag_query(language)?;
    let syntax = Syntax::new(text.slice(..), language, loader).ok()?;
    let position = |byte: u32| {
        let char = text.byte_to_char(byte as usize);
        let pos = pos_to_lsp_pos(text, char, encoding);
        (pos.line, pos.character)
    };
    let mut sites = Sites::default();
    let mut definitions = Vec::new();
    let mut matches = syntax.tags(text.slice(..), loader, ..);
    while let Some(event) = matches.next() {
        let QueryMatchIterEvent::Match(found) = event else {
            continue;
        };
        let Some(query) = loader.tag_query(matches.current_language()) else {
            continue;
        };
        let query = &query.query;
        let name_capture = query.get_capture("name");
        let mut definition = None;
        let mut call = None;
        let mut name = None;
        for node in found.nodes.iter() {
            let capture = query.capture_name(node.capture);
            let range = node.node.byte_range();
            if let Some(kind) = capture.strip_prefix("definition.") {
                definition = Some((kind.to_string(), range));
            } else if capture == "reference.call" {
                call = Some(range);
            } else if capture == "import" {
                let start = text.byte_to_char(range.start as usize);
                let end = text.byte_to_char(range.end as usize);
                let written = text.slice(start..end).to_string();
                // a quoted path: ask inside the quotes
                let inside = written.starts_with(['"', '\'', '<', '`']) as u32;
                let at = position(range.start + inside);
                sites.imports.push(Site {
                    at,
                    text: written.trim_matches(['"', '\'', '<', '>', '`']).to_string(),
                });
            } else if Some(node.capture) == name_capture {
                name = Some(range);
            }
        }
        let slice = |range: &std::ops::Range<u32>| {
            let start = text.byte_to_char(range.start as usize);
            let end = text.byte_to_char(range.end as usize);
            text.slice(start..end).to_string()
        };
        if let Some(range) = call {
            let at = name.clone().unwrap_or(range);
            sites.calls.push(Site {
                at: position(at.start),
                text: slice(&at),
            });
        } else if let Some((kind, range)) = definition {
            let name_range = name.unwrap_or_else(|| range.clone());
            definitions.push(Definition {
                name: slice(&name_range),
                kind,
                span: Span {
                    start: position(range.start),
                    end: position(range.end),
                },
                name_at: position(name_range.start),
                range,
            });
        }
    }
    definitions.sort_by_key(|definition| {
        (
            definition.range.start,
            std::cmp::Reverse(definition.range.end),
        )
    });
    definitions.dedup_by(|later, earlier| later.range == earlier.range);
    let mut definitions = definitions.into_iter().peekable();
    sites.definitions = nest(&mut definitions, None);
    sites.imports.dedup();
    Some(sites)
}

fn nest(
    definitions: &mut std::iter::Peekable<impl Iterator<Item = Definition>>,
    parent: Option<&std::ops::Range<u32>>,
) -> Vec<Symbol> {
    let mut symbols = Vec::new();
    while let Some(definition) =
        definitions.next_if(|next| parent.is_none_or(|parent| next.range.end <= parent.end))
    {
        let children = nest(definitions, Some(&definition.range));
        let callable = matches!(definition.kind.as_str(), "function" | "method" | "macro");
        symbols.push(Symbol {
            name: definition.name,
            container: !callable && !children.is_empty(),
            callable,
            span: definition.span,
            name_at: definition.name_at,
            detail: None,
            children,
        });
    }
    symbols
}
