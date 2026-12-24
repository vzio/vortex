//! The rows a picker lists: their order, preferred items, ties, groups and dividers, and moving the cursor among them.

use nucleo::Nucleo;

use std::collections::HashSet;

use vortex_core::movement::Direction;

use super::Picker;

/// Items listed first for some queries: the commits whose hash starts with a hash-looking query, in
/// the commit log.
pub(super) struct Preferred<T> {
    /// Whether the primary query is one that prefers items.
    pub(super) applies: fn(&str) -> bool,
    /// Whether an item is preferred for the primary query.
    pub(super) prefer: fn(&T, &str) -> bool,
}

/// A row when the rows aren't the matcher's.
#[derive(Clone, Copy)]
pub(super) enum ListedRow {
    /// The item at this index among all the items.
    Item(u32),
    /// The item at this position among the items the matcher matched.
    Matched(u32),
}

/// The rows of a picker with these fields (borrowed alone, so that the rest of the picker can be
/// borrowed mutably meanwhile).
pub(super) fn rows_of<'a, T: Send + Sync + 'static>(
    matcher: &'a Nucleo<T>,
    order: &'a Option<Vec<ListedRow>>,
) -> Rows<'a, T> {
    Rows {
        snapshot: matcher.snapshot(),
        order: order.as_deref(),
    }
}

/// The rows of a picker: the items that match the query, in the order they are listed in.
pub(super) struct Rows<'a, T: Send + Sync + 'static> {
    snapshot: &'a nucleo::Snapshot<T>,
    order: Option<&'a [ListedRow]>,
}

impl<'a, T: Send + Sync + 'static> Rows<'a, T> {
    pub(super) fn count(&self) -> u32 {
        match self.order {
            Some(order) => order.len() as u32,
            None => self.snapshot.matched_item_count(),
        }
    }

    pub(super) fn get(&self, row: u32) -> Option<nucleo::Item<'a, T>> {
        match self.order {
            Some(order) => match *order.get(row as usize)? {
                ListedRow::Item(index) => self.snapshot.get_item(index),
                ListedRow::Matched(position) => self.snapshot.get_matched_item(position),
            },
            None => self.snapshot.get_matched_item(row),
        }
    }

    pub(super) fn range(
        &self,
        rows: std::ops::Range<u32>,
    ) -> impl Iterator<Item = nucleo::Item<'a, T>> + '_ {
        rows.filter_map(|row| self.get(row))
    }
}
impl<T: 'static + Send + Sync, D: 'static + Send + Sync> Picker<T, D> {
    /// The rows, as they are listed.
    pub(super) fn rows(&self) -> Rows<'_, T> {
        rows_of(&self.matcher, &self.order)
    }

    /// Lists the rows again, for the query and the items there are now: with the preferred
    /// items first, or by group, or as the matcher has them.
    pub(super) fn update_order(&mut self) {
        self.order = None;
        self.update_preferred();
        if self.order.is_none() {
            self.update_groups();
        }
        if self.order.is_none() {
            self.update_ties();
        }
        if self.order.is_some() {
            self.cursor = self.cursor.min(self.rows().count().saturating_sub(1));
        }
    }

    /// Finds the preferred items again, for the query and the items there are now.
    fn update_preferred(&mut self) {
        let query = self.primary_query();
        let Some(preferred) = &self.preferred else {
            return;
        };
        if !(preferred.applies)(&query) {
            return;
        }
        let snapshot = self.matcher.snapshot();
        let first: Vec<u32> = (0..snapshot.item_count())
            .filter(|&index| {
                snapshot
                    .get_item(index)
                    .is_some_and(|item| (preferred.prefer)(item.data, &query))
            })
            .collect();
        if first.is_empty() {
            return;
        }
        // the preferred items that the matcher matched too are only listed once, first
        let first_items: HashSet<*const T> = first
            .iter()
            .filter_map(|&index| snapshot.get_item(index))
            .map(|item| item.data as *const T)
            .collect();
        let mut order: Vec<ListedRow> = first.into_iter().map(ListedRow::Item).collect();
        order.extend(
            snapshot
                .matched_items(..)
                .enumerate()
                .filter(|(_, item)| !first_items.contains(&(item.data as *const T)))
                .map(|(position, _)| ListedRow::Matched(position as u32)),
        );
        self.order = Some(order);
    }

    /// With a query and a tie rank, lists the matches of the same score by rank.
    fn update_ties(&mut self) {
        let Some(rank) = &self.tie_rank else {
            return;
        };
        let snapshot = self.matcher.snapshot();
        if snapshot.pattern().is_empty() {
            return;
        }
        // the matcher keeps its scores to itself: the matches are scored again, only when some
        // have a rank
        let ranks: Vec<u32> = snapshot
            .matched_items(..)
            .map(|item| rank(item.data))
            .collect();
        if ranks.iter().all(|&rank| rank == u32::MAX) {
            return;
        }
        let mut matcher = nucleo::Matcher::new(nucleo::Config::DEFAULT);
        let pattern = snapshot.pattern();
        let scores: Vec<u32> = snapshot
            .matched_items(..)
            .map(|item| {
                pattern
                    .score(item.matcher_columns, &mut matcher)
                    .unwrap_or(0)
            })
            .collect();
        let mut positions: Vec<usize> = (0..ranks.len()).collect();
        // stable: the matcher's order stays within the same score and rank
        positions.sort_by_key(|&position| (std::cmp::Reverse(scores[position]), ranks[position]));
        self.order = Some(
            positions
                .into_iter()
                .map(|position| ListedRow::Matched(position as u32))
                .collect(),
        );
    }

    /// With a query, lists the rows of a picker with groups in the order they were added, each
    /// divider before the entries of its group that match, and only if some do.
    fn update_groups(&mut self) {
        let Some(dividers) = &self.dividers else {
            return;
        };
        let Some(is_entry) = &dividers.groups else {
            return;
        };
        let snapshot = self.matcher.snapshot();
        if snapshot.pattern().is_empty() {
            return;
        }
        let matched: HashSet<*const T> = snapshot
            .matched_items(..)
            .map(|item| item.data as *const T)
            .collect();
        let mut order = Vec::new();
        // the divider of the group being read, until an entry of it matches
        let mut divider = None;
        for index in 0..snapshot.item_count() {
            let Some(item) = snapshot.get_item(index) else {
                continue;
            };
            let is_match = matched.contains(&(item.data as *const T));
            if dividers.title(item.data, &self.editor_data).is_some() {
                if is_entry(item.data) {
                    // a group of its own
                    divider = None;
                    if is_match {
                        order.push(ListedRow::Item(index));
                    }
                } else {
                    divider = Some(index);
                }
            } else if is_match {
                if let Some(divider) = divider.take() {
                    order.push(ListedRow::Item(divider));
                }
                order.push(ListedRow::Item(index));
            }
        }
        self.order = Some(order);
    }

    /// The position of the cursor among the items that match the query.
    pub fn cursor_index(&self) -> u32 {
        self.cursor
    }

    /// Puts the cursor on the `cursor`th item that matches the query, or on the last one if there
    /// are fewer. The cursor moves on to the next entry if that's a divider.
    pub fn set_cursor_index(&mut self, cursor: u32) {
        let len = self.rows().count();
        self.cursor = cursor.min(len.saturating_sub(1));
        self.skip_dividers(Direction::Forward);
    }

    /// The `index`th item in the order they were added to the picker, whether it matches the
    /// query or not.
    pub fn item(&self, index: u32) -> Option<&T> {
        self.matcher
            .snapshot()
            .get_item(index)
            .map(|item| item.data)
    }

    /// Takes in the items pushed so far, as drawing does. Whether the picker has at least `count`
    /// items and is done matching them: what isn't among its rows then isn't anywhere.
    pub fn catch_up(&mut self, count: u32) -> bool {
        let status = self.matcher.tick(10);
        self.retired.free(&self.matcher);
        if status.changed {
            self.update_order();
            self.cursor = self.cursor.min(self.rows().count().saturating_sub(1));
        }
        !status.running && self.matcher.snapshot().item_count() >= count
    }

    /// The `index`th item that matches the query, in the order they are listed in.
    pub fn matched_item(&self, index: u32) -> Option<&T> {
        self.rows().get(index).map(|item| item.data)
    }

    /// Whether `item` is a divider that the cursor skips, see [`Picker::with_dividers`] and
    /// [`Picker::with_groups`].
    fn is_divider_item(&self, item: &T) -> bool {
        self.dividers
            .as_ref()
            .is_some_and(|dividers| dividers.skips(item, &self.editor_data))
    }

    /// Whether `item` is drawn as a divider, the cursor stopping on it or not.
    fn is_drawn_as_divider(&self, item: &T) -> bool {
        self.dividers
            .as_ref()
            .is_some_and(|dividers| dividers.title(item, &self.editor_data).is_some())
    }

    /// Moves the cursor to the first entry of the next group (`Forward`), or of the group it is
    /// in or else the previous one (`Backward`), see [`Picker::with_section_keys`].
    pub fn move_to_section(&mut self, direction: Direction) {
        let rows = self.rows();
        let len = rows.count();
        let divider_at = |at: u32| {
            rows.get(at)
                .is_some_and(|item| self.is_drawn_as_divider(item.data))
        };
        let entry_at = |at: u32| {
            rows.get(at)
                .is_some_and(|item| !self.is_divider_item(item.data))
        };
        // the first entry of the group that starts at `divider`
        let first_entry = |divider: u32| (divider..len).find(|&at| entry_at(at));
        let target = match direction {
            Direction::Forward => ((self.cursor + 1)..len)
                .find(|&at| divider_at(at))
                .and_then(first_entry),
            Direction::Backward => {
                let group = (0..=self.cursor.min(len.saturating_sub(1)))
                    .rev()
                    .find(|&at| divider_at(at));
                match group.and_then(first_entry) {
                    Some(first) if first < self.cursor => Some(first),
                    _ => group
                        .and_then(|group| (0..group).rev().find(|&at| divider_at(at)))
                        .and_then(first_entry),
                }
            }
        };
        if let Some(target) = target {
            self.cursor = target;
        }
    }

    /// If the cursor is on a divider, moves it in `direction` to the first entry, wrapping around
    /// the ends of the list. It stays where it is if there are no entries.
    fn skip_dividers(&mut self, direction: Direction) {
        if self.dividers.is_none() {
            return;
        }
        let rows = self.rows();
        let len = rows.count();
        let is_entry = |at: u32| {
            rows.get(at)
                .is_some_and(|item| !self.is_divider_item(item.data))
        };
        let mut cursor = self.cursor;
        for _ in 0..len {
            if is_entry(cursor) {
                self.cursor = cursor;
                return;
            }
            cursor = match direction {
                Direction::Forward => (cursor + 1) % len,
                Direction::Backward => (cursor + len - 1) % len,
            };
        }
    }

    /// Counts the new dividers, and moves the cursor off a divider that arrived under it or
    /// that a new query put under it.
    pub(super) fn update_dividers(&mut self) {
        let Some(dividers) = &mut self.dividers else {
            return;
        };
        let snapshot = self.matcher.snapshot();
        let total = snapshot.item_count();
        for index in dividers.scanned..total {
            if let Some(item) = snapshot.get_item(index) {
                dividers.count += dividers.skips(item.data, &self.editor_data) as u32;
            }
        }
        dividers.scanned = total;
        self.skip_dividers(Direction::Forward);
    }

    /// The number of items that match the query and the number of items, without the dividers.
    pub(super) fn counts(&self) -> (u32, u32) {
        let snapshot = self.matcher.snapshot();
        let rows = self.rows();
        let Some(dividers) = &self.dividers else {
            return (rows.count(), snapshot.item_count());
        };
        // dividers have no text, so they only match while there's no query (or a negated one),
        // or while an entry of their group does
        let matching = if snapshot.pattern().is_empty() {
            dividers.count
        } else {
            rows.range(0..rows.count())
                .filter(|item| dividers.skips(item.data, &self.editor_data))
                .count() as u32
        };
        (
            rows.count().saturating_sub(matching),
            snapshot.item_count().saturating_sub(dividers.count),
        )
    }

    /// Move the cursor by a number of lines, either down (`Forward`) or up (`Backward`)
    pub fn move_by(&mut self, amount: u32, direction: Direction) {
        let len = self.rows().count();

        if len == 0 {
            // No results, can't move.
            return;
        }

        match direction {
            Direction::Forward => {
                self.cursor = self.cursor.saturating_add(amount) % len;
            }
            Direction::Backward => {
                self.cursor = self.cursor.saturating_add(len).saturating_sub(amount) % len;
            }
        }
        self.skip_dividers(direction);
    }

    /// Move the cursor down by exactly one page. After the last page comes the first page.
    pub fn page_up(&mut self) {
        self.move_by(self.completion_height as u32, Direction::Backward);
    }

    /// Move the cursor up by exactly one page. After the first page comes the last page.
    pub fn page_down(&mut self) {
        self.move_by(self.completion_height as u32, Direction::Forward);
    }

    /// Move the cursor to the first entry
    pub fn to_start(&mut self) {
        self.cursor = 0;
        self.skip_dividers(Direction::Forward);
    }

    /// Move the cursor to the last entry
    pub fn to_end(&mut self) {
        self.cursor = self.rows().count().saturating_sub(1);
        self.skip_dividers(Direction::Backward);
    }

    pub fn selection(&self) -> Option<&T> {
        self.rows()
            .get(self.cursor)
            .map(|item| item.data)
            .filter(|item| !self.is_divider_item(item))
    }
}
