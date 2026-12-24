//! The plain loading screen: what is read, in numbers, and how much of it in a bar where the end
//! is known. A repository read at once never shows it.

use std::time::Duration;

use tui::buffer::Buffer as Surface;
use vortex_core::unicode::width::UnicodeWidthStr;
use vortex_view::graphics::{Rect, Style};
use vortex_view::Theme;

use super::super::session::reading::Loading;
use super::paper::Ink;
use crate::dashboard::languages::thousands;

/// How long nothing is shown: a screen that comes and goes in less is a flash.
pub const PATIENCE: Duration = Duration::from_millis(200);

const LABEL: u16 = 11;
const BAR: u16 = 20;
const GAP: u16 = 2;
/// Room for the numbers, `2,114 of 9,870`.
const NUMBERS: u16 = 16;

/// A line of the screen: its name, how much of it is done when its end is known, its numbers.
struct Line {
    name: &'static str,
    done: Option<f64>,
    numbers: String,
}

fn lines(loading: &Loading) -> [Line; 3] {
    let share = |done: usize, all: usize| done as f64 / all.max(1) as f64;
    let count = |n: usize| match n {
        0 => String::new(),
        n => thousands(n as u64),
    };
    let of = |done: usize, all: usize| match done < all {
        true => format!("{} of {}", thousands(done as u64), thousands(all as u64)),
        false => thousands(all as u64),
    };
    let (read, all) = loading.files;
    let (resolved, found) = loading.imports;
    // the imports have an end once every file was counted
    let counted = loading.all_counted() && found > 0;
    [
        Line {
            name: "files",
            done: all.map(|all| share(read, all)),
            numbers: all.map_or_else(|| count(read), |all| of(read, all)),
        },
        Line {
            name: "symbols",
            done: loading.symbols_in.map(|(done, files)| share(done, files)),
            numbers: count(loading.symbols),
        },
        Line {
            name: "imports",
            done: counted.then(|| share(resolved, found)),
            numbers: match counted {
                true => of(resolved, found),
                false => count(found),
            },
        },
    ]
}

/// Draws how far `loading` is in the middle of `area`.
pub fn draw(loading: &Loading, theme: &Theme, area: Rect, surface: &mut Surface) {
    let ink = Ink::new(theme);
    let (full, empty) = match ink.ascii() {
        true => ("=", "-"),
        false => ("━", "─"),
    };
    let bar = match area.width.saturating_sub(LABEL + GAP + NUMBERS) {
        0..6 => 0,
        room => room.min(BAR),
    };
    let numbers = LABEL + if bar > 0 { bar + GAP } else { 0 };
    let width = (numbers + NUMBERS).min(area.width);
    let left = area.x + (area.width - width) / 2;
    let top = area.y + area.height.saturating_sub(4) / 2;
    let right = area.right();
    let mut put = |x: u16, y: u16, text: &str, style: Style| {
        if y < area.bottom() && x < right {
            surface.set_stringn(x, y, text, (right - x) as usize, style);
        }
    };
    for (y, line) in (top..).zip(lines(loading)) {
        put(left, y, line.name, ink.dim);
        if let Some(done) = line.done.filter(|_| bar > 0) {
            let cells = (done.clamp(0.0, 1.0) * bar as f64).floor() as usize;
            let x = left + LABEL;
            put(x, y, &full.repeat(cells), ink.accent);
            let rest = empty.repeat(bar as usize - cells);
            put(x + cells as u16, y, &rest, ink.faint(ink.dim, 0.6));
        }
        // (a number that is cut is another number: without its end, then)
        let count = line.numbers.split(" of ").next().unwrap_or_default();
        let room = (right - left).saturating_sub(numbers) as usize;
        let fits = line.numbers.width() <= room;
        let shown = if fits { &line.numbers } else { count };
        put(left + numbers, y, shown, ink.text);
    }
    if let Some(server) = &loading.waiting_for {
        let x = match server.width() as u16 + LABEL <= area.width {
            true => left + LABEL,
            false => area.x,
        };
        put(x, top + 3, server, ink.dim);
    }
}

/// Says why the repository can't be read.
pub fn failed(error: &str, theme: &Theme, area: Rect, surface: &mut Surface) {
    let ink = Ink::new(theme);
    let error = error.replace('\n', " ");
    let width = (error.width() as u16).min(area.width);
    let left = area.x + (area.width - width) / 2;
    let top = area.y + area.height.saturating_sub(1) / 2;
    surface.set_stringn(left, top, &error, area.width as usize, ink.text);
}
