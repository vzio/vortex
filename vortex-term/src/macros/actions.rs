//! The saved macros in `space a` (this fork): `macro - <name>` plays it at `macro-speed`, and
//! `macro - <name> (watch)` at the speed of `:macro-watch`, even while `macro-speed` is `0`.
//!
//! The macros of the file's language come first, then those for every language; the macros of
//! other languages never show. They're read from their files each time `space a` opens (two
//! small files), and a broken file is an error naming the file and the line.

use vortex_view::{action::Action, Editor};

use super::{play, saved};

/// The source the menu shows next to a saved macro.
pub const SOURCE: &str = "macro";

/// Saved macros are listed after the actions that apply where the cursors are.
pub const PRIORITY: u8 = 0;

/// The saved macros of the focused file's language, and those for every language (the provider
/// of `builtin_actions`).
pub fn actions(editor: &mut Editor) -> Vec<Action> {
    let language = saved::current_language(editor);
    let macros = match saved::offered(editor, &language) {
        Ok(macros) => macros,
        Err(err) => {
            editor.set_error(format!("{err}"));
            return Vec::new();
        }
    };
    let mut actions = Vec::with_capacity(macros.len() * 2);
    for (_, saved) in macros {
        for watch in [false, true] {
            let title = if watch {
                format!("macro - {} (watch)", saved.name)
            } else {
                format!("macro - {}", saved.name)
            };
            let name = saved.name.clone();
            let steps = saved.steps.clone();
            actions.push(
                Action::new(title, PRIORITY, move |editor| {
                    let speed = watch.then(|| play::watch_speed(editor));
                    // the event loop plays it from its first step, at once
                    play::begin(editor, play::SAVED, name.clone(), &steps, 1, speed);
                })
                .with_source(SOURCE),
            );
        }
    }
    actions
}
