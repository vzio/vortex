//! Entity relationship diagrams: `erDiagram`. An entity is a box of its name and a table of its
//! attributes; the ends of a relation are the crow's foot marks.

use std::collections::{HashMap, HashSet};

use super::class::code;
use crate::graph::{Direction, Edge, End, Graph, Group, Node, Section, Shape, Stroke, Tip};
use crate::source::{after_word, uncommented, without_descriptions, Source};
use crate::{text, Drawing, Error, Options};

/// Deeper frames than this leave no room for what is in them.
const DEEPEST: usize = 16;
const MOST_GROUPS: usize = 200;
/// The widest rows of a table, the next tried when a box can't keep them.
const ROWS: [usize; 4] = [50, 38, 32, 24];

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    let diagram = parse(source)?;
    let widest = options.width.saturating_sub(6).max(24);
    let mut tried = 0;
    // the drawing with the fewest rows broken, the widest of those
    let mut best: Option<(usize, Drawing)> = None;
    for limit in ROWS.map(|limit| limit.min(widest)) {
        if limit == tried {
            continue;
        }
        tried = limit;
        let graph = diagram.graph(limit);
        let drawing = graph.draw(options)?;
        // a box that wraps a row of its own breaks the columns: make the rows shorter
        let drawn = drawing.to_text();
        // (what stands between the sides of boxes)
        let cells: HashSet<&str> = drawn
            .lines()
            .flat_map(|line| line.split(['│', '|']))
            .map(str::trim)
            .collect();
        let broken = graph
            .nodes
            .iter()
            .flat_map(|node| node.sections.iter().skip(1))
            .flat_map(|section| &section.lines)
            .filter(|row| {
                !row.split(['│', '|'])
                    .all(|part| cells.contains(part.trim()))
            })
            .count();
        if best.as_ref().is_none_or(|(fewest, _)| broken < *fewest) {
            best = Some((broken, drawing));
        }
        if broken == 0 {
            break;
        }
    }
    best.map(|(_, drawing)| drawing)
        .ok_or_else(|| Error::whole("an empty diagram"))
}

#[derive(Default)]
struct Attribute {
    /// Type, name and keys.
    cells: [String; 3],
    comment: String,
}

#[derive(Default)]
struct Entity {
    name: String,
    label: Option<Vec<String>>,
    attributes: Vec<Attribute>,
    group: Option<usize>,
}

struct Relation {
    ends: [usize; 2],
    tips: [Tip; 2],
    stroke: Stroke,
    label: Vec<String>,
    line: usize,
}

struct Open {
    group: usize,
    mentions: Vec<usize>,
    line: usize,
}

#[derive(Default)]
struct Diagram {
    title: Vec<String>,
    entities: Vec<Entity>,
    index: HashMap<String, usize>,
    groups: Vec<Group>,
    group_ids: HashMap<String, usize>,
    open: Vec<Open>,
    relations: Vec<Relation>,
    direction: Direction,
    /// The entity whose `{` isn't closed yet, and where it was opened.
    block: Option<(usize, usize)>,
}

fn parse(source: &Source) -> Result<Diagram, Error> {
    let lines = source
        .statements()
        .map(|(at, line)| (at, line.to_string()))
        .collect::<Vec<_>>();
    let mut diagram = Diagram {
        title: source.title.clone(),
        ..Diagram::default()
    };
    for (number, line) in without_descriptions(lines.into_iter()) {
        diagram.line(number, uncommented(&line).trim())?;
    }
    if let Some((_, line)) = diagram.block {
        return Err(Error::at(line, "`{` isn't closed"));
    }
    if let Some(open) = diagram.open.last() {
        return Err(Error::at(open.line, "a subgraph without `end`"));
    }
    Ok(diagram)
}

impl Diagram {
    fn line(&mut self, number: usize, mut line: &str) -> Result<(), Error> {
        loop {
            line = line.trim_start_matches(|c: char| c.is_whitespace() || c == ';');
            if line.is_empty() {
                return Ok(());
            }
            if let Some((entity, _)) = self.block {
                line = self.attributes(number, entity, line)?;
                continue;
            }
            if ["classDef", "class", "style", "accTitle", "accDescr"]
                .iter()
                .any(|word| after_word(line, word).is_some_and(|rest| relation(rest).is_none()))
            {
                return Ok(());
            }
            if let Some(rest) = after_word(line, "direction") {
                let (word, rest) = rest.split_at(rest.find([' ', ';']).unwrap_or(rest.len()));
                let Some(direction) = Direction::parse(&word.to_ascii_uppercase()) else {
                    return Err(Error::at(
                        number,
                        format!("unknown direction `{}`", short(word)),
                    ));
                };
                match self.open.last() {
                    Some(open) => self.groups[open.group].direction = Some(direction),
                    None => self.direction = direction,
                }
                line = rest;
                continue;
            }
            if let Some(rest) = after_word(line, "subgraph") {
                return self.subgraph(number, rest.trim_end_matches(';').trim());
            }
            if let Some(rest) = after_word(line, "end").filter(|rest| relation(rest).is_none()) {
                let Some(open) = self.open.pop() else {
                    return Err(Error::at(number, "`end` without a subgraph"));
                };
                for entity in open.mentions {
                    self.entities[entity].group.get_or_insert(open.group);
                }
                line = rest;
                continue;
            }
            line = self.statement(number, line)?;
        }
    }

    fn subgraph(&mut self, number: usize, rest: &str) -> Result<(), Error> {
        let bracket = match rest.strip_prefix('"') {
            Some(quoted) => quoted
                .find('"')
                .and_then(|end| Some(end + 2 + quoted[end + 1..].find('[')?)),
            None => rest.find('['),
        };
        let (id, title) = match bracket {
            Some(at) => (
                rest[..at].trim(),
                rest[at + 1..].trim_end().trim_end_matches(']'),
            ),
            None => (rest, rest),
        };
        if id.is_empty() {
            return Err(Error::at(number, "a subgraph without a name"));
        }
        if self.open.len() >= DEEPEST || self.groups.len() >= MOST_GROUPS {
            return Err(Error::at(number, "too many subgraphs"));
        }
        let group = self.groups.len();
        self.groups.push(Group {
            title: text::one_line(title),
            group: self.open.last().map(|open| open.group),
            ..Group::default()
        });
        let id = text::unquote(id).to_string();
        if self.group_ids.insert(id.clone(), group).is_some() {
            return Err(Error::at(number, format!("a second subgraph `{id}`")));
        }
        self.open.push(Open {
            group,
            mentions: Vec::new(),
            line: number,
        });
        Ok(())
    }

    /// An entity with its alias and attributes, or a relation between two.
    fn statement<'a>(&mut self, number: usize, line: &'a str) -> Result<&'a str, Error> {
        let (from, mut rest) = self.entity(number, line)?;
        if let Some(body) = rest.strip_prefix('{') {
            self.block = Some((from, number));
            return Ok(body);
        }
        let Some((tips, stroke, after)) = relation(rest) else {
            // another entity may follow
            rest = rest.trim_start();
            let odd = rest.starts_with(['|', '}', '{', '<', '>', '-', '.', '=', ':', '[', ']']);
            return match odd {
                true => Err(Error::at(
                    number,
                    format!(
                        "unknown relation `{}`",
                        short(rest.split_whitespace().next().unwrap_or(rest))
                    ),
                )),
                false => Ok(rest),
            };
        };
        let (to, rest) = self.entity(number, after.trim_start())?;
        let Some(said) = rest.strip_prefix(':') else {
            return Err(Error::at(number, "a relation without `:` and a label"));
        };
        let said = said.trim_start();
        let (label, rest) = match said.strip_prefix('"') {
            Some(quoted) => {
                let Some(end) = quoted.find('"') else {
                    return Err(Error::at(number, "a quote that isn't closed"));
                };
                (&said[..end + 2], &quoted[end + 1..])
            }
            None => {
                let end = said.find([' ', '\t', ';']).unwrap_or(said.len());
                let (word, rest) = said.split_at(end);
                if word.is_empty() {
                    return Err(Error::at(number, "a relation without `:` and a label"));
                }
                if !rest.trim_start().is_empty() && !rest.trim_start().starts_with(';') {
                    return Err(Error::at(number, "a label of several words needs quotes"));
                }
                (word, rest)
            }
        };
        self.relations.push(Relation {
            ends: [from, to],
            tips,
            stroke,
            label: text::label(label),
            line: number,
        });
        Ok(rest)
    }

    /// The entity named at the start of `line`, with its alias and style classes.
    fn entity<'a>(&mut self, number: usize, line: &'a str) -> Result<(usize, &'a str), Error> {
        let (name, mut rest) = if let Some(quoted) = line.strip_prefix('"') {
            let Some(end) = quoted.find('"') else {
                return Err(Error::at(number, "a quote that isn't closed"));
            };
            let name = &quoted[..end];
            if name.is_empty() || name.contains(['%', '\\']) {
                return Err(Error::at(
                    number,
                    format!("a name can't be `{}`", short(name)),
                ));
            }
            (name, &quoted[end + 1..])
        } else {
            let end = line
                .char_indices()
                .find(|&(at, c)| {
                    let here = &line[at..];
                    let links = ["--", "..", ".-", "-."]
                        .iter()
                        .any(|link| here.starts_with(link));
                    links || !(c.is_alphanumeric() || !c.is_ascii() || "_-*.".contains(c))
                })
                .map_or(line.len(), |(at, _)| at);
            line.split_at(end)
        };
        if name.is_empty() {
            return Err(Error::at(
                number,
                format!("unknown statement `{}`", short(line)),
            ));
        }
        let entity = *self.index.entry(name.to_string()).or_insert_with(|| {
            self.entities.push(Entity {
                name: name.to_string(),
                ..Entity::default()
            });
            self.entities.len() - 1
        });
        if let Some(open) = self.open.last_mut() {
            open.mentions.push(entity);
        }
        loop {
            rest = rest.trim_start();
            if let Some(inside) = rest.strip_prefix('[') {
                let inside = inside.trim_start();
                let from = inside
                    .strip_prefix('"')
                    .and_then(|quoted| quoted.find('"'))
                    .map_or(0, |end| end + 2);
                let Some(end) = inside[from..].find(']') else {
                    return Err(Error::at(number, "`[` isn't closed"));
                };
                self.entities[entity].label = Some(text::label(&inside[..from + end]));
                rest = &inside[from + end + 1..];
            } else if let Some(style) = rest.strip_prefix(":::") {
                let end = style
                    .find(|c: char| !(c.is_alphanumeric() || "_-,".contains(c)))
                    .unwrap_or(style.len());
                rest = &style[end..];
            } else {
                return Ok((entity, rest));
            }
        }
    }

    /// `type name PK, FK "comment"`, as many as there are up to the `}` or the end of the line.
    fn attributes<'a>(
        &mut self,
        number: usize,
        entity: usize,
        mut line: &'a str,
    ) -> Result<&'a str, Error> {
        loop {
            line = line.trim_start();
            if let Some(rest) = line.strip_prefix('}') {
                self.block = None;
                return Ok(rest);
            }
            if line.is_empty() {
                return Ok(line);
            }
            let (kind, rest) = word(line);
            let (name, mut rest) = word(rest.trim_start());
            if kind.is_empty() || name.is_empty() {
                return Err(Error::at(
                    number,
                    format!("an attribute is a type and a name, not `{}`", short(line)),
                ));
            }
            let mut keys: Vec<String> = Vec::new();
            loop {
                rest = rest.trim_start();
                if let Some(after) = rest.strip_prefix(',').filter(|_| !keys.is_empty()) {
                    rest = after;
                    continue;
                }
                let (next, after) = word(rest);
                let parts = || next.split(',').filter(|part| !part.is_empty());
                let is_key = parts().next().is_some()
                    && parts().all(|key| {
                        ["PK", "FK", "UK"]
                            .iter()
                            .any(|one| key.eq_ignore_ascii_case(one))
                    });
                if !is_key {
                    break;
                }
                keys.extend(parts().map(str::to_string));
                rest = after;
            }
            let mut comment = String::new();
            if let Some(quoted) = rest.strip_prefix('"') {
                let Some(end) = quoted.find('"') else {
                    return Err(Error::at(number, "a quote that isn't closed"));
                };
                comment = text::one_line(&rest[..end + 2]);
                rest = &quoted[end + 1..];
            }
            self.entities[entity].attributes.push(Attribute {
                cells: [code(kind).join(" "), code(name).join(" "), keys.join(", ")],
                comment,
            });
            line = rest;
        }
    }

    /// The graph, with rows of at most `limit` cells where they can be.
    fn graph(&self, limit: usize) -> Graph {
        let mut graph = Graph {
            title: self.title.clone(),
            direction: self.direction,
            groups: self.groups.clone(),
            ..Graph::default()
        };
        let mut ends = Vec::with_capacity(self.entities.len());
        for entity in &self.entities {
            if let Some(&group) = self.group_ids.get(&entity.name) {
                ends.push(End::Group(group));
                continue;
            }
            ends.push(End::Node(graph.nodes.len()));
            let head = entity
                .label
                .clone()
                .unwrap_or_else(|| text::label(&entity.name));
            let mut sections = vec![Section::middle(head)];
            if !entity.attributes.is_empty() {
                sections.push(Section::left(table(&entity.attributes, limit)));
            }
            graph.nodes.push(Node {
                shape: Shape::Rect,
                sections,
                group: entity.group,
                notes: Vec::new(),
            });
        }
        for relation in &self.relations {
            let [from, to] = relation.ends;
            let mut edge = Edge::new(ends[from], ends[to], relation.line);
            edge.tips = relation.tips;
            edge.stroke = relation.stroke;
            edge.label = relation.label.clone();
            graph.edges.push(edge);
        }
        graph
    }
}

/// The attributes in columns: type, name, keys and comment, two blanks apart. A comment that
/// would make its row too wide goes on below its column, or under the row.
fn table(attributes: &[Attribute], limit: usize) -> Vec<String> {
    let mut widths = [0; 3];
    for attribute in attributes {
        for (wide, cell) in widths.iter_mut().zip(&attribute.cells) {
            *wide = (*wide).max(text::width(cell));
        }
    }
    let column: usize = widths.iter().filter(|&&w| w > 0).map(|w| w + 2).sum();
    let mut out = Vec::new();
    for attribute in attributes {
        let mut row = String::new();
        for (&wide, cell) in widths.iter().zip(&attribute.cells) {
            if wide > 0 {
                row.push_str(cell);
                row.push_str(&" ".repeat(wide - text::width(cell) + 2));
            }
        }
        if attribute.comment.is_empty() {
            out.push(row.trim_end().to_string());
            continue;
        }
        if column + text::width(&attribute.comment) <= limit {
            out.push(row + &attribute.comment);
        } else if column + 14 <= limit {
            for (nth, part) in text::wrap(&attribute.comment, limit - column)
                .iter()
                .enumerate()
            {
                match nth {
                    0 => out.push(format!("{row}{part}")),
                    _ => out.push(format!("{}{part}", " ".repeat(column))),
                }
            }
        } else {
            out.push(row.trim_end().to_string());
            let parts = text::wrap(&attribute.comment, limit.saturating_sub(2));
            out.extend(parts.iter().map(|part| format!("  {part}")));
        }
    }
    out
}

/// A type, a name or a key: up to a blank, a quote or a brace, a generic's blanks included.
fn word(line: &str) -> (&str, &str) {
    let mut tildes = 0;
    let end = line
        .char_indices()
        .find(|&(at, c)| {
            if c == '~' {
                tildes += 1;
            }
            let inside = tildes % 2 == 1 && line[at + 1..].contains('~');
            c == '"' || c == '}' || c == '{' || (c.is_whitespace() && !inside)
        })
        .map_or(line.len(), |(at, _)| at);
    line.split_at(end)
}

/// `||--o{` or `one or more optionally to 1`: the ends, the line, and what follows.
fn relation(text: &str) -> Option<([Tip; 2], Stroke, &str)> {
    let (from, rest) = cardinality(text.trim_start())?;
    let (stroke, rest) = link(rest.trim_start())?;
    let (to, rest) = cardinality(rest.trim_start())?;
    Some(([from, to], stroke, rest))
}

/// `word` at the start of `text` in any case, and not the start of a longer word.
fn starts<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let start = text.get(..word.len())?;
    let rest = &text[word.len()..];
    let whole = !word.ends_with(|c: char| c.is_ascii_alphanumeric())
        || !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
    (start.eq_ignore_ascii_case(word) && whole).then_some(rest)
}

fn cardinality(text: &str) -> Option<(Tip, &str)> {
    const ALL: [(&str, Tip); 21] = [
        ("one or zero", Tip::ZeroOne),
        ("zero or one", Tip::ZeroOne),
        ("one or more", Tip::Many),
        ("one or many", Tip::Many),
        ("many(1)", Tip::Many),
        ("1+", Tip::Many),
        ("zero or more", Tip::ZeroMany),
        ("zero or many", Tip::ZeroMany),
        ("many(0)", Tip::ZeroMany),
        ("many", Tip::ZeroMany),
        ("0+", Tip::ZeroMany),
        ("only one", Tip::One),
        ("one", Tip::One),
        ("||", Tip::One),
        ("|o", Tip::ZeroOne),
        ("o|", Tip::ZeroOne),
        ("}o", Tip::ZeroMany),
        ("o{", Tip::ZeroMany),
        ("}|", Tip::Many),
        ("|{", Tip::Many),
        ("1", Tip::One),
    ];
    ALL.iter().find_map(|&(mark, tip)| {
        // (`1--1` is a one and a line)
        let rest = match mark {
            "1" => text.strip_prefix(mark)?,
            _ => starts(text, mark)?,
        };
        Some((tip, rest))
    })
}

fn link(text: &str) -> Option<(Stroke, &str)> {
    const ALL: [(&str, Stroke); 6] = [
        ("--", Stroke::Light),
        ("..", Stroke::Dotted),
        (".-", Stroke::Dotted),
        ("-.", Stroke::Dotted),
        ("optionally to", Stroke::Dotted),
        ("to", Stroke::Light),
    ];
    ALL.iter()
        .find_map(|&(mark, stroke)| Some((stroke, starts(text, mark)?)))
}

fn short(text: &str) -> String {
    text.chars().take(24).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Charset;

    fn drawn(source: &str, width: usize, charset: Charset) -> Result<String, String> {
        crate::draw(source, &Options { width, charset })
            .map(|drawing| drawing.to_text())
            .map_err(|error| error.to_string())
    }

    fn graph(source: &str) -> Graph {
        parse(&Source::read(source).unwrap()).unwrap().graph(50)
    }

    #[test]
    fn attributes_are_columns() {
        let graph = graph(
            "erDiagram\nA {\n string id PK, FK \"the id\"\n List~T~ other\n 类型 名字 \"注\"\n}",
        );
        assert_eq!(
            graph.nodes[0].sections[1].lines,
            [
                "string   id     PK, FK  the id",
                "List<T>  other",
                "类型     名字           注"
            ]
        );
    }

    #[test]
    fn relations_in_signs_and_words() {
        let graph = graph(
            "erDiagram\nA ||--o{ B : x\nA 1 to zero or more B : y\nA many(0) optionally to 0+ B : z\nA 1--1 B : w\nC }|..|{ D[Dee] : \"a b\"",
        );
        let tips: Vec<_> = graph.edges.iter().map(|edge| edge.tips).collect();
        assert_eq!(tips[0], [Tip::One, Tip::ZeroMany]);
        assert_eq!(tips[1], [Tip::One, Tip::ZeroMany]);
        assert_eq!(tips[2], [Tip::ZeroMany; 2]);
        assert_eq!(tips[3], [Tip::One; 2]);
        assert_eq!(tips[4], [Tip::Many; 2]);
        assert_eq!(graph.edges[2].stroke, Stroke::Dotted);
        assert_eq!(graph.nodes[3].sections[0].lines, ["Dee"]);
    }

    #[test]
    fn errors_name_their_line() {
        let error = |source| drawn(source, 80, Charset::Boxes).unwrap_err();
        assert_eq!(
            error("erDiagram\n \"Blo%rf\""),
            "line 2: a name can't be `Blo%rf`"
        );
        assert_eq!(
            error("erDiagram\nA ||--o{ B"),
            "line 2: a relation without `:` and a label"
        );
        assert_eq!(
            error("erDiagram\nA |~ B : x"),
            "line 2: unknown relation `|~`"
        );
        assert_eq!(error("erDiagram\nA {\n int x"), "line 2: `{` isn't closed");
        for garbage in ["A {", "A[", "\"", "}", "A { x }", ":::", "A ||--", "end"] {
            let _ = drawn(&format!("erDiagram\n{garbage}"), 20, Charset::Boxes);
        }
    }

    #[test]
    fn narrow_rows_keep_their_columns() {
        let source = "erDiagram\nA {\n string name \"a long comment that has to go on\"\n}";
        let text = drawn(source, 36, Charset::Ascii).unwrap();
        assert!(text.is_ascii());
        assert!(text.contains("string  name  a long"), "{text}");
    }
}
