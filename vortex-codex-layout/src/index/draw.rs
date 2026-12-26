//! Drawing the Index: the columns placed on a sheet.

use crate::cards::{self, Facts, BLIP};
use crate::graph::{Graph, Kind, NodeId};
use crate::layout::Rect;
use crate::sections::{Section, SectionKind, Text};

use super::{
    block_text, compact_text, crumbs_draft, crumbs_need, digits, draft, fit, full_text,
    heading_text, joined_cut, keep_visible, need, number, one_line, plan, text_draft, tier_of,
    Column, Draft, Entry, Index, IndexView, Paint, Plan, Role, Sheet, Tier, CRUMBS_WIDTH, GAP,
    MIDDLE_WIDTH, MINIMAP_MIN, RIGHT_WIDTH,
};

/// Draws the Index of `view`.
pub fn index(graph: &Graph, facts: &Facts, view: &IndexView) -> Index {
    let (width, height) = (view.width, view.height);
    let mut sheet = Sheet::new(width, height);

    // the current level, its cursor, what is below the cursor
    let mut middle = draft(
        graph,
        facts,
        view,
        Role::Middle,
        view.focus,
        view.order.as_deref(),
    );
    let at = |section: usize, id: NodeId| {
        middle.entries.iter().position(|entry| {
            matches!(entry, Entry::Item(s, i) if *s == section && middle.sections[*s].items.get(*i) == Some(&id))
        })
    };
    let on_text = view
        .text_cursor
        .filter(|&(section, index)| {
            middle
                .sections
                .get(section)
                .is_some_and(|s| s.text(index).is_some())
        })
        .and_then(|(section, index)| {
            middle
                .entries
                .iter()
                .position(|entry| *entry == Entry::Item(section, index))
        });
    middle.marked = on_text.or_else(|| {
        view.cursor
            .and_then(|(section, id)| {
                // the cursor's node in its section, else anywhere (it moved between sections)
                at(section, id)
                    .or_else(|| (0..middle.sections.len()).find_map(|section| at(section, id)))
            })
            .or_else(|| {
                // the cursor's section's first item (the cursor waits on the focus), else the first
                let section = view.cursor.map_or(0, |(section, _)| section);
                let first_in = |wanted: Option<usize>| {
                    middle.entries.iter().position(|entry| match entry {
                        Entry::Item(section, _) => wanted.is_none_or(|wanted| *section == wanted),
                        _ => false,
                    })
                };
                first_in(Some(section)).or_else(|| first_in(None))
            })
    });
    let cursor = middle.marked.and_then(|entry| match middle.entries[entry] {
        Entry::Item(section, index) => middle.sections[section].items.get(index).copied(),
        _ => None,
    });
    let symbol = |id: NodeId| {
        matches!(graph.node(id).kind, Kind::Type | Kind::Member)
            && !crate::sections::in_package(graph, id)
    };
    let kind = middle.marked.and_then(|entry| match middle.entries[entry] {
        Entry::Item(section, _) => Some(middle.sections[section].kind),
        _ => None,
    });
    let code = view.code
        && match cursor {
            Some(id) => symbol(id) || kind == Some(SectionKind::References),
            // a place where the name is written; nothing there: the code of the level itself
            None => matches!(kind, Some(SectionKind::NamedIn | SectionKind::Seen)) || symbol(view.focus),
        };
    // (the header says where one is: on a narrow screen the path gives its room to the code)
    let no_path = view.code
        && width < 100
        && (symbol(view.focus) || graph.node(view.focus).kind == Kind::File);
    let right = match cursor {
        Some(_) if code => None,
        Some(cursor) => Some(draft(graph, facts, view, Role::Right, cursor, None)),
        // a text: what is below it
        None if on_text.is_some() && !view.outline.is_empty() => {
            let outline = Section::of_texts(SectionKind::Outline, view.outline.clone());
            Some(text_draft(
                graph,
                facts,
                view,
                Role::Right,
                view.focus,
                vec![outline],
            ))
        }
        None => None,
    };
    let crumbs = crumbs_draft(graph, view.focus);

    // the widths: each column its need; the minimap the rest when it is enough, less what the
    // middle column's sub-columns take of it
    let middle_tier = tier_of(&middle, height);
    let right_tier = right.as_ref().map(|right| tier_of(right, height));
    let clamp = |need: usize, (least, most): (usize, usize)| need.clamp(least, most);
    let (crumbs_width, mut middle_width, mut right_width) = fit(
        width,
        match no_path {
            true => 0,
            false => clamp(crumbs_need(graph, &crumbs), CRUMBS_WIDTH),
        },
        match code {
            true => {
                let path = match no_path {
                    true => 0,
                    false => clamp(crumbs_need(graph, &crumbs), CRUMBS_WIDTH),
                };
                let most = width.saturating_sub(path + if width < 100 { 54 } else { 70 });
                need(graph, facts, &middle, middle_tier)
                    .clamp(MIDDLE_WIDTH.0, most.clamp(MIDDLE_WIDTH.0, MIDDLE_WIDTH.1))
            }
            false => clamp(need(graph, facts, &middle, middle_tier), MIDDLE_WIDTH),
        },
        right
            .as_ref()
            .zip(right_tier)
            .map(|(right, tier)| clamp(need(graph, facts, right, tier), RIGHT_WIDTH)),
    );
    let crumbs_width = crumbs_width.filter(|_| !no_path);
    let used =
        crumbs_width.map_or(0, |c| c + GAP) + middle_width + right_width.map_or(0, |r| r + GAP);
    let mut rest = width.saturating_sub(used);
    let minimap = !code && view.minimap && rest >= MINIMAP_MIN + GAP;
    let reserve = match code {
        true => rest.min(80),
        false if minimap => MINIMAP_MIN + GAP,
        false => 0,
    };
    let most = 1 + (rest - reserve) / (middle_width + GAP);
    let middle_plan = plan(&middle, middle_tier, height, most);
    rest -= (middle_plan.sub_columns - 1) * (middle_width + GAP);
    if !minimap && !code {
        // without the minimap, what is left widens the columns
        if middle_plan.sub_columns == 1 {
            let wider = rest.min(MIDDLE_WIDTH.1.saturating_sub(middle_width));
            middle_width += wider;
            rest -= wider;
        }
        if let Some(right_width) = right_width.as_mut() {
            let wider = rest.min(RIGHT_WIDTH.1.saturating_sub(*right_width));
            *right_width += wider;
        }
    }

    let mut columns = Vec::new();
    let mut x = 0;
    if let Some(crumbs_width) = crumbs_width {
        columns.push(place_crumbs(&mut sheet, graph, crumbs, crumbs_width));
        x += crumbs_width + GAP;
    }
    let sub_columns = middle_plan.sub_columns;
    columns.push(place(
        &mut sheet,
        graph,
        facts,
        middle,
        middle_plan,
        x,
        middle_width,
        view.scroll,
    ));
    x += sub_columns * (middle_width + GAP) - GAP;
    if let (Some(right), Some(tier), Some(right_width)) = (right, right_tier, right_width) {
        let plan = plan(&right, tier, height, 1);
        columns.push(place(
            &mut sheet,
            graph,
            facts,
            right,
            plan,
            x + GAP,
            right_width,
            0,
        ));
        x += GAP + right_width;
    }
    let minimap = minimap.then(|| {
        // the separator, then the minimap to the right edge
        let separator = x + GAP;
        for y in 0..height {
            sheet.put(separator, y, '│', Paint::Separator);
        }
        let left = separator + 1;
        Rect::new(
            left as i32,
            0,
            width.saturating_sub(left) as i32,
            height as i32,
        )
    });
    let code = code.then(|| {
        let separator = x + GAP;
        for y in 0..height {
            sheet.put(separator, y, '│', Paint::Separator);
        }
        let left = separator + 1;
        Rect::new(
            left as i32,
            0,
            width.saturating_sub(left) as i32,
            height as i32,
        )
    });
    let aside = |id: NodeId| facts.standing.is_aside(id).then_some(Paint::Aside);
    repaint(&mut sheet, &columns, &[Paint::Name, Paint::Folder], aside);
    let names = [Paint::Name, Paint::Folder, Paint::Aside, Paint::Mark];
    let on_folio = |id: NodeId| view.on_folio.contains(&id).then_some(Paint::Folio);
    if !view.on_folio.is_empty() {
        repaint(&mut sheet, &columns, &names, on_folio);
    }
    Index {
        sheet,
        columns,
        minimap,
        code,
    }
}

/// Paints the cells of `from` in the rows of the items that `paint` has a paint for. The path in the
/// breadcrumbs is left alone, but for the Folio's.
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
            for y in rect.y.max(0)..rect.bottom() {
                for x in rect.x.max(0)..rect.right() {
                    let (x, y) = (x as usize, y as usize);
                    if x >= sheet.width || y >= sheet.height {
                        continue;
                    }
                    let glyph = sheet.get(x, y);
                    if from.contains(&glyph.paint) {
                        sheet.put(x, y, glyph.ch, paint);
                    }
                }
            }
        }
    }
}

/// Places and draws the breadcrumbs: one line each, the root first; when they are more than
/// the rows, the root, `...`, then the nearest.
fn place_crumbs(sheet: &mut Sheet, graph: &Graph, draft: Draft, width: usize) -> Column {
    let height = sheet.height;
    let chain = &draft.sections[0].items;
    let count = chain.len();
    let start = if count > height && height >= 3 {
        count - (height - 2)
    } else {
        0
    };
    let mut y = 0;
    if start > 0 {
        crumb(sheet, graph, chain[0], y, width);
        sheet.text(0, 1, "...", width, Paint::Marker);
        y = 2;
    }
    let mut rects = Vec::new();
    for &id in &chain[start..count.min(start + height)] {
        crumb(sheet, graph, id, y, width);
        rects.push(Rect::new(0, y as i32, width as i32, 1));
        y += 1;
    }
    let shown = start..(start + rects.len());
    Column {
        role: draft.role,
        parent: draft.parent,
        sections: draft.sections,
        entries: draft.entries,
        note: None,
        tier: Tier::Block,
        x: 0,
        width,
        sub_columns: 1,
        shown,
        rects,
        marked: draft.marked,
    }
}

/// A breadcrumb: `■ name/`, the whole name while it fits.
fn crumb(sheet: &mut Sheet, graph: &Graph, id: NodeId, y: usize, width: usize) {
    sheet.put(0, y, BLIP, Paint::Mark);
    let name = cards::cut(&cards::title(graph, id), width.saturating_sub(2));
    sheet.text(2, y, &name, width.saturating_sub(2), name_paint(graph, id));
}

/// Places and draws a column.
#[allow(clippy::too_many_arguments)]
fn place(
    sheet: &mut Sheet,
    graph: &Graph,
    facts: &Facts,
    draft: Draft,
    plan: Plan,
    x: usize,
    width: usize,
    scroll: usize,
) -> Column {
    let count = draft.entries.len();
    let total = plan.capacity * plan.sub_columns;
    let step = if plan.sub_columns > 1 {
        plan.capacity
    } else {
        1
    };
    let start = if plan.cut {
        let from = if draft.role == Role::Middle {
            scroll
        } else {
            0
        };
        // what the cursor can't go on, the headings and the notes of empty sections beside its
        // item, comes into sight with it: else the last ones never would
        let item =
            |entry: &usize| matches!(draft.entries.get(*entry), None | Some(Entry::Item(..)));
        let below = draft
            .marked
            .map(|at| (at + 1..).find(item).unwrap_or(at + 1) - 1);
        let above = draft
            .marked
            .map(|at| (0..at).rev().find(item).map_or(0, |entry| entry + 1));
        [below, above, draft.marked]
            .into_iter()
            .fold(from, |from, entry| {
                keep_visible(from, entry, total, step, count)
            })
    } else {
        0
    };
    let shown = start..(start + total).min(count);
    let top = usize::from(plan.cut);
    let mut rects = Vec::new();
    let mut y_note = 0;
    if let Some(note) = &draft.note {
        sheet.text(x, 0, note, width, Paint::Text);
        y_note = 1;
    }
    for (sub, chunk) in draft.entries[shown.clone()]
        .chunks(plan.capacity)
        .enumerate()
    {
        let left = x + sub * (width + GAP);
        let mut y = top + y_note;
        for (row, entry) in chunk.iter().enumerate() {
            let at = shown.start + sub * plan.capacity + row;
            let rows = plan.rows[at];
            rects.push(Rect::new(left as i32, y as i32, width as i32, rows as i32));
            match *entry {
                Entry::Heading(section) => {
                    let text =
                        heading_text(&draft.sections[section], draft.more[section].as_deref());
                    sheet.text(left, y, &text, width, Paint::Heading);
                }
                Entry::Note(section) => {
                    let note = &draft.notes[section];
                    let lines = match plan.tier {
                        Tier::Block => vec![one_line(note)],
                        _ => note.lines().map(str::to_string).collect(),
                    };
                    for (line, text) in lines.iter().take(rows.max(1)).enumerate() {
                        sheet.text(
                            left + 2,
                            y + line,
                            text,
                            width.saturating_sub(2),
                            Paint::Text,
                        );
                    }
                }
                Entry::Item(section, index) if draft.sections[section].text(index).is_some() => {
                    let text = draft.sections[section].text(index).expect("a text");
                    let count = draft.sections[section].len();
                    let number = number(index, digits(count));
                    match plan.tier {
                        Tier::Block => text_row(sheet, text, &number, left, y, width),
                        _ => {
                            let corners = if index == 0 {
                                ('┌', '┐')
                            } else {
                                ('├', '┤')
                            };
                            text_header(sheet, &text.title, &number, left, y, width, corners);
                            if rows > 1 {
                                content(sheet, &text.line, left, y + 1, width);
                            }
                            if index + 1 == count {
                                bottom(sheet, left, y + rows, width);
                                y += 1;
                            }
                        }
                    }
                }
                Entry::Item(section, index) => {
                    let id = draft.sections[section].items[index];
                    let number = number(index, digits(draft.sections[section].len()));
                    let said = draft.said(at, id);
                    match plan.tier {
                        Tier::Block => {
                            let line = block_text(graph, facts, &said);
                            // a package's entry is cut at its end, any other keeps its label
                            let placed = match said.is_offered() {
                                true => ("", ""),
                                false => (said.place, said.label),
                            };
                            block(sheet, graph, id, &line, placed, &number, left, y, width);
                        }
                        tier => {
                            let corners = if index == 0 {
                                ('┌', '┐')
                            } else {
                                ('├', '┤')
                            };
                            header(sheet, graph, id, &number, left, y, width, corners);
                            let lines = match tier {
                                Tier::Full => full_text(graph, facts, &said),
                                _ => vec![compact_text(graph, &said)],
                            };
                            for line in 0..rows - 1 {
                                let text = lines.get(line).map_or("", String::as_str);
                                if line == 0 && !said.place.is_empty() {
                                    // where it lives: cut at a folder
                                    let room = width.saturating_sub(4);
                                    let text = joined_cut(said.place, said.label, room);
                                    content(sheet, &text, left, y + 1 + line, width);
                                } else {
                                    content(sheet, text, left, y + 1 + line, width);
                                }
                            }
                            // the section's last card closes its stack
                            if index + 1 == draft.sections[section].len() {
                                bottom(sheet, left, y + rows, width);
                                y += 1;
                            }
                        }
                    }
                }
            }
            y += rows;
        }
    }
    if plan.cut {
        // the arrows at the cut edges, the position at the bottom right
        let last = x + (plan.sub_columns - 1) * (width + GAP);
        let bottom = sheet.height.saturating_sub(1);
        if shown.start > 0 {
            sheet.text(
                x,
                0,
                &format!("^ {} more", shown.start),
                width,
                Paint::Marker,
            );
        }
        if shown.end < count {
            let more = format!("v {} more", count - shown.end);
            sheet.text(last, bottom, &more, width, Paint::Marker);
        }
        // the cursor's number in its section, else the entries shown
        let position = match draft.marked.map(|marked| draft.entries[marked]) {
            Some(Entry::Item(section, index)) => {
                format!("{} / {}", index + 1, draft.sections[section].len())
            }
            _ => format!("{}-{} / {count}", shown.start + 1, shown.end),
        };
        let length = position.chars().count();
        if length < width {
            sheet.text(
                last + width - length,
                bottom,
                &position,
                width,
                Paint::Marker,
            );
        }
    }
    Column {
        role: draft.role,
        parent: draft.parent,
        sections: draft.sections,
        entries: draft.entries,
        note: draft.note,
        tier: plan.tier,
        x,
        width,
        sub_columns: plan.sub_columns,
        shown,
        rects,
        marked: draft.marked,
    }
}

/// A stack's bottom border: `└──────┘`.
fn bottom(sheet: &mut Sheet, x: usize, y: usize, width: usize) {
    if width < 2 {
        return;
    }
    sheet.put(x, y, '└', Paint::Border);
    for dx in 1..width - 1 {
        sheet.put(x + dx, y, '─', Paint::Border);
    }
    sheet.put(x + width - 1, y, '┘', Paint::Border);
}

fn name_paint(graph: &Graph, id: NodeId) -> Paint {
    match graph.node(id).kind {
        Kind::Repo | Kind::Folder => Paint::Folder,
        _ => Paint::Name,
    }
}

/// A block: `07 ■ auth.rs - 124 loc`; a relation's entry says where it lives instead, cut
/// from its start when it doesn't fit (the end tells it apart): `■ login() - ~auth/login.rs`.
#[allow(clippy::too_many_arguments)]
fn block(
    sheet: &mut Sheet,
    graph: &Graph,
    id: NodeId,
    line: &str,
    (place, label): (&str, &str),
    number: &str,
    x: usize,
    y: usize,
    width: usize,
) {
    let mut at = x;
    let mut room = width;
    let write = |sheet: &mut Sheet, text: &str, paint: Paint, at: &mut usize, room: &mut usize| {
        let written = sheet.text(*at, y, text, *room, paint);
        *at += written;
        *room -= written;
    };
    if !number.is_empty() {
        write(sheet, number, Paint::Number, &mut at, &mut room);
        write(sheet, " ", Paint::Blank, &mut at, &mut room);
    }
    write(sheet, &BLIP.to_string(), Paint::Mark, &mut at, &mut room);
    write(sheet, " ", Paint::Blank, &mut at, &mut room);
    let title = cards::title(graph, id);
    let title_length = title.chars().count();
    let said = !(place.is_empty() && label.is_empty());
    let line = if said && line.chars().count() > room && title_length + 4 < room {
        let keep = room - title_length - 3;
        format!("{title} - {}", joined_cut(place, label, keep))
    } else {
        cards::cut(line, room)
    };
    let split = title_length.min(line.chars().count());
    let name: String = line.chars().take(split).collect();
    let what: String = line.chars().skip(split).collect();
    write(sheet, &name, name_paint(graph, id), &mut at, &mut room);
    write(sheet, &what, Paint::Text, &mut at, &mut room);
}

/// A card's top border, with its number and name: `┌ 07 auth.rs ─────┐`.
#[allow(clippy::too_many_arguments)]
fn header(
    sheet: &mut Sheet,
    graph: &Graph,
    id: NodeId,
    number: &str,
    x: usize,
    y: usize,
    width: usize,
    corners: (char, char),
) {
    let title = cards::title(graph, id);
    let paint = name_paint(graph, id);
    titled(sheet, (&title, paint), number, x, y, width, corners);
}

/// The top border of a text's card: `┌ 1 Auth flow ─────┐`.
fn text_header(
    sheet: &mut Sheet,
    title: &str,
    number: &str,
    x: usize,
    y: usize,
    width: usize,
    corners: (char, char),
) {
    titled(sheet, (title, Paint::Name), number, x, y, width, corners);
}

/// A top border with a number and a title.
fn titled(
    sheet: &mut Sheet,
    (title, paint): (&str, Paint),
    number: &str,
    x: usize,
    y: usize,
    width: usize,
    (left, right): (char, char),
) {
    if width < 2 {
        return;
    }
    let inner = width - 2;
    sheet.put(x, y, left, Paint::Border);
    sheet.put(x + width - 1, y, right, Paint::Border);
    for dx in 1..=inner {
        sheet.put(x + dx, y, '─', Paint::Border);
    }
    let mut at = x + 1;
    let mut room = inner;
    for (text, paint) in [
        (" ", Paint::Border),
        (number, Paint::Number),
        (" ", Paint::Border),
    ] {
        let written = sheet.text(at, y, text, room, paint);
        at += written;
        room -= written;
    }
    // the name, then a blank before the rest of the border
    let name = cards::cut(title, room.saturating_sub(1));
    let written = sheet.text(at, y, &name, room, paint);
    if written < room {
        sheet.put(at + written, y, ' ', Paint::Border);
    }
}

/// A text as a block: `1 ■ Auth flow - 2 diagrams · 3 snippets`.
pub(super) fn text_block(text: &Text) -> String {
    match text.line.is_empty() {
        true => text.title.clone(),
        false => format!("{} - {}", text.title, text.line),
    }
}

/// Draws a text as a block.
fn text_row(sheet: &mut Sheet, text: &Text, number: &str, x: usize, y: usize, width: usize) {
    let mut at = x;
    let mut room = width;
    for (part, paint) in [
        (number, Paint::Number),
        (if number.is_empty() { "" } else { " " }, Paint::Blank),
        (&BLIP.to_string() as &str, Paint::Mark),
        (" ", Paint::Blank),
        (cards::cut(&text.title, room).as_str(), Paint::Name),
    ] {
        let written = sheet.text(at, y, part, room, paint);
        at += written;
        room -= written;
    }
    if !text.line.is_empty() && room > 3 {
        let rest = cards::cut(&format!(" - {}", text.line), room);
        sheet.text(at, y, &rest, room, Paint::Text);
    }
}

/// A card's content row: `│ 124 loc, 3 functions   │`.
fn content(sheet: &mut Sheet, text: &str, x: usize, y: usize, width: usize) {
    if width < 2 {
        return;
    }
    sheet.put(x, y, '│', Paint::Border);
    sheet.put(x + width - 1, y, '│', Paint::Border);
    let room = width.saturating_sub(4);
    sheet.text(x + 2, y, &cards::cut(text, room), room, Paint::Text);
}
