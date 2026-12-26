//! ROUGH, design B: the thing itself. Names on the left, and on the right always the thing that the
//! cursor is on: a folder's own words and what each of its parts is for, a file's outline with its
//! comments, a function's code. Who calls it and what it calls are lists of names too, with the
//! code of each beside them.

use std::collections::HashMap;
use std::rc::Rc;

use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_codex_layout::sections::SectionKind;
use vortex_view::{input::KeyEvent, keyboard::KeyCode, Editor};

use super::look::{holds, Hit, Words};
use super::page::{related, whole, Page};
use super::said::{children, short, starts, symbols, width, wrap, Ink};
use super::{describe, Codex, KeyResult, Place, Sought};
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
    /// What was looked for.
    Found,
    /// Where its name is written: before a server has said who uses it, or without one.
    Cited,
}

/// A list left behind, to come back to.
#[derive(Clone)]
struct Left {
    list: List,
    focus: NodeId,
    cursor: NodeId,
    query: String,
    hits: Vec<Hit>,
    hit: usize,
}

#[derive(Default)]
pub struct Design {
    list: List,
    /// The lists that led here, with their focus and cursor.
    back: Vec<Left>,
    words: Words,
    typing: bool,
    query: String,
    /// The query and how many names were read when `hits` were found.
    looked: Option<(String, usize)>,
    hits: Vec<Hit>,
    hit: usize,
    /// The list is `hits`, not `items`.
    by_hits: bool,
    /// Walked in: its order stays, whatever comes in.
    moved: bool,
    cites: HashMap<NodeId, Rc<Vec<Hit>>>,
    entries: Option<((u64, u64), Vec<vortex_codex_layout::NodeId>)>,
    links: Option<Vec<String>>,
    /// The lines of the thing that name what the list is about, and the one that is marked.
    spots: Vec<usize>,
    spot: usize,
    seen: Option<Hit>,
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
    Line(usize, super::page::Styled),
}

fn bare(name: &str) -> String {
    name.rsplit(['.', ')', ':']).next().unwrap_or(name).trim_end_matches("()").to_string()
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
            List::Found | List::Cited => {}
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
        // a server that hasn't answered, or isn't there: where the name is written
        let callable = matches!(node.kind, NodeKind::Member { callable: true });
        let waits = |kind| callable && related(map, id, kind).is_empty() && Self::why(session, editor, id, kind) != "none";
        let cited = match waits(SectionKind::Callers) {
            true => self.cites(session, id),
            false => None,
        };
        let mut waited = false;
        let mut relation = |out: &mut Vec<Piece>, name: &str, kind: SectionKind| {
            let found = related(map, id, kind);
            let said = match found.is_empty() {
                true => match Self::why(session, editor, id, kind) {
                    why if why == "none" || waited => return,
                    why => why,
                },
                false => names(&found, 8),
            };
            // that it isn't known yet is said once
            waited |= found.is_empty();
            let name = if found.is_empty() { "relations" } else { name };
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
                    let epoch = session.epoch();
                    let all_read = session.names_read().is_none_or(|(done, of)| done >= of);
                    if all_read && self.design.entries.as_ref().is_none_or(|(at, _)| *at != epoch) {
                        self.design.entries = Some((epoch, starts(map)));
                    }
                    let entries = self.design.entries.as_ref().map(|(_, all)| all.clone()).unwrap_or_default();
                    let (done, of) = session.names_read().unwrap_or((1, 1));
                    let reading = if done < of { format!("  {done} of {of} files read") } else { String::new() };
                    if !entries.is_empty() || !reading.is_empty() {
                        out.push(Piece::Two("It starts in".into(), Ink::Heading, reading, Ink::Key));
                        for &entry in entries.iter().take(5) {
                            let said = map.to_model.get(&entry).map(|&id| self.said.head(&model.root.join(model.path(id)))).and_then(|said| said.first().cloned());
                            out.push(Piece::Two(format!("  {}  ", map.graph.path(entry)), Ink::Name, said.map(|said| super::said::sentence(&said)).unwrap_or_default(), Ink::Dim));
                        }
                    }
                    if self.design.links.is_none() {
                        self.design.links = Some(self.said.links(&model.root));
                    }
                    if let Some(links) = self.design.links.as_ref().filter(|links| !links.is_empty()) {
                        for (at, line) in wrap(&links.iter().take(8).cloned().collect::<Vec<_>>().join("  "), text_wide.saturating_sub(16)).into_iter().take(2).enumerate() {
                            out.push(Piece::Two(if at == 0 { "Its README names  " } else { "                  " }.into(), Ink::Heading, line, Ink::Name));
                        }
                    }
                    out.push(Piece::Say(String::new(), Ink::Text));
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
                if callable {
                    match &cited {
                        Some(cited) => {
                            let names: Vec<&str> = cited.iter().take(8).map(|hit| &*hit.name).collect();
                            let more = cited.len().saturating_sub(8);
                            let more = if more > 0 { format!(" +{more}") } else { String::new() };
                            if !names.is_empty() {
                                for (at, line) in wrap(&format!("{}{more}", names.join(", ")), wide.saturating_sub(14)).into_iter().take(2).enumerate() {
                                    out.push(Piece::Two(format!("{:<13}", if at == 0 { "named in" } else { "" }), Ink::Heading, line, Ink::Dim));
                                }
                            }
                        }
                        None => relation(&mut out, "called by", SectionKind::Callers),
                    }
                    if !related(map, id, SectionKind::Callees).is_empty() {
                        relation(&mut out, "calls", SectionKind::Callees);
                    }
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
                out.extend(lines.iter().cloned().enumerate().map(|(at, line)| Piece::Line(from + at + 1, line)));
                // where it uses what the list came from
                self.design.spots.clear();
                if self.design.list == List::Users {
                    let name = bare(&model.node(self.place.focus).name).to_lowercase();
                    self.spots(&text[from..(from + lines.len()).min(text.len())], &name, true, head);
                }
                (out, self.design.spots.first().copied().unwrap_or(0))
            }
        }
    }

    fn spots(&mut self, text: &[String], words: &str, exact: bool, head: usize) {
        let words: Vec<&str> = words.split_whitespace().collect();
        let has = |line: &str| { let line = line.to_lowercase(); words.iter().filter(|word| holds(&line, word, exact)).count() };
        let best = text.iter().map(|line| has(line)).max().unwrap_or(0);
        self.design.spots = match best {
            0 => Vec::new(),
            _ => (0..text.len()).filter(|&at| has(&text[at]) == best).map(|at| head + at).collect(),
        };
    }

    fn cites(&mut self, session: &Session, id: NodeId) -> Option<Rc<Vec<Hit>>> {
        if let Some(cites) = self.design.cites.get(&id) { return Some(cites.clone()) }
        let name = bare(&session.model.as_ref()?.node(id).name);
        let found = Rc::new(self.design.words.find(session, &name, true)?);
        // (more names are read: again)
        if session.names_read().is_none_or(|(done, of)| done >= of) {
            self.design.cites.insert(id, found.clone());
        }
        Some(found)
    }

    /// The definition that a hit is in, or the document.
    fn thing_of_hit(&mut self, session: &Session, editor: &Editor, hit: &Hit, wide: usize) -> (Vec<Piece>, usize) {
        let Some(model) = &session.model else { return Default::default() };
        let path = model.root.join(model.path(hit.file));
        let text = self.said.text(&path);
        let mut out = Vec::new();
        let naming = self.design.list == List::In;
        if hit.at.is_none() && hit.named && hit.line == 0 && matches!(model.node(hit.file).kind, NodeKind::File { code: true, .. }) {
            return self.thing(session, editor, hit.file, wide);
        }
        let mut from = hit.from.max(hit.line.saturating_sub(400));
        while naming && from > 0 && {
            let line = text.get(from - 1).map_or("", |line| line.trim_start());
            ["//", "/*", "*", "#[", "@", "--"].iter().any(|open| line.starts_with(open))
        } { from -= 1 }
        let to = hit.to.min(hit.line + 400).max(from + 1);
        let lines = self.inks.code(editor, &path, &text, from, to);
        out.extend(lines.iter().cloned().enumerate().map(|(at, line)| Piece::Line(from + at + 1, line)));
        self.design.spots.clear();
        if !naming {
            let query = self.design.query.to_lowercase();
            let exact = self.design.list == List::Cited;
            self.spots(&text[from.min(text.len())..(from + lines.len()).min(text.len())], &query, exact, 0);
        }
        let to = if hit.named { 0 } else { self.design.spots.iter().copied().find(|&at| at >= hit.line - from).unwrap_or(hit.line - from) };
        (out, to)
    }

    pub(super) fn update_design(&mut self, session: &mut Session, editor: &Editor, wide: usize, height: usize) -> Option<String> {
        session.want_history();
        self.design.words.read(session);
        self.look(session);
        let (shown, now) = {
            let session: &Session = session;
            let (model, map) = (session.model.as_ref()?, session.map.as_ref()?);
            let mut focus = Self::alive(model, self.place.focus);
            let cursor = Self::alive(model, self.place.cursor);
            let (mut items, mut why) = self.list_items(session, editor, focus);
            // a file whose symbols haven't come: the names that were read in it
            self.design.by_hits = matches!(self.design.list, List::Found | List::Cited);
            if !self.design.by_hits && items.is_empty() && self.design.list == List::In && matches!(model.node(focus).kind, NodeKind::File { code: true, .. }) {
                let text = self.said.text(&model.root.join(model.path(focus)));
                let hits = Words::names(session, model, focus, text.len());
                if !hits.is_empty() {
                    if self.design.hits != hits { self.design.hits = hits; }
                    self.design.hit = match &self.cursor_at {
                        Some((file, Sought::At(at))) if *file == focus => self.design.hits.iter().position(|hit| hit.at == Some(*at)).unwrap_or(0),
                        _ => 0,
                    };
                    self.design.by_hits = true;
                }
            }
            if self.design.by_hits { items.clear() }
            // elsewhere by a search, `V`, `ga`: its neighbours
            if !self.design.by_hits && cursor != focus && !items.iter().any(|(id, _)| *id == cursor) && self.cursor_at.is_none() {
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
            if self.design.moved {
                let place = |id: &NodeId| self.design.items.iter().position(|one| one == id).unwrap_or(usize::MAX);
                items.sort_by_key(|(id, _)| place(id));
            }
            let at = items.iter().position(|(id, _)| *id == cursor);
            // on the repository, or on a list that hasn't come: the focus itself
            let whole_focus = at.is_none() && !self.design.by_hits;
            self.design.at = at.unwrap_or(0);
            let now = if whole_focus { focus } else { cursor };
            let mut page = Page::default();
            let left = items.iter().map(|(id, _)| width(&model.node(*id).name) + 8).max().unwrap_or(24).clamp(24, (wide * 3 / 10).clamp(26, 44));
            // what the list is of
            let title = match self.design.list {
                List::In => model.node(focus).name.clone(),
                List::Users => format!("{} is used by", model.node(focus).name),
                List::Uses => format!("{} uses", model.node(focus).name),
                List::Found => format!("find {}{}", self.design.query, if self.design.typing { "▏" } else { "" }),
                List::Cited => format!("{} is named in", self.design.query),
            };
            let by_hits = self.design.by_hits;
            let left = if matches!(self.design.list, List::Found | List::Cited) { (wide * 2 / 5).clamp(32, 60) } else { left };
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
            if by_hits {
                self.draw_hits(session, model, &mut page, left, rows);
            } else if items.is_empty() {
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
            let hit = self.design.hits.get(self.design.hit).filter(|_| by_hits).cloned();
            self.design.spots.clear();
            let (pieces, to) = match &hit {
                Some(hit) => self.thing_of_hit(session, editor, hit, room),
                None if by_hits => Default::default(),
                None => self.thing(session, editor, now, room),
            };
            let now = hit.as_ref().map_or(now, |hit| hit.file);
            if self.design.of != Some(now) || self.design.seen != hit {
                self.design.of = Some(now);
                self.design.seen = hit.clone();
                self.design.spot = to;
                self.design.down = to.saturating_sub(height / 2);
            }
            let to = self.design.spot;
            self.design.down = self.design.down.min(pieces.len().saturating_sub(height.saturating_sub(1)));
            self.design.lines = pieces.len();
            self.design.height = height;
            let mut title = whole(model, now);
            if let Some(hit) = hit.as_ref().filter(|hit| hit.at.is_some()) { title = format!("{title} › {}", hit.name) }
            page.put(x, 0, &title, room, Ink::Heading);
            let down = self.design.down;
            // code from its own margin
            let margin = pieces.iter().filter_map(|piece| match piece {
                Piece::Code(line) | Piece::Line(_, line) => {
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
                    Piece::Line(_, line) if room < 60 => page.styled(x, y, line, margin, room),
                    Piece::Line(at, line) => {
                        page.right(x + 4, y, &at.to_string(), Ink::Key);
                        page.styled(x + 5, y, line, margin, room - 5);
                    }
                }
                if down + y - 1 == to && to > 0 {
                    page.marks.push((x, y, room, false));
                }
            }
            let below = pieces.len().saturating_sub(down + height - 1);
            let next = self.design.spots.len();
            if next > 1 {
                let below = if below > 0 { format!(" {below} more: C-d  ") } else { String::new() };
                page.right(wide, height - 1, &format!("{below} {next} places: n N "), Ink::Key);
            } else if below > 0 {
                page.right(wide, height - 1, &format!(" {below} more: C-d "), Ink::Key);
            }
            self.page = Some(page);
            self.design.items = items.into_iter().map(|(id, _)| id).collect();
            shown.sort_by_key(|id| self.design.items.iter().position(|one| one == id).unwrap_or(0).abs_diff(marked));
            (shown, now)
        };
        if self.design.first && !self.design.by_hits {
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

    /// Finds what the query says, as long as it is typed.
    fn look(&mut self, session: &Session) {
        let read = session.names.len();
        let new = self.design.looked.as_ref().is_none_or(|(query, names)| *query != self.design.query || self.design.typing && *names != read);
        if !matches!(self.design.list, List::Found | List::Cited) || !new { return }
        let exact = self.design.list == List::Cited;
        if let Some(hits) = self.design.words.find(session, &self.design.query, exact) {
            let on = self.design.hits.get(self.design.hit).cloned();
            let same = self.design.looked.as_ref().is_some_and(|(query, _)| *query == self.design.query);
            self.design.hit = on.filter(|_| same && self.design.hit > 0)
                .and_then(|on| hits.iter().position(|hit| hit.file == on.file && hit.at == on.at)).unwrap_or(0);
            self.design.hits = hits;
            self.design.looked = Some((self.design.query.clone(), read));
        }
    }

    fn draw_hits(&mut self, session: &Session, model: &Model, page: &mut Page, left: usize, rows: usize) {
        let hits = &self.design.hits;
        let found = self.design.list == List::Found;
        if hits.is_empty() {
            let reading = session.names_read().filter(|(done, of)| done < of).map(|(done, of)| format!("{done} of {of} files read")).unwrap_or_default();
            let said = match self.design.looked.as_ref().is_some_and(|(query, _)| *query == self.design.query) {
                _ if found && self.design.query.is_empty() => "words of a name, a comment, the code",
                true => "nothing has all of it",
                false => "reading the files...",
            };
            page.put(1, 1, said, left - 2, Ink::Dim);
            page.put(1, 2, &reading, left - 2, Ink::Key);
            return;
        }
        let mut lines: Vec<(Option<&str>, usize)> = Vec::new();
        for (at, hit) in hits.iter().enumerate() {
            if found && (at == 0 || hits[at - 1].named != hit.named) {
                lines.push((Some(match (hit.named, at) { (true, 0) => "called so", (true, _) => "also called so", _ => "says so" }), at));
            }
            lines.push((None, at));
        }
        let at = lines.iter().position(|(heading, at)| heading.is_none() && *at == self.design.hit).unwrap_or(0);
        let mut scroll = self.design.scroll;
        if at <= scroll { scroll = at.saturating_sub(1) }
        if at >= scroll + rows { scroll = at + 1 - rows }
        self.design.scroll = scroll;
        let most = hits.iter().map(|hit| width(&hit.name) + 1).max().unwrap_or(8).min(left * 3 / 5);
        for (y, (heading, at)) in lines.iter().skip(scroll).take(rows).enumerate() {
            let y = y + 1;
            if let Some(heading) = heading {
                page.put(1, y, heading, left - 2, Ink::Key);
                continue;
            }
            let hit = &hits[*at];
            if *at == self.design.hit { page.marks.push((0, y, left, true)) }
            page.put(1, y, &hit.name, most, Ink::Name);
            if matches!(self.design.list, List::In) {
                page.right(left - 1, y, &short((hit.to - hit.from) as u64), Ink::Key);
                continue;
            }
            let path = model.path(hit.file).display().to_string();
            let room = left.saturating_sub(most + 3);
            let cut = width(&path).saturating_sub(room);
            let tail: String = if cut > 0 { format!("…{}", path.chars().skip(cut + 1).collect::<String>()) } else { path };
            page.right(left - 1, y, &tail, Ink::Dim);
        }
    }

    fn leave(&mut self) {
        let design = &mut self.design;
        let (list, query, hits, hit) = (design.list, design.query.clone(), design.hits.clone(), design.hit);
        design.back.push(Left { list, focus: self.place.focus, cursor: self.place.cursor, query, hits, hit });
        (design.scroll, design.moved, design.hit) = (0, false, 0);
    }

    fn start_words(&mut self, list: List, query: String) {
        self.leave();
        self.design.list = list;
        self.design.query = query;
        self.design.looked = None;
        self.design.hits.clear();
        self.design.typing = list == List::Found;
        self.cursor_at = None;
    }

    fn walk(&mut self, by: isize) {
        self.design.first = false;
        if self.design.by_hits {
            let to = self.design.hit as isize + by;
            self.design.hit = to.clamp(0, self.design.hits.len().max(1) as isize - 1) as usize;
            if let (List::In, Some(hit)) = (self.design.list, self.design.hits.get(self.design.hit)) {
                self.cursor_at = hit.at.map(|at| (hit.file, Sought::At(at)));
            }
            return;
        }
        self.cursor_at = None;
        self.design.moved = true;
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
        self.leave();
        self.design.list = list;
        self.design.first = true;
        self.place = Place { focus: of, cursor: of, section: 0, camera: None };
        self.cursor_at = None;
        self.arrived = true;
    }

    /// Who uses it: what the server says, else where its name is written.
    fn users_of(&mut self, editor: &Editor, id: NodeId) {
        let name = session::with(editor, |session| {
            let (model, map) = (session.model.as_ref()?, session.map.as_ref()?);
            let node = model.node(id);
            let told = [SectionKind::Callers, SectionKind::Implementations, SectionKind::References].iter().any(|&kind| !related(map, id, kind).is_empty());
            let symbol = matches!(node.kind, NodeKind::Member { .. } | NodeKind::Type);
            let kind = if matches!(node.kind, NodeKind::Member { callable: true }) { SectionKind::Callers } else { SectionKind::References };
            (symbol && !told && Self::why(session, editor, id, kind) != "none").then(|| bare(&node.name))
        }).flatten();
        match name {
            Some(name) => self.start_words(List::Cited, name),
            None => self.list_of(List::Users, id),
        }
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
            codex.design.moved = false;
            if let Some(Left { list, focus, cursor, query, hits, hit }) = codex.design.back.pop() {
                codex.design.looked = Some((query.clone(), 0));
                (codex.design.query, codex.design.hits, codex.design.hit) = (query, hits, hit);
                codex.design.typing = false;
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
        if self.design.typing {
            return Some(match key.code {
                KeyCode::Char(c) => { self.design.query.push(c); KeyResult::Consumed }
                KeyCode::Backspace => { self.design.query.pop(); KeyResult::Consumed }
                KeyCode::Down | KeyCode::Tab => { self.walk(1); KeyResult::Consumed }
                KeyCode::Up => { self.walk(-1); KeyResult::Consumed }
                KeyCode::Enter => { self.design.typing = false; KeyResult::Consumed }
                KeyCode::Esc => { out(self, cx.editor); KeyResult::Consumed }
                _ => KeyResult::Consumed,
            });
        }
        match key.code {
            KeyCode::Char('s' | '/') => { self.start_words(List::Found, String::new()); return Some(KeyResult::Consumed) }
            KeyCode::Char(c @ ('n' | 'N')) => {
                let spot = self.design.spot;
                let to = match c {
                    'n' => self.design.spots.iter().copied().find(|&at| at > spot),
                    _ => self.design.spots.iter().copied().rev().find(|&at| at < spot),
                };
                if let Some(to) = to {
                    self.design.spot = to;
                    self.design.down = to.saturating_sub(self.design.height / 2);
                }
                return Some(KeyResult::Consumed);
            }
            _ => {}
        }
        // on something found: it, once the server has said what it is
        if let Some(hit) = self.design.hits.get(self.design.hit).filter(|_| self.design.by_hits).cloned() {
            let node = session::with(cx.editor, |session| {
                let model = session.model.as_ref()?;
                hit.at.map_or(Some(hit.file), |at| Sought::At(at).find(model, hit.file))
            }).flatten();
            match (key.code, node) {
                (KeyCode::Enter, _) => {
                    let path = session::with(cx.editor, |session| session.model.as_ref().map(|model| model.root.join(model.path(hit.file)))).flatten()?;
                    let line = if hit.named { self.said.begins(&path, hit.line) } else { hit.line };
                    return Some(KeyResult::Open(path, hit.at.or((line > 0).then_some((0, 0))).map(|_| line)));
                }
                (KeyCode::Char('u'), None) => { self.start_words(List::Cited, bare(&hit.name)); return Some(KeyResult::Consumed) }
                (KeyCode::Char('u'), Some(node)) => { self.users_of(cx.editor, node); return Some(KeyResult::Consumed) }
                (KeyCode::Char('d'), Some(node)) => { self.list_of(List::Uses, node); return Some(KeyResult::Consumed) }
                (KeyCode::Char('l' | 'd') | KeyCode::Right, _) => {
                    if self.design.list != List::In {
                        self.list_of(List::In, hit.file);
                        self.design.first = false;
                        self.cursor_at = hit.at.map(|at| (hit.file, Sought::At(at)));
                    }
                    return Some(KeyResult::Consumed);
                }
                _ => {}
            }
        }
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
            KeyCode::Char('u') => { self.users_of(cx.editor, cursor); KeyResult::Consumed }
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
        ("s", "find words: in names, comments and code"),
        ("C-d C-u", "scroll the right side"),
        ("n N", "the next place, the one before, in what was found"),
        ("Enter", "open in the editor"),
    ]
}
