//! Searching both sides of a diff: the prompt, the matches, and going on in the other files of
//! the entry the diff was opened from.

use std::ops::Range;
use std::sync::Arc;

use vortex_core::RopeSlice;
use vortex_stdx::rope::{Config, Regex, RegexBuilder, RopeSliceExt};
use vortex_vcs::FileChange;
use vortex_view::screen::ScreenId;
use vortex_view::Editor;

use super::{rows::RowKind, DiffView, Side};
use crate::compositor::{Compositor, Context, EventResult};
use crate::ui::{Prompt, PromptEvent};

/// Reads both sides of a file of the entry, off the main thread.
pub type ReadSides = Arc<dyn Fn(&FileChange) -> anyhow::Result<(String, String)> + Send + Sync>;

/// The register of the search, its history.
const REGISTER: char = '/';

/// Rows kept above a match that was out of view.
const MATCH_CONTEXT: usize = 5;

/// A match on one side of the diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Match {
    /// The row it starts on.
    row: usize,
    is_left: bool,
    /// The lines of its side that it is on, and its bytes in the text.
    lines: Range<usize>,
    bytes: Range<usize>,
}

pub(super) struct Search {
    regex: Regex,
    /// By row; a match in lines that both sides have is there once, as the right side's.
    matches: Vec<Match>,
    /// The match the keys are at.
    current: Option<usize>,
    /// Which look in the other files is running; an older one is dropped.
    looking: Option<usize>,
}

/// What `esc` in the prompt brings back.
struct Before {
    position: (usize, usize),
    hscroll: usize,
    hunk: usize,
    search: Option<Search>,
}

fn compile(query: &str, crlf: bool, editor: &Editor) -> Result<Regex, String> {
    let smart_case = editor.config().search.smart_case;
    let config = Config::new()
        .case_insensitive(smart_case && !vortex_core::search::has_uppercase(query))
        .multi_line(true)
        .crlf(crlf);
    let regex = RegexBuilder::new().syntax(config).build(query);
    regex.map_err(|err| err.to_string())
}

/// The matches in `text` that aren't empty.
fn find<'a>(regex: &'a Regex, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    let input = RopeSlice::from(text);
    let found = regex.find_iter(input.regex_input()).map(|m| m.range());
    let found: Vec<_> = found.filter(|range| !range.is_empty()).collect();
    found.into_iter()
}

impl Search {
    /// The parts of a line that are in a match, each with whether that is the current one.
    pub(super) fn in_line(
        &self,
        is_left: bool,
        side: &Side,
        line: usize,
    ) -> Vec<(Range<usize>, bool)> {
        let bytes = side.lines[line].clone();
        let mut parts = Vec::new();
        for (index, found) in self.matches.iter().enumerate() {
            if found.is_left != is_left || !found.lines.contains(&line) {
                continue;
            }
            let start = found.bytes.start.max(bytes.start);
            let end = found.bytes.end.min(bytes.end);
            if start < end {
                let current = self.current == Some(index);
                parts.push((start - bytes.start..end - bytes.start, current));
            }
        }
        parts
    }
}

impl DiffView {
    /// `match 2/7`, for the status row.
    pub(super) fn search_position(&self) -> Option<String> {
        let search = self.search.as_ref()?;
        let count = search.matches.len();
        Some(match (search.looking, search.current) {
            (Some(_), _) => "searching the other files".to_string(),
            (None, Some(current)) => format!("match {}/{count}", current + 1),
            (None, None) => format!("{count} matches"),
        })
    }

    /// `/`: asks for a regex, with the history and the settings of the search in a buffer.
    pub(super) fn search_prompt(&mut self, screen: ScreenId, editor: &mut Editor) -> EventResult {
        let mut completions: Vec<String> = editor
            .registers
            .read(REGISTER, editor)
            .map(|values| values.take(200).map(|value| value.to_string()).collect())
            .unwrap_or_default();
        completions.sort_unstable();
        completions.dedup();
        let mut before = Some(Before {
            position: (self.scroll, self.offset),
            hscroll: self.hscroll,
            hunk: self.current,
            search: self.search.take(),
        });
        let position = (self.scroll, self.offset);
        let mut prompt = Prompt::new(
            "search:".into(),
            Some(REGISTER),
            move |_: &Editor, input: &str| {
                let fits = completions.iter().filter(|item| item.starts_with(input));
                fits.map(|item| (0.., item.clone().into())).collect()
            },
            move |cx, input: &str, event| {
                let jobs = &mut *cx.jobs;
                crate::screens::with_state::<DiffView, _>(cx.editor, screen, |diff, editor| {
                    match event {
                        PromptEvent::Abort => {
                            let Some(before) = before.take() else {
                                return;
                            };
                            diff.search = before.search;
                            diff.hscroll = before.hscroll;
                            diff.current = before.hunk;
                            diff.set_position(before.position.0, before.position.1);
                            return;
                        }
                        PromptEvent::Update => (),
                        PromptEvent::Validate if input.is_empty() => {
                            // nothing to search: as before
                            diff.search = before.take().and_then(|before| before.search);
                            return;
                        }
                        PromptEvent::Validate => editor.registers.last_search_register = REGISTER,
                    }
                    diff.search = None;
                    if input.is_empty() {
                        return diff.set_position(position.0, position.1);
                    }
                    match compile(input, diff.has_crlf(), editor) {
                        Ok(regex) => {
                            diff.set_position(position.0, position.1);
                            diff.search_for(regex);
                            let mut found = diff.search_from(position.0, true);
                            if !found && editor.config().search.wrap_around {
                                found = diff.search_from(0, true);
                            }
                            if !found && event == PromptEvent::Validate {
                                diff.search_on(true, screen, editor, jobs);
                            }
                        }
                        Err(err) if event == PromptEvent::Validate => {
                            let line = err.lines().last().unwrap_or_default().trim();
                            editor.set_error(format!("Invalid regex: {line}"));
                        }
                        Err(_) => (),
                    }
                });
            },
        )
        .with_language("regex", Arc::clone(&editor.syn_loader));
        prompt.recalculate_completion(editor);
        EventResult::Consumed(Some(Box::new(
            move |compositor: &mut Compositor, _: &mut Context| {
                compositor.push(Box::new(prompt));
            },
        )))
    }

    fn has_crlf(&self) -> bool {
        self.left.text.contains("\r\n") || self.right.text.contains("\r\n")
    }

    /// Searches this file for `regex`, at no match yet.
    fn search_for(&mut self, regex: Regex) {
        self.search = Some(Search {
            matches: self.matches(&regex),
            regex,
            current: None,
            looking: None,
        });
    }

    /// Finds the matches again, after the rows changed: at the same one, or the next.
    pub(super) fn search_again(&mut self) {
        let Some(mut search) = self.search.take() else {
            return;
        };
        let at = search.current.and_then(|n| search.matches.get(n)).cloned();
        search.matches = self.matches(&search.regex);
        search.current = at.and_then(|at| {
            let same = |found: &Match| found.is_left == at.is_left && found.bytes == at.bytes;
            let next = search.matches.iter().position(|found| found.row >= at.row);
            search.matches.iter().position(same).or(next)
        });
        self.search = Some(search);
    }

    fn matches(&self, regex: &Regex) -> Vec<Match> {
        let mut matches = Vec::new();
        for (is_left, side) in [(true, &self.left), (false, &self.right)] {
            // the row of each line
            let mut rows = vec![(0, false); side.lines.len()];
            for (index, row) in self.rows.iter().enumerate() {
                if let Some(line) = if is_left { row.left } else { row.right } {
                    rows[line] = (index, row.kind == RowKind::Equal);
                }
            }
            for bytes in find(regex, &side.text) {
                let line = |byte| side.lines.partition_point(|line| line.start <= byte) - 1;
                let lines = line(bytes.start)..line(bytes.end - 1) + 1;
                // the right side has it too
                if is_left && rows[lines.clone()].iter().all(|(_, equal)| *equal) {
                    continue;
                }
                matches.push(Match {
                    row: rows[lines.start].0,
                    is_left,
                    lines,
                    bytes,
                });
            }
        }
        matches.sort_by_key(|found| (found.row, !found.is_left, found.bytes.start));
        matches
    }

    /// Goes to the first match at or after `row`, or to the last one before it. Whether there is
    /// one.
    fn search_from(&mut self, row: usize, forward: bool) -> bool {
        let Some(search) = &self.search else {
            return false;
        };
        let matches = &search.matches;
        let found = match forward {
            true => matches.iter().position(|found| found.row >= row),
            false => matches.iter().rposition(|found| found.row <= row),
        };
        found.is_some_and(|index| {
            self.go_to_match(index);
            true
        })
    }

    fn go_to_match(&mut self, index: usize) {
        let Some(search) = &mut self.search else {
            return;
        };
        let Some(found) = search.matches.get(index).cloned() else {
            return;
        };
        search.current = Some(index);
        if self.selection.is_some() {
            return self.select_to(found.row);
        }
        let hunk = self.hunks.partition_point(|start| *start <= found.row);
        if !(self.scroll..self.scroll + self.visible.max(1)).contains(&found.row) {
            self.set_position(found.row.saturating_sub(MATCH_CONTEXT), 0);
            self.show_row(found.row);
        }
        self.current = hunk.saturating_sub(1);
        self.show_column(&found);
    }

    /// Scrolls sideways to a match, when lines don't wrap.
    fn show_column(&mut self, found: &Match) {
        let (side, width) = match found.is_left {
            true => (&self.left, self.text_widths.0),
            false => (&self.right, self.text_widths.1),
        };
        if self.wrap || width == 0 {
            return;
        }
        let line = &side.lines[found.lines.start];
        let end = found.bytes.end.min(line.end);
        let column = |byte: usize| {
            let text = &side.text[line.start..byte.max(line.start)];
            super::render::layout(text, &self.format(width), |_, _, _, _, _| true).1
        };
        let (start, end) = (column(found.bytes.start.min(line.end)), column(end));
        if start < self.hscroll || end > self.hscroll + width {
            self.hscroll = start.saturating_sub(width / 3);
            if end <= width {
                self.hscroll = 0;
            }
        }
    }

    /// `n`/`N` during a search: `count` matches on, then in the other files.
    pub(super) fn step_match(
        &mut self,
        count: usize,
        forward: bool,
        screen: ScreenId,
        cx: &mut Context,
    ) {
        let Some(search) = &self.search else {
            return;
        };
        if search.looking.is_some() {
            return;
        }
        let last = search.matches.len().checked_sub(1);
        let next = match (search.current, last) {
            (_, None) => None,
            (None, Some(last)) => Some(if forward { 0 } else { last }),
            (Some(current), Some(last)) if forward && current < last => {
                Some((current + count).min(last))
            }
            (Some(current), Some(_)) if !forward && current > 0 => {
                Some(current.saturating_sub(count))
            }
            _ => None,
        };
        match next {
            Some(next) => self.go_to_match(next),
            // a selection stays in its file
            None if self.selection.is_some() => cx.editor.set_error("No more matches"),
            None => self.search_on(forward, screen, cx.editor, cx.jobs),
        }
    }

    /// Looks for the next file of the entry with a match, in the background, and shows it. With
    /// none, goes around the ends of this file, as `search.wrap-around` says.
    fn search_on(
        &mut self,
        forward: bool,
        screen: ScreenId,
        editor: &mut Editor,
        jobs: &mut crate::job::Jobs,
    ) {
        let wrap_around = editor.config().search.wrap_around;
        let Some(search) = &mut self.search else {
            return;
        };
        let others = self.nav.as_ref().and_then(|nav| {
            let read = nav.read.as_ref()?(editor);
            Some((
                others(&(nav.files)(), &nav.current, forward, wrap_around),
                read,
            ))
        });
        let Some((others, read)) = others.filter(|(others, _)| !others.is_empty()) else {
            return self.search_around(forward, editor);
        };
        self.looks += 1;
        let look = self.looks;
        search.looking = Some(look);
        let regex = search.regex.clone();
        jobs.callback(async move {
            let found = tokio::task::spawn_blocking(move || {
                others.into_iter().find(|(change, _)| {
                    read(change).is_ok_and(|(left, right)| {
                        [left, right]
                            .iter()
                            .any(|text| find(&regex, text).next().is_some())
                    })
                })
            })
            .await?;
            let call = move |editor: &mut Editor, _: &mut Compositor| {
                crate::screens::with_state::<DiffView, _>(editor, screen, |diff, editor| {
                    let Some(search) = &mut diff.search else {
                        return;
                    };
                    if search.looking != Some(look) {
                        return;
                    }
                    search.looking = None;
                    match found {
                        Some((change, around)) => {
                            diff.search_in(&change, around, forward, editor);
                        }
                        None => diff.search_around(forward, editor),
                    }
                });
            };
            Ok(crate::job::Callback::EditorCompositor(Box::new(call)))
        });
    }

    /// Shows another file, at its first or last match.
    fn search_in(&mut self, change: &FileChange, around: bool, forward: bool, editor: &mut Editor) {
        let Some(search) = self.search.take() else {
            return;
        };
        if !self.show_file(change, editor) {
            self.search = Some(search);
            return editor.set_error(format!("Can't show {}", super::relative(change.path())));
        }
        self.search_for(search.regex);
        let row = if forward { 0 } else { self.rows.len() };
        self.search_from(row, forward);
        let name = super::relative(change.path());
        editor.set_status(match around {
            true => format!("Search wrapped around to {name}"),
            false => format!("Search goes on in {name}"),
        });
    }

    /// Around the ends of this file.
    fn search_around(&mut self, forward: bool, editor: &mut Editor) {
        let count = self
            .search
            .as_ref()
            .map_or(0, |search| search.matches.len());
        if count == 0 || !editor.config().search.wrap_around {
            return editor.set_error("No more matches");
        }
        self.go_to_match(if forward { 0 } else { count - 1 });
        editor.set_status("Wrapped around the diff");
    }
}

/// The other files of the entry in the order the search takes them, each with whether it is past
/// the end of the list; without those that `n` and `N` skip.
fn others(
    files: &[(FileChange, bool)],
    current: &FileChange,
    forward: bool,
    wrap_around: bool,
) -> Vec<(FileChange, bool)> {
    let is_current = |(change, _): &&(FileChange, bool)| change.path() == current.path();
    let position = files.iter().position(|file| is_current(&file));
    let (before, after) = match position {
        Some(position) => (&files[..position], &files[position + 1..]),
        None => files.split_at(files.partition_point(|(file, _)| file.path() < current.path())),
    };
    let open = |files: &[(FileChange, bool)], around| -> Vec<_> {
        let files = files.iter().filter(|(_, skip)| !skip);
        let mut files: Vec<_> = files.map(|(file, _)| (file.clone(), around)).collect();
        if !forward {
            files.reverse();
        }
        files
    };
    let (first, second) = if forward {
        (after, before)
    } else {
        (before, after)
    };
    let mut others = open(first, false);
    if wrap_around {
        others.extend(open(second, true));
    }
    others
}
