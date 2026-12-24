//! gantt diagrams: the settings and tasks as written. [`schedule`] finds when each task runs,
//! [`chart`] draws them.

mod chart;
mod dates;
mod schedule;
pub(in crate::kinds) mod sheet;

use crate::source::{after_word, uncommented, without_descriptions, Source};
use crate::{text, Drawing, Error, Options};

/// The most tasks a chart may have.
const MOST_TASKS: usize = 2000;

#[derive(Debug, Default, Clone, Copy)]
struct Tags {
    done: bool,
    active: bool,
    crit: bool,
    milestone: bool,
    vert: bool,
}

struct Task {
    line: usize,
    name: Vec<String>,
    section: Option<usize>,
    tags: Tags,
    id: Option<String>,
    /// The start and the end as written; no start means after the task before.
    start: Option<String>,
    end: String,
}

#[derive(Default)]
struct Chart {
    title: Vec<String>,
    date_format: String,
    axis_format: Option<String>,
    tick_interval: Option<String>,
    week_starts: usize,
    inclusive: bool,
    /// The first day of the weekend: Saturday, or Friday.
    friday_weekend: bool,
    excludes: Vec<(usize, String)>,
    includes: Vec<(usize, String)>,
    sections: Vec<Vec<String>>,
    tasks: Vec<Task>,
}

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    let chart = parse(source)?;
    let plan = schedule::plan(&chart)?;
    chart::draw(&chart, &plan, options)
}

fn parse(source: &Source) -> Result<Chart, Error> {
    let mut chart = Chart {
        title: source.title.clone(),
        date_format: "YYYY-MM-DD".to_string(),
        ..Chart::default()
    };
    let lines = source
        .statements()
        .map(|(at, line)| (at, line.to_string()))
        .collect::<Vec<_>>();
    for (number, line) in without_descriptions(lines.into_iter()) {
        chart.statement(number, uncommented(&line).trim())?;
    }
    Ok(chart)
}

/// What follows the keyword `word`, which a blank or the end must follow.
fn setting<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let rest = after_word(line, word)?;
    (!line[word.len()..].starts_with(':')).then_some(rest)
}

/// `rest` up to a `#` or a `;`.
fn value(rest: &str) -> &str {
    rest.split(['#', ';']).next().unwrap_or(rest).trim()
}

impl Chart {
    fn statement(&mut self, number: usize, line: &str) -> Result<(), Error> {
        if line.is_empty() {
            return Ok(());
        }
        if ["click", "accTitle", "accDescr"]
            .iter()
            .any(|word| after_word(line, word).is_some())
        {
            return Ok(());
        }
        if let Some(rest) = setting(line, "title") {
            self.title = text::label(rest);
        } else if let Some(rest) = setting(line, "section") {
            self.sections.push(text::label(rest));
        } else if let Some(rest) = setting(line, "dateFormat") {
            self.date_format = value(rest).to_string();
        } else if let Some(rest) = setting(line, "axisFormat") {
            let format = value(rest);
            if format.len() > 60 {
                return Err(Error::at(number, "`axisFormat` is too long"));
            }
            self.axis_format = Some(format.to_string());
        } else if let Some(rest) = setting(line, "tickInterval") {
            self.tick_interval = Some(value(rest).to_string());
        } else if let Some(rest) = setting(line, "excludes") {
            self.excludes.extend(words(number, value(rest)));
        } else if let Some(rest) = setting(line, "includes") {
            self.includes.extend(words(number, value(rest)));
        } else if let Some(rest) = setting(line, "weekend") {
            self.friday_weekend = match value(rest).to_ascii_lowercase().as_str() {
                "friday" => true,
                "saturday" => false,
                other => return Err(Error::at(number, format!("unknown weekend `{other}`"))),
            };
        } else if let Some(rest) = setting(line, "weekday") {
            let day = value(rest);
            self.week_starts = dates::WEEKDAYS
                .iter()
                .position(|name| name.eq_ignore_ascii_case(day))
                .ok_or_else(|| Error::at(number, format!("unknown weekday `{day}`")))?;
        } else if setting(line, "inclusiveEndDates").is_some() {
            self.inclusive = true;
        } else if setting(line, "todayMarker").is_some() || setting(line, "topAxis").is_some() {
            // today isn't known, and the axis is always on top
        } else if let Some((name, data)) = line.split_once(':') {
            self.task(number, name, value(data))?;
        } else {
            return Err(Error::at(number, format!("unknown statement `{line}`")));
        }
        Ok(())
    }

    fn task(&mut self, number: usize, name: &str, data: &str) -> Result<(), Error> {
        if self.tasks.len() >= MOST_TASKS {
            return Err(Error::at(number, "too many tasks"));
        }
        let mut fields: Vec<&str> = data.split(',').map(str::trim).collect();
        let mut tags = Tags::default();
        while let Some(&first) = fields.first() {
            match first {
                "done" => tags.done = true,
                "active" => tags.active = true,
                "crit" => tags.crit = true,
                "milestone" => tags.milestone = true,
                "vert" => tags.vert = true,
                _ => break,
            }
            fields.remove(0);
        }
        let (id, start, end) = match fields[..] {
            [end] => (None, None, end),
            [start, end] => (None, Some(start), end),
            [id, start, end] => (Some(id), Some(start), end),
            [] => return Err(Error::at(number, "a task needs an end or a duration")),
            _ => return Err(Error::at(number, format!("too many fields in `{data}`"))),
        };
        if end.is_empty() {
            return Err(Error::at(number, "a task needs an end or a duration"));
        }
        let mut name = text::label(name);
        if name.is_empty() {
            name.push(String::new());
        }
        self.tasks.push(Task {
            line: number,
            name,
            section: self.sections.len().checked_sub(1),
            tags,
            id: id.map(str::to_string),
            start: start.map(str::to_string),
            end: end.to_string(),
        });
        Ok(())
    }
}

/// The days of an `excludes` or `includes` line.
fn words(number: usize, rest: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    rest.split([' ', ','])
        .filter(|word| !word.is_empty())
        .map(move |word| (number, word.to_string()))
}

#[cfg(test)]
mod tests;
