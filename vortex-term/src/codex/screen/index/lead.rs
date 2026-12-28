//! Following what the list leads to, and back: `l` into an item, `u` to who calls it, `d` to what
//! it calls, and `h` out again.
//!
//! Each way in leaves the place it came from on a trail, and `h` and `Esc` take the last one from
//! it: having only looked, one is back at once, the cursor where it was. Without a trail (after a
//! search, or where Codex opened) they go up a level.

use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_codex_layout::sections::{self, SectionKind};
use vortex_view::Editor;

use super::super::{live_children, Codex, Place, TextAt};
use crate::codex::session;

/// The longest trail kept.
const LONGEST: usize = 200;

/// A place left with `l`, `u` or `d`.
#[derive(Debug, Clone, Copy)]
pub(in crate::codex::screen) struct Step {
    from: Place,
    text: Option<TextAt>,
    /// The place it led to: a trail that ends elsewhere doesn't lead back from here.
    to: NodeId,
}

impl Codex {
    /// Goes to `place`, to come back from it with `h`.
    pub(in crate::codex::screen) fn follow(&mut self, place: Place) {
        let step = Step {
            from: self.place,
            text: self.text,
            to: place.focus,
        };
        if place == self.place {
            return;
        }
        self.go(place);
        if self.trail.len() >= LONGEST {
            self.trail.remove(0);
        }
        self.trail.push(step);
    }

    /// The symbol `was` is known as `now`, also on the trail.
    pub(in crate::codex::screen) fn retrace(&mut self, was: NodeId, now: NodeId) {
        for step in &mut self.trail {
            for id in [&mut step.to, &mut step.from.focus, &mut step.from.cursor] {
                if *id == was {
                    *id = now;
                }
            }
        }
    }

    /// The last step led to `now`, known only since.
    pub(in crate::codex::screen) fn arrive(&mut self, now: NodeId) {
        if let Some(step) = self.trail.last_mut() {
            step.to = now;
        }
    }

    /// `h`: folds what the cursor is in, where something was unfolded; then [`Self::back`].
    pub(super) fn out(&mut self, editor: &Editor) {
        if !self.close_part() && !self.fold() {
            self.back(editor);
        }
    }

    /// `Esc`: back to where one came from, else up a level, the cursor on where it was.
    pub(super) fn back(&mut self, editor: &Editor) {
        if let Some(step) = self.trail.pop() {
            if step.to == self.place.focus {
                self.go(step.from);
                self.text = step.text;
                return;
            }
            self.trail.clear();
        }
        let up = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let focus = Self::alive(model, self.place.focus);
            Some((focus, model.node(focus).parent?))
        });
        let Some((focus, parent)) = up.flatten() else {
            return;
        };
        self.go(Place {
            focus: parent,
            cursor: focus,
            section: 0,
            camera: None,
        });
    }

    /// `l`: into the cursor's item, when something is below it (a folder, a code file, a type,
    /// a function). On the row of the calls by name, those.
    pub(super) fn down(&mut self, editor: &Editor) {
        if self.is_on_life() {
            if !self.open_part() {
                self.follow_row(editor);
            }
            return;
        }
        if self.is_on_steps() {
            self.unfold();
            return;
        }
        if self.text.is_some() {
            if self.index_section_kind() == Some(SectionKind::Named) {
                self.text = None;
                self.named_open = Some(self.place.focus);
                self.want_section = Some(SectionKind::Named);
                self.place.cursor = self.place.focus;
            }
            return;
        }
        let into = session::with(editor, |session| {
            let (model, map) = (session.model.as_ref()?, session.map.as_ref()?);
            let cursor = Self::alive(model, self.place.cursor);
            let node = model.node(cursor);
            let below = map
                .to_graph
                .get(&cursor)
                .is_some_and(|&id| !sections::kinds(&map.graph, &map.facts, id).is_empty());
            let enters = below
                || live_children(model, cursor) > 0
                || matches!(node.kind, NodeKind::File { code: true, .. })
                || node.nested == vortex_codex::model::Nested::Unscanned;
            (enters && cursor != self.place.focus).then_some(cursor)
        })
        .flatten();
        if let Some(cursor) = into {
            self.follow(Place {
                focus: cursor,
                cursor,
                section: 0,
                camera: None,
            });
        }
    }

    /// `u` and `d`: who calls, imports or names the cursor's item, and what it calls, imports or
    /// holds: its level, at that section.
    pub(in crate::codex::screen) fn lead(&mut self, editor: &Editor, users: bool) {
        if self.is_on_life() {
            // of what the row names
            let page = self.lead_row(editor, users);
            if page {
                self.leads = Some(users);
            }
            return;
        }
        if self.is_on_steps() {
            // (of what the row calls; of the page itself where it calls nothing)
            if self.follow_step(editor) {
                self.leads = users.then_some(true);
            } else if users {
                self.open_callers();
            }
            return;
        }
        if self.text.is_some() {
            return;
        }
        if self.target.is_some() || self.cursor_at.is_some() {
            // the place it opens on isn't known yet: as soon as it is
            self.leads = Some(users);
            return;
        }
        let found = session::with(editor, |session| {
            let (model, map) = (session.model.as_ref()?, session.map.as_ref()?);
            let cursor = Self::alive(model, self.place.cursor);
            if let Some(part) = Self::part_for(session, model, cursor, users) {
                return Some((cursor, SectionKind::Life(part)));
            }
            let wanted: &[SectionKind] = match (&model.node(cursor).kind, users) {
                (NodeKind::Member { callable: true }, true) => &[SectionKind::Callers],
                (NodeKind::Member { callable: true }, false) => &[SectionKind::Callees],
                (NodeKind::File { .. } | NodeKind::Dependency, true) => &[SectionKind::ImportedBy],
                (NodeKind::File { .. }, false) => &[SectionKind::Imports],
                (NodeKind::Dependency, false) => &[SectionKind::Used, SectionKind::Available],
                (NodeKind::Type | NodeKind::Member { .. }, true) => &[SectionKind::References],
                (NodeKind::Type, false) => &[SectionKind::Members, SectionKind::Callees],
                (NodeKind::Member { .. }, false) => &[SectionKind::TypeDefinition],
                (NodeKind::Repo | NodeKind::Folder, _) => return None,
            };
            // (one that the map doesn't have yet has them all in the next one)
            let kind = match map.to_graph.get(&cursor) {
                Some(&id) => {
                    let kinds = sections::kinds(&map.graph, &map.facts, id);
                    wanted.iter().find(|kind| kinds.contains(kind))?
                }
                None => wanted.first()?,
            };
            Some((cursor, *kind))
        });
        let Some((cursor, kind)) = found.flatten() else {
            return;
        };
        self.follow(Place {
            focus: cursor,
            cursor,
            section: 0,
            camera: None,
        });
        match kind {
            SectionKind::Life(part) => self.want_part(part),
            kind => self.want_section = Some(kind),
        }
    }

    /// `Tab`: the first item of the next section that has one, the first section after the last.
    pub(super) fn next_section(&mut self, editor: &Editor) {
        let Some((rows, Some(at))) = self.column(editor) else {
            return;
        };
        let section = rows[at].section();
        let next = rows.iter().find(|row| row.section() > section);
        if let Some(&row) = next.or(rows.first()) {
            self.go_row(editor, row);
        }
    }

    /// Whether `h` has a place to go to.
    pub(super) fn is_at_top(&self) -> bool {
        self.trail.is_empty() && self.place.focus == Model::ROOT
    }
}
