//! Reading a [`Subject`]: on a blocking thread, given up when nobody waits for it any more.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use arc_swap::ArcSwap;
use parking_lot::Mutex;
use vortex_codex::source::{Extent, Source};
use vortex_codex::{syntax, words};
use vortex_codex_layout::cards;
use vortex_core::syntax::{HighlightEvent, Loader};
use vortex_core::Rope;
use vortex_lsp::OffsetEncoding;

use super::{Code, Line, Look, Part, Piece, Relation, Subject, Text, Thing};

/// How many files are kept as read, parsed.
pub(super) const SOURCES: usize = 16;
/// How many files' and folders' first words are kept.
const PURPOSES: usize = 4096;
/// The most lines of a thing: enough for any function, not for a file of data.
const LONGEST: usize = 5000;
/// A type of more lines than this is told by its members' first lines.
const LONG_TYPE: usize = 60;
/// The lines around a place that no definition holds.
const AROUND: usize = 200;
/// The largest file read.
const LARGEST: u64 = 8 * 1024 * 1024;
/// How many parts of a folder are read for what they are for.
const PARTS: usize = 80;
/// The spaces a tab is.
const TAB: usize = 4;

/// What was read, for the next things.
#[derive(Default)]
pub(super) struct Kept {
    /// By path and stamp, the newest last.
    sources: VecDeque<(PathBuf, u64, Arc<Source>)>,
    /// What each file and folder says first, at a stamp.
    purposes: HashMap<PathBuf, (u64, Option<String>)>,
}

struct Reading<'a> {
    loader: &'a Arc<Loader>,
    kept: &'a Mutex<Kept>,
    stop: &'a AtomicBool,
}

/// What `subject` is, to be drawn; none when it was given up.
pub(super) fn read(
    subject: Subject,
    loader: &Arc<Loader>,
    kept: &Mutex<Kept>,
    stop: &AtomicBool,
) -> Option<Thing> {
    let reading = Reading { loader, kept, stop };
    let thing = match subject {
        Subject::Code(code) => reading.code(&code),
        Subject::File { file, relations } => reading.file(&file, &relations),
        Subject::Folder {
            path,
            root,
            looks,
            parts,
            rest,
        } => reading.folder(&path, &root, looks, &parts, &rest),
        Subject::Band { root, starts } => band(loader, &root, &starts),
        Subject::Document {
            file,
            diagram,
            width,
            theme,
        } => {
            let Some(text) = text_of(&file) else {
                return Some(what_it_is(&file.path));
            };
            document(loader, &text.to_string(), diagram.as_deref(), width, &theme)
        }
        Subject::Other(file) => reading.other(&file),
        Subject::Said(lines) => Thing {
            lines,
            ..Thing::default()
        },
    };
    (!reading.stopped()).then_some(thing)
}

/// The text of a file: the editor's, or the disk's; none when it isn't text.
fn text_of(file: &Text) -> Option<Rope> {
    if let Some(text) = &file.open {
        return Some(text.clone());
    }
    if std::fs::metadata(&file.path).ok()?.len() > LARGEST {
        return None;
    }
    let bytes = std::fs::read(&file.path).ok()?;
    if bytes.iter().take(8000).any(|&byte| byte == 0) {
        return None;
    }
    match String::from_utf8(bytes) {
        Ok(text) => Some(Rope::from(text)),
        // (one in another encoding is mostly readable)
        Err(error) => Some(Rope::from(
            String::from_utf8_lossy(error.as_bytes()).as_ref(),
        )),
    }
}

/// What a file that isn't text is, by its name's ending, and its size.
fn what_it_is(path: &Path) -> Thing {
    let Ok(about) = std::fs::metadata(path) else {
        return said("not there any more");
    };
    let ending = path.extension().map(|e| e.to_string_lossy().to_uppercase());
    let what = match ending.as_deref() {
        Some("PNG" | "JPG" | "JPEG" | "GIF" | "WEBP" | "ICO" | "BMP" | "AVIF" | "TIFF") => {
            format!("{} image", ending.unwrap_or_default())
        }
        Some(ending) => format!("{ending} file, not text"),
        None => "not text".to_string(),
    };
    said(format!("{what}, {}", cards::size(about.len())))
}

fn said(text: impl Into<String>) -> Thing {
    Thing {
        lines: vec![Line::said(text, Look::Dim)],
        ..Thing::default()
    }
}

/// `paragraphs`, an empty line after each.
fn paragraphs(said: &[String], most: usize, lines: &mut Vec<Line>) {
    for paragraph in said.iter().take(most) {
        lines.push(Line::said(paragraph, Look::Plain));
        lines.push(Line::default());
    }
}

fn aligned(name: &str, width: usize) -> String {
    let pad = width.saturating_sub(name.chars().count());
    format!("{name}{}", " ".repeat(pad))
}

impl Reading<'_> {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// The file, parsed: as it was read for the thing before, when it is the same.
    fn source(&self, file: &Text) -> Option<Arc<Source>> {
        let same = |(path, stamp, _): &&(PathBuf, u64, Arc<Source>)| {
            *path == file.path && *stamp == file.stamp
        };
        if let Some((_, _, source)) = self.kept.lock().sources.iter().find(same) {
            return Some(source.clone());
        }
        let text = text_of(file)?;
        let source = Arc::new(Source::new(self.loader, &file.path, text));
        let mut kept = self.kept.lock();
        kept.sources.retain(|(path, _, _)| *path != file.path);
        let read = (file.path.clone(), file.stamp, source.clone());
        kept.sources.push_back(read);
        if kept.sources.len() > SOURCES {
            kept.sources.pop_front();
        }
        Some(source)
    }

    /// The first sentence of what `path` says it is for.
    fn purpose(
        &self,
        path: &Path,
        looks: u64,
        read: impl FnOnce() -> Vec<String>,
    ) -> Option<String> {
        if let Some((stamp, said)) = self.kept.lock().purposes.get(path) {
            if *stamp == looks {
                return said.clone();
            }
        }
        let said = read();
        let said = said.first().map(|said| words::sentence(said).to_string());
        let mut kept = self.kept.lock();
        if kept.purposes.len() >= PURPOSES {
            kept.purposes.clear();
        }
        let known = (looks, said.clone());
        kept.purposes.insert(path.to_path_buf(), known);
        said
    }

    fn code(&self, code: &Code) -> Thing {
        let Some(source) = self.source(&code.file) else {
            return what_it_is(&code.file.path);
        };
        let count = source.lines();
        if code.place {
            let at = code.marks.first().copied().unwrap_or(0) as usize;
            let lines = at.saturating_sub(AROUND)..(at + AROUND).min(count);
            return self.lines(&source, lines.collect(), &code.marks, None);
        }
        let of = code.lines.0 as usize..code.lines.1 as usize + 1;
        let extent = source.extent(self.loader, of, code.callable);
        let whole = extent.whole();
        let name = Some(code.name as usize).filter(|name| whole.contains(name));
        let name = name.unwrap_or(extent.name);
        let mut wanted: Vec<usize> = whole.clone().take(LONGEST).collect();
        if !code.callable && whole.len() > LONG_TYPE {
            // a member with a body is told by its first line
            for &member in &code.members {
                let member = member as usize;
                if !whole.contains(&member) || member == name {
                    continue;
                }
                let of = source.extent(self.loader, member..member + 1, true);
                if of.to - member > 3 && whole.contains(&(of.to - 1)) {
                    wanted.retain(|&line| line <= member || line >= of.to);
                }
            }
        }
        // those that are elsewhere (an `impl`'s, a method of Go's)
        let mut elsewhere: Vec<usize> = code.members.iter().map(|&line| line as usize).collect();
        elsewhere.retain(|line| !whole.contains(line) && *line < count);
        elsewhere.sort_unstable();
        let mut thing = self.lines(&source, wanted, &code.marks, Some(name));
        if !elsewhere.is_empty() {
            let mut others = self.lines(&source, elsewhere, &[], None);
            thing.digits = thing.digits.max(others.digits);
            thing.lines.push(Line::default());
            thing.lines.append(&mut others.lines);
        }
        thing
    }

    /// The lines `wanted` (from 0, in their order) of `source`, highlighted, without the margin
    /// they share.
    fn lines(
        &self,
        source: &Source,
        wanted: Vec<usize>,
        marks: &[u32],
        name: Option<usize>,
    ) -> Thing {
        let margin = |line: &String| {
            let blank = line.chars().take_while(|c| c.is_whitespace());
            blank.map(|c| if c == '\t' { TAB } else { 1 }).sum()
        };
        let texts: Vec<String> = wanted.iter().map(|&at| source.line(at)).collect();
        let full = texts.iter().filter(|line| !line.trim().is_empty());
        let shared: usize = full.map(margin).min().unwrap_or(0);
        let mut pieces = self.highlighted(source, &wanted);
        let mut lines = Vec::with_capacity(wanted.len());
        for ((&at, text), pieces) in wanted.iter().zip(&texts).zip(pieces.iter_mut()) {
            unindent(pieces, shared);
            let deep = margin(text).saturating_sub(shared);
            lines.push(Line {
                number: Some(at as u32 + 1),
                marked: marks.contains(&(at as u32)),
                hang: deep + 2,
                drawn: false,
                pieces: std::mem::take(pieces),
            });
        }
        let last = wanted.iter().max().map_or(1, |at| at + 1);
        Thing {
            at: lines.iter().position(|line| line.marked),
            name: name.and_then(|name| wanted.iter().position(|&at| at == name)),
            digits: last.to_string().len(),
            lines,
        }
    }

    /// Each of the lines `wanted`, in pieces of one look.
    fn highlighted(&self, source: &Source, wanted: &[usize]) -> Vec<Vec<Piece>> {
        let text = source.text.slice(..);
        let Some(syntax) = &source.syntax else {
            let plain = |&at: &usize| vec![Piece::new(untabbed(&source.line(at)), Look::Plain)];
            return wanted.iter().map(plain).collect();
        };
        let mut out = Vec::with_capacity(wanted.len());
        // one run of the highlighter for lines that follow one another
        let mut at = 0;
        while at < wanted.len() {
            let mut end = at + 1;
            while end < wanted.len() && wanted[end] == wanted[end - 1] + 1 {
                end += 1;
            }
            if self.stopped() {
                return vec![Vec::new(); wanted.len()];
            }
            let from = source.text.line_to_byte(wanted[at]) as u32;
            let after = (wanted[end - 1] + 1).min(source.text.len_lines());
            let to = source.text.line_to_byte(after) as u32;
            let mut highlighter = syntax.highlighter(text, self.loader, from..to);
            let mut stack = Vec::new();
            let mut pos = from;
            let mut line: Vec<Piece> = Vec::new();
            let first = out.len();
            while pos < to {
                // (the first can be of something that began before)
                while pos >= highlighter.next_event_offset() {
                    let (event, new) = highlighter.advance();
                    if event == HighlightEvent::Refresh {
                        stack.clear();
                    }
                    stack.extend(new);
                }
                let next = highlighter.next_event_offset().min(to);
                if next <= pos {
                    break;
                }
                let written = text.byte_slice(pos as usize..next as usize).to_string();
                let look = match stack.is_empty() {
                    true => Look::Plain,
                    false => Look::Code(stack.clone()),
                };
                for (nth, part) in written.split('\n').enumerate() {
                    if nth > 0 {
                        out.push(std::mem::take(&mut line));
                    }
                    let part = untabbed(part.trim_end_matches('\r'));
                    if !part.is_empty() {
                        line.push(Piece::new(part, look.clone()));
                    }
                }
                pos = next;
            }
            if !line.is_empty() {
                out.push(line);
            }
            out.resize(first + end - at, Vec::new());
            at = end;
        }
        out
    }

    fn file(&self, file: &Text, relations: &[Relation]) -> Thing {
        let Some(source) = self.source(file) else {
            return what_it_is(&file.path);
        };
        let mut lines = Vec::new();
        paragraphs(&words::of_file(self.loader, &source), 3, &mut lines);
        lines.extend(relations.iter().map(|relation| Line {
            hang: 14,
            pieces: vec![
                Piece::new(aligned(relation.name, 14), Look::Dim),
                Piece::new(relation.others.clone(), Look::Plain),
            ],
            ..Line::default()
        }));
        if !relations.is_empty() {
            lines.push(Line::default());
        }
        let Some(syntax) = &source.syntax else {
            return self.other(file);
        };
        let sites = syntax::sites_in(self.loader, syntax, &source.text, OffsetEncoding::Utf8);
        let (mut shown, mut small) = (Vec::new(), 0);
        let mut said = HashMap::new();
        for symbol in &sites.definitions {
            let from = symbol.name_at.0 as usize;
            let of = symbol.span.start.0 as usize..symbol.span.end.0 as usize + 1;
            let extent = source.extent(self.loader, of, symbol.callable);
            if shown.last() == Some(&from) {
                continue;
            }
            if !symbol.callable && !symbol.container && one_line(&extent) {
                small += 1;
                continue;
            }
            if let Some(first) = words::of_definition(&source, &extent).first() {
                said.insert(from as u32 + 1, words::sentence(first).to_string());
            }
            shown.push(from);
            if self.stopped() {
                return Thing::default();
            }
        }
        if shown.is_empty() && small == 0 {
            // it defines nothing: its text is what it is
            let mut all = self.other(file);
            let before = lines.len();
            lines.append(&mut all.lines);
            return Thing {
                lines,
                digits: all.digits,
                name: None,
                at: Some(0).filter(|_| before > 0),
            };
        }
        let of = self.lines(&source, shown, &[], None);
        let commented = !said.is_empty();
        for line in of.lines {
            let words = line.number.and_then(|number| said.remove(&number));
            lines.push(Line { hang: 2, ..line });
            if let Some(words) = words {
                lines.push(Line {
                    hang: of.digits + 4,
                    pieces: vec![Piece::new(
                        format!("{}{words}", " ".repeat(of.digits + 4)),
                        Look::Dim,
                    )],
                    ..Line::default()
                });
            }
            if commented {
                lines.push(Line::default());
            }
        }
        if small > 0 {
            let all = lines.iter().any(|line| line.number.is_some());
            let text = match (all, small) {
                (true, 1) => "and 1 more of one line".to_string(),
                (true, n) => format!("and {n} more of one line"),
                (false, 1) => "1 definition of one line".to_string(),
                (false, n) => format!("{n} definitions of one line"),
            };
            lines.push(Line::said(text, Look::Dim));
        }
        Thing {
            lines,
            digits: of.digits,
            ..Thing::default()
        }
    }

    fn other(&self, file: &Text) -> Thing {
        let Some(source) = self.source(file) else {
            return what_it_is(&file.path);
        };
        if source.text.len_bytes() == 0 {
            return said("empty");
        }
        let lines = 0..source.lines().min(LONGEST);
        self.lines(&source, lines.collect(), &[], None)
    }

    fn folder(
        &self,
        path: &Path,
        root: &Path,
        looks: u64,
        parts: &[Part],
        rest: &[String],
    ) -> Thing {
        let mut lines = Vec::new();
        let folders = words::Folders::new(root, self.loader);
        paragraphs(&folders.words(path), 2, &mut lines);
        let mut purposes = Vec::new();
        for (at, part) in parts.iter().enumerate() {
            if self.stopped() {
                return Thing::default();
            }
            purposes.push(match at < PARTS {
                false => None,
                true => self.purpose(&part.path, looks, || match part.is_folder {
                    true => folders.words(&part.path),
                    false => {
                        let head = words::head_of(&part.path);
                        head.map(|text| Source::new(self.loader, &part.path, text))
                            .map(|source| words::of_file(self.loader, &source))
                            .unwrap_or_default()
                    }
                }),
            });
        }
        let named = |part: &Part| part.name.chars().count();
        let width = parts.iter().map(named).max().unwrap_or(0).min(30) + 2;
        for (part, purpose) in parts.iter().zip(purposes) {
            let look = match part.is_folder {
                true => Look::Folder,
                false => Look::Plain,
            };
            let mut pieces = vec![Piece::new(aligned(&part.name, width), look)];
            pieces.extend(purpose.map(|said| Piece::new(said, Look::Dim)));
            lines.push(Line {
                hang: width,
                pieces,
                ..Line::default()
            });
        }
        if !rest.is_empty() {
            if !parts.is_empty() {
                lines.push(Line::default());
            }
            let count = format!("{} without code", rest.len());
            lines.push(Line {
                hang: count.len() + 2,
                pieces: vec![
                    Piece::new(format!("{count}  "), Look::Dim),
                    Piece::new(rest.join(", "), Look::Dim),
                ],
                ..Line::default()
            });
        }
        Thing {
            lines,
            ..Thing::default()
        }
    }
}

/// The repository's first sentence, and `Starts in  main.go`.
fn band(loader: &Loader, root: &Path, starts: &[String]) -> Thing {
    let words = words::Folders::new(root, loader).words(root);
    let mut lines = Vec::new();
    if let Some(first) = words.first() {
        lines.push(Line::said(words::sentence(first), Look::Plain));
    }
    if !starts.is_empty() {
        lines.push(Line {
            hang: 11,
            pieces: vec![
                Piece::new("Starts in  ", Look::Dim),
                Piece::new(starts.join(", "), Look::Plain),
            ],
            ..Line::default()
        });
    }
    Thing {
        lines,
        ..Thing::default()
    }
}

fn one_line(extent: &Extent) -> bool {
    extent.to - extent.from <= 1
}

fn untabbed(text: &str) -> String {
    text.replace('\t', &" ".repeat(TAB))
}

/// Takes the first `margin` columns, blank, from a line.
fn unindent(pieces: &mut Vec<Piece>, mut margin: usize) {
    while margin > 0 {
        let Some(first) = pieces.first_mut() else {
            return;
        };
        let blank = first.text.len() - first.text.trim_start_matches(' ').len();
        let cut = blank.min(margin);
        first.text.drain(..cut);
        margin -= cut;
        if !first.text.is_empty() {
            return;
        }
        pieces.remove(0);
    }
}

/// A Markdown text as its view draws it, the first diagram as a picture in its place.
fn document(
    loader: &Arc<Loader>,
    text: &str,
    diagram: Option<&(vortex_codex_layout::folio::Folio, std::ops::Range<usize>)>,
    width: usize,
    theme: &vortex_view::Theme,
) -> Thing {
    // (its head can be about the file, for the tools that read it)
    let head = match text.strip_prefix("---\n") {
        Some(rest) => rest
            .find("\n---\n")
            .map_or(0, |at| text[..at + 4 + 5].lines().count()),
        None => 0,
    };
    let all: Vec<&str> = text.lines().collect();
    let part = |from: usize, to: usize| {
        let (from, to) = (from.max(head).min(all.len()), to.min(all.len()));
        all.get(from..to).unwrap_or_default().join("\n")
    };
    let mut lines = Vec::new();
    match diagram {
        None => markdown(loader, part(0, all.len()), theme, &mut lines),
        Some((folio, at)) => {
            markdown(loader, part(0, at.start), theme, &mut lines);
            let page = vortex_codex_layout::folio::page(folio, width, 60);
            drawn(&page.sheet, theme, &mut lines);
            lines.push(Line::default());
            markdown(loader, part(at.end, all.len()), theme, &mut lines);
        }
    }
    while lines.last().is_some_and(|line| line.pieces.is_empty()) {
        lines.pop();
    }
    if lines.is_empty() {
        return said("empty");
    }
    Thing {
        lines,
        ..Thing::default()
    }
}

fn markdown(loader: &Arc<Loader>, text: String, theme: &vortex_view::Theme, out: &mut Vec<Line>) {
    let loader = Arc::new(ArcSwap::from(loader.clone()));
    let view = crate::ui::Markdown::new(super::words_only::words_only(&text), loader);
    for line in view.parse(Some(theme)).lines {
        let pieces: Vec<Piece> = line
            .0
            .iter()
            .map(|span| Piece::new(span.content.as_ref(), Look::As(span.style)))
            .collect();
        let blank = pieces.first().map_or(0, |piece| {
            piece.text.len() - piece.text.trim_start_matches([' ', '•']).len()
        });
        out.push(Line {
            hang: blank.min(8),
            pieces,
            ..Line::default()
        });
    }
}

/// A diagram's cells as lines.
fn drawn(
    sheet: &vortex_codex_layout::folio::Sheet,
    theme: &vortex_view::Theme,
    out: &mut Vec<Line>,
) {
    let mut lines = Vec::new();
    for y in 0..sheet.height {
        let mut pieces: Vec<Piece> = Vec::new();
        for x in 0..sheet.width {
            let mark = sheet.get(x, y);
            let look = Look::As(crate::codex::folio::ink_style(theme, mark.ink));
            match pieces.last_mut().filter(|last| last.look == look) {
                Some(last) => last.text.push(mark.ch),
                None => pieces.push(Piece::new(mark.ch, look)),
            }
        }
        lines.push(Line {
            drawn: true,
            pieces,
            ..Line::default()
        });
    }
    let blank = |line: &Line| line.pieces.iter().all(|piece| piece.text.trim().is_empty());
    while lines.last().is_some_and(blank) {
        lines.pop();
    }
    let first = lines.iter().position(|line| !blank(line)).unwrap_or(0);
    out.extend(lines.into_iter().skip(first));
}
