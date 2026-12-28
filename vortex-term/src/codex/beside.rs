//! What stands beside the Index's list: the thing the cursor is on, as itself. Read, parsed and
//! highlighted in the background, whatever it is.
//!
//! - **One at a time, the last one asked for**: `j` held down through a thousand rows asks a
//!   thousand times; what isn't under the cursor any more when its turn comes is never read, and
//!   what is being read for it is given up.
//! - **What was there stays** until the new one is ready ([`Reader::shown`]): nothing blinks.
//! - **Bounded**: the last few things and the last few files read are kept, no more
//!   ([`THINGS`], [`read::SOURCES`]).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::mpsc;
use vortex_codex_layout::folio::Folio;
use vortex_core::syntax::{Highlight, Loader};
use vortex_core::Rope;
use vortex_view::graphics::Style;
use vortex_view::Theme;

mod read;
mod words_only;

/// How many things are kept, to go back to at once.
const THINGS: usize = 32;

/// What to read.
#[derive(Clone)]
pub enum Subject {
    /// A part of a file: a definition, or the lines around a place.
    Code(Code),
    /// A file of code: its words, how it relates to others, what it defines.
    File {
        file: Text,
        relations: Vec<Relation>,
    },
    /// A folder: its words, its parts and what they are for.
    Folder {
        path: PathBuf,
        root: PathBuf,
        /// The look at the disk that it is of.
        looks: u64,
        parts: Vec<Part>,
        /// The parts without code, by their names.
        rest: Vec<String>,
    },
    /// A Markdown text, with the first diagram of a Folio document and the lines it takes there.
    Document {
        file: Text,
        diagram: Option<Box<(Folio, std::ops::Range<usize>)>>,
        width: usize,
        theme: Arc<Theme>,
    },
    /// Any other file: its beginning when it is text, else what it is.
    Other(Text),
    /// Said by what is known already.
    Said(Vec<Line>),
    /// What stands over the repository's level: its first words, and the files it starts in.
    Band { root: PathBuf, starts: Vec<String> },
}

/// A file, with its text when the editor has it open.
#[derive(Clone)]
pub struct Text {
    pub path: PathBuf,
    /// The state of it: the same as long as nothing changed.
    pub stamp: u64,
    pub open: Option<Rope>,
}

#[derive(Clone)]
pub struct Code {
    pub file: Text,
    /// The lines the thing is on, from 0, the last one included, as its server says them.
    pub lines: (u32, u32),
    pub callable: bool,
    /// Its name's line.
    pub name: u32,
    /// The lines to mark, and to open it at.
    pub marks: Vec<u32>,
    /// What it holds, by the lines of their names: a long type is told by them.
    pub members: Vec<u32>,
    /// The lines are around a place, and no definition's.
    pub place: bool,
}

/// `used by  a, b +3`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    pub name: &'static str,
    pub others: String,
}

/// One of a folder's folders and files.
#[derive(Clone)]
pub struct Part {
    pub name: String,
    pub path: PathBuf,
    pub is_folder: bool,
}

/// How a piece of a line looks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    Plain,
    Dim,
    /// The name of a folder.
    Folder,
    Code(Vec<Highlight>),
    /// As the Markdown view or a diagram is.
    As(Style),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    pub look: Look,
}

impl Piece {
    pub fn new(text: impl Into<String>, look: Look) -> Self {
        Self {
            text: text.into(),
            look,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    /// Its number in the file, from 1: a line of code.
    pub number: Option<u32>,
    /// It is what the entry is about (a call).
    pub marked: bool,
    /// Where the lines it wraps into begin.
    pub hang: usize,
    /// Drawn: cut, never wrapped.
    pub drawn: bool,
    pub pieces: Vec<Piece>,
}

impl Line {
    pub fn said(text: impl Into<String>, look: Look) -> Self {
        Self {
            pieces: vec![Piece::new(text, look)],
            ..Self::default()
        }
    }
}

/// Something read, ready to be drawn at any width.
#[derive(Debug, Default)]
pub struct Thing {
    pub lines: Vec<Line>,
    /// The line to open it at.
    pub at: Option<usize>,
    /// The line that names it: it stays in sight.
    pub name: Option<usize>,
    /// The width of its line numbers, 0 when it has none.
    pub digits: usize,
}

/// What a thing is told apart by: what it is of, and the state of it that was read.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    pub what: String,
    pub stamp: u64,
}

struct Task {
    key: Key,
    stop: Arc<AtomicBool>,
}

impl Drop for Task {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub struct Reader {
    /// The thing wanted, and what to read for it while something else is being read.
    wanted: Option<Key>,
    next: Option<Subject>,
    running: Option<Task>,
    /// The last things read, the newest last.
    things: VecDeque<(Key, Arc<Thing>)>,
    /// The one drawn.
    shown: Option<(Key, Arc<Thing>)>,
    sources: Arc<Mutex<read::Kept>>,
    sender: mpsc::UnboundedSender<(Key, Option<Thing>)>,
    receiver: mpsc::UnboundedReceiver<(Key, Option<Thing>)>,
}

impl Default for Reader {
    fn default() -> Self {
        let (sender, receiver) = mpsc::unbounded_channel();
        Self {
            wanted: None,
            next: None,
            running: None,
            things: VecDeque::new(),
            shown: None,
            sources: Arc::default(),
            sender,
            receiver,
        }
    }
}

impl Reader {
    /// Wants the thing `key`, read from `subject` when it isn't kept.
    pub fn want(&mut self, key: Key, loader: &Arc<Loader>, subject: impl FnOnce() -> Subject) {
        self.take();
        if self.wanted.as_ref() != Some(&key) {
            self.next = None;
            let kept = self.things.iter().find(|(known, _)| *known == key);
            match kept.cloned() {
                Some(kept) => self.shown = Some(kept),
                None => match subject() {
                    // nothing to read
                    Subject::Said(lines) => {
                        let thing = Thing {
                            lines,
                            ..Thing::default()
                        };
                        self.shown = Some((key.clone(), Arc::new(thing)));
                    }
                    subject => self.next = Some(subject),
                },
            }
            // what is read for another one is given up, but for this one it goes on
            if let Some(task) = self.running.as_ref().filter(|task| task.key != key) {
                task.stop.store(true, Ordering::Relaxed);
            }
            self.wanted = Some(key);
        }
        self.start(loader);
    }

    /// [`Self::want`] for the thing wanted already.
    pub fn again(&mut self, key: &Key, loader: &Arc<Loader>) {
        self.want(key.clone(), loader, || Subject::Said(Vec::new()));
    }

    /// Takes what was read since the last frame.
    fn take(&mut self) {
        while let Ok((key, thing)) = self.receiver.try_recv() {
            self.running = None;
            let Some(thing) = thing else {
                continue;
            };
            let read = (key, Arc::new(thing));
            if self.wanted.as_ref() == Some(&read.0) {
                self.next = None;
                self.shown = Some(read.clone());
            }
            // (it stands for what was read of the same before)
            self.things.retain(|(key, _)| key.what != read.0.what);
            self.things.push_back(read);
            if self.things.len() > THINGS {
                self.things.pop_front();
            }
        }
    }

    fn start(&mut self, loader: &Arc<Loader>) {
        if self.running.is_some() {
            return;
        }
        let (Some(key), Some(subject)) = (self.wanted.clone(), self.next.take()) else {
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(Task {
            key: key.clone(),
            stop: stop.clone(),
        });
        let (loader, kept) = (loader.clone(), self.sources.clone());
        let sender = self.sender.clone();
        tokio::task::spawn_blocking(move || {
            // (a panic of a grammar takes the thing with it, not the next ones)
            let read = || read::read(subject, &loader, &kept, &stop);
            let thing = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read));
            let _ = sender.send((key, thing.unwrap_or_default()));
            vortex_event::request_redraw();
        });
    }

    /// The thing to draw: the one wanted, or the one before it until it is ready.
    pub fn shown(&self) -> Option<(&Key, &Arc<Thing>)> {
        self.shown.as_ref().map(|(key, thing)| (key, thing))
    }

    /// Whether the thing wanted is the one drawn.
    pub fn is_ready(&self) -> bool {
        self.shown.as_ref().map(|(key, _)| key) == self.wanted.as_ref()
    }
}
