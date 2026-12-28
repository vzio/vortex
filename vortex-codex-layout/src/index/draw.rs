//! Drawing the Index: the path and the list placed on a sheet.

use crate::cards::{self, Facts};
use crate::graph::{Graph, Kind, NodeId};
use crate::layout::Rect;
use crate::sections::{Section, SectionKind, Text};

use super::{
    columns, digits, draft, fact, joined_cut, keep_visible, Column, Draft, Entry, Index, IndexView,
    Paint, Role, Sheet,
};

/// Draws the Index of `view`.
pub fn index(graph: &Graph, facts: &Facts, view: &IndexView) -> Index {
    let (width, height) = (view.width, view.height);
    let mut sheet = Sheet::new(width, height);
    let mut list = draft(graph, facts, view, view.focus, view.order.as_deref());
    list.marked = marked(&list, view);
    let (path, list_width, beside) = columns(width, view.holds());
    let mut drawn = Vec::new();
    if path > 0 {
        drawn.push(place_path(&mut sheet, graph, view, path));
    }
    drawn.push(place_list(&mut sheet, graph, list, path, list_width, view));
    let aside = |id: NodeId| facts.standing.is_aside(id).then_some(Paint::Aside);
    repaint(&mut sheet, &drawn, &[Paint::Name, Paint::Folder], aside);
    if !view.on_folio.is_empty() {
        let names = [Paint::Name, Paint::Folder, Paint::Aside];
        let on_folio = |id: NodeId| view.on_folio.contains(&id).then_some(Paint::Folio);
        repaint(&mut sheet, &drawn, &names, on_folio);
    }
    let x = path + list_width;
    let room = Rect::new(x as i32, 0, beside as i32, height as i32);
    Index {
        sheet,
        columns: drawn,
        beside: (beside > 0).then_some(room),
    }
}

/// The entry the cursor is on: a text, the cursor's node in its section, else anywhere (it moved
/// between sections), else the first item of its section (the cursor waits on the focus), else the
/// first of all.
fn marked(list: &Draft, view: &IndexView) -> Option<usize> {
    let position = |is: &dyn Fn(usize, usize) -> bool| {
        list.entries
            .iter()
            .position(|entry| matches!(entry, Entry::Item(s, i) if is(*s, *i)))
    };
    if let Some((section, index)) = view.text_cursor {
        let text = list.sections.get(section).and_then(|s| s.text(index));
        if text.is_some() {
            return position(&|s, i| (s, i) == (section, index));
        }
    }
    let section = view.cursor.map_or(0, |(section, _)| section);
    let holds = |s: usize, i: usize| {
        view.cursor
            .is_some_and(|(_, id)| list.sections[s].items.get(i) == Some(&id))
    };
    if view.waits && view.life.as_ref().is_some_and(Vec::is_empty) {
        // (it is told later than the sections after it)
        return None;
    }
    if view.waits {
        return position(&|s, _| s == section);
    }
    position(&|s, i| s == section && holds(s, i))
        .or_else(|| position(&holds))
        .or_else(|| position(&|s, _| s == section))
        .or_else(|| position(&|_, _| true))
}

/// Paints the cells of `from` in the rows of the items that `paint` has a paint for. The path is left
/// alone, but for the Folio's.
fn repaint(
    sheet: &mut Sheet,
    columns: &[Column],
    from: &[Paint],
    paint: impl Fn(NodeId) -> Option<Paint>,
) {
    for column in columns {
        for entry in column.shown.clone() {
            let (Some((_, id)), Some(rect)) = (column.item(entry), column.rect(entry)) else {
                continue;
            };
            let Some(paint) = paint(id) else {
                continue;
            };
            if column.role == Role::Crumbs && paint == Paint::Aside {
                continue;
            }
            let y = rect.y as usize;
            for x in rect.x as usize..(rect.right() as usize).min(sheet.width) {
                let glyph = sheet.get(x, y);
                if from.contains(&glyph.paint) {
                    sheet.put(x, y, glyph.ch, paint);
                }
            }
        }
    }
}

/// Places and draws the path: a line each, the repository first; when they are more than the rows,
/// the repository, `...`, then the nearest.
fn place_path(sheet: &mut Sheet, graph: &Graph, view: &IndexView, width: usize) -> Column {
    let focus = view.focus;
    // (a field has the last row)
    let field = view.field.as_ref().map(|(name, _)| name);
    let height = sheet.height - usize::from(field.is_some() && sheet.height > 3);
    let mut chain: Vec<NodeId> = graph.ancestors(focus).collect();
    chain.reverse();
    let count = chain.len();
    let start = if count > height && height >= 3 {
        count - (height - 2)
    } else {
        0
    };
    // each a cell further in than the one it is in, as long as that leaves room for its name
    let mut line = |id: NodeId, y: usize, depth: usize| {
        let x = 1 + depth.min(3);
        let room = width.saturating_sub(x + 1);
        let name = cards::cut(&cards::title(graph, id), room);
        sheet.text(x, y, &name, room, name_paint(graph, id));
    };
    let mut y = 0;
    if start > 0 {
        line(chain[0], 0, 0);
        y = 2;
    }
    let mut rects = Vec::new();
    for (depth, &id) in chain.iter().enumerate().skip(start).take(height) {
        line(id, y, depth);
        rects.push(Rect::new(0, y as i32, width as i32, 1));
        y += 1;
    }
    if start > 0 {
        sheet.text(1, 1, "...", width, Paint::Marker);
    }
    if let Some(name) = field.filter(|_| y < sheet.height) {
        let x = 1 + count.min(3);
        let room = width.saturating_sub(x + 1);
        sheet.text(x, y, &cards::cut(name, room), room, Paint::Text);
    }
    Column {
        role: Role::Crumbs,
        parent: focus,
        entries: (0..count).map(|index| Entry::Item(0, index)).collect(),
        sections: vec![Section::new(SectionKind::Children, chain)],
        note: None,
        x: 0,
        width,
        shown: start..start + rects.len(),
        rects,
        marked: count.checked_sub(1),
    }
}

/// Places and draws the list.
fn place_list(
    sheet: &mut Sheet,
    graph: &Graph,
    list: Draft,
    x: usize,
    width: usize,
    view: &IndexView,
) -> Column {
    let count = list.entries.len();
    let top = usize::from(list.note.is_some());
    if let Some(note) = &list.note {
        sheet.text(x + 1, 0, note, width.saturating_sub(2), Paint::Text);
    }
    let room = sheet.height.saturating_sub(top);
    let cut = count > room;
    // the last row says how many more there are
    let capacity = if cut { room.saturating_sub(1) } else { room };
    let shown = match cut {
        false => 0..count,
        true => {
            let start = scroll(&list, view.scroll, capacity);
            start..(start + capacity).min(count)
        }
    };
    let mut rects = Vec::new();
    for (row, entry) in list.entries[shown.clone()].iter().enumerate() {
        let y = top + row;
        rects.push(Rect::new(x as i32, y as i32, width as i32, 1));
        row_of(sheet, graph, &list, *entry, x, y, width);
    }
    if cut && sheet.height > 0 {
        let last = sheet.height - 1;
        let more = match (shown.start, count - shown.end) {
            (0, below) => format!("v {below} more"),
            (above, 0) => format!("^ {above} more"),
            (above, below) => format!("^ {above}  v {below} more"),
        };
        sheet.text(x + 1, last, &more, width.saturating_sub(2), Paint::Marker);
        if let Some(Entry::Item(section, index)) = list.marked.map(|marked| list.entries[marked]) {
            let position = format!("{} / {}", index + 1, list.sections[section].len());
            let length = position.chars().count();
            if more.chars().count() + length + 3 <= width {
                sheet.text(
                    x + width - 1 - length,
                    last,
                    &position,
                    length,
                    Paint::Marker,
                );
            }
        }
    }
    Column {
        role: Role::Middle,
        parent: view.focus,
        sections: list.sections,
        entries: list.entries,
        note: list.note,
        x,
        width,
        shown,
        rects,
        marked: list.marked,
    }
}

/// The first entry to show: what the cursor can't go on, the headings and the empty sections beside
/// its item, comes into sight with it: else the last ones never would.
fn scroll(list: &Draft, from: usize, capacity: usize) -> usize {
    let count = list.entries.len();
    let item = |entry: &usize| matches!(list.entries.get(*entry), None | Some(Entry::Item(..)));
    let below = list
        .marked
        .map(|at| (at + 1..).find(item).unwrap_or(at + 1) - 1);
    let above = list
        .marked
        .map(|at| (0..at).rev().find(item).map_or(0, |entry| entry + 1));
    [below, above, list.marked]
        .into_iter()
        .fold(from, |from, entry| {
            keep_visible(from, entry, capacity, count)
        })
}

fn name_paint(graph: &Graph, id: NodeId) -> Paint {
    match graph.node(id).kind {
        Kind::Repo | Kind::Folder => Paint::Folder,
        _ => Paint::Name,
    }
}

/// Draws a row: ` name            fact  12`.
fn row_of(
    sheet: &mut Sheet,
    graph: &Graph,
    list: &Draft,
    entry: Entry,
    x: usize,
    y: usize,
    width: usize,
) {
    let room = width.saturating_sub(2);
    let left = x + 1;
    let (section, index) = match entry {
        Entry::Blank => return,
        Entry::Heading(section) => {
            let of = &list.sections[section];
            let mut at = left;
            let heading = of.heading().unwrap_or_default();
            at += sheet.text(at, y, &cards::cut(heading, room), room, Paint::Heading);
            let note = list.notes[section].as_deref();
            let note = note.and_then(|note| note.lines().next());
            let said = match (of.is_empty(), note) {
                (true, note) => note.unwrap_or("none found").to_string(),
                // (one row that says that there is nothing to name)
                (false, None) if of.total == Some(0) => String::new(),
                (false, None) => of.count().to_string(),
                (false, Some(note)) => format!("{}  {note}", of.count()),
            };
            let room = (left + room).saturating_sub(at + 2);
            sheet.text(at + 2, y, &cards::cut(&said, room), room, Paint::Text);
            return;
        }
        Entry::Note(section) => {
            let note = list.notes[section].as_deref();
            let note = note.and_then(|note| note.lines().next());
            let note = note.unwrap_or("none found");
            sheet.text(left, y, &cards::cut(note, room), room, Paint::Text);
            return;
        }
        Entry::More(section, line) => {
            let note = list.notes[section].as_deref().unwrap_or_default();
            let line = note.lines().nth(line).unwrap_or_default();
            sheet.text(
                left + 2,
                y,
                &cards::cut(line, room.saturating_sub(2)),
                room.saturating_sub(2),
                Paint::Text,
            );
            return;
        }
        Entry::Item(section, index) => (section, index),
    };
    let of = &list.sections[section];
    if let Some(text) = of.text(index).filter(|text| text.sign.is_some()) {
        code_row(sheet, text, (x, y, width));
        if of.len() > 1 {
            let number = (index + 1).to_string();
            let x = x + width - 1 - number.len();
            sheet.text(x, y, &number, number.len(), Paint::Number);
        }
        return;
    }
    if let (SectionKind::Life(_), Some(text)) = (of.kind, of.text(index)) {
        let paint = if text.by_name {
            Paint::Aside
        } else {
            Paint::Name
        };
        let room = room.saturating_sub(digits(of.len()) + 1);
        // the names of a section in a column, what is said of them in the next one
        let long = |text: &Text| text.title.chars().count();
        let names = of.texts.iter().map(long).max().unwrap_or(0);
        let column = names.min(room * 11 / 20);
        let said = match text.line.is_empty() {
            true => 0,
            false => (text.line.chars().count() + 2).min(room - column),
        };
        let name = cards::cut(&text.title, room - said);
        let written = sheet.text(left, y, &name, room, paint);
        let from = (written.max(column) + 2).min(room);
        let line = cards::cut(&text.line, room - from);
        sheet.text(left + from, y, &line, room - from, Paint::Text);
        if of.len() > 1 {
            let number = (index + 1).to_string();
            let edge = left + width.saturating_sub(2);
            sheet.text(edge - number.len(), y, &number, number.len(), Paint::Number);
        }
        return;
    }
    // the number, at the edge
    let digits = digits(of.len());
    let number = (index + 1).to_string();
    let edge = left + room;
    let room = room.saturating_sub(digits + 1);
    sheet.text(
        edge - number.len().min(edge),
        y,
        &number,
        digits,
        Paint::Number,
    );
    let (title, paint, said) = match (of.text(index), of.items.get(index)) {
        (Some(text), _) => (text.title.clone(), Paint::Name, Said::Fact(&text.line)),
        (None, Some(&id)) => {
            let label = of.label(id).unwrap_or_default();
            let place = list.places.get(&id).filter(|_| of.kind.is_relation());
            let said = match place {
                Some(place) => Said::Place(place, label),
                None => Said::Fact(label),
            };
            (cards::title(graph, id), name_paint(graph, id), said)
        }
        (None, None) => return,
    };
    let own_said = |id: &NodeId| of.said.get(id).filter(|_| of.texts.is_empty());
    if let Some(said) = of.items.get(index).and_then(own_said) {
        // the names in a column, what is said of them in the next one
        let long = |id: &NodeId| cards::title(graph, *id).chars().count();
        let names = of.items.iter().filter(|id| own_said(id).is_some());
        let column = names.map(long).max().unwrap_or(0).min(room * 2 / 5);
        let name = cards::cut(&title, column);
        sheet.text(left, y, &name, column, paint);
        let rest = room.saturating_sub(column + 2);
        let said = cards::cut(said, rest);
        sheet.text(left + column + 2, y, &said, rest, Paint::Text);
        return;
    }
    // the name, whole if it can be; what is said of it in what is left
    let name = cards::cut(&title, room);
    let written = sheet.text(left, y, &name, room, paint);
    let rest = room.saturating_sub(written + 1);
    if rest < 4 {
        return;
    }
    let own = of.items.get(index).filter(|_| !of.kind.is_relation());
    let said = match said {
        Said::Place(place, label) => joined_cut(place, label, rest),
        Said::Fact("") => own.map(|&id| fact(graph, id)).unwrap_or_default(),
        Said::Fact(fact) => cards::cut(fact, rest),
    };
    let length = said.chars().count();
    if length <= rest {
        sheet.text(left + room - length, y, &said, length, Paint::Text);
    }
}

/// A line of code, after the sign that says whether it opens.
fn code_row(sheet: &mut Sheet, text: &Text, (x, y, width): (usize, usize, usize)) {
    let from = x + text.depth * 2;
    let end = (x + width).saturating_sub(4);
    let sign = text.sign.unwrap_or(' ');
    if sign != ' ' {
        sheet.put(from, y, sign, Paint::Marker);
    }
    let mut at = from + 2;
    for (place, ch) in text.title.char_indices().take_while(|_| end > from) {
        if at > end {
            break;
        }
        let paint = text.paints.iter().find(|(span, _)| span.contains(&place));
        sheet.put(at, y, ch, paint.map_or(Paint::Name, |(_, paint)| *paint));
        at += 1;
    }
    if !text.line.is_empty() && at + 6 < end {
        let line = cards::cut(&text.line, end + 1 - (at + 2));
        sheet.text(at + 2, y, &line, line.chars().count(), Paint::Text);
    }
}

/// What a row says after its name.
enum Said<'a> {
    /// Where it lives, and its label.
    Place(&'a str, &'a str),
    /// Its label, else nothing: a fact of the node.
    Fact(&'a str),
}
