//! The keys typed while Codex reads the repository, before there is an Index to move in: kept,
//! and pressed once there is one. The keys act on the Index as it was drawn, so one goes before
//! each frame until none is left.

use std::collections::VecDeque;

use vortex_view::{
    input::KeyEvent,
    keyboard::{KeyCode, KeyModifiers},
    screen::ScreenId,
    Editor,
};

use super::{kind, Codex};
use crate::compositor;
use crate::events::BeforeFrame;
use crate::job::Jobs;

/// The keys kept, in the editor's extensions while there are any.
struct Waiting {
    screen: ScreenId,
    keys: VecDeque<KeyEvent>,
    /// They wait for a search to go to what it finds.
    going: bool,
}

impl Waiting {
    /// How many levels in the keys lead.
    fn depth(&self) -> usize {
        self.keys.iter().fold(0, |depth, key| match key.code {
            KeyCode::Enter | KeyCode::Char('l') => depth + 1,
            KeyCode::Esc | KeyCode::Char('h') => depth.saturating_sub(1),
            _ => depth,
        })
    }

    fn ends_in_a_number(&self) -> bool {
        let last = self.keys.back().map(|key| key.code);
        matches!(last, Some(KeyCode::Char('0'..='9')))
    }

    /// Whether the last keys are typed into the search.
    fn searches(&self) -> bool {
        let keys = self.keys.iter().rev();
        let mut last = keys.take_while(|key| !matches!(key.code, KeyCode::Esc | KeyCode::Enter));
        last.any(|key| matches!(key.code, KeyCode::Char('s' | '/')))
    }

    fn has_atlas_toggle(&self) -> bool {
        let toggles = self.keys.iter();
        toggles.filter(|key| key.code == KeyCode::Char('e')).count() % 2 == 1
    }
}

/// Whether keys are kept.
pub(crate) fn any(editor: &Editor) -> bool {
    editor.extensions.has::<Waiting>()
}

/// Keeps `key` for later if it needs an Index and there is none yet, or if others typed before it
/// are still kept. Returns whether it did.
pub(super) fn keep(editor: &mut Editor, screen: ScreenId, key: KeyEvent) -> bool {
    let Some(codex) = editor.screens.state::<Codex>(screen) else {
        return false;
    };
    let (shown, expanded) = (codex.takes_keys(), codex.expanded());
    let going = codex.is_searching() && !shown;
    let mut waiting = editor.extensions.remove::<Waiting>();
    waiting = waiting.filter(|waiting| waiting.screen == screen);
    if shown && waiting.is_none() {
        return false;
    }
    let plain = key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT;
    // out of an Atlas that isn't drawn yet: whatever was to be done in it, and now
    let leaves = plain && matches!(key.code, KeyCode::Char('e') | KeyCode::Esc);
    if leaves && expanded && !shown && !codex.is_searching() {
        return false;
    }
    let atlas = expanded != waiting.as_ref().is_some_and(Waiting::has_atlas_toggle);
    // (its `s` was pressed already, or is among them)
    let searches = waiting
        .as_ref()
        .is_some_and(|waiting| codex.is_searching() || waiting.searches());
    let keeps = searches
        || going && plain && key.code != KeyCode::Esc
        || plain
            && match key.code {
                // (nothing before it: the search needs no Index)
                KeyCode::Char('s' | '/') => waiting.is_some(),
                KeyCode::Enter => true,
                KeyCode::Char('j' | 'k' | 'h' | 'l' | '0'..='9') => true,
                KeyCode::Char('f' | 'b' | 'F' | 'U' | 'C' | 'O' | 'I') => true,
                KeyCode::Char('H' | 'J' | 'K' | 'L' | '+' | '=' | '-' | 't' | 'c') => atlas,
                // these need no Index: they wait only for their turn
                KeyCode::Char('e' | 'a') => waiting.is_some(),
                // back out of where the keys before it lead, or out of Codex
                KeyCode::Esc => waiting
                    .as_ref()
                    .is_some_and(|waiting| waiting.depth() > 0 || waiting.ends_in_a_number()),
                _ => false,
            };
    if keeps {
        let waiting = waiting.get_or_insert_with(|| Waiting {
            screen,
            keys: VecDeque::new(),
            going: false,
        });
        waiting.keys.push_back(key);
    } else if plain {
        match key.code {
            // out of Codex, whatever came before
            KeyCode::Char('V') | KeyCode::Esc => waiting = None,
            _ => {}
        }
    }
    if let Some(waiting) = waiting {
        editor.extensions.insert(waiting);
    }
    keeps
}

/// Before a frame: presses the first of the keys kept, once the Index was drawn.
pub(crate) fn before_frame(event: &mut BeforeFrame) {
    let editor = &mut *event.editor;
    let Some(mut waiting) = editor.extensions.remove::<Waiting>() else {
        return;
    };
    // Codex went, or isn't where keys go any more: so do they
    let focused = editor.tree.focused_screen() == Some(waiting.screen);
    let codex = editor.screens.state::<Codex>(waiting.screen);
    let Some(codex) = codex.filter(|_| focused) else {
        return;
    };
    if !codex.takes_keys() {
        waiting.going = codex.is_searching();
        editor.extensions.insert(waiting);
        return;
    }
    // the search found nothing: they were meant for where it leads, not for its text
    if std::mem::take(&mut waiting.going) && codex.is_searching() {
        return;
    }
    let Some(key) = waiting.keys.pop_front() else {
        return;
    };
    let screen = waiting.screen;
    if !waiting.keys.is_empty() {
        editor.extensions.insert(waiting);
        vortex_event::request_redraw();
    }
    let mut jobs = Jobs::new();
    let mut cx = compositor::Context {
        editor,
        scroll: None,
        jobs: &mut jobs,
    };
    if let Some(compositor::EventResult::Consumed(Some(callback))) =
        kind::press(&mut cx, screen, key)
    {
        callback(event.compositor, &mut cx);
    }
}
