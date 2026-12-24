//! Flowcharts: `graph` and `flowchart`.

use std::collections::HashMap;

use crate::graph::{Direction, Edge, End, Graph, Group, Node, Section, Shape, Stroke, Tip};
use crate::source::{after_word, is_ignored, uncommented, without_descriptions, Source};
use crate::{text, Drawing, Error, Options};

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    parse(source)?.draw(options)
}

/// What a name of the source stands for so far.
#[derive(Default)]
struct Named {
    id: String,
    shape: Option<Shape>,
    label: Option<Vec<String>>,
    /// The subgraph it is in.
    group: Option<usize>,
}

struct Open {
    line: usize,
    group: usize,
    mentions: Vec<usize>,
}

struct Parser {
    names: Vec<Named>,
    index: HashMap<String, usize>,
    groups: Vec<Group>,
    group_ids: HashMap<String, usize>,
    open: Vec<Open>,
    /// Edges by the names at their ends.
    edges: Vec<(usize, usize, Edge)>,
    edge_ids: Vec<String>,
    direction: Direction,
}

pub fn parse(source: &Source) -> Result<Graph, Error> {
    let mut parser = Parser {
        names: Vec::new(),
        index: HashMap::new(),
        groups: Vec::new(),
        group_ids: HashMap::new(),
        open: Vec::new(),
        edges: Vec::new(),
        edge_ids: Vec::new(),
        direction: Direction::Down,
    };
    let mut rest = source.rest.trim_start_matches(';').trim();
    let word = rest
        .split(|c: char| c.is_whitespace() || c == ';')
        .next()
        .unwrap_or("");
    if let Some(direction) = Direction::parse(word) {
        parser.direction = direction;
        rest = rest[word.len()..].trim_start_matches(|c: char| c.is_whitespace() || c == ';');
    }
    let mut lines = Vec::new();
    if !rest.is_empty() {
        lines.push((source.first, rest.to_string()));
    }
    lines.extend(source.lines.iter().cloned());
    let lines = without_descriptions(lines.into_iter());
    let mut at = 0;
    while at < lines.len() {
        let number = lines[at].0;
        let mut line = lines[at].1.trim().to_string();
        at += 1;
        // a text in brackets or quotes may go on for lines
        loop {
            match parser.line(number, &line) {
                Err(Stop::Open(_)) if at < lines.len() && lines[at].0 < number + 40 => {
                    line.push_str("<br>");
                    line.push_str(lines[at].1.trim());
                    at += 1;
                }
                Err(Stop::Open(error) | Stop::Error(error)) => return Err(error),
                Ok(()) => break,
            }
        }
    }
    parser.finish(source)
}

/// Why a line isn't read.
enum Stop {
    Error(Error),
    /// A bracket or a quote isn't closed: the next line may do it.
    Open(Error),
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Self::Error(error)
    }
}

/// A name mentioned in a statement, with what is said about it.
struct Mention {
    id: String,
    shape: Option<Shape>,
    label: Option<Vec<String>>,
}

/// The arrow that leads to a step of a chain, the names there, and the id of the arrow.
type Step = (Option<Arrow>, Vec<Mention>, Option<String>);

struct Line<'a> {
    number: usize,
    rest: &'a str,
}

/// An arrow: stroke, tips, span, label.
struct Arrow {
    stroke: Stroke,
    tips: [Tip; 2],
    span: usize,
    label: Vec<String>,
}

impl Parser {
    fn line(&mut self, number: usize, line: &str) -> Result<(), Stop> {
        let line = uncommented(line);
        if is_ignored(line) {
            return Ok(());
        }
        if let Some(rest) = after_word(line, "subgraph") {
            return Ok(self.subgraph(rest.trim_end_matches(';').trim(), number)?);
        }
        // all of the line is read before any of it counts: it may go on
        let mut line = Line { number, rest: line };
        let mut statements: Vec<Vec<Step>> = Vec::new();
        loop {
            line.skip(|c| c.is_whitespace() || c == ';');
            if line.rest.is_empty() {
                break;
            }
            let word = line
                .rest
                .split(|c: char| c.is_whitespace() || c == ';')
                .next();
            if word == Some("end") && statements.is_empty() {
                let after =
                    line.rest[3..].trim_start_matches(|c: char| c.is_whitespace() || c == ';');
                let Some(open) = self.open.pop() else {
                    return Err(Error::at(number, "`end` without a subgraph").into());
                };
                self.close(open);
                line.rest = after;
                continue;
            }
            if word.is_some_and(|word| {
                ["class", "classDef", "style", "linkStyle", "click"].contains(&word)
            }) {
                break;
            }
            if let Some(rest) = after_word(line.rest, "direction") {
                let end = rest.find([';', ' ']).unwrap_or(rest.len());
                if let Some(direction) = Direction::parse(&rest[..end]) {
                    match self.open.last() {
                        Some(open) => self.groups[open.group].direction = Some(direction),
                        None => self.direction = direction,
                    }
                    line.rest = &rest[end..];
                    continue;
                }
            }
            statements.push(line.statement()?);
        }
        for statement in statements {
            self.add(statement, number)?;
        }
        Ok(())
    }

    fn add(&mut self, statement: Vec<Step>, number: usize) -> Result<(), Error> {
        let mut before: Vec<usize> = Vec::new();
        for (arrow, mentions, id) in statement {
            if arrow.is_none() && mentions.len() == 1 && self.edge_ids.contains(&mentions[0].id) {
                // what is said about a line: how it moves
                return Ok(());
            }
            self.edge_ids.extend(id);
            let names: Vec<usize> = mentions
                .into_iter()
                .map(|mention| self.mention(mention))
                .collect();
            if let Some(arrow) = arrow {
                for &from in &before {
                    for &to in &names {
                        let mut edge = Edge::new(End::Node(0), End::Node(0), number);
                        edge.stroke = arrow.stroke;
                        edge.tips = arrow.tips;
                        edge.span = arrow.span;
                        edge.label = arrow.label.clone();
                        self.edges.push((from, to, edge));
                    }
                }
            }
            before = names;
        }
        Ok(())
    }

    fn mention(&mut self, mention: Mention) -> usize {
        let at = *self.index.entry(mention.id.clone()).or_insert_with(|| {
            self.names.push(Named {
                id: mention.id.clone(),
                ..Named::default()
            });
            self.names.len() - 1
        });
        let name = &mut self.names[at];
        name.shape = mention.shape.or(name.shape);
        if mention.label.is_some() {
            name.label = mention.label;
        }
        if let Some(open) = self.open.last_mut() {
            open.mentions.push(at);
        }
        at
    }

    fn subgraph(&mut self, rest: &str, number: usize) -> Result<(), Error> {
        let open = rest
            .find(['[', '(', '{'])
            .filter(|&at| !rest[..at].trim().contains(['"', ' ']));
        let (id, title) = match open {
            Some(at) => {
                let title = rest[at..]
                    .trim_start_matches(['[', '(', '{'])
                    .trim_end_matches([']', ')', '}']);
                (rest[..at].trim(), title)
            }
            None => {
                let id = rest.split(":::").next().unwrap_or(rest).trim();
                (id, id)
            }
        };
        let id = if id.is_empty() { title } else { id };
        let group = self.groups.len();
        self.groups.push(Group {
            title: text::one_line(title),
            group: self.open.last().map(|open| open.group),
            ..Group::default()
        });
        let id = text::unquote(id).to_string();
        if !id.is_empty() {
            if self.group_ids.contains_key(&id) {
                return Err(Error::at(number, format!("a second subgraph `{id}`")));
            }
            self.group_ids.insert(id, group);
        }
        self.open.push(Open {
            line: number,
            group,
            mentions: Vec::new(),
        });
        Ok(())
    }

    /// A name is in the subgraph that says it first and ends first.
    fn close(&mut self, open: Open) {
        for name in open.mentions {
            self.names[name].group.get_or_insert(open.group);
        }
    }

    fn finish(mut self, source: &Source) -> Result<Graph, Error> {
        if let Some(open) = self.open.last() {
            return Err(Error::at(open.line, "a subgraph without its `end`"));
        }
        let mut graph = Graph {
            title: source.title.clone(),
            direction: self.direction,
            ..Graph::default()
        };
        let mut ends = Vec::with_capacity(self.names.len());
        for name in self.names {
            if let Some(&group) = self.group_ids.get(&name.id) {
                // a subgraph named in another is in it
                if self.groups[group].group.is_none() {
                    let mut around = name.group;
                    while let Some(one) = around.filter(|&one| one != group) {
                        around = self.groups[one].group;
                    }
                    if around.is_none() {
                        self.groups[group].group = name.group;
                    }
                }
                ends.push(End::Group(group));
                continue;
            }
            ends.push(End::Node(graph.nodes.len()));
            let label = name.label.unwrap_or_else(|| text::label(&name.id));
            graph.nodes.push(Node {
                shape: name.shape.unwrap_or_default(),
                sections: vec![Section::middle(label)],
                group: name.group,
                notes: Vec::new(),
            });
        }
        graph.groups = self.groups;
        for (from, to, mut edge) in self.edges {
            (edge.from, edge.to) = (ends[from], ends[to]);
            graph.edges.push(edge);
        }
        Ok(graph)
    }
}

impl<'a> Line<'a> {
    fn skip(&mut self, what: impl Fn(char) -> bool) {
        self.rest = self.rest.trim_start_matches(what);
    }

    fn blanks(&mut self) {
        loop {
            self.skip(char::is_whitespace);
            // (a line that goes on was joined with a break)
            match self.rest.strip_prefix("<br>") {
                Some(rest) => self.rest = rest,
                None => return,
            }
        }
    }

    fn error(&self, why: impl Into<String>) -> Stop {
        Stop::Error(Error::at(self.number, why))
    }

    fn open(&self, why: impl Into<String>) -> Stop {
        Stop::Open(Error::at(self.number, why))
    }

    /// `A & B --> C -- text --> D`: each arrow with the names after it.
    #[allow(clippy::type_complexity)]
    fn statement(&mut self) -> Result<Vec<Step>, Stop> {
        let mut out = vec![(None, self.names()?, None)];
        loop {
            self.blanks();
            if self.rest.is_empty() || self.rest.starts_with(';') {
                return Ok(out);
            }
            // `id@-->`
            let mut id = None;
            if let Some((name, rest)) = self.rest.split_once('@') {
                let is_name = !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_alphanumeric() || "_-".contains(c));
                if is_name && rest.starts_with(['-', '=', '<', 'x', 'o', '~']) {
                    id = Some(name.to_string());
                    self.rest = rest;
                }
            }
            let arrow = self.arrow()?;
            self.blanks();
            if self.rest.is_empty() {
                return Err(self.open("an arrow that leads nowhere"));
            }
            out.push((Some(arrow), self.names()?, id));
        }
    }

    fn names(&mut self) -> Result<Vec<Mention>, Stop> {
        let mut out = vec![self.name()?];
        loop {
            let before = self.rest;
            self.blanks();
            if !self.rest.starts_with('&') {
                self.rest = before;
                return Ok(out);
            }
            self.rest = &self.rest[1..];
            self.blanks();
            if self.rest.is_empty() {
                return Err(self.open("`&` without a name after it"));
            }
            out.push(self.name()?);
        }
    }

    fn name(&mut self) -> Result<Mention, Stop> {
        let mut end = 0;
        for (at, c) in self.rest.char_indices() {
            let next = &self.rest[at + c.len_utf8()..];
            let ends = match c {
                '-' => {
                    next.starts_with(['-', '>'])
                        || (next.starts_with('.') && next[1..].starts_with(['-', '.', ' ']))
                }
                '=' => next.starts_with('='),
                '~' => next.starts_with("~~"),
                '@' => next.starts_with('{'),
                '&' | ';' | '(' | '[' | '{' | '>' | '<' | '|' | ')' | ']' | '}' | '"' | ',' => true,
                ':' => true,
                c => c.is_whitespace(),
            };
            if ends {
                break;
            }
            end = at + c.len_utf8();
        }
        let id = &self.rest[..end];
        if id.is_empty() {
            let token = self.token();
            return Err(match token.chars().next() {
                Some('-' | '=' | '<' | '~') => {
                    self.error(format!("`{token}` without a name before it"))
                }
                _ => self.error(format!("unexpected `{token}`")),
            });
        }
        self.rest = &self.rest[end..];
        let mut mention = Mention {
            id: id.to_string(),
            shape: None,
            label: None,
        };
        let rest = self.rest.trim_start();
        // `A [text]` is read too, `A > B` isn't
        if rest.starts_with(['[', '(', '{']) || self.rest.starts_with('>') {
            self.rest = rest;
            let (shape, label) = self.shape()?;
            mention.shape = Some(shape);
            mention.label = Some(label);
        }
        for _ in 0..2 {
            if let Some(rest) = self.rest.strip_prefix(":::") {
                let end = rest
                    .find(|c: char| {
                        !(c.is_alphanumeric() || "_-:,".contains(c)) || rest.starts_with("--")
                    })
                    .unwrap_or(rest.len());
                // (`A:::one-->B`)
                let end = rest[..end].find("--").unwrap_or(end);
                self.rest = &rest[end..];
            }
            if self.rest.starts_with("@{") {
                self.properties(&mut mention)?;
            }
        }
        Ok(mention)
    }

    /// The word at the cursor, for an error.
    fn token(&self) -> String {
        let arrow = |c: char| "-=.<>~|xo".contains(c);
        let starts = self.rest.starts_with(['-', '=', '<', '.', '~']);
        let end = self
            .rest
            .char_indices()
            .find(|&(at, c)| at > 0 && (c.is_whitespace() || (starts && !arrow(c))))
            .map_or(self.rest.len(), |(at, _)| at);
        self.rest[..end].chars().take(24).collect()
    }

    /// The text in brackets, and the shape they mean.
    fn shape(&mut self) -> Result<(Shape, Vec<String>), Stop> {
        const SHAPES: &[(&str, &[(&str, Shape)])] = &[
            ("(((", &[(")))", Shape::DoubleCircle)]),
            ("((", &[("))", Shape::Circle)]),
            ("([", &[("])", Shape::Stadium)]),
            ("(-", &[("-)", Shape::Stadium)]),
            ("(", &[(")", Shape::Round)]),
            ("[[", &[("]]", Shape::Subroutine)]),
            ("[(", &[(")]", Shape::Cylinder)]),
            ("[|", &[("|]", Shape::Rect)]),
            ("[/", &[("/]", Shape::LeanRight), ("\\]", Shape::Trapezoid)]),
            (
                "[\\",
                &[("\\]", Shape::LeanLeft), ("/]", Shape::TrapezoidDown)],
            ),
            ("[", &[("]", Shape::Rect)]),
            ("{{", &[("}}", Shape::Hexagon)]),
            ("{", &[("}", Shape::Diamond)]),
            (">", &[("]", Shape::Flag)]),
        ];
        let mut unclosed = None;
        for (open, closes) in SHAPES {
            let Some(inside) = self.rest.strip_prefix(open) else {
                continue;
            };
            let start = inside.trim_start();
            if let Some(quoted) = start.strip_prefix('"') {
                let Some(end) = quoted.find('"') else {
                    return Err(self.open("a quote that isn't closed"));
                };
                let after = quoted[end + 1..].trim_start();
                for (close, shape) in *closes {
                    if let Some(rest) = after.strip_prefix(close) {
                        self.rest = rest;
                        return Ok((*shape, text::label(&start[..end + 2])));
                    }
                }
                unclosed.get_or_insert(*open);
                continue;
            }
            // the first that closes, brackets of the text's own passed over
            let mut found: Option<(usize, &str, Shape)> = None;
            for &(close, shape) in *closes {
                if let Some(at) = closing(inside, open, close) {
                    if found.is_none_or(|(first, ..)| at < first) {
                        found = Some((at, close, shape));
                    }
                }
            }
            if let Some((at, close, shape)) = found {
                self.rest = &inside[at + close.len()..];
                return Ok((shape, text::label(&inside[..at])));
            }
            unclosed.get_or_insert(*open);
        }
        Err(self.open(format!("`{}` isn't closed", unclosed.unwrap_or("["))))
    }

    /// `@{ shape: diamond, label: "text" }`.
    fn properties(&mut self, mention: &mut Mention) -> Result<(), Stop> {
        let inside = &self.rest[2..];
        let mut quoted = None;
        let end = inside.char_indices().find(|&(_, c)| {
            match quoted {
                Some(quote) if c == quote => quoted = None,
                None if c == '"' || c == '\'' => quoted = Some(c),
                None if c == '}' => return true,
                _ => {}
            }
            false
        });
        let Some((end, _)) = end else {
            return Err(self.open("`@{` isn't closed"));
        };
        for (key, value) in pairs(&inside[..end]) {
            match key.as_str() {
                "shape" => {
                    let shape = named_shape(&value);
                    if let Shape::Bar | Shape::Text = shape {
                        mention.label.get_or_insert_with(Vec::new);
                    }
                    mention.shape = Some(shape);
                    if let Some(sign) = sign(&value) {
                        mention.label = Some(vec![sign.to_string()]);
                        mention.shape = Some(Shape::Text);
                    }
                }
                "label" if mention.shape != Some(Shape::Bar) => {
                    mention.label = Some(text::label(&value))
                }
                _ => {}
            }
        }
        self.rest = &inside[end + 1..];
        Ok(())
    }

    fn arrow(&mut self) -> Result<Arrow, Stop> {
        let unknown = self.error(format!("unknown arrow {}", self.token()));
        let mut rest = self.rest;
        if let Some(after) = rest.strip_prefix("~~~") {
            self.rest = after.trim_start_matches('~');
            let label = self.piped()?;
            return Ok(Arrow {
                stroke: Stroke::Hidden,
                tips: [Tip::None; 2],
                span: rest.len() - 2 - self.rest.len().min(rest.len() - 3),
                label,
            }
            .hidden());
        }
        let tip = |c: Option<char>| match c {
            Some('<' | '>') => Tip::Arrow,
            Some('x') => Tip::Cross,
            Some('o') => Tip::Circle,
            _ => Tip::None,
        };
        let mut from = Tip::None;
        if rest.starts_with(['<', 'x', 'o']) {
            from = tip(rest.chars().next());
            rest = &rest[1..];
        }
        let (stroke, line) = match rest.as_bytes() {
            [b'-', b'-', ..] => (Stroke::Light, '-'),
            [b'=', b'=', ..] => (Stroke::Heavy, '='),
            [b'-', b'.', ..] => (Stroke::Dotted, '.'),
            _ => {
                let token = self.token();
                let looks = token.starts_with(['-', '=', '<', '.', '~']);
                return Err(if looks {
                    unknown
                } else {
                    self.error(format!("unexpected `{token}`"))
                });
            }
        };
        // reads the end of an arrow: how long it is, and its tip
        let ending = |text: &str| -> Option<(usize, Tip, usize)> {
            let (long, mut at) = if line == '.' {
                let text = text.strip_prefix('-').unwrap_or(text);
                let dots = text.len() - text.trim_start_matches('.').len();
                let after = text[dots..].strip_prefix('-')?;
                (dots, after)
            } else {
                let after = text.trim_start_matches(line);
                (text.len() - after.len(), after)
            };
            let end = match at.chars().next() {
                Some(c @ ('>' | 'x' | 'o')) => {
                    at = &at[1..];
                    tip(Some(c))
                }
                _ => Tip::None,
            };
            let span = match (line, end) {
                ('.', _) => long,
                (_, Tip::None) if long < 3 => return None,
                (_, Tip::None) => long - 2,
                _ => long - 1,
            };
            Some((span, end, text.len() - at.len()))
        };
        let mut label = Vec::new();
        let span;
        let to;
        if let Some((long, end, used)) = ending(rest) {
            (span, to) = (long, end);
            self.rest = &rest[used..];
            // `A --> |text| B`
            if self.rest.starts_with(['-', '=', '>', '.']) {
                return Err(unknown);
            }
        } else {
            // the text is in the arrow: `-- text -->`
            let inside = &rest[2..];
            let mark = if line == '.' { "." } else { &rest[..2] };
            let mut from = 0;
            let mut quoted = false;
            let found = loop {
                let Some(at) = inside[from..]
                    .char_indices()
                    .find(|&(at, c)| {
                        if c == '"' {
                            quoted = !quoted;
                        }
                        !quoted && inside[from + at..].starts_with(mark)
                    })
                    .map(|(at, _)| from + at)
                else {
                    break None;
                };
                if let Some(end) = ending(&inside[at..]) {
                    break Some((at, end));
                }
                from = at + 1;
            };
            let Some((at, (long, end, used))) = found else {
                return Err(match unknown {
                    Stop::Error(error) => Stop::Open(error),
                    open => open,
                });
            };
            label = text::label(&inside[..at]);
            (span, to) = (long, end);
            self.rest = &inside[at + used..];
        }
        let piped = self.piped()?;
        if !piped.is_empty() {
            label = piped;
        }
        Ok(Arrow {
            stroke,
            tips: [from, to],
            span: span.min(10),
            label,
        })
    }

    /// `|text|` after an arrow.
    fn piped(&mut self) -> Result<Vec<String>, Stop> {
        let before = self.rest;
        self.blanks();
        let Some(inside) = self.rest.strip_prefix('|') else {
            self.rest = before;
            return Ok(Vec::new());
        };
        let start = inside.trim_start();
        let from = match start.strip_prefix('"').and_then(|quoted| quoted.find('"')) {
            Some(end) => inside.len() - start.len() + end + 2,
            None => 0,
        };
        let Some(end) = inside[from..].find('|') else {
            return Err(self.open("`|` isn't closed"));
        };
        self.rest = &inside[from + end + 1..];
        Ok(text::label(&inside[..from + end]))
    }
}

impl Arrow {
    fn hidden(mut self) -> Self {
        self.span = self.span.clamp(1, 10);
        self
    }
}

/// Where `close` ends the text that `open` began, brackets of the same kind in it passed over.
fn closing(text: &str, open: &str, close: &str) -> Option<usize> {
    let opens = open.chars().next()?;
    let closes = close.chars().last()?;
    let mut depth = 0usize;
    let mut quoted = false;
    for (at, c) in text.char_indices() {
        if c == '"' {
            quoted = !quoted;
        }
        if quoted {
            continue;
        }
        if depth == 0 && text[at..].starts_with(close) {
            return Some(at);
        }
        if c == opens && opens != '>' {
            depth += 1;
        } else if c == closes {
            depth = depth.checked_sub(1)?;
        }
    }
    None
}

/// The pairs of a YAML flow mapping (or one written in lines).
fn pairs(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut part = String::new();
    let mut quoted = None;
    let mut parts = Vec::new();
    let text = text.replace("<br>", "\n");
    for c in text.chars() {
        match quoted {
            Some(quote) if c == quote => quoted = None,
            None if c == '"' || c == '\'' => quoted = Some(c),
            None if c == ',' || c == '\n' => {
                parts.push(std::mem::take(&mut part));
                continue;
            }
            _ => {}
        }
        part.push(c);
    }
    parts.push(part);
    for part in parts {
        if let Some((key, value)) = part.split_once(':') {
            let value = value.trim();
            let value = value
                .strip_prefix('\'')
                .and_then(|value| value.strip_suffix('\''))
                .unwrap_or(value);
            out.push((
                text::unquote(key.trim()).to_string(),
                text::unquote(value).to_string(),
            ));
        }
    }
    out
}

/// A shape by one of its names.
fn named_shape(name: &str) -> Shape {
    match name {
        "rounded" | "event" => Shape::Round,
        "stadium" | "pill" | "terminal" => Shape::Stadium,
        "circle" | "circ" | "odd-circle" => Shape::Circle,
        "dbl-circ" | "double-circle" => Shape::DoubleCircle,
        "subproc" | "subprocess" | "subroutine" | "fr-rect" | "framed-rectangle" => {
            Shape::Subroutine
        }
        "cyl"
        | "cylinder"
        | "database"
        | "db"
        | "h-cyl"
        | "das"
        | "horizontal-cylinder"
        | "lin-cyl"
        | "disk"
        | "lined-cylinder" => Shape::Cylinder,
        "diam" | "diamond" | "decision" | "question" => Shape::Diamond,
        "hex" | "hexagon" | "prepare" => Shape::Hexagon,
        "odd" | "flag" | "paper-tape" => Shape::Flag,
        "lean-r" | "lean-right" | "in-out" => Shape::LeanRight,
        "lean-l" | "lean-left" | "out-in" => Shape::LeanLeft,
        "trap-b" | "trapezoid" | "trapezoid-bottom" | "priority" => Shape::Trapezoid,
        "trap-t" | "trapezoid-top" | "inv-trapezoid" | "manual" => Shape::TrapezoidDown,
        "text" => Shape::Text,
        "fork" | "join" => Shape::Bar,
        "comment" | "brace" | "brace-l" | "brace-r" | "braces" => Shape::Note,
        _ => Shape::Rect,
    }
}

/// What stands for the small signs without a text.
fn sign(name: &str) -> Option<&'static str> {
    Some(match name {
        "sm-circ" | "small-circle" | "start" => "(*)",
        "fr-circ" | "framed-circle" | "stop" => "((*))",
        "f-circ" | "filled-circle" | "junction" => "*",
        "cross-circ" | "crossed-circle" | "summary" => "(x)",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::{draw, Charset, Options};

    fn drawn(source: &str) -> String {
        let options = Options {
            width: 80,
            charset: Charset::Boxes,
        };
        match draw(source, &options) {
            Ok(drawing) => drawing.to_text(),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn a_chain_is_drawn_in_each_direction() {
        for (direction, tip, before) in [
            ("LR", '>', true),
            ("RL", '<', false),
            ("TB", 'v', true),
            ("BT", '^', false),
        ] {
            let text = drawn(&format!("graph {direction}\nalpha --> omega"));
            assert!(text.contains(tip), "{text}");
            assert_eq!(text.find("alpha") < text.find("omega"), before, "{text}");
        }
    }

    #[test]
    fn many_ends_make_many_lines() {
        let text = drawn("graph TD; a & b --> c & d");
        assert_eq!(text.matches('v').count(), 4, "{text}");
    }

    #[test]
    fn labels_are_read_in_every_way_they_are_written() {
        for source in [
            "graph LR\na -- some words --> b",
            "graph LR\na -->|some words| b",
            "graph LR\na -. some words .-> b",
            "graph LR\na == \"some words\" ==> b",
            "graph LR\na e1@-->|\"`**some** words`\"| b",
        ] {
            assert!(drawn(source).contains("some words"), "{source}");
        }
    }

    #[test]
    fn a_line_to_the_group_around_a_box_ends_at_its_frame() {
        let text = drawn("graph TD\nsubgraph g[Group]\na --> b\nend\ng --> a\nb --> g");
        assert!(text.lines().next().unwrap().contains('┬'), "{text}");
        assert_eq!(text.matches('v').count(), 3, "{text}");
    }

    #[test]
    fn styles_and_comments_are_left_out() {
        let plain = drawn("graph TD\na --> b");
        let styled = drawn(
            "%%{init: {'theme': 'dark'}}%%\ngraph TD\n%% a word\na:::warm --> b\n\
             classDef warm fill:#f96\nstyle b fill:#fff\nlinkStyle 0 stroke:red\n\
             click a \"https://example.com\"",
        );
        assert_eq!(plain, styled);
    }

    #[test]
    fn errors_name_their_line() {
        assert_eq!(
            drawn("graph TD\na --> b\n\nb -=> c"),
            "line 4: unknown arrow -=>"
        );
        assert!(drawn("graph TD\na[one").starts_with("line 2: "));
        assert!(drawn("graph TD\nsubgraph a\nb").starts_with("line 2: "));
        assert!(drawn("graph TD\na\nend").starts_with("line 3: "));
    }
}
