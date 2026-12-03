//! Codex's data (this fork): what a repository's map shows, gathered from its code and its
//! language servers, never guessed.
//!
//! - [`scan`]: the repository at once, folders and files with their lines of code.
//! - [`syntax`]: a file's definitions, imports and call sites, from its `tags.scm` query.
//! - [`lsp`]: what the language servers are asked (document symbols, definitions of imports,
//!   call hierarchy, references, type hierarchy), by capability.
//! - [`model`]: the nodes and edges, streamed in, invalidated per file, turned into the map's
//!   [`vortex_codex_layout::Graph`].
//!
//! Nothing here runs until Codex opens: the editor links it, never calls it on its own.

pub mod lsp;
pub mod model;
pub mod scan;
pub mod syntax;
