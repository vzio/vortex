//! Drawing the blocks of the dashboard: the title, the project, the languages and the shimmer.

use std::time::Instant;

use vortex_core::unicode::width::UnicodeWidthStr;
use vortex_view::graphics::Rect;

use tui::buffer::Buffer as Surface;

use crate::dashboard::languages::{self, display_name, thousands, Counts, OTHER};
use crate::dashboard::title::{self};
use crate::dashboard::wrap::{self, Span};
use crate::ui::glitch;

use super::{
    layout::Layout,
    rows::{legend_columns, legend_rows, project_rows, Value, LABEL, LANGUAGES},
    spans_width, Canvas, Model, Styles,
};

pub(super) const SPINNER: [&str; 4] = ["◜", "◝", "◞", "◟"];

pub(super) fn spinner(born: Instant, now: Instant) -> &'static str {
    let frame = now.saturating_duration_since(born).as_millis() / 100;
    SPINNER[frame as usize % SPINNER.len()]
}

/// The title at `x`, `y`: the letters in the title's style, their shadow in its own.
pub(super) fn draw_title(canvas: &mut Canvas, cells: &[title::Cell], x: u16, y: u16, s: &Styles) {
    let mut buf = [0; 4];
    for cell in cells {
        let style = if cell.letter { s.logo } else { s.shadow };
        canvas.text(
            x + cell.x,
            y + cell.y,
            cell.c.encode_utf8(&mut buf),
            style,
            1,
        );
    }
}

/// The glitch of the title, over its letters (not their shadow) that are on screen.
pub(super) fn glitch_title(
    surface: &mut Surface,
    glitch: &mut glitch::Glitch,
    cells: &[title::Cell],
    x: u16,
    y: u16,
    area: Rect,
    now: Instant,
) {
    let places: Vec<(u16, u16)> = cells
        .iter()
        .filter(|cell| cell.letter)
        .map(|cell| (x + cell.x, y + cell.y))
        .filter(|&(x, y)| x < area.right() && y < area.bottom())
        .collect();
    glitch.draw(now, surface, &places);
}

/// A heading: a word, and details after it (dimmed) or a spinner while its section loads.
pub(super) fn draw_heading(
    canvas: &mut Canvas,
    x: u16,
    y: u16,
    width: u16,
    title: &str,
    detail: Vec<Span>,
    s: &Styles,
) {
    let end = canvas.text(x, y, title, s.heading, width);
    let room = width.saturating_sub(end - x + 2);
    let detail_width = spans_width(&detail).min(room);
    // details on the right
    canvas.spans(x + width - detail_width, y, &detail, detail_width);
}

/// A placeholder with a light running along it.
pub fn shimmer(width: u16, born: Instant, now: Instant, s: &Styles) -> Vec<Span> {
    let width = width as i64;
    let band = 4;
    let step = (now.saturating_duration_since(born).as_millis() / 45) as i64;
    let at = step % (width + band * 2) - band;
    (0..width)
        .map(|i| {
            let lit = i >= at && i < at + band;
            ("─".to_string(), if lit { s.value } else { s.track })
        })
        .collect()
}

/// Where a row of the project section is in the cascade of values typing in: the top one first.
pub(super) fn place(row: usize) -> f64 {
    row as f64 / 6.0
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_project(
    canvas: &mut Canvas,
    model: &Model,
    x: u16,
    y: u16,
    width: u16,
    layout: Layout,
    now: Instant,
    s: &Styles,
) -> u16 {
    let born = model.timeline.born;
    let rows = project_rows(model.stats, s, layout.worktrees);
    let loading = rows.iter().any(|row| matches!(row.value, Value::Loading));
    let dir = match model.stats.work_dir.get() {
        Some((Ok(dir), _)) => dir,
        _ => model.dir.to_path_buf(),
    };
    let mut detail = vec![(
        vortex_stdx::path::fold_home_dir(&dir).display().to_string(),
        s.detail,
    )];
    if loading {
        detail.insert(0, (format!("{} ", spinner(born, now)), s.spinner));
    }
    draw_heading(canvas, x, y, width, "PROJECT", detail, s);
    let value_width = width.saturating_sub(LABEL);
    let mut row_y = y + 1;
    for (i, row) in rows.iter().enumerate() {
        canvas.text(
            x,
            row_y,
            &row.label,
            row.label_style.unwrap_or(s.label),
            LABEL,
        );
        let lines = row.lines(value_width, layout.wrap);
        // the shimmer until the value is in and its turn in the cascade comes, then typing in
        let typed = match &row.value {
            Value::Ready(_, at) => model.timeline.typed(*at, place(i), now),
            Value::Loading => 0.0,
        };
        if typed == 0.0 {
            let shimmer = shimmer(value_width.min(14), born, now, s);
            canvas.spans(x + LABEL, row_y, &shimmer, value_width);
        } else {
            let shown = (wrap::columns(&lines) as f64 * typed).ceil() as usize;
            for (line, spans) in wrap::typed(&lines, shown).iter().enumerate() {
                canvas.spans(x + LABEL, row_y + line as u16, spans, value_width);
            }
        }
        row_y += lines.len() as u16;
    }
    row_y - y
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_languages(
    canvas: &mut Canvas,
    model: &Model,
    x: u16,
    y: u16,
    width: u16,
    layout: Layout,
    now: Instant,
    s: &Styles,
) -> u16 {
    let born = model.timeline.born;
    let counts: Counts = model.stats.languages.lock().unwrap().clone();
    let done = model.stats.languages_done.get();
    let total = counts.total();
    // the total types in last in the cascade
    let typed = match &done {
        Some((_, at)) => model.timeline.typed(*at, 1.0, now),
        None => 0.0,
    };

    // the heading: the total once counted, the files so far while counting
    let detail = match &done {
        Some((Err(err), _)) if typed > 0.0 => vec![(err.clone(), s.label)],
        Some((Ok(()), _)) if typed > 0.0 => {
            let mut spans = vec![(format!("{} lines", thousands(total)), s.detail)];
            if counts.unreadable > 0 {
                spans.push((
                    format!(" · {} unreadable", thousands(counts.unreadable as u64)),
                    s.label,
                ));
            }
            let full = spans_width(&spans) as usize;
            let shown = (full as f64 * typed).ceil() as usize;
            let mut spans = wrap::typed(&[spans], shown).remove(0);
            // right-aligned as it types in
            let pad = full.saturating_sub(spans_width(&spans) as usize);
            spans.insert(0, (" ".repeat(pad), s.detail));
            spans
        }
        _ => {
            let mut spans = vec![(format!("{} ", spinner(born, now)), s.spinner)];
            match counts.files {
                Some(files) => spans.push((
                    format!(
                        "{} of {} files",
                        thousands(counts.done as u64),
                        thousands(files as u64)
                    ),
                    s.detail,
                )),
                None => spans.push(("listing files".into(), s.detail)),
            }
            spans
        }
    };
    draw_heading(canvas, x, y, width, "LANGUAGES", detail, s);

    // the bar: the share of each language, over the part of the files read so far, filling in
    // over the loading time at least
    let shares = languages::shares(&counts.lines, LANGUAGES);
    let filled = model.timeline.filled(counts.progress(), now);
    let filled = (width as f64 * filled).round() as u16;
    let widths = languages::widths(&shares, filled);
    let mut col = x;
    for (i, (share, cells)) in shares.iter().zip(&widths).enumerate() {
        let style = s.language(i, &share.language);
        canvas.text(col, y + 1, &"━".repeat(*cells as usize), style, *cells);
        col += cells;
    }
    if col < x + width {
        let rest = x + width - col;
        let track = if done.is_some() && filled == width {
            vec![("─".repeat(rest as usize), s.track)]
        } else {
            shimmer(rest, born, now, s)
        };
        canvas.spans(col, y + 1, &track, rest);
    }

    // the names under it, in a grid, as many rows as the layout has
    let columns = legend_columns(width);
    let gap = 3;
    let cell = (width + gap) / columns - gap;
    for (i, share) in shares.iter().enumerate() {
        let (row, column) = (i as u16 / columns, i as u16 % columns);
        if row >= layout.legend {
            break;
        }
        let name = if share.language == OTHER {
            OTHER.to_string()
        } else {
            display_name(&share.language)
        };
        let lines = thousands(share.lines);
        let cell_x = x + column * (cell + gap);
        canvas.text(cell_x, y + 2 + row, "■ ", s.language(i, &share.language), 2);
        let name_width = cell.saturating_sub(lines.width() as u16 + 3);
        canvas.text(cell_x + 2, y + 2 + row, &name, s.value, name_width);
        let lines_width = (lines.width() as u16).min(cell);
        canvas.text(
            cell_x + cell - lines_width,
            y + 2 + row,
            &lines,
            s.detail,
            lines_width,
        );
    }
    2 + legend_rows(width, layout.legend)
}
