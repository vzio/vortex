//! The terminals (fork feature): shells in windows of the tree, each a screen (see
//! `vortex_view::screen`). The mod (`C-space`) shows and hides the scratch terminal, the window
//! menu opens more, `:sh` runs a command in the scratch one, and a `vx` in a terminal opens files
//! in this editor. A terminal's window has two modes ([`modes`]): insert types in the shell, and
//! normal walks its lines with the normal keymap. The shell itself is `vortex-terminal`'s; this
//! module draws it, routes keys and the mouse to it, and starts and stops it.

pub mod edit;
pub mod input;
mod line;
pub mod modes;
mod mouse;
pub mod phosphor;
mod render;
pub mod screen;
pub mod shim;
pub mod window;

pub use modes::{focused, viewing};
pub use mouse::handle_mouse;
pub use render::{cursor, render, render_lines};
