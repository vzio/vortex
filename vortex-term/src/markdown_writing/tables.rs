//! The built-in table alignment: pipe tables realigned, nothing else touched.
//!
//! Each column is padded to its widest cell (wide characters measured as the terminal shows
//! them), cells are aligned as the delimiter row's colons say, and every row gets its outer pipes.
//! A table this can't read with certainty (rows with more cells than the header, rows with
//! different block quote or indentation prefixes) is left as it is.

use pulldown_cmark::{Event, Parser, Tag};
use vortex_core::{unicode::width::UnicodeWidthStr, Rope, Transaction};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Align {
    None,
    Left,
    Center,
    Right,
}

/// The transaction aligning the pipe tables of `text`, if any needs it.
pub fn align(text: &Rope) -> Option<Transaction> {
    let source = text.to_string();
    let changes: Vec<_> = aligned(&source)
        .into_iter()
        .map(|(from, to, table)| {
            (
                text.byte_to_char(from),
                text.byte_to_char(to),
                Some(table.into()),
            )
        })
        .collect();
    (!changes.is_empty()).then(|| Transaction::change(text, changes.into_iter()))
}

/// The tables of `source` that change when aligned: their byte ranges (whole lines, without the
/// last line ending) and their aligned text. In order.
fn aligned(source: &str) -> Vec<(usize, usize, String)> {
    let mut tables = Vec::new();
    let mut last_end = 0;
    for (event, span) in
        Parser::new_ext(source, crate::markdown_view::parse::options()).into_offset_iter()
    {
        let Event::Start(Tag::Table(_)) = event else {
            continue;
        };
        let start = source[..span.start].rfind('\n').map_or(0, |i| i + 1);
        let last = source[..span.end].trim_end_matches(['\n', '\r']).len();
        let end = source[last..]
            .find('\n')
            .map_or(source.len(), |i| last + i);
        let end = if source[..end].ends_with('\r') {
            end - 1
        } else {
            end
        };
        if start < last_end || start >= end {
            continue;
        }
        last_end = end;
        let lines: Vec<&str> = source[start..end]
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect();
        let line_ending = if source[start..end].contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        if let Some(table) = align_lines(&lines) {
            let table = table.join(line_ending);
            if table != source[start..end] {
                tables.push((start, end, table));
            }
        }
    }
    tables
}

/// The lines of a table, aligned; `None` for a table left as it is.
fn align_lines(lines: &[&str]) -> Option<Vec<String>> {
    let prefix_of = |line: &str| {
        let len = line.len() - line.trim_start_matches([' ', '\t', '>']).len();
        line[..len].to_string()
    };
    let prefix = prefix_of(lines.first()?);
    if lines.iter().any(|line| prefix_of(line) != prefix) || lines.len() < 2 {
        return None;
    }
    let rows: Vec<Vec<String>> = lines
        .iter()
        .map(|line| cells(line[prefix.len()..].trim_end()))
        .collect();
    let aligns: Vec<Align> = rows[1].iter().map(|cell| delimiter(cell)).collect::<Option<_>>()?;
    let columns = aligns.len();
    if rows.iter().any(|row| row.len() > columns) || rows[0].len() != columns {
        return None;
    }
    let mut widths = vec![3; columns];
    for (i, row) in rows.iter().enumerate() {
        if i == 1 {
            continue;
        }
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.width());
        }
    }
    let empty = String::new();
    Some(
        rows.iter()
            .enumerate()
            .map(|(i, row)| {
                let cells = (0..columns).map(|column| {
                    let (width, align) = (widths[column], aligns[column]);
                    if i == 1 {
                        return rule(width, align);
                    }
                    let cell = row.get(column).unwrap_or(&empty);
                    let room = width - cell.width();
                    let (left, right) = match align {
                        Align::Right => (room, 0),
                        Align::Center => (room / 2, room - room / 2),
                        Align::None | Align::Left => (0, room),
                    };
                    format!("{}{cell}{}", " ".repeat(left), " ".repeat(right))
                });
                format!(
                    "{prefix}| {} |",
                    cells.collect::<Vec<_>>().join(" | ")
                )
            })
            .collect(),
    )
}

/// The cells of a row, trimmed: split at the pipes that aren't escaped, without the empty ones
/// outside the outer pipes.
fn cells(row: &str) -> Vec<String> {
    let mut cells = vec![String::new()];
    let mut chars = row.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let cell = cells.last_mut().expect("never empty");
                cell.push(c);
                if let Some(next) = chars.next() {
                    cell.push(next);
                }
            }
            '|' => cells.push(String::new()),
            _ => cells.last_mut().expect("never empty").push(c),
        }
    }
    if row.starts_with('|') {
        cells.remove(0);
    }
    if cells.len() > 1 && cells.last().is_some_and(|cell| cell.trim().is_empty()) {
        cells.pop();
    }
    cells.iter().map(|cell| cell.trim().to_string()).collect()
}

/// The alignment a delimiter row's cell (`:--`, `--:`, `:-:`, `---`) says.
fn delimiter(cell: &str) -> Option<Align> {
    let left = cell.starts_with(':');
    let right = cell.len() > 1 && cell.ends_with(':');
    let dashes = cell.trim_start_matches(':').trim_end_matches(':');
    if dashes.is_empty() || !dashes.chars().all(|c| c == '-') {
        return None;
    }
    Some(match (left, right) {
        (true, true) => Align::Center,
        (true, false) => Align::Left,
        (false, true) => Align::Right,
        (false, false) => Align::None,
    })
}

/// A delimiter cell of `width`.
fn rule(width: usize, align: Align) -> String {
    match align {
        Align::None => "-".repeat(width),
        Align::Left => format!(":{}", "-".repeat(width - 1)),
        Align::Right => format!("{}:", "-".repeat(width - 1)),
        Align::Center => format!(":{}:", "-".repeat(width - 2)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn align_text(text: &str) -> String {
        let mut rope = Rope::from(text);
        if let Some(transaction) = align(&rope) {
            transaction.apply(&mut rope);
        }
        rope.to_string()
    }

    #[test]
    fn columns_are_padded_and_aligned() {
        let text = "# Prices\n\n|Item|Qty|Price|Note|\n|:--|:-:|--:|---|\n|Tea|1|3.50|green|\n|Café au lait|12|4|\n\nAfter.\n";
        assert_eq!(
            align_text(text),
            "# Prices\n\n\
             | Item         | Qty | Price | Note  |\n\
             | :----------- | :-: | ----: | ----- |\n\
             | Tea          |  1  |  3.50 | green |\n\
             | Café au lait | 12  |     4 |       |\n\
             \nAfter.\n"
        );
    }

    #[test]
    fn wide_characters_and_escaped_pipes() {
        let text = "a | b\n--|--\n日本語 | x \\| y\n";
        assert_eq!(
            align_text(text),
            "| a      | b      |\n| ------ | ------ |\n| 日本語 | x \\| y |\n"
        );
    }

    #[test]
    fn an_aligned_table_and_the_rest_are_left_alone() {
        let text = "| a   | b   |\n| --- | --- |\n| 1   | 2   |\n\n```\n|x|y|\n|-|-|\n```\n";
        assert!(align(&Rope::from(text)).is_none());
    }

    #[test]
    fn tables_in_block_quotes_keep_their_prefix() {
        let text = "> |a|b|\n> |-|-|\n> |long cell|2|\n";
        assert_eq!(
            align_text(text),
            "> | a         | b   |\n> | --------- | --- |\n> | long cell | 2   |\n"
        );
    }

    #[test]
    fn unreadable_tables_are_left_as_they_are() {
        let text = "|a|b|\n|-|-|\n|1|2|3|\n";
        assert_eq!(align_text(text), text);
    }

    #[test]
    fn crlf_line_endings_stay() {
        let text = "|a|b|\r\n|-|-|\r\n|1|2|\r\n";
        assert_eq!(
            align_text(text),
            "| a   | b   |\r\n| --- | --- |\r\n| 1   | 2   |\r\n"
        );
    }
}
