//! The map of the Archive: the folders and files of a repository, each a card at a place of its own.
//! It shows what is in what, and nothing else.
//!
//! - [`mod@layout`]: one fixed point per node, children on a spiral around their parent, from the
//!   hierarchy alone.
//! - [`zoom`]: the camera (a center and a scale over the fixed world) and the weights.
//! - [`glide`]: a path of cameras from one to another.
//! - [`cards`]: forms by weight (box, block, blip) and what each card says.
//! - [`mod@render`]: tree lines and cards, drawn into cells.
//! - [`navigate`]: the cursor's moves between cards.

pub mod cards;
pub mod glide;
pub mod layout;
pub mod navigate;
pub mod render;
pub mod zoom;
