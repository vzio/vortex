//! State diagrams: `stateDiagram` and `stateDiagram-v2`.

use std::collections::HashMap;

use crate::graph::{Direction, Edge, End, Graph, Group, Node, Section, Shape, Stroke};
use crate::source::{after_word, is_ignored, uncommented, without_descriptions, Source};
use crate::{text, Drawing, Error, Options};

/// How the start and the end look: a dot, and a dot in a ring.
const START: &str = "(*)";
const END: &str = "((*))";

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    parse(source)?.draw(options)
}

/// What a name stands for so far.
#[derive(Default)]
struct State {
    id: String,
    shape: Shape,
    /// What `state "..." as` says, and what `X : ...` says, a line each.
    label: Option<Vec<String>>,
    described: Vec<Vec<String>>,
    /// The scope that says it first, not counting the diagram itself.
    scope: Option<usize>,
    /// The group it is, where it holds others.
    group: Option<usize>,
    notes: Vec<Vec<String>>,
}

struct Parser {
    states: Vec<State>,
    index: HashMap<String, usize>,
    groups: Vec<Group>,
    /// The states whose content is read: the state, its group, its regions, the line.
    open: Vec<Open>,
    edges: Vec<Edge>,
    direction: Direction,
}

struct Open {
    group: usize,
    region: Option<usize>,
    line: usize,
}

pub fn parse(source: &Source) -> Result<Graph, Error> {
    let mut parser = Parser {
        states: Vec::new(),
        index: HashMap::new(),
        groups: Vec::new(),
        open: Vec::new(),
        edges: Vec::new(),
        direction: Direction::Down,
    };
    let lines = source.statements().map(|(at, line)| (at, line.to_string()));
    let mut lines = without_descriptions(lines).into_iter();
    while let Some((number, line)) = lines.next() {
        let line = uncommented(&line).trim().trim_end_matches(';').trim_end();
        if let Some(rest) = after_word(line, "note") {
            let whole = if rest.starts_with('"') || rest.contains(':') {
                rest.to_string()
            } else {
                // until `end note`
                let mut text = format!("{rest}:");
                loop {
                    let Some((_, line)) = lines.next() else {
                        return Err(Error::at(number, "a note without its `end note`"));
                    };
                    let line = line.trim();
                    if line == "end note" {
                        break;
                    }
                    if !text.ends_with(':') {
                        text.push_str("<br>");
                    }
                    text.push_str(line);
                }
                text
            };
            parser.note(number, &whole)?;
            continue;
        }
        parser.line(number, line)?;
    }
    if let Some(open) = parser.open.last() {
        return Err(Error::at(open.line, "`{` without its `}`"));
    }
    Ok(parser.finish(source))
}

impl Parser {
    fn line(&mut self, number: usize, line: &str) -> Result<(), Error> {
        let line = line.trim();
        if line.is_empty() || is_ignored(line) {
            return Ok(());
        }
        if let Some(rest) = line.strip_prefix('}') {
            if self.open.pop().is_none() {
                return Err(Error::at(number, "`}` without a state"));
            }
            return self.line(number, rest);
        }
        if line == "--" {
            return self.region(number);
        }
        if let Some(rest) = after_word(line, "state") {
            if !rest.starts_with("-->") && !rest.starts_with(':') {
                return self.state(number, rest);
            }
        }
        if let Some(direction) = after_word(line, "direction").and_then(Direction::parse) {
            match self.open.last() {
                Some(open) => {
                    self.groups[open.region.unwrap_or(open.group)].direction = Some(direction)
                }
                None => self.direction = direction,
            }
            return Ok(());
        }
        let is_look = ["class", "classDef", "style", "click", "scale"]
            .iter()
            .filter_map(|word| after_word(line, word))
            .any(|rest| !rest.is_empty() && !rest.starts_with(['-', ':']));
        if line == "hide empty description" || is_look {
            return Ok(());
        }
        if after_word(line, "mermaid").is_some_and(|rest| rest.ends_with('{')) {
            return Err(Error::at(number, "a diagram in a state isn't drawn"));
        }
        let head = &line[..colon(line).unwrap_or(line.len())];
        let text = line[head.len()..].strip_prefix(':').map(str::trim);
        if let Some((from, to)) = head.split_once("-->") {
            let from = self.end(number, from, false)?;
            let to = self.end(number, to, true)?;
            let mut edge = Edge::new(End::Node(from), End::Node(to), number);
            edge.label = text.map(text::label).unwrap_or_default();
            self.edges.push(edge);
            return Ok(());
        }
        let arrow = head
            .split(|c: char| !"-=<>.~".contains(c))
            .find(|run| run.len() >= 2 && run.contains(['>', '<']));
        if let Some(arrow) = arrow {
            return Err(Error::at(number, format!("unknown arrow {arrow}")));
        }
        let state = self.end(number, head, false)?;
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            self.states[state].described.push(text::label(text));
        }
        Ok(())
    }

    /// The scope being read: a region or a state's group.
    fn scope(&self) -> Option<usize> {
        self.open
            .last()
            .map(|open| open.region.unwrap_or(open.group))
    }

    fn name(&mut self, id: &str) -> usize {
        let scope = self.scope();
        let states = &mut self.states;
        let at = *self.index.entry(id.to_string()).or_insert_with(|| {
            states.push(State {
                id: id.to_string(),
                shape: Shape::Round,
                ..State::default()
            });
            states.len() - 1
        });
        let is_around = states[at].group.is_some_and(|own| {
            let around = |group: &usize| self.groups[*group].group;
            std::iter::successors(scope, around).any(|group| group == own)
        });
        if !is_around {
            states[at].scope = states[at].scope.or(scope);
        }
        at
    }

    /// The end of a transition, or a state alone: `X`, `X:::class`, `[*]`.
    fn end(&mut self, number: usize, text: &str, is_target: bool) -> Result<usize, Error> {
        let id = text.split(":::").next().unwrap_or(text).trim();
        if id == "[*]" {
            // each scope has its own start and its own end
            let scope = self
                .scope()
                .map_or(String::new(), |scope| scope.to_string());
            let sign = if is_target { END } else { START };
            let at = self.name(&format!("[*] {sign} {scope}"));
            self.states[at].shape = Shape::Text;
            self.states[at].label = Some(vec![sign.to_string()]);
            return Ok(at);
        }
        self.checked(number, id)
    }

    fn checked(&mut self, number: usize, id: &str) -> Result<usize, Error> {
        if id.is_empty() {
            return Err(Error::at(number, "`-->` needs a state on both sides"));
        }
        if id.contains(char::is_whitespace) || id.contains(['{', '}']) {
            let id: String = id.chars().take(40).collect();
            return Err(Error::at(
                number,
                format!("`{id}` isn't the name of a state"),
            ));
        }
        Ok(self.name(id))
    }

    /// What follows `state`.
    fn state(&mut self, number: usize, rest: &str) -> Result<(), Error> {
        let (label, rest) = match rest.strip_prefix('"').and_then(|rest| rest.split_once('"')) {
            Some((label, rest)) => (Some(label), rest.trim_start()),
            None => (None, rest),
        };
        let end = rest.find('{').unwrap_or(rest.len());
        let (head, inner) = rest.split_at(end);
        let head = head.trim();
        let mut shape = None;
        let mut id = after_word(head, "as").unwrap_or(head);
        for (mark, what) in [
            ("fork", Shape::Bar),
            ("join", Shape::Bar),
            ("choice", Shape::Diamond),
        ] {
            for (open, close) in [("<<", ">>"), ("[[", "]]")] {
                if let Some(name) = id.strip_suffix(&format!("{open}{mark}{close}")) {
                    shape = Some(what);
                    id = name.trim_end();
                }
            }
        }
        let (id, described) = match colon(id) {
            Some(at) => (id[..at].trim(), Some(id[at + 1..].trim())),
            None => (id, None),
        };
        let id = id.split(":::").next().unwrap_or(id).trim();
        // `state "A long name"` is its own name
        let id = match (id.is_empty(), label) {
            (true, Some(label)) => label.to_string(),
            _ => id.to_string(),
        };
        let state = if label == Some(id.as_str()) {
            self.name(&id)
        } else {
            self.checked(number, &id)?
        };
        if let Some(label) = label {
            self.states[state].label = Some(text::label(label));
        }
        if let Some(text) = described.filter(|text| !text.is_empty()) {
            self.states[state].described.push(text::label(text));
        }
        if let Some(shape) = shape {
            self.states[state].shape = shape;
            if shape == Shape::Bar || label.is_none() {
                self.states[state].label.get_or_insert_with(Vec::new);
            }
        }
        let Some(inner) = inner.strip_prefix('{') else {
            return Ok(());
        };
        let group = match self.states[state].group {
            Some(group) => group,
            None => {
                let group = self.groups.len();
                self.groups.push(Group {
                    round: true,
                    group: self.states[state].scope,
                    ..Group::default()
                });
                self.states[state].group = Some(group);
                group
            }
        };
        self.open.push(Open {
            group,
            region: None,
            line: number,
        });
        // `state X { Y }`
        match inner.trim().strip_suffix('}') {
            Some(inner) => {
                self.line(number, inner)?;
                self.line(number, "}")
            }
            None => self.line(number, inner),
        }
    }

    /// `--`: what came before is a region, and what comes next another.
    fn region(&mut self, number: usize) -> Result<(), Error> {
        let Some(open) = self.open.last() else {
            return Err(Error::at(number, "`--` outside a state"));
        };
        let around = open.group;
        let region = |groups: &mut Vec<Group>| {
            groups.push(Group {
                group: Some(around),
                stroke: Stroke::Dotted,
                ..Group::default()
            });
            groups.len() - 1
        };
        if open.region.is_none() {
            let first = region(&mut self.groups);
            for group in &mut self.groups[..first] {
                if group.group == Some(around) {
                    group.group = Some(first);
                }
            }
            for state in &mut self.states {
                if state.scope == Some(around) {
                    state.scope = Some(first);
                }
            }
        }
        let next = region(&mut self.groups);
        if let Some(open) = self.open.last_mut() {
            open.region = Some(next);
        }
        Ok(())
    }

    /// `right of X : text`, `"text" as X`.
    fn note(&mut self, number: usize, rest: &str) -> Result<(), Error> {
        if let Some((label, id)) = rest.strip_prefix('"').and_then(|rest| rest.split_once('"')) {
            let id = after_word(id.trim(), "as").unwrap_or(label);
            let state = self.name(id);
            self.states[state].shape = Shape::Note;
            self.states[state].label = Some(text::label(label));
            return Ok(());
        }
        let (place, text) = rest.split_once(':').unwrap_or((rest, ""));
        let id = after_word(place, "right of").or_else(|| after_word(place, "left of"));
        let Some(id) = id else {
            return Err(Error::at(
                number,
                "a note is `left of` or `right of` a state",
            ));
        };
        let state = self.checked(number, id.trim())?;
        let text = text::label(text);
        if !text.is_empty() {
            self.states[state].notes.push(text);
        }
        Ok(())
    }

    fn finish(mut self, source: &Source) -> Graph {
        let mut graph = Graph {
            title: source.title.clone(),
            direction: self.direction,
            ..Graph::default()
        };
        // a state with nothing in it is a box
        let mut is_used = vec![false; self.groups.len()];
        for state in &self.states {
            if let Some(scope) = state.scope {
                is_used[scope] = true;
            }
        }
        for at in (0..self.groups.len()).rev() {
            if let Some(around) = self.groups[at].group.filter(|_| is_used[at]) {
                is_used[around] = true;
            }
        }
        let mut new = vec![0; self.groups.len()];
        for (at, group) in self.groups.iter().enumerate() {
            new[at] = graph.groups.len();
            if is_used[at] {
                graph.groups.push(group.clone());
            }
        }
        for group in &mut graph.groups {
            group.group = group.group.map(|at| new[at]);
        }
        let mut ends = Vec::with_capacity(self.states.len());
        for state in &mut self.states {
            let mut sections = Vec::new();
            let mut described = std::mem::take(&mut state.described).into_iter();
            let title = state
                .label
                .take()
                .or_else(|| described.next())
                .unwrap_or_else(|| text::label(&state.id));
            sections.push(Section::middle(title));
            let rest: Vec<String> = described.flatten().collect();
            if !rest.is_empty() {
                sections.push(Section::left(rest));
            }
            if let Some(at) = state.group.filter(|&at| is_used[at]) {
                let group = &mut graph.groups[new[at]];
                let mut lines = sections.into_iter().flat_map(|section| section.lines);
                group.title = lines.next().unwrap_or_default();
                for line in lines {
                    group.title.push(' ');
                    group.title.push_str(&line);
                }
                group.notes = std::mem::take(&mut state.notes);
                ends.push(End::Group(new[at]));
                continue;
            }
            ends.push(End::Node(graph.nodes.len()));
            graph.nodes.push(Node {
                shape: state.shape,
                sections,
                group: state.scope.map(|at| new[at]),
                notes: std::mem::take(&mut state.notes),
            });
        }
        for mut edge in self.edges {
            for end in [&mut edge.from, &mut edge.to] {
                if let End::Node(at) = *end {
                    *end = ends[at];
                }
            }
            graph.edges.push(edge);
        }
        graph
    }
}

/// Where the text of a statement begins: at a `:` that isn't of a `:::`.
fn colon(line: &str) -> Option<usize> {
    let mut at = 0;
    while let Some(found) = line[at..].find(':') {
        let run = line[at + found..]
            .bytes()
            .take_while(|&b| b == b':')
            .count();
        if run < 3 {
            return Some(at + found);
        }
        at += found + run;
    }
    None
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
    fn a_state_starts_and_ends() {
        let text = drawn("stateDiagram-v2\n[*] --> Still\nStill --> [*]: done");
        assert!(text.contains("(*)") && text.contains("((*))"), "{text}");
        assert!(text.contains("done"), "{text}");
    }

    #[test]
    fn composites_forks_choices_and_notes_are_drawn() {
        let text = drawn(
            "stateDiagram-v2\nstate fork1 <<fork>>\nstate pick <<choice>>\n\
             state \"Moving about\" as Moving {\n[*] --> fork1\nfork1 --> a\nfork1 --> b\n}\n\
             Moving --> pick\npick --> c: yes\nnote right of c\na remark\nend note",
        );
        for word in ["Moving about", "yes", "a remark", "━"] {
            assert!(text.contains(word), "no {word} in\n{text}");
        }
    }

    #[test]
    fn errors_name_their_line() {
        assert_eq!(
            drawn("stateDiagram-v2\na --> b\nb -=> c"),
            "line 3: unknown arrow -=>"
        );
        assert!(drawn("stateDiagram-v2\nstate a {\nb").starts_with("line 2: "));
    }
}
