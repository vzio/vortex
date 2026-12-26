//! ROUGH: the Index in words: the path, the list as plain rows, and beside it always the thing
//! itself (a function's code; a file's first comment and what it defines; a folder's own words and
//! what its parts are for). And the search for words, with the code beside each place.

use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_codex_layout::index::{Column, Entry};
use vortex_codex_layout::sections::SectionKind;
use vortex_codex_layout::{Graph, Kind};
use vortex_view::graphics::Rect;
use vortex_view::{input::KeyEvent, keyboard::KeyCode, Editor};

use super::look::{holds, Hit};
use super::page::{related, Page, Styled};
use std::path::PathBuf;

use super::said::{children, cut, sentence, short, starts, symbols, width, wrap, Ink};
use super::{Codex, KeyResult, Place};
use crate::codex::session::{self, Session};

pub enum Line {
    Say(Vec<(String, Ink)>),
    Code(usize, Styled),
}

#[derive(Default)]
pub struct Find {
    query: String,
    /// What the hits are of, and whether they have all of it.
    looked: Option<(String, bool)>,
    hits: Vec<Hit>,
    at: usize,
    top: usize,
    /// How far the code beside is moved.
    down: isize,
    /// One went down into the hits: letters are keys there, not the query.
    choosing: bool,
    /// What was looked for the last time: a letter begins anew.
    kept: bool,
    /// Whether the fields were known.
    typed: bool,
}

#[derive(Default)]
pub struct List {
    pub page: Option<Page>,
    /// Where the thing itself goes.
    pub room: Option<Rect>,
    top: usize,
    pub finding: bool,
    find: Find,
    entries: Option<((u64, u64), Vec<vortex_codex_layout::NodeId>)>,
    thing: Option<(NodeId, usize, u64, Vec<Line>)>,
    /// A function gone into by its place: its file, its line, the line that it was come to for.
    pub deep: Option<(NodeId, usize, Option<usize>)>,
    /// The column it was come to at, from the text.
    pub column: usize,
    /// `V` on a line of a function: into it, once the files' names are read.
    pub into: bool,
}

impl Codex {
    fn plan(&mut self, width_: usize, height: usize) -> (usize, usize, usize) {
        let path = if width_ >= 100 { 16 } else { 0 };
        let list = if self.list.finding { (width_ * 2 / 5).clamp(30, 64) } else { (width_ * 3 / 10).clamp(28, 56) };
        let x = path + list;
        let band = if self.place.focus == Model::ROOT && !self.list.finding && height > 14 { 3 } else { 0 };
        self.list.room = Some(Rect { x: x as u16, y: band as u16, width: (width_ - x) as u16, height: (height - band) as u16 });
        (path, list, band)
    }

    pub(super) fn update_list(&mut self, session: &Session, editor: &Editor, all: usize, height: usize) {
        self.list.page = None;
        let (path, list, band) = self.plan(all, height);
        let mut page = Page::default();
        if self.list.finding {
            self.lay_find(session, editor, &mut page, path, list, all, height);
            self.list.page = Some(page);
            return;
        }
        let (Some(map), Some(model)) = (&session.map, &session.model) else { return };
        let Some(column) = self.index.as_ref().and_then(|(_, _, index)| index.middle()).cloned() else { return };
        // where one is
        if path > 0 {
            let mut up: Vec<_> = map.graph.ancestors(column.parent).collect();
            if up.first() != Some(&column.parent) {
                up.insert(0, column.parent);
            }
            for (y, id) in up.iter().rev().enumerate().take(height) {
                let node = map.graph.node(*id);
                let ink = if *id == column.parent { Ink::Name } else { Ink::Dim };
                page.put(1 + y.min(3), y, &node.name, path - 2 - y.min(3), ink);
            }
        }
        if band > 0 {
            self.lay_band(session, &mut page, path, all);
        }
        let (map, model) = (session.map.as_ref().unwrap(), session.model.as_ref().unwrap());
        let folder = model.node(self.place.focus).kind.clone();
        let _ = folder;
        // the rows: an empty section is one
        struct Said {
            entry: Option<usize>,
            head: bool,
            left: Vec<(String, Ink)>,
            right: String,
        }
        let mut rows: Vec<Said> = Vec::new();
        for (at, entry) in column.entries.iter().enumerate() {
            match *entry {
                Entry::Heading(section) => {
                    let of = &column.sections[section];
                    let name = of.kind.heading().unwrap_or("").to_string();
                    let empty = of.is_empty();
                    let note = if empty { Self::section_note(session, editor, model, self.place.focus, of.kind).unwrap_or_default() } else { String::new() };
                    if empty && note == "none" {
                        continue;
                    }
                    if !rows.is_empty() && !empty {
                        rows.push(Said { entry: None, head: false, left: Vec::new(), right: String::new() });
                    }
                    let count = if empty { note.lines().next().unwrap_or("").to_string() } else { of.count().to_string() };
                    rows.push(Said { entry: None, head: true, left: vec![(name + "  ", Ink::Heading), (count, Ink::Dim)], right: String::new() });
                }
                Entry::Note(section) => {
                    // (said with its heading; a folder's children have none)
                    if column.sections[section].kind.heading().is_none() {
                        let note = Self::section_note(session, editor, model, self.place.focus, column.sections[section].kind).unwrap_or_default();
                        rows.push(Said { entry: None, head: false, left: vec![(note, Ink::Dim)], right: String::new() });
                    }
                }
                Entry::Item(section, index) => {
                    let of = &column.sections[section];
                    let number = (column.number(section, index) + " ", Ink::Key);
                    if let Some(text) = of.text(index) {
                        rows.push(Said { entry: Some(at), head: false, left: vec![number, (text.title.clone(), Ink::Name)], right: text.line.clone() });
                        continue;
                    }
                    let Some(&id) = of.items.get(index) else { continue };
                    let node = map.graph.node(id);
                    let own = matches!(of.kind, SectionKind::Children | SectionKind::Symbols | SectionKind::Members | SectionKind::Seen);
                    let right = match of.labels.get(&id) {
                        Some(label) => label.clone(),
                        None if own => short(map.graph.total_lines(id)),
                        None => {
                            let path = map.graph.path(node.parent.unwrap_or(Graph::ROOT));
                            path.rsplit('/').next().unwrap_or("").to_string()
                        }
                    };
                    let (name, ink) = match node.kind {
                        Kind::Folder => (format!("{}/", node.name), Ink::Folder),
                        // (what it is a method of is said beside it)
                        _ => (node.name.rsplit_once(").").map_or(node.name.as_str(), |(_, name)| name).to_string(), if node.aside { Ink::Text } else { Ink::Name }),
                    };
                    rows.push(Said { entry: Some(at), head: false, left: vec![number, (name, ink)], right });
                }
            }
        }
        let high = if rows.len() > height - band { height - band - 1 } else { height - band };
        let on = column.marked.and_then(|marked| rows.iter().position(|row| row.entry == Some(marked)));
        let here = on.unwrap_or(0);
        // the heading of the first in sight too
        let above = if here > 0 && rows[here - 1].head { here - 1 } else { here };
        let mut top = self.list.top.min(above);
        if here + 2 > top + high {
            top = here + 2 - high;
        }
        top = top.min(rows.len().saturating_sub(high));
        self.list.top = top;
        for (y, row) in rows.iter().enumerate().skip(top).take(high) {
            let line = band + y - top;
            if on == Some(y) {
                page.marks.push((path, line, list - 1, true));
            }
            let end = path + list - 2;
            let mut x = path + 1;
            // (the name before what is said of it)
            let name: usize = row.left.iter().map(|(text, _)| width(text)).sum();
            let room = (list - 3).saturating_sub(name + 1);
            let right = if room >= 4 { cut(&row.right, room.min(list / 2)) } else { String::new() };
            for (text, ink) in &row.left {
                x = page.put(x, line, text, end.saturating_sub(x), *ink);
            }
            page.right(end, line, &right, Ink::Dim);
        }
        if rows.len() > top + high {
            page.right(path + list - 2, height - 1, &format!(" {} more ", rows.len() - top - high), Ink::Key);
        }
        self.list.page = Some(page);
        self.lay_beside(session, editor, &column);
    }

    /// The project in two lines, over the first level: what it says it is, where it starts.
    fn lay_band(&mut self, session: &Session, page: &mut Page, path: usize, all: usize) {
        let (Some(map), Some(model)) = (&session.map, &session.model) else { return };
        let x = path + 1;
        let said = self.said.folder(&model.root).map(|said| sentence(&said[0])).unwrap_or_default();
        page.put(x, 0, if said.is_empty() { "(no README that says what it is)" } else { &said }, all - x - 1, Ink::Text);
        let epoch = session.epoch();
        let (done, of) = session.names_read().unwrap_or((1, 1));
        if done >= of && self.list.entries.as_ref().is_none_or(|(at, _)| *at != epoch) {
            self.list.entries = Some((epoch, starts(map)));
        }
        let entries: Vec<String> = self.list.entries.iter().flat_map(|(_, all)| all.iter().take(4)).map(|&id| map.graph.path(id)).collect();
        let end = page.put(x, 1, "Starts in  ", all, Ink::Heading);
        let text = match (entries.is_empty(), done < of) {
            (_, true) => format!("{done} of {of} files read"),
            (true, _) => "no file that says so".into(),
            _ => entries.join("   "),
        };
        page.put(end, 1, &text, all - end - 1, Ink::Name);
    }

    /// What is beside the list, for what has no code of its own.
    fn lay_beside(&mut self, session: &Session, editor: &Editor, column: &Column) {
        let Some(model) = &session.model else { return };
        let hovered = column.marked.and_then(|entry| column.item(entry)).and_then(|(_, id)| session.map.as_ref()?.to_model.get(&id).copied());
        if column.marked.is_some_and(|entry| column.text(entry).is_some()) && self.beside.hit().is_none() {
            return;
        }
        let id = hovered.unwrap_or(self.place.focus);
        if !matches!(model.node(id).kind, NodeKind::Repo | NodeKind::Folder | NodeKind::File { .. } | NodeKind::Dependency) || self.beside.page.is_some() {
            return;
        }
        let Some(room) = self.list.room else { return };
        let (x, wide, high) = (room.x as usize + 1, room.width as usize - 1, room.height as usize);
        let version = session.version * 64 + session.names_read().map_or(0, |(done, of)| (done * 60 / of.max(1)) as u64);
        if self.list.thing.as_ref().is_none_or(|(of, was, at, _)| (*of, *was, *at) != (id, wide, version)) {
            let same = self.list.thing.as_ref().is_some_and(|(of, ..)| *of == id);
            let mut lines = self.thing(session, editor, id, wide);
            if matches!(model.node(id).kind, NodeKind::Folder) {
                // (whose inside this is)
                lines.insert(0, Line::Say(vec![(format!("In {}/", model.node(id).name.trim_end_matches('/')), Ink::Heading)]));
            }
            self.list.thing = Some((id, wide, version, lines));
            if !same {
                self.beside.top(0);
            }
        }
        let Some((_, _, _, lines)) = &self.list.thing else { return };
        let mut page = Page::default();
        let down = self.beside.rest(lines.len(), high);
        for (y, line) in lines.iter().skip(down).take(high).enumerate() {
            let y = y + room.y as usize;
            match line {
                Line::Say(bits) => {
                    let mut at = x;
                    for (text, ink) in bits {
                        at = page.put(at, y, text, (x + wide).saturating_sub(at), *ink);
                    }
                }
                Line::Code(line, code) => {
                    page.right(x + 4, y, &line.to_string(), Ink::Key);
                    page.styled(x + 5, y, code, 0, wide.saturating_sub(5));
                }
            }
        }
        let left = lines.len().saturating_sub(down + high);
        if left > 0 {
            page.right(x + wide, room.y as usize + high - 1, &format!(" {left} more: C-d "), Ink::Dim);
        }
        self.beside.page = Some(page);
    }

    fn thing(&mut self, session: &Session, editor: &Editor, id: NodeId, wide: usize) -> Vec<Line> {
        let mut out = Vec::new();
        let (Some(model), Some(map)) = (&session.model, &session.map) else { return out };
        let node = model.node(id).clone();
        let path = model.root.join(model.path(id));
        let text_wide = wide.min(92);
        let say = |text: String, ink: Ink| Line::Say(vec![(text, ink)]);
        let relation = |out: &mut Vec<Line>, name: &str, kind: SectionKind| {
            let found = related(map, id, kind);
            if found.is_empty() {
                return;
            }
            let names: Vec<&str> = found.iter().take(12).map(|(id, _)| model.node(*id).name.as_str()).collect();
            let head = format!("{name:<13}");
            let room = wide.saturating_sub(18);
            let mut line = String::new();
            let mut told = 0;
            for name in names {
                if width(&line) + width(name) + 2 > room {
                    break;
                }
                if told > 0 {
                    line.push_str(", ");
                }
                line.push_str(name);
                told += 1;
            }
            let more = if found.len() > told { format!(" +{}", found.len() - told) } else { String::new() };
            out.push(Line::Say(vec![(head, Ink::Heading), (line, Ink::Text), (more, Ink::Dim)]));
        };
        match node.kind {
            NodeKind::Repo | NodeKind::Folder => {
                for paragraph in self.said.folder(&path).iter().flat_map(|said| said.iter().take(2)) {
                    out.extend(wrap(paragraph, text_wide).into_iter().take(6).map(|line| say(line, Ink::Text)));
                    out.push(say(String::new(), Ink::Text));
                }
                let Some(&at) = map.to_graph.get(&id) else { return out };
                let (code, other) = children(map, at);
                let most = code.iter().map(|&id| width(&map.graph.node(id).name) + 1).max().unwrap_or(0).min(wide * 2 / 5).max(8);
                for one in code.iter().filter_map(|id| map.to_model.get(id).copied()).take(80) {
                    let (said, own) = self.said.purpose(session, one);
                    let folder = matches!(model.node(one).kind, NodeKind::Folder);
                    let name = cut(&format!("{}{}", model.node(one).name, if folder { "/" } else { "" }), most);
                    let pad = " ".repeat(most.saturating_sub(width(&name)) + 1);
                    out.push(Line::Say(vec![(name + pad.as_str(), if folder { Ink::Folder } else { Ink::Name }), (said, if own { Ink::Text } else { Ink::Dim })]));
                }
                if !other.is_empty() {
                    let names: Vec<&str> = other.iter().take(30).map(|&id| map.graph.node(id).name.as_str()).collect();
                    out.push(say(String::new(), Ink::Text));
                    out.push(say(format!("{} without code  {}", other.len(), names.join(", ")), Ink::Dim));
                }
            }
            NodeKind::File { code, .. } => {
                if !code {
                    let text = self.said.text(&path);
                    let lines = self.inks.code(editor, &path, &text, 0, 400);
                    out.extend(lines.iter().cloned().enumerate().map(|(at, line)| Line::Code(at + 1, line)));
                    return out;
                }
                for paragraph in self.said.head(&path).iter().take(3) {
                    out.extend(wrap(paragraph, text_wide).into_iter().take(8).map(|line| say(line, Ink::Text)));
                    out.push(say(String::new(), Ink::Text));
                }
                let before = out.len();
                relation(&mut out, "used by", SectionKind::ImportedBy);
                relation(&mut out, "uses", SectionKind::Imports);
                relation(&mut out, "packages", SectionKind::Dependencies);
                relation(&mut out, "changes with", SectionKind::ChangesWith);
                if out.len() > before {
                    out.push(say(String::new(), Ink::Text));
                }
                let text = self.said.text(&path);
                // what it defines, by its first line
                let (list, dropped) = symbols(model, map, id);
                let mut at: Vec<(usize, usize)> = Vec::new();
                for one in list {
                    at.extend(model.node(one).span.map(|span| (span.start.0 as usize, 0)));
                    if matches!(model.node(one).kind, NodeKind::Type) {
                        at.extend(symbols(model, map, one).0.into_iter().filter(|&id| matches!(model.node(id).kind, NodeKind::Member { callable: true }) && model.file_of(id) == Some(id_of(model, one)))
                            .filter_map(|id| model.node(id).span).map(|span| (span.start.0 as usize, 2)));
                    }
                }
                if at.is_empty() {
                    at.extend(session.names.get(&id).into_iter().flatten().map(|name| (name.at.0 as usize, 0)));
                    at.sort();
                }
                let mut last = usize::MAX;
                for (line, indent) in at {
                    let from = self.said.begins(&path, line);
                    if from == last {
                        continue;
                    }
                    last = from;
                    for line in self.said.over(&path, line).iter().take(1) {
                        out.push(say(format!("     {}{}", " ".repeat(indent), cut(&sentence(line), wide.saturating_sub(6 + indent))), Ink::Dim));
                    }
                    let lines = self.inks.code(editor, &path, &text, from, from + 1);
                    out.extend(lines.iter().cloned().map(|line| Line::Code(from + 1, line)));
                }
                if dropped > 0 {
                    out.push(say(format!("     and {dropped} constants of one line"), Ink::Dim));
                }
            }
            _ => {
                relation(&mut out, "used by", SectionKind::ImportedBy);
                relation(&mut out, "parts used", SectionKind::Used);
            }
        }
        out
    }

    // ---- the search

    #[allow(clippy::too_many_arguments)]
    fn lay_find(&mut self, session: &Session, editor: &Editor, page: &mut Page, _path: usize, list: usize, all: usize, height: usize) {
        let Some(model) = &session.model else { return };
        self.beside.page = None;
        let reading = session.names_read().is_some_and(|(done, of)| done < of);
        let typed = self.grown.kinds().is_some();
        if self.list.find.looked.as_ref().is_none_or(|(of, _)| *of != self.list.find.query || reading) || self.list.find.typed != typed {
            self.list.find.typed = typed;
            if let Some((hits, whole)) = self.beside.words.find_or_near(session, &self.list.find.query) {
                let fresh = self.list.find.looked.as_ref().is_none_or(|(of, _)| *of != self.list.find.query);
                let find = &mut self.list.find;
                let hits = with_fields(hits, session, self.grown.kinds(), &find.query);
                (find.hits, find.looked) = (hits, Some((find.query.clone(), whole)));
                find.hits.truncate(300);
                if fresh {
                    (find.at, find.top) = (0, 0);
                }
            }
        }
        let find = &self.list.find;
        let end = page.put(1, 0, "words: ", 20, Ink::Heading);
        let start = end;
        let end = page.put(end, 0, &find.query, list.max(40), Ink::Name);
        if find.kept {
            page.marks.push((start, 0, end - start, true));
        }
        page.marks.push((end, 0, 1, true));
        page.right(all - 1, 0, "Enter goes into it   ↓ ↑ to choose   Esc closes", Ink::Key);
        let ready = find.looked.as_ref().is_some_and(|(of, _)| *of == find.query);
        let note = match (&find.looked, find.query.trim().is_empty()) {
            (_, true) => "in names, comments, code and messages".to_string(),
            _ if !ready => "reading the files…".into(),
            _ if find.hits.is_empty() => "nowhere".into(),
            (Some((_, false)), _) => "nothing has all of it; the nearest:".into(),
            _ => String::new(),
        };
        page.put(end + 2, 0, &note, all.saturating_sub(end + 3), Ink::Dim);
        if find.query.trim().is_empty() || find.hits.is_empty() {
            return;
        }
        let rows = height - 1;
        // the hits, by where: a name first
        let mut lines: Vec<Option<usize>> = Vec::new();
        for at in 0..find.hits.len() {
            if at > 0 && find.hits[at - 1].named && !find.hits[at].named {
                lines.push(None);
            }
            lines.push(Some(at));
        }
        let on = lines.iter().position(|line| *line == Some(find.at)).unwrap_or(0);
        let top = find.top.min(on).max((on + 1).saturating_sub(rows));
        self.list.find.top = top;
        let find = &self.list.find;
        for (y, line) in lines.iter().skip(top).take(rows).enumerate() {
            let y = y + 1;
            let Some(at) = line else {
                page.put(1, y, "said in", list - 2, Ink::Dim);
                continue;
            };
            let hit = &find.hits[*at];
            if *at == find.at {
                page.marks.push((0, y, list - 1, true));
            }
            let end = page.put(1, y, &hit.name, list * 3 / 5, Ink::Name);
            let path = model.path(hit.file).display().to_string();
            let room = (list - 2).saturating_sub(end + 1);
            let long = width(&path);
            let tail = if long > room { format!("…{}", path.chars().skip(long + 1 - room.max(1)).collect::<String>()) } else { path };
            page.right(list - 2, y, &tail, Ink::Dim);
        }
        let Some(hit) = find.hits.get(find.at).cloned() else { return };
        let query = find.query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let path = model.root.join(model.path(hit.file));
        let text = self.said.text(&path);
        let (x, wide) = (list, all - list);
        page.put(x, 1, &format!("{}:{}", model.path(hit.file).display(), hit.line + 1), wide, Ink::Dim);
        let rows = height - 2;
        let whole = hit.at.is_none() && hit.named;
        let (from, to) = if whole { (0, text.len().min(400)) } else { (hit.from.max(hit.line.saturating_sub(300)), hit.to.min(hit.line + 300).min(text.len())) };
        let to = to.max(from + 1).min(text.len());
        let count = |line: &str| { let line = line.to_lowercase(); words.iter().filter(|word| holds(&line, word, false)).count() };
        let best = (from..to).map(|at| count(&text[at])).max().unwrap_or(0);
        let start = ((hit.line.saturating_sub(rows / 3) as isize + self.list.find.down).max(0) as usize).max(from).min(to.saturating_sub(rows).max(from));
        let code = self.inks.code(editor, &path, &text, from, to);
        let mut y = 0;
        for at in start..to {
            if y >= rows {
                break;
            }
            page.right(x + 5, y + 2, &(at + 1).to_string(), Ink::Key);
            let took = code.get(at - from).map_or(1, |line| page.wrapped(x + 6, y + 2, line, wide.saturating_sub(6), (rows - y).min(4)));
            if best > 0 && count(&text[at]) == best {
                (0..took).for_each(|more| page.marks.push((x, y + 2 + more, wide, false)));
            }
            y += took;
        }
    }

    /// Keys while words are looked for: what is typed is the query.
    pub(super) fn find_key(&mut self, key: KeyEvent, editor: &Editor) -> Option<KeyResult> {
        if !self.list.finding {
            return None;
        }
        let find = &mut self.list.find;
        let last = find.hits.len().saturating_sub(1);
        find.down = 0;
        let kept = std::mem::take(&mut find.kept);
        let code = match key.code {
            KeyCode::Char('j') if find.choosing => KeyCode::Down,
            KeyCode::Char('k') if find.choosing => KeyCode::Up,
            KeyCode::Char('l') if find.choosing => KeyCode::Enter,
            KeyCode::Char('h') if find.choosing => KeyCode::Esc,
            KeyCode::Char('s') if find.choosing => {
                self.start_find();
                return Some(KeyResult::Consumed);
            }
            code => code,
        };
        find.choosing = matches!(code, KeyCode::Down | KeyCode::Up | KeyCode::Tab | KeyCode::PageDown | KeyCode::PageUp);
        match code {
            KeyCode::Char(c) => {
                // (what was looked for before is there until something is typed)
                if kept {
                    find.query.clear();
                }
                find.query.push(c);
            }
            KeyCode::Backspace => {
                find.query.pop();
            }
            KeyCode::Down | KeyCode::Tab => find.at = (find.at + 1).min(last),
            KeyCode::Up => find.at = find.at.saturating_sub(1),
            KeyCode::PageDown => find.at = (find.at + 15).min(last),
            KeyCode::PageUp => find.at = find.at.saturating_sub(15),
            KeyCode::Esc => self.list.finding = false,
            KeyCode::Enter | KeyCode::Right => {
                let hit = find.hits.get(find.at).cloned()?;
                self.list.finding = false;
                return Some(self.go_hit(editor, &hit));
            }
            _ => {}
        }
        Some(KeyResult::Consumed)
    }

    /// `C-d` and `C-u` while words are looked for: the code beside.
    pub(super) fn find_command(&mut self, name: &str) -> bool {
        if !self.list.finding {
            return false;
        }
        match name {
            "page_cursor_half_down" | "half_page_down" => self.list.find.down += 12,
            "page_cursor_half_up" | "half_page_up" => self.list.find.down -= 12,
            _ => {}
        }
        vortex_event::request_redraw();
        true
    }

    pub(super) fn start_find(&mut self) {
        self.list.finding = true;
        let find = &mut self.list.find;
        (find.kept, find.choosing, find.down) = (!find.query.is_empty(), false, 0);
    }

    /// To where a hit is: its function's page at the line, the file's level, the text itself.
    pub(super) fn go_hit(&mut self, editor: &Editor, hit: &Hit) -> KeyResult {
        let what = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            Some((model.root.join(model.path(hit.file)), matches!(model.node(hit.file).kind, NodeKind::File { code: true, .. })))
        }).flatten();
        let Some((path, code)) = what else { return KeyResult::Consumed };
        if !code {
            return KeyResult::Open(path, Some(hit.line));
        }
        self.text = None;
        self.go(Place { focus: hit.file, cursor: hit.file, section: 0, camera: None });
        self.cursor_at = hit.at.map(|at| (hit.file, super::Sought::At(at)));
        if hit.at.is_some() {
            let line = hit.at.map_or(hit.line, |at| at.0 as usize);
            self.list.deep = Some((hit.file, line, (!hit.named).then_some(hit.line)));
        }
        self.grown.field = hit.field;
        KeyResult::Consumed
    }
}

/// The fields whose name is what is looked for, first; those that have it in their name after the other names.
fn with_fields(mut hits: Vec<Hit>, session: &Session, kinds: Option<&crate::steps::read::kinds::Kinds>, query: &str) -> Vec<Hit> {
    let bare = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let word = bare(query);
    let (Some(kinds), Some(model), true) = (kinds, &session.model, word.len() > 2) else { return hits };
    let mut found: Vec<(bool, &String, &(std::sync::Arc<std::path::Path>, String, usize, bool))> = kinds
        .fields.iter().filter(|(name, _)| bare(name).contains(&word)).flat_map(|(name, of)| of.iter().map(move |one| (name, one)))
        .filter(|(_, one)| !one.3).map(|(name, one)| (bare(name) != word, name, one)).collect();
    found.sort_by_key(|(near, name, one)| (*near, name.len(), one.0.clone(), one.2));
    let files: std::collections::HashMap<PathBuf, NodeId> = model.files().map(|id| (model.root.join(model.path(id)), id)).collect();
    let mut last = hits.iter().take_while(|hit| hit.named).count();
    // (a function or a type of exactly that name comes before a field)
    let mut first = hits.iter().take_while(|hit| hit.named && bare(&hit.name) == word).count();
    for (near, name, (path, owner, at, _)) in found.into_iter().take(12) {
        let Some(&file) = files.get(&**path) else { continue };
        let Some((_, def, _)) = kinds.of.get(owner).and_then(|of| of.iter().find(|one| one.0 == *path)) else { continue };
        let Some(field) = def.fields.iter().find(|field| field.at == *at) else { continue };
        let hit = Hit { file, at: Some((def.line as u32, 0)), name: format!("{owner}.{name}"), line: field.line, from: def.line, to: field.line + 8, named: true, field: Some(*at) };
        hits.insert(if near { last } else { first }, hit);
        first += usize::from(!near);
        last += 1;
    }
    hits
}

fn id_of(model: &Model, id: NodeId) -> NodeId {
    model.file_of(id).unwrap_or(id)
}
