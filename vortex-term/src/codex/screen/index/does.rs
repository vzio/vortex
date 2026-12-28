//! The page of a function: what it does ([`vortex_codex::steps`]) in rows, and what the keys do on
//! them.
//!
//! A row quotes the code, and the code beside is the place that it is from. `l` unfolds a row that
//! has more to it (`▸`), where it stands: what is in it, or what the call leads to (`▹` where only
//! its name says so). `h` folds what the cursor is in and then goes back, `d` goes to the page of
//! what is called. Who calls the function is one closed row over it.

use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use vortex_codex::model::{Model, NodeId, RelatedState, Relation};
use vortex_codex::steps::rows::{self, Fold, Frame, Ink, Key, Page, Row};
use vortex_codex::steps::File;
use vortex_codex_layout::index::{code_room, Does, Paint};
use vortex_codex_layout::sections::{SectionKind, Text};
use vortex_core::unicode::width::UnicodeWidthChar;
use vortex_view::Editor;

use super::super::beside::{hash, text_at};
use super::super::{Codex, KeyResult};
use crate::codex::beside::{Code, Subject};
use crate::codex::gather::does::{Lead, Leads, Told};
use crate::codex::session::lives::Of;
use crate::codex::session::{self, Session};

/// The heading of callers that nobody told of.
const NOT_CALLED: &str = "Called";
/// The pages kept as they were left.
const KEPT: usize = 32;

/// The pages of functions.
#[derive(Default)]
pub(in crate::codex::screen) struct Doings {
    pages: Vec<(Of, Unfolded)>,
    drawn: Option<Drawn>,
    /// The row that the cursor was on last, for when its page is there again.
    last: Option<(Of, Row)>,
}

/// A page, as it is unfolded.
#[derive(Default)]
struct Unfolded {
    page: Page,
    /// Where the calls of each frame lead.
    leads: Vec<Option<Arc<Leads>>>,
    /// The calls that were opened and wait for what they lead to: the frame, and the name's place.
    opening: Vec<(usize, usize)>,
    /// What is said under the calls that lead to nothing that could be shown.
    nothing: HashMap<(usize, usize), String>,
    /// Its callers are listed.
    callers: bool,
    /// They are what `u` came for: `h` goes back from them at once.
    is_led: bool,
    /// The columns it was begun for, and whether it was known where the calls lead.
    begun: Option<(usize, bool)>,
    /// A key folded or unfolded something: it stays as it is.
    is_kept: bool,
    /// The changes of files that were known when something was opened.
    changes: u64,
}

/// A page as it was drawn last.
struct Drawn {
    of: Of,
    node: NodeId,
    rows: Vec<Row>,
}

/// What tells a row from the others.
fn mark(row: &Row) -> (usize, usize, usize, &Range<usize>) {
    (row.frame, row.at, row.depth, &row.key.span)
}

fn paint(ink: Ink) -> Paint {
    match ink {
        Ink::Word => Paint::Word,
        Ink::Out => Paint::Exit,
        Ink::Here => Paint::Link,
        Ink::Dim => Paint::Text,
    }
}

impl Unfolded {
    /// Where the call whose name is at `at` of `file` leads, if into the repository.
    fn lead(&self, file: &File, at: usize) -> Option<&Lead> {
        let mut frames = self.page.frames.iter().zip(&self.leads);
        frames.find_map(|(frame, leads)| {
            let leads = leads
                .as_ref()
                .filter(|_| std::ptr::eq(Arc::as_ptr(&frame.file), file))?;
            leads.get(&at)
        })
    }

    fn rows(&self, width: usize) -> Vec<Row> {
        rows::rows(&self.page, width, &|file, at| self.lead(file, at).is_some())
    }

    /// Unfolds what a page begins with.
    fn begin(&mut self, width: usize) {
        let mut page = std::mem::take(&mut self.page);
        page.open.clear();
        let (frame, leads) = (page.frames[0].file.clone(), self.leads[0].clone());
        let leads = |file: &File, at: usize| {
            std::ptr::eq(Arc::as_ptr(&frame), file)
                && leads.as_ref().is_some_and(|leads| leads.contains_key(&at))
        };
        rows::begin(&mut page, width, &leads);
        self.page = page;
    }

    /// Takes over what is told of the function, and of the calls that were opened.
    fn take(&mut self, told: &Told, session: &Session) {
        let (Some(file), Some(function)) = (&told.file, told.function) else {
            return;
        };
        let is_same = self.page.frames.first().is_some_and(|frame| {
            // (read again it is another, with the same text)
            frame.function == function && frame.file.text == file.text
        });
        let changes = session.steps_changed();
        if !is_same || changes != self.changes {
            // (the file was changed: what was unfolded were other lines)
            *self = Self {
                callers: self.callers,
                is_led: self.is_led,
                changes,
                ..Self::default()
            };
            self.page.frames.push(Frame {
                file: file.clone(),
                function,
                by_name: false,
            });
            self.leads.push(None);
        }
        self.leads[0].clone_from(&told.leads);
        for (frame, at) in std::mem::take(&mut self.opening) {
            let of = self.page.frames[frame].file.clone();
            let Some(to) = session.opened(&(of.path.clone(), at)) else {
                self.opening.push((frame, at));
                continue;
            };
            let mut frames = Vec::new();
            for one in &to.functions {
                frames.push(self.page.frames.len());
                self.page.frames.push(Frame {
                    file: one.file.clone(),
                    function: one.function,
                    by_name: one.by_name,
                });
                self.leads.push(Some(one.leads.clone()));
            }
            let said = match (to.functions.is_empty(), to.more) {
                (true, _) => Some("its code isn't in the repository, or can't be read".to_string()),
                (_, 0) => None,
                (_, more) => Some(format!("and {more} more")),
            };
            if let Some(said) = said {
                self.nothing.insert((frame, at), said);
            }
            self.page.called.insert((frame, at), frames);
        }
    }

    /// The rows as the list shows them.
    fn texts(&self, rows: &[Row]) -> Vec<Text> {
        let text = |row: &Row| {
            let file = &self.page.frames[row.frame].file;
            let waits = row
                .opens_call
                .is_some_and(|at| self.opening.contains(&(row.frame, at)));
            let by_name = || {
                let lead = row.opens_call.and_then(|at| self.lead(file, at));
                lead == Some(&Lead::ByName)
            };
            let sign = match row.fold {
                Fold::Whole => ' ',
                Fold::Closed if by_name() => '▹',
                Fold::Closed => '▸',
                Fold::Open => '▾',
            };
            // (a wide sign has the cell after it, too)
            let (mut title, mut paints) = (String::new(), Vec::new());
            for (place, c) in row.text.char_indices() {
                let from = title.len();
                title.push(c);
                if c.width().unwrap_or(0) > 1 {
                    title.push(' ');
                }
                let ink = row
                    .inks
                    .iter()
                    .rev()
                    .find(|(span, _)| span.contains(&place));
                if let Some((_, ink)) = ink {
                    paints.push((from..title.len(), paint(*ink)));
                }
            }
            let nothing = row
                .opens_call
                .and_then(|at| self.nothing.get(&(row.frame, at)));
            Text {
                title,
                line: match (waits, nothing) {
                    (true, _) => "loading...".to_string(),
                    (false, Some(said)) if row.fold == Fold::Open => said.clone(),
                    _ => String::new(),
                },
                paints,
                sign: Some(sign),
                depth: row.depth,
                by_name: false,
            }
        };
        rows.iter().map(text).collect()
    }
}

/// What the cursor is on, of what a function's page has of its own.
enum On<'a> {
    /// The closed row of its callers.
    Callers,
    Row(&'a Row),
}

impl Doings {
    fn page(&mut self, of: &Of) -> &mut Unfolded {
        let at = self.pages.iter().position(|(known, _)| known == of);
        let page = at.map_or_else(Default::default, |at| self.pages.remove(at).1);
        if self.pages.len() >= KEPT {
            self.pages.remove(0);
        }
        self.pages.push((of.clone(), page));
        &mut self.pages.last_mut().expect("just pushed").1
    }

    /// The page that is shown.
    fn shown(&self) -> Option<(&Drawn, &Unfolded)> {
        let drawn = self.drawn.as_ref()?;
        let mut pages = self.pages.iter();
        let (_, page) = pages.find(|(of, _)| *of == drawn.of)?;
        Some((drawn, page))
    }

    fn shown_mut(&mut self) -> Option<&mut Unfolded> {
        let of = self.drawn.as_ref().map(|drawn| drawn.of.clone())?;
        Some(self.page(&of))
    }
}

impl Codex {
    /// Where the steps are among the sections of a function: after its callers and those by name.
    const STEPS: usize = 2;

    /// What the focus does, if it is a function whose language tells it, and what is said over the
    /// list.
    pub(super) fn does_section(
        &mut self,
        session: &Session,
        editor: &Editor,
        width: usize,
    ) -> Option<(Does, Option<String>)> {
        let model = session.model.as_ref()?;
        let focus = self.place.focus;
        if !session.tells_steps(model, focus) {
            self.does.drawn = None;
            self.does.last = None;
            return None;
        }
        let of: Of = (model.file_of(focus)?, model.symbol_path(focus)?);
        // the row that the cursor is on stays under it
        if let Some(row) = self.step_row() {
            self.does.last = Some((of.clone(), row));
        } else if self.is_on_steps() || self.place.cursor != focus {
            self.does.last = None;
        }
        // (what `d` and `u` led to)
        let wants_callers = self.want_section == Some(SectionKind::Callers);
        if self.want_section == Some(SectionKind::Callees) {
            self.want_section = None;
        }
        let told = session.steps_of(model, focus);
        let page = self.does.page(&of);
        if let Some(told) = told {
            page.take(told, session);
        }
        let room = code_room(width);
        let (mut rows, mut texts) = (Vec::new(), Vec::new());
        if !page.page.frames.is_empty() {
            let now = (room, page.leads[0].is_some());
            if !page.is_kept && page.begun != Some(now) {
                page.begin(room);
                page.begun = Some(now);
            }
            rows = page.rows(room);
            texts = page.texts(&rows);
        }
        if wants_callers && !page.callers {
            (page.callers, page.is_led) = (true, true);
        }
        let callers = page.callers;
        let waits = self.place.cursor == focus && self.want_section.is_none();
        let last = self.does.last.as_ref().filter(|(known, _)| *known == of);
        if let Some((_, on)) = last.filter(|_| waits && !rows.is_empty()) {
            let found = rows.iter().position(|row| mark(row) == mark(on));
            // (what it was in is folded now: the row that it is folded in)
            let around = || {
                let before = |row: &&Row| row.frame == on.frame && row.at <= on.at;
                let last = rows.iter().rev().find(before)?;
                rows.iter().position(|row| mark(row) == mark(last))
            };
            let index = found.or_else(around).unwrap_or(0);
            self.text = Some((focus, Self::STEPS, index));
        }
        let file = model.file_of(focus).map(|file| model.path(file));
        let loading = session::loading_server(editor, file.as_deref());
        let names = model.related_state(focus, Relation::Named);
        let more = loading.is_some() || matches!(names, RelatedState::Loading { .. });
        let (called, closed) = Self::called(model, focus, more);
        if self.text.is_none() && waits {
            // (nothing is done in it: who calls it)
            let is_empty = told.is_some_and(|told| told.leads.is_some());
            if !rows.is_empty() {
                self.text = Some((focus, Self::STEPS, 0));
            } else if is_empty && !callers && called != NOT_CALLED {
                self.text = Some((focus, 0, 0));
            }
        }
        let calls = Self::server_of_calls(editor, model, focus);
        if wants_callers && calls.is_none() {
            // (those by name are all there are)
            self.named_open = Some(focus);
        }
        if let Some((_, section, _)) = self.text {
            self.place.section = section;
        }
        self.does.drawn = Some(Drawn {
            of,
            node: focus,
            rows,
        });
        let note = match loading {
            Some(server) => Some(format!("{server} still loads: more may come")),
            None => calls.is_none().then(|| {
                let path = file.as_deref().unwrap_or(&model.root);
                let why = session::no_server(editor, session.servers_started, path, "calls");
                let why = why
                    .strip_prefix("not supported\n")
                    .unwrap_or(&why)
                    .to_string();
                let why = why.lines().next().unwrap_or_default();
                format!("by name only: {why}")
            }),
        };
        Some((
            Does {
                called,
                closed: (!callers).then_some(closed),
                ways: match callers {
                    true => self.ways_said(session, model),
                    false => Vec::new(),
                },
                rows: texts,
            },
            note,
        ))
    }

    /// When each caller gets here, by its node in the map.
    fn ways_said(
        &self,
        session: &Session,
        model: &Model,
    ) -> Vec<(vortex_codex_layout::NodeId, String)> {
        let Some(map) = &session.map else {
            return Vec::new();
        };
        let ways = session.ways_to(model, self.place.focus).into_iter();
        ways.filter_map(|(caller, way)| Some((*map.to_graph.get(&caller)?, way)))
            .collect()
    }

    /// How often the function is called, and by whom, in a row. While `more` may be found it says so.
    fn called(model: &Model, id: NodeId, more: bool) -> (String, String) {
        let (mut places, mut tests) = (0, 0);
        let mut names: Vec<&str> = Vec::new();
        for caller in model.callers_of(id) {
            let count = model
                .sites_of(caller, id, vortex_codex::model::EdgeKind::Calls)
                .len()
                .max(1);
            let file = model.file_of(caller).unwrap_or(caller);
            if model.stands_aside(caller) || model.stands_aside(file) {
                tests += count;
                continue;
            }
            places += count;
            let name = model.node(caller).name.as_str();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let so_far = if more { " so far" } else { "" };
        let count = |count: usize| match count {
            1 => "1 place".to_string(),
            count => format!("{count} places"),
        };
        match (places, tests) {
            (0, 0) => (NOT_CALLED.to_string(), String::new()),
            (0, tests) => (
                format!("Called at {} in tests{so_far}", count(tests)),
                String::new(),
            ),
            (places, tests) => {
                let mut said = format!("by {}", names.join(", "));
                if tests > 0 {
                    said = format!("+{tests} in tests  {said}");
                }
                (format!("Called at {}{so_far}", count(places)), said)
            }
        }
    }

    fn on(&self) -> Option<(&Drawn, On<'_>)> {
        let (of, section, index) = self.text?;
        let drawn = self.does.drawn.as_ref().filter(|drawn| drawn.node == of)?;
        match self.section_kind(section)? {
            SectionKind::Does => Some((drawn, On::Row(drawn.rows.get(index)?))),
            SectionKind::Callers => Some((drawn, On::Callers)),
            _ => None,
        }
    }

    /// Whether the cursor is on a row of what a function does, or on the closed one of its callers.
    pub(in crate::codex::screen) fn is_on_steps(&self) -> bool {
        self.on().is_some()
    }

    /// The row that the cursor is on.
    fn step_row(&self) -> Option<Row> {
        match self.on()? {
            (_, On::Row(row)) => Some(row.clone()),
            _ => None,
        }
    }

    /// `l` on a row: what is in it, or what its call leads to, under it.
    pub(super) fn unfold(&mut self) {
        let Some(row) = self.step_row() else {
            if self.is_on_steps() {
                self.open_callers();
            }
            return;
        };
        let Some(page) = self.does.shown_mut() else {
            return;
        };
        if row.fold != Fold::Closed {
            return;
        }
        page.is_kept = true;
        match row.opens_call {
            None => {
                page.page.open.insert(row.key);
            }
            Some(at) => {
                let call = (row.frame, at);
                if !page.opening.contains(&call) {
                    page.opening.push(call);
                }
                // (it is asked for with the next frame)
                self.wants = None;
            }
        }
    }

    /// The callers listed, the cursor on the first.
    pub(super) fn open_callers(&mut self) {
        if let Some(page) = self.does.shown_mut() {
            (page.callers, page.is_led) = (true, false);
        }
        self.text = None;
        self.place.cursor = self.place.focus;
        self.want_section = Some(SectionKind::Callers);
        self.wants = None;
    }

    /// `h`: folds the row that the cursor is on, or the one that it is in. Returns whether there was
    /// one.
    pub(super) fn fold(&mut self) -> bool {
        if self.text.is_none() && self.index_section_kind() == Some(SectionKind::Callers) {
            let Some(page) = self.does.shown_mut().filter(|page| page.callers) else {
                return false;
            };
            page.callers = false;
            if std::mem::take(&mut page.is_led) {
                return false;
            }
            let section = self.place.section;
            self.place.cursor = self.place.focus;
            self.text = Some((self.place.focus, section, 0));
            return true;
        }
        if self.text.is_none() && self.index_section_kind() == Some(SectionKind::Named) {
            let section = self.place.section;
            let is_on_steps = self.does.drawn.is_some() && self.named_open.take().is_some();
            if is_on_steps {
                self.place.cursor = self.place.focus;
                self.text = Some((self.place.focus, section, 0));
            }
            return is_on_steps;
        }
        let Some((drawn, On::Row(row))) = self.on() else {
            return false;
        };
        let Some(at) = drawn.rows.iter().position(|one| mark(one) == mark(row)) else {
            return false;
        };
        let mut depth = row.depth + 1;
        let mut around = None;
        for one in drawn.rows[..=at].iter().rev() {
            if one.depth < depth {
                depth = one.depth;
                if one.fold == Fold::Open {
                    around = Some(one.clone());
                    break;
                }
            }
        }
        let Some(row) = around else {
            return false;
        };
        let index = drawn.rows.iter().position(|one| mark(one) == mark(&row));
        let Some(page) = self.does.shown_mut() else {
            return false;
        };
        page.is_kept = true;
        match row.opens_call {
            Some(at) => {
                page.page.called.remove(&(row.frame, at));
            }
            None => {
                page.page.open.remove(&row.key);
            }
        }
        if let (Some((_, _, at)), Some(index)) = (&mut self.text, index) {
            *at = index;
        }
        true
    }

    /// `z`: all that the rows have in them, or none of it. What the calls lead to stays as it is.
    /// Returns whether the page has such rows.
    pub(super) fn unfold_all(&mut self, width: usize) -> bool {
        let room = code_room(width);
        let Some(page) = self.does.shown_mut() else {
            return false;
        };
        if page.page.frames.is_empty() {
            return false;
        }
        page.is_kept = true;
        let closed = |page: &Unfolded| {
            let rows = page.rows(room).into_iter();
            let closed = rows.filter(|row| row.fold == Fold::Closed && row.opens_call.is_none());
            closed.map(|row| row.key).collect::<Vec<Key>>()
        };
        let mut keys = closed(page);
        if keys.is_empty() {
            page.page.open.clear();
            page.page.called.clear();
            return true;
        }
        while !keys.is_empty() {
            page.page.open.extend(keys);
            keys = closed(page);
        }
        true
    }

    /// `d` and `u` on a row: to the function that it calls. Returns whether there is one.
    pub(super) fn follow_step(&mut self, editor: &Editor) -> bool {
        let Some(row) = self.step_row() else {
            return false;
        };
        let Some((_, page)) = self.does.shown() else {
            return false;
        };
        let to = row.opens_call.or(row.calls).and_then(|at| {
            let file = &page.page.frames[row.frame].file;
            match page.lead(file, at)? {
                Lead::Here(path, at) => Some((path.clone(), *at)),
                Lead::ByName => {
                    let name = file.name_from(at).to_string();
                    let one = session::with(editor, |session| session.named_once(&name));
                    one.flatten()
                }
            }
        });
        to.is_some_and(|(path, at)| self.go_to_place(editor, path, at))
    }

    /// `Enter` on a row: its place in the editor.
    pub(super) fn enter_step(&mut self) -> KeyResult {
        let Some((path, line)) = self.step_place() else {
            self.unfold();
            return KeyResult::Consumed;
        };
        KeyResult::Open(path, Some(line as usize))
    }

    /// The file and the line that the row under the cursor is from.
    fn step_place(&self) -> Option<(PathBuf, u32)> {
        let row = self.step_row()?;
        let (_, page) = self.does.shown()?;
        let file = &page.page.frames[row.frame].file;
        Some((file.path.clone(), file.line(row.at) as u32))
    }

    /// The function that the row under the cursor calls, else the page's: for the keys that take
    /// one.
    pub(super) fn step_node(&self, model: &Model) -> Option<NodeId> {
        let (drawn, _) = self.on()?;
        let to = || {
            let row = self.step_row()?;
            let (_, page) = self.does.shown()?;
            let file = &page.page.frames[row.frame].file;
            let Lead::Here(path, at) = page.lead(file, row.opens_call.or(row.calls)?)? else {
                return None;
            };
            let file = model.file(path)?;
            Some(model.symbol_on(file, *at).unwrap_or(file))
        };
        Some(to().unwrap_or(drawn.node))
    }

    /// The last line of the screen on a row: where it is from.
    pub(super) fn step_said(&self, model: &Model) -> Option<String> {
        let (path, line) = self.step_place()?;
        let path = path.strip_prefix(&model.root).unwrap_or(&path);
        Some(format!("{}:{}", path.display(), line + 1))
    }

    /// What stands beside a row: the code around it, its line marked.
    pub(in crate::codex::screen) fn step_subject(
        &self,
        editor: &Editor,
        session: &Session,
    ) -> Option<(String, u64, Subject)> {
        let (path, line) = self.step_place()?;
        let file = text_at(editor, session.looks, path.clone());
        let what = format!("step {} {line}", path.display());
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
        Some((what, stamp, Subject::Code(code)))
    }

    /// What the page needs asked: what the function does, what the calls that were opened lead to,
    /// when its callers call it.
    pub(super) fn step_wants(&self, wants: &mut session::Wants) {
        let focus = self.place.focus;
        wants.does.push(focus);
        // (what it calls is asked call by call, and its callers' sites are its references)
        wants.calls.clear();
        let Some((_, page)) = self.does.shown().filter(|(drawn, _)| drawn.node == focus) else {
            return;
        };
        for &(frame, at) in &page.opening {
            let file = &page.page.frames[frame].file;
            wants.opens.push((file.path.clone(), at));
        }
        if page.callers {
            wants.ways.push(focus);
        }
    }
}
