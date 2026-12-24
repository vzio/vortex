//! Drawing the book: the vortex that draws itself together into the emblem of a cover, the pages,
//! and the Index on the last of them. A frame is made of the time, what was read, and the screen
//! as it is under the scene, where the Index already is by the time the last page turns.

use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::time::Instant;

use tui::buffer::Buffer as Surface;
use vortex_codex::scan::ReadFile;
use vortex_core::unicode::width::{UnicodeWidthChar, UnicodeWidthStr};
use vortex_view::graphics::{Color, Modifier, Rect, Style};
use vortex_view::Theme;

use super::super::session::reading::Loading;
use super::book::{self, Book, Lines};
use super::paper::{leaf, Ink, Place, Sheet, Stuff};
use crate::dashboard::languages::thousands;
use crate::dashboard::title::{ease, noise};
use crate::dashboard::{charset, vortex};
use crate::ui::glitch;

/// Below this size a book doesn't read as one: the plain loading screen.
pub const MIN_WIDTH: u16 = 56;
pub const MIN_HEIGHT: u16 = 16;

pub fn fits(area: Rect) -> bool {
    area.width >= MIN_WIDTH && area.height >= MIN_HEIGHT
}

/// The rows of a page above and below its list, and the columns beside it.
const MARGIN_Y: usize = 2;
const MARGIN_X: usize = 3;

/// The book lying open in `area`.
fn place(area: Rect) -> Place {
    let (width, height) = (area.width as f64, area.height as f64);
    let page = (height * 0.80).floor();
    // a page is as wide as three quarters of its height (a row is two columns)
    let across = (page * 1.55).min(width / 2.0 - 5.0).floor();
    Place {
        spine: area.x as f64 + (width / 2.0).floor(),
        middle: area.y as f64 + ((height - page) / 2.0 - 0.5).floor().max(0.0) + page / 2.0,
        width: across,
        height: page,
    }
}

/// How many lines a page has in `area`.
pub fn room(area: Rect) -> usize {
    (place(area).height as usize).saturating_sub(MARGIN_Y * 2 + 1)
}

/// What a line of a page says: a file that was read and its lines of code, then, once all of
/// them were, one whose symbols were counted.
fn entry<'a>(scene: &Scene<'a>, nth: usize) -> Option<(&'a Path, String)> {
    let many = |n: u32, what: &str| match n {
        0 => String::new(),
        n => thousands(n as u64) + what,
    };
    if let Some(file) = scene.files.get(nth) {
        return Some((&file.path, many(file.lines(), "")));
    }
    let (path, symbols) = scene.counted.get(nth - scene.files.len())?;
    let what = if *symbols == 1 { " symbol" } else { " symbols" };
    Some((path, many(*symbols, what)))
}

/// What a frame is drawn from.
pub struct Scene<'a> {
    pub book: &'a Book,
    /// The repository's name.
    pub name: &'a str,
    pub loading: &'a Loading,
    pub files: &'a [ReadFile],
    /// The files whose symbols were counted, and how many they have.
    pub counted: &'a [(PathBuf, u32)],
    /// The vortex of the dashboard: its phase and its reach (`None` without one).
    pub vortex: Option<(f64, f64)>,
}

/// Draws the frame of `now` over `surface`, which holds what is under the scene. `dashboard`
/// draws the dashboard, while its text is still there.
pub fn draw(
    scene: &Scene,
    theme: &Theme,
    area: Rect,
    surface: &mut Surface,
    now: Instant,
    dashboard: Option<&dyn Fn(&mut Surface)>,
) {
    let ink = Ink::new(theme);
    let book = scene.book;
    // the screen under the scene: only the last page shows it
    let last = book.last(now);
    let under = last.map(|_| surface.clone());
    surface.clear_with(area, ink.desk);
    if let Some(dashboard) = dashboard.filter(|_| book.text(now) < 1.0) {
        dashboard(surface);
    }
    let text = dashboard
        .filter(|_| book.text(now) < 1.0)
        .map(|_| surface.clone());
    if text.is_some() {
        surface.clear_with(area, ink.desk);
    }

    let place = place(area);
    let gather = book.gather(now);
    let cover = cover(scene, &place, &ink, now);
    if book.cover(now) <= 0.0 {
        // closed: the cover alone, in the middle of the screen
        if gather > 0.35 {
            closed(surface, area, &place, &cover, &ink);
        }
        if gather < 1.0 {
            if let Some((spin, reach)) = scene.vortex {
                gathering(surface, area, &place, spin, reach, gather, theme, &ink);
            }
        }
    } else {
        open(scene, &place, &ink, area, surface, now, &cover, under);
    }
    if let Some(text) = text {
        dissolve(surface, &text, area, book.text(now), &ink);
    }
    let shown = book.name(now) * (1.0 - last.unwrap_or(0.0) * 3.0).max(0.0);
    if shown > 0.0 {
        counts(scene.loading, &place, &ink, area, surface, shown);
    }
}

/// The dashboard's text goes: each cell turns into the characters of a glitch, then into shades,
/// and what is behind it is there.
fn dissolve(surface: &mut Surface, text: &Surface, area: Rect, gone: f64, ink: &Ink) {
    let shades = charset::shades(ink.charset);
    let (light, _) = charset::ramp(ink.charset);
    let is_light = |symbol: &str| light.iter().any(|&c| symbol.starts_with(c));
    let at = gone * 1.5;
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let (Some(old), Some(cell)) = (text.get(x, y), surface.get_mut(x, y)) else {
                continue;
            };
            let turn = noise(x, y);
            if at >= turn + 0.5 {
                continue;
            }
            // (the vortex goes on: only what stood before it goes)
            if is_light(&old.symbol) && is_light(&cell.symbol) {
                continue;
            }
            let blank = old.symbol.as_str() == " ";
            if at < turn {
                *cell = old.clone();
            } else if !blank {
                let step = ((at - turn) * 8.0) as usize;
                let style = Style {
                    fg: Some(old.fg),
                    ..Style::default()
                };
                let c = match step {
                    0 | 1 => {
                        let pick = (turn * 7919.0) as usize + step;
                        glitch::CHARS[pick % glitch::CHARS.len()] as char
                    }
                    2 => shades[1],
                    _ => shades[0],
                };
                cell.set_char(c)
                    .set_style(ink.faint(style, 1.0 - (at - turn)));
            }
        }
    }
}

/// The radius of the emblem on the cover, in columns.
fn emblem_radius(place: &Place) -> f64 {
    (place.height * 0.42).min(place.width * 0.33).max(5.0)
}

/// Where the emblem's centre is, from the top of the cover, in rows.
fn emblem_row(place: &Place) -> f64 {
    (place.height * 0.42).floor()
}

/// The light of the emblem `dx`, `dy` columns from its centre: the vortex, small, its arms few
/// enough to be seen.
fn emblem_light(dx: f64, dy: f64, radius: f64, spin: f64) -> f64 {
    let r = (dx * dx + dy * dy).sqrt() / radius;
    if r > 1.0 {
        return 0.0;
    }
    let wound = (1.0 / r.max(0.04)).ln();
    let arm = (3.0 * (dy.atan2(dx) - wound * 1.55) - spin * 2.4).cos();
    let edge = ((1.0 - r) / 0.10).clamp(0.0, 1.0);
    let light = 0.42 + 0.62 * arm + 0.55 * (1.0 - r) * (1.0 - r);
    (light * edge).max(0.0)
}

/// The phase the emblem stops at: it turned with the vortex until it lay on the cover.
fn emblem_spin(scene: &Scene, now: Instant) -> f64 {
    let settled = 1.0 - (1.0 - scene.book.gather(now)).powi(2);
    settled * 1.7
}

fn vortex_colors(theme: &Theme) -> vortex::Colors {
    crate::dashboard::render::Styles::new(theme).vortex
}

/// The vortex drawing itself together over what is there, from all of `area` (`gather` 0) to the
/// emblem of the cover (1): the same light, seen from farther and farther, winding up on its way.
#[allow(clippy::too_many_arguments)]
fn gathering(
    surface: &mut Surface,
    area: Rect,
    place: &Place,
    spin: f64,
    reach: f64,
    gather: f64,
    theme: &Theme,
    ink: &Ink,
) {
    let colors = vortex_colors(theme);
    let (chars, levels) = charset::ramp(ink.charset);
    let eased = ease(gather);
    let (cols, rows) = (area.width as f64, area.height as f64 * 2.0);
    let rim = ((cols / 2.0).powi(2) + (rows / 2.0).powi(2)).sqrt() * 1.04;
    let radius = emblem_radius(place);
    let scale = (radius / rim).powf(eased);
    // the eye goes from the middle of the screen to where the emblem is
    let top = place.middle - place.height / 2.0 - area.y as f64;
    let eye = (top + emblem_row(place) + 0.5) * 2.0;
    let eye_y = rows / 2.0 + (eye - rows / 2.0) * eased;
    let eye_x = cols / 2.0 + ((cols / 2.0).floor() - cols / 2.0) * eased;
    let light = vortex::light_within(area.width, area.height, spin, reach);
    let turned = ((gather - 0.62) / 0.38).clamp(0.0, 1.0);
    let wind = 3.4 * eased;
    let full = charset::BLOCK_LEVELS[4] as f64;
    for row in 0..area.height {
        for col in 0..area.width {
            let dx = col as f64 + 0.5 - eye_x;
            let dy = (row as f64 + 0.5) * 2.0 - eye_y;
            let r = (dx * dx + dy * dy).sqrt();
            let out = r / (scale * rim);
            if out > 1.0 {
                continue;
            }
            // wound up, the more the nearer to the eye
            let (sin, cos) = (wind * (1.0 - out)).sin_cos();
            let (sx, sy) = ((dx * cos - dy * sin) / scale, (dx * sin + dy * cos) / scale);
            let (from_x, from_y) = ((cols / 2.0 + sx).floor(), ((rows / 2.0 + sy) / 2.0).floor());
            let inside = from_x >= 0.0
                && from_y >= 0.0
                && from_x < area.width as f64
                && from_y < area.height as f64;
            let mut value = if inside {
                light[from_y as usize * area.width as usize + from_x as usize] as f64
            } else if reach.is_finite() && reach < 1.0 {
                0.0
            } else {
                vortex::current(sx, sy, rim, spin) as f64
            };
            if gather > 0.0 {
                value *= ((1.0 - out) / 0.12).clamp(0.0, 1.0);
                // it gets denser as it gets smaller
                value *= 1.0 + 0.35 * eased;
            }
            let small = emblem_light(dx, dy, radius, 1.7);
            let value = value * (1.0 - turned) + small * turned;
            let Some(level) = levels.iter().rposition(|&level| value >= level as f64) else {
                continue;
            };
            let glow = (value / full).min(1.0);
            let toward = out * (1.0 - turned) + out * 0.35 * turned;
            let Some(cell) = surface.get_mut(area.x + col, area.y + row) else {
                continue;
            };
            cell.set_char(chars[level]);
            if let Some(color) = colors.at(toward, glow) {
                cell.set_fg(color);
            }
        }
    }
}

/// The front of the cover: a frame, the emblem, the repository's name.
fn cover(scene: &Scene, place: &Place, ink: &Ink, now: Instant) -> Sheet {
    let place = &boards(place);
    let (width, height) = (place.width as usize, place.height as usize);
    let mut sheet = Sheet::new(width, height, Stuff::Cloth);
    let ascii = ink.ascii();
    let frame = ink.faint(ink.accent, 0.62);
    let (left, right, top, bottom) = (3, width.saturating_sub(3), 1, height.saturating_sub(2));
    let corners = if ascii {
        ['+'; 4]
    } else {
        ['╔', '╗', '╚', '╝']
    };
    let (level, upright) = if ascii { ('=', '|') } else { ('═', '║') };
    for x in left..=right {
        sheet.set(x, top, level, frame);
        sheet.set(x, bottom, level, frame);
    }
    for y in top..=bottom {
        sheet.set(left, y, upright, frame);
        sheet.set(right, y, upright, frame);
    }
    for (corner, (x, y)) in
        corners
            .into_iter()
            .zip([(left, top), (right, top), (left, bottom), (right, bottom)])
    {
        sheet.set(x, y, corner, frame);
    }

    // the emblem, once the vortex is it
    let gather = scene.book.gather(now);
    let centre = place.width / 2.0;
    if gather >= 1.0 || scene.vortex.is_none() {
        let share = if scene.vortex.is_none() { gather } else { 1.0 };
        let radius = emblem_radius(place);
        let (chars, levels) = charset::ramp(ink.charset);
        for y in 0..height {
            for x in 0..width {
                let dx = x as f64 + 0.5 - centre;
                let dy = (y as f64 - emblem_row(place)) * 2.0;
                let value = emblem_light(dx, dy, radius, emblem_spin(scene, now)) * share;
                if let Some(level) = levels.iter().rposition(|&level| value >= level as f64) {
                    let out = (dx * dx + dy * dy).sqrt() / radius;
                    let glow = value / charset::BLOCK_LEVELS[4] as f64;
                    let style = ink.faint(ink.accent, 0.55 + 0.45 * glow.min(1.0) - 0.1 * out);
                    sheet.set(x, y, chars[level], style);
                }
            }
        }
    }

    // the name, letter by letter apart when there is room
    let inner = right.saturating_sub(left + 3);
    let wide: String = scene
        .name
        .chars()
        .flat_map(|c| [c, ' '])
        .collect::<String>()
        .trim_end()
        .to_string();
    let single = scene.name.chars().all(|c| c.width() == Some(1));
    let name = match single && wide.width() <= inner {
        true => wide,
        false => cut(scene.name, inner),
    };
    let row = (place.height * 0.80).round() as usize;
    let start = (centre - name.width() as f64 / 2.0).round().max(0.0) as usize;
    let shades = charset::shades(ink.charset);
    let shown = scene.book.name(now);
    let style = ink.accent.add_modifier(Modifier::BOLD);
    for (i, c) in name.chars().enumerate() {
        if c == ' ' {
            continue;
        }
        let stage = (shown * 1.6 - 0.6 * noise(i as u16, 3)) * 4.0;
        let c = match stage.floor() as i64 {
            ..=0 => continue,
            stage @ 1..=3 => shades[stage as usize - 1],
            _ => c,
        };
        sheet.set(start + i, row, c, style);
    }
    sheet
}

/// `text`, cut with `…` to `width` columns.
fn cut(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_string();
    }
    let mut out = String::new();
    for c in text.chars() {
        if out.width() + c.width().unwrap_or(0) + 1 > width {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

/// The boards of the book, a little larger than its pages.
fn boards(place: &Place) -> Place {
    Place {
        width: place.width + 1.0,
        height: place.height + 1.0,
        ..*place
    }
}

/// The closed book in the middle of the screen: its pages show a little under the cover.
fn closed(surface: &mut Surface, area: Rect, place: &Place, cover: &Sheet, ink: &Ink) {
    let closed = Place {
        spine: place.spine - (place.width / 2.0).floor(),
        ..boards(place)
    };
    let pages = Sheet::new(cover.width, cover.height, Stuff::Paper);
    let under = Place {
        width: closed.width + 1.0,
        middle: closed.middle + 0.5,
        ..closed
    };
    leaf(surface, area, &under, 0.0, true, (&pages, &pages), ink);
    leaf(surface, area, &closed, 0.0, true, (cover, cover), ink);
}

/// A page that lists the lines `listed`.
fn page(scene: &Scene, listed: Lines, place: &Place, ink: &Ink) -> Sheet {
    let (width, height) = (place.width as usize, place.height as usize);
    let mut sheet = Sheet::new(width, height, Stuff::Paper);
    let (left, right) = (MARGIN_X, width.saturating_sub(MARGIN_X));
    let faint = ink.faint(ink.dim, 0.7);
    // (a character that isn't one column wide would put the rest out of its place)
    let plain = |text: &str| -> String {
        let one = |c: char| if c.width() == Some(1) { c } else { '?' };
        text.chars().map(one).collect()
    };
    let entries = listed.clone().map_while(|nth| entry(scene, nth));
    let entries: Vec<_> = entries
        .map(|(path, lines)| {
            let folder = path.parent().map(|folder| folder.display().to_string());
            let folder = folder.filter(|folder| !folder.is_empty());
            let folder = folder.map(|folder| folder + "/").unwrap_or_default();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let end = right.saturating_sub(lines.len());
            (plain(&folder), plain(&name), lines, end)
        })
        .collect();
    let room = |end: usize| end.saturating_sub(left + 2);
    // the folders, where there is room for all of them
    let folders = entries
        .iter()
        .all(|(folder, name, _, end)| folder.width() + name.width() <= room(*end));
    for (i, (folder, name, lines, end)) in entries.into_iter().enumerate() {
        let y = MARGIN_Y + i;
        let folder = if folders { folder.as_str() } else { "" };
        let at = sheet.write(left, y, folder, ink.dim, end);
        let at = sheet.write(at, y, &cut(&name, room(end)), ink.text, end);
        if !lines.is_empty() {
            for x in at + 1..end.saturating_sub(1) {
                if x % 2 == 0 {
                    sheet.set(x, y, if ink.ascii() { '.' } else { '·' }, faint);
                }
            }
            sheet.write(end, y, &lines, ink.dim, right);
        }
    }
    if !listed.is_empty() {
        // the page's number: the files read, or counted, by its end
        let all = scene.files.len();
        let number = if listed.end > all {
            listed.end - all
        } else {
            listed.end
        };
        let number = thousands(number as u64);
        let x = (width.saturating_sub(number.len())) / 2;
        sheet.write(x, height.saturating_sub(2), &number, faint, right);
    }
    sheet
}

/// The left or the right half of the screen under the scene, as a page of a book as large as the
/// screen.
fn screen_page(under: &Surface, area: Rect, spine: u16, left: bool, body: f64, ink: &Ink) -> Sheet {
    let (from, to) = match left {
        true => (area.left(), spine),
        false => (spine, area.right()),
    };
    let mut sheet = Sheet::new(
        to.saturating_sub(from) as usize,
        area.height as usize,
        Stuff::Paper,
    );
    sheet.body = body;
    sheet.fixed = Some((from as i64, area.top() as i64));
    for y in area.top()..area.bottom() {
        for x in from..to {
            if let Some(cell) = under.get(x, y) {
                let mut style = cell.style();
                // (what has no colour of its own lies on the paper)
                style.bg = style.bg.filter(|&bg| Some(bg) != ink.desk.bg);
                let bare = matches!(style.bg, None | Some(Color::Reset));
                if cell.symbol.as_str() != " " || !bare {
                    let at = ((x - from) as usize, (y - area.top()) as usize);
                    sheet.set(at.0, at.1, cell.symbol.as_str(), style);
                }
            }
        }
    }
    sheet
}

/// The open book: the cover going over, the pages, the last one with the screen on its back.
#[allow(clippy::too_many_arguments)]
fn open(
    scene: &Scene,
    place: &Place,
    ink: &Ink,
    area: Rect,
    surface: &mut Surface,
    now: Instant,
    cover: &Sheet,
    under: Option<Surface>,
) {
    let book = scene.book;
    let opened = ease(book.cover(now));
    let last = book.last(now);
    // the spine goes from the closed cover's left edge to the middle; with the last page the
    // book grows to the size of the screen
    let grown = last.map_or(0.0, ease);
    let to = |from: f64, to: f64| from + (to - from) * grown;
    let half = (area.width as f64 / 2.0).floor();
    let place = Place {
        spine: place.spine - (place.width / 2.0).floor() * (1.0 - opened),
        middle: to(place.middle, area.y as f64 + area.height as f64 / 2.0),
        width: to(place.width, half + 1.0),
        height: to(place.height, area.height as f64),
    };
    let sheets =
        |place: &Place| Sheet::new(place.width as usize, place.height as usize, Stuff::Cloth);

    let boards = boards(&place);
    let mut board = sheets(&boards);
    board.body = 1.0 - grown;
    leaf(surface, area, &boards, 0.0, true, (&board, &board), ink);
    if opened >= 1.0 {
        leaf(surface, area, &boards, 1.0, true, (&board, &board), ink);
    }

    // the pages that lie: the one under all that turn, and the last one that came over
    let turns = book.turns();
    let mut fronts = vec![book.first()];
    fronts.extend(turns.iter().map(|turn| turn.next.clone()));
    let written = |lines: &Lines| page(scene, lines.clone(), &place, ink);
    let spine = area.x + area.width / 2;
    let body = 1.0 - grown;
    let right = match &under {
        Some(under) => screen_page(under, area, spine, false, body, ink),
        None => written(fronts.last().expect("the first page")),
    };
    leaf(surface, area, &place, 0.0, false, (&right, &right), ink);
    let turned: Vec<f64> = turns
        .iter()
        .map(|turn| ease_page(book::turned(turn, now)))
        .collect();
    let lying = turned.iter().take_while(|turned| **turned >= 1.0).count();
    if lying > 0 {
        let left = written(&turns[lying - 1].back);
        leaf(surface, area, &place, 1.0, false, (&left, &left), ink);
    } else if opened >= 1.0 {
        let mut inside = sheets(&place);
        inside.body = 0.7 * body;
        leaf(surface, area, &place, 1.0, false, (&inside, &inside), ink);
    }

    // what turns, the lowest first: on the right the latest, on the left the earliest
    enum Leaf {
        Cover,
        Page(usize),
        Last,
    }
    let mut leaves: Vec<(f64, Leaf)> = Vec::new();
    if opened < 1.0 {
        leaves.push((opened, Leaf::Cover));
    }
    for (i, &turned) in turned.iter().enumerate().skip(lying) {
        // a page can't pass the cover it lies under, nor the page before it
        let before = leaves.last().map_or(1.0, |(turned, _)| *turned);
        leaves.push((turned.min(before), Leaf::Page(i)));
    }
    if let Some(last) = last {
        let before = leaves.last().map_or(1.0, |(turned, _)| *turned);
        leaves.push((ease_page(last).min(before), Leaf::Last));
    }
    let (left, right): (Vec<_>, Vec<_>) =
        leaves.into_iter().partition(|(turned, _)| *turned >= 0.5);
    for (turned, which) in right.into_iter().rev().chain(left) {
        match which {
            Leaf::Cover => {
                let mut inside = sheets(&place);
                inside.body = 0.7;
                leaf(surface, area, &boards, turned, true, (cover, &inside), ink);
            }
            Leaf::Page(i) => {
                let sides = (written(&fronts[i]), written(&turns[i].back));
                leaf(
                    surface,
                    area,
                    &place,
                    turned,
                    false,
                    (&sides.0, &sides.1),
                    ink,
                );
            }
            Leaf::Last => {
                let Some(under) = &under else { continue };
                let front = written(fronts.last().expect("the first page"));
                let back = screen_page(under, area, spine, true, body, ink);
                leaf(surface, area, &place, turned, false, (&front, &back), ink);
            }
        }
    }
}

/// The pace of a page: lifted slowly, over fast, and laid down softly.
fn ease_page(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    // between a sine and a smoothstep, a little early
    0.5 - 0.5 * (t.powf(0.92) * PI).cos()
}

/// What was read, under the book.
fn counts(
    loading: &Loading,
    place: &Place,
    ink: &Ink,
    area: Rect,
    surface: &mut Surface,
    shown: f64,
) {
    let mut parts = Vec::new();
    let of = |done: usize, all: usize| match done >= all {
        true => thousands(all as u64),
        false => format!("{} of {}", thousands(done as u64), thousands(all as u64)),
    };
    let (read, all) = loading.files;
    parts.push((
        all.map_or_else(|| thousands(read as u64), |all| of(read, all)),
        "files",
    ));
    if loading.symbols > 0 {
        parts.push((thousands(loading.symbols as u64), "symbols"));
    }
    let (resolved, found) = loading.imports;
    if found > 0 {
        parts.push((of(resolved, found), "imports"));
    }
    let gap = 4;
    let width: usize = parts
        .iter()
        .map(|(number, what)| number.width() + 1 + what.width())
        .sum::<usize>()
        + gap * (parts.len() - 1);
    let under = (place.middle + place.height / 2.0).ceil() as u16;
    let y = (under + 2)
        .min(area.bottom().saturating_sub(1))
        .max(under + 1);
    if y >= area.bottom() || width > area.width as usize {
        return;
    }
    let mut x = area.x + (area.width - width as u16) / 2;
    for (number, what) in parts {
        surface.set_string(x, y, &number, ink.faint(ink.text, 0.8 * shown));
        x += number.width() as u16 + 1;
        surface.set_string(x, y, what, ink.faint(ink.dim, shown));
        x += (what.width() + gap) as u16;
    }
}
