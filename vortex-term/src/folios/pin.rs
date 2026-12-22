//! A Folio document's pin (this fork): the commit it describes, and its snippets as they were
//! there, mapped to today.
//!
//! A snippet shows its lines **as they were at the pin's commit**, read through git, or the text
//! the document kept for it (captured, when its file had uncommitted changes as the pin was set).
//! Its lines are mapped from the pin to today with line history's mapping, forward: through the
//! file's diff at each commit of HEAD's first-parent line after the pin that changed it, then
//! through the buffer's diff against HEAD (the gutter's). A snippet whose lines a diff touched is
//! marked `changed since <pin>`; one whose lines are all gone, `gone since <pin>`. Neither changes
//! what it shows: the document describes the pin.
//!
//! Without a pin (a document never saved) or outside git, a snippet shows the file as it is.
//! Nothing is written or cached on disk; the versions read are kept in memory by commit, HEAD and
//! path, and read again when HEAD moves.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use vortex_vcs::line_history::{map_back, map_forward, normalize};
use vortex_vcs::staging::line_hunks;
use vortex_vcs::Trail;
use vortex_view::Editor;

use super::doc::{self, Pin, Reference, Snippet};

/// What git the document's repository has, as the editor reads it.
#[derive(Clone)]
pub struct Git {
    pub root: PathBuf,
    providers: vortex_vcs::DiffProviderRegistry,
    trust: bool,
    /// HEAD's commit, `None` outside git (or without a commit).
    pub head: Option<String>,
    trails: Rc<Trails>,
}

impl Git {
    pub fn of(editor: &Editor, root: &Path) -> Self {
        let trust = editor
            .workspace_trust
            .query(root, vortex_loader::workspace_trust::TrustQuery::Git)
            .is_trusted();
        let providers = editor.diff_providers.clone();
        let head = providers.head_id(root, trust).ok();
        Self {
            root: root.to_path_buf(),
            providers,
            trust,
            head,
            trails: editor.extensions.shared(),
        }
    }

    /// `file`'s versions from `pin` to HEAD, read once per pin, HEAD and file.
    fn trail(&self, pin: &str, file: &Path) -> Option<Arc<Trail>> {
        let head = self.head.clone()?;
        let key = (pin.to_string(), head, file.to_path_buf());
        if let Some(trail) = self.trails.0.borrow().get(&key) {
            return trail.clone();
        }
        let trail = self
            .providers
            .file_trail(&self.root, self.trust, pin, file)
            .ok()
            .map(Arc::new);
        let mut trails = self.trails.0.borrow_mut();
        // a document has few files: a bound keeps a long session in check
        if trails.len() > 256 {
            trails.clear();
        }
        trails.insert(key, trail.clone());
        trail
    }

    /// Whether `file` (absolute) differs from HEAD: its buffer, saved or not, or the file on disk.
    pub fn uncommitted(&self, editor: &Editor, file: &Path) -> bool {
        let Some(head) = &self.head else {
            return false;
        };
        let Some(trail) = self.trail(head, file) else {
            return false;
        };
        let at_head = trail.texts.last().cloned().flatten();
        let today = today(editor, file);
        at_head != today
    }
}

/// The versions of files read.
#[derive(Default)]
struct Trails(RefCell<HashMap<TrailKey, Option<Arc<Trail>>>>);

/// The pin, HEAD and the file.
type TrailKey = (String, String, PathBuf);

/// `file`'s text today: its buffer if it is open, else the file; `None` when there is neither.
pub fn today(editor: &Editor, file: &Path) -> Option<String> {
    match editor.document_by_path(file) {
        Some(doc) => Some(doc.text().to_string()),
        None => std::fs::read(file)
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned()),
    }
}

/// The lines `range` of `text`, as text (each with its line break).
pub fn lines_of(text: &str, range: &Range<u32>) -> String {
    let mut out = String::new();
    for line in text
        .split_inclusive('\n')
        .skip(range.start as usize)
        .take(range.len())
    {
        out.push_str(line);
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn line_count(text: &str) -> u32 {
    text.split_inclusive('\n').count() as u32
}

/// A snippet's mark: what happened to its lines since the pin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mark {
    /// Its lines changed since the pin (the short commit).
    Changed(String),
    /// Its lines are gone since the pin.
    Gone(String),
    /// It can't be shown, and why (the file isn't in the pin's commit, git can't be read, the
    /// symbol isn't known...).
    Missing(String),
}

impl Mark {
    pub fn text(&self) -> String {
        match self {
            Mark::Changed(pin) => format!("changed since {pin}"),
            Mark::Gone(pin) => format!("gone since {pin}"),
            Mark::Missing(why) => why.clone(),
        }
    }
}

/// A snippet as it shows, and where its lines are today.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// The reference, as written, with the pin: `src/auth.rs:12-30 @ a1b2c3d`.
    pub caption: String,
    pub mark: Option<Mark>,
    /// The lines it shows: as they were at the pin, captured, or the file's (no pin).
    pub text: String,
    /// The file, absolute.
    pub file: PathBuf,
    /// Its lines today; `None` when they are gone (or the file is).
    pub today: Option<Range<u32>>,
    /// The text of those lines today.
    pub today_text: String,
    /// The nearest line today, for `Enter` on lines that are gone.
    pub nearest: u32,
    /// The file isn't there today: `Enter` opens it at the pin.
    pub file_gone: bool,
}

/// What a snippet shows, given the document's pin, its repository's git, and where the symbol
/// of a symbol path is today (from Codex's model, if it has read it).
pub fn show(
    editor: &Editor,
    git: &Git,
    pin: Option<&Pin>,
    snippet: &Snippet,
    symbol_lines: Option<Range<u32>>,
) -> Shown {
    let reference = &snippet.reference;
    let file = git.root.join(reference.file());
    let today_text = today(editor, &file);
    let pin_suffix = pin
        .map(|pin| format!(" @ {}", pin.short()))
        .unwrap_or_default();
    let mut shown = Shown {
        caption: format!("{}{pin_suffix}", reference.text()),
        mark: None,
        text: String::new(),
        file: file.clone(),
        today: None,
        today_text: String::new(),
        nearest: 0,
        file_gone: today_text.is_none(),
    };
    let today_lines = |shown: &mut Shown, range: Option<Range<u32>>| {
        if let (Some(range), Some(text)) = (&range, &today_text) {
            shown.today_text = lines_of(text, range);
            shown.nearest = range.start;
        }
        shown.today = range;
    };
    // the lines it names: a file's, or where the symbol is today
    let named: Option<Range<u32>> = match reference {
        Reference::Lines { lines, .. } => Some(lines.clone()),
        Reference::Symbol { .. } => symbol_lines.clone(),
    };
    let Some(named) = named else {
        shown.mark = Some(Mark::Missing(
            "not found: Codex hasn't read this symbol (open Codex on the repository)".into(),
        ));
        return shown;
    };
    // a captured snippet: its own text, found today where it still is
    if let Some(captured) = &snippet.captured {
        shown.text = captured.text.clone();
        let Some(today) = &today_text else {
            shown.mark = pin.map(|pin| Mark::Gone(pin.short().to_string()));
            return shown;
        };
        let range = find_lines(today, &captured.text, named.start);
        match range {
            Some(range) => today_lines(&mut shown, Some(range)),
            None => {
                let end = named.end.min(line_count(today));
                today_lines(&mut shown, Some(named.start.min(end)..end));
                shown.mark = pin.map(|pin| Mark::Changed(pin.short().to_string()));
            }
        }
        return shown;
    }
    let (Some(pin), Some(_)) = (pin, &git.head) else {
        // no pin, or no git: the file as it is
        match &today_text {
            Some(text) => {
                let end = named.end.min(line_count(text));
                let range = named.start.min(end)..end;
                shown.text = lines_of(text, &range);
                today_lines(&mut shown, Some(range));
            }
            None => shown.mark = Some(Mark::Missing("no such file".into())),
        }
        return shown;
    };
    let short = pin.short().to_string();
    let Some(trail) = git.trail(&pin.commit, &file) else {
        shown.mark = Some(Mark::Missing(format!("git can't read the file at {short}")));
        return shown;
    };
    // the texts from the pin to today: the trail, then the buffer
    let mut texts: Vec<Option<&str>> = trail.texts.iter().map(|text| text.as_deref()).collect();
    texts.push(today_text.as_deref());
    match reference {
        Reference::Lines { .. } => {
            let Some(at_pin) = texts[0] else {
                shown.mark = Some(Mark::Missing(format!("not in the file at {short}")));
                return shown;
            };
            shown.text = lines_of(at_pin, &named);
            let (ranges, touched) = forward(&texts, &[named]);
            finish(&mut shown, ranges, touched, &short, &today_lines);
        }
        Reference::Symbol { .. } => {
            // where it is today, back to the pin
            let (ranges, touched) = backward(&texts, std::slice::from_ref(&named));
            match (texts[0], ranges.first()) {
                (Some(at_pin), Some(_)) => {
                    let range = ranges[0].start..ranges.last().unwrap().end;
                    shown.text = lines_of(at_pin, &range);
                    today_lines(&mut shown, Some(named));
                    if touched {
                        shown.mark = Some(Mark::Changed(short));
                    }
                }
                _ => {
                    // it didn't exist at the pin: today's lines, marked
                    if let Some(text) = &today_text {
                        shown.text = lines_of(text, &named);
                    }
                    today_lines(&mut shown, Some(named));
                    shown.mark = Some(Mark::Missing(format!("not in the file at {short}")));
                }
            }
        }
    }
    shown
}

/// The marks and today's lines of a snippet mapped forward.
fn finish(
    shown: &mut Shown,
    ranges: Vec<Range<u32>>,
    touched: bool,
    short: &str,
    today_lines: &dyn Fn(&mut Shown, Option<Range<u32>>),
) {
    match (ranges.first(), ranges.last()) {
        (Some(first), Some(last)) => {
            today_lines(shown, Some(first.start..last.end));
            if touched {
                shown.mark = Some(Mark::Changed(short.to_string()));
            }
        }
        _ => {
            today_lines(shown, None);
            shown.mark = Some(Mark::Gone(short.to_string()));
        }
    }
}

/// `ranges` of the first text mapped to the last, through each pair's diff: the lines today and
/// whether any diff touched them. A missing text (the file deleted at a commit) loses them.
pub fn forward(texts: &[Option<&str>], ranges: &[Range<u32>]) -> (Vec<Range<u32>>, bool) {
    let mut ranges = normalize(ranges.to_vec());
    let mut touched = false;
    for pair in texts.windows(2) {
        let (Some(before), Some(after)) = (pair[0], pair[1]) else {
            return (Vec::new(), true);
        };
        if before == after {
            continue;
        }
        let mapped = map_forward(&ranges, &line_hunks(before, after));
        touched |= mapped.touched;
        ranges = mapped.parent;
        if ranges.is_empty() {
            break;
        }
    }
    (ranges, touched)
}

/// `ranges` of the last text mapped back to the first: the mirror of [`forward`].
pub fn backward(texts: &[Option<&str>], ranges: &[Range<u32>]) -> (Vec<Range<u32>>, bool) {
    let mut ranges = normalize(ranges.to_vec());
    let mut touched = false;
    for pair in texts.windows(2).rev() {
        let (Some(before), Some(after)) = (pair[0], pair[1]) else {
            return (Vec::new(), true);
        };
        if before == after {
            continue;
        }
        let mapped = map_back(&ranges, &line_hunks(before, after));
        touched |= mapped.touched;
        ranges = mapped.parent;
        if ranges.is_empty() {
            break;
        }
    }
    (ranges, touched)
}

/// Where `lines` (a captured snippet's text) are in `text`: at `near` if they are still there,
/// else the nearest place they are; `None` when they aren't anywhere as they were.
fn find_lines(text: &str, lines: &str, near: u32) -> Option<Range<u32>> {
    let wanted: Vec<&str> = lines.lines().collect();
    if wanted.is_empty() {
        return None;
    }
    let all: Vec<&str> = text.lines().collect();
    let n = wanted.len();
    let mut best: Option<usize> = None;
    for start in 0..all.len().saturating_sub(n - 1) {
        if all[start..start + n] == wanted[..] {
            let closer = best
                .is_none_or(|best| start.abs_diff(near as usize) < best.abs_diff(near as usize));
            if closer {
                best = Some(start);
            }
        }
    }
    best.map(|start| start as u32..(start + n) as u32)
}

/// The text a snippet keeps when the pin is set with its file uncommitted: the lines it names in
/// the buffer, and the file's language.
pub fn capture(
    editor: &Editor,
    git: &Git,
    reference: &Reference,
    symbol_lines: Option<Range<u32>>,
) -> Option<(String, String)> {
    let file = git.root.join(reference.file());
    let text = today(editor, &file)?;
    let lines = match reference {
        Reference::Lines { lines, .. } => lines.clone(),
        Reference::Symbol { .. } => symbol_lines?,
    };
    let language = language_of(editor, &file).unwrap_or_default();
    Some((language, lines_of(&text, &lines)))
}

/// The language of `file` by its name, as a code block names it.
pub fn language_of(editor: &Editor, file: &Path) -> Option<String> {
    let loader = editor.syn_loader.load();
    let language = loader.language_for_filename(file)?;
    Some(loader.language(language).config().language_id.clone())
}

/// The repository a Folio document is in: the folder that holds its `.vortex/folios`.
pub fn root_of(document: &Path) -> Option<PathBuf> {
    let mut at = document.parent();
    while let Some(dir) = at {
        if dir.file_name().is_some_and(|name| name == "folios")
            && dir
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == ".vortex")
        {
            return dir.parent()?.parent().map(Path::to_path_buf);
        }
        at = dir.parent();
    }
    None
}

/// The files (absolute) a document names, in its snippets, references and diagrams.
pub fn files_named(root: &Path, document: &doc::Doc) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = document
        .all_references()
        .map(|(_, reference)| root.join(reference.file()))
        .collect();
    for diagram in &document.diagrams {
        let (parsed, _) = vortex_codex_layout::block::parse(&diagram.text);
        for item in &parsed.items {
            let path = item.path.trim_start_matches(" > ");
            if item.path.starts_with(" > ") {
                continue;
            }
            files.push(root.join(path.split(" > ").next().unwrap_or(path)));
        }
    }
    files.sort();
    files.dedup();
    files
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    #[test]
    fn lines_map_forward_through_each_version_and_say_when_they_changed() {
        let v0 = "a\nb\nc\nd\n";
        // a line added above: the lines move, untouched
        let v1 = "z\na\nb\nc\nd\n";
        // c edited
        let v2 = "z\na\nb\nC\nd\n";
        let (ranges, touched) = forward(&[Some(v0), Some(v1)], &[1..3]);
        assert_eq!((ranges, touched), (vec![2..4], false));
        let (ranges, touched) = forward(&[Some(v0), Some(v1), Some(v2)], &[1..3]);
        assert_eq!((ranges, touched), (vec![2..4], true));
        // b and c removed: gone
        let v3 = "z\na\nd\n";
        let (ranges, _) = forward(&[Some(v0), Some(v1), Some(v3)], &[1..3]);
        assert!(ranges.is_empty());
        // the file deleted
        let (ranges, touched) = forward(&[Some(v0), None], &[1..3]);
        assert!(ranges.is_empty() && touched);
        // and back: today's 2..4 were 1..3 at the start
        let (ranges, touched) = backward(&[Some(v0), Some(v1)], &[2..4]);
        assert_eq!((ranges, touched), (vec![1..3], false));
    }

    #[test]
    fn captured_lines_are_found_where_they_moved() {
        let text = "x\ny\nfn a() {}\nfn b() {}\n";
        assert_eq!(find_lines(text, "fn a() {}\nfn b() {}\n", 0), Some(2..4));
        assert_eq!(find_lines(text, "fn c() {}\n", 0), None);
        assert_eq!(lines_of(text, &(2..3)), "fn a() {}\n");
    }

    #[test]
    fn a_documents_repository_holds_its_folios_folder() {
        assert_eq!(
            root_of(Path::new("/r/.vortex/folios/auth.md")),
            Some(PathBuf::from("/r"))
        );
        assert_eq!(
            root_of(Path::new("/r/.vortex/folios/deep/auth.md")),
            Some(PathBuf::from("/r"))
        );
        assert_eq!(root_of(Path::new("/r/docs/auth.md")), None);
    }
}
