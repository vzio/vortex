//! Link completion (this fork): a built-in completion source next to paths and words, in
//! Markdown buffers only, through the usual completion menu.
//!
//! - `[[` offers the notes, the Markdown files of the work tree by name, the closest to the file
//!   first (a name several files share is offered by its path in the work tree, `docs/setup`);
//! - `](` offers the files and folders of the folder the path typed so far is in, relative to the
//!   file;
//! - after `#` in either, the headings of the file linked to (of this buffer for `#` alone), as
//!   GitHub's anchors.

use std::{
    borrow::Cow,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use vortex_core::{
    completion::{CompletionItem as Item, CompletionProvider},
    Rope, Selection, Transaction,
};
use vortex_event::TaskHandle;
use vortex_view::{document::SavePoint, handlers::completion::ResponseContext, Document};

use super::{
    parse::{self, Link},
    resolve::{self, Cache, NameSource, Resolved},
};
use crate::{
    handlers::completion::{CompletionItem, CompletionItems, CompletionResponse},
    markdown_view::is_markdown,
};

/// Where in a link the cursor is: what is offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// After `[[`: a note's name, `typed` so far.
    Note { typed: String },
    /// After `](`: a path, `typed` so far.
    Path { typed: String },
    /// After the `#` of a link to `target` (empty: this file).
    Heading {
        wiki: bool,
        target: String,
        typed: String,
    },
}

impl Place {
    /// What the completion replaces: the part typed since the last `[[`, `/` or `#`.
    fn typed(&self) -> &str {
        match self {
            Place::Note { typed } | Place::Heading { typed, .. } => typed,
            Place::Path { typed } => typed.rsplit_once('/').map_or(typed, |(_, name)| name),
        }
    }
}

/// Where the cursor is in a link, from the text of its line before it; `None` outside a link.
pub fn place(line: &str) -> Option<Place> {
    // not in inline code
    if line.matches('`').count() % 2 == 1 {
        return None;
    }
    let wiki = line.rfind("[[");
    let normal = line.rfind("](");
    let (wiki, start) = match (wiki, normal) {
        (Some(w), Some(n)) if w > n => (true, w + 2),
        (Some(w), None) => (true, w + 2),
        (_, Some(n)) => (false, n + 2),
        (None, None) => return None,
    };
    let inside = &line[start..];
    let closed = if wiki {
        inside.contains("]]") || inside.contains('|')
    } else {
        inside.contains(')') || inside.contains(char::is_whitespace)
    };
    if closed {
        return None;
    }
    if let Some((target, typed)) = inside.split_once('#') {
        return Some(Place::Heading {
            wiki,
            target: target.to_string(),
            typed: typed.to_string(),
        });
    }
    Some(if wiki {
        Place::Note {
            typed: inside.to_string(),
        }
    } else {
        Place::Path {
            typed: inside.to_string(),
        }
    })
}

/// The text of the cursor's line before it.
fn line_before(text: &Rope, cursor: usize) -> String {
    let line = text.char_to_line(cursor);
    text.slice(text.line_to_char(line)..cursor).to_string()
}

/// Whether the character just typed starts a completion of links: `[[`, `](`, a `/` of a path
/// or the `#` of a link.
pub fn triggers(doc: &Document, cursor: usize) -> bool {
    if !is_markdown(doc) {
        return false;
    }
    let line = line_before(doc.text(), cursor);
    let Some(place) = place(&line) else {
        return false;
    };
    match place {
        Place::Note { typed } => typed.is_empty(),
        Place::Path { typed } => typed.is_empty() || typed.ends_with('/'),
        Place::Heading { typed, .. } => typed.is_empty(),
    }
}

/// The link completion at the cursor of `doc`, if it is Markdown and the cursor is in a link: a
/// job for a background thread (it may list the work tree's names, read a folder or a file).
pub(crate) fn completion(
    cache: Cache,
    selection: Selection,
    doc: &Document,
    handle: TaskHandle,
    savepoint: Arc<SavePoint>,
) -> Option<impl FnOnce() -> CompletionResponse> {
    if !is_markdown(doc) {
        return None;
    }
    let text = doc.text().clone();
    let cursor = selection.primary().cursor(text.slice(..));
    let place = place(&line_before(&text, cursor))?;
    let path = doc.path().map(Path::to_path_buf);
    Some(move || {
        let offers = if handle.is_canceled() {
            Vec::new()
        } else {
            offers(&cache, &place, path.as_deref(), &text)
        };
        let typed = place.typed().chars().count();
        let items = offers
            .into_iter()
            .map(|offer| {
                let transaction = Transaction::change_by_selection(&text, &selection, |range| {
                    let cursor = range.cursor(text.slice(..));
                    (
                        cursor.saturating_sub(typed),
                        cursor,
                        Some(offer.insert.as_str().into()),
                    )
                });
                CompletionItem::Other(Item {
                    transaction,
                    label: offer.label.into(),
                    kind: Cow::Borrowed(offer.kind),
                    documentation: offer.documentation,
                    provider: CompletionProvider::Link,
                })
            })
            .collect();
        CompletionResponse {
            items: CompletionItems::Other(items),
            provider: CompletionProvider::Link,
            context: ResponseContext {
                is_incomplete: false,
                priority: 1,
                savepoint,
            },
        }
    })
}

/// An item of the completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub label: String,
    pub insert: String,
    pub kind: &'static str,
    pub documentation: Option<String>,
}

/// What is offered at `place` in the buffer of `file` whose text is `text`, in order.
pub fn offers(cache: &Cache, place: &Place, file: Option<&Path>, text: &Rope) -> Vec<Offer> {
    let (dir, root) = resolve::base(file);
    match place {
        Place::Note { .. } => notes(cache, &dir, &root),
        Place::Path { typed } => paths(&dir, typed),
        Place::Heading { wiki, target, .. } => {
            let headings = if target.is_empty() {
                parse::headings(&text.to_string())
            } else {
                let Some(link) = Link::of(*wiki, target) else {
                    return Vec::new();
                };
                let names = NameSource {
                    root: &root,
                    stale_after: super::check::STALE_NAMES,
                    cache,
                };
                let path = match resolve::resolve(&link, file, &names) {
                    Resolved::File { path, .. } => path,
                    Resolved::Several { paths, .. } => paths[0].clone(),
                    Resolved::Web(_) | Resolved::Missing => return Vec::new(),
                };
                resolve::headings_of(cache, &path, &Default::default()).to_vec()
            };
            headings
                .into_iter()
                .map(|heading| Offer {
                    label: heading.slug.clone(),
                    insert: heading.slug,
                    kind: "heading",
                    documentation: Some(heading.text),
                })
                .collect()
        }
    }
}

/// The notes of the work tree `root`, the closest to `dir` first.
fn notes(cache: &Cache, dir: &Path, root: &Path) -> Vec<Offer> {
    let names = resolve::names(cache, root, super::check::STALE_NAMES);
    let mut files: Vec<PathBuf> = names.markdown().map(Path::to_path_buf).collect();
    resolve::closest_first(&mut files, dir);
    let stem = |path: &Path| {
        path.file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let mut shared: HashMap<String, usize> = HashMap::new();
    for file in &files {
        *shared.entry(stem(file).to_lowercase()).or_default() += 1;
    }
    files
        .iter()
        .map(|file| {
            let name = stem(file);
            let relative = file.strip_prefix(root).unwrap_or(file);
            let label = if shared[&name.to_lowercase()] > 1 {
                relative.with_extension("").to_string_lossy().into_owned()
            } else {
                name
            };
            Offer {
                insert: label.clone(),
                label,
                kind: "note",
                documentation: Some(relative.display().to_string()),
            }
        })
        .collect()
}

/// The files and folders of the folder of the path `typed` (relative to `dir`), folders first.
fn paths(dir: &Path, typed: &str) -> Vec<Offer> {
    let folder = match typed.rsplit_once('/') {
        Some(("", _)) => PathBuf::from("/"),
        Some((folder, _)) => dir.join(folder),
        None => dir.to_path_buf(),
    };
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return Vec::new();
    };
    let mut offers: Vec<(bool, Offer)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name.starts_with('.') {
                return None;
            }
            let is_dir = entry.file_type().ok()?.is_dir();
            let insert = if is_dir { format!("{name}/") } else { name };
            Some((
                !is_dir,
                Offer {
                    label: insert.clone(),
                    insert,
                    kind: if is_dir { "folder" } else { "file" },
                    documentation: None,
                },
            ))
        })
        .collect();
    offers.sort_by(|a, b| (a.0, &a.1.label).cmp(&(b.0, &b.1.label)));
    offers.into_iter().map(|(_, offer)| offer).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_in_a_link() {
        assert_eq!(place("See [["), Some(Place::Note { typed: "".into() }));
        assert_eq!(
            place("See [[set"),
            Some(Place::Note {
                typed: "set".into()
            })
        );
        assert_eq!(place("See [[set]] and"), None);
        assert_eq!(place("See [[set|al"), None);
        assert_eq!(
            place("See [[setup#ins"),
            Some(Place::Heading {
                wiki: true,
                target: "setup".into(),
                typed: "ins".into()
            })
        );
        assert_eq!(place("[a]("), Some(Place::Path { typed: "".into() }));
        assert_eq!(
            place("[a](docs/se"),
            Some(Place::Path {
                typed: "docs/se".into()
            })
        );
        assert_eq!(
            place("[a](#"),
            Some(Place::Heading {
                wiki: false,
                target: "".into(),
                typed: "".into()
            })
        );
        assert_eq!(place("[a](b.md) and"), None);
        assert_eq!(place("`[[code"), None);
        assert_eq!(place("plain text"), None);
        // the latest link counts
        assert_eq!(
            place("[a](b.md) [[n"),
            Some(Place::Note { typed: "n".into() })
        );
    }

    #[test]
    fn the_part_replaced() {
        assert_eq!(
            Place::Path {
                typed: "docs/se".into()
            }
            .typed(),
            "se"
        );
        assert_eq!(Place::Note { typed: "se".into() }.typed(), "se");
    }

    #[test]
    fn offers_notes_paths_and_headings() {
        let dir = tempfile::tempdir().unwrap();
        let root = vortex_stdx::path::canonicalize(dir.path());
        std::fs::create_dir(root.join(".git")).unwrap();
        for (file, text) in [
            ("notes/today.md", "# Today\n"),
            ("notes/setup.md", "# Setup\n\n## Install steps\n"),
            ("archive/setup.md", "# Old setup\n"),
            ("notes/zeta.md", ""),
            ("notes/image.png", ""),
        ] {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let from = root.join("notes/today.md");
        let text = Rope::from("# Here\n\n## There\n");
        let labels = |place: Place| -> Vec<String> {
            offers(&Cache::default(), &place, Some(&from), &text)
                .into_iter()
                .map(|offer| offer.label)
                .collect()
        };
        // closest first; a shared name by its path
        assert_eq!(
            labels(Place::Note { typed: "".into() }),
            ["notes/setup", "today", "zeta", "archive/setup"]
        );
        assert_eq!(
            labels(Place::Path { typed: "".into() }),
            ["image.png", "setup.md", "today.md", "zeta.md"]
        );
        assert_eq!(
            labels(Place::Path {
                typed: "../".into()
            }),
            ["archive/", "notes/"]
        );
        assert_eq!(
            labels(Place::Heading {
                wiki: false,
                target: "setup.md".into(),
                typed: "".into()
            }),
            ["setup", "install-steps"]
        );
        assert_eq!(
            labels(Place::Heading {
                wiki: true,
                target: "today".into(),
                typed: "".into()
            }),
            ["today"]
        );
        assert_eq!(
            labels(Place::Heading {
                wiki: false,
                target: "".into(),
                typed: "".into()
            }),
            ["here", "there"]
        );
    }
}
