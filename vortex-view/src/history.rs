//! History (this fork): the automatic "take me back" of `ga` and `gA`.
//!
//! Each view keeps the places it jumped away from, oldest first. Only teleports record one (see
//! [`Jump`] and [`records`]): going to a definition, a search, the start or end of the file, a
//! line by number, a picker's result, another buffer, another screen, a bookmark. Moving through
//! the text around the cursor never does. Every recording goes through [`Editor::record_jump`],
//! so that rule lives here only.
//!
//! `ga` toggles like alt-tab: it goes to the newest place and records the place it leaves in
//! its stead, so the two most recent places swap; `ga` again comes back. A count, or the history
//! picker (`gA`), goes deeper, and records the place left as the newest the same way.
//!
//! `C-o` (`history_back`) and `history_forward` walk instead, one place at a time. A walk records
//! the present as the newest place when it starts and keeps it in the list at the walk's index
//! while it lasts; every other history operation ends the walk first, which puts the places back
//! in the order of the toggle (newest = most recently left), see [`History::end_walk`].
//!
//! A place is a position in a buffer, or a screen that covered the window (a diff, a Markdown
//! page, the hex view) and was closed: history keeps the screen itself, which the terminal UI
//! shows again over the window. History is a text window's: a screen's window has none, and going
//! back from a screen that covers a window closes it, back to what the window showed.

use std::{cell::RefCell, collections::VecDeque, fmt, rc::Rc};

use vortex_core::{Selection, Transaction};

use crate::{screen::ScreenKind, Document, DocumentId, Editor};

/// The most places a view remembers; the oldest go first.
pub const CAPACITY: usize = 30;

/// What moved the cursor, for [`records`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    /// `gd`, `gD`, `gy`, `gr`, `gi` and the other locations of a language server.
    Goto,
    /// `/`, `?`, `n`, `N`.
    Search,
    /// `gg`, `ge`, and `gg` with a count.
    FileEdge,
    /// `:<line>`.
    Line,
    /// `g.`, the last modification.
    Modification,
    /// `[d`, `]d`, `[D`, `]D`.
    Diagnostic,
    /// `[g`, `]g`, `[G`, `]G`.
    Change,
    /// The result picked in a picker.
    Pick,
    /// Another buffer, by any means (`gn`, `gf`, `:open`, `:buffer`...).
    Switch,
    /// A screen opens: the dashboard, a diff, the debug panel.
    Screen,
    /// `C-i`, `C-o`: the next or previous bookmark.
    Bookmark,
    /// `]f`, `[t`... the syntax tree's objects around the cursor: a motion.
    Object,
    /// `gw`, a label on the screen: a motion.
    Label,
    /// `g|`, a column of the line: a motion.
    Column,
}

/// Whether a jump of this kind records the place it leaves: teleports do, motions through the
/// text around the cursor don't.
pub fn records(jump: Jump) -> bool {
    !matches!(jump, Jump::Object | Jump::Label | Jump::Column)
}

/// A screen kept for history to show again: taken when it is shown, so a screen is shown from one
/// place only.
pub type Stash = Rc<RefCell<Option<crate::screen::Screen>>>;

/// A screen that covered the window, closed, as a place of its history.
#[derive(Clone)]
pub struct Screen {
    pub kind: ScreenKind,
    /// Its name, for the history picker.
    pub name: String,
    pub stash: Stash,
}

impl Screen {
    /// The place of the closed screen `screen`.
    pub fn stashed(screen: crate::screen::Screen) -> Self {
        Self {
            kind: screen.kind,
            name: screen.name.clone(),
            stash: Rc::new(RefCell::new(Some(screen))),
        }
    }

    /// Takes the screen, to show it again (it remembers this place, to come back to it when it
    /// closes).
    pub fn take(&self) -> Option<crate::screen::Screen> {
        let mut screen = self.stash.borrow_mut().take()?;
        screen.place = Some(self.stash.clone());
        Some(screen)
    }

    fn is_empty(&self) -> bool {
        self.stash.borrow().is_none()
    }

    /// The buffer the screen shows (a page's source), if it has one and is still kept.
    pub fn source(&self) -> Option<DocumentId> {
        self.stash
            .borrow()
            .as_ref()
            .and_then(|screen| screen.source)
    }

    fn same(&self, other: &Screen) -> bool {
        Rc::ptr_eq(&self.stash, &other.stash)
    }
}

impl fmt::Debug for Screen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Screen")
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("stashed", &!self.is_empty())
            .finish()
    }
}

/// A place history returns to.
#[derive(Debug, Clone)]
pub enum Place {
    Text {
        doc: DocumentId,
        selection: Selection,
    },
    Screen(Screen),
}

/// The places a view jumped away from, oldest first: the newest is where `ga` goes. Like
/// alt-tab, going to a place takes it out and puts the place left in its stead, so the two most
/// recent places swap.
#[derive(Debug, Clone, Default)]
pub struct History {
    places: VecDeque<Place>,
    walk: Option<Walk>,
}

/// A walk (`history_back`, `history_forward`): where it is in the places, which include the
/// present while it lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Walk {
    /// The index of the place the walk is at: the present.
    at: usize,
    /// Whether the last step went forward.
    forward: bool,
}

impl History {
    pub fn places(&self) -> impl DoubleEndedIterator<Item = &Place> {
        self.places.iter()
    }

    pub fn len(&self) -> usize {
        self.places.len()
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// Whether a walk is on: the present is then in the places.
    pub fn is_walking(&self) -> bool {
        self.walk.is_some()
    }

    /// Records `place` as the newest, ending a walk; it replaces the newest when it is the same
    /// one (`same_as_last`).
    pub(crate) fn push(&mut self, place: Place, same_as_last: bool) {
        self.insert(self.places.len(), place, same_as_last);
    }

    /// Records `place` at `index` (the newest at `len()`), ending a walk; it replaces the place
    /// before it when it is the same one (`same_as_previous`).
    fn insert(&mut self, index: usize, place: Place, same_as_previous: bool) {
        self.end_walk();
        self.insert_keeping_walk(index, place, same_as_previous);
    }

    fn insert_keeping_walk(&mut self, index: usize, place: Place, same_as_previous: bool) {
        let mut index = index.min(self.places.len());
        if same_as_previous && index > 0 {
            index -= 1;
            self.places.remove(index);
        }
        self.places.insert(index, place);
        while self.places.len() > CAPACITY {
            self.places.pop_front();
        }
    }

    /// Starts a walk at `here`, the present, which becomes the newest place (it replaces the
    /// newest when that is the same one, `same_as_last`).
    fn start_walk(&mut self, here: Place, same_as_last: bool) {
        self.end_walk();
        self.insert_keeping_walk(self.places.len(), here, same_as_last);
        self.walk = Some(Walk {
            at: self.places.len() - 1,
            forward: false,
        });
    }

    /// Moves the walk to the place at `index`, which is the present from now on, and returns it.
    /// The newest place is where the walk started: going there ends the walk.
    fn walk_to(&mut self, index: usize, forward: bool) -> Place {
        let place = self.places[index].clone();
        self.walk = Some(Walk { at: index, forward });
        if index + 1 == self.places.len() {
            self.end_walk();
        }
        place
    }

    /// Ends a walk: the places go back to the order of the toggle, the newest being the most
    /// recently left. The present, at the walk's index, leaves the list; the places newer than
    /// it were walked through, so their order reverses (the one the last step back came from is
    /// the newest); and after a step forward, the place it came from, just older than the
    /// present, becomes the newest. No walk: nothing changes.
    pub fn end_walk(&mut self) {
        let Some(Walk { at, forward }) = self.walk.take() else {
            return;
        };
        if at >= self.places.len() {
            return;
        }
        self.places.remove(at);
        let mut newer = self.places.split_off(at);
        newer.make_contiguous().reverse();
        self.places.extend(newer);
        if forward && at > 0 {
            if let Some(left) = self.places.remove(at - 1) {
                self.places.push_back(left);
            }
        }
    }

    /// Forgets the places in `doc` (closed), ending a walk.
    pub fn remove(&mut self, doc: &DocumentId) {
        self.end_walk();
        self.places
            .retain(|place| !matches!(place, Place::Text { doc: id, .. } if id == doc));
    }

    /// Maps the places in `doc` through its changes, so they stay on their text.
    pub(crate) fn apply(&mut self, transaction: &Transaction, doc: &Document) {
        let text = doc.text().slice(..);
        for place in &mut self.places {
            if let Place::Text { doc: id, selection } = place {
                if *id == doc.id() {
                    *selection = selection
                        .clone()
                        .map(transaction.changes())
                        .ensure_invariants(text);
                }
            }
        }
    }
}

/// What the editor keeps of history and of the bookmarks that outlive their buffers.
#[derive(Debug, Default)]
pub struct HistoryState {
    /// No jump records while set: history's own steps, the debugger's stops.
    pub(crate) paused: bool,
    /// The bookmarks of closed files and the one the ring is at.
    pub bookmarks: crate::bookmarks::Bookmarks,
}

impl Editor {
    /// Where the text window commands act on is (this fork: the focused one, or the one a
    /// focused screen covers or was opened from, see [`crate::tree::Tree::text_focus`]): its
    /// cursor.
    pub fn place(&self) -> Place {
        let view = self.tree.get(self.tree.text_focus());
        let doc = &self.documents[&view.doc];
        Place::Text {
            doc: view.doc,
            selection: doc.selection(view.id).clone(),
        }
    }

    /// Whether two places are the same for history: the same buffer and line, or the same screen.
    pub fn same_place(&self, a: &Place, b: &Place) -> bool {
        match (a, b) {
            (
                Place::Text {
                    doc: a,
                    selection: sa,
                },
                Place::Text {
                    doc: b,
                    selection: sb,
                },
            ) => {
                a == b
                    && self.document(*a).is_some_and(|doc| {
                        let text = doc.text().slice(..);
                        let len = text.len_chars();
                        let line = |selection: &Selection| {
                            text.char_to_line(selection.primary().cursor(text).min(len))
                        };
                        line(sa) == line(sb)
                    })
            }
            (Place::Screen(a), Place::Screen(b)) => a.same(b),
            _ => false,
        }
    }

    /// Records in the focused view's history the place `from` that a jump of kind `jump` left,
    /// now that it landed: the one function every jump goes through. Nothing is recorded for a
    /// motion ([`records`]), during a history step or another move that must not record (see
    /// [`Editor::without_history`]), for a jump that landed on the line it left, or for a place
    /// in a buffer that is closed; a place that is the same as the last one replaces it.
    pub fn record_jump(&mut self, jump: Jump, from: Place) {
        if self.history.paused || !records(jump) {
            return;
        }
        // a screen opens over the place: the editor's place is still `from`
        if jump != Jump::Screen && self.same_place(&from, &self.place()) {
            return;
        }
        if let Place::Text { doc, .. } = &from {
            if !self.documents.contains_key(doc) {
                return;
            }
        }
        if let Place::Screen(screen) = &from {
            if screen.is_empty() {
                return;
            }
        }
        let view_id = self.tree.text_focus();
        let len = self.tree.get(view_id).history.len();
        self.record_place(len, from);
    }

    /// Records `place` in the focused view's history at `index` (`len()` for the newest),
    /// replacing the place before it when it is the same one.
    fn record_place(&mut self, index: usize, place: Place) {
        let view_id = self.tree.text_focus();
        self.tree.get_mut(view_id).history.end_walk();
        let history = &self.tree.get(view_id).history;
        let same_as_previous = index
            .checked_sub(1)
            .and_then(|previous| history.places.get(previous))
            .is_some_and(|previous| {
                let previous = previous.clone();
                self.same_place(&previous, &place)
            });
        let view = self.tree.get_mut(view_id);
        // the place's selection is valid at its document's current revision: the view must be
        // too, or its next sync would map it through changes it has already seen
        if let Place::Text { doc, .. } = &place {
            if let Some(doc) = self.documents.get_mut(doc) {
                view.sync_changes(doc);
            }
        }
        view.history.insert(index, place, same_as_previous);
    }

    /// Runs `move_to`, recording the place it leaves as a jump of kind `jump`.
    pub fn teleport<R>(&mut self, jump: Jump, move_to: impl FnOnce(&mut Self) -> R) -> R {
        let from = self.place();
        let result = move_to(self);
        self.record_jump(jump, from);
        result
    }

    /// Runs `f` without recording jumps: history's own steps, and moves that aren't the user's
    /// (the debugger's stops).
    pub fn without_history<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let paused = std::mem::replace(&mut self.history.paused, true);
        let result = f(self);
        self.history.paused = paused;
        result
    }

    /// Whether history can go to `place` from `here`: its buffer is open, its screen can be shown
    /// again, and it isn't where the cursor already is.
    fn reachable(&self, place: &Place, here: &Place) -> bool {
        if self.same_place(place, here) {
            return false;
        }
        match place {
            Place::Text { doc, .. } => self.documents.contains_key(doc),
            Place::Screen(screen) => !screen.is_empty(),
        }
    }

    /// The index in the focused view's history of the place `ga` goes to from `here`: the
    /// newest place it can reach, past the `skip` newest ones; with a `count`, the count-th
    /// (or the oldest, when there are fewer).
    pub fn history_target(
        &mut self,
        count: usize,
        skip: usize,
        here: &Place,
    ) -> Result<usize, &'static str> {
        self.end_history_walk();
        let history = &self.tree.get(self.tree.text_focus()).history;
        let mut found = None;
        let mut left = count.max(1);
        for (index, place) in history.places.iter().enumerate().rev().skip(skip) {
            if left == 0 {
                break;
            }
            if self.reachable(place, here) {
                found = Some(index);
                left -= 1;
            }
        }
        found.ok_or("No jumps to go back to")
    }

    /// Goes to the place at `index` of the focused view's history (`ga`, the history picker's
    /// `Enter`), without recording a jump: takes it out and, like alt-tab, records `here`, the
    /// place left, in its stead, newest but for the `skip` newest places. `None` records
    /// nothing: the place left comes back by itself (what a screen covers, once it closes).
    /// Returns the place, which the caller shows.
    pub fn history_go_to(
        &mut self,
        index: usize,
        skip: usize,
        here: Option<Place>,
    ) -> Result<Place, &'static str> {
        let view_id = self.tree.text_focus();
        let history = &mut self.tree.get_mut(view_id).history;
        history.end_walk();
        let Some(place) = history.places.remove(index) else {
            return Err("That place is gone");
        };
        if let Some(here) = here {
            let at = history.places.len().saturating_sub(skip);
            self.record_place(at, here);
        }
        Ok(place)
    }

    /// Ends the walk of the focused view's history, if there is one (see [`History::end_walk`]).
    pub fn end_history_walk(&mut self) {
        let view_id = self.tree.text_focus();
        self.tree.get_mut(view_id).history.end_walk();
    }

    /// Whether the focused view's history is being walked (`history_back`).
    pub fn history_walking(&self) -> bool {
        self.tree.get(self.tree.text_focus()).history.is_walking()
    }

    /// A step of a walk (`history_back`, `history_forward`) through the focused view's history
    /// from `here`, the place the cursor or the screen on top is at; returns the place to show,
    /// which the caller shows. The first step back records `here` as the newest place and starts
    /// the walk; `count` places that can be reached older (a count past the oldest goes to the
    /// oldest) or newer, where the newest, the start of the walk, ends it. No jump is recorded.
    pub fn history_walk(
        &mut self,
        forward: bool,
        count: usize,
        here: &Place,
    ) -> Result<Place, &'static str> {
        let view_id = self.tree.text_focus();
        let count = count.max(1);
        let history = &self.tree.get(view_id).history;
        if forward {
            let Some(walk) = history.walk else {
                return Err("No jumps to go forward to");
            };
            let newest = history.places.len() - 1;
            let mut found = None;
            let mut left = count;
            for (index, place) in history.places.iter().enumerate().skip(walk.at + 1) {
                if left == 0 {
                    break;
                }
                // the newest is where the walk started: always there
                if index == newest || self.reachable(place, here) {
                    found = Some(index);
                    left -= 1;
                }
            }
            let Some(index) = found else {
                return Err("No jumps to go forward to");
            };
            return Ok(self.tree.get_mut(view_id).history.walk_to(index, true));
        }
        let walking = history.walk.is_some();
        let from = history.walk.map_or(history.places.len(), |walk| walk.at);
        let older = |editor: &Self, from: usize, count: usize| {
            let history = &editor.tree.get(view_id).history;
            let mut found = None;
            let mut left = count;
            for index in (0..from).rev() {
                if left == 0 {
                    break;
                }
                if editor.reachable(&history.places[index], here) {
                    found = Some(index);
                    left -= 1;
                }
            }
            found
        };
        if older(self, from, 1).is_none() {
            return Err("No jumps to go back to");
        }
        if !walking {
            let same_as_last = history
                .places
                .back()
                .cloned()
                .is_some_and(|last| self.same_place(&last, here));
            if let Place::Text { doc, .. } = here {
                if let Some(doc) = self.documents.get_mut(doc) {
                    self.tree.get_mut(view_id).sync_changes(doc);
                }
            }
            self.tree
                .get_mut(view_id)
                .history
                .start_walk(here.clone(), same_as_last);
        }
        let from = self
            .tree
            .get(view_id)
            .history
            .walk
            .map_or(0, |walk| walk.at);
        let Some(index) = older(self, from, count) else {
            self.end_history_walk();
            return Err("No jumps to go back to");
        };
        Ok(self.tree.get_mut(view_id).history.walk_to(index, false))
    }

    /// Shows a place in a buffer in the focused view, centered, without recording a jump.
    pub fn show_place(&mut self, doc: DocumentId, selection: Selection) {
        let view_id = self.tree.text_focus();
        self.without_history(|editor| editor.jump_to(view_id, doc, selection));
    }

    /// Records in the history of the text window `view` the screen `screen` that covered it and
    /// just closed, so that `ga` shows it again over the window.
    pub fn record_closed_screen(&mut self, view: crate::ViewId, mut screen: crate::screen::Screen) {
        let Some(window) = self.tree.try_get_mut(view) else {
            return;
        };
        // shown again from a place still in the history: back there, nothing new
        if let Some(stash) = screen.place.take() {
            let there = window.history.places().any(
                |place| matches!(place, Place::Screen(kept) if Rc::ptr_eq(&kept.stash, &stash)),
            );
            if there {
                *stash.borrow_mut() = Some(screen);
                return;
            }
        }
        if self.history.paused {
            return;
        }
        window
            .history
            .push(Place::Screen(Screen::stashed(screen)), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teleports_record_and_motions_dont() {
        for jump in [
            Jump::Goto,
            Jump::Search,
            Jump::FileEdge,
            Jump::Line,
            Jump::Modification,
            Jump::Diagnostic,
            Jump::Change,
            Jump::Pick,
            Jump::Switch,
            Jump::Screen,
            Jump::Bookmark,
        ] {
            assert!(records(jump), "{jump:?} should record");
        }
        for jump in [Jump::Object, Jump::Label, Jump::Column] {
            assert!(!records(jump), "{jump:?} should not record");
        }
    }

    /// Three kinds of screen, told apart.
    struct Kind<const N: usize>;

    impl<const N: usize> crate::screen::ScreenType for Kind<N> {
        fn label(&self) -> &'static str {
            ["hex", "diff", "page"][N]
        }
    }

    const HEX: ScreenKind = ScreenKind::of(&Kind::<0>);
    const DIFF: ScreenKind = ScreenKind::of(&Kind::<1>);
    const PAGE: ScreenKind = ScreenKind::of(&Kind::<2>);

    fn screen(kind: ScreenKind) -> Place {
        Place::Screen(Screen::stashed(crate::screen::Screen::new(
            kind, "a screen",
        )))
    }

    fn kinds(history: &History) -> Vec<ScreenKind> {
        history
            .places()
            .map(|place| match place {
                Place::Screen(screen) => screen.kind,
                Place::Text { .. } => unreachable!(),
            })
            .collect()
    }

    #[test]
    fn push_adds_the_newest_and_replaces_the_same_one() {
        let mut history = History::default();
        history.push(screen(HEX), false);
        history.push(screen(DIFF), false);
        history.push(screen(PAGE), false);
        assert_eq!(kinds(&history), [HEX, DIFF, PAGE]);
        history.push(screen(DIFF), true);
        assert_eq!(kinds(&history), [HEX, DIFF, DIFF]);
        // in the middle, the same as the one before replaces it
        history.insert(1, screen(PAGE), true);
        assert_eq!(kinds(&history), [PAGE, DIFF, DIFF]);
        history.insert(1, screen(HEX), false);
        assert_eq!(kinds(&history), [PAGE, HEX, DIFF, DIFF]);
    }

    #[test]
    fn remove_drops_the_places_of_a_closed_buffer() {
        let (a, b) = (DocumentId::new(1), DocumentId::new(2));
        let mut history = History::default();
        for (i, doc) in [a, b, a, b, a].into_iter().enumerate() {
            history.push(
                Place::Text {
                    doc,
                    selection: Selection::point(i),
                },
                false,
            );
        }
        history.remove(&a);
        let kept: Vec<_> = history
            .places()
            .map(|place| match place {
                Place::Text { doc, selection } => (*doc, selection.primary().head),
                Place::Screen(_) => unreachable!(),
            })
            .collect();
        assert_eq!(kept, [(b, 1), (b, 3)]);
        history.remove(&b);
        assert!(history.is_empty());
    }

    #[test]
    fn history_is_bounded() {
        let mut history = History::default();
        for _ in 0..CAPACITY + 10 {
            history.push(screen(DIFF), false);
        }
        assert_eq!(history.len(), CAPACITY);
    }

    #[test]
    fn a_stashed_screen_is_shown_from_one_place() {
        let diff = || crate::screen::Screen::new(DIFF, "a diff");
        let screen = Screen::stashed(diff());
        let copy = screen.clone();
        assert!(screen.same(&copy));
        assert!(!Screen::stashed(diff()).same(&screen));
        assert!(screen.take().is_some());
        assert!(copy.is_empty());
        assert!(copy.take().is_none());
    }

    fn text(n: usize) -> Place {
        Place::Text {
            doc: DocumentId::new(1),
            selection: Selection::point(n),
        }
    }

    fn at(history: &History) -> Vec<usize> {
        history
            .places()
            .map(|place| match place {
                Place::Text { selection, .. } => selection.primary().head,
                Place::Screen(_) => unreachable!(),
            })
            .collect()
    }

    /// Places oldest first 4, 3, 2, 1 (the newest, where `ga` goes); the present is 0.
    fn walked() -> History {
        let mut history = History::default();
        for n in [4, 3, 2, 1] {
            history.push(text(n), false);
        }
        history
    }

    #[test]
    fn a_walk_back_keeps_the_present_in_the_list() {
        let mut history = walked();
        history.start_walk(text(0), false);
        assert_eq!(at(&history), [4, 3, 2, 1, 0]);
        history.walk_to(3, false);
        history.walk_to(2, false);
        history.walk_to(1, false);
        assert_eq!(at(&history), [4, 3, 2, 1, 0]);
        assert_eq!(
            history.walk,
            Some(Walk {
                at: 1,
                forward: false
            })
        );
        // the present, 3, leaves; the newer places, walked through, reverse: `ga` goes to 2
        history.end_walk();
        assert_eq!(at(&history), [4, 0, 1, 2]);
        assert!(!history.is_walking());
    }

    #[test]
    fn a_step_forward_leaves_the_place_it_came_from_the_newest() {
        let mut history = walked();
        history.start_walk(text(0), false);
        for index in [3, 2, 1] {
            history.walk_to(index, false);
        }
        history.walk_to(2, true);
        history.end_walk();
        // present 2; 3, where the step came from, is the newest
        assert_eq!(at(&history), [4, 0, 1, 3]);
    }

    #[test]
    fn reaching_the_start_of_the_walk_ends_it() {
        let mut history = walked();
        history.start_walk(text(0), false);
        history.walk_to(2, false);
        history.walk_to(3, true);
        assert!(history.is_walking());
        let place = history.walk_to(4, true);
        assert!(matches!(place, Place::Text { selection, .. } if selection.primary().head == 0));
        assert!(!history.is_walking());
        // the places are as before the walk
        assert_eq!(at(&history), [4, 3, 2, 1]);
    }

    #[test]
    fn a_new_place_or_a_closed_buffer_ends_the_walk() {
        let mut history = walked();
        history.start_walk(text(0), false);
        history.walk_to(3, false);
        history.walk_to(2, false);
        // at 2: a jump from 2 records it as the newest, and every place is kept
        history.push(text(2), false);
        assert_eq!(at(&history), [4, 3, 0, 1, 2]);
        assert!(!history.is_walking());

        let mut history = walked();
        history.start_walk(text(0), false);
        history.walk_to(3, false);
        history.remove(&DocumentId::new(1));
        assert!(history.is_empty());
        assert!(!history.is_walking());
    }
}
