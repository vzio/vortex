//! What part of the page to show, moving between cards, the info line and the legend.

use crate::layout::Rect;
use crate::navigate::Direction;

use super::*;

/// What part of a page to show, and the card the cursor is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolioView {
    pub width: usize,
    pub height: usize,
    /// The cursor's item: its card is kept shown.
    pub cursor: Option<usize>,
    /// The page's cell at the view's top left, last time: it moves only as far as the cursor
    /// needs.
    pub scroll: (usize, usize),
}

/// A page cropped to a view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolioDrawing {
    pub sheet: Sheet,
    /// The page's cell at the view's top left.
    pub scroll: (usize, usize),
    /// Each item's card in the view's cells (it may be partly or wholly outside).
    pub cards: Vec<Option<Rect>>,
}

/// `page` cropped to `view`, scrolled as little as keeps the cursor's card shown, with markers
/// for the cards cut off (`^ 2 more`, `v 1 more`, `< 3 more`, `> 4 more`).
pub fn view(page: &Page, view: &FolioView) -> FolioDrawing {
    let (width, height) = (view.width, view.height);
    let keep = |scroll: usize, start: i32, end: i32, room: usize, total: usize| -> usize {
        let most = total.saturating_sub(room);
        let mut scroll = scroll.min(most) as i32;
        if end - scroll > room as i32 {
            scroll = end - room as i32;
        }
        if start < scroll {
            scroll = start;
        }
        scroll.clamp(0, most as i32) as usize
    };
    let cursor = view
        .cursor
        .and_then(|at| page.cards.get(at).copied().flatten());
    let scroll = match cursor {
        Some(rect) => (
            keep(
                view.scroll.0,
                rect.x - 1,
                rect.right() + 1,
                width,
                page.sheet.width,
            ),
            keep(
                view.scroll.1,
                rect.y - 1,
                rect.bottom() + 1,
                height,
                page.sheet.height,
            ),
        ),
        None => (
            view.scroll.0.min(page.sheet.width.saturating_sub(width)),
            view.scroll.1.min(page.sheet.height.saturating_sub(height)),
        ),
    };
    let mut sheet = Sheet::new(width, height);
    for y in 0..height.min(page.sheet.height.saturating_sub(scroll.1)) {
        for x in 0..width.min(page.sheet.width.saturating_sub(scroll.0)) {
            let mark = page.sheet.get(x + scroll.0, y + scroll.1);
            sheet.cells[y * width + x] = mark;
        }
    }
    let cards: Vec<Option<Rect>> = page
        .cards
        .iter()
        .map(|rect| {
            rect.map(|rect| {
                Rect::new(
                    rect.x - scroll.0 as i32,
                    rect.y - scroll.1 as i32,
                    rect.w,
                    rect.h,
                )
            })
        })
        .collect();
    let (w, h) = (width as i32, height as i32);
    let count = |cut: &dyn Fn(&Rect) -> bool| cards.iter().flatten().filter(|r| cut(r)).count();
    let above = count(&|r| r.bottom() <= 0);
    let below = count(&|r| r.y >= h);
    let left = count(&|r| r.right() <= 0 && r.bottom() > 0 && r.y < h);
    let right = count(&|r| r.x >= w && r.bottom() > 0 && r.y < h);
    let more = |n: usize, arrow: char| format!("{arrow} {n} more");
    if above > 0 {
        sheet.text(0, 0, &more(above, '^'), width, Ink::Marker);
    }
    if below > 0 && height > 1 {
        sheet.text(0, h - 1, &more(below, 'v'), width, Ink::Marker);
    }
    let middle = h / 2;
    if left > 0 {
        sheet.text(0, middle, &more(left, '<'), width, Ink::Marker);
    }
    if right > 0 {
        let text = more(right, '>');
        let at = w - text.chars().count() as i32;
        sheet.text(at.max(0), middle, &text, width, Ink::Marker);
    }
    FolioDrawing {
        sheet,
        scroll,
        cards,
    }
}

/// The nearest card in `direction` from item `from`'s, on screen (a row counts as two
/// columns), within a cone around the direction widened when nothing is there.
pub fn nearest(page: &Page, from: usize, direction: Direction) -> Option<usize> {
    let center = |rect: Rect| {
        (
            rect.x as f64 + rect.w as f64 / 2.0,
            (rect.y as f64 + rect.h as f64 / 2.0) * 2.0,
        )
    };
    let (fx, fy) = center(page.cards.get(from).copied().flatten()?);
    let (ux, uy) = match direction {
        Direction::Left => (-1.0, 0.0),
        Direction::Right => (1.0, 0.0),
        Direction::Up => (0.0, -1.0),
        Direction::Down => (0.0, 1.0),
    };
    for spread in [1.0, 4.0] {
        let mut found: Vec<(f64, usize)> = page
            .cards
            .iter()
            .enumerate()
            .filter(|&(at, _)| at != from)
            .filter_map(|(at, rect)| {
                let (cx, cy) = center((*rect)?);
                let (dx, dy) = (cx - fx, cy - fy);
                let along = dx * ux + dy * uy;
                let across = (dx * uy - dy * ux).abs();
                (along > 0.0 && across <= along * spread).then_some((along + 2.0 * across, at))
            })
            .collect();
        if !found.is_empty() {
            found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            return Some(found[0].1);
        }
    }
    None
}

/// The info line of item `at`: its path, kind and lines, and its relations on the Folio
/// (`calls 2, called by 1`).
pub fn describe(folio: &Folio, at: usize) -> String {
    let Some(item) = folio.items.get(at) else {
        return String::new();
    };
    let mut parts = vec![
        item.path.trim_start_matches(" > ").to_string(),
        item.kind.word().to_string(),
    ];
    if item.lines > 0 {
        parts.push(format!("{} loc", cards::count(item.lines as u64)));
    }
    if !item.present {
        parts.push(
            match item.missing {
                Missing::Gone => "not in the code now",
                Missing::Loading => "loading...",
                Missing::Unknown => "not found so far",
            }
            .to_string(),
        );
    }
    let mut relations: BTreeMap<String, usize> = BTreeMap::new();
    for link in &folio.links {
        let word = if link.from == item.path {
            link.kind.forward()
        } else if link.to == item.path {
            link.kind.inverse()
        } else {
            continue;
        };
        *relations.entry(word.to_string()).or_default() += 1;
    }
    let mut words: Vec<(usize, String)> = RelationKind::ALL
        .iter()
        .flat_map(|kind| [kind.forward(), kind.inverse()])
        .enumerate()
        .filter_map(|(order, word)| relations.get(word).map(|n| (order, format!("{word} {n}"))))
        .collect();
    words.sort();
    words.dedup_by(|a, b| a.1 == b.1);
    let words: Vec<String> = words.into_iter().map(|(_, word)| word).collect();
    if words.is_empty() {
        parts.push("no relation on the Folio".to_string());
    } else {
        parts.push(words.join(", "));
    }
    // the notes of its relations
    for link in &folio.links {
        if link.from != item.path && link.to != item.path {
            continue;
        }
        if let Some(note) = &link.note {
            parts.push(format!("note: {note}"));
        }
    }
    parts.join(" · ")
}

/// The legend of a page: each kind of line drawn, with a stretch of it (`── calls`), then where
/// the lines come from when not all were found by a server (`mine`, `new`, `gone`), and how many
/// relations are hidden.
pub fn legend(page: &Page) -> String {
    let mut parts: Vec<String> = page
        .legend
        .iter()
        .map(|kind| format!("{} {}", kind.sample(), kind.label()))
        .collect();
    for origin in &page.origins {
        let sample = match origin {
            Origin::Mine => "╭╯",
            _ => "──",
        };
        if let Some(word) = origin.word() {
            parts.push(format!("{sample} {word}"));
        }
    }
    match page.hidden {
        0 => {}
        1 => parts.push("1 hidden".to_string()),
        n => parts.push(format!("{n} hidden")),
    }
    parts.join("  ")
}
