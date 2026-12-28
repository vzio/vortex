//! What is known of a life so far, and what is still to be asked.
//!
//! A life is told from answers: where a server says that something is named, what a search in the
//! files finds. It is told again each time that more is known; what it missed on the way is what to
//! ask next ([`Known::missing`]), until nothing is.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::marks::File;

/// A place in a file that was read.
#[derive(Debug, Clone)]
pub struct Spot {
    pub file: Arc<File>,
    pub at: usize,
}

impl PartialEq for Spot {
    fn eq(&self, other: &Self) -> bool {
        self.at == other.at && self.file.path == other.file.path
    }
}

impl Spot {
    /// Something that is known, and in no file of the repository.
    pub fn outside() -> Self {
        let file = Arc::new(File::default());
        Self { file, at: 0 }
    }

    pub fn is_outside(&self) -> bool {
        self.file.path.as_os_str().is_empty()
    }

    pub fn new(file: &Arc<File>, at: usize) -> Self {
        let file = file.clone();
        Self { file, at }
    }
}

/// Something to find out.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ask {
    /// Where the server says that what is named at a place is named.
    References(PathBuf, usize),
    /// What the server says that the type or the method at a place is one of, or has under it.
    Kinds(PathBuf, usize),
    /// Where the server says that what is named at a place is defined.
    Definition(PathBuf, usize),
    /// Where a name is written, whole, in the code: no server is asked.
    Written(String),
    /// Where functions of these names are called, or defined: no server is asked.
    Calls(Vec<String>),
}

impl Ask {
    /// Whether it is a question to a server.
    pub fn is_of_server(&self) -> bool {
        !matches!(self, Self::Written(_) | Self::Calls(_))
    }
}

/// `None` where nobody can answer: there is no server, or it failed.
pub type Answer = Option<Vec<Spot>>;

#[derive(Default)]
pub struct Known {
    answers: HashMap<Ask, Answer>,
    missing: Vec<Ask>,
    asked: HashSet<Ask>,
    /// The names that more than one type has.
    pub twins: Arc<HashSet<Box<str>>>,
    /// No server told something, and names were taken for it.
    pub by_name: bool,
}

impl Known {
    pub fn tell(&mut self, ask: Ask, answer: Answer) {
        self.answers.insert(ask, answer);
    }

    /// What was missing since the last time, each once.
    pub fn missing(&mut self) -> Vec<Ask> {
        let mut missing = std::mem::take(&mut self.missing);
        missing.retain(|ask| self.asked.insert(ask.clone()));
        missing
    }

    /// How much was asked and is answered, and how much was asked.
    pub fn progress(&self) -> (usize, usize) {
        let asked = self.asked.len().max(self.answers.len());
        (self.answers.len(), asked)
    }

    /// The type `name` of `file`, with its module where another has the name: `v1::Connector`.
    pub(super) fn called(&self, name: &str, file: &File) -> String {
        if !self.twins.contains(name) {
            return name.to_string();
        }
        let part = |part: Option<&std::ffi::OsStr>| {
            let part = part.unwrap_or_default().to_string_lossy().into_owned();
            part
        };
        let own = file.module().map(str::to_string);
        let between = match &own {
            Some(_) => ".",
            None if file.text.contains("::") => "::",
            None => "/",
        };
        let mut module = own.unwrap_or_else(|| part(file.path.file_stem()));
        // (the file that stands for its folder)
        if ["mod", "lib", "index", "main", "__init__"].contains(&module.as_str()) {
            module = part(file.path.parent().and_then(Path::file_name));
        }
        format!("{module}{between}{name}")
    }

    /// The answer; what isn't known yet is missing from now on.
    fn answer(&mut self, ask: Ask) -> Option<&Answer> {
        if !self.answers.contains_key(&ask) {
            self.missing.push(ask);
            return None;
        }
        self.answers.get(&ask)
    }

    /// The places that name what is at `at`, without that one; `None` when no server tells, or not
    /// yet.
    pub fn references(&mut self, file: &File, at: usize) -> Option<Vec<Spot>> {
        let ask = Ask::References(file.path.clone(), at);
        let own = |spot: &Spot| spot.at == at && spot.file.path == file.path;
        let places = self.answer(ask)?.as_ref()?.iter();
        Some(places.filter(|spot| !own(spot)).cloned().collect())
    }

    pub fn kinds(&mut self, file: &File, at: usize) -> Vec<Spot> {
        let ask = Ask::Kinds(file.path.clone(), at);
        let own = |spot: &Spot| spot.at == at && spot.file.path == file.path;
        let places = self.answer(ask).and_then(Option::as_ref);
        let places = places.into_iter().flatten();
        places.filter(|spot| !own(spot)).cloned().collect()
    }

    /// Where the name at `at` is defined in the repository; empty also while it isn't known.
    pub fn definition(&mut self, file: &File, at: usize) -> Vec<Spot> {
        let ask = Ask::Definition(file.path.clone(), at);
        let places = self.answer(ask).and_then(Option::as_ref);
        let places = places.into_iter().flatten();
        places.filter(|spot| !spot.is_outside()).cloned().collect()
    }

    /// Whether the server says that it knows nothing of the name at `at`.
    pub fn is_unknown(&mut self, file: &File, at: usize) -> bool {
        let ask = Ask::Definition(file.path.clone(), at);
        let answer = self.answer(ask);
        answer.is_some_and(|places| places.as_ref().is_some_and(Vec::is_empty))
    }

    pub fn written(&mut self, name: &str) -> Vec<Spot> {
        let places = self.answer(Ask::Written(name.to_string()));
        places.and_then(Clone::clone).unwrap_or_default()
    }

    pub fn calls(&mut self, names: Vec<String>) -> Vec<Spot> {
        let places = self.answer(Ask::Calls(names));
        places.and_then(Clone::clone).unwrap_or_default()
    }

    /// Whether the server answered that it can't tell what names the thing at `at`.
    pub fn is_untold(&self, path: &Path, at: usize) -> bool {
        let ask = Ask::References(path.to_path_buf(), at);
        matches!(self.answers.get(&ask), Some(None))
    }
}
