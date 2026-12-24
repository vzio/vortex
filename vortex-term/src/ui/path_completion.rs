//! Completing a path in a prompt: the names in its directory, which is read in the background. A
//! prompt that is on screen before they are there completes again once they are
//! ([`Listings::keep`]).

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf, MAIN_SEPARATOR};
use std::rc::{Rc, Weak};

use tui::text::Span;
use vortex_core::fuzzy::fuzzy_match;
use vortex_view::Editor;

use super::prompt::Completion;
use crate::live::Pending;

/// What to complete to.
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// A file; a directory on the way to it is offered with a separator after it.
    File,
    Directory,
}

/// The directory a prompt completes in: the prompt keeps it, and it goes with the prompt.
#[derive(Default)]
pub struct Listings {
    latest: RefCell<Weak<Listing>>,
    /// Asked for since a prompt last took it.
    asked: RefCell<Option<Rc<Listing>>>,
}

impl Listings {
    /// What the completions just made were made of, for the prompt to keep.
    pub fn keep(editor: &Editor) -> Option<Rc<Listing>> {
        let listings = editor.extensions.shared_if_made::<Listings>()?;
        let asked = listings.asked.borrow_mut().take();
        asked
    }

    fn of(&self, dir: &Path, git_ignore: bool) -> Rc<Listing> {
        let latest = self.latest.borrow().upgrade();
        let same = |of: &Rc<Listing>| of.dir == dir && of.git_ignore == git_ignore;
        let listing = latest.filter(same).unwrap_or_else(|| {
            Rc::new(Listing {
                dir: dir.to_path_buf(),
                git_ignore,
                names: RefCell::default(),
                reading: Pending::default(),
                is_asked: Cell::new(false),
            })
        });
        *self.latest.borrow_mut() = Rc::downgrade(&listing);
        *self.asked.borrow_mut() = Some(listing.clone());
        listing
    }
}

/// The names in a directory, read once: for as long as a prompt completes in it.
pub struct Listing {
    dir: PathBuf,
    git_ignore: bool,
    names: RefCell<Rc<Vec<Name>>>,
    reading: Pending<Vec<Name>>,
    is_asked: Cell<bool>,
}

struct Name {
    /// From the directory; empty for the directory itself.
    name: String,
    is_dir: bool,
    is_symlink: bool,
}

impl Listing {
    /// Whether other names came since the completions were made.
    pub fn changed(&self) -> bool {
        let names = self.reading.take();
        let changed = names.is_some();
        if let Some(names) = names {
            *self.names.borrow_mut() = Rc::new(names);
        }
        changed
    }

    /// The names as they are known: only the first key waits for them, a glance.
    fn names(&self) -> Rc<Vec<Name>> {
        if !self.is_asked.replace(true) {
            let (dir, git_ignore) = (self.dir.clone(), self.git_ignore);
            if let Some(names) = self.reading.glance(move || read(&dir, git_ignore)) {
                *self.names.borrow_mut() = Rc::new(names);
            }
        }
        self.names.borrow().clone()
    }
}

fn read(dir: &Path, git_ignore: bool) -> Vec<Name> {
    let entries = ignore::WalkBuilder::new(dir)
        .hidden(false)
        .follow_links(false) // We're scanning over depth 1
        .git_ignore(git_ignore)
        .max_depth(Some(1))
        .build();
    let name = |entry: ignore::DirEntry| {
        let file_type = entry.file_type();
        let is_symlink = file_type.is_some_and(|ft| ft.is_symlink());
        let path = entry.path();
        Some(Name {
            name: path.strip_prefix(dir).unwrap_or(path).to_str()?.to_string(),
            is_dir: match file_type {
                Some(file_type) if !is_symlink => file_type.is_dir(),
                _ => path.is_dir(),
            },
            is_symlink,
        })
    };
    let mut names: Vec<Name> = entries.flatten().filter_map(name).collect();
    names.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    names
}

struct Candidate<'a> {
    path: Cow<'a, str>,
    name: &'a Name,
}

impl AsRef<str> for Candidate<'_> {
    fn as_ref(&self) -> &str {
        &self.path
    }
}

pub fn complete(editor: &Editor, input: &str, git_ignore: bool, wanted: Wanted) -> Vec<Completion> {
    // Rust's filename handling is really annoying.
    let is_tilde = input == "~";
    let path = vortex_stdx::path::expand_tilde(Path::new(input));

    let (dir, file_name) = if input.ends_with(MAIN_SEPARATOR) {
        (path, None)
    } else {
        let is_period = (input.ends_with((format!("{}.", MAIN_SEPARATOR)).as_str())
            && input.len() > 2)
            || input == ".";
        let file_name = if is_period {
            Some(String::from("."))
        } else {
            path.file_name()
                .and_then(|file| file.to_str().map(|path| path.to_owned()))
        };

        let path = if is_period {
            path
        } else {
            match path.parent() {
                Some(path) if !path.as_os_str().is_empty() => Cow::Borrowed(path),
                // Path::new("h")'s parent is Some("")...
                _ => Cow::Owned(vortex_stdx::env::current_working_dir()),
            }
        };

        (path, file_name)
    };

    let names = editor
        .extensions
        .shared::<Listings>()
        .of(&dir, git_ignore)
        .names();
    let files = names.iter().filter_map(|name| {
        let Name {
            name: text, is_dir, ..
        } = name;
        if wanted == Wanted::Directory && !is_dir {
            return None;
        }
        let mut path = if is_tilde {
            // if it's a single tilde an absolute path is displayed so that when `TAB` is pressed on
            // one of the directories the tilde will be replaced with a valid path not with a relative
            // home directory name.
            // ~ -> <TAB> -> /home/user
            // ~/ -> <TAB> -> ~/first_entry
            Cow::Owned(dir.join(text).into_os_string().into_string().ok()?)
        } else {
            Cow::Borrowed(text.as_str())
        };
        if wanted == Wanted::File && *is_dir && !path.is_empty() && !path.ends_with(MAIN_SEPARATOR)
        {
            path.to_mut().push(MAIN_SEPARATOR);
        }
        (!path.is_empty()).then_some(Candidate { path, name })
    });

    let directory_color = editor.theme.get("ui.text.directory");
    let symlink_color = editor.theme.get("ui.text.symlink");

    let styled = |file: Candidate| {
        let path = file.path.into_owned();
        if file.name.is_symlink {
            Span::styled(path, symlink_color)
        } else if file.name.is_dir {
            Span::styled(path, directory_color)
        } else {
            Span::raw(path)
        }
    };

    // if empty, return a list of dirs and files in current dir
    if let Some(file_name) = file_name {
        let range = (input.len().saturating_sub(file_name.len()))..;
        fuzzy_match(&file_name, files, true)
            .into_iter()
            .map(|(file, _)| (range.clone(), styled(file)))
            .collect()

        // TODO: complete to longest common match
    } else {
        // (the names are sorted, but not with the separators after them)
        let mut files: Vec<_> = files.map(|file| (input.len().., styled(file))).collect();
        files.sort_by(|(_, path1), (_, path2)| path1.content.cmp(&path2.content));
        files
    }
}
