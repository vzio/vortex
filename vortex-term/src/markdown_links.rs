//! Markdown links (this fork, see FORK.md, "Markdown links"): built in, as Markdown is in every
//! repository and needs no language server.
//!
//! - [`parse`]: the links and headings of a text (pulldown-cmark: links in code don't count).
//! - [`resolve`]: the one resolver, from a link to its file and heading.
//! - [`goto`]: `gd` on a link, `Enter` in the render mode.
//! - [`complete`]: the completion of note names, paths and headings.
//! - [`check`]: broken links as diagnostics of the open Markdown buffers.
//! - [`scan`]: the backlinks picker and the broken links `space D` lists, a fresh scan of the
//!   work tree each time.
//!
//! Stateless: nothing is saved. The names of a work tree's files are kept in memory once listed
//! (for wiki links); nothing is listed or scanned for a buffer that isn't Markdown, and the files'
//! contents are read only by the pickers. No network: web links are yanked, never opened or
//! checked.

pub mod check;
pub mod complete;
pub mod goto;
pub mod parse;
pub mod resolve;
pub mod scan;
