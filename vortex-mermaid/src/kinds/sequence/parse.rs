//! Reading sequence diagrams.

use std::collections::HashMap;

use crate::graph::{Stroke, Tip};
use crate::source::{after_word, uncommented, without_descriptions, Source};
use crate::{text, Error};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Participant {
    pub label: Vec<String>,
    pub is_actor: bool,
    /// The box around it, of [`Sequence::boxes`].
    pub boxed: Option<usize>,
    /// It appears with a message, not at the start.
    pub is_created: bool,
}

/// The end of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Head {
    pub tip: Tip,
    /// `-)`: the sender doesn't wait.
    pub open: bool,
    /// `()`: a circle on the lifeline.
    pub circle: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub from: usize,
    pub to: usize,
    pub stroke: Stroke,
    pub heads: [Head; 2],
    pub label: Vec<String>,
    /// The participant it creates.
    pub creates: Option<usize>,
    /// The participant that ends with it.
    pub destroys: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    Left(usize),
    Right(usize),
    Over(usize, usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Message(Message),
    Note(Beside, Vec<String>),
    Activate(usize),
    Deactivate(usize),
    /// A block: its word and what it says; `rect` has no frame.
    Open(&'static str, Vec<String>),
    /// Its next part.
    Part(&'static str, Vec<String>),
    Close,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sequence {
    pub title: Vec<String>,
    pub participants: Vec<Participant>,
    pub boxes: Vec<Vec<String>>,
    pub items: Vec<Item>,
}

struct Parser {
    out: Sequence,
    index: HashMap<String, usize>,
    /// The blocks open: their words and lines. A `box` too.
    open: Vec<(&'static str, usize)>,
    in_box: Option<usize>,
    numbering: Option<(f64, f64)>,
    creates: Option<(usize, usize)>,
    destroys: Option<(usize, usize)>,
    active: Vec<usize>,
}

const BLOCKS: &[&str] = &[
    "loop", "alt", "opt", "par_over", "par", "critical", "break", "rect",
];
/// The words that begin the next part, and the block they are of.
const PARTS: &[(&str, &str)] = &[("else", "alt"), ("and", "par"), ("option", "critical")];

/// The arrows, longest first: what they look like, whether dotted, the tips at both ends.
fn arrows() -> impl Iterator<Item = (String, bool, [Head; 2])> {
    let tip = |tip: Tip| Head {
        tip,
        ..Head::default()
    };
    let (none, arrow) = (tip(Tip::None), tip(Tip::Arrow));
    let open = Head {
        open: true,
        ..arrow
    };
    let shapes = [
        ("<<", ">>", [arrow, arrow]),
        ("", ">>", [none, arrow]),
        ("", "|\\", [none, arrow]),
        ("", "|/", [none, arrow]),
        ("", "\\\\", [none, arrow]),
        ("", "//", [none, arrow]),
        ("/|", "", [arrow, none]),
        ("\\|", "", [arrow, none]),
        ("//", "", [arrow, none]),
        ("\\\\", "", [arrow, none]),
        ("", "x", [none, tip(Tip::Cross)]),
        ("", ")", [none, open]),
        ("", ">", [none, none]),
    ];
    [true, false].into_iter().flat_map(move |dotted| {
        shapes.into_iter().map(move |(before, after, heads)| {
            let line = if dotted { "--" } else { "-" };
            (format!("{before}{line}{after}"), dotted, heads)
        })
    })
}

pub fn parse(source: &Source) -> Result<Sequence, Error> {
    let mut parser = Parser {
        out: Sequence {
            title: source.title.clone(),
            ..Sequence::default()
        },
        index: HashMap::new(),
        open: Vec::new(),
        in_box: None,
        numbering: None,
        creates: None,
        destroys: None,
        active: Vec::new(),
    };
    let arrows: Vec<_> = arrows().collect();
    let lines = source.statements().map(|(at, line)| (at, line.to_string()));
    let mut lines = without_descriptions(lines).into_iter().peekable();
    while let Some((number, mut line)) = lines.next() {
        // `participant A@{` may go on for lines
        while line.contains("@{") && !line.contains('}') {
            let Some((_, next)) = lines.next_if(|(at, _)| *at < number + 20) else {
                break;
            };
            line.push(' ');
            line.push_str(&next);
        }
        let line = uncommented(&line).trim().trim_end_matches(';').trim_end();
        for statement in statements(line, &arrows) {
            if !statement.is_empty() {
                parser.statement(number, statement, &arrows)?;
            }
        }
    }
    if let Some((word, line)) = parser.open.pop() {
        return Err(Error::at(line, format!("`{word}` without its `end`")));
    }
    if let Some((_, line)) = parser.creates.or(parser.destroys) {
        return Err(Error::at(
            line,
            "no message creates or ends this participant",
        ));
    }
    Ok(parser.out)
}

type Arrows = [(String, bool, [Head; 2])];

/// The statements of a line: `;` separates them where another message follows, else it is text.
fn statements<'a>(line: &'a str, arrows: &Arrows) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (at, _) in line.match_indices(';') {
        let rest = line[at + 1..].trim_start();
        let word = rest.split_whitespace().next().unwrap_or("");
        let follows = find_arrow(rest, arrows).is_some_and(|(at, _)| rest[at..].contains(':'))
            || word.eq_ignore_ascii_case("end");
        if follows {
            out.push(line[start..at].trim());
            start = at + 1;
        }
    }
    out.push(line[start..].trim());
    out
}

/// The first arrow of a statement, before its text: where it is, and which.
fn find_arrow(line: &str, arrows: &Arrows) -> Option<(usize, usize)> {
    let end = line.find(':').unwrap_or(line.len());
    line[..end].char_indices().find_map(|(at, c)| {
        if !"<-/\\".contains(c) || at == 0 {
            return None;
        }
        let rest = &line[at..end];
        (0..arrows.len())
            .filter(|&arrow| rest.starts_with(arrows[arrow].0.as_str()))
            .max_by_key(|&arrow| (arrows[arrow].0.len(), std::cmp::Reverse(arrow)))
            .map(|arrow| (at, arrow))
    })
}

/// The text of a message or a note, without `wrap:` and `nowrap:`.
fn said(text: &str) -> Vec<String> {
    let text = text.trim();
    let bare = text.strip_prefix(':').unwrap_or(text);
    for word in ["wrap:", "nowrap:"] {
        if let Some(rest) = bare.strip_prefix(word) {
            return text::label(rest);
        }
    }
    text::label(text)
}

impl Parser {
    fn statement(&mut self, line: usize, text: &str, arrows: &Arrows) -> Result<(), Error> {
        let word_end = text
            .find(|c: char| c.is_whitespace() || c == ':')
            .unwrap_or(text.len());
        let word = text[..word_end].to_ascii_lowercase();
        let rest = text[word_end..].trim_start();
        // a name may be a word of the language: `end->>A`
        let is_message = find_arrow(text, arrows).is_some_and(|(at, _)| {
            text[at..].contains(':') && (rest.is_empty() || !is_keyword(&word))
        });
        if is_message {
            return self.message(line, text, arrows);
        }
        match word.as_str() {
            "participant" | "actor" => {
                self.participant(line, rest, word == "actor")?;
            }
            "create" => {
                let kind = rest.split_whitespace().next().unwrap_or("");
                let is_actor = kind.eq_ignore_ascii_case("actor");
                if !is_actor && !kind.eq_ignore_ascii_case("participant") {
                    return Err(Error::at(line, "`create` needs a participant or an actor"));
                }
                let at = self.participant(line, rest[kind.len()..].trim_start(), is_actor)?;
                self.out.participants[at].is_created = true;
                self.creates = Some((at, line));
            }
            "destroy" => {
                let at = self.name(rest);
                self.destroys = Some((at, line));
            }
            "activate" => {
                let at = self.name(rest);
                self.active[at] += 1;
                self.out.items.push(Item::Activate(at));
            }
            "deactivate" => {
                let at = self.name(rest);
                self.deactivate(line, at)?;
            }
            "note" => self.note(line, rest)?,
            "autonumber" => {
                let mut numbers = rest.split_whitespace().map(str::parse::<f64>);
                self.numbering = match (rest, numbers.next(), numbers.next()) {
                    ("off", ..) => None,
                    ("", ..) => Some((1.0, 1.0)),
                    (_, Some(Ok(start)), None) => Some((start, 1.0)),
                    (_, Some(Ok(start)), Some(Ok(step))) => Some((start, step)),
                    _ => return Err(Error::at(line, "`autonumber` needs numbers")),
                };
            }
            "title" => self.out.title = text::label(rest.trim_start_matches(':')),
            "box" => {
                if self.in_box.is_some() {
                    return Err(Error::at(line, "a box in a box"));
                }
                self.in_box = Some(self.out.boxes.len());
                self.out.boxes.push(text::label(without_color(rest)));
                self.open.push(("box", line));
            }
            "end" if rest.is_empty() => match self.open.pop() {
                Some(("box", _)) => self.in_box = None,
                Some(_) => self.out.items.push(Item::Close),
                None => return Err(Error::at(line, "`end` without a block")),
            },
            "acctitle" | "accdescr" | "link" | "links" | "properties" | "details" => {}
            word => {
                if let Some(block) = BLOCKS.iter().find(|&&block| block == word) {
                    let label = if *block == "rect" {
                        Vec::new()
                    } else {
                        said(rest)
                    };
                    self.open.push((block, line));
                    self.out.items.push(Item::Open(block, label));
                } else if let Some((part, of)) = PARTS.iter().find(|(part, _)| *part == word) {
                    let open = self.open.last().map(|(block, _)| *block);
                    if !open.is_some_and(|open| open.starts_with(of)) {
                        return Err(Error::at(line, format!("`{part}` without `{of}`")));
                    }
                    self.out.items.push(Item::Part(part, said(rest)));
                } else {
                    return self.message(line, text, arrows);
                }
            }
        }
        Ok(())
    }

    fn deactivate(&mut self, line: usize, at: usize) -> Result<(), Error> {
        if self.active[at] == 0 {
            let label = self.out.participants[at].label.join(" ");
            return Err(Error::at(line, format!("`{label}` isn't active")));
        }
        self.active[at] -= 1;
        self.out.items.push(Item::Deactivate(at));
        Ok(())
    }

    fn name(&mut self, id: &str) -> usize {
        let id = id.trim();
        if let Some(&at) = self.index.get(id) {
            return at;
        }
        let at = self.out.participants.len();
        self.index.insert(id.to_string(), at);
        self.active.push(0);
        self.out.participants.push(Participant {
            label: text::label(id),
            ..Participant::default()
        });
        at
    }

    /// `A`, `A as Label`, `A@{ "type": "database" } as Label`.
    fn participant(&mut self, line: usize, text: &str, is_actor: bool) -> Result<usize, Error> {
        let (id, alias) = match text.split_once(" as ") {
            Some((id, alias)) => (id, Some(alias)),
            None => (text, None),
        };
        let (id, config) = match id.split_once("@{") {
            Some((id, config)) => (id.trim(), config),
            None => (id.trim(), ""),
        };
        if id.is_empty() {
            return Err(Error::at(line, "a participant without a name"));
        }
        let at = self.name(id);
        if let Some(boxed) = self.in_box {
            self.out.participants[at].boxed.get_or_insert(boxed);
        }
        let participant = &mut self.out.participants[at];
        let value = |key: &str| {
            let rest = config
                .split_once(&format!("\"{key}\""))?
                .1
                .split_once(':')?
                .1;
            let rest = rest.trim_start().strip_prefix('"')?;
            Some(rest[..rest.find('"')?].to_string())
        };
        participant.is_actor |= is_actor || value("type").as_deref() == Some("actor");
        if let Some(alias) = alias.map(str::to_string).or_else(|| value("alias")) {
            participant.label = text::label(&alias);
        }
        Ok(at)
    }

    /// `right of A: text`, `over A,B: text`.
    fn note(&mut self, line: usize, rest: &str) -> Result<(), Error> {
        let Some((place, text)) = rest.split_once(':') else {
            return Err(Error::at(line, "a note without a text"));
        };
        let beside = if let Some(name) = after_word(place, "right of") {
            Beside::Right(self.name(name))
        } else if let Some(name) = after_word(place, "left of") {
            Beside::Left(self.name(name))
        } else if let Some(names) = after_word(place, "over") {
            let mut names = names
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty());
            let Some(first) = names.next() else {
                return Err(Error::at(line, "a note over nobody"));
            };
            let first = self.name(first);
            let last = names.next_back().map_or(first, |name| self.name(name));
            Beside::Over(first.min(last), first.max(last))
        } else {
            let place: String = place.chars().take(24).collect();
            return Err(Error::at(
                line,
                format!("a note is `left of`, `right of` or `over`, not `{place}`"),
            ));
        };
        self.out.items.push(Item::Note(beside, said(text)));
        Ok(())
    }

    fn message(&mut self, line: usize, statement: &str, arrows: &Arrows) -> Result<(), Error> {
        let Some((at, arrow)) = find_arrow(statement, arrows) else {
            let head = statement.split(':').next().unwrap_or(statement);
            let token = head
                .split(|c: char| !"-=<>.~|/\\".contains(c))
                .find(|run| run.len() >= 2);
            return Err(match token {
                Some(token) => Error::at(line, format!("unknown arrow {token}")),
                None => {
                    let text: String = statement.chars().take(32).collect();
                    Error::at(line, format!("unexpected `{text}`"))
                }
            });
        };
        let (token, dotted, mut heads) = arrows[arrow].clone();
        let mut from = statement[..at].trim_end();
        let rest = statement[at + token.len()..].trim_start();
        if let Some(name) = from.strip_suffix("()") {
            heads[0].circle = true;
            from = name.trim_end();
        }
        let mut rest = match rest.strip_prefix("()") {
            Some(rest) => {
                heads[1].circle = true;
                rest.trim_start()
            }
            None => rest,
        };
        let mark = rest.chars().next().filter(|c| "+-".contains(*c));
        if mark.is_some() {
            rest = rest[1..].trim_start();
        }
        let (to, text) = rest.split_once(':').unwrap_or((rest, ""));
        let to = to.trim();
        if from.is_empty() || to.is_empty() {
            return Err(Error::at(
                line,
                format!("`{token}` needs a name on both sides"),
            ));
        }
        if to.starts_with(['-', '>', '<', '=']) {
            return Err(Error::at(
                line,
                format!(
                    "unknown arrow {token}{}",
                    to.split(char::is_alphanumeric).next().unwrap_or("")
                ),
            ));
        }
        let from = self.name(from);
        let to = self.name(to);
        let mut label = said(text);
        if let Some((number, step)) = &mut self.numbering {
            let shown = format!("{}.", (*number * 1000.0).round() / 1000.0);
            *number += *step;
            match label.first_mut() {
                Some(first) => *first = format!("{shown} {first}"),
                None => label.push(shown),
            }
        }
        let take = |pending: &mut Option<(usize, usize)>| {
            pending
                .take_if(|(at, _)| *at == from || *at == to)
                .map(|(at, _)| at)
        };
        let message = Message {
            from,
            to,
            stroke: if dotted {
                Stroke::Dotted
            } else {
                Stroke::Light
            },
            heads,
            label,
            creates: take(&mut self.creates),
            destroys: take(&mut self.destroys),
        };
        self.out.items.push(Item::Message(message));
        match mark {
            Some('+') => {
                self.active[to] += 1;
                self.out.items.push(Item::Activate(to));
            }
            Some('-') => self.deactivate(line, from)?,
            _ => {}
        }
        Ok(())
    }
}

fn is_keyword(word: &str) -> bool {
    [
        "participant",
        "actor",
        "create",
        "destroy",
        "activate",
        "deactivate",
        "note",
        "autonumber",
        "title",
        "box",
        "link",
        "links",
        "properties",
        "details",
        "acctitle",
        "accdescr",
    ]
    .contains(&word)
        || BLOCKS.contains(&word)
        || PARTS.iter().any(|(part, _)| *part == word)
}

/// The title of a box, after its colour.
fn without_color(text: &str) -> &str {
    let lower = text.to_ascii_lowercase();
    if ["rgb", "hsl"].iter().any(|start| lower.starts_with(start)) {
        return text.split_once(')').map_or("", |(_, rest)| rest.trim());
    }
    let word = text.split_whitespace().next().unwrap_or("");
    if word.starts_with('#') || is_color(&word.to_ascii_lowercase()) {
        return text[word.len()..].trim();
    }
    text
}

/// Whether `word` is a colour of CSS.
fn is_color(word: &str) -> bool {
    const WHOLE: &str = " aqua aquamarine azure beige bisque black blanchedalmond blueviolet \
        burlywood chartreuse chocolate coral cornsilk crimson cyan firebrick fuchsia gainsboro \
        gold goldenrod greenyellow honeydew hotpink indianred indigo ivory khaki lavender \
        lavenderblush lawngreen lemonchiffon lime limegreen linen magenta maroon midnightblue \
        mintcream mistyrose moccasin navy oldlace olive olivedrab orangered orchid papayawhip \
        peachpuff peru pink plum powderblue purple rebeccapurple rosybrown royalblue saddlebrown \
        salmon sandybrown seagreen seashell sienna silver skyblue slateblue slategray slategrey \
        snow springgreen steelblue tan teal thistle tomato transparent turquoise violet wheat \
        whitesmoke yellowgreen ";
    const PLAIN: &[&str] = &[
        "blue", "green", "gray", "grey", "red", "orange", "yellow", "white", "brown",
    ];
    let base = [
        "light",
        "dark",
        "medium",
        "deep",
        "pale",
        "dim",
        "dodger",
        "cadet",
        "floral",
        "ghost",
        "navajo",
        "forest",
        "alice",
        "cornflower",
        "antique",
    ]
    .iter()
    .find_map(|shade| word.strip_prefix(shade))
    .unwrap_or(word);
    PLAIN.contains(&base)
        || (!word.is_empty() && WHOLE.contains(&format!(" {word} ")))
        || (base.len() < word.len() && WHOLE.contains(&format!(" {base} ")))
}
