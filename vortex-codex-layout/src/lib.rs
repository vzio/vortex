//! Codex's map: a graph of a repository in, character cells out.
//!
//! Pure and deterministic: no editor, no I/O, no clock; the same graph and the same view always
//! give the same cells. `vortex-codex` gathers the graph (from the code and the language
//! servers), `vortex-term` puts the cells on a screen.
//!
//! - [`graph`]: the input, a tree (repository, folders, files, types, members, dependencies) and
//!   weighted edges (imports, calls, references, implements, changes with, definitions).
//! - [`commits`]: the commit graph of the Archive, a row per commit and the lines of its branches.
//! - [`cycles`]: the import cycles between files.
//! - [`index`]: the Index, the rows of what is below a folder, a file or a symbol, by weight.
//! - [`standing`]: how much each node weighs, and what stands aside.
//! - [`map`]: the Atlas, and the map of the Archive: a card per folder, file and symbol, at places
//!   that never move.
//! - [`facts`]: the links of each node, counted, and its info line.
//! - [`text`]: how things are named, counted and cut.
//! - [`block`]: a Folio diagram as text, the body of a ```` ```codex ```` block in a Folio
//!   document.
//! - [`folio`]: a Folio, the items chosen and only the relations among them, laid out by
//!   their direction and drawn with orthogonal lines.

pub mod block;
pub mod commits;
pub mod cycles;
pub mod facts;
pub mod folio;
pub mod graph;
pub mod index;
pub mod map;
pub mod rect;
pub mod sections;
pub mod standing;
pub mod text;

pub use facts::{describe, Facts};
pub use graph::{Edge, EdgeKind, Graph, Kind, Node, NodeId, Offered, SymbolKind, Unasked};
pub use map::cards::{Card, Form, Placement, Public, World};
pub use map::layout::{has_place, layout, layout_while, shape, Layout, Point};
pub use map::navigate::{nearest, next_group};
pub use map::render::{render, Canvas, Cell, Class, Drawing, View};
pub use map::zoom::{Camera, Weights};
pub use rect::{Direction, Rect};
