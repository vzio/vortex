//! Pie charts, as a terminal reads them best: a bar for each slice's share, in the order written.

use crate::kinds::gantt::sheet::Sheet;
use crate::source::{after_word, uncommented, without_descriptions, Source};
use crate::{text, Charset, Drawing, Error, Ink, Options};

/// The most slices a chart may have.
const MOST: usize = 500;
/// The widest the bar of the whole is, and the narrowest beside the labels.
const WIDEST: usize = 50;
const NARROWEST: usize = 10;

struct Slice {
    label: Vec<String>,
    value: f64,
    written: String,
}

#[derive(Default)]
struct Pie {
    title: Vec<String>,
    show_data: bool,
    slices: Vec<Slice>,
}

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    let pie = parse(source)?;
    paint(&pie, options)
}

fn parse(source: &Source) -> Result<Pie, Error> {
    let mut pie = Pie {
        title: source.title.clone(),
        ..Pie::default()
    };
    let lines = source
        .statements()
        .map(|(at, line)| (at, line.to_string()))
        .collect::<Vec<_>>();
    let mut lines = without_descriptions(lines.into_iter()).into_iter();
    while let Some((number, line)) = lines.next() {
        let mut line = line.trim().to_string();
        // a label in quotes may go on for lines
        while open_quote(&line) {
            let Some((_, next)) = lines.next() else {
                return Err(Error::at(number, "a quote isn't closed"));
            };
            line.push('\n');
            line.push_str(next.trim());
        }
        pie.statement(number, uncommented(&line).trim())?;
    }
    Ok(pie)
}

/// Whether `line` starts a quoted label that doesn't end on it.
fn open_quote(line: &str) -> bool {
    line.chars()
        .next()
        .is_some_and(|quote| matches!(quote, '"' | '\'') && closing(line, quote).is_none())
}

/// Where the quote that `line` starts with ends.
fn closing(line: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    line.char_indices().skip(1).find_map(|(at, c)| {
        let ends = c == quote && !escaped;
        escaped = c == '\\' && !escaped;
        ends.then_some(at)
    })
}

impl Pie {
    fn statement(&mut self, number: usize, mut line: &str) -> Result<(), Error> {
        if let Some(rest) = after_word(line, "showData") {
            self.show_data = true;
            line = rest;
        }
        if line.is_empty() || line.starts_with("accTitle") || line.starts_with("accDescr") {
            return Ok(());
        }
        if let Some(rest) = after_word(line, "title") {
            self.title = text::label(rest);
            return Ok(());
        }
        let quote = line.chars().next().filter(|c| matches!(c, '"' | '\''));
        let Some((quote, end)) = quote.and_then(|q| Some((q, closing(line, q)?))) else {
            return Err(Error::at(
                number,
                format!("`{line}` is no slice: `\"label\" : value`"),
            ));
        };
        let label = line[1..end].replace(&format!("\\{quote}"), &quote.to_string());
        let written = line[end + 1..]
            .trim_start()
            .strip_prefix(':')
            .map(str::trim)
            .ok_or_else(|| Error::at(number, "a `:` and a value follow the label"))?;
        let value = value(written).ok_or_else(|| {
            let what = match written.starts_with('-') {
                true => "negative values aren't allowed",
                false => "no number",
            };
            Error::at(number, format!("`{written}`: {what}"))
        })?;
        let label = text::label(&label);
        // as in Mermaid, the first value of a label counts
        if !self.slices.iter().any(|slice| slice.label == label) {
            if self.slices.len() >= MOST {
                return Err(Error::at(number, "too many slices"));
            }
            self.slices.push(Slice {
                label,
                value,
                written: written.to_string(),
            });
        }
        Ok(())
    }
}

/// Digits with at most one point.
fn value(text: &str) -> Option<f64> {
    let plain = text.chars().any(|c| c.is_ascii_digit())
        && text.chars().all(|c| c.is_ascii_digit() || c == '.');
    text.parse()
        .ok()
        .filter(|value: &f64| plain && *value <= 1e15)
}

fn paint(pie: &Pie, options: &Options) -> Result<Drawing, Error> {
    let mut sheet = Sheet::default();
    sheet.title(&pie.title, options.width);
    if !pie.slices.is_empty() {
        bars(pie, options, &mut sheet);
    }
    sheet.finish(options.charset)
}

fn bars(pie: &Pie, options: &Options, sheet: &mut Sheet) {
    let (full, empty) = match options.charset {
        Charset::Boxes => ("█", "░"),
        Charset::Ascii => ("#", "."),
    };
    let total: f64 = pie.slices.iter().map(|slice| slice.value).sum();
    let percents: Vec<String> = pie
        .slices
        .iter()
        .map(|slice| {
            let share = if total > 0.0 {
                slice.value / total
            } else {
                0.0
            };
            format!("{:.1}%", share * 100.0)
        })
        .collect();
    let percent = text::widest(&percents);
    let values = if pie.show_data {
        pie.slices
            .iter()
            .map(|slice| text::width(&slice.written))
            .max()
            .map_or(0, |wide| wide + 2)
    } else {
        0
    };
    let labels = pie
        .slices
        .iter()
        .map(|slice| text::widest(&slice.label))
        .max()
        .unwrap_or(0);
    let numbers = percent + values + 2;
    let beside = options
        .width
        .saturating_sub(labels.min(options.width * 2 / 5) + 2 + numbers);
    // a label that doesn't fit beside a bar stands above it
    let stacked = beside < NARROWEST;
    let names = if stacked {
        options.width.max(12)
    } else {
        labels.min((options.width * 2 / 5).max(8))
    };
    let (x, cells) = if stacked {
        (
            2,
            options.width.saturating_sub(2 + numbers).clamp(4, WIDEST),
        )
    } else {
        (names + 2, beside.min(WIDEST))
    };
    for (slice, share) in pie.slices.iter().zip(&percents) {
        let mut row = sheet.height();
        for (at, line) in text::wrap_all(&slice.label, names).into_iter().enumerate() {
            sheet.put(0, row + at, line, Ink::Text);
        }
        if stacked {
            row = sheet.height();
        }
        let part = if total > 0.0 {
            slice.value / total
        } else {
            0.0
        };
        // what is there at all is seen
        let filled = ((part * cells as f64).round() as usize)
            .max(usize::from(slice.value > 0.0))
            .min(cells);
        sheet.put(x, row, full.repeat(filled), Ink::Line);
        sheet.put(x + filled, row, empty.repeat(cells - filled), Ink::Line);
        let right = x + cells + 2 + percent - text::width(share);
        sheet.put(right, row, share.clone(), Ink::Text);
        if pie.show_data {
            let right = x + cells + 2 + percent + values - text::width(&slice.written);
            sheet.put(right, row, slice.written.clone(), Ink::Text);
        }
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

    const PETS: &str = "pie showData title Pets\n \"Dogs\" : 386\n \"Cats\" : 85\n \"Rats\" : 15";

    #[test]
    fn bars_with_shares_and_values() {
        assert_eq!(
            render(PETS, 40, Charset::Boxes),
            "\
Pets

Dogs  █████████████████░░░░░  79.4%  386
Cats  ████░░░░░░░░░░░░░░░░░░  17.5%   85
Rats  █░░░░░░░░░░░░░░░░░░░░░   3.1%   15
"
        );
        assert!(render(PETS, 40, Charset::Ascii).contains("#####."));
    }

    #[test]
    fn narrow_charts_and_wide_characters() {
        assert_eq!(
            render(
                "pie\n \"a label that is much too long\" : 1\n \"世界\" : 3",
                20,
                Charset::Boxes
            ),
            "\
a label that is much
too long
  ███░░░░░░░░  25.0%
世界
  ████████░░░  75.0%
"
        );
    }

    #[test]
    fn what_is_wrong_says_where() {
        for (source, error) in [
            (
                "\"ash\" : -60.67",
                "line 2: `-60.67`: negative values aren't allowed",
            ),
            ("\"a\" : 1e9", "line 2: `1e9`: no number"),
            ("\"a\" 1", "line 2: a `:` and a value follow the label"),
            (
                "Dogs : 1",
                "line 2: `Dogs : 1` is no slice: `\"label\" : value`",
            ),
            ("\"a : 1", "line 2: a quote isn't closed"),
        ] {
            assert_eq!(render(&format!("pie\n{source}"), 40, Charset::Boxes), error);
        }
    }

    #[test]
    fn garbage_does_not_panic() {
        for source in [
            "pie",
            "pie title",
            "pie\n\"\" : 0",
            "pie\n\"a\" : 0\n\"b\" : 999999999999999",
            "pie\n\"\\",
        ] {
            for width in [0, 9, 300] {
                render(source, width, Charset::Boxes);
            }
        }
    }
}
