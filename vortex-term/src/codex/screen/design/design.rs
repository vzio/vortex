//! ROUGH, design B: the thing itself. Names on the left, and on the right always the thing that the
//! cursor is on: a folder's own words and what each of its parts is for, a file's outline with its
//! comments, a function's code. Who calls it and what it calls are lists of names too, with the
//! code of each beside them.

use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_codex_layout::sections::SectionKind;
use vortex_view::{input::KeyEvent, keyboard::KeyCode, Editor};

use super::page::{related, whole, Page};
use super::said::{children, short, starts, symbols, width, wrap, Ink};
use super::{describe, Codex, KeyResult, Place};
use crate::codex::session::{self, Session};

pub const CONTROL: bool = false;

/// What the list holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum List {
    /// What is in the focus.
    #[default]
    In,
    /// What uses it.
    Users,
    /// What it uses.
    Uses,
}

#[derive(Default)]
pub struct Design {
    list: List,
    /// The lists that led here, with their focus and cursor.
    back: Vec<(List, NodeId, NodeId)>,
    items: Vec<NodeId>,
    at: usize,
    scroll: usize,
    down: usize,
    lines: usize,
    height: usize,
    of: Option<NodeId>,
    /// Gone into: the first of the list, once it is there.
    first: bool,
}

enum Piece {
    Say(String, Ink),
    Two(String, Ink, String, Ink),
    Code(super::page::Styled),
}

impl Codex {
    fn list_items(&mut self, session: &Session, editor: &Editor, focus: NodeId) -> (Vec<(NodeId, bool)>, String) {
        let (Some(model), Some(map)) = (&session.model, &session.map) else { return Default::default() };
        let node = model.node(focus);
        let file = matches!(node.kind, NodeKind::File { .. });
        let mut items: Vec<(NodeId, bool)> = Vec::new();
        let mut why = String::new();
        let add = |items: &mut Vec<(NodeId, bool)>, why: &mut String, kind: SectionKind| {
            let found = related(map, focus, kind);
            if found.is_empty() {
                let note = Self::why(session, editor, focus, kind);
                if why.is_empty() || note != "none" {
                    *why = note;
                }
            }
            for (id, _) in found {
                if !items.iter().any(|(one, _)| *one == id) {
                    items.push((id, false));
                }
            }
        };
        match self.design.list {
            List::Users if file || matches!(node.kind, NodeKind::Dependency) => add(&mut items, &mut why, SectionKind::ImportedBy),
            List::Users => {
                add(&mut items, &mut why, SectionKind::Callers);
                add(&mut items, &mut why, SectionKind::Implementations);
                add(&mut items, &mut why, SectionKind::References);
            }
            List::Uses if file => {
                add(&mut items, &mut why, SectionKind::Imports);
                add(&mut items, &mut why, SectionKind::Dependencies);
            }
            List::Uses if matches!(node.kind, NodeKind::Dependency) => add(&mut items, &mut why, SectionKind::Used),
            List::Uses => add(&mut items, &mut why, SectionKind::Callees),
            List::In => match node.kind {
                NodeKind::Repo | NodeKind::Folder => {
                    if let Some(&at) = map.to_graph.get(&focus) {
                        let (code, other) = children(map, at);
                        items.extend(code.iter().filter_map(|id| Some((*map.to_model.get(id)?, false))));
                        items.extend(other.iter().filter_map(|id| Some((*map.to_model.get(id)?, true))));
                    }
                }
                _ => items.extend(symbols(model, map, focus).0.into_iter().map(|id| (id, model.node(id).aside))),
            },
        }
        (items, why)
    }

    /// The thing itself, `wide` cells wide.
    fn thing(&mut self, session: &Session, editor: &Editor, id: NodeId, wide: usize) -> (Vec<Piece>, usize) {
        let mut out = Vec::new();
        let (Some(model), Some(map)) = (&session.model, &session.map) else { return (out, 0) };
        let node = model.node(id).clone();
        let path = model.root.join(model.path(id));
        let text_wide = wide.min(92);
        let names = |ids: &[(NodeId, Option<String>)], most: usize| {
            let names: Vec<&str> = ids.iter().take(most).map(|(id, _)| model.node(*id).name.as_str()).collect();
            let more = ids.len().saturating_sub(most);
            match more {
                0 => names.join(", "),
                more => format!("{} +{more}", names.join(", ")),
            }
        };
        let mut relation = |out: &mut Vec<Piece>, name: &str, kind: SectionKind| {
            let found = related(map, id, kind);
            let said = match found.is_empty() {
                true => match Self::why(session, editor, id, kind) {
                    why if why == "none" => return,
                    why => why,
                },
                false => names(&found, 8),
            };
            for (at, line) in wrap(&said, wide.saturating_sub(14)).into_iter().take(2).enumerate() {
                let name = if at == 0 { name } else { "" };
                out.push(Piece::Two(format!("{name:<13}"), Ink::Heading, line, Ink::Dim));
            }
        };
        match node.kind {
            NodeKind::Repo | NodeKind::Folder => {
                let said = self.said.folder(&path);
                for paragraph in said.iter().flat_map(|said| said.iter().take(3)) {
                    out.extend(wrap(paragraph, text_wide).into_iter().map(|line| Piece::Say(line, Ink::Text)));
                    out.push(Piece::Say(String::new(), Ink::Text));
                }
                if id == Model::ROOT {
                    let entries = starts(map);
                    if !entries.is_empty() {
                        out.push(Piece::Say("It starts in".into(), Ink::Heading));
                        for &entry in entries.iter().take(4) {
                            out.push(Piece::Two("  ".into(), Ink::Dim, map.graph.path(entry), Ink::Name));
                        }
                        out.push(Piece::Say(String::new(), Ink::Text));
                    }
                }
                let Some(&at) = map.to_graph.get(&id) else { return (out, 0) };
                let (code, other) = children(map, at);
                let most = code.iter().map(|&id| width(&map.graph.node(id).name) + 1).max().unwrap_or(0).min(wide / 3).max(8);
                for one in code.iter().filter_map(|id| map.to_model.get(id).copied()).take(60) {
                    let (said, own) = self.said.purpose(session, one);
                    let folder = matches!(model.node(one).kind, NodeKind::Folder);
                    let name = format!("{}{}", model.node(one).name, if folder { "/" } else { "" });
                    let name = super::said::cut(&name, most);
                    let pad = " ".repeat(most.saturating_sub(width(&name)) + 1);
                    out.push(Piece::Two(format!("{name}{pad}"), if folder { Ink::Folder } else { Ink::Name }, said, if own { Ink::Text } else { Ink::Dim }));
                }
                if !other.is_empty() {
                    let names: Vec<&str> = other.iter().take(30).map(|&id| map.graph.node(id).name.as_str()).collect();
                    out.push(Piece::Say(String::new(), Ink::Text));
                    out.push(Piece::Two(format!("{} other  ", other.len()), Ink::Dim, names.join(", "), Ink::Dim));
                }
                (out, 0)
            }
            NodeKind::File { code, .. } => {
                if !code {
                    // a document, a setting: its text
                    let text = self.said.text(&path);
                    let lines = self.inks.code(editor, &path, &text, 0, 400);
                    out.extend(lines.iter().cloned().map(Piece::Code));
                    return (out, 0);
                }
                for paragraph in self.said.head(&path).iter().take(4) {
                    out.extend(wrap(paragraph, text_wide).into_iter().map(|line| Piece::Say(line, Ink::Text)));
                    out.push(Piece::Say(String::new(), Ink::Text));
                }
                relation(&mut out, "used by", SectionKind::ImportedBy);
                relation(&mut out, "uses", SectionKind::Imports);
                relation(&mut out, "packages", SectionKind::Dependencies);
                relation(&mut out, "changes with", SectionKind::ChangesWith);
                if matches!(out.last(), Some(Piece::Two(..))) {
                    out.push(Piece::Say(String::new(), Ink::Text));
                }
                let (list, dropped) = symbols(model, map, id);
                let text = self.said.text(&path);
                for one in list {
                    let mut group = vec![(one, 0)];
                    if matches!(model.node(one).kind, NodeKind::Type) {
                        group.extend(symbols(model, map, one).0.into_iter()
                            .filter(|&id| matches!(model.node(id).kind, NodeKind::Member { callable: true }))
                            .map(|id| (id, 2)));
                    }
                    for (one, indent) in group {
                        let Some(span) = model.node(one).span else { continue };
                        for line in self.said.over(&path, span.start.0 as usize).iter().take(1) {
                            let mut lines = wrap(&super::said::sentence(line), text_wide.saturating_sub(4 + indent));
                            lines.truncate(2);
                            out.extend(lines.into_iter().map(|line| Piece::Say(format!("{}  {line}", " ".repeat(indent)), Ink::Dim)));
                        }
                        let from = self.said.begins(&path, span.start.0 as usize);
                        let lines = self.inks.code(editor, &path, &text, from, from + 1);
                        out.extend(lines.iter().cloned().map(Piece::Code));
                    }
                }
                if dropped > 0 {
                    out.push(Piece::Say(format!("and {dropped} one-line definitions"), Ink::Dim));
                }
                (out, 0)
            }
            NodeKind::Dependency => {
                relation(&mut out, "used by", SectionKind::ImportedBy);
                relation(&mut out, "parts used", SectionKind::Used);
                (out, 0)
            }
            _ => {
                let callable = matches!(node.kind, NodeKind::Member { callable: true });
                if callable {
                    relation(&mut out, "called by", SectionKind::Callers);
                    relation(&mut out, "calls", SectionKind::Callees);
                } else {
                    relation(&mut out, "used in", SectionKind::References);
                }
                if node.interface {
                    relation(&mut out, "done by", SectionKind::Implementations);
                }
                if !out.is_empty() {
                    out.push(Piece::Say(String::new(), Ink::Text));
                }
                let Some(span) = node.span else { return (out, 0) };
                let text = self.said.text(&path);
                // with the comment over it
                let mut from = (span.start.0 as usize).min(text.len());
                while from > 0 && {
                    let line = text[from - 1].trim_start();
                    line.starts_with("//") || line.starts_with('*') || line.starts_with("/*") || line.starts_with("#[") || line.starts_with("--") || line.starts_with("# ") || line.starts_with('@')
                } {
                    from -= 1;
                }
                let lines = self.inks.code(editor, &path, &text, from, span.end.0 as usize + 1);
                let head = out.len();
                out.extend(lines.iter().cloned().map(Piece::Code));
                // where it uses what the list came from
                let mut at = 0;
                if self.design.list == List::Users {
                    let name = model.node(self.place.focus).name.clone();
                    let name = name.rsplit(['.', ')', ':']).next().unwrap_or(&name).to_string();
                    let to = (span.end.0 as usize + 1).min(text.len());
                    if let Some(line) = (from + 1..to).find(|&line| !name.is_empty() && text[line].contains(&name)) {
                        at = head + line - from;
                    }
                }
                (out, at)
            }
        }
    }

    pub(super) fn update_design(&mut self, session: &mut Session, editor: &Editor, wide: usize, height: usize) -> Option<String> {
        session.want_history();
        let (shown, now) = {
            let session: &Session = session;
            let (model, map) = (session.model.as_ref()?, session.map.as_ref()?);
            let mut focus = Self::alive(model, self.place.focus);
            let cursor = Self::alive(model, self.place.cursor);
            let (mut items, mut why) = self.list_items(session, editor, focus);
            // elsewhere by a search, `V`, `ga`: its neighbours
            if cursor != focus && !items.iter().any(|(id, _)| *id == cursor) && self.cursor_at.is_none() {
                let at = map.to_graph.get(&cursor).and_then(|&id| map.graph.node(id).parent);
                let parent = at.and_then(|id| map.to_model.get(&id).copied()).or(model.node(cursor).parent);
                if self.design.list != List::In && !items.is_empty() {
                    // the list is still coming in: it stays
                } else if let Some(parent) = parent {
                    self.design.list = List::In;
                    focus = parent;
                    self.place.focus = focus;
                    (items, why) = self.list_items(session, editor, focus);
                }
            }
            let at = items.iter().position(|(id, _)| *id == cursor);
            // on the repository, or on a list that hasn't come: the focus itself
            let whole_focus = at.is_none();
            self.design.at = at.unwrap_or(0);
            let now = if whole_focus { focus } else { cursor };
            let mut page = Page::default();
            let left = items.iter().map(|(id, _)| width(&model.node(*id).name) + 8).max().unwrap_or(24).clamp(24, (wide * 3 / 10).clamp(26, 44));
            // what the list is of
            let title = match self.design.list {
                List::In => model.node(focus).name.clone(),
                List::Users => format!("{} is used by", model.node(focus).name),
                List::Uses => format!("{} uses", model.node(focus).name),
            };
            if whole_focus {
                page.marks.push((0, 0, left, true));
            }
            page.put(0, 0, &title, left - 1, Ink::Heading);
            let rows = height - 1;
            let marked = self.design.at;
            if marked < self.design.scroll { self.design.scroll = marked }
            if marked >= self.design.scroll + rows { self.design.scroll = marked + 1 - rows }
            self.design.scroll = self.design.scroll.min(items.len().saturating_sub(rows));
            let mut shown = Vec::new();
            if items.is_empty() {
                page.put(1, 1, &why, left - 2, Ink::Dim);
            }
            for (y, (index, (id, dim))) in items.iter().enumerate().skip(self.design.scroll).take(rows).enumerate() {
                let node = model.node(*id);
                shown.push(*id);
                let folder = matches!(node.kind, NodeKind::Folder);
                let mut name = node.name.clone();
                if folder { name.push('/') }
                if matches!(node.kind, NodeKind::Member { callable: true }) && !name.ends_with(')') { name.push_str("()") }
                if index == marked && !whole_focus {
                    page.marks.push((0, y + 1, left, true));
                }
                let ink = match (dim, folder) { (true, _) => Ink::Dim, (_, true) => Ink::Folder, _ => Ink::Name };
                page.put(1, y + 1, &name, left - 8, ink);
                let lines = map.to_graph.get(id).map_or(0, |&id| map.graph.total_lines(id));
                page.right(left - 1, y + 1, &short(lines), Ink::Key);
            }
            for y in 0..height {
                page.put(left, y, "│", 1, Ink::Key);
            }
            let x = left + 2;
            let room = wide.saturating_sub(x + 1);
            let (pieces, to) = self.thing(session, editor, now, room);
            if self.design.of != Some(now) {
                self.design.of = Some(now);
                self.design.down = to.saturating_sub(height / 2);
            }
            self.design.down = self.design.down.min(pieces.len().saturating_sub(height.saturating_sub(1)));
            self.design.lines = pieces.len();
            self.design.height = height;
            page.put(x, 0, &whole(model, now), room, Ink::Heading);
            let down = self.design.down;
            // code from its own margin
            let margin = pieces.iter().filter_map(|piece| match piece {
                Piece::Code(line) => {
                    let text: String = line.iter().map(|(text, _)| text.as_str()).collect();
                    (!text.trim().is_empty()).then(|| text.len() - text.trim_start().len())
                }
                _ => None,
            }).min().unwrap_or(0);
            for (y, piece) in pieces.iter().skip(down).take(height - 1).enumerate() {
                let y = y + 1;
                match piece {
                    Piece::Say(text, ink) => { page.put(x, y, text, room, *ink); }
                    Piece::Two(a, ink, b, other) => {
                        let end = page.put(x, y, a, room, *ink);
                        page.put(end, y, b, room.saturating_sub(end - x), *other);
                    }
                    Piece::Code(line) => page.styled(x, y, line, margin, room),
                }
                if down + y - 1 == to && to > 0 {
                    page.marks.push((x, y, room, false));
                }
            }
            let below = pieces.len().saturating_sub(down + height - 1);
            if below > 0 {
                page.right(wide, height - 1, &format!(" {below} more: C-d "), Ink::Key);
            }
            self.page = Some(page);
            self.design.items = items.into_iter().map(|(id, _)| id).collect();
            shown.sort_by_key(|id| self.design.items.iter().position(|one| one == id).unwrap_or(0).abs_diff(marked));
            (shown, now)
        };
        if self.design.first {
            // the first of a list that has come
            if self.place.cursor == self.place.focus {
                if let Some(&first) = self.design.items.first() {
                    self.place.cursor = first;
                    self.design.first = false;
                    vortex_event::request_redraw();
                }
            } else {
                self.design.first = false;
            }
        }
        self.ask(session, editor, now, &shown);
        let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
        Some(describe(&map.graph, &map.facts, Self::index_id(map, model, now)))
    }

    fn walk(&mut self, by: isize) {
        self.cursor_at = None;
        self.design.first = false;
        let items = &self.design.items;
        if items.is_empty() { return }
        // from the thing the list is of, to the first
        if !items.contains(&self.place.cursor) {
            if by > 0 { self.place.cursor = items[0]; }
            return;
        }
        let to = self.design.at as isize + by;
        if to == -1 {
            self.place.cursor = self.place.focus;
            return;
        }
        self.place.cursor = items[to.clamp(0, items.len() as isize - 1) as usize];
    }

    fn list_of(&mut self, list: List, of: NodeId) {
        self.design.back.push((self.design.list, self.place.focus, self.place.cursor));
        self.design.list = list;
        self.design.scroll = 0;
        self.design.first = true;
        self.place = Place { focus: of, cursor: of, section: 0, camera: None };
        self.cursor_at = None;
        self.arrived = true;
    }

    pub(super) fn design_command(&mut self, name: &str, _editor: &Editor) -> bool {
        let half = (self.design.height / 2).max(1);
        match name {
            "goto_file_start" => self.walk(-1_000_000),
            "goto_last_line" | "goto_file_end" => self.walk(1_000_000),
            "page_cursor_half_down" | "half_page_down" | "page_down" | "page_cursor_down" => self.design.down += half,
            "page_cursor_half_up" | "half_page_up" | "page_up" | "page_cursor_up" => {
                self.design.down = self.design.down.saturating_sub(half)
            }
            _ => return false,
        }
        true
    }

    pub(super) fn design_key(&mut self, key: KeyEvent, cx: &mut crate::commands::Context) -> Option<KeyResult> {
        let cursor = self.place.cursor;
        let kind = session::with(cx.editor, |session| Some(session.model.as_ref()?.node(cursor).kind.clone())).flatten()?;
        let out = |codex: &mut Self, editor: &Editor| -> bool {
            if let Some((list, focus, cursor)) = codex.design.back.pop() {
                codex.design.list = list;
                codex.place = Place { focus, cursor, section: 0, camera: None };
                return true;
            }
            if codex.place.focus == Model::ROOT { return false }
            let up = session::with(editor, |session| {
                let (model, map) = (session.model.as_ref()?, session.map.as_ref()?);
                let focus = Self::alive(model, codex.place.focus);
                let up = map.to_graph.get(&focus).and_then(|&id| map.graph.node(id).parent);
                Some((focus, up.and_then(|id| map.to_model.get(&id).copied()).unwrap_or(Model::ROOT)))
            }).flatten();
            if let Some((focus, up)) = up {
                codex.design.list = List::In;
                codex.place = Place { focus: up, cursor: focus, section: 0, camera: None };
            }
            true
        };
        Some(match key.code {
            KeyCode::Char('j') | KeyCode::Down => { self.walk(1); KeyResult::Consumed }
            KeyCode::Char('k') | KeyCode::Up => { self.walk(-1); KeyResult::Consumed }
            KeyCode::Char('l') | KeyCode::Right => {
                let list = match kind {
                    NodeKind::Member { .. } => List::Uses,
                    NodeKind::Dependency => List::Uses,
                    _ => List::In,
                };
                if cursor != self.place.focus {
                    self.list_of(list, cursor);
                } else {
                    self.walk(1);
                }
                KeyResult::Consumed
            }
            KeyCode::Char('u') => { self.list_of(List::Users, cursor); KeyResult::Consumed }
            KeyCode::Char('d') => { self.list_of(List::Uses, cursor); KeyResult::Consumed }
            KeyCode::Char('h') | KeyCode::Left => { out(self, cx.editor); KeyResult::Consumed }
            KeyCode::Esc => match out(self, cx.editor) {
                true => KeyResult::Consumed,
                false => KeyResult::Close,
            },
            KeyCode::Char(' ') => return None,
            KeyCode::Enter => {
                let to = session::with(cx.editor, |session| {
                    let model = session.model.as_ref()?;
                    let id = Self::alive(model, cursor);
                    let path = model.root.join(model.path(id));
                    match model.node(id).kind {
                        NodeKind::File { .. } => Some((path, None)),
                        NodeKind::Type | NodeKind::Member { .. } => {
                            let line = model.node(id).span.map(|span| self.said.begins(&path, span.start.0 as usize));
                            Some((path, line))
                        }
                        _ => None,
                    }
                }).flatten();
                match to {
                    Some((path, line)) => KeyResult::Open(path, line),
                    None => {
                        if cursor != self.place.focus { self.list_of(List::In, cursor) } else { self.walk(1) }
                        KeyResult::Consumed
                    }
                }
            }
            _ => return None,
        })
    }
}

/// The keys, for `?`.
pub fn keys() -> Vec<(&'static str, &'static str)> {
    vec![
        ("j k", "down, up in the list"),
        ("l", "into it; on a function: what it calls"),
        ("h", "back out"),
        ("u", "who uses it: callers, importers"),
        ("d", "what it depends on: calls, imports"),
        ("C-d C-u", "scroll the right side"),
        ("Enter", "open in the editor"),
    ]
}
