//! The drawing of a gantt chart: an axis of dates, and a row per task with its bar.

use super::dates::{self, DAY, HOUR, MINUTE, SECOND, WEEK};
use super::schedule::{Plan, Span};
use super::sheet::Sheet;
use super::{Chart, Task};
use crate::{text, Charset, Drawing, Error, Ink, Options};

/// The narrowest and the widest a time axis is.
const NARROWEST: usize = 24;
const WIDEST: usize = 100;
/// The most ticks that are tried on an axis.
const MOST_TICKS: usize = 1000;

/// What the ticks of an axis are apart.
#[derive(Debug, Clone, Copy)]
enum Step {
    /// Milliseconds, counted from a time on a round boundary.
    Fixed(i64),
    Months(i64),
}

impl Step {
    /// About how long it is, in milliseconds.
    fn length(self) -> f64 {
        match self {
            Self::Fixed(ms) => ms as f64,
            Self::Months(months) => months as f64 * 30.4375 * DAY as f64,
        }
    }
}

/// The steps an axis chooses from, the finest first.
fn steps() -> Vec<Step> {
    let mut out = Vec::new();
    for (unit, counts) in [
        (1, &[1, 2, 5, 10, 20, 50, 100, 200, 500][..]),
        (SECOND, &[1, 2, 5, 10, 15, 30]),
        (MINUTE, &[1, 2, 5, 10, 15, 30]),
        (HOUR, &[1, 2, 3, 6, 12]),
        (DAY, &[1, 2]),
        (WEEK, &[1, 2]),
    ] {
        out.extend(counts.iter().map(|n| Step::Fixed(n * unit)));
    }
    out.extend([1, 2, 3, 6].map(Step::Months));
    out.extend([1, 2, 5, 10, 20, 50, 100, 500, 1000, 5000].map(|years| Step::Months(years * 12)));
    out
}

/// The ticks from `from` to `to`, on round times.
fn ticks(step: Step, week_starts: usize, from: i64, to: i64) -> Vec<i64> {
    let mut out = Vec::new();
    match step {
        Step::Fixed(ms) => {
            // weeks start on a day of the week: 1970-01-04 was a Sunday
            let origin = if ms % WEEK == 0 {
                (3 + week_starts as i64) * DAY
            } else {
                0
            };
            let mut at = origin + (from - origin).div_euclid(ms) * ms;
            while at <= to && out.len() < MOST_TICKS {
                if at >= from {
                    out.push(at);
                }
                at += ms;
            }
        }
        Step::Months(months) => {
            let p = dates::parts(from);
            let mut at = (p.year * 12 + p.month - 1).div_euclid(months) * months;
            while out.len() < MOST_TICKS {
                let time = dates::days(at.div_euclid(12), at.rem_euclid(12) + 1, 1) * DAY;
                if time > to {
                    break;
                }
                if time >= from {
                    out.push(time);
                }
                at += months;
            }
        }
    }
    out
}

/// `tickInterval 2week`, when it is one.
fn interval(text: &str) -> Option<Step> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let count: i64 = text[..digits]
        .parse()
        .ok()
        .filter(|n| (1..=10_000).contains(n))?;
    Some(match &text[digits..] {
        "millisecond" => Step::Fixed(count),
        "second" => Step::Fixed(count * SECOND),
        "minute" => Step::Fixed(count * MINUTE),
        "hour" => Step::Fixed(count * HOUR),
        "day" => Step::Fixed(count * DAY),
        "week" => Step::Fixed(count * WEEK),
        "month" => Step::Months(count),
        "year" => Step::Months(count * 12),
        _ => return None,
    })
}

/// How a time is written when `axisFormat` doesn't say, for ticks `step` apart.
struct Style<'a> {
    step: Step,
    format: Option<&'a str>,
    /// Whether the chart is longer than a day.
    days: bool,
    has_date: bool,
}

impl Style<'_> {
    fn label(&self, time: i64) -> String {
        if let Some(format) = self.format {
            return dates::write(time, format);
        }
        let format = match self.step {
            Step::Months(n) if n >= 12 => "%Y",
            Step::Months(_) => "%b %Y",
            Step::Fixed(ms) if ms >= DAY => "%b %d",
            Step::Fixed(_) if self.days && self.has_date && time.rem_euclid(DAY) == 0 => "%b %d",
            Step::Fixed(ms) if ms >= MINUTE => "%H:%M",
            Step::Fixed(ms) if ms >= SECOND => "%H:%M:%S",
            Step::Fixed(_) if self.days => "%H:%M:%S.%L",
            Step::Fixed(_) => "%S.%Ls",
        };
        dates::write(time, format)
    }

    /// The start of a task, written after its bar.
    fn start(&self, time: i64) -> String {
        if let Some(format) = self.format {
            return dates::write(time, format);
        }
        let format = match self.step {
            _ if !self.has_date && self.step.length() >= MINUTE as f64 => "%H:%M",
            Step::Months(n) if n >= 12 => "%Y-%m",
            Step::Months(_) => "%Y-%m-%d",
            Step::Fixed(ms) if ms >= DAY => "%b %d",
            _ if self.days => "%b %d %H:%M",
            Step::Fixed(ms) if ms >= MINUTE => "%H:%M",
            Step::Fixed(ms) if ms >= SECOND => "%H:%M:%S",
            Step::Fixed(_) => "%S.%L",
        };
        dates::write(time, format)
    }

    /// What stands left of the axis: the year or the day that its labels leave out.
    fn context(&self, from: i64, to: i64, has_year: bool) -> String {
        let format = match self.step {
            _ if self.format.is_some() || !has_year => return String::new(),
            Step::Fixed(ms) if ms >= DAY => "%Y",
            Step::Fixed(_) => "%Y-%m-%d",
            Step::Months(_) => return String::new(),
        };
        let first = dates::write(from, format);
        let last = dates::write(to, format);
        match first == last {
            true => first,
            false if format == "%Y" => format!("{first}-{last}"),
            false => first,
        }
    }
}

/// A length of time, shortly.
fn duration(ms: i64) -> String {
    let (unit, name) = match ms {
        _ if ms == 0 => return "0".to_string(),
        _ if ms < SECOND => (1, "ms"),
        _ if ms < MINUTE => (SECOND, "s"),
        _ if ms < HOUR => (MINUTE, "m"),
        _ if ms < 2 * DAY => (HOUR, "h"),
        _ if ms < 730 * DAY => (DAY, "d"),
        _ => (365 * DAY + DAY / 4, "y"),
    };
    let tenths = (ms as f64 * 10.0 / unit as f64).round() as i64;
    match tenths % 10 {
        0 => format!("{}{name}", tenths / 10),
        rest => format!("{}.{rest}{name}", tenths / 10),
    }
}

/// The characters of a chart.
struct Glyphs {
    plain: &'static str,
    active: &'static str,
    done: &'static str,
    vert: &'static str,
    tick: &'static str,
    rule: &'static str,
}

fn glyphs(charset: Charset) -> Glyphs {
    match charset {
        Charset::Boxes => Glyphs {
            plain: "█",
            active: "▓",
            done: "░",
            vert: "┆",
            tick: "┬",
            rule: "─",
        },
        Charset::Ascii => Glyphs {
            plain: "#",
            active: "=",
            done: "-",
            vert: ":",
            tick: "+",
            rule: "-",
        },
    }
}

/// Where times are on the axis.
#[derive(Clone, Copy)]
struct Scale {
    from: i64,
    to: i64,
    /// The column the axis starts at, and how wide it is.
    x: usize,
    cells: usize,
}

impl Scale {
    /// The column of `time`, from the start of the axis: `cells` for the very end.
    fn column(&self, time: i64) -> usize {
        let share = (time - self.from) as f64 / (self.to - self.from) as f64;
        ((share * self.cells as f64).round().max(0.0) as usize).min(self.cells)
    }
}

/// The widths of the columns.
struct Layout {
    /// The names stand on rows of their own, above their bars.
    stacked: bool,
    names: usize,
    cells: usize,
    /// The widths of the start and of the duration after the bar; 0 leaves one out.
    starts: usize,
    lengths: usize,
}

impl Layout {
    fn new(width: usize, names: usize, starts: usize, lengths: usize) -> Self {
        let gutter = names.min((width * 2 / 5).max(14));
        let beside = |info: usize| width.saturating_sub(gutter + 2 + info);
        let both = starts + lengths + 4;
        let (cells, starts, lengths, stacked) = if beside(both) >= NARROWEST + 8 {
            (beside(both), starts, lengths, false)
        } else if beside(lengths + 2) >= NARROWEST {
            (beside(lengths + 2), 0, lengths, false)
        } else if beside(0) >= NARROWEST {
            (beside(0), 0, 0, false)
        } else {
            let cells = width.saturating_sub(lengths + 6);
            (cells, 0, lengths, true)
        };
        Self {
            stacked,
            names: gutter,
            cells: cells.clamp(NARROWEST, WIDEST),
            starts,
            lengths,
        }
    }
}

pub(super) fn draw(chart: &Chart, plan: &Plan, options: &Options) -> Result<Drawing, Error> {
    let mut sheet = Sheet::default();
    sheet.title(&chart.title, options.width);
    if !chart.tasks.is_empty() {
        Painter::new(chart, plan, options).paint(&mut sheet);
    }
    sheet.finish(options.charset)
}

struct Painter<'a> {
    chart: &'a Chart,
    plan: &'a Plan,
    width: usize,
    glyphs: Glyphs,
    layout: Layout,
    scale: Scale,
    style: Style<'a>,
}

/// The name of a task as it is written left of its bar.
fn name_of(task: &Task) -> Vec<String> {
    let mut name = task.name.clone();
    if task.tags.crit {
        if let Some(first) = name.first_mut() {
            first.insert_str(0, "! ");
        }
    }
    name
}

impl<'a> Painter<'a> {
    fn new(chart: &'a Chart, plan: &'a Plan, options: &Options) -> Self {
        let spans = &plan.spans;
        let from = spans.iter().map(|span| span.start).min().unwrap_or(0);
        let mut to = spans.iter().map(|span| span.drawn).max().unwrap_or(0);
        if to <= from {
            let unit = if plan.format.has_date() { DAY } else { MINUTE };
            to = from + unit;
        }
        let indent = if chart.sections.is_empty() { 0 } else { 2 };
        let names = chart
            .tasks
            .iter()
            .filter(|task| !task.tags.vert)
            .map(|task| text::widest(&name_of(task)) + indent)
            .max()
            .unwrap_or(0)
            .max(4);
        let style = |step| Style {
            step,
            format: chart.axis_format.as_deref(),
            days: to - from > DAY,
            has_date: plan.format.has_date(),
        };
        // the columns after the bars are as wide as the longest of each
        let rough = style(rough_step(to - from));
        let starts = spans
            .iter()
            .map(|span| text::width(&rough.start(span.start)))
            .max();
        let lengths = chart
            .tasks
            .iter()
            .zip(spans)
            .map(|(task, span)| text::width(&length_of(task, span)))
            .max();
        let layout = Layout::new(
            options.width,
            names,
            starts.unwrap_or(0),
            lengths.unwrap_or(0),
        );
        let x = if layout.stacked {
            indent + 2
        } else {
            layout.names + 2
        };
        let scale = Scale {
            from,
            to,
            x,
            cells: layout.cells,
        };
        let per_cell = (to - from) as f64 / scale.cells as f64;
        let written = chart.tick_interval.as_deref().and_then(interval);
        let step = written
            .filter(|step| (to - from) as f64 / step.length() <= scale.cells as f64)
            .unwrap_or_else(|| {
                steps()
                    .into_iter()
                    .find(|&step| {
                        let label = style(step).label(from);
                        step.length() / per_cell >= (text::width(&label) + 2) as f64
                    })
                    .unwrap_or(Step::Months(60_000))
            });
        Self {
            chart,
            plan,
            width: options.width,
            glyphs: glyphs(options.charset),
            layout,
            scale,
            style: style(step),
        }
    }

    fn paint(&self, sheet: &mut Sheet) {
        self.axis(sheet);
        self.markers(sheet);
        let top = sheet.height();
        let mut section = None;
        let mut bars = Vec::new();
        for (task, span) in self.chart.tasks.iter().zip(&self.plan.spans) {
            if task.tags.vert {
                continue;
            }
            if task.section != section {
                section = task.section;
                self.section(sheet, section, sheet.height() > top);
            }
            bars.push(self.task(sheet, task, span));
        }
        self.verticals(sheet, &bars);
        if bars.len() > 15 {
            self.ruler(sheet, sheet.height());
            self.labels(sheet, sheet.height());
        }
        self.notes(sheet);
    }

    fn section(&self, sheet: &mut Sheet, section: Option<usize>, gap: bool) {
        let Some(name) = section.and_then(|at| self.chart.sections.get(at)) else {
            return;
        };
        if gap {
            sheet.blank();
        }
        for line in text::wrap_all(name, self.width.max(20)) {
            sheet.put(0, sheet.height(), line, Ink::Text);
        }
    }

    /// The labels of the ticks, those that don't touch the one before.
    fn labels(&self, sheet: &mut Sheet, row: usize) {
        sheet.put(0, row, "", Ink::Text);
        let end = self.scale.x + self.scale.cells;
        let room = self.width.max(end + 1);
        let mut free = self.scale.x;
        for time in self.ticks() {
            let x = self.scale.x + self.scale.column(time);
            let label = self.style.label(time);
            let wide = text::width(&label);
            if x >= free && x <= end && x + wide <= room {
                sheet.put(x, row, label, Ink::Text);
                free = x + wide + 1;
            }
        }
    }

    fn ticks(&self) -> Vec<i64> {
        ticks(
            self.style.step,
            self.chart.week_starts,
            self.scale.from,
            self.scale.to,
        )
    }

    fn ruler(&self, sheet: &mut Sheet, row: usize) {
        let mut rule = vec![self.glyphs.rule; self.scale.cells + 1];
        for time in self.ticks() {
            rule[self.scale.column(time)] = self.glyphs.tick;
        }
        sheet.put(self.scale.x, row, rule.concat(), Ink::Line);
    }

    fn axis(&self, sheet: &mut Sheet) {
        let context =
            self.style
                .context(self.scale.from, self.scale.to, self.plan.format.has_year());
        let beside = !self.layout.stacked && text::width(&context) <= self.layout.names;
        let mut row = sheet.height();
        if beside {
            sheet.put(0, row, context, Ink::Text);
        } else if !context.is_empty() {
            // no room beside the axis: on a row of its own above it
            sheet.put(self.scale.x, row, context, Ink::Text);
            row += 1;
        }
        self.labels(sheet, row);
        self.ruler(sheet, sheet.height());
    }

    /// The names of the `vert` markers, under the axis at their columns.
    fn markers(&self, sheet: &mut Sheet) {
        let mut taken: Vec<(usize, usize)> = Vec::new();
        let first = sheet.height();
        let mut marks: Vec<(usize, &Task)> = self
            .verts()
            .map(|(task, span)| (self.vert_column(span), task))
            .collect();
        marks.sort_by_key(|mark| mark.0);
        for (column, task) in marks {
            let label = format!("{}{}", self.glyphs.vert, task.name.join(" "));
            let room = self.width.max(self.scale.x + self.scale.cells);
            for (at, line) in text::wrap(&label, room.saturating_sub(column).max(16))
                .into_iter()
                .enumerate()
            {
                let x = column.min(room.saturating_sub(text::width(&line)));
                let row = taken
                    .iter()
                    .filter(|(_, end)| *end + 1 > x)
                    .map(|(row, _)| row + 1)
                    .max()
                    .unwrap_or(first + at);
                taken.push((row, x + text::width(&line)));
                sheet.put(x, row, line, Ink::Text);
            }
        }
    }

    fn verts(&self) -> impl Iterator<Item = (&'a Task, &'a Span)> {
        self.chart
            .tasks
            .iter()
            .zip(&self.plan.spans)
            .filter(|(task, _)| task.tags.vert)
    }

    fn vert_column(&self, span: &Span) -> usize {
        self.scale.x + self.scale.column(span.start).min(self.scale.cells - 1)
    }

    /// The lines of the `vert` markers, down the rows of bars where no bar is.
    fn verticals(&self, sheet: &mut Sheet, bars: &[(usize, usize, usize)]) {
        for (_, span) in self.verts() {
            let x = self.vert_column(span);
            for &(row, from, to) in bars {
                if x < from || x >= to {
                    sheet.put(x, row, self.glyphs.vert, Ink::Line);
                }
            }
        }
    }

    /// A task's rows. Returns the row of its bar and the columns the bar takes.
    fn task(&self, sheet: &mut Sheet, task: &Task, span: &Span) -> (usize, usize, usize) {
        let indent = if self.chart.sections.is_empty() { 0 } else { 2 };
        let name = name_of(task);
        let mut row = sheet.height();
        if self.layout.stacked {
            for line in text::wrap_all(&name, self.width.saturating_sub(indent).max(12)) {
                sheet.put(indent, row, line, Ink::Text);
                row += 1;
            }
        } else {
            let room = self.layout.names.saturating_sub(indent).max(8);
            for (at, line) in text::wrap_all(&name, room).into_iter().enumerate() {
                sheet.put(indent, row + at, line, Ink::Text);
            }
        }
        let cells = self.scale.cells;
        let (from, bar) = if task.tags.milestone {
            let middle = span.start + (span.end - span.start) / 2;
            (self.scale.column(middle).min(cells - 1), "*".to_string())
        } else {
            let from = self.scale.column(span.start).min(cells - 1);
            let to = self.scale.column(span.drawn).clamp(from + 1, cells);
            let glyph = match task.tags {
                tags if tags.done => self.glyphs.done,
                tags if tags.active => self.glyphs.active,
                _ => self.glyphs.plain,
            };
            (from, glyph.repeat(to - from))
        };
        let from = self.scale.x + from;
        let to = from + text::width(&bar);
        let ink = if task.tags.milestone || task.tags.crit {
            Ink::Arrow
        } else {
            Ink::Line
        };
        sheet.put(from, row, bar, ink);
        let mut x = self.scale.x + cells + 2;
        if self.layout.starts > 0 {
            let time = if task.tags.milestone {
                span.start + (span.end - span.start) / 2
            } else {
                span.start
            };
            sheet.put(x, row, self.style.start(time), Ink::Line);
            x += self.layout.starts + 2;
        }
        if self.layout.lengths > 0 {
            sheet.put(x, row, length_of(task, span), Ink::Line);
        }
        (row, from, to)
    }

    /// The marks in use, and the days that are excluded.
    fn notes(&self, sheet: &mut Sheet) {
        let used = |test: fn(&Task) -> bool| self.chart.tasks.iter().any(test);
        let mut legend = Vec::new();
        if used(|task| task.tags.done) {
            legend.push(format!("{} done", self.glyphs.done));
        }
        if used(|task| task.tags.active) {
            legend.push(format!("{} active", self.glyphs.active));
        }
        if used(|task| task.tags.crit) {
            legend.push("! critical".to_string());
        }
        if !legend.is_empty() && used(|task| !(task.tags.done || task.tags.active)) {
            legend.insert(0, format!("{} planned", self.glyphs.plain));
        }
        if used(|task| task.tags.milestone) {
            legend.push("* milestone".to_string());
        }
        let mut notes = Vec::new();
        if !legend.is_empty() {
            notes.push(legend.join("   "));
        }
        let days: Vec<&str> = self
            .chart
            .excludes
            .iter()
            .map(|(_, word)| word.as_str())
            .filter(|word| !word.eq_ignore_ascii_case("weekdays"))
            .collect();
        if !days.is_empty() {
            notes.push(format!("excluded: {}", days.join(", ")));
        }
        if notes.is_empty() {
            return;
        }
        sheet.blank();
        for line in text::wrap_all(&notes, self.width.max(20)) {
            sheet.put(0, sheet.height(), line, Ink::Text);
        }
    }
}

/// The step a chart of this length has on an axis of ordinary width: for the columns after it.
fn rough_step(length: i64) -> Step {
    steps()
        .into_iter()
        .find(|step| step.length() * 7.0 >= length as f64)
        .unwrap_or(Step::Months(60_000))
}

/// What is said of how long a task takes.
fn length_of(task: &Task, span: &Span) -> String {
    if task.tags.milestone {
        String::new()
    } else if span.written {
        task.end.clone()
    } else {
        duration(span.drawn - span.start)
    }
}
