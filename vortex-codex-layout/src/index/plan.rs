//! Planning a column: the drafts of its entries, their texts, rows and tier, and the scroll.

use crate::cards::{self, Facts, MAX_LINES};
use crate::graph::{Graph, Kind, NodeId};
use crate::sections::{self, Section, SectionKind};

use super::{
    compact_line, digits, full_lines_of, offered_lines, settled, text_block, Entry, IndexView,
    Role, Tier, CRUMBS_WIDTH, GAP, MIDDLE_WIDTH, RIGHT_WIDTH,
};

/// The first item to show so that `marked` is shown, moving `scroll` as little as possible, in
/// steps of `step` items (a whole sub-column when there are several), never past the end.
pub fn keep_visible(
    scroll: usize,
    marked: Option<usize>,
    capacity: usize,
    step: usize,
    count: usize,
) -> usize {
    let (capacity, step) = (capacity.max(1), step.max(1));
    if count <= capacity {
        return 0;
    }
    let last = (count - capacity).div_ceil(step) * step;
    let mut scroll = (scroll / step * step).min(last);
    if let Some(marked) = marked {
        if marked < scroll {
            scroll = marked / step * step;
        } else if marked >= scroll + capacity {
            scroll = (marked + 1 - capacity).div_ceil(step) * step;
        }
    }
    scroll.min(last)
}

/// A column's tier, its entries' rows and how many sub-columns it may use.
pub(super) struct Plan {
    pub(super) tier: Tier,
    /// Rows each entry takes (an item's top border and its content rows; a closing border
    /// after a section's last card is counted apart).
    pub(super) rows: Vec<usize>,
    pub(super) sub_columns: usize,
    /// Entries per sub-column.
    pub(super) capacity: usize,
    /// Cut short: a row above and a row below for the arrows and the position.
    pub(super) cut: bool,
}

/// A column before it is placed.
pub(super) struct Draft {
    pub(super) role: Role,
    pub(super) parent: NodeId,
    pub(super) sections: Vec<Section>,
    pub(super) entries: Vec<Entry>,
    pub(super) marked: Option<usize>,
    /// Content rows of each entry's full card (items only).
    pub(super) full: Vec<usize>,
    /// Where each entry of a relation lives (`.../auth/login.rs`), empty for the others.
    pub(super) places: Vec<String>,
    /// What each entry says after its place (`7 of 12 commits`), mostly empty.
    pub(super) labels: Vec<String>,
    /// What each entry of what a package offers says ([`offered_lines`]), empty for the others.
    pub(super) offered: Vec<Vec<String>>,
    /// What each section says when empty.
    pub(super) notes: Vec<String>,
    /// What each section with entries says after its heading (`loading...`).
    pub(super) more: Vec<Option<String>>,
    pub(super) note: Option<String>,
}

/// A section's heading as drawn: `Imports (3)`, or the heading alone while it is empty; what
/// it says while it still loads after it (`References (12) loading...`).
pub(super) fn heading_text(section: &Section, more: Option<&str>) -> String {
    let heading = section.kind.heading().unwrap_or_default();
    let heading = match section.len() {
        0 => heading.to_string(),
        _ => format!("{heading} ({})", section.count()),
    };
    match more {
        Some(more) if !section.is_empty() => format!("{heading} {more}"),
        _ => heading,
    }
}

/// An entry's place and label together: `src/, (cycle dependency)` reads `src/ (cycle
/// dependency)`, `.../auth/login.rs, line 42`.
fn joined(place: &str, label: &str) -> String {
    match (place.is_empty(), label.is_empty()) {
        (_, true) => place.to_string(),
        (true, false) => label.to_string(),
        (false, false) if label.starts_with('(') => format!("{place} {label}"),
        (false, false) => format!("{place}, {label}"),
    }
}

/// [`joined`] in `room` characters: the place cut at a folder to leave the label whole.
pub(super) fn joined_cut(place: &str, label: &str, room: usize) -> String {
    let full = joined(place, label);
    if full.chars().count() <= room || place.is_empty() {
        return cards::cut(&full, room);
    }
    let rest = full.chars().count() - place.chars().count();
    if rest >= room {
        return cards::cut(&full, room);
    }
    joined(&cards::trim_path(place, room - rest), label)
}

/// A note of several lines on one: its first line (why), `: `, the next ones (what to do).
pub fn one_line(note: &str) -> String {
    let mut lines = note.lines();
    let first = lines.next().unwrap_or("");
    let rest: Vec<&str> = lines.collect();
    if rest.is_empty() {
        first.to_string()
    } else {
        format!("{first}: {}", rest.join(" "))
    }
}

/// The entries of `sections`: each one's heading (if it has one), then its items, or a note
/// when it has none.
fn entries_of(sections: &[Section]) -> Vec<Entry> {
    let mut entries = Vec::new();
    for (at, section) in sections.iter().enumerate() {
        if section.kind.heading().is_some() {
            entries.push(Entry::Heading(at));
        }
        if section.is_empty() {
            entries.push(Entry::Note(at));
        }
        entries.extend((0..section.len()).map(|index| Entry::Item(at, index)));
    }
    entries
}

/// The column of what is below `id`: its sections (in `order` where given), the notes of the
/// empty ones, where each relation's entry lives, and its items' full cards' rows.
pub(super) fn draft(
    graph: &Graph,
    facts: &Facts,
    view: &IndexView,
    role: Role,
    id: NodeId,
    order: Option<&[Vec<NodeId>]>,
) -> Draft {
    let mut sections = sections::sections(graph, facts, id);
    sections.retain(|section| !view.absent.contains(&(id, section.kind)));
    if let Some(order) = order {
        for (section, held) in sections.iter_mut().zip(order) {
            // what a package offers has its own order
            if !section.offered {
                section.items = settled(graph, facts, std::mem::take(&mut section.items), held);
            }
        }
    }
    for (_, section) in view.texts.iter().filter(|(node, _)| *node == id) {
        match section.kind {
            // in the place of the symbols that are still coming
            SectionKind::Seen if !sections.is_empty() => sections[0] = section.clone(),
            _ => sections.push(section.clone()),
        }
    }
    if !view.in_folios.is_empty() {
        // what Folio documents mention says so after its name, where nothing else is said
        for section in sections.iter_mut().filter(|s| !s.kind.is_relation()) {
            for &item in &section.items {
                let Some((_, count)) = view.in_folios.iter().find(|(node, _)| *node == item) else {
                    continue;
                };
                section
                    .labels
                    .entry(item)
                    .or_insert_with(|| in_folios(*count));
            }
        }
    }
    text_draft(graph, facts, view, role, id, sections)
}

/// `in 2 folios`.
pub fn in_folios(count: usize) -> String {
    match count {
        1 => "in 1 folio".to_string(),
        n => format!("in {n} folios"),
    }
}

/// The column of `sections`, below `id`.
pub(super) fn text_draft(
    graph: &Graph,
    facts: &Facts,
    view: &IndexView,
    role: Role,
    id: NodeId,
    sections: Vec<Section>,
) -> Draft {
    let entries = entries_of(&sections);
    let note_of = |section: &Section| {
        view.notes
            .iter()
            .find(|(node, kind, _)| *node == id && *kind == section.kind)
            .map(|(_, _, note)| note.clone())
    };
    let notes = sections
        .iter()
        .map(|section| note_of(section).unwrap_or_else(|| "none".to_string()))
        .collect();
    let more = sections
        .iter()
        .map(|section| note_of(section).map(|note| one_line(&note)))
        .collect();
    // the places of the relations' entries in the repository (not packages), trimmed together
    // with the node itself
    let in_repository = |node: NodeId| graph.file_of(node).is_some();
    let related: Vec<NodeId> = std::iter::once(id)
        .chain(
            sections
                .iter()
                .filter(|section| section.kind.is_relation())
                .flat_map(|section| section.items.iter().copied())
                .filter(|&node| in_repository(node)),
        )
        .collect();
    let trimmed = if related.len() > 1 {
        sections::trimmed(graph, &related)
    } else {
        Vec::new()
    };
    let mut place_of = std::collections::HashMap::new();
    for (&node, path) in related.iter().zip(&trimmed).skip(1) {
        let place = if graph.node(node).kind == Kind::File {
            // a file's folder: its name is already said
            path.rsplit_once('/')
                .map_or(String::new(), |(folder, _)| format!("{folder}/"))
        } else {
            path.clone()
        };
        place_of.insert(node, place);
    }
    let mut full = Vec::with_capacity(entries.len());
    let mut places = Vec::with_capacity(entries.len());
    let mut labels = Vec::with_capacity(entries.len());
    let mut offered = vec![Vec::new(); entries.len()];
    for (at, entry) in entries.iter().enumerate() {
        let Entry::Item(section, index) = *entry else {
            full.push(0);
            places.push(String::new());
            labels.push(String::new());
            continue;
        };
        let Some(&item) = sections[section].items.get(index) else {
            // a text: its title, then its line
            full.push(1);
            places.push(String::new());
            labels.push(String::new());
            continue;
        };
        let place = if sections[section].kind.is_relation() {
            place_of.get(&item).cloned().unwrap_or_default()
        } else {
            String::new()
        };
        let label = sections[section]
            .label(item)
            .unwrap_or_default()
            .to_string();
        let said = !place.is_empty() || !label.is_empty();
        let lines = if sections[section].offered {
            offered[at] = offered_lines(graph, item);
            offered[at].len()
        } else {
            full_lines_of(graph, facts, item).len()
        };
        let lines = lines + usize::from(said);
        full.push(lines.clamp(1, MAX_LINES));
        places.push(place);
        labels.push(label);
    }
    // a data or prose file says what it is above the files that change with it
    let data_file = graph.node(id).kind == Kind::File
        && !sections
            .iter()
            .any(|section| section.kind == SectionKind::Symbols);
    let note = (sections.is_empty() || data_file && sections[0].kind != SectionKind::Seen).then(|| sections::nothing_below(graph, id));
    Draft {
        role,
        parent: id,
        sections,
        entries,
        marked: None,
        full,
        places,
        labels,
        offered,
        notes,
        more,
        note,
    }
}

/// The rows of each entry in `tier`, and the rows of the whole column.
fn rows(draft: &Draft, tier: Tier) -> (Vec<usize>, usize) {
    let rows: Vec<usize> = draft
        .entries
        .iter()
        .enumerate()
        .map(|(at, entry)| match (entry, tier) {
            (Entry::Item(..), Tier::Full) => 1 + draft.full[at],
            (Entry::Item(..), Tier::Compact) => 2,
            (Entry::Note(section), Tier::Full | Tier::Compact) => {
                draft.notes[*section].lines().count().max(1)
            }
            _ => 1,
        })
        .collect();
    let closings = match tier {
        Tier::Block => 0,
        _ => draft
            .sections
            .iter()
            .filter(|section| !section.is_empty())
            .count(),
    };
    let total = rows.iter().sum::<usize>() + closings + usize::from(draft.note.is_some());
    (rows, total)
}

/// The richest tier whose cards fit the column in `height` rows; else blocks.
pub(super) fn tier_of(draft: &Draft, height: usize) -> Tier {
    [Tier::Full, Tier::Compact]
        .into_iter()
        .find(|&tier| rows(draft, tier).1 <= height)
        .unwrap_or(Tier::Block)
}

/// The plan of a column in `tier`: cards in one column; blocks in at most `most` sub-columns
/// (they are the overflow), else in all of them, cut short.
pub(super) fn plan(draft: &Draft, tier: Tier, height: usize, most: usize) -> Plan {
    let (rows, _) = rows(draft, tier);
    let (count, most) = (draft.entries.len(), most.max(1));
    if tier != Tier::Block {
        return Plan {
            tier,
            rows,
            sub_columns: 1,
            capacity: count.max(1),
            cut: false,
        };
    }
    let needed = count.div_ceil(height.max(1)).max(1);
    if needed <= most {
        return Plan {
            tier,
            rows,
            sub_columns: needed,
            capacity: count.div_ceil(needed).max(1),
            cut: false,
        };
    }
    Plan {
        tier,
        rows,
        sub_columns: most,
        capacity: height.saturating_sub(2).max(1),
        cut: true,
    }
}

/// An entry as drawn: its node, and what the draft says of it.
pub(super) struct Said<'a> {
    pub(super) id: NodeId,
    pub(super) place: &'a str,
    pub(super) label: &'a str,
    /// What a package says of it, when it offers it.
    offered: &'a [String],
}

impl Draft {
    /// Entry `at`, the node `id`.
    pub(super) fn said(&self, at: usize, id: NodeId) -> Said<'_> {
        Said {
            id,
            place: &self.places[at],
            label: &self.labels[at],
            offered: &self.offered[at],
        }
    }
}

impl Said<'_> {
    /// Whether it says where it lives, or has a label.
    pub(super) fn is_placed(&self) -> bool {
        !self.place.is_empty() || !self.label.is_empty()
    }

    /// Whether a package offers it.
    pub(super) fn is_offered(&self) -> bool {
        !self.offered.is_empty()
    }

    /// What a package's entry says on one line: its label, then its signature (a module's
    /// documentation: it has none).
    fn offered_line(&self, graph: &Graph) -> Option<String> {
        let offered = graph.node(self.id).offered.as_ref();
        let unsigned = offered.filter(|offered| offered.signature.is_none());
        let doc = unsigned.and_then(|offered| offered.doc.as_ref());
        let first = doc.or(self.offered.first())?;
        Some(joined(self.label, first))
    }
}

/// The line of an item as a block: where a relation's entry lives and its label, else what
/// says most of it.
pub(super) fn block_text(graph: &Graph, facts: &Facts, said: &Said) -> String {
    if let Some(line) = said.offered_line(graph) {
        format!("{} - {line}", cards::title(graph, said.id))
    } else if !said.is_placed() {
        cards::block_line(graph, facts, said.id)
    } else {
        let line = joined(said.place, said.label);
        format!("{} - {line}", cards::title(graph, said.id))
    }
}

/// A compact card's line: where a relation's entry lives and its label, else
/// [`compact_line`].
pub(super) fn compact_text(graph: &Graph, said: &Said) -> String {
    if let Some(line) = said.offered_line(graph) {
        line
    } else if !said.is_placed() {
        compact_line(graph, said.id)
    } else {
        joined(said.place, said.label)
    }
}

/// A full card's lines: where a relation's entry lives (and its label) first.
pub(super) fn full_text(graph: &Graph, facts: &Facts, said: &Said) -> Vec<String> {
    let mut lines = Vec::new();
    if said.is_placed() {
        lines.push(joined(said.place, said.label));
    }
    match said.offered {
        [] => lines.extend(full_lines_of(graph, facts, said.id)),
        offered => lines.extend(offered.iter().cloned()),
    }
    lines
}

/// The width a column's text needs in `tier`.
pub(super) fn need(graph: &Graph, facts: &Facts, draft: &Draft, tier: Tier) -> usize {
    let length = |text: &str| text.chars().count();
    let mut widest = draft.note.as_deref().map_or(0, length);
    for (at, entry) in draft.entries.iter().enumerate() {
        let width = match *entry {
            Entry::Heading(section) => length(&heading_text(
                &draft.sections[section],
                draft.more[section].as_deref(),
            )),
            Entry::Note(section) => match tier {
                Tier::Block => 2 + length(&one_line(&draft.notes[section])),
                _ => 2 + draft.notes[section].lines().map(length).max().unwrap_or(0),
            },
            Entry::Item(section, index) if draft.sections[section].text(index).is_some() => {
                let text = draft.sections[section].text(index).expect("a text");
                let digits = digits(draft.sections[section].len());
                match tier {
                    Tier::Block => digits + 3 + length(&text_block(text)),
                    _ => (digits + 5 + length(&text.title)).max(4 + length(&text.line)),
                }
            }
            Entry::Item(section, index) => {
                let id = draft.sections[section].items[index];
                let digits = digits(draft.sections[section].len());
                let said = draft.said(at, id);
                match tier {
                    Tier::Block => digits + 3 + length(&block_text(graph, facts, &said)),
                    Tier::Compact => (digits + 5 + length(&cards::title(graph, id)))
                        .max(4 + length(&compact_text(graph, &said))),
                    Tier::Full => full_text(graph, facts, &said)
                        .iter()
                        .take(draft.full[at])
                        .map(|line| 4 + length(line))
                        .fold(digits + 5 + length(&cards::title(graph, id)), usize::max),
                }
            }
        };
        widest = widest.max(width);
    }
    widest
}

/// The breadcrumbs: the repository down to `focus`, each one line with its whole name.
pub(super) fn crumbs_draft(graph: &Graph, focus: NodeId) -> Draft {
    let mut chain: Vec<NodeId> = graph.ancestors(focus).collect();
    chain.reverse();
    let entries = (0..chain.len())
        .map(|index| Entry::Item(0, index))
        .collect();
    let count = chain.len();
    Draft {
        role: Role::Crumbs,
        parent: focus,
        sections: vec![Section::new(SectionKind::Children, chain)],
        entries,
        marked: count.checked_sub(1),
        full: vec![0; count],
        places: vec![String::new(); count],
        labels: vec![String::new(); count],
        offered: vec![Vec::new(); count],
        notes: vec![String::new()],
        more: vec![None],
        note: None,
    }
}

/// The breadcrumbs' width: the longest name with its mark.
pub(super) fn crumbs_need(graph: &Graph, draft: &Draft) -> usize {
    draft.sections[0]
        .items
        .iter()
        .map(|&id| 2 + cards::title(graph, id).chars().count())
        .max()
        .unwrap_or(0)
}

/// The widths of the breadcrumbs, the middle and the right column on a screen `width` wide:
/// each its need, narrowed to its least when they don't fit (the right column first, then the
/// breadcrumbs, then the middle), then left out (the right column, then the breadcrumbs).
pub(super) fn fit(
    width: usize,
    crumbs: usize,
    middle: usize,
    right: Option<usize>,
) -> (Option<usize>, usize, Option<usize>) {
    let total = |crumbs: Option<usize>, middle: usize, right: Option<usize>| {
        crumbs.map_or(0, |c| c + GAP) + middle + right.map_or(0, |r| r + GAP)
    };
    let (mut crumbs, mut middle, mut right) = (Some(crumbs), middle, right);
    let mut over = total(crumbs, middle, right).saturating_sub(width);
    let narrow = |value: &mut usize, least: usize, over: &mut usize| {
        let by = value.saturating_sub(least).min(*over);
        *value -= by;
        *over -= by;
    };
    if let Some(right) = right.as_mut() {
        narrow(right, RIGHT_WIDTH.0, &mut over);
    }
    if let Some(crumbs) = crumbs.as_mut() {
        narrow(crumbs, CRUMBS_WIDTH.0, &mut over);
    }
    narrow(&mut middle, MIDDLE_WIDTH.0, &mut over);
    if total(crumbs, middle, right) > width {
        right = None;
    }
    if total(crumbs, middle, right) > width {
        crumbs = None;
    }
    (crumbs, middle.min(width), right)
}
