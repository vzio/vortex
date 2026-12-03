//! Vortex's own actions in `space a` (this fork), merged into the same menu as the language
//! servers' code actions, and offered with no language server at all.
//!
//! A feature offers actions with a [`Provider`]: a function of the editor that returns the
//! actions that apply where the cursors are, each built with [`Action::new`] and labelled with
//! [`Action::with_source`] (the menu shows the source next to the title, where a server's action
//! shows the server's name). Adding a feature's actions is one more line in [`PROVIDERS`].
//!
//! Providers run only when `space a` opens, on the main thread before the menu appears, so they
//! must be quick: decide from what is in memory, or read a few small files (the saved macros
//! read two), and never use the network. A provider may report an error (a broken file) with
//! `set_error`, and still return the actions it has.

use vortex_view::{action::Action, Editor};

/// What offers built-in actions: the actions that apply to the focused view, in menu order.
pub type Provider = fn(&mut Editor) -> Vec<Action>;

/// Every provider, in menu order.
const PROVIDERS: &[Provider] = &[
    crate::markdown_writing::actions::actions,
    crate::macros::actions::actions,
];

/// The source the menu shows for the editor's own editing actions.
pub const SOURCE: &str = "built-in";

/// The priority of built-in actions: offered only where they apply, they rank with a language
/// server's quick fixes, and are listed before them (`lsp_code_action_priority`).
pub const PRIORITY: u8 = 28;

/// The built-in actions that apply to the focused view.
pub fn actions(editor: &mut Editor) -> Vec<Action> {
    PROVIDERS
        .iter()
        .flat_map(|provider| provider(editor))
        .collect()
}
