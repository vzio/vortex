//! Codex's map (this fork): a graph of a repository in, character cells out.
//!
//! Pure and deterministic: no editor, no I/O, no clock; the same graph and the same screen size
//! always give the same cells. `vortex-codex` gathers the graph (from the code and the language
//! servers), `vortex-term` puts the cells on a screen.
//!
//! - [`graph`]: the input, a tree (repository, folders, files, types, members, dependencies) and
//!   weighted edges (imports, calls, references, implements).
//! - [`layout`]: one fixed world position for every node, from paths and sizes only.
//! - [`zoom`]: the levels, each a fixed scale and a filter by weight.
//! - [`render`]: a level drawn into cells: boxes, names, routed edges.

pub mod graph;
pub mod layout;
pub mod render;
pub mod zoom;

pub use graph::{Edge, EdgeKind, Graph, Kind, Node, NodeId};
pub use layout::{layout, Layout, Rect};
pub use render::{render, Canvas, Cell, Class, Drawing, Options, Summary};
pub use zoom::Level;
