//! Git graphs, drawn as `git log --graph` would with the newest commit last: a column per
//! branch, a row per commit, and a row for each fork and merge. Where a fork or a merge only
//! passes a branch, that branch's line stays whole and the other is interrupted.

use crate::kinds::gantt::sheet::Sheet;
use crate::source::{after_word, uncommented, without_descriptions, Source};
use crate::{text, Charset, Drawing, Error, Ink, Options};

/// The most commits and branches a graph may have.
const MOST_COMMITS: usize = 2000;
const MOST_BRANCHES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    #[default]
    Normal,
    Reverse,
    Highlight,
    Merge,
}

struct Branch {
    name: String,
    order: f64,
}

/// A row of the graph, by the branches as they were declared.
enum Row {
    Start,
    Commit {
        branch: usize,
        kind: Kind,
        words: Vec<String>,
    },
    Fork {
        from: usize,
        to: usize,
    },
    Merge {
        from: usize,
        into: usize,
    },
}

struct Graph {
    title: Vec<String>,
    branches: Vec<Branch>,
    rows: Vec<Row>,
    current: usize,
    ids: Vec<String>,
    commits: usize,
}

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    paint(&parse(source)?, options)
}

/// The value of `key` in the front matter or a directive.
fn setting<'a>(config: &'a str, key: &str) -> Option<&'a str> {
    let rest = &config[config.find(key)? + key.len()..];
    let rest = rest.trim_start_matches(['\'', '"', ':', ' ']);
    let end = rest.find(['\'', '"', ',', '}', '\n']).unwrap_or(rest.len());
    Some(rest[..end].trim()).filter(|value| !value.is_empty())
}

fn parse(source: &Source) -> Result<Graph, Error> {
    let main = setting(&source.config, "mainBranchName").unwrap_or("main");
    let order = setting(&source.config, "mainBranchOrder").and_then(|order| order.parse().ok());
    let mut graph = Graph {
        title: source.title.clone(),
        branches: vec![Branch {
            name: main.to_string(),
            order: order.unwrap_or(0.0),
        }],
        rows: vec![Row::Start],
        current: 0,
        ids: Vec::new(),
        commits: 0,
    };
    // every direction is drawn from the top down
    let mut rest = source.rest.trim_start_matches([';', ':']).trim();
    for direction in ["LR", "TB", "BT"] {
        if let Some(after) = after_word(rest, direction) {
            rest = after.trim_start_matches(':').trim();
        }
    }
    let lines = (!rest.is_empty())
        .then(|| (source.first, rest.to_string()))
        .into_iter()
        .chain(source.lines.iter().cloned());
    for (number, line) in without_descriptions(lines) {
        graph.statement(number, uncommented(&line).trim())?;
    }
    Ok(graph)
}

/// A word of a statement: `id:`, `"text"` or a bare word.
enum Word<'a> {
    Key(&'a str),
    Text(&'a str),
    Bare(&'a str),
}

fn words(number: usize, mut rest: &str) -> Result<Vec<Word<'_>>, Error> {
    let mut out = Vec::new();
    loop {
        rest = rest.trim_start();
        let Some(first) = rest.chars().next() else {
            return Ok(out);
        };
        if matches!(first, '"' | '\'') {
            let end = rest[1..]
                .find(first)
                .ok_or_else(|| Error::at(number, "a quote isn't closed"))?;
            out.push(Word::Text(&rest[1..end + 1]));
            rest = &rest[end + 2..];
            continue;
        }
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
            .unwrap_or(rest.len());
        let word = &rest[..end];
        let key = ["id:", "msg:", "tag:", "type:", "order:", "parent:"]
            .into_iter()
            .find(|key| word.starts_with(key));
        match key {
            Some(key) => {
                out.push(Word::Key(&key[..key.len() - 1]));
                rest = &rest[key.len()..];
            }
            None => {
                out.push(Word::Bare(word));
                rest = &rest[end..];
            }
        }
    }
}

/// What a statement says after its command.
#[derive(Default)]
struct Said<'a> {
    name: Option<&'a str>,
    id: Option<&'a str>,
    message: Option<&'a str>,
    tags: Vec<&'a str>,
    kind: Option<Kind>,
    order: Option<f64>,
}

fn said(number: usize, rest: &str, named: bool) -> Result<Said<'_>, Error> {
    let mut said = Said::default();
    let mut words = words(number, rest)?.into_iter();
    while let Some(word) = words.next() {
        match word {
            Word::Text(text) | Word::Bare(text) if named && said.name.is_none() => {
                said.name = Some(text);
            }
            Word::Text(text) if !named => said.message = Some(text),
            Word::Text(text) | Word::Bare(text) => {
                return Err(Error::at(number, format!("unexpected `{text}`")));
            }
            Word::Key(key) => {
                let Some(Word::Text(value) | Word::Bare(value)) = words.next() else {
                    return Err(Error::at(number, format!("`{key}:` has no value")));
                };
                match key {
                    "id" => said.id = Some(value),
                    "msg" => said.message = Some(value),
                    "tag" => said.tags.push(value),
                    "type" => {
                        said.kind = Some(match value {
                            "NORMAL" => Kind::Normal,
                            "REVERSE" => Kind::Reverse,
                            "HIGHLIGHT" => Kind::Highlight,
                            _ => return Err(Error::at(number, format!("unknown type `{value}`"))),
                        });
                    }
                    "order" => {
                        said.order =
                            Some(value.parse().map_err(|_| {
                                Error::at(number, format!("`{value}` is no order"))
                            })?);
                    }
                    // the parent of a cherry-picked merge changes nothing drawn
                    _ => {}
                }
            }
        }
    }
    Ok(said)
}

impl Graph {
    fn statement(&mut self, number: usize, line: &str) -> Result<(), Error> {
        if line.is_empty()
            || after_word(line, "accTitle").is_some()
            || after_word(line, "accDescr").is_some()
        {
            return Ok(());
        }
        let end = line.find(char::is_whitespace).unwrap_or(line.len());
        let (command, rest) = line.split_at(end);
        match command {
            "title" => self.title = text::label(rest),
            "commit" => {
                let said = said(number, rest, false)?;
                let kind = said.kind.unwrap_or_default();
                if let Some(id) = said.id {
                    self.ids.push(id.to_string());
                }
                let words = describe(&said, None);
                self.commit(number, kind, words)?;
            }
            "branch" => self.branch(number, said(number, rest, true)?)?,
            "checkout" | "switch" => {
                let said = said(number, rest, true)?;
                self.current = self.find(number, said.name)?;
            }
            "merge" => {
                let said = said(number, rest, true)?;
                let from = self.find(number, said.name)?;
                if from == self.current {
                    return Err(Error::at(number, "a branch can't be merged into itself"));
                }
                let into = self.current;
                self.rows.push(Row::Merge { from, into });
                if let Some(id) = said.id {
                    self.ids.push(id.to_string());
                }
                let note = format!("merge {}", text::one_line(&self.branches[from].name));
                let kind = match said.kind {
                    Some(Kind::Normal) | None => Kind::Merge,
                    Some(kind) => kind,
                };
                let words = describe(&said, Some(note));
                self.commit(number, kind, words)?;
            }
            "cherry-pick" => {
                let said = said(number, rest, false)?;
                let Some(id) = said.id else {
                    return Err(Error::at(number, "`cherry-pick` needs an `id:`"));
                };
                if !self.ids.iter().any(|known| known == id) {
                    return Err(Error::at(number, format!("no commit has the id `{id}`")));
                }
                let mut words = vec![format!("cherry-pick {}", text::one_line(id))];
                words.extend(said.tags.iter().map(|tag| tagged(tag)));
                self.commit(number, Kind::Normal, words)?;
            }
            _ => return Err(Error::at(number, format!("unknown statement `{command}`"))),
        }
        Ok(())
    }

    fn commit(&mut self, number: usize, kind: Kind, words: Vec<String>) -> Result<(), Error> {
        self.commits += 1;
        if self.commits > MOST_COMMITS {
            return Err(Error::at(number, "too many commits"));
        }
        self.rows.push(Row::Commit {
            branch: self.current,
            kind,
            words,
        });
        Ok(())
    }

    fn find(&self, number: usize, name: Option<&str>) -> Result<usize, Error> {
        let name = name.ok_or_else(|| Error::at(number, "no branch is named"))?;
        self.branches
            .iter()
            .position(|branch| branch.name == name)
            .ok_or_else(|| Error::at(number, format!("unknown branch `{name}`")))
    }

    fn branch(&mut self, number: usize, said: Said) -> Result<(), Error> {
        let name = said
            .name
            .ok_or_else(|| Error::at(number, "no branch is named"))?;
        if self.find(number, Some(name)).is_ok() {
            return Err(Error::at(number, format!("`{name}` is a branch already")));
        }
        let to = self.branches.len();
        if to >= MOST_BRANCHES {
            return Err(Error::at(number, "too many branches"));
        }
        // as Mermaid sorts them: those without an order come in the order they were made
        let order = said.order.unwrap_or(to as f64 / 10_000.0);
        self.branches.push(Branch {
            name: name.to_string(),
            order,
        });
        self.rows.push(Row::Fork {
            from: self.current,
            to,
        });
        self.current = to;
        Ok(())
    }
}

fn tagged(tag: &str) -> String {
    format!("[{}]", text::one_line(tag))
}

/// The id, the tags, the message and the note of a commit.
fn describe(said: &Said, note: Option<String>) -> Vec<String> {
    said.id
        .map(text::one_line)
        .into_iter()
        .chain(said.tags.iter().map(|tag| tagged(tag)))
        .chain(said.message.map(text::one_line))
        .chain(note)
        .filter(|word| !word.is_empty())
        .collect()
}

const UP: u8 = 1;
const RIGHT: u8 = 2;
const DOWN: u8 = 4;
const LEFT: u8 = 8;

/// The character where a lane's line has these directions.
fn joint(bits: u8, charset: Charset) -> char {
    if charset == Charset::Ascii {
        return match bits {
            _ if bits & (LEFT | RIGHT) == 0 => '|',
            _ if bits & (UP | DOWN) == 0 => '-',
            _ if bits & UP == 0 => '.',
            _ if bits & DOWN == 0 => '\'',
            _ => '+',
        };
    }
    match (bits & (UP | DOWN), bits & (LEFT | RIGHT)) {
        (_, 0) => '│',
        (0, _) => '─',
        (UP, RIGHT) => '╰',
        (UP, _) => '╯',
        (DOWN, RIGHT) => '╭',
        (DOWN, _) => '╮',
        (_, RIGHT) => '├',
        _ => '┤',
    }
}

/// Where each branch's line is: its column, and the rows it runs through.
struct Lanes {
    column: Vec<usize>,
    first: Vec<usize>,
    last: Vec<usize>,
}

impl Lanes {
    fn new(graph: &Graph) -> Self {
        let count = graph.branches.len();
        let mut sorted: Vec<usize> = (0..count).collect();
        sorted.sort_by(|&a, &b| graph.branches[a].order.total_cmp(&graph.branches[b].order));
        let mut column = vec![0; count];
        for (at, &branch) in sorted.iter().enumerate() {
            column[branch] = at;
        }
        let mut first = vec![usize::MAX; count];
        let mut last = vec![0; count];
        for (row, what) in graph.rows.iter().enumerate() {
            let used = match *what {
                Row::Start => [0, 0],
                Row::Commit { branch, .. } => [branch, branch],
                Row::Fork { from, to } => [from, to],
                Row::Merge { from, into } => [from, into],
            };
            for branch in used {
                first[branch] = first[branch].min(row);
                last[branch] = row;
            }
        }
        Self {
            column,
            first,
            last,
        }
    }

    /// The cells of the branches that run through `row`.
    fn passing(&self, row: usize, below_only: bool) -> Vec<char> {
        let mut cells = vec![' '; (self.column.len() * 2).saturating_sub(1)];
        for (branch, &column) in self.column.iter().enumerate() {
            let runs = self.first[branch] <= row
                && (row < self.last[branch] || (!below_only && row == self.last[branch]));
            if runs {
                cells[column * 2] = '│';
            }
        }
        cells
    }

    /// The row where the line of `a` meets that of `b`.
    fn connector(&self, row: usize, a: usize, b: usize, charset: Charset) -> Vec<char> {
        let mut cells = self.passing(row, false);
        let (left, right) = (self.column[a] * 2, self.column[b] * 2);
        let (left, right) = (left.min(right), left.max(right));
        for cell in cells.iter_mut().take(right).skip(left + 1) {
            if *cell == ' ' {
                *cell = '─';
            }
        }
        for (branch, other) in [(a, b), (b, a)] {
            let mut bits = if self.column[other] > self.column[branch] {
                RIGHT
            } else {
                LEFT
            };
            if self.first[branch] < row {
                bits |= UP;
            }
            if self.last[branch] > row {
                bits |= DOWN;
            }
            cells[self.column[branch] * 2] = joint(bits, charset);
        }
        cells
    }
}

fn paint(graph: &Graph, options: &Options) -> Result<Drawing, Error> {
    let mut sheet = Sheet::default();
    sheet.title(&graph.title, options.width);
    if graph.rows.len() < 2 {
        return sheet.finish(options.charset);
    }
    let charset = options.charset;
    let lanes = Lanes::new(graph);
    let x = graph.branches.len() * 2 + 1;
    let room = options.width.saturating_sub(x).max(16);
    let name = |branch: usize| text::one_line(&graph.branches[branch].name);
    for (at, row) in graph.rows.iter().enumerate() {
        let (cells, words) = match row {
            Row::Start => {
                let mut cells = lanes.passing(at, false);
                cells[lanes.column[0] * 2] = if charset == Charset::Ascii {
                    '+'
                } else {
                    '┬'
                };
                (cells, name(0))
            }
            Row::Fork { from, to } => (lanes.connector(at, *from, *to, charset), name(*to)),
            Row::Merge { from, into } => {
                (lanes.connector(at, *from, *into, charset), String::new())
            }
            Row::Commit {
                branch,
                kind,
                words,
            } => {
                let mut cells = lanes.passing(at, false);
                cells[lanes.column[*branch] * 2] = match (kind, charset) {
                    (Kind::Normal, _) => 'o',
                    (Kind::Merge, _) => '@',
                    (Kind::Reverse, _) => 'x',
                    (Kind::Highlight, Charset::Boxes) => '█',
                    (Kind::Highlight, Charset::Ascii) => '#',
                };
                (cells, words.join("  "))
            }
        };
        let top = sheet.height();
        put_lanes(&mut sheet, top, &cells, charset);
        if words.is_empty() {
            continue;
        }
        for (line_at, line) in text::wrap(&words, room).into_iter().enumerate() {
            if line_at > 0 {
                put_lanes(&mut sheet, top + line_at, &lanes.passing(at, true), charset);
            }
            sheet.put(x, top + line_at, line, Ink::Text);
        }
    }
    sheet.finish(charset)
}

fn put_lanes(sheet: &mut Sheet, row: usize, cells: &[char], charset: Charset) {
    sheet.put(0, row, "", Ink::Line);
    for (at, &cell) in cells.iter().enumerate() {
        let (cell, ink) = match cell {
            ' ' => continue,
            'o' | '@' | 'x' | '█' | '#' => (cell, Ink::Arrow),
            '│' if charset == Charset::Ascii => ('|', Ink::Line),
            '─' if charset == Charset::Ascii => ('-', Ink::Line),
            _ => (cell, Ink::Line),
        };
        sheet.put(at, row, cell.to_string(), ink);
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

    const FLOW: &str = "gitGraph
  commit id: \"one\"
  branch develop
  branch topic
  commit id: \"two\" tag: \"v1\"
  checkout main
  commit type: REVERSE
  merge topic
  checkout develop
  commit \"three\" type: HIGHLIGHT
  checkout main
  merge develop
  cherry-pick id: \"two\"";

    #[test]
    fn forks_merges_and_crossings() {
        assert_eq!(
            render(FLOW, 40, Charset::Boxes),
            "\
┬      main
o      one
├─╮    develop
│ ├─╮  topic
│ │ o  two  [v1]
x │ │
├─│─╯
@ │    merge topic
│ █    three
├─╯
@      merge develop
o      cherry-pick two
"
        );
        assert!(render(FLOW, 40, Charset::Ascii).contains("+-|-'"));
    }

    #[test]
    fn the_main_branch_is_named_by_the_settings() {
        assert_eq!(
            render(
                "%%{init: {'gitGraph': {'mainBranchName': 'trunk'}}}%%\ngitGraph TB:\n checkout trunk\n commit msg: \"数据库服务器数据库服务器\"",
                20,
                Charset::Boxes
            ),
            "\
┬  trunk
o  数据库服务器数据
   库服务器
"
        );
    }

    #[test]
    fn what_is_wrong_says_where() {
        for (source, error) in [
            ("checkout x", "line 2: unknown branch `x`"),
            ("merge main", "line 2: a branch can't be merged into itself"),
            ("cherry-pick id: \"z\"", "line 2: no commit has the id `z`"),
            ("branch main", "line 2: `main` is a branch already"),
            ("commit type: LOUD", "line 2: unknown type `LOUD`"),
            ("commit id: \"a", "line 2: a quote isn't closed"),
            ("push", "line 2: unknown statement `push`"),
        ] {
            assert_eq!(
                render(&format!("gitGraph\n{source}"), 40, Charset::Boxes),
                error
            );
        }
    }

    #[test]
    fn garbage_does_not_panic() {
        for source in [
            "gitGraph",
            "gitGraph\nbranch \"\"",
            "gitGraph\nbranch a order: 9999999999999999999999\ncommit",
        ] {
            render(source, 0, Charset::Boxes);
        }
    }
}
