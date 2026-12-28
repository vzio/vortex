//! The page of a type, a field or a variable: its life ([`vortex_codex::life`]) in rows, and what
//! the keys do on them.
//!
//! A row names something and says what that does with the type; the code beside is the place that
//! says so. `l` goes to what the row names, `Enter` to the place in the editor. A part that is long
//! or matters less is one closed row (`▸`) until `l` opens it, and `h` closes it again.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use vortex_codex::life::{Life, Line, Spot};
use vortex_codex::model::{Load, Model, NodeId, NodeKind, RelatedState, Relation};
use vortex_codex_layout::sections::{LifePart, Section, SectionKind, Text};
use vortex_view::Editor;

use super::super::beside::{hash, text_at};
use super::super::{Codex, KeyResult, Place, Sought};
use crate::codex::beside::{Code, Line as Said, Look, Subject};
use crate::codex::gather::life::Told;
use crate::codex::session::lives::Of;
use crate::codex::session::{self, Map, Session};

/// So few rows need no headings: each says itself what it does.
const FEW: usize = 5;
/// So many fields are one closed row.
const FIELDS: usize = 4;
/// So many rows of any part are one closed row, or the parts after it are never seen.
const MANY: usize = 24;
/// How many of what is in a closed row it names.
const NAMED: usize = 12;

/// The lives' pages.
#[derive(Default)]
pub(in crate::codex::screen) struct Lives {
    open: HashSet<(Of, LifePart)>,
    drawn: Option<Drawn>,
    /// The part that the cursor goes to once it is told.
    want: Option<LifePart>,
    /// The row that the cursor was on.
    last: Option<(Of, Key)>,
}

/// What tells a row from the others, in a life told again too.
type Key = (LifePart, Option<(PathBuf, usize)>);

/// A page as it was drawn last.
struct Drawn {
    of: Of,
    node: NodeId,
    life: Arc<Life>,
    rows: Vec<Vec<Row>>,
}

/// What a row stands for.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    Closed(LifePart),
    /// One of the life's lines.
    Line(usize),
    /// One of its places that nobody knows more of.
    Unknown(usize),
}

impl Drawn {
    fn row(&self, section: usize, index: usize) -> Option<&Row> {
        self.rows.get(section)?.get(index)
    }

    fn key(&self, row: &Row) -> Key {
        let place = |spot: &Spot| Some((spot.file.path.clone(), spot.at));
        match row {
            Row::Closed(part) => (*part, None),
            Row::Line(at) => {
                let line = &self.life.lines[*at];
                (line.part, place(&line.spot))
            }
            Row::Unknown(at) => (LifePart::Unknown, place(&self.life.unknown[*at])),
        }
    }

    fn part(&self, row: &Row) -> LifePart {
        self.key(row).0
    }

    /// The place that a row is about.
    fn spot(&self, row: &Row) -> Option<&Spot> {
        match row {
            Row::Closed(_) => None,
            Row::Line(at) => Some(&self.life.lines[*at].spot),
            Row::Unknown(at) => Some(&self.life.unknown[*at]),
        }
    }

    /// Where the row of `key` is now, or the first of its part.
    fn find(&self, key: &Key) -> Option<(usize, usize)> {
        let find = |is: &dyn Fn(&Row) -> bool| {
            let mut sections = self.rows.iter().enumerate();
            sections.find_map(|(section, rows)| Some((section, rows.iter().position(is)?)))
        };
        find(&|row| self.key(row) == *key).or_else(|| find(&|row| self.part(row) == key.0))
    }

    /// The first row of `part`, or, where there is none, the first after where it would be.
    fn first_of(&self, part: LifePart) -> Option<(usize, usize)> {
        let rows = self.rows.iter().enumerate();
        let mut rows = rows.filter_map(|(at, rows)| Some((at, self.part(rows.first()?))));
        rows.find(|(_, of)| *of >= part).map(|(at, _)| (at, 0))
    }
}

fn closed(part: LifePart, count: usize, said: &str) -> Section {
    let title = format!("▸ {}  {count}", part.heading());
    let text = Text::new(title, said);
    Section {
        title: Some(String::new()),
        ..Section::of_texts(SectionKind::Life(part), vec![text])
    }
}

/// `names`, each once.
fn listed<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let mut once: Vec<&str> = Vec::new();
    for name in names {
        if !once.contains(&name) {
            once.push(name);
        }
        if once.len() == NAMED {
            break;
        }
    }
    once.join(", ")
}

fn text_of(line: &Line, short: bool) -> Text {
    let mut said = line.note.clone();
    if short {
        let does = line.part.does();
        said = match said.is_empty() {
            true => does.to_string(),
            false => format!("{does}: {said}"),
        };
    }
    if line.by_name {
        said = match said.is_empty() {
            true => "by name only".to_string(),
            false => format!("by name only: {said}"),
        };
    }
    Text {
        title: line.name.clone(),
        line: said,
        by_name: line.by_name,
        ..Text::default()
    }
}

impl Lives {
    /// The sections of `told`, the life of `page`; the row that the cursor was on stays under it.
    fn draw(
        &mut self,
        (node, page): (NodeId, Of),
        (told, loading): (&Told, bool),
        cursor: &mut Option<super::super::TextAt>,
    ) -> Vec<Section> {
        // (nothing is said not to be there while more may come)
        let life = match loading || told.asking.is_some() {
            true => Arc::new(told.life.so_far()),
            false => told.life.clone(),
        };
        let last = self.last.take().filter(|(of, _)| *of == page);
        let on = match self.on(*cursor) {
            Some((drawn, row)) => Some(drawn.key(row)),
            // (its symbol is another node now)
            None => last.map(|(_, key)| key),
        };
        let is_open = |part: LifePart| self.open.contains(&(page.clone(), part));
        let parts = [
            LifePart::Has,
            LifePart::Made,
            LifePart::Kept,
            LifePart::Used,
            LifePart::Inside,
            LifePart::SeenToChange,
            LifePart::Put,
            LifePart::End,
            LifePart::Named,
            LifePart::Set,
            LifePart::Changed,
            LifePart::Lent,
            LifePart::Decides,
            LifePart::Read,
            LifePart::Outside,
            LifePart::Unknown,
            LifePart::Tests,
        ];
        let few = life.lines.len() + life.unknown.len() < FEW;
        let (mut sections, mut rows) = (Vec::new(), Vec::new());
        for part in parts {
            if part == LifePart::Unknown {
                let count = life.unknown.len();
                if count == 0 {
                    continue;
                }
                let server = told.server.as_deref().unwrap_or("the server");
                if !is_open(part) {
                    let title = format!("▸ +{count} by name");
                    let said = format!("unknown to {server}");
                    let mut section = closed(part, count, &said);
                    section.texts[0].title = title;
                    section.texts[0].by_name = true;
                    sections.push(section);
                    rows.push(vec![Row::Closed(part)]);
                    continue;
                }
                let texts = life.unknown.iter().map(|spot| Text {
                    title: spot.file.name_at(spot.at).to_string(),
                    line: format!("by name only: {}", spot.file.line_at(spot.at)),
                    by_name: true,
                    ..Text::default()
                });
                let mut section = Section::of_texts(SectionKind::Life(part), texts.collect());
                section.title = Some(format!("With this name, unknown to {server}"));
                sections.push(section);
                rows.push((0..count).map(Row::Unknown).collect());
                continue;
            }
            let lines = life.lines.iter().enumerate();
            let of: Vec<(usize, &Line)> = lines.filter(|(_, line)| line.part == part).collect();
            if of.is_empty() {
                continue;
            }
            let long = match part {
                LifePart::Has => of.len() > FIELDS && life.lines.len() > of.len(),
                LifePart::Named | LifePart::Tests => true,
                LifePart::Inside => of.len() > FIELDS,
                _ => of.len() > MANY && life.lines.len() > of.len(),
            };
            if long && !is_open(part) && !few {
                let said = listed(of.iter().map(|(_, line)| line.name.as_str()));
                sections.push(closed(part, of.len(), &said));
                rows.push(vec![Row::Closed(part)]);
                continue;
            }
            let texts = of.iter().map(|(_, line)| text_of(line, few)).collect();
            let mut section = Section::of_texts(SectionKind::Life(part), texts);
            section.title = few.then(String::new);
            let says = matches!(part, LifePart::SeenToChange | LifePart::End);
            let nothing = says && of.iter().all(|(_, line)| line.to.is_none());
            section.total = nothing.then_some(0);
            sections.push(section);
            rows.push(of.iter().map(|(at, _)| Row::Line(*at)).collect());
        }
        let of = page.clone();
        self.drawn = Some(Drawn {
            of,
            node,
            life,
            rows,
        });
        let drawn = self.drawn.as_ref().expect("just made");
        if let Some((section, index)) = on.and_then(|key| drawn.find(&key)) {
            *cursor = Some((node, section, index));
        }
        sections
    }

    /// The row that the cursor `at` is on.
    fn on(&self, at: Option<super::super::TextAt>) -> Option<(&Drawn, &Row)> {
        let (of, section, index) = at?;
        let drawn = self.drawn.as_ref().filter(|drawn| drawn.node == of)?;
        Some((drawn, drawn.row(section, index)?))
    }

    fn line(&self, at: Option<super::super::TextAt>) -> Option<&Line> {
        match self.on(at)? {
            (drawn, Row::Line(line)) => drawn.life.lines.get(*line),
            _ => None,
        }
    }
}

/// What is said over the rows of a life: that it isn't all told yet, or who can't tell.
fn note(
    told: Option<&Told>,
    loading: Option<String>,
    failed: bool,
    no_server: impl Fn() -> String,
) -> Option<String> {
    if let Some(server) = loading {
        return Some(format!("{server} still loads: more may come"));
    }
    let Some(told) = told else {
        return Some(match failed {
            true => "couldn't be told".to_string(),
            false => "loading...".to_string(),
        });
    };
    let server = told.server.as_deref().unwrap_or("the code");
    if let Some((answered, asked)) = told.asking {
        return Some(format!("asking {server}, {answered} of {asked}"));
    }
    match told.failed {
        _ if told.server.is_none() => {
            // (one may run that doesn't tell of references)
            let why = no_server();
            let why = why.strip_prefix("not supported\n");
            let why = why.unwrap_or("no language server");
            return Some(match told.life.is_common {
                true => format!("by name only, and a common one: {why}"),
                false => format!("by name only: {why}"),
            });
        }
        0 => {}
        1 => return Some(format!("{server} left 1 question unanswered")),
        failed => return Some(format!("{server} left {failed} questions unanswered")),
    }
    let life = &told.life;
    let empty = life.lines.is_empty() && life.unknown.is_empty();
    empty.then(|| "no place seen that names it".to_string())
}

impl Codex {
    /// The sections of a field but its life: where it and its type are defined.
    pub(super) fn field_sections(map: &Map, model: &Model, id: NodeId) -> Vec<Section> {
        let section = |(kind, relation)| {
            let mut items = Vec::new();
            for node in model.related_to(id, relation) {
                let node = map.to_graph.get(&node).copied();
                items.extend(node.filter(|node| !items.contains(node)));
            }
            // (its own type is what the page is in)
            items.retain(|&node| map.to_graph.get(&id) != Some(&node));
            Section::new(kind, items)
        };
        let kinds = [
            (SectionKind::Definition, Relation::Definition),
            (SectionKind::TypeDefinition, Relation::TypeDefinition),
        ];
        kinds.map(section).into()
    }

    /// The life of the focus in sections, what is said over them, and whether more may come;
    /// `None` where its language doesn't tell.
    pub(super) fn life_sections(
        &mut self,
        session: &Session,
        editor: &Editor,
    ) -> Option<(Vec<Section>, Option<String>, bool)> {
        let model = session.model.as_ref()?;
        let focus = self.place.focus;
        if !session.tells_life(model, focus) {
            return None;
        }
        let page: Of = (model.file_of(focus)?, model.symbol_path(focus)?);
        let told = session.life(&page);
        let file = model.file_of(focus).map(|file| model.path(file));
        let loading = session::loading_server(editor, file.as_deref());
        let state = model.related_state(focus, Relation::Life);
        let loads = loading.is_some();
        let failed = matches!(state, RelatedState::Failed(_));
        let more = loads || told.map_or(!failed, |told| told.asking.is_some());
        let note = note(told, loading, failed, || {
            let path = file.as_deref().unwrap_or(&model.root);
            session::no_server(editor, session.servers_started, path, "references")
        });
        if self.text.is_none() && self.place.cursor != focus {
            // on an entry of another section
            self.lives.last = None;
        }
        let sections = match told {
            Some(told) => {
                let node = (focus, page.clone());
                self.lives.draw(node, (told, loads), &mut self.text)
            }
            None => {
                self.lives.drawn = None;
                Vec::new()
            }
        };
        // where the cursor goes: the part that is waited for, else the first row
        if let Some(drawn) = &self.lives.drawn {
            let whole = told.is_some_and(|told| told.asking.is_none());
            if let Some(mut part) = self.lives.want {
                if part == LifePart::Set && drawn.life.has(LifePart::Kept) {
                    // (its server doesn't say that it is a type)
                    part = LifePart::Kept;
                }
                let there = drawn.first_of(part);
                let is_it = |(section, _): &(usize, usize)| {
                    let row = drawn.row(*section, 0);
                    row.is_some_and(|row| drawn.part(row) == part)
                };
                if let Some((section, index)) = there.filter(|at| whole || is_it(at)) {
                    self.text = Some((focus, section, index));
                }
                if whole || there.as_ref().is_some_and(is_it) {
                    self.lives.want = None;
                }
            }
            let waits = self.place.cursor == focus && self.want_section.is_none();
            if self.text.is_none() && waits && !drawn.rows.is_empty() {
                self.text = Some((focus, 0, 0));
            }
            if let Some((_, section, _)) = self.text {
                self.place.section = section;
            }
            let on = self.lives.on(self.text);
            self.lives.last = on.map(|(drawn, row)| (page, drawn.key(row)));
        }
        Some((sections, note, more))
    }

    /// The part of its life that the page opens at once it is told.
    pub(super) fn want_part(&mut self, part: LifePart) {
        self.lives.want = Some(part);
    }

    pub(in crate::codex::screen) fn is_on_life(&self) -> bool {
        self.lives.on(self.text).is_some()
    }

    /// Opens the closed row that the cursor is on. Returns whether it was on one.
    pub(super) fn open_part(&mut self) -> bool {
        let Some((drawn, Row::Closed(part))) = self.lives.on(self.text) else {
            return false;
        };
        let (of, part) = (drawn.of.clone(), *part);
        self.lives.open.insert((of, part));
        self.lives.want = Some(part);
        true
    }

    /// Closes the part that the cursor is in, if it was opened. Returns whether it was.
    pub(super) fn close_part(&mut self) -> bool {
        let Some((drawn, row)) = self.lives.on(self.text) else {
            return false;
        };
        let (of, part) = (drawn.of.clone(), drawn.part(row));
        if !self.lives.open.remove(&(of, part)) {
            return false;
        }
        self.lives.want = Some(part);
        true
    }

    /// `l` on a row: to what it names.
    pub(super) fn follow_row(&mut self, editor: &Editor) -> bool {
        let to = self.lives.line(self.text).and_then(|line| line.to.clone());
        let Some(to) = to else {
            return false;
        };
        self.go_to_place(editor, to.file.path.clone(), to.file.place(to.at))
    }

    /// To the page of what is defined at `at` of `path`. Returns whether it is another one.
    pub(super) fn go_to_place(&mut self, editor: &Editor, path: PathBuf, at: (u32, u32)) -> bool {
        let found = session::with(editor, |session| {
            let (model, map) = (session.model.as_ref()?, session.map.as_ref()?);
            let file = model.file(&path)?;
            let state = model.state(file).map(|state| &state.symbols);
            let ready = matches!(state, Some(Load::Ready { .. }));
            let symbol = model.symbol_on(file, at).filter(|_| ready);
            let symbol = symbol.filter(|symbol| map.to_graph.contains_key(symbol));
            Some((file, symbol))
        });
        let Some((file, symbol)) = found.flatten() else {
            return false;
        };
        let focus = symbol.unwrap_or(file);
        if focus == self.place.focus {
            return false;
        }
        self.follow(Place {
            focus,
            cursor: focus,
            section: 0,
            camera: None,
        });
        if symbol.is_none() {
            // once the symbols of its file are known
            self.cursor_at = Some((file, Sought::At(at)));
            self.inside = Some((None, file));
        }
        true
    }

    /// `u` and `d` on a row: to what it names, or, where that is this page, no further than here.
    /// Returns whether a page is there to lead on from.
    pub(super) fn lead_row(&mut self, editor: &Editor, users: bool) -> bool {
        if self.follow_row(editor) {
            return true;
        }
        if let Some(Row::Closed(_)) = self.lives.on(self.text).map(|(_, row)| row) {
            // (of the page itself: it names nothing of its own)
            let part = session::with(editor, |session| {
                Self::part_for(session, session.model.as_ref()?, self.place.focus, users)
            });
            self.lives.want = part.flatten();
        }
        false
    }

    /// `Enter` on a row: its place in the editor.
    pub(super) fn enter_row(&mut self) -> KeyResult {
        if self.open_part() {
            return KeyResult::Consumed;
        }
        let row = self.lives.on(self.text);
        let spot = row.and_then(|(drawn, row)| drawn.spot(row));
        match spot {
            Some(spot) => {
                let line = spot.file.place(spot.at).0;
                KeyResult::Open(spot.file.path.clone(), Some(line as usize))
            }
            None => KeyResult::Consumed,
        }
    }

    /// The node that the row under the cursor names, for the keys that take one: the Folio's, the
    /// Archive's. A row that names nothing of its own is about the page's.
    pub(super) fn life_node(&self, model: &Model) -> Option<NodeId> {
        let (drawn, _) = self.lives.on(self.text)?;
        let to = self.lives.line(self.text).and_then(|line| line.to.as_ref());
        let node = to.and_then(|to| {
            let file = model.file(&to.file.path)?;
            Some(model.symbol_on(file, to.file.place(to.at)).unwrap_or(file))
        });
        Some(node.unwrap_or(drawn.node))
    }

    /// The last line of the screen on a row: where its place is, and all that it says.
    pub(super) fn row_said(&self, model: &Model) -> Option<String> {
        let (drawn, row) = self.lives.on(self.text)?;
        let spot = drawn.spot(row)?;
        let path = &spot.file.path;
        let path = path.strip_prefix(&model.root).unwrap_or(path);
        let place = format!("{}:{}", path.display(), spot.file.place(spot.at).0 + 1);
        let line = self.lives.line(self.text);
        Some(match line.filter(|line| !line.note.is_empty()) {
            Some(line) => format!("{place}  {}: {}", line.name, line.note),
            None => place,
        })
    }

    /// What stands beside a row: the code around its place, that line marked; beside a closed one,
    /// what is in it.
    pub(in crate::codex::screen) fn row_subject(
        &self,
        editor: &Editor,
        session: &Session,
        model: &Model,
    ) -> Option<(String, u64, Subject)> {
        let (drawn, row) = self.lives.on(self.text)?;
        if let Some(spot) = drawn.spot(row) {
            let file = text_at(editor, session.looks, spot.file.path.clone());
            let line = spot.file.place(spot.at).0;
            let what = format!("{:?} {} {line}", drawn.of, spot.file.path.display());
            let code = Code {
                lines: (0, 0),
                callable: false,
                name: 0,
                marks: vec![line],
                members: Vec::new(),
                place: true,
                file,
            };
            let stamp = hash((code.file.stamp, &code.marks));
            return Some((what, stamp, Subject::Code(code)));
        }
        let part = drawn.part(row);
        if part == LifePart::Has {
            // the declaration itself says it best
            return None;
        }
        let mut lines = Vec::new();
        if part == LifePart::Unknown {
            let said = "The name is written in these places too, and the language server doesn't \
                        say what it means there: it may be this one, or something else with the \
                        name.";
            lines.push(Said::said(said, Look::Plain));
            lines.push(Said::default());
        }
        let of_part = |line: &&Line| line.part == part;
        let named = drawn.life.lines.iter().filter(of_part);
        let named = named.map(|line| (line.name.as_str(), &line.spot));
        let unknown = drawn
            .life
            .unknown
            .iter()
            .filter(|_| part == LifePart::Unknown);
        let unknown = unknown.map(|spot| (spot.file.name_at(spot.at), spot));
        for (name, spot) in named.chain(unknown) {
            let path = &spot.file.path;
            let path = path.strip_prefix(&model.root).unwrap_or(path);
            let place = format!("{}:{}", path.display(), spot.file.place(spot.at).0 + 1);
            lines.push(Said::said(name.to_string(), Look::Plain));
            lines.push(Said::said(format!("  {place}"), Look::Dim));
        }
        let what = format!("{:?} {part:?}", drawn.of);
        Some((what, hash(lines.len()), Subject::Said(lines)))
    }

    /// The part of its life that `u` and `d` lead to at `node`, where its page is one.
    pub(super) fn part_for(
        session: &Session,
        model: &Model,
        node: NodeId,
        users: bool,
    ) -> Option<LifePart> {
        let is_type =
            matches!(model.node(node).kind, NodeKind::Type) || model.node(node).what.has_members();
        if !session.tells_life(model, node) {
            return None;
        }
        Some(match (is_type, users) {
            (true, true) => LifePart::Kept,
            (true, false) => LifePart::Has,
            (false, true) => LifePart::Set,
            (false, false) => return None,
        })
    }
}
