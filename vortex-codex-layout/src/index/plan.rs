//! Planning the list: its entries, what each says after its name, and the scroll.

use std::collections::HashMap;

use crate::facts::Facts;
use crate::graph::{Graph, Kind, NodeId};
use crate::sections::{self, Section, SectionKind, Text};
use crate::text;

use super::{settled, Entry, IndexView};

/// The first item to show so that `marked` is shown, moving `scroll` as little as possible, never
/// past the end.
pub fn keep_visible(scroll: usize, marked: Option<usize>, capacity: usize, count: usize) -> usize {
    let capacity = capacity.max(1);
    if count <= capacity {
        return 0;
    }
    let last = count - capacity;
    let scroll = match marked {
        Some(marked) if marked < scroll => marked,
        Some(marked) if marked >= scroll + capacity => marked + 1 - capacity,
        _ => scroll,
    };
    scroll.min(last)
}

/// The list before it is placed.
pub(super) struct Draft {
    pub(super) sections: Vec<Section>,
    pub(super) entries: Vec<Entry>,
    pub(super) marked: Option<usize>,
    /// Where each entry of a relation lives (`.../auth/login.rs`), by its node.
    pub(super) places: HashMap<NodeId, String>,
    /// What each section says when it is empty, or while it still loads.
    pub(super) notes: Vec<Option<String>>,
    pub(super) note: Option<String>,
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
        return text::cut(&full, room);
    }
    let rest = full.chars().count() - place.chars().count();
    // (where it lives says more than how often)
    if rest + 8 > room {
        return text::cut(&text::trim_path(place, room), room);
    }
    joined(&text::trim_path(place, room - rest), label)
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

/// The rows of `sections`: each one's heading (if it has one) after an empty row, then its items.
/// An empty section is one row, or none when it has nothing to say.
fn entries_of(sections: &[Section], notes: &[Option<String>]) -> Vec<Entry> {
    let mut entries = Vec::new();
    // whether the last section was one row: the next such row goes right under it
    let mut short = false;
    let mut told: Vec<&str> = Vec::new();
    for (at, section) in sections.iter().enumerate() {
        let empty = section.is_empty();
        if empty && notes[at].is_none() && !section.kind.says_none() {
            continue;
        }
        match section.heading() {
            // (one row, of the section over it)
            Some(_) if section.kind == SectionKind::Named && section.items.is_empty() => {}
            // (closed: its row says what is in it)
            Some("") => {
                if !entries.is_empty() && !std::mem::replace(&mut short, true) {
                    entries.push(Entry::Blank);
                }
                entries.extend((0..section.len()).map(|index| Entry::Item(at, index)));
                continue;
            }
            Some(_) => {
                if !entries.is_empty() && !(empty && short) {
                    entries.push(Entry::Blank);
                }
                entries.push(Entry::Heading(at));
            }
            None if empty => entries.push(Entry::Note(at)),
            None => {}
        }
        short = empty;
        if let Some((_, more)) = notes[at].as_deref().and_then(|note| note.split_once('\n')) {
            // (once: the calls and the references often lack the same server)
            if empty && !told.contains(&more) {
                told.push(more);
                entries.extend((1..=more.lines().count()).map(|line| Entry::More(at, line)));
            }
        }
        entries.extend((0..section.len()).map(|index| Entry::Item(at, index)));
    }
    entries
}

/// The list of what is below `id`: its sections (in `order` where given), the notes of the empty
/// ones, and where each relation's entry lives.
pub(super) fn draft(
    graph: &Graph,
    facts: &Facts,
    view: &IndexView,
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
    if let Some(does) = view.does.as_ref().filter(|_| view.focus == id) {
        for section in &mut sections {
            match section.kind {
                SectionKind::Callers if !section.is_empty() => {
                    section.title = Some(does.called.clone());
                    section.total = Some(0);
                    if let Some(said) = &does.closed {
                        let row = Text {
                            sign: Some('▸'),
                            ..Text::new(&does.called, said)
                        };
                        *section = Section::of_texts(SectionKind::Callers, vec![row]);
                        section.title = Some(String::new());
                    }
                    section.said.extend(does.ways.iter().cloned());
                }
                SectionKind::Callees => {
                    *section = Section::of_texts(SectionKind::Does, does.rows.clone());
                    // (its rows are no places to count)
                    section.total = Some(0);
                }
                _ => {}
            }
        }
    }
    let named = sections.iter_mut().find(|s| s.kind == SectionKind::Named);
    if let Some(section) = named.filter(|section| !section.is_empty()) {
        let said = view.named.as_ref().filter(|(node, ..)| *node == id);
        match said {
            Some((_, title, true)) => section.title = Some(title.clone()),
            Some((_, title, false)) => {
                let row = Text::new(title, "");
                *section = Section::of_texts(SectionKind::Named, vec![row]);
            }
            None => *section = Section::new(SectionKind::Named, Vec::new()),
        }
    }
    if let Some(life) = view.life.as_ref().filter(|_| view.focus == id) {
        use SectionKind::{Callees, Callers, Members, References, TypeDefinition};
        let told = [Members, Callers, Callees, References];
        if let Some((_, own)) = &view.field {
            sections.clone_from(own);
        } else if graph.node(id).kind == Kind::Type {
            // (that of a field, which the graph has as the type's own)
            sections.retain(|section| section.kind != TypeDefinition);
        }
        sections.retain(|section| !told.contains(&section.kind) && !section.is_empty());
        sections.splice(0..0, life.iter().cloned());
    }
    let texts = view.texts.iter().filter(|(node, _)| *node == id);
    sections.extend(texts.map(|(_, section)| section.clone()));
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
    let note_of = |section: &Section| {
        let mut notes = view.notes.iter();
        let note = notes.find(|(node, kind, _)| *node == id && *kind == section.kind);
        note.map(|(_, _, note)| note.clone())
    };
    let notes: Vec<Option<String>> = sections.iter().map(note_of).collect();
    // a data or prose file says what it is above the files that change with it
    let data_file = graph.node(id).kind == Kind::File
        && !sections
            .iter()
            .any(|section| section.kind == SectionKind::Symbols);
    let note = (sections.is_empty() || data_file).then(|| sections::nothing_below(graph, id));
    let note = view.note.clone().or(note);
    Draft {
        entries: entries_of(&sections, &notes),
        marked: None,
        places: places(graph, id, &sections),
        sections,
        notes,
        note,
    }
}

/// `in 2 folios`.
pub fn in_folios(count: usize) -> String {
    match count {
        1 => "in 1 folio".to_string(),
        n => format!("in {n} folios"),
    }
}

/// Where the relations' entries that are in the repository (not packages) live, trimmed together
/// with `id` itself.
fn places(graph: &Graph, id: NodeId, sections: &[Section]) -> HashMap<NodeId, String> {
    let related: Vec<NodeId> = std::iter::once(id)
        .chain(
            sections
                .iter()
                .filter(|section| section.kind.is_relation())
                .flat_map(|section| section.items.iter().copied())
                .filter(|&node| graph.file_of(node).is_some()),
        )
        .collect();
    if related.len() < 2 {
        return HashMap::new();
    }
    let trimmed = sections::trimmed(graph, &related);
    let place = |(&node, path): (&NodeId, &String)| {
        let place = match graph.node(node).kind {
            // a file's folder: its name is already said
            Kind::File => path
                .rsplit_once('/')
                .map_or(String::new(), |(folder, _)| format!("{folder}/")),
            _ => path.clone(),
        };
        (node, place)
    };
    related.iter().zip(&trimmed).skip(1).map(place).collect()
}

/// What a row says of a node that is below the focus, its place being known: its lines of code, a
/// file's size, how many files are in a folder without code.
pub fn fact(graph: &Graph, id: NodeId) -> String {
    let node = graph.node(id);
    let lines = match node.kind {
        Kind::Repo | Kind::Folder | Kind::Dependency => graph.total_lines(id),
        Kind::File => node.lines as u64,
        // a constant's or a field's is one: not worth saying
        Kind::Type | Kind::Member => match node.lines {
            0 | 1 => return text::holds(graph, id).unwrap_or_default(),
            lines => lines as u64,
        },
    };
    match node.kind {
        _ if lines > 0 => format!("{} loc", text::count(lines)),
        Kind::Folder if node.unscanned => "not scanned".to_string(),
        Kind::Folder => {
            let files = |&&child: &&NodeId| graph.node(child).kind == Kind::File;
            match node.children.iter().filter(files).count() as u64 {
                0 => String::new(),
                files => text::plural(files, "file", "files"),
            }
        }
        Kind::File => text::size(node.bytes),
        _ => String::new(),
    }
}
