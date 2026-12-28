//! A Folio drawn onto a sheet of cells: the cards and the page.

use crate::cards;
use crate::layout::Rect;

use super::router::Router;
use super::*;

/// The size of every card of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// The name and kind, the signature, the place, the lines.
    Full,
    /// The name and kind, the place and the lines on one line.
    Compact,
}

impl Tier {
    /// A card's width and height.
    pub fn size(self) -> (usize, usize) {
        match self {
            Tier::Full => (34, 5),
            Tier::Compact => (26, 3),
        }
    }
}

/// Full cards when there are at most this many and they fit.
pub const FEW: usize = 6;
/// Cells around the cards, for lines to go round them.
const MARGIN: usize = 2;
/// Rows between two cards of a column.
const ROW_GAP: usize = 2;

/// What a cell draws, for the screen's colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ink {
    #[default]
    Blank,
    /// A card's frame.
    Border,
    /// A card's name.
    Name,
    /// A card's kind.
    Kind,
    /// What a card says.
    Text,
    /// A card whose node isn't in the graph now: its frame and text.
    Absent,
    /// A line, and where its relation comes from (cells where several meet: what a server
    /// found, unless they all come from the same place).
    Line(RelationKind, Origin),
    Arrow(RelationKind, Origin),
    /// A relation's label on its line (`new`, `gone`, or yours).
    Label(Origin),
    /// The arrows and counts of a page cut short.
    Marker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub ch: char,
    pub ink: Ink,
}

impl Default for Mark {
    fn default() -> Self {
        Self {
            ch: ' ',
            ink: Ink::Blank,
        }
    }
}

/// A grid of marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub width: usize,
    pub height: usize,
    pub(super) cells: Vec<Mark>,
}

impl Sheet {
    pub(super) fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![Mark::default(); width * height],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> Mark {
        self.cells[y * self.width + x]
    }

    pub(super) fn put(&mut self, x: i32, y: i32, ch: char, ink: Ink) {
        if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
            self.cells[y as usize * self.width + x as usize] = Mark { ch, ink };
        }
    }

    pub(super) fn text(&mut self, x: i32, y: i32, text: &str, width: usize, ink: Ink) -> usize {
        let mut written = 0;
        for ch in text.chars().take(width) {
            self.put(x + written as i32, y, ch, ink);
            written += 1;
        }
        written
    }

    /// The characters, one line per row, trailing blanks cut.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for y in 0..self.height {
            let line: String = (0..self.width).map(|x| self.get(x, y).ch).collect();
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }
}

/// The whole Folio drawn: its cards and lines, before the view crops it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub tier: Tier,
    pub sheet: Sheet,
    /// Each item's card, by the item's index.
    pub cards: Vec<Option<Rect>>,
    /// The kinds of the lines drawn, in the legend's order.
    pub legend: Vec<RelationKind>,
    /// Where the lines drawn come from, but what servers found (yours, new, gone).
    pub origins: Vec<Origin>,
    /// The relations kept and not drawn.
    pub hidden: usize,
}

/// The Folio drawn for a view of `width` by `height`: full cards when there are very few and
/// they fit, compact ones otherwise.
pub fn page(folio: &Folio, width: usize, height: usize) -> Page {
    if folio.items.len() <= FEW {
        let full = draw(folio, Tier::Full);
        if full.sheet.width <= width && full.sheet.height <= height {
            return full;
        }
    }
    draw(folio, Tier::Compact)
}

/// The Folio drawn with cards of `tier`.
pub fn draw(folio: &Folio, tier: Tier) -> Page {
    let (card_w, card_h) = tier.size();
    // empty columns and rows are left out
    let slots: Vec<Option<Slot>> = folio.items.iter().map(|item| item.slot).collect();
    let mut columns: Vec<i32> = slots.iter().flatten().map(|slot| slot.column).collect();
    columns.sort_unstable();
    columns.dedup();
    let mut rows: Vec<i32> = slots.iter().flatten().map(|slot| slot.row).collect();
    rows.sort_unstable();
    rows.dedup();
    let column_at = |column: i32| columns.binary_search(&column).unwrap_or(0);
    let row_at = |row: i32| rows.binary_search(&row).unwrap_or(0);
    let index: HashMap<&str, usize> = folio
        .items
        .iter()
        .enumerate()
        .map(|(at, item)| (item.path.as_str(), at))
        .collect();
    let links: Vec<(usize, usize, RelationKind, Origin, Option<String>)> = folio
        .links
        .iter()
        .filter_map(|link| {
            Some((
                *index.get(link.from.as_str())?,
                *index.get(link.to.as_str())?,
                link.kind,
                link.origin,
                line_label(link),
            ))
        })
        .collect();
    // the gap after each column: room for the lines between it and the next
    let mut crossing = vec![0usize; columns.len()];
    for &(from, to, ..) in &links {
        let (Some(a), Some(b)) = (slots[from], slots[to]) else {
            continue;
        };
        let (a, b) = (column_at(a.column), column_at(b.column));
        for count in &mut crossing[a.min(b)..a.max(b)] {
            *count += 1;
        }
    }
    let gap = |at: usize| (4 + crossing.get(at).copied().unwrap_or(0)).clamp(6, 14);
    let mut xs = Vec::with_capacity(columns.len());
    let mut x = MARGIN;
    for at in 0..columns.len() {
        xs.push(x);
        x += card_w + gap(at);
    }
    let width = if columns.is_empty() {
        2 * MARGIN
    } else {
        xs[columns.len() - 1] + card_w + MARGIN
    };
    let pitch = card_h + ROW_GAP;
    let height = if rows.is_empty() {
        2 * MARGIN
    } else {
        MARGIN + (rows.len() - 1) * pitch + card_h + MARGIN
    };
    let mut sheet = Sheet::new(width, height);
    let cards: Vec<Option<Rect>> = slots
        .iter()
        .map(|slot| {
            let slot = (*slot)?;
            Some(Rect::new(
                xs[column_at(slot.column)] as i32,
                (MARGIN + row_at(slot.row) * pitch) as i32,
                card_w as i32,
                card_h as i32,
            ))
        })
        .collect();
    for (item, rect) in folio.items.iter().zip(&cards) {
        if let Some(rect) = rect {
            card(&mut sheet, item, *rect, tier);
        }
    }
    let mut router = Router::new(width, height, &cards);
    let mut order: Vec<(i32, usize, usize, RelationKind, Origin, Option<String>)> = links
        .into_iter()
        .filter_map(|(from, to, kind, origin, label)| {
            let (a, b) = (cards[from]?, cards[to]?);
            let (ax, ay) = a.center();
            let (bx, by) = b.center();
            Some((
                (ax - bx).abs() + (ay - by).abs(),
                from,
                to,
                kind,
                origin,
                label,
            ))
        })
        .collect();
    order.sort();
    let mut legend: Vec<RelationKind> = Vec::new();
    let mut origins: Vec<Origin> = Vec::new();
    for (_, from, to, kind, origin, label) in order {
        let (Some(a), Some(b)) = (cards[from], cards[to]) else {
            continue;
        };
        if router.route(a, b, (from, to), kind, origin, label) {
            if !legend.contains(&kind) {
                legend.push(kind);
            }
            if origin != Origin::Found && !origins.contains(&origin) {
                origins.push(origin);
            }
        }
    }
    router.paint(&mut sheet);
    legend.sort();
    origins.sort();
    Page {
        tier,
        sheet,
        cards,
        legend,
        origins,
        hidden: folio.hidden,
    }
}

/// The text drawn on a link's line: `new` and `gone` before its label, yours alone.
fn line_label(link: &Link) -> Option<String> {
    let mark = match link.origin {
        Origin::New | Origin::Gone => link.origin.word(),
        Origin::Found | Origin::Mine => None,
    };
    match (mark, &link.label) {
        (Some(mark), Some(label)) => Some(format!("{mark}: {label}")),
        (Some(mark), None) => Some(mark.to_string()),
        (None, label) => label.clone(),
    }
}

/// What a card says while its facts are on their way.
const LOADING: &str = "loading...";

/// Draws an item's card in `rect`.
fn card(sheet: &mut Sheet, item: &Item, rect: Rect, tier: Tier) {
    let (x, y, w, h) = (rect.x, rect.y, rect.w as usize, rect.h as usize);
    let (border, name_ink, kind_ink, text_ink) = if item.present || item.missing != Missing::Gone {
        (Ink::Border, Ink::Name, Ink::Kind, Ink::Text)
    } else {
        (Ink::Absent, Ink::Absent, Ink::Absent, Ink::Absent)
    };
    // the frame
    sheet.put(x, y, '┌', border);
    sheet.put(x + w as i32 - 1, y, '┐', border);
    sheet.put(x, y + h as i32 - 1, '└', border);
    sheet.put(x + w as i32 - 1, y + h as i32 - 1, '┘', border);
    for dx in 1..w as i32 - 1 {
        sheet.put(x + dx, y, '─', border);
        sheet.put(x + dx, y + h as i32 - 1, '─', border);
    }
    for dy in 1..h as i32 - 1 {
        sheet.put(x, y + dy, '│', border);
        sheet.put(x + w as i32 - 1, y + dy, '│', border);
    }
    // the top: ` name ` from the left, ` kind ` at the right
    let kind = match tier {
        Tier::Full => item.kind.word(),
        Tier::Compact => item.kind.tag(),
    };
    let kind_room = if kind.is_empty() {
        0
    } else {
        kind.chars().count() + 3
    };
    let name_room = w.saturating_sub(4 + kind_room);
    let name = cards::cut(&item.name, name_room);
    sheet.put(x + 1, y, ' ', border);
    let written = sheet.text(x + 2, y, &name, name_room, name_ink);
    sheet.put(x + 2 + written as i32, y, ' ', border);
    if !kind.is_empty() {
        let at = x + w as i32 - 2 - kind.chars().count() as i32;
        sheet.put(at - 1, y, ' ', border);
        sheet.text(at, y, kind, kind.chars().count(), kind_ink);
        sheet.put(x + w as i32 - 2, y, ' ', border);
    }
    let inner = w.saturating_sub(4);
    let size = if item.lines > 0 {
        format!("{} loc", cards::count(item.lines as u64))
    } else if item.kind == ItemKind::File {
        cards::size(item.bytes)
    } else {
        String::new()
    };
    let lines: Vec<String> = match tier {
        Tier::Compact => {
            let tail = match item.kind {
                ItemKind::Package => "outside the repository".to_string(),
                ItemKind::Part => format!("of {}", item.place),
                _ => size.clone(),
            };
            let room = inner.saturating_sub(tail.chars().count() + 1);
            let place = match item.kind {
                ItemKind::Package | ItemKind::Part => String::new(),
                _ => cards::trim_path(&item.place, room),
            };
            let pad = inner.saturating_sub(place.chars().count() + tail.chars().count());
            vec![format!("{place}{}{tail}", " ".repeat(pad))]
        }
        Tier::Full => {
            let mut lines = Vec::new();
            match item.kind {
                ItemKind::Package => lines.push("a package outside the repository".to_string()),
                ItemKind::Part => {
                    lines.push(format!("part of {}", item.place));
                    lines.extend(item.detail.clone());
                }
                ItemKind::File => {
                    lines.push(if item.place.is_empty() {
                        "./".to_string()
                    } else {
                        cards::trim_path(&format!("{}/", item.place), inner)
                    });
                    lines.push(item.detail.clone().unwrap_or(size.clone()));
                }
                _ => {
                    lines.extend(item.detail.clone());
                    lines.push(cards::trim_path(&item.place, inner));
                    if !size.is_empty() {
                        lines.push(size.clone());
                    }
                }
            }
            lines
        }
    };
    // its facts are on their way: the card says so in place of the ones it lacks
    let lines = match (!item.present && item.missing == Missing::Loading, tier) {
        (false, _) => lines,
        (true, Tier::Compact) => {
            let room = inner.saturating_sub(LOADING.len() + 1);
            let place = cards::trim_path(&item.place, room);
            let pad = inner.saturating_sub(place.chars().count() + LOADING.len());
            vec![format!("{place}{}{LOADING}", " ".repeat(pad))]
        }
        (true, Tier::Full) => vec![LOADING.to_string(), cards::trim_path(&item.place, inner)],
    };
    for (row, line) in lines.iter().take(h.saturating_sub(2)).enumerate() {
        let text = cards::cut(line, inner);
        sheet.text(x + 2, y + 1 + row as i32, &text, inner, text_ink);
    }
}
