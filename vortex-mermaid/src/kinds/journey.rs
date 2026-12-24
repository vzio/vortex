//! User journeys: each task with its score out of five and who takes part.

use crate::kinds::gantt::sheet::Sheet;
use crate::source::{after_word, uncommented, without_descriptions, Source};
use crate::{text, Charset, Drawing, Error, Ink, Options};

/// The most tasks a journey may have.
const MOST: usize = 2000;
const BEST: u8 = 5;

struct Task {
    section: Option<usize>,
    name: Vec<String>,
    score: u8,
    actors: Vec<String>,
}

#[derive(Default)]
struct Journey {
    title: Vec<String>,
    sections: Vec<Vec<String>>,
    tasks: Vec<Task>,
}

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    paint(&parse(source)?, options)
}

fn parse(source: &Source) -> Result<Journey, Error> {
    let mut journey = Journey {
        title: source.title.clone(),
        ..Journey::default()
    };
    let lines = source
        .statements()
        .map(|(at, line)| (at, line.to_string()))
        .collect::<Vec<_>>();
    for (number, line) in without_descriptions(lines.into_iter()) {
        journey.statement(number, uncommented(&line).trim())?;
    }
    Ok(journey)
}

impl Journey {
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
        } else if let Some(rest) = setting("section") {
            self.sections.push(text::label(rest));
        } else {
            let Some((name, data)) = line.split_once(':') else {
                return Err(Error::at(
                    number,
                    format!("`{line}` is no task: `name: score: actors`"),
                ));
            };
            let (score, actors) = data.split_once(':').unwrap_or((data, ""));
            let score = score.trim();
            let score = score
                .parse()
                .ok()
                .filter(|score| *score <= BEST)
                .ok_or_else(|| Error::at(number, format!("`{score}` is no score from 0 to 5")))?;
            if self.tasks.len() >= MOST {
                return Err(Error::at(number, "the journey is too long"));
            }
            self.tasks.push(Task {
                section: self.sections.len().checked_sub(1),
                name: text::label(name),
                score,
                actors: actors
                    .split(',')
                    .map(text::one_line)
                    .filter(|actor| !actor.is_empty())
                    .collect(),
            });
        }
        Ok(())
    }
}

fn paint(journey: &Journey, options: &Options) -> Result<Drawing, Error> {
    let mut sheet = Sheet::default();
    sheet.title(&journey.title, options.width);
    let (full, empty, rule) = match options.charset {
        Charset::Boxes => ("█", "░", "── "),
        Charset::Ascii => ("#", ".", "-- "),
    };
    let indent = if journey.sections.is_empty() { 0 } else { 2 };
    let widest = journey
        .tasks
        .iter()
        .map(|task| text::widest(&task.name))
        .max()
        .unwrap_or(0);
    let names = widest.min((options.width * 2 / 5).max(12));
    // the marks and the number after the name
    let marks = BEST as usize + 2;
    let x = indent + names + 2;
    // too narrow for the marks beside the names: they go under them
    let stacked = x + marks + 12 > options.width;
    let (names, x) = if stacked {
        (options.width.saturating_sub(indent).max(12), indent + 2)
    } else {
        (names, x)
    };
    let actors_at = x + marks + 2;
    let room = options.width.saturating_sub(actors_at).max(10);
    let top = sheet.height();
    let mut section = None;
    for task in &journey.tasks {
        if task.section != section {
            section = task.section;
            if let Some(name) = section.and_then(|at| journey.sections.get(at)) {
                if sheet.height() > top {
                    sheet.blank();
                }
                let lines = text::wrap_all(name, options.width.saturating_sub(3).max(16));
                for (at, line) in lines.into_iter().enumerate() {
                    let row = sheet.height();
                    if at == 0 {
                        sheet.put(0, row, rule, Ink::Line);
                    }
                    sheet.put(3, row, line, Ink::Text);
                }
            }
        }
        let mut row = sheet.height();
        for (at, line) in text::wrap_all(&task.name, names).into_iter().enumerate() {
            sheet.put(indent, row + at, line, Ink::Text);
        }
        if stacked {
            row = sheet.height();
        }
        let score = usize::from(task.score);
        sheet.put(x, row, full.repeat(score), Ink::Line);
        sheet.put(
            x + score,
            row,
            empty.repeat(BEST as usize - score),
            Ink::Line,
        );
        sheet.put(
            x + BEST as usize + 1,
            row,
            task.score.to_string(),
            Ink::Text,
        );
        let actors = task.actors.join(", ");
        if !actors.is_empty() {
            for (at, line) in text::wrap(&actors, room).into_iter().enumerate() {
                sheet.put(actors_at, row + at, line, Ink::Text);
            }
        }
    }
    sheet.finish(options.charset)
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

    const DAY: &str = "journey
  title My day
  section Go to work
    Make tea: 5: Me
    Do work: 1: Me, Cat
  section Go home
    Sit down: 0";

    #[test]
    fn scores_and_actors() {
        assert_eq!(
            render(DAY, 40, Charset::Boxes),
            "\
My day

── Go to work
  Make tea  █████ 5  Me
  Do work   █░░░░ 1  Me, Cat

── Go home
  Sit down  ░░░░░ 0
"
        );
        assert!(render(DAY, 40, Charset::Ascii).contains("#.... 1"));
    }

    #[test]
    fn narrow_and_wide_characters() {
        assert_eq!(
            render(
                "journey\n 数据库服务器数据库服务器: 3: 我",
                20,
                Charset::Boxes
            ),
            "\
数据库服务器数据库服
务器
  ███░░ 3  我
"
        );
    }

    #[test]
    fn what_is_wrong_says_where() {
        for (source, error) in [
            ("tea: 9: Me", "line 2: `9` is no score from 0 to 5"),
            ("tea: good", "line 2: `good` is no score from 0 to 5"),
            ("tea", "line 2: `tea` is no task: `name: score: actors`"),
        ] {
            assert_eq!(
                render(&format!("journey\n{source}"), 40, Charset::Boxes),
                error
            );
        }
    }

    #[test]
    fn garbage_does_not_panic() {
        for source in ["journey", "journey\n:1", "journey\n a:1:,,,"] {
            render(source, 0, Charset::Boxes);
        }
    }
}
