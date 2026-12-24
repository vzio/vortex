//! When each task runs, as Mermaid finds it: starts and ends as dates, durations, `after` and
//! `until` (of tasks written anywhere), and excluded days that push an end out.

use std::collections::{BTreeMap, BTreeSet};

use super::dates::{self, Format, DAY};
use super::{Chart, Task};
use crate::Error;

/// The most days that exclusions may add to one task, as in Mermaid.
const MOST_PUSHED: usize = 10_000;
/// The most days that are looked at for exclusions, over all the tasks.
const MOST_WALKED: usize = 2_000_000;

#[derive(Debug, Clone, Copy)]
pub(super) struct Span {
    pub start: i64,
    /// Where the next task may start.
    pub end: i64,
    /// Where the bar ends: before the excluded days that follow it.
    pub drawn: i64,
    /// The duration as written, when the end was written as one.
    pub written: bool,
}

pub(super) struct Plan {
    pub spans: Vec<Span>,
    pub format: Format,
}

/// The days no work is done on.
struct Calendar {
    weekends: bool,
    friday: bool,
    weekdays: [bool; 7],
    days: BTreeSet<i64>,
    included: BTreeSet<i64>,
}

impl Calendar {
    fn new(chart: &Chart, format: &Format) -> Result<Self, Error> {
        let mut calendar = Self {
            weekends: false,
            friday: chart.friday_weekend,
            weekdays: [false; 7],
            days: BTreeSet::new(),
            included: BTreeSet::new(),
        };
        let date = |word: &str| {
            format
                .parse(word)
                .or_else(|| dates::iso(word))
                .map(|time| time.div_euclid(DAY))
        };
        for (line, word) in &chart.excludes {
            let lower = word.to_ascii_lowercase();
            let weekday = dates::WEEKDAYS
                .iter()
                .position(|name| name.eq_ignore_ascii_case(word));
            if lower == "weekends" || weekday.is_some() {
                if !format.has_year() {
                    return Err(Error::at(
                        *line,
                        format!("`{word}` can't be known without a year in the dates"),
                    ));
                }
                calendar.weekends |= weekday.is_none();
                if let Some(day) = weekday {
                    calendar.weekdays[day] = true;
                }
            } else if let Some(day) = date(word) {
                calendar.days.insert(day);
            } else if lower != "weekdays" {
                // Mermaid's own examples write `weekdays`, which it says it doesn't know
                return Err(Error::at(*line, format!("`{word}` is no day to exclude")));
            }
        }
        for (line, word) in &chart.includes {
            let day = date(word).ok_or_else(|| Error::at(*line, format!("`{word}` is no date")))?;
            calendar.included.insert(day);
        }
        Ok(calendar)
    }

    fn is_empty(&self) -> bool {
        !self.weekends && self.weekdays == [false; 7] && self.days.is_empty()
    }

    fn excluded(&self, time: i64) -> bool {
        let day = time.div_euclid(DAY);
        if self.included.contains(&day) {
            return false;
        }
        let weekday = dates::weekday(day);
        let first = if self.friday { 5 } else { 6 };
        let weekend = self.weekends && (weekday == first || weekday == (first + 1) % 7);
        weekend || self.weekdays[weekday] || self.days.contains(&day)
    }

    /// The end of a task and of its bar, with a day added for each excluded one.
    fn push(&self, start: i64, mut end: i64, walked: &mut usize) -> Option<(i64, i64)> {
        let mut day = start + DAY;
        let mut drawn = end;
        let mut excluded = false;
        let mut pushed = 0;
        while day <= end {
            *walked += 1;
            if *walked > MOST_WALKED {
                return None;
            }
            if !excluded {
                drawn = end;
            }
            excluded = self.excluded(day);
            if excluded {
                end += DAY;
                pushed += 1;
                if pushed > MOST_PUSHED {
                    return None;
                }
            }
            day += DAY;
        }
        dates::checked(end)?;
        Some((end, drawn))
    }
}

/// `after a b` or `until a b`: the ids named.
fn references<'a>(field: &'a str, word: &str) -> Option<Vec<&'a str>> {
    let rest = field.strip_prefix(word)?;
    rest.starts_with(char::is_whitespace)
        .then(|| rest.split_whitespace().collect())
}

pub(super) fn plan(chart: &Chart) -> Result<Plan, Error> {
    let format = Format::new(&chart.date_format);
    let calendar = Calendar::new(chart, &format)?;
    let ids: BTreeMap<&str, usize> = chart
        .tasks
        .iter()
        .enumerate()
        .filter_map(|(at, task)| Some((task.id.as_deref()?, at)))
        .collect();
    let mut scheduler = Scheduler {
        chart,
        format: &format,
        calendar,
        ids,
        starts: vec![None; chart.tasks.len()],
        spans: vec![None; chart.tasks.len()],
        walked: 0,
    };
    loop {
        let mut progress = false;
        for at in 0..chart.tasks.len() {
            progress |= scheduler.resolve(at)?;
        }
        if !progress {
            break;
        }
    }
    let spans = scheduler
        .spans
        .iter()
        .zip(&chart.tasks)
        .map(|(span, task)| {
            span.ok_or_else(|| Error::at(task.line, "the tasks wait for each other"))
        })
        .collect::<Result<_, _>>()?;
    Ok(Plan { spans, format })
}

struct Scheduler<'a> {
    chart: &'a Chart,
    format: &'a Format,
    calendar: Calendar,
    ids: BTreeMap<&'a str, usize>,
    starts: Vec<Option<i64>>,
    spans: Vec<Option<Span>>,
    walked: usize,
}

impl Scheduler<'_> {
    fn date(&self, text: &str) -> Option<i64> {
        self.format.parse(text).or_else(|| dates::iso(text))
    }

    fn named(&self, task: &Task, ids: &[&str]) -> Result<Vec<usize>, Error> {
        ids.iter()
            .map(|id| {
                self.ids
                    .get(id)
                    .copied()
                    .ok_or_else(|| Error::at(task.line, format!("no task has the id `{id}`")))
            })
            .collect()
    }

    /// Finds what can be found of task `at`; whether something was.
    fn resolve(&mut self, at: usize) -> Result<bool, Error> {
        if self.spans[at].is_some() {
            return Ok(false);
        }
        let task = &self.chart.tasks[at];
        let mut progress = false;
        if self.starts[at].is_none() {
            let start = match &task.start {
                None if at == 0 => {
                    return Err(Error::at(task.line, "the first task needs a start date"))
                }
                None => self.spans[at - 1].map(|span| span.end),
                Some(field) => match references(field, "after") {
                    Some(ids) if !ids.is_empty() => self
                        .named(task, &ids)?
                        .into_iter()
                        .map(|other| self.spans[other].map(|span| span.end))
                        .collect::<Option<Vec<_>>>()
                        .and_then(|ends| ends.into_iter().max()),
                    _ => Some(self.date(field).ok_or_else(|| {
                        Error::at(
                            task.line,
                            format!("`{field}` is no date in `{}`", self.chart.date_format),
                        )
                    })?),
                },
            };
            let Some(start) = start else {
                return Ok(false);
            };
            self.starts[at] = Some(start);
            progress = true;
        }
        let Some(start) = self.starts[at] else {
            return Ok(progress);
        };
        let field = task.end.as_str();
        let (mut end, written, fixed) = if let Some(ids) = references(field, "until") {
            let starts = self
                .named(task, &ids)?
                .into_iter()
                .map(|other| self.starts[other])
                .collect::<Option<Vec<_>>>();
            match starts.and_then(|starts| starts.into_iter().min()) {
                Some(end) => (end, false, false),
                None => return Ok(progress),
            }
        } else if let Some(date) = self.date(field) {
            let inclusive = if self.chart.inclusive { DAY } else { 0 };
            // Mermaid doesn't move an end written as `2024-01-31`
            (date + inclusive, false, is_day(field))
        } else if let Some(length) = dates::length(field) {
            let end = dates::add(start, length).ok_or_else(|| {
                Error::at(task.line, format!("`{field}` ends after the year 9999"))
            })?;
            (end, true, false)
        } else {
            return Err(Error::at(
                task.line,
                format!(
                    "`{field}` is no duration and no date in `{}`",
                    self.chart.date_format
                ),
            ));
        };
        if end < start {
            return Err(Error::at(task.line, "the task ends before it starts"));
        }
        let mut drawn = end;
        if !fixed && !task.tags.milestone && !task.tags.vert && !self.calendar.is_empty() {
            (end, drawn) = self
                .calendar
                .push(start, end, &mut self.walked)
                .ok_or_else(|| {
                    Error::at(task.line, "too many days to look through for exclusions")
                })?;
        }
        self.spans[at] = Some(Span {
            start,
            end,
            drawn,
            written,
        });
        Ok(true)
    }
}

fn is_day(text: &str) -> bool {
    Format::new("YYYY-MM-DD").parse(text).is_some()
}
