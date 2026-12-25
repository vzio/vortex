//! The keys of the Folio's window, and its `?` help.

use crate::codex::session;
use crate::ui::keyhelp::KeyHelp;
use vortex_codex::model::{NodeId, NodeKind};
use vortex_codex_layout::folio as layout;
use vortex_codex_layout::Direction;
use vortex_view::input::KeyEvent;
use vortex_view::keyboard::{KeyCode, KeyModifiers};
use vortex_view::Editor;

use super::{clear, remove_cursor, restore, send_story, unbind, FolioScreen, KeyResult, Story};

impl FolioScreen {
    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut crate::commands::Context) -> KeyResult {
        let shift_only = key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT;
        if !shift_only {
            return KeyResult::Ignored;
        }
        let direction = match key.code {
            KeyCode::Char('h') => Some(Direction::Left),
            KeyCode::Char('j') => Some(Direction::Down),
            KeyCode::Char('k') => Some(Direction::Up),
            KeyCode::Char('l') => Some(Direction::Right),
            _ => None,
        };
        if let Some(direction) = direction {
            let page = self.page.as_ref().map(|(_, page)| page);
            session::with(cx.editor, |session| {
                let state = session.folio.as_mut()?;
                let from = state.cursor_index()?;
                let to = layout::nearest(page?, from, direction)?;
                state.cursor = Some(state.folio.items.get(to)?.path.clone());
                Some(())
            });
            return KeyResult::Consumed;
        }
        match key.code {
            KeyCode::Esc => KeyResult::Close,
            KeyCode::Char('?') => {
                cx.callback.push(help().push());
                KeyResult::Consumed
            }
            KeyCode::Enter => self.open_item(cx.editor),
            KeyCode::Char('i') => match self.cursor_node(cx.editor) {
                Some(node) => KeyResult::Index(node),
                None => KeyResult::Consumed,
            },
            KeyCode::Char('d') => {
                remove_cursor(cx.editor);
                KeyResult::Consumed
            }
            KeyCode::Char('D') => {
                clear(cx.editor);
                KeyResult::Consumed
            }
            KeyCode::Char('x') => {
                if let Err(error) = unbind(cx.editor) {
                    cx.editor.set_error(error.to_string());
                }
                KeyResult::Consumed
            }
            KeyCode::Char('u') => {
                if let Err(error) = restore(cx.editor) {
                    cx.editor.set_error(error.to_string());
                }
                KeyResult::Consumed
            }
            KeyCode::Char(c @ ('U' | 'C' | 'O' | 'I')) => {
                let story = story_of_key(c).expect("a story key");
                if let Some(node) = self.cursor_node(cx.editor) {
                    if let Err(error) = send_story(cx.editor, node, story) {
                        cx.editor.set_error(error.to_string());
                    }
                }
                KeyResult::Consumed
            }
            _ => KeyResult::Ignored,
        }
    }

    /// The model's node of the card under the cursor.
    pub(super) fn cursor_node(&self, editor: &Editor) -> Option<NodeId> {
        session::with(editor, |session| {
            let (state, map) = (session.folio.as_ref()?, session.map.as_ref()?);
            let item = state.folio.items.get(state.cursor_index()?)?;
            let id = map.graph.find(&item.path)?;
            map.to_model.get(&id).copied()
        })
        .flatten()
    }

    /// `Enter`: the card's file in the editor, at its line (a part of a package: its
    /// definition).
    fn open_item(&self, editor: &mut Editor) -> KeyResult {
        let Some(node) = self.cursor_node(editor) else {
            return KeyResult::Consumed;
        };
        let place = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let item = model.node(node);
            match item.kind {
                NodeKind::Dependency => None,
                _ if model.file_of(node).is_none() => {
                    let place = model.part_place(node)?;
                    Some((
                        place.definition.path.clone(),
                        Some(place.definition.at.0 as usize),
                    ))
                }
                _ => Some((
                    model.root.join(model.path(node)),
                    item.span.map(|span| span.start.0 as usize),
                )),
            }
        })
        .flatten();
        match place {
            Some((path, line)) => KeyResult::Open(path, line),
            None => {
                editor.set_error("A package outside the repository has no file to open");
                KeyResult::Consumed
            }
        }
    }
}

/// The story a key sends, in Codex and on the Folio.
pub fn story_of_key(c: char) -> Option<Story> {
    Some(match c {
        'U' => Story::Users,
        'C' => Story::Callers,
        'O' => Story::Callees,
        'I' => Story::Implementations,
        _ => return None,
    })
}

/// The keys of the Folio, for `?`.
pub fn help() -> KeyHelp {
    KeyHelp::new(
        "Folio",
        &[
            (
                "cards",
                vec![
                    ("h j k l", "the cursor to the nearest card that way"),
                    ("Enter", "the card's file in the editor, at its line"),
                    ("i", "the card in Codex's Index (ga there goes back)"),
                    ("d", "take the card off the Folio"),
                    ("D", "clear the Folio"),
                    ("u", "bring back the Folio as it was before the last clear"),
                ],
            ),
            (
                "a symbol's story",
                vec![
                    ("U", "bring its users (the functions its references are in)"),
                    ("C", "bring its callers"),
                    ("O", "bring its callees"),
                    ("I", "bring its implementations"),
                ],
            ),
            (
                "window",
                vec![
                    ("Esc", "close the window (the Folio stays)"),
                    (
                        ":folio-save",
                        "keep the cards as a document, for notes and git",
                    ),
                    (":folio-open", "the documents of the repository"),
                    (
                        "x",
                        "let a document's diagram go: the session's Folio comes back",
                    ),
                ],
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_keys_say_how_to_keep_the_cards() {
        assert!(super::help().text().contains(":folio-save"));
    }
}
