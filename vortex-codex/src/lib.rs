//! Codex's data: what a repository's map shows, gathered from its code and its language servers,
//! never guessed.
//!
//! - [`archive`]: the past of the repository, its commits and the files there were at each.
//! - [`available`]: what a package offers from outside, asked level by level.
//! - [`coupling`]: change coupling, the files that change in the same commits, counted from
//!   the history.
//! - [`documents`]: the temporary documents opened on a language server for the map, never
//!   written to disk.
//! - [`life`]: the life of a type or a field: where it is made, who keeps it, what changes it.
//! - [`named`]: the calls of a name, whatever a server says of them, to compare with its answer.
//! - [`recent`]: what changes often and when each file last changed, from the same walk.
//! - [`rules`]: which files and folders stand aside by their paths, from the settings.
//! - [`scan`]: the repository at once, folders and files with their lines of code.
//! - [`source`]: a file read to be shown: its comments, where each definition begins and ends.
//! - [`steps`]: what a function does, step by step, and what must hold to arrive at a place in it.
//! - [`syntax`]: a file's definitions, imports and call sites, from its `tags.scm` query.
//! - [`lsp`]: what the language servers are asked (document symbols, definitions of imports,
//!   call hierarchy, implementations, type definitions, references, hovers), by capability.
//! - [`model`]: the nodes and edges, streamed in, invalidated per file, turned into the map's
//!   [`vortex_codex_layout::Graph`].
//! - [`words`]: what files, folders and definitions say of themselves, in their own words.
//!
//! Nothing here runs until Codex opens: the editor links it, never calls it on its own.

pub mod archive;
pub mod available;
pub mod coupling;
pub mod documents;
pub mod life;
pub mod lsp;
pub mod model;
pub mod named;
pub mod recent;
pub mod rules;
pub mod scan;
pub mod search;
pub mod source;
pub mod steps;
pub mod syntax;
pub mod words;
