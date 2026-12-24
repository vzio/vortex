//! What the book is made of: its colours, from the theme, and leaves of paper (or the cover) that
//! turn on the spine.
//!
//! A leaf is a sheet seen from above, hinged at the spine, whose free edge goes over from the
//! right to the left. It bends as paper does, its raised part is a little larger (nearer to the
//! eye) and its slope catches more or less light. Where colours mix (true colours), a leaf is a
//! surface with edges of an eighth of a cell; elsewhere, and in the ASCII character set, it is
//! drawn by its outline.

use std::f64::consts::PI;

use tui::buffer::Buffer as Surface;
use vortex_view::graphics::{Color, Modifier, Rect, Style};
use vortex_view::theme::DashboardCharset;
use vortex_view::Theme;

use crate::ui::diff_view::blend;

/// How much light a sheet lying flat has: the share of the text's colour in it.
const FLAT: f64 = 0.10;
/// How much larger the raised edge of a leaf looks.
const NEARER: f64 = 0.13;
/// How much a leaf bends, in radians, when it is upright.
const BEND: f64 = 1.1;

/// The share of its width from which a leaf's text isn't squeezed any more.
const WHOLE: f64 = 0.72;

const LOWER: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
const LEFT: [char; 9] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];

/// The colours of the scene.
#[derive(Debug, Clone)]
pub struct Ink {
    /// The desk, which is the editor's background.
    pub desk: Style,
    pub text: Style,
    pub dim: Style,
    /// The cover's: the colour of the dashboard's title.
    pub accent: Style,
    pub charset: DashboardCharset,
    /// Whether the colours mix: all of them true colours.
    mixes: bool,
}

/// What a sheet is of, for its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stuff {
    Paper,
    Cloth,
}

impl Ink {
    pub fn new(theme: &Theme) -> Self {
        let pick = |scopes: &[&str]| {
            let mut found = scopes.iter().filter_map(|scope| theme.try_get_exact(scope));
            found.find(|style| style.fg.is_some()).unwrap_or_default()
        };
        let foreground = |style: Style| Style {
            fg: style.fg,
            ..Style::default()
        };
        let desk = theme.get("ui.background");
        let text = foreground(pick(&["ui.text"]));
        let dim = foreground(pick(&["ui.text.inactive", "comment", "ui.linenr"]));
        let accent = foreground(pick(&["ui.dashboard.logo", "keyword", "ui.text.focus"]));
        let mixes = [desk.bg, text.fg, dim.fg, accent.fg]
            .iter()
            .all(|color| matches!(color, Some(Color::Rgb(..))));
        Self {
            desk,
            text,
            dim,
            accent,
            charset: theme.effects().dashboard_charset,
            mixes,
        }
    }

    pub fn mixes(&self) -> bool {
        self.mixes
    }

    pub fn ascii(&self) -> bool {
        self.charset == DashboardCharset::Ascii
    }

    /// Whether edges are drawn by their outline.
    pub fn outlined(&self) -> bool {
        !self.mixes || self.ascii()
    }

    /// The colour of `stuff` with `light` times the light it has lying flat.
    pub fn sheet(&self, stuff: Stuff, light: f64) -> Option<Color> {
        if !self.mixes {
            return self.desk.bg;
        }
        let (color, share) = match stuff {
            Stuff::Paper => (self.text.fg, FLAT),
            Stuff::Cloth => (self.accent.fg, FLAT * 2.0),
        };
        blend(self.desk.bg, color, (share * light).clamp(0.0, 1.0) as f32)
    }

    /// `style`, `share` of it there: the rest is the desk.
    pub fn faint(&self, style: Style, share: f64) -> Style {
        let share = share.clamp(0.0, 1.0);
        if !self.mixes {
            return match share < 0.5 {
                true => style.add_modifier(Modifier::DIM),
                false => style,
            };
        }
        Style {
            fg: blend(self.desk.bg, style.fg, share as f32).or(style.fg),
            ..style
        }
    }
}

/// A character of a sheet.
#[derive(Debug, Clone, Default)]
pub struct Glyph {
    pub symbol: String,
    pub style: Style,
}

/// What is written on a side of a leaf.
#[derive(Debug, Clone)]
pub struct Sheet {
    pub width: usize,
    pub height: usize,
    glyphs: Vec<Option<Glyph>>,
    pub stuff: Stuff,
    /// How much of the sheet's own colour it has: a page that becomes the screen has less and
    /// less.
    pub body: f64,
    /// Where its first character is on the screen once the leaf lies: what it shows is already
    /// in its place, and the leaf only uncovers it.
    pub fixed: Option<(i64, i64)>,
}

impl Sheet {
    pub fn new(width: usize, height: usize, stuff: Stuff) -> Self {
        Self {
            width,
            height,
            glyphs: vec![None; width * height],
            stuff,
            body: 1.0,
            fixed: None,
        }
    }

    pub fn set(&mut self, x: usize, y: usize, symbol: impl Into<String>, style: Style) {
        if x < self.width && y < self.height {
            let symbol = symbol.into();
            self.glyphs[y * self.width + x] = Some(Glyph { symbol, style });
        }
    }

    /// Writes `text` (of characters one column wide) from `x`, cut at `end`.
    pub fn write(&mut self, x: usize, y: usize, text: &str, style: Style, end: usize) -> usize {
        let mut at = x;
        for c in text.chars() {
            if at >= end {
                break;
            }
            self.set(at, y, c, style);
            at += 1;
        }
        at
    }

    fn get(&self, x: i64, y: i64) -> Option<&Glyph> {
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        if x >= self.width {
            return None;
        }
        self.glyphs.get(y * self.width + x)?.as_ref()
    }
}

/// The book lying open: the spine, the middle of its height, and the size of a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub spine: f64,
    pub middle: f64,
    pub width: f64,
    pub height: f64,
}

/// One column of a leaf on the screen.
#[derive(Debug, Clone, Copy)]
struct Strip {
    /// Where on the leaf, from the spine (0) to its free edge (1).
    along: f64,
    /// How high it is over the book, as a share of the page's width.
    high: f64,
    /// The slope of the leaf there: 0 flat on the right, π flat on the left.
    slope: f64,
    /// The part of the cell it covers, and whether that is its left part.
    cover: f64,
    left: bool,
}

/// The columns of a leaf `turned` (0 to 1), by the column of the screen.
fn strips(place: &Place, turned: f64, bend: f64) -> (i64, Vec<Option<Strip>>) {
    const STEPS: usize = 4;
    let count = (place.width.ceil() as usize).max(1) * STEPS;
    let step = 1.0 / count as f64;
    let lean = PI * turned;
    let bend = bend * lean.sin();
    let first = (place.spine - place.width).floor() as i64 - 1;
    let columns = (place.width * 2.0).ceil() as usize + 4;
    let mut strips: Vec<Option<Strip>> = vec![None; columns];
    // the free edge leads, the paper by the spine follows
    let slope = |along: f64| (lean + bend * (along - 0.55)).clamp(0.0, PI);
    let (mut x, mut high) = (0.0f64, 0.0f64);
    let (mut least, mut most) = (0.0f64, 0.0f64);
    for i in 0..count {
        let along = (i as f64 + 0.5) * step;
        let slope = slope(along);
        x += slope.cos() * step;
        high += slope.sin() * step;
        (least, most) = (least.min(x), most.max(x));
        let column = (place.spine + x * place.width).floor() as i64 - first;
        let Some(strip) = usize::try_from(column)
            .ok()
            .and_then(|column| strips.get_mut(column))
        else {
            continue;
        };
        if strip.as_ref().is_none_or(|strip| strip.high <= high) {
            *strip = Some(Strip {
                along,
                high,
                slope,
                cover: 1.0,
                left: true,
            });
        }
    }
    // the cells its edges end in
    for (edge, left) in [(most, true), (least, false)] {
        let at = place.spine + edge * place.width;
        let (cell, part) = (at.floor(), at - at.floor());
        let column = cell as i64 - first;
        let cover = if left { part } else { 1.0 - part };
        let Some(strip) = usize::try_from(column)
            .ok()
            .and_then(|column| strips.get_mut(column))
        else {
            continue;
        };
        if let Some(strip) = strip {
            if edge != 0.0 {
                (strip.cover, strip.left) = (cover, left);
            }
        }
    }
    (first, strips)
}

/// Draws a leaf `turned` (0 lies on the right, 1 on the left) over what is there: `front` faces up
/// until it stands, then `back`. A `stiff` one (the cover) doesn't bend.
pub fn leaf(
    surface: &mut Surface,
    area: Rect,
    place: &Place,
    turned: f64,
    stiff: bool,
    (front, back): (&Sheet, &Sheet),
    ink: &Ink,
) {
    let (first, strips) = strips(place, turned, if stiff { 0.0 } else { BEND });
    let lying = turned <= 0.0 || turned >= 1.0;
    // the column of its free edge
    let columns = strips.iter().enumerate();
    let columns = columns.filter_map(|(column, strip)| Some((strip.as_ref()?.along, column)));
    let edge = columns.max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, x)| x);
    // how much narrower than the leaf it looks
    let seen = strips.iter().flatten().count() as f64 / place.width.max(1.0);
    let body = if turned < 0.5 { front.body } else { back.body };
    if !lying {
        shadow(surface, area, place, first, &strips, ink, body);
    }
    for (column, strip) in strips.iter().enumerate() {
        let Some(strip) = strip else { continue };
        let x = first + column as i64;
        if x < area.left() as i64 || x >= area.right() as i64 {
            continue;
        }
        let facing = strip.slope < PI / 2.0;
        let sheet = if facing { front } else { back };
        // the light comes from the left: a raised page's back catches it, its front turns away
        let rise = strip.slope.sin();
        let gutter = 1.0 - 0.45 * (-strip.along * place.width / 2.2).exp();
        let light = if facing {
            1.0 - 0.75 * rise
        } else {
            1.0 + 1.5 * rise
        };
        let color = ink.sheet(sheet.stuff, light * gutter * sheet.body);
        let half = place.height / 2.0 * (1.0 + NEARER * strip.high * if stiff { 0.8 } else { 1.0 });
        let (top, bottom) = (place.middle - half, place.middle + half);
        // the text of a page seen from the side is a grey
        let flat = strip.slope.cos().abs();
        // squeezed while it stands; nearly flat, its letters stay whole, in their places
        let texture = if seen > WHOLE {
            let start = match (sheet.fixed, facing) {
                (Some((x, _)), _) => x,
                (None, true) => place.spine.round() as i64,
                (None, false) => place.spine.round() as i64 - sheet.width as i64,
            };
            x - start
        } else {
            let along = strip.along * sheet.width as f64;
            match facing {
                true => along as i64,
                false => (sheet.width as f64 - along) as i64,
            }
        };
        let first_row = match sheet.fixed {
            Some((_, y)) => y,
            None => (place.middle - sheet.height as f64 / 2.0).round() as i64,
        };
        let x = x as u16;
        for y in top.floor() as i64..bottom.ceil() as i64 {
            if y < area.top() as i64 || y >= area.bottom() as i64 {
                continue;
            }
            let from = (top - y as f64).clamp(0.0, 1.0);
            let to = (bottom - y as f64).clamp(0.0, 1.0);
            let Some(cell) = surface.get_mut(x, y as u16) else {
                continue;
            };
            let under = cell.bg;
            let whole = to - from >= 0.94 && strip.cover >= 0.94;
            if !whole && !ink.outlined() {
                let (c, solid) = if strip.cover < 0.94 {
                    match strip.left {
                        true => (LEFT[eighths(strip.cover)], true),
                        false => (LEFT[8 - eighths(strip.cover)], false),
                    }
                } else if from > 0.0 {
                    (LOWER[eighths(1.0 - from)], true)
                } else {
                    (LOWER[8 - eighths(to)], false)
                };
                let sheet = color.unwrap_or(under);
                let (fg, bg) = if solid {
                    (sheet, under)
                } else {
                    (under, sheet)
                };
                cell.reset();
                cell.set_char(c).set_fg(fg).set_bg(bg);
                continue;
            }
            if y < top.round() as i64 || y >= bottom.round() as i64 {
                continue;
            }
            cell.reset();
            cell.set_bg(color.or(ink.desk.bg).unwrap_or(Color::Reset));
            if ink.outlined() && sheet.body > 0.0 {
                let side = match column {
                    column if Some(column) == edge => Some(x as f64 + 0.5 > place.spine),
                    // a closed book has a back
                    _ if stiff && strip.along * place.width < 1.0 => Some(false),
                    _ => None,
                };
                let level = if y == top.round() as i64 {
                    Some(true)
                } else {
                    (y == bottom.round() as i64 - 1).then_some(false)
                };
                let c = match (level, side) {
                    (Some(_), Some(_)) if ink.ascii() => Some('+'),
                    (Some(_), None) if ink.ascii() => Some('-'),
                    (None, Some(_)) if ink.ascii() => Some('|'),
                    (Some(true), Some(true)) => Some('┐'),
                    (Some(true), Some(false)) => Some('┌'),
                    (Some(false), Some(true)) => Some('┘'),
                    (Some(false), Some(false)) => Some('└'),
                    (Some(_), None) => Some('─'),
                    (None, Some(_)) => Some('│'),
                    (None, None) => None,
                };
                if let Some(c) = c {
                    let light = if facing { 0.9 - 0.4 * rise } else { 1.0 };
                    cell.set_char(c)
                        .set_style(ink.faint(ink.dim, light * sheet.body));
                    continue;
                }
            }
            // (the rows of a raised leaf don't move apart: only its edges do)
            let Some(glyph) = sheet.get(texture, y - first_row) else {
                continue;
            };
            let share = if lying { 1.0 } else { flat.powf(0.7) };
            let style = if share < 1.0 {
                ink.faint(glyph.style, share)
            } else {
                glyph.style
            };
            cell.set_symbol(&glyph.symbol).set_style(style);
        }
    }
}

fn eighths(part: f64) -> usize {
    ((part * 8.0).round() as usize).min(8)
}

/// The shadow of a raised leaf on what lies beyond its free edge, away from the light.
fn shadow(
    surface: &mut Surface,
    area: Rect,
    place: &Place,
    first: i64,
    strips: &[Option<Strip>],
    ink: &Ink,
    body: f64,
) {
    if !ink.mixes {
        return;
    }
    let Some((edge, strip)) = strips
        .iter()
        .enumerate()
        .rev()
        .find_map(|(column, strip)| Some((column, strip.as_ref()?)))
    else {
        return;
    };
    let highest = strips.iter().flatten().map(|strip| strip.high);
    let high = highest.fold(strip.high, f64::max);
    let reach = (high * place.width * 0.35).max(1.0);
    let half = place.height / 2.0;
    let rows = (place.middle - half).floor() as i64..(place.middle + half).ceil() as i64;
    for away in 0..reach.ceil() as i64 {
        let x = first + edge as i64 + away;
        if x < area.left() as i64
            || x >= area.right() as i64
            || x as f64 >= place.spine + place.width
        {
            continue;
        }
        let dark = 0.6 * (1.0 - away as f64 / reach).powi(2) * body.max(0.35);
        for y in rows.clone() {
            if y < area.top() as i64 || y >= area.bottom() as i64 {
                continue;
            }
            if let Some(cell) = surface.get_mut(x as u16, y as u16) {
                let dim = |color| blend(Some(color), ink.desk.bg, dark as f32).unwrap_or(color);
                (cell.fg, cell.bg) = (dim(cell.fg), dim(cell.bg));
            }
        }
    }
}
