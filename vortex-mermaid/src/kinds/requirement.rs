//! Requirement diagrams: a box for each requirement and element, with its fields, and a dotted
//! arrow for each relation between them.

use std::collections::HashMap;

use crate::graph::{Direction, Edge, End, Graph, Node, Section, Shape, Stroke, Tip};
use crate::source::{after_word, uncommented, without_descriptions, Source};
use crate::{text, Drawing, Error, Options};

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    parse(source)?.draw(options)
}

const KINDS: [&str; 7] = [
    "requirement",
    "functionalRequirement",
    "interfaceRequirement",
    "performanceRequirement",
    "physicalRequirement",
    "designConstraint",
    "element",
];

/// The fields, in the order they are shown: as written and as shown.
const FIELDS: [(&str, &str); 6] = [
    ("id", "id"),
    ("text", "text"),
    ("risk", "risk"),
    ("verifymethod", "verify"),
    ("type", "type"),
    ("docref", "docref"),
];

const RELATIONS: [&str; 7] = [
    "contains",
    "copies",
    "derives",
    "satisfies",
    "verifies",
    "refines",
    "traces",
];

#[derive(Default)]
struct Thing {
    name: String,
    kind: Option<&'static str>,
    fields: [Vec<String>; 6],
}

#[derive(Default)]
struct Parser {
    things: Vec<Thing>,
    index: HashMap<String, usize>,
    /// From, to, the relation and its line.
    relations: Vec<(usize, usize, &'static str, usize)>,
    direction: Direction,
    /// The box whose `{` isn't closed yet, and where it was opened.
    open: Option<(usize, usize)>,
}

pub fn parse(source: &Source) -> Result<Graph, Error> {
    let lines = source
        .statements()
        .map(|(at, line)| (at, line.to_string()))
        .collect::<Vec<_>>();
    let mut parser = Parser::default();
    for (number, line) in without_descriptions(lines.into_iter()) {
        parser.line(number, uncommented(&line).trim())?;
    }
    if let Some((_, line)) = parser.open {
        return Err(Error::at(line, "`{` isn't closed"));
    }
    Ok(parser.finish(source))
}

impl Parser {
    fn line(&mut self, number: usize, mut line: &str) -> Result<(), Error> {
        loop {
            line = line.trim_start_matches(|c: char| c.is_whitespace() || c == ';');
            if line.is_empty() {
                return Ok(());
            }
            if let Some((thing, _)) = self.open {
                if let Some(rest) = line.strip_prefix('}') {
                    self.open = None;
                    line = rest;
                    continue;
                }
                // a `}` at the end closes, one in the text doesn't
                let body = match line.strip_suffix('}') {
                    Some(body) if body.matches('{').count() == body.matches('}').count() => body,
                    _ => line,
                };
                self.field(number, thing, body.trim())?;
                line = &line[body.len()..];
                continue;
            }
            return self.statement(number, line);
        }
    }

    fn statement(&mut self, number: usize, line: &str) -> Result<(), Error> {
        let styling = ["classDef", "class", "style", "accTitle", "accDescr"];
        if styling.iter().any(|word| {
            after_word(line, word).is_some_and(|rest| !rest.starts_with(['-', '<', '{']))
        }) {
            return Ok(());
        }
        if let Some(rest) = after_word(line, "direction") {
            let word = rest.trim_end_matches(';').trim().to_ascii_uppercase();
            if let Some(direction) = Direction::parse(&word) {
                self.direction = direction;
                return Ok(());
            }
        }
        for kind in KINDS {
            if let Some(rest) = after_word(line, kind) {
                if let Some((name, body)) = split_outside(rest, "{") {
                    return self.define(number, kind, name, body);
                }
            }
        }
        if let Some((to, rest)) = split_outside(line, "<-") {
            let (relation, from) = split_outside(rest, "-")
                .ok_or_else(|| Error::at(number, "a relation is `a <- kind - b`"))?;
            return self.relate(number, from, relation, to);
        }
        if let Some((left, to)) = split_outside(line, "->") {
            // (the name may have hyphens: the relation is after the last)
            let (from, relation) = left
                .rsplit_once('-')
                .ok_or_else(|| Error::at(number, "a relation is `a - kind -> b`"))?;
            return self.relate(number, from, relation, to);
        }
        // `name:::class`
        if line.split_once(":::").is_some() {
            return Ok(());
        }
        Err(Error::at(
            number,
            format!("unknown statement `{}`", short(line)),
        ))
    }

    fn define(
        &mut self,
        number: usize,
        kind: &'static str,
        name: &str,
        body: &str,
    ) -> Result<(), Error> {
        let thing = self.thing(number, name)?;
        if self.things[thing].kind.replace(kind).is_some() {
            return Err(Error::at(
                number,
                format!("a second `{}`", short(&self.things[thing].name)),
            ));
        }
        self.open = Some((thing, number));
        self.line(number, body)
    }

    fn thing(&mut self, number: usize, raw: &str) -> Result<usize, Error> {
        let raw = raw.trim().trim_end_matches(';').trim();
        let name = match raw.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"').map(|(name, _)| name),
            None => Some(raw.split(":::").next().unwrap_or(raw).trim()),
        };
        let Some(name) = name.filter(|name| !name.is_empty()) else {
            return Err(Error::at(number, "a box without a name"));
        };
        Ok(*self.index.entry(name.to_string()).or_insert_with(|| {
            self.things.push(Thing {
                name: name.to_string(),
                ..Thing::default()
            });
            self.things.len() - 1
        }))
    }

    fn field(&mut self, number: usize, thing: usize, line: &str) -> Result<(), Error> {
        if line.is_empty() {
            return Ok(());
        }
        let found = line.split_once(':').and_then(|(key, value)| {
            let at = FIELDS
                .iter()
                .position(|(field, _)| key.trim().eq_ignore_ascii_case(field))?;
            Some((at, value.trim()))
        });
        let Some((at, value)) = found else {
            return Err(Error::at(
                number,
                format!("unknown field `{}`", short(line)),
            ));
        };
        let value = text::label(value);
        let allowed: &[&str] = match FIELDS[at].0 {
            "risk" => &["low", "medium", "high"],
            "verifymethod" => &["analysis", "inspection", "test", "demonstration"],
            _ => &[],
        };
        let said = value.join(" ");
        if !allowed.is_empty() && !allowed.iter().any(|one| said.eq_ignore_ascii_case(one)) {
            return Err(Error::at(
                number,
                format!("unknown {} `{}`", FIELDS[at].0, short(&said)),
            ));
        }
        self.things[thing].fields[at] = value;
        Ok(())
    }

    fn relate(&mut self, number: usize, from: &str, relation: &str, to: &str) -> Result<(), Error> {
        let relation = relation.trim();
        let Some(&relation) = RELATIONS
            .iter()
            .find(|one| relation.eq_ignore_ascii_case(one))
        else {
            return Err(Error::at(
                number,
                format!("unknown relation `{}`", short(relation)),
            ));
        };
        let from = self.thing(number, from)?;
        let to = self.thing(number, to)?;
        self.relations.push((from, to, relation, number));
        Ok(())
    }

    fn finish(self, source: &Source) -> Graph {
        let mut graph = Graph {
            title: source.title.clone(),
            direction: self.direction,
            ..Graph::default()
        };
        for thing in self.things {
            let mut head: Vec<String> = thing
                .kind
                .map(|kind| format!("<<{kind}>>"))
                .into_iter()
                .collect();
            head.extend(text::label(&thing.name));
            let mut sections = vec![Section::middle(head)];
            let mut fields = Vec::new();
            for ((_, shown), value) in FIELDS.iter().zip(thing.fields) {
                for (nth, line) in value.iter().enumerate() {
                    fields.push(match nth {
                        0 => format!("{shown}: {line}"),
                        _ => format!("  {line}"),
                    });
                }
            }
            if !fields.is_empty() {
                sections.push(Section::left(fields));
            }
            graph.nodes.push(Node {
                shape: Shape::Rect,
                sections,
                ..Node::default()
            });
        }
        for (from, to, relation, line) in self.relations {
            let mut edge = Edge::new(End::Node(from), End::Node(to), line);
            edge.stroke = Stroke::Dotted;
            edge.tips = [Tip::None, Tip::Arrow];
            edge.label = vec![format!("<<{relation}>>")];
            graph.edges.push(edge);
        }
        graph
    }
}

/// `line` split at the first `mark` that isn't in quotes.
fn split_outside<'a>(line: &'a str, mark: &str) -> Option<(&'a str, &'a str)> {
    let mut quoted = false;
    for (at, c) in line.char_indices() {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && line[at..].starts_with(mark) {
            return Some((&line[..at], &line[at + mark.len()..]));
        }
    }
    None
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

    #[test]
    fn requirements_and_relations_are_read() {
        let graph = parse(
            &Source::read(
                "requirementDiagram\nrequirement a-1 {\n id: 1\n verifymethod: Test\n}\nelement \"the e\" { type: x }\na-1 <- copies - \"the e\"\n\"the e\" - satisfies -> a-1",
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(graph.nodes.len(), 2);
        assert_eq!(graph.nodes[0].sections[0].lines, ["<<requirement>>", "a-1"]);
        assert_eq!(graph.nodes[0].sections[1].lines, ["id: 1", "verify: Test"]);
        assert_eq!(graph.nodes[1].sections[1].lines, ["type: x"]);
        assert_eq!(graph.edges[0].from, End::Node(1));
        assert_eq!(graph.edges[0].label, ["<<copies>>"]);
    }

    #[test]
    fn errors_name_their_line() {
        let error = |source| drawn(source, 80, Charset::Boxes).unwrap_err();
        assert_eq!(
            error("requirementDiagram\na - likes -> b"),
            "line 2: unknown relation `likes`"
        );
        assert_eq!(
            error("requirementDiagram\nrequirement a {\nrisk: huge\n}"),
            "line 3: unknown risk `huge`"
        );
        assert_eq!(
            error("requirementDiagram\nelement a {"),
            "line 2: `{` isn't closed"
        );
        for garbage in ["element {", "->", "<-", "- ->", "element a { x", "\""] {
            let _ = drawn(
                &format!("requirementDiagram\n{garbage}"),
                20,
                Charset::Boxes,
            );
        }
    }

    #[test]
    fn a_narrow_ascii_drawing_keeps_every_label() {
        let source = "requirementDiagram\nrequirement 需求 {\n text: 客户可以完成订单\n}\nelement e {\n}\ne - satisfies -> 需求";
        let text = drawn(source, 30, Charset::Ascii).unwrap();
        for label in ["需求", "<<satisfies>>", "<<element>>", "text: "] {
            assert!(text.contains(label), "{text}");
        }
    }
}
