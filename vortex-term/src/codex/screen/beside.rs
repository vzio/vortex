//! The room beside the Index's list: what the cursor is on, as itself
//! ([`crate::codex::beside`] reads it in the background), and the band over the repository's level.
//!
//! - **What to read** is told once for each place and state of it ([`At`]): nothing is worked out
//!   on a frame where nothing changed.
//! - **It opens** at the first of its marked lines (a call), a third down, else at its beginning.
//!   `C-d` and `C-u` move it; past its first line, the line that names it stays on top.
//! - **A long line is wrapped**, its rest further in: code at any character, words between two.
//! - **A marked line** has a bar beside its number, and the colour of the line the cursor is on.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

use tui::buffer::Buffer as Surface;
use vortex_codex::model::{EdgeKind, Model, NodeId, NodeKind, Relation};
use vortex_codex_layout::sections::{self, SectionKind};
use vortex_codex_layout::{index as layout, Graph, Kind, NodeId as GraphId};
use vortex_core::syntax::Loader;
use vortex_core::unicode::width::UnicodeWidthChar;
use vortex_view::graphics::{Modifier, Rect, Style};
use vortex_view::{Editor, Theme};

use super::super::beside::{
    Code, Key, Line, Look, Part, Piece, Reader, Relation as Related, Subject, Text, Thing,
};
use super::super::session::{Map, Session};
use super::Codex;
use crate::folios::scan::Documents;

/// The bar of a marked line.
const BAR: char = '▌';
/// The screens too low for a band over the list.
const LOW: usize = 14;
/// How many files a relation of a file names.
const NAMED: usize = 6;
/// How many files the repository is said to start in.
const STARTS: usize = 3;

/// What the thing beside was told for: while it is the same, so is the thing.
#[derive(Debug, Clone, PartialEq)]
struct At {
    place: (NodeId, NodeId, usize),
    text: Option<(usize, usize)>,
    /// The map's version, the looks at the disk, the documents of the editor.
    state: (u64, u64, i32),
    width: usize,
    theme: String,
}

/// A row of a thing, at one width: the line it is of, and its pieces.
struct Row {
    line: usize,
    /// The first of its line.
    first: bool,
    hang: usize,
    pieces: Vec<(String, usize)>,
}

#[derive(Default)]
pub(super) struct Beside {
    reader: Reader,
    at: Option<(At, Key)>,
    /// The rows of the thing shown, at a width.
    laid: Option<(Arc<Thing>, usize, Vec<Row>)>,
    /// What is shown: another thing opens at its own place.
    of: String,
    down: usize,
    /// Where it was drawn last.
    pub(super) area: Rect,
    band: Reader,
    band_at: Option<((u64, u64), Key)>,
}

pub(super) fn hash(of: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

/// The file at `path`, as the editor has it when it is open.
pub(super) fn text_at(editor: &Editor, looks: u64, path: PathBuf) -> Text {
    let doc = editor.document_by_path(&path);
    Text {
        stamp: hash((looks, doc.map(|doc| doc.version()))),
        open: doc.map(|doc| doc.text().clone()),
        path,
    }
}

impl Beside {
    /// Wants `subject`, whatever the Index is on.
    pub(super) fn want(&mut self, key: Key, loader: &Arc<Loader>, subject: Subject) {
        self.reader.want(key, loader, || subject);
    }

    /// The rows it can go on, half of what is in sight.
    pub(super) fn page(&mut self, down: bool) {
        self.roll(down, (self.area.height as usize / 2).max(1));
    }

    pub(super) fn roll(&mut self, down: bool, by: usize) {
        self.down = match down {
            true => self.down + by,
            false => self.down.saturating_sub(by),
        };
    }

    /// Lays the thing shown out in `width` columns, and goes to where it opens when it is another.
    fn lay(&mut self, width: usize, height: usize) {
        let Some((key, thing)) = self.reader.shown() else {
            return;
        };
        let same =
            matches!(&self.laid, Some((of, at, _)) if Arc::ptr_eq(of, thing) && *at == width);
        if !same {
            let rows = rows_of(thing, width);
            self.laid = Some((thing.clone(), width, rows));
        }
        if self.of != key.what {
            self.of = key.what.clone();
            let rows = &self.laid.as_ref().expect("just laid").2;
            let row = thing
                .at
                .and_then(|line| rows.iter().position(|row| row.line == line));
            // in sight from its beginning, else a third down
            self.down = match row {
                Some(row) if row + 2 >= height => {
                    // under the row that stays in sight, a line from its beginning
                    let top = row.saturating_sub(height / 3);
                    let first = |at: usize| rows.get(at + 1).is_some_and(|row| row.first);
                    (top..row).find(|&at| first(at)).unwrap_or(top)
                }
                _ => 0,
            };
        }
        let rows = self.laid.as_ref().map_or(0, |(_, _, rows)| rows.len());
        self.down = self.down.min(rows.saturating_sub(height));
    }

    /// Draws the thing in `area`.
    pub(super) fn paint(&mut self, theme: &Theme, area: Rect, surface: &mut Surface) {
        self.area = area;
        let (width, height) = (area.width as usize, area.height as usize);
        self.lay(width, height);
        let Some((thing, _, rows)) = &self.laid else {
            return;
        };
        let name = thing
            .name
            .and_then(|line| rows.iter().position(|row| row.line == line && row.first));
        for y in 0..height.min(rows.len().saturating_sub(self.down)) {
            let mut row = &rows[self.down + y];
            // what names it stays in sight
            if let (0, Some(name)) = (y, name.filter(|&name| name < self.down)) {
                row = &rows[name];
            }
            let at = Rect::new(area.x, area.y + y as u16, area.width, 1);
            paint_row(theme, thing, row, at, surface);
        }
        let below = rows.len().saturating_sub(self.down + height);
        let more = match (below, self.down) {
            (0, 0) => return,
            (0, _) => " the end; C-u ".to_string(),
            (below, _) => format!(" {below} more: C-d "),
        };
        let long = more.chars().count();
        if long <= width && height > 0 {
            let x = area.right() - long as u16;
            let dim = theme.get("ui.text.inactive");
            surface.set_stringn(x, area.bottom() - 1, &more, long, dim);
        }
    }

    /// How many rows the band takes of a screen `width` wide and `height` high.
    pub(super) fn band_rows(&mut self, width: usize, height: usize) -> usize {
        if height <= LOW || self.band_at.is_none() || !self.band.is_ready() {
            return 0;
        }
        match self.band.shown() {
            Some((_, thing)) if !thing.lines.is_empty() => {
                rows_of(thing, width.saturating_sub(2)).len().min(3) + 1
            }
            _ => 0,
        }
    }

    pub(super) fn paint_band(&self, theme: &Theme, area: Rect, surface: &mut Surface) {
        let Some((_, thing)) = self.band.shown() else {
            return;
        };
        let rows = rows_of(thing, area.width.saturating_sub(2) as usize);
        for (y, row) in rows.iter().take(area.height as usize).enumerate() {
            let at = Rect::new(area.x + 1, area.y + y as u16, area.width - 2, 1);
            paint_row(theme, thing, row, at, surface);
        }
    }
}

/// A folder, as itself: the state of it, and what to read.
pub(super) fn folder(map: &Map, model: &Model, looks: u64, node: NodeId) -> (u64, Subject) {
    let (mut parts, mut rest) = (Vec::new(), Vec::new());
    let at = map.to_graph.get(&node).copied().unwrap_or(Graph::ROOT);
    for id in layout::order(&map.graph, &map.facts, at) {
        let part = map.graph.node(id);
        let name = vortex_codex_layout::cards::title(&map.graph, id);
        if part.kind == Kind::File && part.lines == 0 {
            rest.push(name);
            continue;
        }
        parts.push(Part {
            name,
            path: model.root.join(map.graph.path(id)),
            is_folder: part.kind == Kind::Folder,
        });
    }
    let names: Vec<&String> = parts.iter().map(|part| &part.name).collect();
    let stamp = hash((looks, names, &rest));
    let subject = Subject::Folder {
        path: model.root.join(model.path(node)),
        root: model.root.clone(),
        looks,
        parts,
        rest,
    };
    (stamp, subject)
}

/// What is outside the repository: what the map knows of it.
pub(super) fn known(map: &Map, at: Option<GraphId>) -> (u64, Subject) {
    let mut said = Vec::new();
    if let Some(at) = at {
        let offered = layout::offered_lines(&map.graph, at);
        let lines = match offered.is_empty() {
            true => layout::full_lines_of(&map.graph, &map.facts, at),
            false => offered,
        };
        said.push(vortex_codex_layout::cards::title(&map.graph, at));
        said.extend(lines);
    }
    let line = |(nth, text): (usize, &String)| {
        let look = if nth == 0 { Look::Plain } else { Look::Dim };
        Line::said(text, look)
    };
    let lines = said.iter().enumerate().map(line).collect();
    (hash(&said), Subject::Said(lines))
}

fn columns(text: &str) -> usize {
    text.chars().map(|c| c.width().unwrap_or(0)).sum()
}

/// `thing` in rows of `width` columns, its line numbers and the bar with them.
fn rows_of(thing: &Thing, width: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    for (at, line) in thing.lines.iter().enumerate() {
        let margin = match line.number {
            Some(_) => thing.digits + 2,
            None => 0,
        };
        let room = width.saturating_sub(margin).max(8);
        let hang = line.hang.min(room / 2);
        let mut row = Row {
            line: at,
            first: true,
            hang: 0,
            pieces: Vec::new(),
        };
        let mut used = 0;
        for (nth, piece) in line.pieces.iter().enumerate() {
            let mut rest = piece.text.as_str();
            while !rest.is_empty() {
                let left = room - row.hang.min(room) - used;
                if columns(rest) <= left {
                    used += columns(rest);
                    row.pieces.push((rest.to_string(), nth));
                    break;
                }
                // what fits of it
                let mut fits = 0;
                let mut end = 0;
                for (byte, c) in rest.char_indices() {
                    let wide = c.width().unwrap_or(0);
                    if fits + wide > left {
                        break;
                    }
                    fits += wide;
                    end = byte + c.len_utf8();
                }
                let mut cut = end;
                if line.number.is_some() {
                    // after a word, when one ends near
                    let word = |c: char| c.is_alphanumeric() || c == '_';
                    let split =
                        |at: usize| rest[at..].starts_with(word) && rest[..at].ends_with(word);
                    if split(end) {
                        let near = rest[..end].trim_end_matches(word).len();
                        let near = (near > 0 && end - near <= room / 3).then_some(near);
                        // (the word is all there is of this piece: it goes on the next row whole)
                        let whole =
                            used > 0 && end <= room / 3 && !rest[..end].contains(|c| !word(c));
                        cut = near.unwrap_or(if whole { 0 } else { end });
                    }
                }
                if line.number.is_none() && !line.drawn && !rest[end..].starts_with(' ') {
                    // between two words, when one fits
                    cut = match rest[..end].rfind(' ') {
                        Some(space) => space + 1,
                        None if used > 0 => 0,
                        None => end,
                    };
                }
                if cut == 0 && used == 0 {
                    cut = rest.chars().next().map_or(rest.len(), char::len_utf8);
                }
                if cut > 0 {
                    row.pieces.push((rest[..cut].to_string(), nth));
                }
                rest = &rest[cut..];
                if line.number.is_none() {
                    rest = rest.trim_start_matches(' ');
                }
                let next = Row {
                    line: at,
                    first: false,
                    hang,
                    pieces: Vec::new(),
                };
                rows.push(std::mem::replace(&mut row, next));
                used = 0;
                if line.drawn {
                    break;
                }
            }
            if line.drawn && !row.first {
                break;
            }
        }
        if row.first || !row.pieces.is_empty() {
            rows.push(row);
        }
    }
    rows
}

fn paint_row(theme: &Theme, thing: &Thing, row: &Row, area: Rect, surface: &mut Surface) {
    let line: &Line = &thing.lines[row.line];
    let mut x = area.x;
    let mark = theme.get("ui.cursorline.primary");
    if line.marked {
        surface.set_style(area, Style::default().patch(back(mark)));
    }
    if let Some(number) = line.number {
        let mut style = theme.get("ui.linenr");
        if line.marked {
            style = style
                .patch(theme.get("ui.linenr.selected"))
                .add_modifier(Modifier::BOLD);
        }
        if row.first {
            let text = format!("{number:>width$}", width = thing.digits);
            surface.set_stringn(x, area.y, &text, area.width as usize, style);
        }
        x += thing.digits as u16;
        if line.marked && x < area.right() {
            surface[(x, area.y)].set_char(BAR).set_style(style);
        }
        x += 2;
    }
    x += row.hang as u16;
    for (text, piece) in &row.pieces {
        if x >= area.right() {
            return;
        }
        let mut style = look(theme, &line.pieces[*piece]);
        if line.marked {
            style = style.patch(back(mark));
        }
        let room = (area.right() - x) as usize;
        x = surface.set_stringn(x, area.y, text, room, style).0;
    }
}

fn back(style: Style) -> Style {
    Style {
        bg: style.bg,
        ..Style::default()
    }
}

fn look(theme: &Theme, piece: &Piece) -> Style {
    let text = theme.get("ui.text");
    match &piece.look {
        Look::Plain => text,
        Look::Dim => theme.get("ui.text.inactive"),
        Look::Folder => theme.get("ui.text.directory"),
        Look::Code(highlights) => highlights
            .iter()
            .fold(text, |style, &one| style.patch(theme.highlight(one))),
        Look::As(style) => *style,
    }
}

/// `a, b, c +4`.
fn some_of(names: &[String], most: usize) -> String {
    let shown = names.iter().take(most).cloned().collect::<Vec<_>>();
    match names.len().checked_sub(most) {
        Some(more) if more > 0 => format!("{} +{more}", shown.join(", ")),
        _ => shown.join(", "),
    }
}

/// How a file relates to others, as far as it is known.
fn relations(session: &Session, map: &Map, id: vortex_codex_layout::NodeId) -> Vec<Related> {
    let all = [
        ("used by", SectionKind::ImportedBy),
        ("uses", SectionKind::Imports),
        ("packages", SectionKind::Dependencies),
        ("changes with", SectionKind::ChangesWith),
    ];
    let (graph, facts) = (&map.graph, &map.facts);
    let kinds = sections::kinds(graph, facts, id);
    let mut out = Vec::new();
    for (name, kind) in all.into_iter().filter(|(_, kind)| kinds.contains(kind)) {
        let section = sections::section(graph, facts, id, kind);
        if section.items.is_empty() {
            continue;
        }
        let mut names: Vec<String> = Vec::new();
        for &item in &section.items {
            let name = vortex_codex_layout::cards::title(graph, item);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let mut others = some_of(&names, NAMED);
        if kind == SectionKind::ImportedBy && !session.weights_in() {
            others += ", still reading";
        }
        out.push(Related { name, others });
    }
    out
}

/// The files the program starts in, the ones named so first, then those that lead to the most of
/// the repository. One that is known to lead to nothing of it (a build script, an example) says
/// nothing of where the program starts; while that isn't known, only its name can tell.
fn starts(session: &Session, map: &Map) -> Vec<String> {
    let (graph, facts) = (&map.graph, &map.facts);
    let known = session.all_imports_answered();
    let mut found = Vec::new();
    let mut files = 0;
    for (id, node) in graph.nodes() {
        if node.kind != Kind::File || node.lines == 0 || facts.standing.is_aside(id) {
            continue;
        }
        files += 1;
        if !node.entry {
            continue;
        }
        let stem = node.name.split('.').next().unwrap_or("").trim_matches('_');
        found.push((stem != "main", id));
    }
    let mut ranked: Vec<(bool, std::cmp::Reverse<u64>, String)> = found
        .into_iter()
        .filter_map(|(other, id)| {
            let reach = reach(map, id);
            (!other || files == 1 || (known && reach > 0))
                .then(|| (other, std::cmp::Reverse(reach), graph.path(id)))
        })
        .collect();
    ranked.sort();
    let paths: Vec<String> = ranked.into_iter().map(|(_, _, path)| path).collect();
    match paths.is_empty() {
        true => paths,
        false => vec![some_of(&paths, STARTS)],
    }
}

/// The lines of code of the files that `from` leads to through imports.
fn reach(map: &Map, from: vortex_codex_layout::NodeId) -> u64 {
    let mut seen = std::collections::HashSet::from([from]);
    let mut next = vec![from];
    let mut lines = 0;
    while let Some(id) = next.pop() {
        let section = sections::section(&map.graph, &map.facts, id, SectionKind::Imports);
        for to in section.items {
            if seen.insert(to) {
                lines += map.graph.node(to).lines as u64;
                next.push(to);
            }
        }
    }
    lines
}

impl Codex {
    /// Wants what stands over the repository's level, from the map.
    pub(super) fn want_band(&mut self, session: &Session, editor: &Editor) {
        let Some(map) = &session.map else {
            return;
        };
        if self.place.focus != Model::ROOT {
            self.beside.band_at = None;
            return;
        }
        let state = (session.version, session.looks);
        let loader = editor.syn_loader.load_full();
        if let Some((_, key)) = self.beside.band_at.as_ref().filter(|(of, _)| *of == state) {
            let key = key.clone();
            self.beside.band.again(&key, &loader);
            return;
        }
        let starts = starts(session, map);
        let key = Key {
            what: String::new(),
            stamp: hash((session.looks, &starts)),
        };
        self.beside.band_at = Some((state, key.clone()));
        let root = self.root.clone();
        self.beside
            .band
            .want(key, &loader, || Subject::Band { root, starts });
    }

    /// Wants the thing under the cursor, in `room` (columns).
    pub(super) fn want_beside(
        &mut self,
        session: &Session,
        editor: &Editor,
        docs: &Documents,
        room: usize,
    ) {
        let (Some(map), Some(model)) = (&session.map, &session.model) else {
            return;
        };
        let cursor = Self::alive(model, self.place.cursor);
        let focus = Self::alive(model, self.place.focus);
        let versions = model
            .file_of(cursor)
            .map(|file| model.root.join(model.path(file)))
            .and_then(|path| editor.document_by_path(&path))
            .map_or(-1, |doc| doc.version());
        let at = At {
            place: (focus, cursor, self.place.section),
            text: self.text.map(|(_, section, index)| (section, index)),
            state: (session.version, session.looks, versions),
            width: room,
            theme: editor.theme.name().to_string(),
        };
        let loader = editor.syn_loader.load_full();
        if let Some((_, key)) = self.beside.at.as_ref().filter(|(of, _)| *of == at) {
            let key = key.clone();
            self.beside.reader.again(&key, &loader);
            return;
        }
        let (what, stamp, subject) =
            self.subject(session, editor, map, model, docs, (focus, cursor), room);
        let key = Key {
            what,
            stamp: hash((stamp, &at.theme)),
        };
        self.beside.at = Some((at, key.clone()));
        self.beside.reader.want(key, &loader, || subject);
    }

    /// What the cursor is on: its name among things, the state of it, and what to read.
    #[allow(clippy::too_many_arguments)]
    fn subject(
        &self,
        session: &Session,
        editor: &Editor,
        map: &Map,
        model: &Model,
        docs: &Documents,
        (focus, cursor): (NodeId, NodeId),
        room: usize,
    ) -> (String, u64, Subject) {
        let looks = session.looks;
        let document = |path: PathBuf| {
            let file = text_at(editor, looks, path);
            let entry = docs.entries.iter().find(|entry| entry.path == file.path);
            let diagram = entry.and_then(|entry| {
                let (diagram, at) = (entry.diagrams.first()?, entry.doc.diagrams.first()?);
                let folio = crate::folios::diagram::folio_of(diagram, None);
                Some(Box::new((folio, at.fence..at.body.end + 1)))
            });
            let what = format!("document {}", file.path.display());
            let stamp = hash((file.stamp, room));
            let theme = Arc::new(editor.theme.clone());
            let subject = Subject::Document {
                file,
                diagram,
                width: room,
                theme,
            };
            (what, stamp, subject)
        };
        let kind = self.index_section_kind();
        if self.is_on_life() {
            if let Some(subject) = self.row_subject(editor, session, model) {
                return subject;
            }
        }
        if let Some(subject) = self.step_subject(editor, session) {
            return subject;
        }
        if self.text.is_some() && !self.is_on_steps() {
            if kind == Some(SectionKind::Named) {
                return self.unknown_calls(editor, model, focus);
            }
            if let Some(at) = self.document(docs, map) {
                return document(docs.entries[at].path.clone());
            }
        }
        let relation = kind.filter(|kind| kind.is_relation() && cursor != focus);
        let node = model.node(cursor);
        let path = model.root.join(model.path(cursor));
        // (what a search found there)
        let found = self.found_line(model.file_of(cursor), node.name_at.map(|at| at.0));
        let marks = match relation {
            Some(SectionKind::Callers) => model.sites_of(cursor, focus, EdgeKind::Calls),
            Some(SectionKind::ImportedBy) => model.sites_of(cursor, focus, EdgeKind::Imports),
            Some(SectionKind::References) => model.places_in(focus, Relation::References, cursor),
            Some(SectionKind::Named) => model.places_in(focus, Relation::Named, cursor),
            _ => found.into_iter().collect(),
        };
        let what = format!(
            "{cursor:?} {:?} {found:?}",
            relation.map(|kind| (kind, focus))
        );
        let at = map.to_graph.get(&cursor).copied();
        match &node.kind {
            NodeKind::Repo | NodeKind::Folder => {
                let (stamp, subject) = folder(map, model, looks, cursor);
                (what, stamp, subject)
            }
            NodeKind::File { code, .. } => {
                if !marks.is_empty() {
                    let code = Code {
                        file: text_at(editor, looks, path),
                        lines: (0, 0),
                        callable: false,
                        name: 0,
                        marks,
                        members: Vec::new(),
                        place: true,
                    };
                    return (
                        what,
                        hash((code.file.stamp, &code.marks)),
                        Subject::Code(code),
                    );
                }
                let prose = path.extension().is_some_and(|ending| {
                    ending.eq_ignore_ascii_case("md") || ending.eq_ignore_ascii_case("markdown")
                });
                if prose {
                    return document(path);
                }
                let file = text_at(editor, looks, path);
                if !code {
                    return (what, file.stamp, Subject::Other(file));
                }
                let relations = at.map_or(Vec::new(), |at| relations(session, map, at));
                let said: Vec<&String> = relations.iter().map(|one| &one.others).collect();
                let stamp = hash((file.stamp, said));
                (what, stamp, Subject::File { file, relations })
            }
            NodeKind::Type | NodeKind::Member { .. } if node.span.is_some() => {
                let span = node.span.expect("just looked");
                let members: Vec<u32> = at
                    .into_iter()
                    .flat_map(|at| &map.graph.node(at).children)
                    .filter_map(|child| map.to_model.get(child))
                    .filter(|&&child| {
                        let same = model.file_of(child) == model.file_of(cursor);
                        same && matches!(
                            model.node(child).kind,
                            NodeKind::Member { callable: true }
                        )
                    })
                    .filter_map(|&child| Some(model.node(child).name_at?.0))
                    .collect();
                let code = Code {
                    file: text_at(editor, looks, path),
                    lines: (span.start.0, span.end.0),
                    callable: matches!(node.kind, NodeKind::Member { callable: true }),
                    name: node.name_at.map_or(span.start.0, |at| at.0),
                    marks,
                    members,
                    place: false,
                };
                let stamp = hash((code.file.stamp, code.lines, &code.marks, &code.members));
                (what, stamp, Subject::Code(code))
            }
            // outside the repository: what the map knows
            _ => {
                let (stamp, subject) = known(map, at);
                (what, stamp, subject)
            }
        }
    }

    /// The closed row of the calls that have only the name of the function: what they are, and
    /// where.
    fn unknown_calls(
        &self,
        editor: &Editor,
        model: &Model,
        focus: NodeId,
    ) -> (String, u64, Subject) {
        let name = &model.node(focus).name;
        let places = model.places(focus, Relation::Named);
        let server = Self::server_of_calls(editor, model, focus);
        let mut lines = Vec::new();
        let said = match &server {
            Some(server) => format!(
                "Something called {name} is called here too. {server} doesn't say what it is: it \
                 may be this one, or another with the same name."
            ),
            None => format!(
                "Something called {name} is called here. No language server says what it is: it \
                 may be this one, or another with the same name."
            ),
        };
        lines.push(Line::said(said, Look::Plain));
        lines.push(Line::default());
        for place in places {
            let path = place.path.strip_prefix(&model.root).unwrap_or(&place.path);
            let text = format!("{}:{}", path.display(), place.at.0 + 1);
            lines.push(Line::said(text, Look::Dim));
        }
        let what = format!("{focus:?} by name");
        (what, hash((server, places.len())), Subject::Said(lines))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever is written before the word that goes on the next row, at any width.
    #[test]
    fn a_long_line_is_cut_between_letters() {
        for text in [
            "// a:User→b_long_word→c",
            "日本語のテキスト and→more",
            "é→é.é→long",
        ] {
            let line = Line {
                number: Some(1),
                ..Line::said(text, Look::Plain)
            };
            let thing = Thing {
                lines: vec![line],
                digits: 1,
                ..Thing::default()
            };
            for width in 0..40 {
                let rows = rows_of(&thing, width);
                let pieces = rows.iter().flat_map(|row| &row.pieces);
                let whole: String = pieces.map(|(text, _)| text.as_str()).collect();
                assert_eq!(whole, text, "{width}");
            }
        }
    }
}
