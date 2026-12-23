//! Drawing the Folio's window: the page, the info line, the status and the marks' styles.

use crate::codex::session::{self, Owner};
use tui::buffer::Buffer as Surface;
use vortex_codex_layout::cards;
use vortex_codex_layout::folio::{self as layout, FolioView, Ink};
use vortex_view::graphics::{Modifier, Rect, Style};
use vortex_view::Editor;

use super::{advance, bound_title, flush, loading, wants, FolioScreen, FolioState, Seen};

impl FolioScreen {
    pub fn render(&mut self, editor: &mut Editor, area: Rect, surface: &mut Surface) {
        self.ensure_lease(editor);
        session::start_servers(editor);
        let theme = editor.theme.clone();
        let inactive = theme.get("ui.text.inactive");
        if area.height < 5 || area.width < 20 {
            return;
        }
        let (width, height) = (area.width as usize, area.height as usize - 3);
        let drawn = session::with(editor, |session| {
            session.sync(editor);
            session.poll();
            session.model.as_ref()?;
            session.folio.get_or_insert_with(FolioState::default);
            advance(session, editor);
            let epoch = session.epoch();
            let seen = Seen::of(session)?;
            let state = session.folio.as_ref()?;
            let key = (epoch, state.version);
            if self.asked != Some(key) {
                self.asked = Some(key);
                let wanted = wants(&seen, editor, state);
                session.want(Owner::Folio, editor, wanted);
            }
            let loading = loading(session, editor);
            let state = session.folio.as_mut()?;
            let page_key = (state.version, width, height);
            if self.page.as_ref().is_none_or(|(at, _)| *at != page_key) {
                self.page = Some((page_key, layout::page(&state.folio, width, height)));
            }
            let (_, page) = self.page.as_ref()?;
            let cursor = state.cursor_index();
            let drawing = layout::view(
                page,
                &FolioView {
                    width,
                    height,
                    cursor,
                    scroll: state.scroll,
                },
            );
            state.scroll = drawing.scroll;
            let info = match cursor {
                Some(at) => layout::describe(&state.folio, at),
                None => String::new(),
            };
            let title = match &state.binding {
                Some(binding) => bound_title(binding),
                None => "Folio".to_string(),
            };
            let header = format!(
                "{title}  {}, {}  {loading}",
                cards::plural(state.folio.len() as u64, "card", "cards"),
                cards::plural(state.folio.links.len() as u64, "relation", "relations")
            );
            let legend = layout::legend(page);
            let cursor_rect = cursor.and_then(|at| drawing.cards.get(at).copied().flatten());
            self.drawing = Some(drawing);
            Some((header, legend, info, cursor_rect, state.folio.is_empty()))
        })
        .flatten();
        let refused = session::with(editor, |session| session.folio.as_mut()?.refused.take());
        if let Some(refused) = refused.flatten() {
            editor.set_error(refused);
        }
        // what the window did, written into its document's block
        flush(editor);
        let Some((header, legend, info, cursor_rect, empty)) = drawn else {
            let text = format!("scanning {}", self.root.display());
            surface.set_stringn(area.x, area.y, &text, area.width as usize, inactive);
            return;
        };
        surface.set_stringn(area.x, area.y, &header, width, inactive);
        if empty {
            surface.set_stringn(
                area.x + 2,
                area.y + 2,
                "Nothing on the Folio yet: send files and symbols from Codex.",
                width.saturating_sub(2),
                inactive,
            );
        }
        if let Some(drawing) = &self.drawing {
            let selection = theme.codex_cursor();
            let sheet = &drawing.sheet;
            for y in 0..sheet.height.min(height) {
                for x in 0..sheet.width.min(width) {
                    let mark = sheet.get(x, y);
                    let under_cursor =
                        cursor_rect.is_some_and(|rect| rect.contains(x as i32, y as i32));
                    if mark.ch == ' ' && !under_cursor {
                        continue;
                    }
                    let mut style = ink_style(&theme, mark.ink);
                    if under_cursor {
                        style = style.patch(Style {
                            bg: selection.bg,
                            ..Default::default()
                        });
                    }
                    let at = (area.x + x as u16, area.y + 1 + y as u16);
                    surface[at].set_char(mark.ch).set_style(style);
                }
            }
        }
        let bottom = area.y + area.height;
        surface.set_stringn(area.x, bottom - 2, &legend, width, inactive);
        surface.set_stringn(area.x, bottom - 1, &info, width, theme.get("ui.text"));
    }

    /// The right of the statusline: how many cards.
    pub fn status(&self, editor: &Editor) -> String {
        session::with(editor, |session| {
            let state = session.folio.as_ref()?;
            Some(match state.folio.len() {
                1 => "1 card".to_string(),
                n => format!("{n} cards"),
            })
        })
        .flatten()
        .unwrap_or_default()
    }
}

/// A mark's style (the Folio window's, and a diagram block's in render mode).
pub fn ink_style(theme: &vortex_view::Theme, ink: Ink) -> Style {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let inactive = theme.get("ui.text.inactive");
    let line = |kind: layout::RelationKind| match kind {
        layout::RelationKind::Uses | layout::RelationKind::ChangesWith => inactive,
        _ => theme.codex_relation(),
    };
    match ink {
        Ink::Blank => theme.get("ui.background"),
        Ink::Border | Ink::Marker => inactive,
        Ink::Name => theme.get("ui.text").patch(bold),
        Ink::Kind => theme.get("type"),
        Ink::Text => theme.get("ui.text"),
        Ink::Absent => inactive.patch(Style::default().add_modifier(Modifier::DIM)),
        Ink::Line(kind, origin) => origin_style(theme, origin, line(kind)),
        Ink::Arrow(kind, origin) => origin_style(theme, origin, line(kind)).patch(bold),
        Ink::Label(origin) => origin_style(theme, origin, inactive),
    }
}

/// A relation's style by where it comes from: a server's in its kind's style, yours, new and gone
/// ones in their own (see docs/guide/codex/folio-documents.md); gone ones dimmed too.
fn origin_style(theme: &vortex_view::Theme, origin: layout::Origin, found: Style) -> Style {
    match origin {
        layout::Origin::Found => found,
        layout::Origin::Mine => theme.codex_mark("mine"),
        layout::Origin::New => theme.codex_mark("new"),
        layout::Origin::Gone => theme
            .codex_mark("gone")
            .patch(Style::default().add_modifier(Modifier::DIM)),
    }
}
