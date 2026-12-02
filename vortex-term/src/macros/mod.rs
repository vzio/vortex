//! Macros you keep (this fork): the literal register, playback one step at a time, and saved
//! macros in `space a`.
//!
//! - [`literal`]: a paste from the literal register (`=`) while recording becomes the text it
//!   pasted, so the macro inserts what was yanked when it was recorded.
//! - [`play`]: a macro plays one step at a time at `macro-speed`, drawn; `Esc` stops it, other
//!   keys wait; the whole macro is one undo step.
//! - [`saved`]: `:save-macro` and `:delete-macro`, and the TOML files they write.
//! - [`actions`]: the saved macros of the file's language in `space a`.
//!
//! The steps themselves (keys and literal insertions, as text) are `vortex_view::key_macro`.

pub mod actions;
pub mod literal;
pub mod play;
pub mod saved;
