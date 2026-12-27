//! The minimap in the Index's room for it: the picture of the cursor's item, its glide and its
//! fade, or a Folio document's first diagram.

use std::sync::Arc;

use vortex_codex_layout::minimap::{self, Minimap, MinimapView};
use vortex_codex_layout::{sections, Camera, Graph};
use vortex_view::Editor;

use super::Codex;
use crate::codex::animate;
use crate::codex::session::{Map, Session};
use crate::folios::scan::Documents;

/// What the minimap's room shows a document's diagram for: the documents read (by address),
/// the document, the room's width and height.
pub(super) type FolioMapKey = (usize, usize, usize, usize);

/// The minimap last drawn: for the map's version and the view it was made for.
pub(super) struct MinimapCache {
    pub version: u64,
    pub view: MinimapView,
    pub map: Minimap,
}

impl Codex {
    /// Draws the minimap of the cursor's item into the Index's room for it, when the map, the
    /// room, the item or its notes changed.
    pub(super) fn update_minimap(&mut self, session: &Session, editor: &Editor, version: u64) {
        let Some((_, index_view, index)) = &self.index else {
            return;
        };
        let (Some(room), Some(map), Some(model)) = (index.minimap, &session.map, &session.model)
        else {
            self.minimap_cache = None;
            self.minimap_motion.reset();
            self.minimap_frame = None;
            self.minimap_fade = None;
            return;
        };
        let hovered = index.hovered().map_or(index_view.focus, |(_, id)| id);
        let mut view = MinimapView {
            hovered,
            level: index_view.focus,
            width: room.w.max(0) as usize,
            height: room.h.max(0) as usize,
            notes: Vec::new(),
        };
        if let (Some((into, out)), Some(&id)) = (
            sections::relations(&map.graph, &map.facts, hovered).map(|(a, b)| (a.kind, b.kind)),
            map.to_model.get(&hovered),
        ) {
            for kind in [into, out] {
                if let Some(note) = Self::section_note(session, editor, model, id, kind) {
                    // the minimap's sides are narrow: why, without what to do (the Index's
                    // section says it)
                    let note = note.lines().next().unwrap_or_default();
                    view.notes.push((kind, format!("{} {note}", kind.noun())));
                }
            }
        }
        let fresh = self
            .minimap_cache
            .as_ref()
            .is_some_and(|cache| cache.version == version && cache.view == view);
        let now = animate::now();
        let on = editor.config().codex.animations.minimap.is_on();
        if !fresh {
            let drawn = minimap::minimap(&map.graph, &map.layout, &map.facts, &view);
            let old = self.minimap_cache.take();
            if let Some(old) = old.filter(|old| old.map.mode != drawn.mode) {
                // another picture, not a camera move: a cross-fade from the one shown (in the
                // room as it is now, if the columns changed its size)
                self.minimap_fade = (on && self.folio_map.is_none()).then(|| {
                    let shown = self.minimap_shown(now).cloned().unwrap_or(old.map);
                    animate::Fade::new(shown, now)
                });
                // structure starts again where it rests
                self.minimap_motion.reset();
            }
            self.minimap_cache = Some(MinimapCache {
                version,
                view: view.clone(),
                map: drawn,
            });
        }
        if !on || self.folio_map.is_some() {
            self.minimap_fade = None;
        }
        if self
            .minimap_fade
            .as_ref()
            .is_some_and(|fade| fade.progress(now) >= 1.0)
        {
            self.minimap_fade = None;
        }
        // the frame of the moment while structure's camera glides to the one at rest
        let rest =
            minimap::camera(&map.graph, &map.layout, &view).filter(|_| self.folio_map.is_none());
        let Some(rest) = rest else {
            self.minimap_motion.reset();
            self.minimap_frame = None;
            return;
        };
        let canvas = (view.width.max(1), view.height.max(1));
        let farthest = Camera::fit(&map.layout, Graph::ROOT, canvas.0, canvas.1).scale;
        self.minimap_frame = self
            .minimap_motion
            .frame(rest, on, now, animate::MINIMAP, canvas, farthest)
            .map(|(camera, held)| {
                let frame = minimap::minimap_at(
                    &map.graph,
                    &map.layout,
                    &map.facts,
                    &view,
                    Some((camera, held)),
                );
                (camera, frame)
            });
    }

    /// The minimap as it is on screen at `now`: the picture fading out while it is the
    /// brighter, else the frame of the moment, else the one at rest.
    fn minimap_shown(&self, now: std::time::Instant) -> Option<&Minimap> {
        if let Some(fade) = self
            .minimap_fade
            .as_ref()
            .filter(|fade| fade.progress(now) < 0.5)
        {
            return Some(&fade.from);
        }
        match &self.minimap_frame {
            Some((_, frame)) => Some(frame),
            None => self.minimap_cache.as_ref().map(|cache| &cache.map),
        }
    }

    /// The last minimap drawn, for tests.
    pub fn minimap(&self) -> Option<&Minimap> {
        let index = self.index()?;
        index.minimap?;
        self.minimap_cache.as_ref().map(|cache| &cache.map)
    }

    /// Whether the minimap is on (it shows when there is room).
    pub fn minimap_on(&self) -> bool {
        self.minimap
    }

    /// Draws the first diagram of the document under the cursor for the minimap's room, when
    /// it changed; nothing when the cursor isn't on a document with a diagram.
    pub(super) fn update_folio_map(&mut self, docs: &Arc<Documents>, map: &Map) {
        let room = self.index.as_ref().and_then(|(_, _, index)| index.minimap);
        let wanted = self.document(docs, map).zip(room).and_then(|(at, room)| {
            let diagram = docs.entries[at].diagrams.first()?;
            let key = (
                Arc::as_ptr(docs) as usize,
                at,
                room.w.max(0) as usize,
                room.h.max(0) as usize,
            );
            Some((key, diagram))
        });
        let Some((key, diagram)) = wanted else {
            self.folio_map = None;
            return;
        };
        if self.folio_map.as_ref().is_some_and(|(at, _)| *at == key) {
            return;
        }
        let folio = crate::folios::diagram::folio_of(diagram, None);
        let page = vortex_codex_layout::folio::page(&folio, key.2, key.3);
        self.folio_map = Some((key, page));
    }
}
