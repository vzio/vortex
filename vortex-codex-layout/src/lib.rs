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
//! - [`mod@layout`]: an Atlas: one fixed point per node, children on a spiral around their
//!   parent, from the hierarchy alone.
//! - [`zoom`]: the camera (a center and a scale over the fixed world) and the weights.
//! - [`glide`]: a path of cameras from one to another, for the animated Atlas.
//! - [`cards`]: forms by weight (box, block, blip) and what each card says.
//! - [`mod@render`]: the whole repository drawn into cells (the Atlas, the expanded
//!   view): tree lines and cards, belonging only. No import or call lines: connections belong
//!   to the Folio.
//! - [`index`]: the Index, the rows of what is below a folder, a file or a symbol, by weight.
//! - [`standing`]: how much each node weighs, and what stands aside.
//! - [`navigate`]: the cursor's moves between cards, and the info line.
//! - [`block`]: a Folio diagram as text, the body of a ```` ```codex ```` block in a Folio
//!   document.
//! - [`folio`]: a Folio, the items chosen and only the relations among them, laid out by
//!   their direction and drawn with orthogonal lines.

pub mod block;
pub mod commits;
pub mod cycles;
pub mod folio;
pub mod graph;
pub mod index;
pub mod map;
pub mod sections;
pub mod standing;

pub use graph::{Edge, EdgeKind, Graph, Kind, Node, NodeId, Offered, SymbolKind, Unasked};
pub use map::cards::{Card, Facts, Form, Placement};
pub use map::layout::{layout, Layout, Point, Rect};
pub use map::navigate::{describe, nearest, next_group, Direction};
pub use map::render::{render, render_with, Canvas, Cell, Class, Drawing, View};
pub use map::zoom::{Camera, Weights};
pub use map::{cards, glide, layout, navigate, render, zoom};
