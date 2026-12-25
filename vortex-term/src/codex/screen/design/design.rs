//! ROUGH, design A, the radical one: the door is a question. There is no tree to walk: the Index
//! is a prompt that is always there, and what you type is looked for in the names, the comments
//! and the code at once. What it finds has a page, whose lines lead on: who calls it, what it
//! calls. The first page, before a question, says what the repository says of itself.

use std::sync::{Arc, OnceLock};

use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_codex_layout::sections::SectionKind;
use vortex_view::{
    input::KeyEvent,
    keyboard::{KeyCode, KeyModifiers},
    Editor,
};

use super::page::{related, whole, Page, Styled};
use super::said::{children, cut, sentence, short, starts, symbols, width, wrap, Ink};
use super::{describe, Codex, KeyResult, Place, Sought};
use crate::codex::session::{self, Session};

pub const CONTROL: bool = true;

struct Doc {
    file: NodeId,
    low: Vec<String>,
    aside: bool,
}

#[derive(Debug, Clone)]
struct Hit {
    file: NodeId,
    /// A definition (its name's place), or the file.
    at: Option<(u32, u32)>,
    name: String,
    line: usize,
    said: String,
    times: usize,
    named: bool,
}

#[derive(Debug, Clone)]
enum To {
    /// Its page.
    Page(NodeId),
    /// The editor at it.
    Open(NodeId),
    Hit(Hit),
}

struct Row {
    heading: Option<String>,
    to: To,
}

#[derive(Default)]
pub struct Design {
    query: String,
    corpus: Arc<OnceLock<Vec<Doc>>>,
    reading: bool,
    found: Option<(String, usize, Vec<Hit>)>,
    of: Option<NodeId>,
    at: usize,
    scroll: usize,
    down: usize,
    rows: Vec<Row>,
    stack: Vec<(String, Option<NodeId>, usize)>,
    seen: Option<NodeId>,
    shown: String,
    height: usize,
}

enum Piece {
    Say(String, Ink),
    Two(String, Ink, String, Ink),
    Code(Styled, bool),
}

fn comment(line: &str) -> bool {
    let line = line.trim_start();
    ["//", "/*", "*", "# ", "--", "\"\"\""].iter().any(|open| line.starts_with(open))
}

impl Codex {
    fn look(&mut self, session: &Session) {
        let Some(model) = &session.model else { return };
        let Some(corpus) = self.design.corpus.get() else { return };
        let names_read = session.names.len();
        let query = self.design.query.trim().to_lowercase();
        if self.design.found.as_ref().is_some_and(|(of, read, _)| *of == query && *read == names_read) {
            return;
        }
        let words: Vec<&str> = query.split_whitespace().take(8).collect();
        let mut hits: Vec<(i64, Hit)> = Vec::new();
        if !words.is_empty() {
            let all: u32 = (1 << words.len()) - 1;
            let mask = |text: &str| words.iter().enumerate().fold(0u32, |mask, (at, word)| if text.contains(word) { mask | 1 << at } else { mask });
            for doc in corpus {
                if model.node(doc.file).gone { continue }
                let path = model.path(doc.file).display().to_string();
                let low = path.to_lowercase();
                let in_path = mask(&low);
                let file_name = model.node(doc.file).name.to_lowercase();
                let aside = if doc.aside { 60 } else { 0 };
                if in_path == all && mask(&file_name) != 0 {
                    let exact = file_name.split('.').next() == Some(&query);
                    let score = 70 + if exact { 25 } else { 0 } - path.matches('/').count() as i64 - aside;
                    hits.push((score, Hit { file: doc.file, at: None, name: model.node(doc.file).name.clone(), line: 0, said: String::new(), times: 0, named: true }));
                }
                let empty = Vec::new();
                let names = session.names.get(&doc.file).unwrap_or(&empty);
                let mut names: Vec<(usize, (u32, u32), &str)> = names.iter().map(|name| (name.at.0 as usize, name.at, &*name.name)).collect();
                names.sort();
                // what each definition holds, by the lines up to the next one
                let mut parts: Vec<(usize, usize, Option<usize>)> = vec![(0, names.first().map_or(doc.low.len(), |name| name.0), None)];
                for (at, name) in names.iter().enumerate() {
                    // the comment over it is its own
                    let mut from = name.0.min(doc.low.len());
                    while from > 0 && comment(&doc.low[from - 1]) { from -= 1 }
                    if let Some(last) = parts.last_mut() { last.1 = last.1.min(from) }
                    parts.push((from, names.get(at + 1).map_or(doc.low.len(), |next| next.0), Some(at)));
                }
                for (from, to, name) in parts {
                    let mut seen = 0;
                    let (mut best, mut best_line, mut times, mut said) = (0, from, 0, false);
                    for line in from..to.min(doc.low.len()) {
                        let here = mask(&doc.low[line]);
                        if here == 0 { continue }
                        seen |= here;
                        let score = here.count_ones() * 4 + comment(&doc.low[line]) as u32;
                        if here == all { times += 1; said |= comment(&doc.low[line]) }
                        if score > best { (best, best_line) = (score, line) }
                    }
                    let own = name.map_or(0, |at| mask(&names[at].2.to_lowercase()));
                    let whole_name = own | in_path;
                    if seen != all && !(own != 0 && whole_name == all) && (own | seen) != all { continue }
                    let named = own != 0 && whole_name == all;
                    let mut score = best as i64 * 3 + (times as i64).min(6) * 2 + if said { 8 } else { 0 } - aside;
                    if times == 0 { score -= 14 }
                    score += in_path.count_ones() as i64 * 3 + own.count_ones() as i64 * 9;
                    if named {
                        let low = names[name.unwrap()].2.to_lowercase();
                        score += if low == query || low == query.replace(' ', "") || low == query.replace(' ', "_") { 80 } else if own == all { 45 } else { 15 };
                    }
                    hits.push((score, Hit {
                        file: doc.file,
                        at: name.map(|at| names[at].1),
                        name: name.map_or_else(|| model.node(doc.file).name.clone(), |at| names[at].2.to_string()),
                        line: if named && times == 0 { name.map_or(from, |at| names[at].0) } else { best_line },
                        said: String::new(),
                        times,
                        named,
                    }));
                }
            }
            hits.sort_by_key(|(score, hit)| (!hit.named, std::cmp::Reverse(*score)));
            // a word in a thousand places: those that say it best
            let named = hits.iter().filter(|(_, hit)| hit.named).count();
            let keep = named.min(40);
            hits = hits.drain(..).enumerate().filter(|(at, (_, hit))| if hit.named { *at < keep } else { *at < named + 120 }).map(|(_, hit)| hit).collect();
        }
        let mut hits: Vec<Hit> = hits.into_iter().map(|(_, hit)| hit).collect();
        for hit in &mut hits {
            let text = self.said.text(&model.root.join(model.path(hit.file)));
            hit.said = text.get(hit.line).map(|line| line.trim().to_string()).unwrap_or_default();
        }
        self.design.found = Some((query, names_read, hits));
    }

    fn make_rows(&mut self, session: &Session, editor: &Editor) -> (Vec<Row>, Vec<Piece>) {
        let mut rows: Vec<Row> = Vec::new();
        let mut say = Vec::new();
        let (Some(model), Some(map)) = (&session.model, &session.map) else { return (rows, say) };
        let headed = |rows: &mut Vec<Row>, heading: String, ids: Vec<NodeId>| {
            for (at, id) in ids.into_iter().enumerate() {
                rows.push(Row { heading: (at == 0).then(|| heading.clone()), to: To::Page(id) });
            }
        };
        if !self.design.query.trim().is_empty() {
            self.look(session);
            let Some((_, _, hits)) = &self.design.found else {
                say.push(Piece::Say("reading the files...".into(), Ink::Dim));
                return (rows, say);
            };
            let named = hits.iter().filter(|hit| hit.named).count();
            // the first names, then what says it, then the other names
            let lead = if hits.len() > named { named.min(6) } else { named };
            let order = hits[..lead].iter().chain(&hits[named..]).chain(&hits[lead..named]);
            let mut last = 0;
            for (at, hit) in order.enumerate() {
                let part = if at < lead { 1 } else if at < lead + hits.len() - named { 2 } else { 3 };
                let heading = (part != last).then(|| match part {
                    1 => format!("Named so  {named}"),
                    2 => format!("Say it  {}", hits.len() - named),
                    _ => "Also named so".to_string(),
                });
                last = part;
                rows.push(Row { heading, to: To::Hit(hit.clone()) });
            }
            if rows.is_empty() {
                let reading = session.names_read().map(|(done, of)| format!(" ({done} of {of} files read)")).unwrap_or_default();
                say.push(Piece::Say(format!("Nothing has all of these words{reading}"), Ink::Dim));
            }
            return (rows, say);
        }
        let id = self.design.of.unwrap_or(Model::ROOT);
        let node = model.node(id);
        let path = model.root.join(model.path(id));
        let of = |id| map.to_model.get(&id).copied();
        match node.kind {
            NodeKind::Repo | NodeKind::Folder => {
                if let Some(said) = self.said.folder(&path) {
                    say.extend(said.iter().take(2).map(|text| Piece::Say(text.clone(), Ink::Text)));
                }
                if id == Model::ROOT {
                    headed(&mut rows, "It starts in".into(), starts(map).into_iter().take(4).filter_map(of).collect());
                }
                let Some(&at) = map.to_graph.get(&id) else { return (rows, say) };
                let (code, other) = children(map, at);
                headed(&mut rows, "It is made of".into(), code.into_iter().filter_map(of).collect());
                headed(&mut rows, "Other files".into(), other.into_iter().filter_map(of).collect());
            }
            NodeKind::Dependency => {
                headed(&mut rows, "Used by".into(), related(map, id, SectionKind::ImportedBy).into_iter().map(|(id, _)| id).collect());
            }
            _ => {
                let file = matches!(node.kind, NodeKind::File { .. });
                rows.push(Row { heading: None, to: To::Open(id) });
                let (list, _) = symbols(model, map, id);
                headed(&mut rows, "In it".into(), list);
                let kinds: &[(SectionKind, &str)] = match file {
                    true => &[(SectionKind::ImportedBy, "Used by"), (SectionKind::Imports, "Uses"), (SectionKind::Dependencies, "Packages"), (SectionKind::ChangesWith, "Changes with")],
                    false => &[(SectionKind::Callers, "Called by"), (SectionKind::Callees, "Calls"), (SectionKind::Implementations, "Implemented by"), (SectionKind::References, "Used in")],
                };
                for &(kind, name) in kinds {
                    if kind == SectionKind::Implementations && !node.interface { continue }
                    let found = related(map, id, kind);
                    if found.is_empty() {
                        let why = Self::why(session, editor, id, kind);
                        if why != "none" { say.push(Piece::Two(format!("{name}: "), Ink::Heading, why, Ink::Dim)) }
                    }
                    headed(&mut rows, format!("{name}  {}", found.len()), found.into_iter().map(|(id, _)| id).collect());
                }
                rows.push(Row { heading: Some("It is in".into()), to: To::Page(node.parent.unwrap_or(Model::ROOT)) });
            }
        }
        (rows, say)
    }

    /// What the row leads to: code around it, or a folder's words and parts.
    fn preview(&mut self, session: &Session, editor: &Editor, to: &To, wide: usize) -> (String, Vec<Piece>, usize) {
        let mut out = Vec::new();
        let (Some(model), Some(map)) = (&session.model, &session.map) else { return Default::default() };
        let (id, line, end) = match to {
            To::Hit(hit) => (hit.file, Some(hit.line), None),
            To::Page(id) | To::Open(id) => {
                let span = model.node(*id).span;
                (*id, span.map(|span| span.start.0 as usize), span.map(|span| span.end.0 as usize + 1))
            }
        };
        let node = model.node(id);
        let path = model.root.join(model.path(id));
        match (&node.kind, line) {
            (NodeKind::Repo | NodeKind::Folder, _) => {
                if let Some(said) = self.said.folder(&path) {
                    for text in said.iter().take(3) {
                        out.extend(wrap(text, wide.min(92)).into_iter().map(|line| Piece::Say(line, Ink::Text)));
                        out.push(Piece::Say(String::new(), Ink::Text));
                    }
                }
                let Some(&at) = map.to_graph.get(&id) else { return Default::default() };
                for one in children(map, at).0.into_iter().filter_map(|id| map.to_model.get(&id).copied()).take(40) {
                    let (said, own) = self.said.purpose(session, one);
                    let most = (wide / 3).max(12);
                    let name = cut(&model.node(one).name, most);
                    out.push(Piece::Two(format!("{name}{}", " ".repeat(most + 1 - width(&name))), Ink::Name, said, if own { Ink::Text } else { Ink::Dim }));
                }
                (whole(model, id), out, 0)
            }
            (NodeKind::Dependency, _) => (node.name.clone(), out, 0),
            (NodeKind::File { code: true, .. }, None) => {
                for text in self.said.head(&path).iter().take(3) {
                    out.extend(wrap(text, wide.min(92)).into_iter().map(|line| Piece::Say(line, Ink::Text)));
                    out.push(Piece::Say(String::new(), Ink::Text));
                }
                let (list, _) = symbols(model, map, id);
                let text = self.said.text(&path);
                if list.is_empty() {
                    let lines = self.inks.code(editor, &path, &text, 0, 200);
                    out.extend(lines.iter().cloned().map(|line| Piece::Code(line, false)));
                }
                for one in list {
                    let Some(span) = model.node(one).span else { continue };
                    if let Some(said) = self.said.over(&path, span.start.0 as usize).first() {
                        let said = cut(&sentence(said), wide.saturating_sub(3));
                        out.push(Piece::Say(format!("  {said}"), Ink::Dim));
                    }
                    let from = self.said.begins(&path, span.start.0 as usize);
                    let lines = self.inks.code(editor, &path, &text, from, from + 1);
                    out.extend(lines.iter().cloned().map(|line| Piece::Code(line, false)));
                }
                (whole(model, id), out, 0)
            }
            _ => {
                let text = self.said.text(&path);
                let line = line.unwrap_or(0).min(text.len());
                let hit = matches!(to, To::Hit(_));
                let mut from = line;
                if hit {
                    from = line.saturating_sub(12);
                } else {
                    while from > 0 && comment(&text[from - 1]) { from -= 1 }
                }
                let to_line = end.unwrap_or(line + 60).max(line + 1);
                let lines = self.inks.code(editor, &path, &text, from, to_line);
                out.extend(lines.iter().cloned().enumerate().map(|(at, one)| Piece::Code(one, hit && from + at == line)));
                (format!("{}:{}", whole(model, id), line + 1), out, if hit { line - from } else { 0 })
            }
        }
    }

    pub(super) fn update_design(&mut self, session: &mut Session, editor: &Editor, wide: usize, height: usize) -> Option<String> {
        session.want_history();
        if !self.design.reading {
            self.design.reading = true;
            let model = session.model.as_ref()?;
            let files: Vec<(NodeId, std::path::PathBuf, bool)> = model.files()
                .filter(|&id| model.node(id).bytes < 400_000)
                .map(|id| (id, model.root.join(model.path(id)), model.node(id).aside)).collect();
            let corpus = self.design.corpus.clone();
            std::thread::spawn(move || {
                let docs = files.into_iter().filter_map(|(file, path, aside)| {
                    let text = String::from_utf8(std::fs::read(path).ok()?).ok()?;
                    Some(Doc { file, low: text.lines().map(str::to_lowercase).collect(), aside })
                }).collect();
                let _ = corpus.set(docs);
                vortex_event::request_redraw();
            });
        }
        let (shown, now) = {
            let session: &Session = session;
            let model = session.model.as_ref()?;
            let map = session.map.as_ref()?;
            // opened on something, or a hit whose symbol is known now
            if self.design.seen != Some(self.place.cursor) && self.place.cursor != Model::ROOT {
                self.design.of = Some(self.place.cursor);
                self.design.query.clear();
                self.design.at = 0;
            }
            self.design.of = self.design.of.map(|id| Self::alive(model, id));
            self.design.seen = Some(self.place.cursor);
            let (rows, say) = self.make_rows(session, editor);
            let mut page = Page::default();
            let end = page.put(0, 0, " find ", 6, Ink::Heading);
            let end = page.put(end, 0, &self.design.query, wide.saturating_sub(12), Ink::Name);
            page.put(end, 0, "▏", 1, Ink::Heading);
            if self.design.query.is_empty() {
                page.put(end + 2, 0, "type words: names, comments and code are searched", wide.saturating_sub(end + 3), Ink::Key);
            }
            let mut y = 1;
            let home = self.design.query.trim().is_empty() && self.design.of.is_none_or(|id| id == Model::ROOT);
            if self.design.query.trim().is_empty() {
                let id = self.design.of.unwrap_or(Model::ROOT);
                page.put(1, y, &whole(model, id), wide - 2, Ink::Heading);
                y += 1;
            }
            for piece in &say {
                match piece {
                    Piece::Say(text, ink) => for line in wrap(text, wide.saturating_sub(2).min(98)).into_iter().take(3) {
                        page.put(1, y, &line, wide - 2, *ink);
                        y += 1;
                    },
                    Piece::Two(a, ink, b, other) => {
                        let end = page.put(1, y, a, wide - 2, *ink);
                        page.put(end, y, b, wide.saturating_sub(end + 1), *other);
                        y += 1;
                    }
                    _ => {}
                }
            }
            let beside = wide >= 100;
            let folder = home || self.design.query.is_empty() && self.design.of.is_some_and(|id| matches!(model.node(id).kind, NodeKind::Folder));
            let room = height.saturating_sub(y);
            let list_wide = if beside { wide * 45 / 100 } else { wide };
            let list_high = if beside || folder { room } else { room * 45 / 100 };
            self.design.at = self.design.at.min(rows.len().saturating_sub(1));
            // the lines of the list: headings and rows
            let mut lines: Vec<(Option<&str>, Option<usize>)> = Vec::new();
            for (at, row) in rows.iter().enumerate() {
                if let Some(heading) = &row.heading { lines.push((Some(heading), None)) }
                lines.push((None, Some(at)));
            }
            let at = lines.iter().position(|(_, row)| *row == Some(self.design.at)).unwrap_or(0);
            if at < self.design.scroll + 1 { self.design.scroll = at.saturating_sub(1) }
            if at >= self.design.scroll + list_high { self.design.scroll = at + 1 - list_high }
            let most = rows.iter().map(|row| match &row.to {
                To::Hit(hit) => width(&hit.name) + 2,
                To::Page(id) | To::Open(id) => width(&model.node(*id).name) + 2,
            }).max().unwrap_or(10).min((list_wide * 2 / 5).max(18));
            let mut shown = Vec::new();
            for (row_y, (heading, row)) in lines.iter().skip(self.design.scroll).take(list_high).enumerate() {
                let y = y + row_y;
                if let Some(heading) = heading {
                    page.put(1, y, heading, list_wide - 2, Ink::Heading);
                    continue;
                }
                let Some(row_at) = *row else { continue };
                if row_at == self.design.at { page.marks.push((0, y, list_wide, true)) }
                match &rows[row_at].to {
                    To::Hit(hit) => {
                        page.put(2, y, &hit.name, most, Ink::Name);
                        let path = model.path(hit.file).display().to_string();
                        let from = 3 + most;
                        let left = list_wide.saturating_sub(from + 1);
                        if hit.named && hit.times == 0 || !beside && hit.named || hit.said.is_empty() {
                            let tail: String = path.chars().rev().take(left).collect::<Vec<_>>().into_iter().rev().collect();
                            page.put(from, y, &tail, left, Ink::Dim);
                        } else {
                            page.put(from, y, &hit.said, left, Ink::Text);
                        }
                    }
                    To::Open(id) => {
                        shown.push(*id);
                        page.put(2, y, &model.node(*id).name, most, Ink::Name);
                        page.put(3 + most, y, "itself: Enter opens it in the editor", list_wide.saturating_sub(4 + most), Ink::Dim);
                    }
                    To::Page(id) => {
                        shown.push(*id);
                        let node = model.node(*id);
                        let folder = matches!(node.kind, NodeKind::Folder);
                        let mut name = node.name.clone();
                        if folder { name.push('/') }
                        if matches!(node.kind, NodeKind::Member { callable: true }) && !name.ends_with(')') { name.push_str("()") }
                        page.put(2, y, &name, most, if folder { Ink::Folder } else { Ink::Name });
                        let lines = map.to_graph.get(id).map_or(0, |&id| map.graph.total_lines(id));
                        page.right(list_wide - 1, y, &short(lines), Ink::Key);
                        let (said, own) = self.said.purpose(session, *id);
                        page.put(3 + most, y, &said, list_wide.saturating_sub(most + 10), if own { Ink::Text } else { Ink::Dim });
                    }
                }
            }
            // what it leads to
            if let Some(row) = rows.get(self.design.at).filter(|_| beside || !folder) {
                let (x, top, wide, high) = match beside {
                    true => (list_wide + 2, y, wide.saturating_sub(list_wide + 3), room),
                    false => (1, y + list_high, wide - 2, room - list_high),
                };
                let (title, pieces, to) = self.preview(session, editor, &row.to, wide);
                if self.design.shown != title {
                    self.design.shown = title.clone();
                    self.design.down = to.saturating_sub(high / 2);
                }
                if beside {
                    for y in top..height { page.put(x - 2, y, "│", 1, Ink::Key); }
                } else {
                    page.put(0, top, &"─".repeat(wide + 2), wide + 2, Ink::Key);
                }
                page.put(x, top, &title, wide, Ink::Heading);
                self.design.down = self.design.down.min(pieces.len().saturating_sub(high.saturating_sub(1)));
                let margin = pieces.iter().filter_map(|piece| match piece {
                    Piece::Code(line, _) => {
                        let text: String = line.iter().map(|(text, _)| text.as_str()).collect();
                        (!text.trim().is_empty()).then(|| text.len() - text.trim_start().len())
                    }
                    _ => None,
                }).min().unwrap_or(0);
                for (at, piece) in pieces.iter().skip(self.design.down).take(high.saturating_sub(1)).enumerate() {
                    let y = top + 1 + at;
                    match piece {
                        Piece::Say(text, ink) => { page.put(x, y, text, wide, *ink); }
                        Piece::Two(a, ink, b, other) => {
                            let end = page.put(x, y, a, wide, *ink);
                            page.put(end, y, b, wide.saturating_sub(end - x), *other);
                        }
                        Piece::Code(line, hit) => {
                            if *hit { page.marks.push((x, y, wide, false)) }
                            page.styled(x, y, line, margin, wide);
                        }
                    }
                }
                let below = pieces.len().saturating_sub(self.design.down + high.saturating_sub(1));
                if below > 0 { page.right(x + wide, height - 1, &format!(" {below} more: C-d "), Ink::Key) }
            }
            self.page = Some(page);
            let now = match rows.get(self.design.at).map(|row| &row.to) {
                _ if !home && self.design.query.trim().is_empty() => self.design.of.unwrap_or(Model::ROOT),
                Some(To::Page(id) | To::Open(id)) => *id,
                Some(To::Hit(hit)) => hit.file,
                None => Model::ROOT,
            };
            self.design.rows = rows;
            self.design.height = height;
            (shown, now)
        };
        self.ask(session, editor, now, &shown);
        let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
        Some(describe(&map.graph, &map.facts, Self::index_id(map, model, now)))
    }

    pub(super) fn design_command(&mut self, _name: &str, _editor: &Editor) -> bool {
        false
    }

    fn page_of(&mut self, id: NodeId) {
        self.design.stack.push((self.design.query.clone(), self.design.of, self.design.at));
        self.design.query.clear();
        self.design.of = Some(id);
        self.design.at = 0;
        self.design.scroll = 0;
        self.cursor_at = None;
        self.place = Place { focus: id, cursor: id, section: 0, camera: None };
        self.design.seen = Some(id);
        self.arrived = true;
    }

    pub(super) fn design_key(&mut self, key: KeyEvent, cx: &mut crate::commands::Context) -> Option<KeyResult> {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let rows = self.design.rows.len();
        let half = (self.design.height / 3).max(1);
        Some(match key.code {
            KeyCode::Char('n') if control => { self.design.at = (self.design.at + 1).min(rows.saturating_sub(1)); KeyResult::Consumed }
            KeyCode::Char('p') if control => { self.design.at = self.design.at.saturating_sub(1); KeyResult::Consumed }
            KeyCode::Down | KeyCode::Tab => { self.design.at = (self.design.at + 1).min(rows.saturating_sub(1)); KeyResult::Consumed }
            KeyCode::Up => { self.design.at = self.design.at.saturating_sub(1); KeyResult::Consumed }
            KeyCode::PageDown => { self.design.at = (self.design.at + half).min(rows.saturating_sub(1)); KeyResult::Consumed }
            KeyCode::PageUp => { self.design.at = self.design.at.saturating_sub(half); KeyResult::Consumed }
            KeyCode::Char('d') if control => { self.design.down += half; KeyResult::Consumed }
            KeyCode::Char('u') if control => { self.design.down = self.design.down.saturating_sub(half); KeyResult::Consumed }
            _ if !key.modifiers.is_empty() && key.modifiers != KeyModifiers::SHIFT => KeyResult::Ignored,
            KeyCode::Char('?') if self.design.query.is_empty() => return None,
            KeyCode::Char(':' | ' ') if self.design.query.is_empty() => KeyResult::Ignored,
            KeyCode::Char(c) => {
                if self.design.query.is_empty() {
                    self.design.stack.push((String::new(), self.design.of, self.design.at));
                }
                self.design.query.push(c);
                (self.design.at, self.design.scroll) = (0, 0);
                KeyResult::Consumed
            }
            KeyCode::Backspace => {
                self.design.query.pop();
                (self.design.at, self.design.scroll) = (0, 0);
                if self.design.query.is_empty() { self.back_one(); }
                KeyResult::Consumed
            }
            KeyCode::Esc | KeyCode::Left => match self.back_one() {
                true => KeyResult::Consumed,
                false if key.code == KeyCode::Esc => KeyResult::Close,
                false => KeyResult::Consumed,
            },
            KeyCode::Enter | KeyCode::Right => {
                let to = self.design.rows.get(self.design.at).map(|row| row.to.clone());
                match to {
                    Some(To::Page(id)) => { self.page_of(id); KeyResult::Consumed }
                    Some(To::Hit(hit)) => {
                        self.page_of(hit.file);
                        if let Some(at) = hit.at { self.cursor_at = Some((hit.file, Sought::At(at))) }
                        KeyResult::Consumed
                    }
                    Some(To::Open(id)) => {
                        let to = session::with(cx.editor, |session| {
                            let model = session.model.as_ref()?;
                            let path = model.root.join(model.path(id));
                            let line = model.node(id).span.map(|span| self.said.begins(&path, span.start.0 as usize));
                            Some((path, line))
                        }).flatten()?;
                        KeyResult::Open(to.0, to.1)
                    }
                    None => KeyResult::Consumed,
                }
            }
            _ => KeyResult::Ignored,
        })
    }

    fn back_one(&mut self) -> bool {
        let Some((query, of, at)) = self.design.stack.pop() else { return false };
        (self.design.query, self.design.of, self.design.at) = (query, of, at);
        let id = of.unwrap_or(Model::ROOT);
        self.cursor_at = None;
        self.place = Place { focus: id, cursor: id, section: 0, camera: None };
        self.design.seen = Some(id);
        true
    }
}

/// The keys, for `?`.
pub fn keys() -> Vec<(&'static str, &'static str)> {
    vec![
        ("letters", "are words to look for, from anywhere"),
        ("Down Up", "the next line, the one before (C-n C-p)"),
        ("Enter", "its page; on its first line, the editor"),
        ("Esc", "back; from the first page, out"),
        ("C-d C-u", "scroll the code"),
    ]
}
