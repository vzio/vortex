//! Links: stepping through them, following one, and opening what it points to.

use std::path::{Path, PathBuf};

use vortex_core::Selection;
use vortex_view::editor::Action;
use vortex_view::Editor;

use crate::commands::{self};
use crate::compositor::Compositor;

use super::{is_markdown, open, parse::Target, MarkdownView, Start};

impl MarkdownView {
    /// `Tab`/`S-Tab`: the next or previous link from the reading line, selected.
    pub(super) fn next_link(&mut self, forward: bool) {
        let page = &self.laid.as_ref().unwrap().page;
        let all: Vec<(usize, usize)> = page
            .lines
            .iter()
            .enumerate()
            .flat_map(|(line, l)| (0..l.links().len()).map(move |i| (line, i)))
            .collect();
        if all.is_empty() {
            return;
        }
        let here = self.selected.filter(|(line, _)| *line == self.reading);
        let next = if forward {
            match here {
                Some(at) => all.iter().find(|&&link| link > at),
                None => all.iter().find(|&&(line, _)| line >= self.reading),
            }
            .or(all.first())
        } else {
            match here {
                Some(at) => all.iter().rev().find(|&&link| link < at),
                None => all.iter().rev().find(|&&(line, _)| line < self.reading),
            }
            .or(all.last())
        };
        if let Some(&(line, i)) = next {
            self.reading = line;
            self.selected = Some((line, i));
            self.keep_visible();
        }
    }

    /// `Enter`: follows the selected link, or the reading line's first.
    pub(super) fn follow(&mut self, cx: &mut commands::Context) {
        let page = &self.laid.as_ref().unwrap().page;
        // an empty file's page has no line
        let line = page.lines.get(self.reading);
        let links = line.map(|line| line.links()).unwrap_or_default();
        let index = match self.selected {
            Some((line, i)) if line == self.reading => links.get(i).map(|link| link.2),
            _ => links.first().map(|link| link.2),
        };
        // a line of a Folio document's snippet goes where its caption does
        let index = index.or_else(|| {
            let block = line?.code?;
            page.code_blocks[block].link
        });
        let Some(link) = index else {
            cx.editor.set_error("No link on this line");
            return;
        };
        let target = page.links[link].clone();
        if let Target::Place(place) = &target {
            let from = cx
                .editor
                .document(self.doc)
                .and_then(|doc| doc.path().map(Path::to_path_buf));
            if let Some(from) = from {
                crate::folios::show::follow(cx, &from, place);
            }
            return;
        }
        if let Some(line) = page.internal_target(&target) {
            self.go_to_line(line);
            return;
        }
        let (wiki, dest) = match target {
            Target::Url(url) => (false, url),
            Target::Wiki(dest) => (true, dest),
            Target::Footnote(_) | Target::FootnoteBack(_) | Target::Place(_) => return,
        };
        if let Some(anchor) = dest.strip_prefix('#') {
            let path = cx
                .editor
                .document(self.doc)
                .and_then(|doc| doc.path().map(Path::to_path_buf));
            match path {
                Some(path) => {
                    crate::markdown_links::goto::missing_heading(cx.editor, anchor, &path)
                }
                None => cx.editor.set_error(format!("No heading {dest}")),
            }
            return;
        }
        let Some(link) = crate::markdown_links::parse::Link::of(wiki, &dest) else {
            return;
        };
        // the one resolver of every link (see `markdown_links::resolve`); a web link is yanked
        let from = cx
            .editor
            .document(self.doc)
            .and_then(|doc| doc.path().map(Path::to_path_buf));
        crate::markdown_links::goto::follow(
            cx,
            link,
            from,
            crate::markdown_links::goto::Opener::Page,
        );
    }
}

/// Whether a link goes to the web (or anywhere with a scheme but `file:`): yanked, never opened.
pub(crate) fn is_web(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        // a Windows drive is not a scheme (and `vx` doesn't run there anyway)
        && scheme.len() > 1
        && !scheme.eq_ignore_ascii_case("file")
}

/// The line a GitHub-style `#L12` or `#L12-L20` fragment points to (from 1).
pub(crate) fn fragment_line(fragment: &str) -> Option<usize> {
    let first = fragment.split('-').next()?;
    first.strip_prefix('L')?.parse().ok().filter(|&n| n > 0)
}

/// Opens a local link's file: a Markdown file rendered (at its `#heading`), any other file in
/// the editor (at its `#L12` line). The page it leaves is a place history comes back to.
pub(crate) fn open_link(
    _compositor: &mut Compositor,
    editor: &mut Editor,
    path: PathBuf,
    fragment: Option<String>,
) {
    // the page it leaves is the place: history keeps it, and the window goes on to the file
    let page = editor.tree.focus;
    crate::screens::close(editor, page);
    let opened = editor.without_history(|editor| editor.open(&path, Action::Replace));
    if let Err(err) = opened {
        editor.set_error(format!("Failed to open {}: {err}", path.display()));
        return;
    }
    let markdown = is_markdown(vortex_view::doc!(editor));
    if markdown {
        // the page opens at its top when the heading isn't there: say so, as `gd` does
        let missing = fragment.clone().filter(|anchor| {
            let source = vortex_view::doc!(editor).text().to_string();
            !anchor.is_empty()
                && crate::markdown_links::parse::find_heading(
                    &crate::markdown_links::parse::headings(&source),
                    anchor,
                )
                .is_none()
        });
        let start = match fragment {
            Some(anchor) if !anchor.is_empty() => Start::Anchor(anchor),
            _ => Start::Source,
        };
        if open(editor, start) {
            if let Some(screen) = editor.tree.focused_screen() {
                if let Some(screen) = editor.screens.get_mut(screen) {
                    screen.arrived = true;
                }
            }
        }
        if let Some(anchor) = missing {
            crate::markdown_links::goto::missing_heading(editor, &anchor, &path);
        }
    } else if let Some(line) = fragment.as_deref().and_then(fragment_line) {
        let (view, doc) = vortex_view::current!(editor);
        let text = doc.text().slice(..);
        let line = (line - 1).min(text.len_lines().saturating_sub(1));
        doc.set_selection(view.id, Selection::point(text.line_to_char(line)));
        vortex_view::align_view(doc, view, vortex_view::Align::Center);
    }
}
