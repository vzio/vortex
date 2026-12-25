//! ROUGH, design C, a reduction: the table of contents. One column that unfolds where it stands:
//! the repository in its own words, its folders, files, symbols, and what a symbol is connected
//! to. Each line says what the thing is for. No columns, no numbers to type, no empty section.

use std::collections::HashSet;

use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_codex_layout::sections::SectionKind;
use vortex_codex_layout::Graph;
use vortex_view::{input::KeyEvent, keyboard::KeyCode, Editor};

use super::page::{related, whole, Page};
use super::said::{children, root_name, short, starts, symbols, width, wrap, Ink};
use super::{describe, Codex, KeyResult, Place};
use crate::codex::session::{self, Map, Session};

pub const CONTROL: bool = false;

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Node,
    /// The other end of a relation, or a place where the program starts.
    Link(String),
    /// A relation, folded or not: its name, what it lists.
    Group(String, Vec<NodeId>),
    /// Files that are no code.
    Others(Vec<NodeId>),
    /// Text.
    Say(String, Ink),
}

#[derive(Debug, Clone)]
struct Row {
    key: String,
    id: Option<NodeId>,
    depth: usize,
    kind: Kind,
    open: bool,
}

impl Row {
    fn stops(&self) -> bool {
        !matches!(self.kind, Kind::Say(..))
    }
}

#[derive(Default)]
pub struct Design {
    open: HashSet<String>,
    rows: Vec<Row>,
    at: String,
    index: usize,
    scroll: usize,
    height: usize,
    seen: Option<NodeId>,
}

impl Codex {
    fn say(&mut self, rows: &mut Vec<Row>, paragraphs: &[String], depth: usize, wide: usize, most: usize, ink: Ink) {
        let mut lines = Vec::new();
        for paragraph in paragraphs {
            lines.extend(wrap(paragraph, wide.saturating_sub(depth * 2 + 6).min(96)));
        }
        let cut = lines.len() > most;
        lines.truncate(most);
        if let (true, Some(last)) = (cut, lines.last_mut()) {
            last.push('…');
        }
        for line in lines {
            rows.push(Row { key: String::new(), id: None, depth, kind: Kind::Say(line, ink), open: false });
        }
    }

    fn group(&mut self, rows: &mut Vec<Row>, session: &Session, editor: &Editor, id: NodeId, kind: SectionKind, name: &str, depth: usize) {
        let (Some(model), Some(map)) = (&session.model, &session.map) else { return };
        let found = related(map, id, kind);
        let key = format!("{} :: {name}", whole(model, id));
        if found.is_empty() {
            let why = Self::why(session, editor, id, kind);
            if why != "none" {
                // one line says it for all that wait for the same
                let end = format!(": {why}");
                match rows.last_mut() {
                    Some(Row { kind: Kind::Say(text, _), depth: at, .. }) if *at == depth && text.ends_with(&end) => {
                        *text = format!("{}, {name}{end}", text.trim_end_matches(&end));
                    }
                    _ => self.say(rows, &[format!("{name}{end}")], depth, 200, 1, Ink::Dim),
                }
            }
            return;
        }
        let open = self.design.open.contains(&key);
        let ids: Vec<NodeId> = found.iter().map(|(id, _)| *id).collect();
        rows.push(Row { key: key.clone(), id: Some(id), depth, kind: Kind::Group(name.into(), ids), open });
        if open {
            for (one, label) in found {
                let link = format!("{key} :: {}", whole(model, one));
                rows.push(Row { key: link, id: Some(one), depth: depth + 1, kind: Kind::Link(label.unwrap_or_default()), open: false });
            }
        }
    }

    fn below(&mut self, rows: &mut Vec<Row>, session: &Session, editor: &Editor, id: NodeId, depth: usize, wide: usize) {
        let (Some(model), Some(map)) = (&session.model, &session.map) else { return };
        let node = model.node(id);
        let path = model.root.join(model.path(id));
        let mut list = Vec::new();
        match node.kind {
            NodeKind::Repo | NodeKind::Folder => {
                let Some(&at) = map.to_graph.get(&id) else { return };
                if id != Model::ROOT {
                    if let Some(said) = self.said.folder(&path) {
                        self.say(rows, &said.clone(), depth, wide, 3, Ink::Text);
                    }
                }
                let (code, other) = children(map, at);
                list.extend(code.iter().filter_map(|id| map.to_model.get(id).copied()));
                for one in list {
                    self.node_row(rows, session, editor, one, depth, wide);
                }
                let other: Vec<NodeId> = other.iter().filter_map(|id| map.to_model.get(id).copied()).collect();
                if !other.is_empty() {
                    let key = format!("{} :: others", whole(model, id));
                    let open = self.design.open.contains(&key);
                    rows.push(Row { key, id: Some(id), depth, kind: Kind::Others(other.clone()), open });
                    if open {
                        for one in other {
                            self.node_row(rows, session, editor, one, depth + 1, wide);
                        }
                    }
                }
            }
            NodeKind::File { .. } => {
                let head = self.said.head(&path);
                self.say(rows, &head, depth, wide, 6, Ink::Text);
                let (list, out) = symbols(model, map, id);
                let none = list.is_empty();
                for one in list {
                    self.node_row(rows, session, editor, one, depth, wide);
                }
                if out > 0 {
                    self.say(rows, &[format!("and {out} one-line definitions")], depth, wide, 1, Ink::Dim);
                } else if none {
                    self.say(rows, &["no symbols".into()], depth, wide, 1, Ink::Dim);
                }
                self.group(rows, session, editor, id, SectionKind::ImportedBy, "used by", depth);
                self.group(rows, session, editor, id, SectionKind::Imports, "uses", depth);
                self.group(rows, session, editor, id, SectionKind::Dependencies, "packages", depth);
                self.group(rows, session, editor, id, SectionKind::ChangesWith, "changes with", depth);
            }
            NodeKind::Dependency => {
                self.group(rows, session, editor, id, SectionKind::ImportedBy, "used by", depth);
                self.group(rows, session, editor, id, SectionKind::Used, "parts used", depth);
            }
            _ => {
                if let Some(span) = node.span {
                    let over = self.said.over(&path, span.start.0 as usize);
                    self.say(rows, &over, depth, wide, 8, Ink::Text);
                    let from = self.said.begins(&path, span.start.0 as usize);
                    let text = self.said.text(&path);
                    let mut signature = String::new();
                    for line in text.iter().skip(from).take(12) {
                        signature.push_str(line.trim());
                        signature.push(' ');
                        if line.trim_end().ends_with(['{', ';', ':']) || line.contains("=> ") {
                            break;
                        }
                    }
                    self.say(rows, &[signature], depth, wide, 3, Ink::Dim);
                }
                let (list, _) = symbols(model, map, id);
                let has = !list.is_empty();
                for one in list {
                    self.node_row(rows, session, editor, one, depth, wide);
                }
                self.group(rows, session, editor, id, SectionKind::Callers, "called by", depth);
                self.group(rows, session, editor, id, SectionKind::Callees, "calls", depth);
                if node.interface {
                    self.group(rows, session, editor, id, SectionKind::Implementations, "implemented by", depth);
                }
                if has || !matches!(node.kind, NodeKind::Member { callable: true }) {
                    self.group(rows, session, editor, id, SectionKind::References, "used in", depth);
                }
            }
        }
    }

    fn node_row(&mut self, rows: &mut Vec<Row>, session: &Session, editor: &Editor, id: NodeId, depth: usize, wide: usize) {
        let Some(model) = &session.model else { return };
        let key = whole(model, id);
        let open = self.design.open.contains(&key);
        rows.push(Row { key, id: Some(id), depth, kind: Kind::Node, open });
        if open {
            self.below(rows, session, editor, id, depth + 1, wide);
        }
    }

    /// Unfolds what is above `id`, and puts the cursor on it.
    fn reveal(&mut self, model: &Model, map: &Map, id: NodeId) {
        let mut up = model.node(id).parent;
        while let Some(at) = up {
            self.design.open.insert(whole(model, at));
            // (an entry of the map can have another parent: methods of an `impl` block)
            up = model.node(at).parent;
        }
        if let Some(at) = map.to_graph.get(&id) {
            for up in map.graph.ancestors(*at) {
                if up != *at {
                    if let Some(&up) = map.to_model.get(&up) {
                        self.design.open.insert(whole(model, up));
                        let node = map.graph.node(*map.to_graph.get(&up).unwrap_or(&Graph::ROOT));
                        let _ = node;
                        self.design.open.insert(format!("{} :: others", whole(model, up)));
                    }
                }
            }
        }
        self.design.at = whole(model, id);
        // the lists of other files opened only where they hold it
        let keys: Vec<String> = self.design.open.iter().filter(|key| key.ends_with(" :: others")).cloned().collect();
        for key in keys {
            let folder = key.trim_end_matches(" :: others");
            let holds = map.graph.find(folder).or((folder == root_name(map)).then_some(Graph::ROOT)).is_some_and(|folder| {
                let others = children(map, folder).1;
                others.iter().any(|&other| map.to_graph.get(&id).is_some_and(|&id| map.graph.contains(other, id)))
            });
            if !holds {
                self.design.open.remove(&key);
            }
        }
        // what a search leads to is unfolded too
        self.design.open.insert(whole(model, id));
    }

    pub(super) fn update_design(&mut self, session: &mut Session, editor: &Editor, wide: usize, height: usize) -> Option<String> {
        session.want_history();
        let (shown, now) = {
            let session: &Session = session;
            let (model, map) = (session.model.as_ref()?, session.map.as_ref()?);
            if self.design.seen != Some(self.place.cursor) {
                if self.place.cursor != Model::ROOT {
                    self.reveal(model, map, self.place.cursor);
                }
                self.design.seen = Some(self.place.cursor);
            }
            let mut rows = Vec::new();
            // the repository in its own words
            if let Some(said) = self.said.folder(&model.root.clone()) {
                self.say(&mut rows, &said[..said.len().min(2)], 0, wide, 5, Ink::Text);
                rows.push(Row { key: String::new(), id: None, depth: 0, kind: Kind::Say(String::new(), Ink::Dim), open: false });
            }
            let entries = starts(map);
            if !entries.is_empty() {
                self.say(&mut rows, &["it starts in".into()], 0, wide, 1, Ink::Heading);
                for id in entries.iter().take(4).filter_map(|id| map.to_model.get(id).copied()) {
                    rows.push(Row { key: format!("start :: {}", whole(model, id)), id: Some(id), depth: 0, kind: Kind::Link(String::new()), open: false });
                }
                self.say(&mut rows, &["it is made of".into()], 0, wide, 1, Ink::Heading);
            }
            let first = rows.len();
            self.below(&mut rows, session, editor, Model::ROOT, 0, wide);
            if self.design.at.is_empty() {
                self.design.index = first;
            } else if let Some(at) = rows.iter().position(|row| row.key == self.design.at) {
                self.design.index = at;
            }
            self.design.index = self.design.index.min(rows.len().saturating_sub(1));
            while self.design.index > 0 && !rows[self.design.index].stops() {
                self.design.index -= 1;
            }
            let at = self.design.index;
            if let Some(row) = rows.get(at) {
                self.design.at = row.key.clone();
            }
            // what is unfolded shows with it
            let end = (at + 1..rows.len()).find(|&next| rows[next].depth <= rows[at].depth && rows[next].stops()).unwrap_or(rows.len());
            let want = (end - at).min(height * 2 / 3).max(3);
            if at + want > self.design.scroll + height {
                self.design.scroll = at + want - height;
            }
            if at < self.design.scroll + 2 {
                self.design.scroll = at.saturating_sub(2);
            }
            if at <= first {
                self.design.scroll = if at + want <= height { 0 } else { self.design.scroll };
            }
            self.design.scroll = self.design.scroll.min(rows.len().saturating_sub(height));
            let mut page = Page::default();
            let mut shown = Vec::new();
            let scroll = self.design.scroll;
            for (y, (index, row)) in rows.iter().enumerate().skip(scroll).take(height).enumerate() {
                let x = 1 + row.depth * 2;
                if index == at {
                    page.marks.push((0, y, wide, true));
                }
                let sign = match (&row.kind, row.open) {
                    (Kind::Say(..), _) => "",
                    (Kind::Link(_), _) => "→ ",
                    (_, true) => "▾ ",
                    _ => "▸ ",
                };
                page.put(x, y, sign, 2, Ink::Key);
                match &row.kind {
                    Kind::Say(text, ink) => {
                        page.put(x + if *ink == Ink::Heading { 0 } else { 2 }, y, text, wide.saturating_sub(x + 3), *ink);
                    }
                    Kind::Group(name, ids) => {
                        let names: Vec<&str> = ids.iter().take(12).map(|&id| model.node(id).name.as_str()).collect();
                        let end = page.put(x + 2, y, &format!("{name} {}", ids.len()), 24, Ink::Heading);
                        page.put(end + 2, y, &names.join(", "), wide.saturating_sub(end + 4), Ink::Dim);
                    }
                    Kind::Others(ids) => {
                        let names: Vec<&str> = ids.iter().take(20).map(|&id| model.node(id).name.as_str()).collect();
                        let end = page.put(x + 2, y, &format!("{} other", ids.len()), 24, Ink::Dim);
                        page.put(end + 2, y, &names.join(", "), wide.saturating_sub(end + 4), Ink::Dim);
                    }
                    Kind::Link(label) => {
                        let id = row.id?;
                        shown.push(id);
                        let node = model.node(id);
                        let end = page.put(x + 2, y, &node.name, 36, Ink::Name);
                        let mut place = model.path(id).display().to_string();
                        if matches!(node.kind, NodeKind::File { .. }) {
                            place = model.path(id).parent().map(|path| path.display().to_string()).unwrap_or_default();
                        }
                        let end = page.put(end + 2, y, &format!("{place} {label}"), wide.saturating_sub(end + 4), Ink::Dim);
                        let (said, own) = self.said.purpose(session, id);
                        if own {
                            page.put(end + 2, y, &said, wide.saturating_sub(end + 3), Ink::Text);
                        }
                    }
                    Kind::Node => {
                        let id = row.id?;
                        shown.push(id);
                        let node = model.node(id);
                        let folder = matches!(node.kind, NodeKind::Folder);
                        let callable = matches!(node.kind, NodeKind::Member { callable: true });
                        let mut name = node.name.clone();
                        if folder { name.push('/') }
                        if callable && !name.ends_with(')') { name.push_str("()") }
                        // the names of one level line up
                        let most = rows.iter().filter(|one| one.depth == row.depth && one.kind == Kind::Node)
                            .filter_map(|one| one.id).map(|id| width(&model.node(id).name) + 2).max().unwrap_or(10);
                        let most = most.min((wide / 3).max(18));
                        let ink = if folder { Ink::Folder } else { Ink::Name };
                        page.put(x + 2, y, &name, most, ink);
                        let lines = map.to_graph.get(&id).map_or(0, |&id| map.graph.total_lines(id));
                        page.right(wide - 1, y, &short(lines), Ink::Key);
                        let (said, own) = self.said.purpose(session, id);
                        let from = x + 2 + most + 1;
                        page.put(from, y, &said, wide.saturating_sub(from + 7), if own { Ink::Text } else { Ink::Dim });
                    }
                }
            }
            self.page = Some(page);
            let now = rows.get(at).and_then(|row| row.id).unwrap_or(Model::ROOT);
            self.design.rows = rows;
            self.design.height = height;
            (shown, now)
        };
        if self.design.at.contains(" :: ") || self.design.at.is_empty() {
            // a group's own item stays the place
        }
        if self.place.cursor != now && self.cursor_at.is_none() {
            self.place.cursor = now;
            self.place.focus = session.model.as_ref()?.node(now).parent.unwrap_or(Model::ROOT);
            self.design.seen = Some(now);
        }
        self.ask(session, editor, now, &shown);
        let map = session.map.as_ref()?;
        let model = session.model.as_ref()?;
        Some(describe(&map.graph, &map.facts, Self::index_id(map, model, now)))
    }

    fn walk(&mut self, by: isize) {
        self.cursor_at = None;
        let rows = &self.design.rows;
        let stops: Vec<usize> = (0..rows.len()).filter(|&at| rows[at].stops()).collect();
        let Some(at) = stops.iter().position(|&at| at == self.design.index) else { return };
        let to = stops[(at as isize + by).clamp(0, stops.len() as isize - 1) as usize];
        self.design.at = rows[to].key.clone();
        self.design.index = to;
    }

    fn fold(&mut self) -> bool {
        let Some(row) = self.design.rows.get(self.design.index).cloned() else { return false };
        if row.open {
            self.design.open.remove(&row.key);
            return true;
        }
        let up = (0..self.design.index).rev().find(|&at| {
            let one = &self.design.rows[at];
            one.stops() && one.depth < row.depth
        });
        match up {
            Some(at) => {
                self.design.index = at;
                self.design.at = self.design.rows[at].key.clone();
                true
            }
            None => false,
        }
    }

    fn follow(&mut self, editor: &Editor, id: NodeId) {
        let focus = session::with(editor, |session| Some(session.model.as_ref()?.node(id).parent.unwrap_or(Model::ROOT))).flatten();
        self.go(Place { focus: focus.unwrap_or(Model::ROOT), cursor: id, section: 0, camera: None });
        self.design.seen = None;
    }

    pub(super) fn design_command(&mut self, name: &str, _editor: &Editor) -> bool {
        let half = (self.design.height / 2).max(1) as isize;
        self.walk(match name {
            "goto_file_start" => -1_000_000,
            "goto_last_line" | "goto_file_end" => 1_000_000,
            "page_cursor_half_down" | "half_page_down" | "page_down" | "page_cursor_down" => half,
            "page_cursor_half_up" | "half_page_up" | "page_up" | "page_cursor_up" => -half,
            _ => return false,
        });
        true
    }

    pub(super) fn design_key(&mut self, key: KeyEvent, cx: &mut crate::commands::Context) -> Option<KeyResult> {
        let row = self.design.rows.get(self.design.index).cloned();
        Some(match key.code {
            KeyCode::Char('j') | KeyCode::Down => { self.walk(1); KeyResult::Consumed }
            KeyCode::Char('k') | KeyCode::Up => { self.walk(-1); KeyResult::Consumed }
            KeyCode::Char('h') | KeyCode::Left => { self.fold(); KeyResult::Consumed }
            KeyCode::Esc => match self.fold() {
                true => KeyResult::Consumed,
                false => KeyResult::Close,
            },
            KeyCode::Char('l') | KeyCode::Right | KeyCode::Tab => {
                let row = row?;
                match (&row.kind, row.id) {
                    (Kind::Link(_), Some(id)) => self.follow(cx.editor, id),
                    _ if row.open => self.walk(1),
                    _ => { self.design.open.insert(row.key); }
                }
                KeyResult::Consumed
            }
            KeyCode::Enter => {
                let row = row?;
                let toggled = |codex: &mut Self| {
                    if !codex.design.open.remove(&row.key) {
                        codex.design.open.insert(row.key.clone());
                    }
                    KeyResult::Consumed
                };
                match (&row.kind, row.id) {
                    (Kind::Link(_), Some(id)) => { self.follow(cx.editor, id); KeyResult::Consumed }
                    (Kind::Node, Some(id)) => {
                        let to = session::with(cx.editor, |session| {
                            let model = session.model.as_ref()?;
                            let node = model.node(id);
                            let path = model.root.join(model.path(id));
                            match node.kind {
                                NodeKind::File { .. } => Some((path, None)),
                                NodeKind::Type | NodeKind::Member { .. } => {
                                    let line = node.span.map(|span| self.said.begins(&path, span.start.0 as usize));
                                    Some((path, line))
                                }
                                _ => None,
                            }
                        }).flatten();
                        match to {
                            Some((path, line)) => KeyResult::Open(path, line),
                            None => toggled(self),
                        }
                    }
                    _ => toggled(self),
                }
            }
            _ => return None,
        })
    }
}

/// The keys, for `?`.
pub fn keys() -> Vec<(&'static str, &'static str)> {
    vec![
        ("j k", "down, up"),
        ("l", "unfold; on → go there"),
        ("h", "fold; to what it is in"),
        ("Enter", "open in the editor; on → go there"),
        ("Esc", "fold, and at the top leave"),
    ]
}
