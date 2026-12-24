//! Class diagrams: `classDiagram`. A class is a box of its annotation and name, its attributes and
//! its methods; a namespace is a frame.

use std::collections::HashMap;

use crate::graph::{Direction, Edge, End, Graph, Group, Node, Section, Shape, Stroke, Tip};
use crate::source::{after_word, uncommented, without_descriptions, Source};
use crate::{text, Drawing, Error, Options};

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    parse(source)?.draw(options)
}

/// Deeper frames than this leave no room for what is in them.
const DEEPEST: usize = 16;
const MOST_NAMESPACES: usize = 200;

/// `raw` read as a label whose `__` and `**` are part of a name (`__init__`, `**kwargs`), with
/// each generic's `~T~` as `<T>`.
pub(super) fn code(raw: &str) -> Vec<String> {
    const UNDERSCORE: char = '\u{e000}';
    const STAR: char = '\u{e001}';
    let kept = raw.replace('_', "\u{e000}").replace('*', "\u{e001}");
    text::label(&kept)
        .iter()
        .map(|line| generics(&line.replace(UNDERSCORE, "_").replace(STAR, "*")))
        .collect()
}

/// `List~List~int~~` as `List<List<int>>`. A `~` without a partner stays.
pub(super) fn generics(text: &str) -> String {
    let mut left = text.matches('~').count();
    let mut out: Vec<char> = Vec::with_capacity(text.len());
    let mut open: Vec<usize> = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '~' {
            out.push(c);
            continue;
        }
        left -= 1;
        let names = chars.peek().is_some_and(|&c| opens_on(c));
        // it opens when a type follows and there are tildes enough to close all
        if names && left > open.len() {
            open.push(out.len());
            out.push('~');
        } else if let Some(at) = open.pop() {
            out[at] = '<';
            out.push('>');
        } else {
            out.push('~');
        }
    }
    out.into_iter().collect()
}

fn opens_on(c: char) -> bool {
    c.is_alphanumeric() || "_[?".contains(c)
}

#[derive(Default)]
struct Class {
    name: String,
    label: Option<Vec<String>>,
    generic: String,
    annotations: Vec<String>,
    attributes: Vec<String>,
    methods: Vec<String>,
    notes: Vec<Vec<String>>,
    group: Option<usize>,
    /// Said by more than a relation.
    declared: bool,
}

enum Item {
    Class(usize),
    /// A note of the diagram's own.
    Note(Vec<String>),
}

struct Relation {
    ends: [usize; 2],
    tips: [Tip; 2],
    stroke: Stroke,
    cards: [String; 2],
    label: Vec<String>,
    line: usize,
}

/// What the lines that follow are in.
enum Open {
    Namespace(Option<usize>),
    Class(usize),
}

#[derive(Default)]
struct Parser {
    classes: Vec<Class>,
    index: HashMap<String, usize>,
    items: Vec<Item>,
    groups: Vec<Group>,
    paths: HashMap<String, usize>,
    open: Vec<(Open, usize)>,
    relations: Vec<Relation>,
    /// `note for X`: the class may be declared later.
    notes: Vec<(String, Vec<String>)>,
    direction: Direction,
}

pub fn parse(source: &Source) -> Result<Graph, Error> {
    let lines = source
        .statements()
        .map(|(at, line)| (at, line.to_string()))
        .collect::<Vec<_>>();
    let lines = without_descriptions(lines.into_iter());
    let mut parser = Parser::default();
    let mut at = 0;
    while at < lines.len() {
        let number = lines[at].0;
        let mut line = lines[at].1.trim().to_string();
        at += 1;
        if !matches!(parser.open.last(), Some((Open::Class(_), _))) {
            // a quoted text may go on for lines
            let start = at;
            while line.matches('"').count() % 2 == 1 && at < lines.len() && at - start < 40 {
                line.push_str("<br>");
                line.push_str(lines[at].1.trim());
                at += 1;
            }
        }
        parser.line(number, uncommented(&line).trim())?;
    }
    parser.finish(source)
}

impl Parser {
    fn line(&mut self, number: usize, mut line: &str) -> Result<(), Error> {
        while !line.is_empty() {
            if let Some(&(Open::Class(class), _)) = self.open.last() {
                line = self.body(class, line);
                continue;
            }
            if let Some(rest) = line.strip_prefix(['}', ';']) {
                if line.starts_with('}') && self.open.pop().is_none() {
                    return Err(Error::at(number, "`}` without a `{`"));
                }
                line = rest.trim_start();
                continue;
            }
            return self.statement(number, line);
        }
        Ok(())
    }

    /// A line inside `class X {`: what follows the closing brace is returned.
    fn body<'a>(&mut self, class: usize, line: &'a str) -> &'a str {
        let mut depth = 0usize;
        let end = line.char_indices().find(|&(_, c)| match c {
            '{' => {
                depth += 1;
                false
            }
            '}' if depth == 0 => true,
            '}' => {
                depth -= 1;
                false
            }
            _ => false,
        });
        match end {
            Some((end, _)) => {
                self.member(class, line[..end].trim());
                self.open.pop();
                line[end + 1..].trim_start()
            }
            None => {
                self.member(class, line);
                ""
            }
        }
    }

    fn member(&mut self, class: usize, raw: &str) {
        let class = &mut self.classes[class];
        class.declared = true;
        if let Some(name) = annotation(raw) {
            class.annotations.push(name);
            return;
        }
        // the visibility is set against the name: `~` is no generic's, and a blank after it
        // would leave it alone on its line when a long name wraps
        let (visibility, rest) = match raw.strip_prefix(['+', '-', '#', '~']) {
            Some(rest) => (&raw[..1], rest.trim_start()),
            None => ("", raw),
        };
        let mut lines = code(rest);
        let Some(first) = lines.first_mut() else {
            return;
        };
        first.insert_str(0, visibility);
        if raw.find(')').is_some_and(|at| at > 0) {
            lines.iter_mut().for_each(|line| *line = returns(line));
            class.methods.extend(lines);
        } else {
            class.attributes.extend(lines);
        }
    }

    fn statement(&mut self, number: usize, line: &str) -> Result<(), Error> {
        if is_styling(line) {
            return Ok(());
        }
        if let Some(rest) = after_word(line, "direction") {
            if let Some(direction) = Direction::parse(rest.trim_end_matches(';').trim()) {
                self.direction = direction;
                return Ok(());
            }
        }
        if let Some(rest) = after_word(line, "namespace") {
            if !starts_relation(rest) {
                return self.namespace(number, rest);
            }
        }
        if let Some(rest) = after_word(line, "note") {
            if !starts_relation(rest) {
                return self.note(number, rest);
            }
        }
        if let Some(rest) = after_word(line, "class") {
            if !rest.is_empty() && !starts_relation(rest) {
                return self.class(number, rest);
            }
        }
        if let Some(rest) = line.strip_prefix("<<") {
            let Some((name, rest)) = rest.split_once(">>") else {
                return Err(Error::at(number, "`<<` isn't closed"));
            };
            let (class, rest) = self.name(number, rest.trim())?;
            self.classes[class]
                .annotations
                .push(format!("<<{}>>", text::one_line(name)));
            self.classes[class].declared = true;
            return nothing_more(number, rest);
        }
        self.relation(number, line)
    }

    /// The class named at the start of `line`, and what follows.
    fn name<'a>(&mut self, number: usize, line: &'a str) -> Result<(usize, &'a str), Error> {
        let (name, rest) = if let Some(quoted) = line.strip_prefix('`') {
            let Some(end) = quoted.find('`') else {
                return Err(Error::at(number, "a backtick that isn't closed"));
            };
            (&quoted[..end], &quoted[end + 1..])
        } else {
            let end = line
                .char_indices()
                .find(|&(at, c)| {
                    let next = &line[at + c.len_utf8()..];
                    !(c.is_alphanumeric()
                        || c == '_'
                        || (c == '-' && !next.starts_with('-'))
                        || (c == '.' && !next.starts_with('.') && !line[..at].ends_with('.')))
                })
                .map_or(line.len(), |(at, _)| at);
            line.split_at(end)
        };
        if name.is_empty() {
            return Err(Error::at(number, unknown(line)));
        }
        let (generic, rest) = generic_of(number, rest)?;
        let class = match self.index.get(name) {
            Some(&class) => class,
            None => {
                let class = self.classes.len();
                self.classes.push(Class {
                    name: name.to_string(),
                    ..Class::default()
                });
                self.index.insert(name.to_string(), class);
                self.items.push(Item::Class(class));
                class
            }
        };
        if !generic.is_empty() {
            self.classes[class].generic = generics(generic);
        }
        Ok((class, rest.trim_start()))
    }

    /// A class said by itself is in the namespace around it.
    fn declare(&mut self, class: usize) {
        self.classes[class].declared = true;
        if let Some(&(Open::Namespace(group), _)) = self.open.last() {
            self.classes[class].group = group;
        }
    }

    /// `class X~T~["label"] <<annotation>>:::style { members }`.
    fn class(&mut self, number: usize, rest: &str) -> Result<(), Error> {
        let (class, mut rest) = self.name(number, rest)?;
        self.declare(class);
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
                self.classes[class].label = Some(text::label(&inside[..from + end]));
                rest = &inside[from + end + 1..];
            } else if let Some(inside) = rest.strip_prefix("<<") {
                let Some((name, after)) = inside.split_once(">>") else {
                    return Err(Error::at(number, "`<<` isn't closed"));
                };
                let name = format!("<<{}>>", text::one_line(name));
                self.classes[class].annotations.push(name);
                rest = after;
            } else if let Some(style) = rest.strip_prefix(":::") {
                let end = style
                    .find(|c: char| !(c.is_alphanumeric() || "_-,".contains(c)))
                    .unwrap_or(style.len());
                rest = &style[end..];
            } else {
                break;
            }
        }
        match rest.strip_prefix('{') {
            Some(body) => {
                self.open.push((Open::Class(class), number));
                self.line(number, body.trim_start())
            }
            None => match rest.strip_prefix(':') {
                Some(member) => {
                    self.member(class, member.trim());
                    Ok(())
                }
                None => nothing_more(number, rest),
            },
        }
    }

    /// `namespace a.b["label"] {`.
    fn namespace(&mut self, number: usize, rest: &str) -> Result<(), Error> {
        let Some((head, body)) = rest.split_once('{') else {
            return Err(Error::at(number, "a namespace without `{`"));
        };
        let (path, label) = match head.split_once('[') {
            Some((path, label)) => (path, Some(label.trim().trim_end_matches(']'))),
            None => (head, None),
        };
        let path = path.trim().trim_matches('`');
        if path.is_empty() {
            return Err(Error::at(number, "a namespace without a name"));
        }
        let mut group = None;
        let mut key = String::new();
        if let Some(&(Open::Namespace(around), _)) = self.open.last() {
            group = around;
            key = format!("{}.", around.unwrap_or(0));
        }
        let mut depth = self.open.len();
        for part in path.split('.').filter(|part| !part.is_empty()) {
            key.push_str(part);
            depth += 1;
            let next = match self.paths.get(&key) {
                Some(&next) => next,
                None => {
                    if depth > DEEPEST || self.groups.len() >= MOST_NAMESPACES {
                        return Err(Error::at(number, "too many namespaces"));
                    }
                    let next = self.groups.len();
                    self.groups.push(Group {
                        title: text::one_line(part),
                        group,
                        ..Group::default()
                    });
                    self.paths.insert(key.clone(), next);
                    next
                }
            };
            group = Some(next);
            key = format!("{next}.");
        }
        if let (Some(group), Some(label)) = (group, label) {
            self.groups[group].title = text::one_line(label);
        }
        self.open.push((Open::Namespace(group), number));
        self.line(number, body.trim_start())
    }

    /// `note "text"` and `note for X "text"`.
    fn note(&mut self, number: usize, rest: &str) -> Result<(), Error> {
        let (class, rest) = match after_word(rest, "for") {
            Some(rest) => {
                let end = match rest.strip_prefix('`') {
                    Some(quoted) => quoted.find('`').map(|end| end + 2),
                    None => rest.find([' ', '\t', '"']),
                };
                let (name, rest) = rest.split_at(end.unwrap_or(rest.len()));
                (Some(name.trim_matches('`')), rest.trim_start())
            }
            None => (None, rest),
        };
        let quoted = rest.strip_prefix('"').and_then(|text| {
            let end = text.find('"')?;
            Some((&rest[..end + 2], &text[end + 1..]))
        });
        let Some((said, after)) = quoted else {
            return Err(Error::at(number, "a note without a quoted text"));
        };
        nothing_more(number, after.trim_start())?;
        let said = text::label(said);
        match class {
            Some(class) => self.notes.push((class.to_string(), said)),
            None => self.items.push(Item::Note(said)),
        }
        Ok(())
    }

    /// `A "1" <|-- "*" B : label`, or `A : member`.
    fn relation(&mut self, number: usize, line: &str) -> Result<(), Error> {
        let (from, rest) = self.name(number, line)?;
        if let Some(rest) = rest.strip_prefix(":::") {
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || "_-,".contains(c)))
                .unwrap_or(rest.len());
            return nothing_more(number, rest[end..].trim_start());
        }
        if let Some(member) = rest.strip_prefix(':') {
            self.member(from, member.trim().trim_end_matches(';'));
            return Ok(());
        }
        // a name alone declares its class
        if rest.trim_start_matches(';').is_empty() {
            self.declare(from);
            return Ok(());
        }
        let (first, rest) = cardinality(number, rest)?;
        let Some((tips, stroke, rest)) = arrow(rest) else {
            let token = rest.split_whitespace().next().unwrap_or(rest);
            let why = if token.starts_with(['<', '>', '*', '.', '-', '=', '|', '(', 'o']) {
                format!("unknown relation `{}`", short(token))
            } else {
                unknown(line)
            };
            return Err(Error::at(number, why));
        };
        let (second, rest) = cardinality(number, rest.trim_start())?;
        let (to, rest) = self.name(number, rest)?;
        let rest = rest.trim_end_matches(';').trim_end();
        let label = match rest.strip_prefix(':') {
            Some(label) => text::label(label),
            None => {
                nothing_more(number, rest)?;
                Vec::new()
            }
        };
        self.relations.push(Relation {
            ends: [from, to],
            tips,
            stroke,
            cards: [first, second],
            label,
            line: number,
        });
        Ok(())
    }

    fn finish(mut self, source: &Source) -> Result<Graph, Error> {
        if let Some(&(_, line)) = self.open.last() {
            return Err(Error::at(line, "`{` isn't closed"));
        }
        for (name, said) in std::mem::take(&mut self.notes) {
            let (class, _) = self.name(source.first, &format!("`{name}`"))?;
            self.classes[class].declared = true;
            self.classes[class].notes.push(said);
        }
        let mut graph = Graph {
            title: source.title.clone(),
            direction: self.direction,
            ..Graph::default()
        };
        // an interface that is only a lollipop's end is a name by itself, one for each line
        let mut lollipops = vec![false; self.classes.len()];
        let mut others = vec![false; self.classes.len()];
        for relation in &self.relations {
            for side in 0..2 {
                let mut lone = relation.tips[side] == Tip::Lollipop;
                lone &= !self.classes[relation.ends[side]].declared;
                match lone {
                    true => lollipops[relation.ends[side]] = true,
                    false => others[relation.ends[side]] = true,
                }
            }
        }
        let mut nodes = vec![usize::MAX; self.classes.len()];
        for item in std::mem::take(&mut self.items) {
            match item {
                Item::Note(said) => graph.nodes.push(Node {
                    shape: Shape::Note,
                    sections: vec![Section::middle(said)],
                    ..Node::default()
                }),
                Item::Class(at) => {
                    if lollipops[at] && !others[at] {
                        continue;
                    }
                    nodes[at] = graph.nodes.len();
                    graph.nodes.push(node(&mut self.classes[at]));
                }
            }
        }
        for relation in self.relations {
            let mut ends = [End::Node(0); 2];
            for side in 0..2 {
                let class = relation.ends[side];
                let lone = relation.tips[side] == Tip::Lollipop && !self.classes[class].declared;
                ends[side] = End::Node(if lone {
                    let other = &self.classes[relation.ends[1 - side]];
                    graph.nodes.push(Node {
                        shape: Shape::Text,
                        sections: vec![Section::middle(text::label(&self.classes[class].name))],
                        group: other.group,
                        notes: Vec::new(),
                    });
                    graph.nodes.len() - 1
                } else {
                    nodes[class]
                });
            }
            let mut edge = Edge::new(ends[0], ends[1], relation.line);
            edge.tips = relation.tips;
            edge.stroke = relation.stroke;
            edge.ends = relation.cards;
            edge.label = relation.label;
            graph.edges.push(edge);
        }
        graph.groups = self.groups;
        Ok(graph)
    }
}

/// The box of a class: its name under its annotations, then what it has.
fn node(class: &mut Class) -> Node {
    let mut head = std::mem::take(&mut class.annotations);
    match class.label.take() {
        Some(label) => head.extend(label),
        None => {
            let mut name = code(&class.name).join(" ");
            if !class.generic.is_empty() {
                name.push_str(&class.generic);
            }
            head.push(name);
        }
    }
    let mut sections = vec![Section::middle(head)];
    for members in [&mut class.attributes, &mut class.methods] {
        if !members.is_empty() {
            sections.push(Section::left(std::mem::take(members)));
        }
    }
    Node {
        shape: Shape::Rect,
        sections,
        group: class.group,
        notes: std::mem::take(&mut class.notes),
    }
}

/// `<<name>>` alone.
fn annotation(line: &str) -> Option<String> {
    let inside = line.strip_prefix("<<")?.strip_suffix(">>")?;
    Some(format!("<<{}>>", text::one_line(inside)))
}

/// `get() int` as `get() : int`, as Mermaid shows a return type. The `*` of an abstract method
/// and the `$` of a static one stay where they are written.
fn returns(method: &str) -> String {
    let Some(close) = method.rfind(')') else {
        return method.to_string();
    };
    let (head, tail) = method.split_at(close + 1);
    let mark = tail.len() - tail.trim_start_matches(['*', '$']).len();
    let (mark, kind) = tail.split_at(mark);
    let kind = kind.trim();
    match kind.is_empty() || kind.starts_with(':') {
        true => method.to_string(),
        false => format!("{head}{mark} : {kind}"),
    }
}

/// The generic right after a name, and what follows it.
fn generic_of(number: usize, rest: &str) -> Result<(&str, &str), Error> {
    if !rest.starts_with('~') {
        return Ok(("", rest));
    }
    let mut depth = 0usize;
    for (at, c) in rest.char_indices() {
        if c != '~' {
            continue;
        }
        if rest[at + 1..].starts_with(opens_on) {
            depth += 1;
        } else {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Ok(rest.split_at(at + 1));
            }
        }
    }
    Err(Error::at(number, "`~` isn't closed"))
}

/// Whether what follows a keyword makes it a class's name after all.
fn starts_relation(rest: &str) -> bool {
    rest.starts_with(':') || rest.starts_with('"') && arrow_after_quote(rest) || {
        arrow(rest).is_some()
    }
}

fn arrow_after_quote(rest: &str) -> bool {
    rest[1..]
        .split_once('"')
        .is_some_and(|(_, after)| arrow(after.trim_start()).is_some())
}

fn is_styling(line: &str) -> bool {
    let styles = [
        "classDef", "cssClass", "style", "click", "callback", "link", "href",
    ];
    ["accTitle", "accDescr"]
        .iter()
        .any(|word| after_word(line, word).is_some())
        || styles
            .iter()
            .any(|word| after_word(line, word).is_some_and(|rest| !starts_relation(rest)))
}

/// `"1..*"` before or after an arrow.
fn cardinality(number: usize, rest: &str) -> Result<(String, &str), Error> {
    let Some(quoted) = rest.strip_prefix('"') else {
        return Ok((String::new(), rest));
    };
    let Some(end) = quoted.find('"') else {
        return Err(Error::at(number, "a quote that isn't closed"));
    };
    let said = text::one_line(&quoted[..end]);
    Ok((said, quoted[end + 1..].trim_start()))
}

/// `<|--`, `*..o`: an end, the line, an end.
fn arrow(text: &str) -> Option<([Tip; 2], Stroke, &str)> {
    const ENDS: [(&str, Tip); 7] = [
        ("<|", Tip::Triangle),
        ("|>", Tip::Triangle),
        ("()", Tip::Lollipop),
        ("<", Tip::Arrow),
        (">", Tip::Arrow),
        ("*", Tip::Diamond),
        ("o", Tip::Circle),
    ];
    let end = |text| {
        ENDS.iter()
            .find_map(|&(mark, tip)| Some((tip, str::strip_prefix(text, mark)?)))
    };
    let (from, rest) = end(text).unwrap_or((Tip::None, text));
    let (stroke, rest) = match (rest.strip_prefix("--"), rest.strip_prefix("..")) {
        (Some(rest), _) => (Stroke::Light, rest),
        (_, Some(rest)) => (Stroke::Dotted, rest),
        _ => return None,
    };
    let (to, rest) = match end(rest) {
        // (`--orders` has no `o` at its end)
        Some((Tip::Circle, after)) if after.starts_with(char::is_alphanumeric) => (Tip::None, rest),
        Some(found) => found,
        None => (Tip::None, rest),
    };
    if rest.starts_with(['-', '.', '=', '>', '<', '|']) {
        return None;
    }
    Some(([from, to], stroke, rest))
}

fn short(text: &str) -> String {
    text.chars().take(24).collect()
}

fn unknown(line: &str) -> String {
    format!("unknown statement `{}`", short(line))
}

fn nothing_more(number: usize, rest: &str) -> Result<(), Error> {
    let rest = rest.trim_start_matches(';').trim();
    match rest.is_empty() {
        true => Ok(()),
        false => Err(Error::at(number, format!("unexpected `{}`", short(rest)))),
    }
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

    fn parsed(source: &str) -> Graph {
        parse(&Source::read(source).unwrap()).unwrap()
    }

    #[test]
    fn generics_are_angle_brackets() {
        assert_eq!(generics("List~List~int~~ a"), "List<List<int>> a");
        assert_eq!(generics("Map~K, List~V~~name"), "Map<K, List<V>>name");
        assert_eq!(generics("a ~ b"), "a ~ b");
        assert_eq!(code("+__init__(**kw)"), ["+__init__(**kw)"]);
        assert_eq!(generics("Find~string~(q)~Task~"), "Find<string>(q)<Task>");
    }

    #[test]
    fn a_class_has_its_parts() {
        let graph = parsed(
            "classDiagram\nclass Box~T~ {\n <<interface>>\n +get() T\n -T item\n ~count() int$\n}\nBox : #put(T item)*\n",
        );
        let sections: Vec<_> = graph.nodes[0].sections.iter().map(|s| &s.lines).collect();
        assert_eq!(sections[0], &["<<interface>>", "Box<T>"]);
        assert_eq!(sections[1], &["-T item"]);
        assert_eq!(
            sections[2],
            &["+get() : T", "~count() : int$", "#put(T item)*"]
        );
    }

    #[test]
    fn a_small_drawing() {
        let source =
            "classDiagram\naccTitle: x\nclass Shape {\n + area() float\n}\nShape <|-- Circle";
        assert_eq!(
            drawn(source, 40, Charset::Boxes).unwrap(),
            "\
┌─────────────────┐
│      Shape      │
├─────────────────┤
│ +area() : float │
└─────────────────┘
        /_\\
         │
     ┌───┴────┐
     │ Circle │
     └────────┘
"
        );
    }

    #[test]
    fn relations_and_namespaces_are_read() {
        let graph = parsed(
            "classDiagram\nnamespace a.b {\n class X\n}\nX \"1\" <|--|> \"0..*\" Y : has\nfoo ()-- X\nstyle X fill:#f00\nnote for Y \"hi\"\n",
        );
        assert_eq!(graph.groups.len(), 2);
        assert_eq!(graph.nodes[0].group, Some(1));
        assert_eq!(graph.edges[0].tips, [Tip::Triangle; 2]);
        assert_eq!(graph.edges[0].ends, ["1", "0..*"]);
        assert_eq!(graph.edges[1].tips, [Tip::Lollipop, Tip::None]);
        assert_eq!(graph.nodes.len(), 3);
        assert_eq!(graph.nodes[2].shape, Shape::Text);
    }

    #[test]
    fn errors_name_their_line() {
        let error = |source| drawn(source, 80, Charset::Boxes).unwrap_err();
        assert_eq!(
            error("classDiagram\nA <=> B"),
            "line 2: unknown relation `<=>`"
        );
        assert_eq!(
            error("classDiagram\nnote namespace"),
            "line 2: a note without a quoted text"
        );
        assert_eq!(
            error("classDiagram\nclass A {\n x"),
            "line 2: `{` isn't closed"
        );
        assert_eq!(error("classDiagram\n}"), "line 2: `}` without a `{`");
        assert!(error("classDiagram\n???").starts_with("line 2: unknown statement"));
        for garbage in [
            "class",
            "class `",
            "class A~",
            "A --",
            "<<",
            "note for",
            "namespace {",
        ] {
            let _ = drawn(&format!("classDiagram\n{garbage}"), 20, Charset::Boxes);
        }
    }

    #[test]
    fn a_drawing_in_ascii_and_narrow() {
        let source = "classDiagram\nclass 动物 {\n +int age\n +eat()\n}\n动物 <|-- Duck\n";
        let ascii = drawn(source, 40, Charset::Ascii).unwrap();
        assert!(ascii.chars().all(|c| c.is_ascii() || "动物".contains(c)));
        assert!(ascii.contains("| +int age |"), "{ascii}");
        assert!(drawn(source, 5, Charset::Boxes).unwrap().contains("Duck"));
    }
}
