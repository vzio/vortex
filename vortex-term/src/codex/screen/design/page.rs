//! ROUGH: a page of text to paint, the code with its colours, and what the servers are asked for.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tui::buffer::Buffer as Surface;
use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_codex_layout::sections::{section, SectionKind};
use vortex_codex_layout::Graph;
use vortex_view::graphics::{Modifier, Rect, Style};
use vortex_view::{Editor, Theme};

use super::said::{cut, width, Ink};
use super::Codex;
use crate::codex::session::{self, Map, Session, Wants};

pub type Styled = Vec<(String, Style)>;

#[derive(Default)]
pub struct Page {
    pub ink: Vec<(usize, usize, String, Ink)>,
    pub code: Vec<(usize, usize, String, Style)>,
    /// The cursor's rows: x, y, width.
    pub marks: Vec<(usize, usize, usize, bool)>,
}

impl Page {
    /// Writes `text` cut to `most`; returns where it ends.
    pub fn put(&mut self, x: usize, y: usize, text: &str, most: usize, ink: Ink) -> usize {
        let text = cut(text, most);
        let end = x + width(&text);
        self.ink.push((x, y, text, ink));
        end
    }

    pub fn right(&mut self, end: usize, y: usize, text: &str, ink: Ink) {
        self.put(end.saturating_sub(width(text)), y, text, 99, ink);
    }

    pub fn styled(&mut self, x: usize, y: usize, line: &Styled, from: usize, most: usize) {
        let mut at = 0;
        for (text, style) in line {
            let mut out = String::new();
            let start = at;
            for c in text.chars() {
                let w = width(c.encode_utf8(&mut [0; 4]));
                if at >= from && at + w <= from + most {
                    out.push(c);
                }
                at += w;
            }
            if !out.is_empty() {
                self.code.push((x + start.saturating_sub(from), y, out, *style));
            }
        }
    }

    /// The line, on into the next rows where it is longer. Returns how many it took.
    pub fn wrapped(&mut self, x: usize, y: usize, line: &Styled, wide: usize, most: usize) -> usize {
        let long: usize = line.iter().map(|(text, _)| width(text)).sum();
        let first = line.iter().flat_map(|(text, _)| text.chars()).take_while(|c| c.is_whitespace()).count();
        let more = (first + 4).min(wide / 2);
        self.styled(x, y, line, 0, wide);
        let (mut from, mut rows) = (wide, 1);
        while from < long && rows < most {
            self.styled(x + more, y + rows, line, from, wide - more);
            from += wide - more;
            rows += 1;
        }
        rows
    }

    pub fn paint(&self, theme: &Theme, area: Rect, height: usize, surface: &mut Surface) {
        let area_y = |y: usize| area.y + 1 + y as u16;
        for &(x, y, w, strong) in &self.marks {
            if y < height {
                let style = match strong {
                    true => Style { bg: theme.codex_cursor().bg, ..Default::default() },
                    false => {
                        let of = |scope: &str| theme.try_get(scope).and_then(|style| style.bg);
                        let bg = of("ui.cursorline.primary").or_else(|| of("ui.cursorline"));
                        Style { bg: bg.or_else(|| of("ui.highlight")), ..Default::default() }
                    }
                };
                for x in x..(x + w).min(area.width as usize) {
                    surface[(area.x + x as u16, area_y(y))].set_style(style);
                }
            }
        }
        for (x, y, text, ink) in &self.ink {
            if *y >= height || *x >= area.width as usize {
                continue;
            }
            let style = match ink {
                Ink::Text => theme.get("ui.text"),
                Ink::Name => theme.get("ui.text").patch(Style::default().add_modifier(Modifier::BOLD)),
                Ink::Folder => theme.get("ui.text.directory").patch(Style::default().add_modifier(Modifier::BOLD)),
                Ink::Heading => theme.get("markup.heading").patch(Style::default().add_modifier(Modifier::BOLD)),
                Ink::Dim => theme.get("ui.text.inactive"),
                Ink::Word => theme.get("keyword"),
                Ink::Out => theme.get("keyword.control.return"),
                Ink::Here => theme.get("function"),
                Ink::Key => theme.get("ui.linenr"),
            };
            // (without its background: the cursor's row keeps its own)
            let style = Style { bg: None, ..style };
            surface.set_stringn(area.x + *x as u16, area_y(*y), text, area.width as usize - x, style);
        }
        for (x, y, text, style) in &self.code {
            if *y < height && *x < area.width as usize {
                let style = Style { bg: None, ..*style };
                surface.set_stringn(area.x + *x as u16, area_y(*y), text, area.width as usize - x, style);
            }
        }
    }
}

#[derive(Default)]
pub struct Inks(HashMap<(PathBuf, usize, usize), Rc<Vec<Styled>>>);

impl Inks {
    /// Lines `from..to` of a file in the colours of its language.
    pub fn code(&mut self, editor: &Editor, path: &Path, text: &[String], from: usize, to: usize) -> Rc<Vec<Styled>> {
        let to = to.min(text.len()).min(from + 1200);
        let from = from.min(to);
        let key = (path.to_path_buf(), from, to);
        if let Some(lines) = self.0.get(&key) {
            return lines.clone();
        }
        let source = text[from..to].join("\n");
        let loader = editor.syn_loader.load();
        let language = loader
            .language_for_filename(path)
            .map(|language| loader.language(language).config().language_id.clone())
            .unwrap_or_default();
        let drawn = crate::ui::markdown::highlighted_code_block(&source, &language, Some(&editor.theme), &loader, None);
        let lines = drawn
            .lines
            .iter()
            .map(|spans| spans.0.iter().map(|span| (span.content.to_string(), span.style)).collect())
            .collect();
        let lines = Rc::new(lines);
        self.0.insert(key, lines);
        self.0.get(&(path.to_path_buf(), from, to)).cloned().unwrap_or_default()
    }
}

/// What is connected to `id` in a section that has something, in model ids; `loading` says that a
/// server hasn't answered.
pub fn related(map: &Map, id: NodeId, kind: SectionKind) -> Vec<(NodeId, Option<String>)> {
    let Some(&at) = map.to_graph.get(&id) else { return Vec::new() };
    let found = section(&map.graph, &map.facts, at, kind);
    found
        .items
        .iter()
        .filter_map(|one| Some((*map.to_model.get(one)?, found.labels.get(one).cloned())))
        .collect()
}

/// `server/models/Document.ts › Document › save`
pub fn whole(model: &Model, id: NodeId) -> String {
    let path = model.path(id).display().to_string();
    match model.symbol_path(id) {
        Some(symbol) => format!("{path} › {}", symbol.replace(" > ", " › ")),
        None if path.is_empty() => model.node(Model::ROOT).name.clone(),
        None => path,
    }
}

impl Codex {
    /// Why a section about `id` has nothing: `loading...`, `no server`, or that there is none.
    pub(super) fn why(session: &Session, editor: &Editor, id: NodeId, kind: SectionKind) -> String {
        let Some(model) = &session.model else { return String::new() };
        let note = Self::section_note(session, editor, model, id, kind);
        note.and_then(|note| note.lines().next().map(str::to_string))
            .unwrap_or_else(|| "none".into())
    }

    /// Asks for the symbols of the files in `shown`, and everything about `now`.
    pub(super) fn ask(&mut self, session: &mut Session, editor: &Editor, now: NodeId, shown: &[NodeId]) {
        let asked = session.epoch();
        if let Some((epoch, place, _)) = &self.wants {
            if *epoch == asked && *place == self.place {
                return;
            }
        }
        let Some(model) = &session.model else { return };
        let mut wants = Wants::default();
        let code = |id: NodeId| matches!(model.node(id).kind, NodeKind::File { code: true, .. });
        for &id in [now].iter().chain(shown) {
            if let Some(file) = model.file_of(id).filter(|&file| code(file)) {
                if !wants.symbols.contains(&file) {
                    wants.symbols.push(file);
                }
            }
        }
        for &id in [now].iter().chain(shown).take(12) {
            let node = model.node(id);
            match node.kind {
                NodeKind::Member { callable: true } => wants.calls.push(id),
                NodeKind::Type => wants.calls.extend(
                    node.children
                        .iter()
                        .filter(|&&id| matches!(model.node(id).kind, NodeKind::Member { callable: true }))
                        .take(12),
                ),
                _ => {}
            }
        }
        wants.callers = wants.calls.clone();
        wants.related = Self::relations_of(model, now);
        let here = model.root.join(model.path(now));
        let mut files: Vec<(usize, PathBuf, NodeId)> = model
            .files()
            .filter(|&id| code(id))
            .map(|id| {
                let path = model.root.join(model.path(id));
                let near = path.components().zip(here.components()).take_while(|(a, b)| a == b).count();
                (usize::MAX - near, path, id)
            })
            .collect();
        files.sort();
        wants.imports = files.into_iter().map(|(_, _, id)| id).collect();
        self.wants = Some((asked, self.place, wants.clone()));
        session.want(session::Owner::Index, editor, wants);
    }

    /// The end of `id`'s definition, its first line (without its comment) and its last (from 0).
    pub(super) fn lines_of(&mut self, model: &Model, id: NodeId) -> Option<(PathBuf, usize, usize)> {
        let span = model.node(id).span?;
        let path = model.root.join(model.path(id));
        let from = self.said.begins(&path, span.start.0 as usize);
        Some((path, from, (span.end.0 as usize + 1).max(from + 1)))
    }
}

pub fn is_root(id: vortex_codex_layout::NodeId) -> bool {
    id == Graph::ROOT
}
