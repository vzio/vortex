//! ROUGH: beside the list, the code of the symbol that the cursor is on.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use vortex_codex::model::{Load, Model, NodeId, NodeKind};
use vortex_codex_layout::sections::{section, SectionKind};
use vortex_view::Editor;

use super::look::{holds, Hit, Words};
use super::page::{Page, Styled};
use super::said::{width, Ink, Said};
use super::Codex;
use crate::codex::session::{Map, Session};

#[derive(Default)]
pub struct Beside {
    pub page: Option<Page>,
    of: Option<(NodeId, NodeId, usize)>,
    down: usize,
    rows: usize,
    pub words: Words,
    /// Where a name is written, by the epoch it was looked for at.
    cites: HashMap<NodeId, ((u64, u64), Rc<Vec<Hit>>)>,
    hit: Option<(PathBuf, usize)>,
    pub on: Option<Hit>,
    /// The names read in the file, while its server hasn't said what is in it.
    pub seen: Option<Vec<Hit>>,
    pub first: Option<NodeId>,
    /// The section asked for with `u` or `d`, until it has something.
    pub want: Option<(NodeId, SectionKind)>,
}

impl Beside {
    /// Where the name of the function `id` is written, while nobody says who calls it (or the
    /// list is being read).
    pub fn cites(&mut self, session: &Session, editor: &Editor, id: NodeId, walked: bool) -> Option<Rc<Vec<Hit>>> {
        let (model, map) = (session.model.as_ref()?, session.map.as_ref()?);
        let node = model.node(id);
        if !matches!(node.kind, NodeKind::Member { callable: true }) {
            return None;
        }
        let at = *map.to_graph.get(&id)?;
        if !walked {
            let silent = section(&map.graph, &map.facts, at, SectionKind::Callers).is_empty()
                && Codex::section_note(session, editor, model, id, SectionKind::Callers).is_some();
            if !silent {
                return None;
            }
        }
        let names = session.names_read().map_or((1, 1), |(done, of)| (done as u64 / 64, of as u64));
        if let Some((read, hits)) = self.cites.get(&id) {
            if *read == names || walked {
                return Some(hits.clone());
            }
        }
        let mut hits = self.words.find(session, bare(&node.name), true)?;
        // its own definition isn't one, nor what only declares it
        let own = node.span.map(|span| span.start.0 as usize);
        let file = model.file_of(id);
        hits.retain(|hit| (hit.at.is_none() || hit.name != node.name) && !(Some(hit.file) == file && Some(hit.line) == own));
        let hits = Rc::new(hits);
        self.cites.insert(id, (names, hits.clone()));
        Some(hits)
    }

    pub fn seen(&mut self, session: &Session, said: &mut Said, file: NodeId) {
        self.seen = None;
        let Some(model) = &session.model else { return };
        let ready = matches!(model.state(file).map(|state| &state.symbols), Some(Load::Ready { .. } | Load::Failed(_)));
        if ready || !matches!(model.node(file).kind, NodeKind::File { code: true, .. }) {
            return;
        }
        let lines = said.text(&model.root.join(model.path(file))).len();
        let mut hits = Words::names(session, model, file, lines);
        hits.sort_by_key(|hit| std::cmp::Reverse(hit.to - hit.from));
        self.seen = (!hits.is_empty()).then_some(hits);
    }

    pub fn hit(&self) -> Option<&(PathBuf, usize)> {
        self.hit.as_ref()
    }

    pub fn top(&mut self, down: usize) {
        self.down = down;
        self.of = None;
    }

    /// How far down a text of `lines` is, in `rows`.
    pub fn rest(&mut self, lines: usize, rows: usize) -> usize {
        self.rows = rows;
        self.down = self.down.min(lines.saturating_sub(rows));
        self.down
    }

    /// The code half a page down or up.
    pub fn roll(&mut self, down: bool) {
        let by = (self.rows / 2).max(1);
        self.down = if down { self.down + by } else { self.down.saturating_sub(by) };
    }
}

/// What has no code of its own.
fn hit_free(model: &Model, id: NodeId) -> bool {
    matches!(model.node(id).kind, NodeKind::Repo | NodeKind::Folder | NodeKind::Dependency | NodeKind::File { .. })
}

fn comment(line: &str) -> bool {
    let line = line.trim_start();
    ["//", "/*", "*", "#[", "--", "# ", "@"].iter().any(|open| line.starts_with(open))
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// A name without its receiver or its brackets.
fn bare(name: &str) -> &str {
    let name = name.split('(').next().unwrap_or(name);
    name.rsplit(['.', ':']).next().unwrap_or(name)
}

/// The lines of `id`, with the comment over it. (Fake: without a server a definition ends at the
/// bracket that closes at its margin, or where the next name begins.)
fn lines_of(said: &mut Said, session: &Session, model: &Model, id: NodeId, path: &Path) -> Option<(usize, usize)> {
    let node = model.node(id);
    let span = node.span?;
    let text = said.text(path);
    let at = (span.start.0 as usize).min(text.len().checked_sub(1)?);
    let mut from = at;
    let mut to = (span.end.0 as usize + 1).min(text.len()).max(at + 1);
    let constant = matches!(node.kind, NodeKind::Member { callable: false });
    if to == at + 1 && !constant {
        let margin = indent(&text[at]);
        let file = model.file_of(id)?;
        let mut names: Vec<usize> = session.names.get(&file).into_iter().flatten().map(|name| name.at.0 as usize).collect();
        names.sort();
        let next = names.into_iter().find(|&line| line > at && line < text.len() && indent(&text[line]) <= margin).unwrap_or(text.len());
        to = (at..next).find(|&line| line > at && indent(&text[line]) == margin && text[line].trim_start().starts_with(['}', ')'])).map_or(next, |line| line + 1);
        while to > at + 1 && (text[to - 1].trim().is_empty() || comment(&text[to - 1])) {
            to -= 1;
        }
        // (what it gives back stands on a line of its own in some places)
        if from > 0 && margin == 0 {
            let above = text[from - 1].trim();
            if !above.is_empty() && !comment(above) && !above.ends_with([';', '}', '{', ',', ')', '\\']) && !above.starts_with('#') {
                from -= 1;
            }
        }
    }
    while from > 0 && comment(&text[from - 1]) {
        from -= 1;
    }
    Some((from, to))
}

impl Codex {
    /// `3 callers · 5 callees · 46 loc`, or why it isn't known.
    fn counts(session: &Session, editor: &Editor, map: &Map, model: &Model, id: NodeId, lines: usize, named: Option<usize>) -> String {
        let Some(&at) = map.to_graph.get(&id) else { return String::new() };
        let kinds: &[SectionKind] = match model.node(id).kind {
            NodeKind::Member { callable: true } => &[SectionKind::Callers, SectionKind::Callees],
            NodeKind::Type => &[SectionKind::Members, SectionKind::References],
            NodeKind::Member { .. } => &[SectionKind::References],
            _ => &[],
        };
        let mut said: Vec<String> = Vec::new();
        said.extend(named.map(|n| format!("named in {n} place{}", if n == 1 { "" } else { "s" })));
        for &kind in kinds {
            let count = section(&map.graph, &map.facts, at, kind).count();
            let note = Self::section_note(session, editor, model, id, kind);
            let one = match (count, note) {
                (0, Some(note)) if note != "none" => note.lines().next().unwrap_or("").to_string(),
                (count, _) if kind == SectionKind::References => match count {
                    1 => "1 reference".into(),
                    count => format!("{count} references"),
                },
                (0, _) if kind == SectionKind::Members => continue,
                (count, _) => kind.some(count),
            };
            if !said.contains(&one) {
                said.push(one);
            }
        }
        let own = model.node(id).lines as usize;
        // the servers saw calls that they couldn't follow: a count may be too low
        if map.graph.node(at).incomplete {
            said.push("maybe more".into());
        }
        said.push(format!("{} loc", if own > 1 { own } else { lines }));
        said.join(" · ")
    }

    pub(super) fn update_beside(&mut self, session: &Session, editor: &Editor) {
        self.beside.page = None;
        self.beside.hit = None;
        self.beside.on = None;
        let Some((_, _, index)) = &self.index else { return };
        let (Some(room), Some(map), Some(model)) = (self.list.room, &session.map, &session.model) else { return };
        let Some(column) = index.middle() else { return };
        let focus = Self::alive(model, self.place.focus);
        if let Some((of, kind)) = self.beside.want {
            // (the columns drawn may still be those of the level left)
            let drawn = map.to_graph.get(&focus) == Some(&column.parent);
            let there = (0..column.entries.len()).filter_map(|entry| column.item(entry)).find(|&(at, id)| drawn && column.sections[at].kind == kind && map.to_model.get(&id).is_some_and(|&id| !matches!(model.node(id).kind, NodeKind::File { .. })));
            if of != focus {
                self.beside.want = None;
            } else if let Some((section, id)) = there.and_then(|(at, id)| Some((at, *map.to_model.get(&id)?))) {
                self.beside.want = None;
                self.text = None;
                (self.place.section, self.place.cursor) = (section, id);
                vortex_event::request_redraw();
            }
        }
        let entry = column.marked;
        let on = entry.and_then(|entry| column.item(entry));
        let text_at = entry.and_then(|entry| column.text(entry)).map(|(_, at, _)| at);
        let kind = on.and_then(|(at, _)| column.sections.get(at)).map(|section| section.kind);
        // the item, else the function that the level is of
        let id = on.and_then(|(_, id)| map.to_model.get(&id).copied()).unwrap_or(focus);
        if hit_free(model, id) && kind != Some(SectionKind::References) && column.marked.and_then(|entry| column.text(entry)).is_none() {
            return;
        }
        let (x, wide, high) = (room.x as usize + 1, (room.width.max(2) - 1) as usize, room.height.max(1) as usize);
        let rows = high - 1;
        let mut page = Page::default();
        // the pieces of files to show: from, to (from 0)
        let mut pieces: Vec<(PathBuf, usize, usize)> = Vec::new();
        let mut spots: Vec<usize> = Vec::new();
        let name = bare(&model.node(focus).name).to_string();
        let own;
        let title;
        let hit = text_at.and_then(|at| match &self.beside.seen {
            Some(hits) => hits.get(at).cloned(),
            None => self.beside.cites.get(&focus)?.1.get(at).cloned(),
        });
        self.beside.on = hit.clone();
        if let Some(hit) = &hit {
            let path = model.root.join(model.path(hit.file));
            let text = self.said.text(&path);
            let low = name.to_lowercase();
            let mut from = hit.from.max(hit.line.saturating_sub(600));
            let mut to = hit.to.min(hit.line + 600).min(text.len()).max(from + 1);
            if hit.at.is_some() {
                let margin = text.get(hit.from).map_or(0, |_| {
                    let at = (hit.from..to).find(|&at| !comment(&text[at])).unwrap_or(hit.from);
                    indent(&text[at])
                });
                if let Some(end) = (hit.line..to).find(|&at| indent(&text[at]) == margin && text[at].trim_start().starts_with('}')) {
                    to = end + 1;
                }
            }
            from = from.min(to - 1);
            spots = (from..to).filter(|&at| text.get(at).is_some_and(|line| holds(&line.to_lowercase(), &low, true))).collect();
            own = (from..to).find(|&at| text.get(at).is_some_and(|line| !comment(line))).unwrap_or(from);
            title = format!("{}  {}:{}", hit.name, model.path(hit.file).display(), hit.line + 1);
            self.beside.hit = Some((path.clone(), spots.first().copied().unwrap_or(hit.line)));
            pieces.push((path, from, to));
        } else if kind == Some(SectionKind::References) && matches!(model.node(id).kind, NodeKind::File { .. }) {
            // a file that names it, outside of its definitions
            let path = model.root.join(model.path(id));
            let text = self.said.text(&path);
            let line = model.reference_in(focus, id).map_or(0, |place| place.at.0 as usize);
            let (from, to) = (line.saturating_sub(200), (line + 200).min(text.len()));
            spots = (from..to).filter(|&at| holds(&text[at], &name, true)).collect();
            own = from;
            title = format!("{}:{}", model.path(id).display(), line + 1);
            pieces.push((path, from, to));
        } else {
            let path = model.root.join(model.path(id));
            let Some((from, to)) = lines_of(&mut self.said, session, model, id, &path) else { return };
            let text = self.said.text(&path);
            own = model.node(id).span.map_or(from, |span| self.said.begins(&path, span.start.0 as usize)).clamp(from, to - 1);
            let named = match on.is_none() || kind.is_some_and(|kind| !kind.is_relation()) {
                true => self.beside.cites(session, editor, id, false).map(|hits| hits.len()),
                false => None,
            };
            let counts = Self::counts(session, editor, map, model, id, to - own, named);
            title = match on.is_none() {
                true => format!("{}: {counts}", model.node(id).name),
                false => counts,
            };
            // where it calls what the list is of
            if matches!(kind, Some(SectionKind::Callers | SectionKind::References | SectionKind::Implementations)) {
                let node = model.node(focus);
                let mut names = vec![name.as_str()];
                let has = |names: &[&str]| -> Vec<usize> {
                    (own..to).filter(|&line| !comment(&text[line]) && names.iter().any(|name| holds(&text[line], name, true))).collect()
                };
                spots = has(&names);
                if spots.is_empty() && matches!(node.kind, NodeKind::Type) {
                    names.extend(node.children.iter().map(|&id| bare(&model.node(id).name)));
                    spots = has(&names);
                }
            }
            // a type: its functions by their first line, those in it when it is long
            let mut functions: Vec<(PathBuf, usize, usize)> = Vec::new();
            if matches!(model.node(id).kind, NodeKind::Type) {
                for &child in &model.node(id).children {
                    let node = model.node(child);
                    if node.gone || !matches!(node.kind, NodeKind::Member { callable: true }) {
                        continue;
                    }
                    let path = model.root.join(model.path(child));
                    let Some(span) = node.span else { continue };
                    functions.push((path.clone(), self.said.begins(&path, span.start.0 as usize), span.end.0 as usize + 1));
                }
                functions.sort();
            }
            let inside = |one: &(PathBuf, usize, usize)| one.0 == path && one.1 > own && one.1 < to;
            if to - from > rows && functions.iter().any(inside) {
                let mut at = from;
                for one in functions.iter().filter(|one| inside(one)) {
                    if one.1 < at {
                        continue;
                    }
                    pieces.push((path.clone(), at, one.1 + 1));
                    at = one.2.max(one.1 + 1);
                }
                pieces.push((path.clone(), at.min(to), to));
            } else {
                pieces.push((path.clone(), from, to));
            }
            for one in functions.iter().filter(|one| !inside(one)) {
                pieces.push((one.0.clone(), one.1, one.1 + 1));
            }
        }
        page.put(x, 0, &title, wide, Ink::Dim);
        let mut lines: Vec<(usize, Styled)> = Vec::new();
        for (path, from, to) in pieces.into_iter().filter(|(_, from, to)| from < to) {
            let text = self.said.text(&path);
            // (short pieces on their own: what is around them gives them no other colours)
            let drawn = self.inks.code(editor, &path, &text, from, to);
            lines.extend(drawn.iter().cloned().enumerate().map(|(at, line)| (from + at, line)));
        }
        let text_of = |line: &Styled| -> String { line.iter().map(|(text, _)| text.as_str()).collect() };
        let blank = |line: &Styled| line.iter().all(|(text, _)| text.trim().is_empty());
        let margin = lines.iter().filter(|(_, line)| !blank(line)).map(|(_, line)| indent(&text_of(line))).min().unwrap_or(0);
        let digits = lines.iter().map(|(at, _)| (at + 1).to_string().len()).max().unwrap_or(3).max(3);
        // the rows: a line, the column it goes on from and where; a long line is told whole
        let most = wide.saturating_sub(digits + 1).max(8);
        let mut told: Vec<(usize, usize, usize)> = Vec::new();
        for (at, (_, line)) in lines.iter().enumerate() {
            let text = text_of(line);
            let long = width(text.trim_end());
            told.push((at, margin, 0));
            let hang = (indent(&text).saturating_sub(margin) + 2).min(most / 2);
            let mut from = margin + most;
            while from < long {
                told.push((at, from, hang));
                from += most - hang;
            }
        }
        let row_of = |line: usize| told.iter().position(|&(at, ..)| lines[at].0 == line);
        let spot = spots.first().and_then(|&spot| row_of(spot));
        let of = (focus, id, text_at.unwrap_or(usize::MAX));
        if self.beside.of != Some(of) {
            self.beside.of = Some(of);
            // the call in sight, from the top when it is there
            self.beside.down = match spot {
                Some(spot) if spot + 2 >= rows => spot.saturating_sub(rows / 3),
                _ => 0,
            };
        }
        let last = told.len().saturating_sub(rows);
        self.beside.rows = rows;
        self.beside.down = self.beside.down.min(last);
        let down = self.beside.down;
        let first = row_of(own).unwrap_or(0);
        for (y, row) in (down..told.len()).take(rows).enumerate() {
            // past its first line: that stays on top
            let pinned = y == 0 && down > first && kind != Some(SectionKind::References);
            let (line, from, hang) = told[if pinned { first } else { row }];
            let (at, line) = &lines[line];
            let y = y + 1;
            if hang == 0 {
                page.right(x + digits, y, &(at + 1).to_string(), Ink::Key);
            }
            page.styled(x + digits + 1 + hang, y, line, from, most - hang);
            if spots.contains(at) {
                page.marks.push((x, y, wide, false));
            }
        }
        let below = told.len().saturating_sub(down + rows);
        if below > 0 {
            page.right(x + wide, high - 1, &format!(" {below} more: C-d "), Ink::Dim);
        } else if down > 0 {
            page.right(x + wide, high - 1, " the end; C-u ", Ink::Dim);
        }
        self.beside.page = Some(page);
    }
}
