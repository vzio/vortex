//! Searching the rendered page: the prompt, the matches and stepping through them.

use vortex_core::regex::{Regex, RegexBuilder};
use vortex_core::unicode::width::UnicodeWidthStr;
use vortex_view::Editor;

use crate::commands::{self};
use crate::ui::{self, PromptEvent};

use super::MarkdownView;

impl MarkdownView {
    /// `/`: a search of the page's text (a regex, case-insensitive unless it has capitals).
    pub(super) fn search_prompt(&mut self, cx: &mut commands::Context) {
        {
            let mut search = self.search.borrow_mut();
            search.previous = search.query.clone();
            search.from = self.reading;
        }
        let shared = self.search.clone();
        let prompt = ui::Prompt::new(
            "search:".into(),
            None,
            |_editor, _input| Vec::new(),
            move |cx, input: &str, event| {
                let mut search = shared.borrow_mut();
                match event {
                    PromptEvent::Update | PromptEvent::Validate => {
                        search.query = input.to_string();
                        search.changed = true;
                        if event == PromptEvent::Validate && compile(input).is_err() {
                            cx.editor.set_error("Invalid regex");
                        }
                    }
                    PromptEvent::Abort => {
                        search.query = search.previous.clone();
                        search.changed = true;
                        search.aborted = true;
                    }
                }
            },
        );
        cx.callback.push(Box::new(move |compositor, _| {
            compositor.push(Box::new(prompt))
        }));
    }

    /// Applies what the search prompt changed: the matches, and the reading line on the first
    /// one from where the search started.
    pub(super) fn apply_search(&mut self) {
        let (changed, aborted, from) = {
            let mut search = self.search.borrow_mut();
            let state = (search.changed, search.aborted, search.from);
            search.changed = false;
            search.aborted = false;
            state
        };
        if !changed {
            return;
        }
        let query = self.search.borrow().query.clone();
        self.regex = (!query.is_empty()).then(|| compile(&query).ok()).flatten();
        self.find_matches();
        // no match (anymore): back where the search started, as `Esc` does
        if aborted || self.matches.is_empty() {
            self.reading = from.min(self.len() - 1);
        } else if let Some(&(line, _, _)) = self
            .matches
            .iter()
            .find(|(line, _, _)| *line >= from)
            .or(self.matches.first())
        {
            self.reading = line;
            self.reveal_match();
        }
        self.selected = None;
        self.keep_visible();
    }

    /// Scrolls the reading line's code block to its first match, if it is out of sight.
    pub(super) fn reveal_match(&mut self) {
        if let Some(&(line, start, end)) = self
            .matches
            .iter()
            .find(|(line, _, _)| *line == self.reading)
        {
            self.reveal(line, start, end);
        }
    }

    pub(super) fn find_matches(&mut self) {
        self.matches.clear();
        let (Some(regex), Some(laid)) = (&self.regex, &self.laid) else {
            return;
        };
        for (i, line) in laid.page.lines.iter().enumerate() {
            let text = line.text();
            for found in regex.find_iter(&text) {
                if found.as_str().is_empty() {
                    continue;
                }
                let start = text[..found.start()].width();
                let end = start + found.as_str().width();
                self.matches.push((i, start, end));
            }
        }
    }

    /// `n`/`N`: the next or previous line with a match.
    pub(super) fn next_match(&mut self, editor: &mut Editor, forward: bool) {
        if self.regex.is_none() {
            editor.set_error("No search");
            return;
        }
        let lines: Vec<usize> = self.matches.iter().map(|(line, _, _)| *line).collect();
        let next = if forward {
            lines
                .iter()
                .find(|&&line| line > self.reading)
                .or(lines.first())
        } else {
            lines
                .iter()
                .rev()
                .find(|&&line| line < self.reading)
                .or(lines.last())
        };
        match next {
            Some(&line) => {
                let wrapped =
                    (forward && line <= self.reading) || (!forward && line >= self.reading);
                self.reading = line;
                self.reveal_match();
                self.keep_visible();
                if wrapped {
                    editor.set_status("Wrapped around the page");
                }
            }
            None => editor.set_error("No matches"),
        }
    }
}

pub(super) fn compile(query: &str) -> Result<Regex, vortex_core::regex::Error> {
    let insensitive = !vortex_core::search::has_uppercase(query);
    RegexBuilder::new(query)
        .case_insensitive(insensitive)
        .build()
}
