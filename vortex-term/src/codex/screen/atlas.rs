//! The Atlas on the Codex screen: its view, its colors, the moves of its cursor and its zoom, and
//! what it needs asked.

use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_codex_layout::{
    zoom::STEP, Camera, Cell, Class, Drawing, Graph, NodeId as GraphId, View,
};
use vortex_view::graphics::{Modifier, Style};
use vortex_view::Editor;

use super::{live_children, Codex, KeyResult, Place};
use crate::codex::session::{self, Map, Wants};

impl Codex {
    /// The camera the Atlas was last drawn at (the glide's, or the one at rest), for tests.
    pub fn atlas_camera(&self) -> Option<Camera> {
        match &self.atlas_frame {
            Some((camera, _)) => Some(*camera),
            None => self.drawing.as_ref().map(|(_, view, _)| view.camera),
        }
    }

    /// The Atlas's camera at rest, the one the keys work on, for tests.
    pub fn atlas_rest(&self) -> Option<Camera> {
        self.drawing.as_ref().map(|(_, view, _)| view.camera)
    }

    /// The Atlas's drawing as last painted (a frame while it glides), for tests.
    pub fn atlas_painted(&self) -> Option<&Drawing> {
        match &self.atlas_frame {
            Some((_, drawing)) => Some(drawing),
            None => self.drawing(),
        }
    }

    pub(super) fn style(&self, theme: &vortex_view::Theme, cell: Cell) -> Style {
        let tint = (self.tint && cell.group > 0).then(|| theme.codex_tint(cell.group as usize - 1));
        let text = theme.get("ui.text");
        let bold = Style::default().add_modifier(Modifier::BOLD);
        match cell.class {
            Class::Blank => theme.get("ui.background"),
            Class::Border => tint.unwrap_or_else(|| theme.get("ui.text.inactive")),
            Class::Title => tint.unwrap_or(text).patch(bold),
            Class::FocusBorder | Class::FocusTitle => theme.get("markup.heading").patch(bold),
            Class::Text => text,
            Class::Block => tint.unwrap_or(text),
            Class::Blip => tint.unwrap_or_else(|| theme.get("ui.text.inactive")),
            Class::Tree => theme.get("ui.virtual.indent-guide"),
            Class::Folio => theme.codex_folio(),
        }
    }

    /// The view of the current place.
    pub(super) fn view(&self, map: &Map, model: &Model, width: usize, height: usize) -> View {
        let focus = Self::graph_id(map, model, self.place.focus);
        let mut view = View::expanded(&map.layout, focus, width, height);
        if let Some(camera) = self.place.camera {
            view.camera = camera;
        }
        view.tree_lines = self.tree_lines;
        view
    }

    /// What the view needs asked: the focus's file's symbols and its functions' calls (the ones
    /// drawn nearest the cursor first), the drawn files' symbols, every file's imports nearest
    /// the cursor first.
    pub(super) fn wants(&self, map: &Map, model: &Model) -> Wants {
        let Some((_, view, drawing)) = &self.drawing else {
            return Wants::default();
        };
        let cursor = self.cursor;
        let at = map
            .layout
            .point(cursor)
            .or_else(|| map.layout.point(view.focus))
            .unwrap_or_default();
        // a node without a place yet (it arrived after the layout) comes last
        let distance = |id: GraphId| {
            map.layout
                .point(id)
                .map_or(f64::INFINITY, |point| point.distance(at))
        };
        let to_model = |id: GraphId| map.to_model.get(&id).copied();
        let is_file = |id: NodeId| matches!(model.node(id).kind, NodeKind::File { .. });
        let focus_file = model.file_of(self.place.focus).or_else(|| {
            let cursor = Self::alive(model, self.place.cursor);
            model.file_of(cursor).filter(|_| is_file(self.place.focus))
        });
        let mut drawn: Vec<(f64, GraphId)> = drawing
            .placement
            .cards
            .iter()
            .map(|card| (distance(card.id), card.id))
            .collect();
        drawn.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut wants = Wants::default();
        wants.symbols.extend(focus_file);
        for &(_, id) in &drawn {
            if let Some(file) = to_model(id).filter(|&id| is_file(id)) {
                if Some(file) != focus_file {
                    wants.symbols.push(file);
                }
            }
        }
        if let Some(file) = focus_file {
            let callable =
                |id: NodeId| matches!(model.node(id).kind, NodeKind::Member { callable: true });
            let ours = |id: NodeId| callable(id) && model.file_of(id) == Some(file);
            // the cursor's function first, even before the map (rebuilt at most every
            // `REBUILD`) draws the symbols that just arrived; then the drawn ones nearest the
            // cursor, then the rest of the file nearest the cursor's line
            let cursor = Self::alive(model, self.place.cursor);
            let mut functions: Vec<NodeId> =
                Some(cursor).filter(|&id| ours(id)).into_iter().collect();
            for id in drawn.iter().filter_map(|&(_, id)| to_model(id)) {
                if ours(id) && !functions.contains(&id) {
                    functions.push(id);
                }
            }
            let line = |id: NodeId| model.node(id).span.map(|span| span.start.0);
            let from = self
                .cursor_at
                .as_ref()
                .map(|(_, sought)| sought.line())
                .or_else(|| line(cursor))
                .unwrap_or(0);
            let mut rest: Vec<NodeId> = model
                .symbols(file)
                .into_iter()
                .filter(|&id| ours(id) && !functions.contains(&id))
                .collect();
            rest.sort_by_key(|&id| line(id).map_or(u32::MAX, |line| line.abs_diff(from)));
            functions.extend(rest);
            wants.calls = functions;
        }
        let mut files: Vec<(f64, NodeId)> = model
            .files()
            .filter(|&id| matches!(model.node(id).kind, NodeKind::File { code: true, .. }))
            .filter_map(|id| Some((distance(*map.to_graph.get(&id)?), id)))
            .collect();
        files.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        wants.imports = files.into_iter().map(|(_, id)| id).collect();
        wants
    }

    /// The node under the cursor and the drawing it is in, in the graph.
    pub(super) fn current(&self) -> Option<(&View, &Drawing)> {
        self.drawing
            .as_ref()
            .map(|(_, view, drawing)| (view, drawing))
    }

    /// Moves the cursor to `to`, scrolling the map when its card is at the canvas's edge.
    pub(super) fn move_cursor(&mut self, editor: &Editor, to: GraphId) {
        self.cursor_at = None;
        let Some((view, drawing)) = self.current() else {
            return;
        };
        let (width, height) = (view.width as i32, view.height as i32);
        let mut camera = view.camera;
        if let Some(card) = drawing.placement.card(to) {
            let rect = card.rect;
            let margin = 1;
            let dx = if rect.x < margin {
                rect.x - margin
            } else if rect.right() > width - margin {
                (rect.right() - width + margin).min(rect.x - margin)
            } else {
                0
            };
            let dy = if rect.y < margin {
                rect.y - margin
            } else if rect.bottom() > height - margin {
                (rect.bottom() - height + margin).min(rect.y - margin)
            } else {
                0
            };
            if dx != 0 || dy != 0 {
                camera = camera.panned(dx, dy);
            }
        }
        let moved_camera = camera != view.camera;
        let cursor = session::with(editor, |session| {
            session.map.as_ref()?.to_model.get(&to).copied()
        })
        .flatten();
        if let Some(cursor) = cursor {
            self.place.cursor = cursor;
            if moved_camera {
                self.place.camera = Some(camera);
            }
        }
    }

    /// `Enter`: one level in on the cursor's node, or the editor on a function or the focused
    /// file.
    pub(super) fn enter(&mut self, editor: &Editor) -> KeyResult {
        let opened = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let cursor = Self::alive(model, self.place.cursor);
            let node = model.node(cursor);
            let path = model.root.join(model.path(cursor));
            let line = node.span.map(|span| span.start.0 as usize);
            Some(match &node.kind {
                NodeKind::Member { .. } => Err((path, line)),
                NodeKind::Type
                    if cursor == self.place.focus || live_children(model, cursor) == 0 =>
                {
                    Err((path, line))
                }
                NodeKind::File { .. } if cursor == self.place.focus => Err((path, None)),
                NodeKind::Dependency => Ok(None),
                _ => Ok(Some(cursor)),
            })
        })
        .flatten();
        match opened {
            Some(Err((path, line))) => KeyResult::Open(path, line),
            Some(Ok(Some(focus))) => {
                self.go(Place {
                    focus,
                    cursor: focus,
                    camera: None,
                    section: 0,
                });
                KeyResult::Consumed
            }
            _ => KeyResult::Consumed,
        }
    }

    /// `Esc`: one level out, or `Close` at the repository.
    pub(super) fn leave_level(&mut self, editor: &Editor) -> KeyResult {
        if self.place.focus == Model::ROOT {
            return KeyResult::Close;
        }
        let parent = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let focus = Self::alive(model, self.place.focus);
            Some((focus, model.node(focus).parent.unwrap_or(Model::ROOT)))
        })
        .flatten();
        match parent {
            Some((child, parent)) => {
                self.go(Place {
                    focus: parent,
                    cursor: child,
                    camera: None,
                    section: 0,
                });
                KeyResult::Consumed
            }
            None => KeyResult::Close,
        }
    }

    /// `+` `-`: the view scaled around the focus, between the closest zoom and the whole
    /// repository.
    pub(super) fn zoom(&mut self, editor: &Editor, closer: bool) {
        let Some((view, _)) = self.current() else {
            return;
        };
        let farthest = session::with(editor, |session| {
            let map = session.map.as_ref()?;
            Some(Camera::fit(&map.layout, Graph::ROOT, view.width, view.height).scale)
        })
        .flatten()
        .unwrap_or(f64::MAX);
        let factor = if closer { 1.0 / STEP } else { STEP };
        let center = session::with(editor, |session| {
            let map = session.map.as_ref()?;
            map.layout.point(view.focus)
        })
        .flatten();
        let mut camera = view.camera.zoomed(factor, farthest);
        if let Some(center) = center {
            camera.center = center;
        }
        self.place.camera = Some(camera);
    }
}
