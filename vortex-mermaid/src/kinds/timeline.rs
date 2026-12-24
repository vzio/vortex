//! Timelines: each period with what happened then, under its section.

use crate::kinds::gantt::sheet::Sheet;
use crate::source::{after_word, without_descriptions, Source};
use crate::{text, Charset, Drawing, Error, Ink, Options};

/// The most periods and events a timeline may have.
const MOST: usize = 2000;

struct Period {
    section: Option<usize>,
    name: Vec<String>,
    events: Vec<Vec<String>>,
}

#[derive(Default)]
struct Timeline {
    title: Vec<String>,
    sections: Vec<Vec<String>>,
    periods: Vec<Period>,
    events: usize,
}

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    paint(&parse(source)?, options)
}

fn parse(source: &Source) -> Result<Timeline, Error> {
    let mut timeline = Timeline {
        title: source.title.clone(),
        ..Timeline::default()
    };
    let rest = source.rest.trim_start_matches([';', ':']).trim();
    // the direction changes nothing here: time runs down
    let rest = ["LR", "TD"]
        .iter()
        .find_map(|direction| after_word(rest, direction))
        .unwrap_or(rest);
    let lines = (!rest.is_empty())
        .then(|| (source.first, rest.to_string()))
        .into_iter()
        .chain(source.lines.iter().cloned());
    for (number, line) in without_descriptions(lines) {
        timeline.statement(number, line.trim())?;
    }
    Ok(timeline)
}

/// `text` cut at each `:` that a blank or the end follows.
fn events(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (at, _) in text.match_indices(':') {
        if text[at + 1..]
            .chars()
            .next()
            .is_none_or(char::is_whitespace)
        {
            out.push(&text[start..at]);
            start = at + 1;
        }
    }
    out.push(&text[start..]);
    out
}

impl Timeline {
    fn statement(&mut self, number: usize, line: &str) -> Result<(), Error> {
        if line.is_empty() || line.starts_with('#') {
            return Ok(());
        }
        if after_word(line, "accTitle").is_some() || after_word(line, "accDescr").is_some() {
            return Ok(());
        }
        let setting =
            |word: &str| after_word(line, word).filter(|_| !line[word.len()..].starts_with(':'));
        if let Some(rest) = setting("title") {
            self.title = text::label(rest);
            return Ok(());
        }
        if let Some(rest) = setting("section") {
            self.sections.push(text::label(rest));
            return Ok(());
        }
        let (name, rest) = match line.split_once(':') {
            Some((name, rest)) => (name.trim(), Some(rest)),
            None => (line, None),
        };
        if !name.is_empty() {
            self.periods.push(Period {
                section: self.sections.len().checked_sub(1),
                name: text::label(name),
                events: Vec::new(),
            });
        }
        let Some(period) = self.periods.last_mut() else {
            return Err(Error::at(number, "an event before any time period"));
        };
        for event in rest.into_iter().flat_map(events) {
            let event = text::label(event);
            if !event.is_empty() {
                period.events.push(event);
                self.events += 1;
            }
        }
        if self.events > MOST || self.periods.len() > MOST {
            return Err(Error::at(number, "the timeline is too long"));
        }
        Ok(())
    }
}

/// The strokes between a period and its events.
struct Strokes {
    rule: &'static str,
    /// The first of several, one between, the last; and what goes on down.
    first: &'static str,
    middle: &'static str,
    last: &'static str,
    bar: &'static str,
    only: &'static str,
}

fn strokes(charset: Charset) -> Strokes {
    match charset {
        Charset::Boxes => Strokes {
            rule: "─",
            first: "─┬─",
            middle: " ├─",
            last: " └─",
            bar: " │",
            only: "───",
        },
        Charset::Ascii => Strokes {
            rule: "-",
            first: "-+-",
            middle: " |-",
            last: " `-",
            bar: " |",
            only: "---",
        },
    }
}

fn paint(timeline: &Timeline, options: &Options) -> Result<Drawing, Error> {
    let mut sheet = Sheet::default();
    sheet.title(&timeline.title, options.width);
    let strokes = strokes(options.charset);
    let indent = if timeline.sections.is_empty() { 0 } else { 2 };
    let widest = timeline
        .periods
        .iter()
        .map(|period| text::widest(&period.name))
        .max()
        .unwrap_or(0);
    let names = widest.min((options.width * 2 / 5).max(8));
    // where the strokes start, and the events
    let stem = indent + names + 1;
    let x = stem + 4;
    let narrow = options.width.saturating_sub(x) < 16;
    let (stem, x) = if narrow {
        (indent + 1, indent + 5)
    } else {
        (stem, x)
    };
    let room = options.width.saturating_sub(x).max(16);
    let top = sheet.height();
    let mut section = None;
    for period in &timeline.periods {
        if period.section != section {
            section = period.section;
            if let Some(name) = section.and_then(|at| timeline.sections.get(at)) {
                if sheet.height() > top {
                    sheet.blank();
                }
                heading(&mut sheet, name, options);
            }
        }
        let mut row = sheet.height();
        let name_room = if narrow {
            options.width.saturating_sub(indent).max(8)
        } else {
            names
        };
        let name = text::wrap_all(&period.name, name_room);
        for (at, line) in name.iter().enumerate() {
            sheet.put(indent, row + at, line.clone(), Ink::Text);
        }
        if narrow {
            row = sheet.height();
        }
        let count = period.events.len();
        if count > 0 && !narrow {
            let from = indent + name.first().map_or(0, |line| text::width(line)) + 1;
            sheet.put(
                from,
                row,
                strokes.rule.repeat(stem.saturating_sub(from)),
                Ink::Line,
            );
        }
        for (at, event) in period.events.iter().enumerate() {
            let branch = match (at, count) {
                (0, 1) => strokes.only,
                (0, _) => strokes.first,
                _ if at + 1 == count => strokes.last,
                _ => strokes.middle,
            };
            sheet.put(stem, row, branch, Ink::Line);
            for (line_at, line) in text::wrap_all(event, room).into_iter().enumerate() {
                if line_at > 0 && at + 1 < count {
                    sheet.put(stem, row, strokes.bar, Ink::Line);
                }
                sheet.put(x, row, line, Ink::Text);
                row += 1;
            }
        }
    }
    sheet.finish(options.charset)
}

fn heading(sheet: &mut Sheet, name: &[String], options: &Options) {
    let rule = match options.charset {
        Charset::Boxes => "── ",
        Charset::Ascii => "-- ",
    };
    let lines = text::wrap_all(name, options.width.saturating_sub(3).max(16));
    for (at, line) in lines.into_iter().enumerate() {
        let row = sheet.height();
        if at == 0 {
            sheet.put(0, row, rule, Ink::Line);
        }
        sheet.put(3, row, line, Ink::Text);
    }
}

#[cfg(test)]
mod tests {
    use crate::{draw, Charset, Options};

    fn render(source: &str, width: usize, charset: Charset) -> String {
        match draw(source, &Options { width, charset }) {
            Ok(drawing) => drawing.to_text(),
            Err(error) => error.to_string(),
        }
    }

    const LINE: &str = "timeline
  title Web
  section Early
    2002 : LinkedIn
    2004 : Facebook : Google
         : Flickr, which shared photographs with everyone
  section Later
    2005 : YouTube";

    #[test]
    fn periods_and_their_events() {
        assert_eq!(
            render(LINE, 40, Charset::Boxes),
            "\
Web

── Early
  2002 ─── LinkedIn
  2004 ─┬─ Facebook
        ├─ Google
        └─ Flickr, which shared
           photographs with everyone

── Later
  2005 ─── YouTube
"
        );
        assert!(render(LINE, 40, Charset::Ascii).is_ascii());
    }

    #[test]
    fn narrow_and_wide_characters() {
        assert_eq!(
            render(
                "timeline TD\n 二〇二四年 : 数据库服务器数据库服务器 : b",
                20,
                Charset::Boxes
            ),
            "\
二〇二四年
 ─┬─ 数据库服务器数据
  │  库服务器
  └─ b
"
        );
    }

    #[test]
    fn what_is_wrong_says_where() {
        assert_eq!(
            render("timeline\n : lost", 40, Charset::Boxes),
            "line 2: an event before any time period"
        );
    }

    #[test]
    fn garbage_does_not_panic() {
        for source in ["timeline", "timeline\n:", "timeline\n::::\n a:::b"] {
            render(source, 0, Charset::Boxes);
        }
    }
}
