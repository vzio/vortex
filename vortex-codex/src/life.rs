//! The life of a type, or of a field: what it has, where it is made, who keeps it, who uses it, what
//! changes it, how it ends.
//!
//! What names the thing is told by a language server ([`known`]); what each place does with it is
//! read from the syntax tree, with the `lives.scm` query of its language ([`marks`], [`place`]).
//! [`of_type`] and [`of_value`] put the two together: pure, and told again as answers come.
//!
//! What a server doesn't know is searched for by name and kept apart ([`Life::unknown`],
//! [`Line::by_name`]); nothing is told as if it were everything.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

pub use vortex_codex_layout::sections::LifePart as Part;
use vortex_codex_layout::SymbolKind;

mod known;
mod marks;
mod of_type;
mod of_value;
mod place;
#[cfg(test)]
mod tests;
mod whose;
mod written;

pub use known::{Answer, Ask, Known, Spot};
pub(crate) use marks::units;
pub use marks::File;
pub use of_type::of_type;
pub use of_value::of_value;
pub use written::files_with;

use marks::{Part as Piece, What};
use place::{Does, Use};

/// One row of a life.
#[derive(Debug, Clone)]
pub struct Line {
    pub part: Part,
    pub name: String,
    pub note: String,
    /// The place that says it.
    pub spot: Spot,
    /// What it names, where that is defined: where one goes on to.
    pub to: Option<Spot>,
    /// Found by its name only: no server confirmed it.
    pub by_name: bool,
    /// Its note says that something wasn't seen, which holds only when all was looked at.
    pub unseen: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Life {
    /// By part.
    pub lines: Vec<Line>,
    /// Places that have a name of it, and of which the server knows nothing.
    pub unknown: Vec<Spot>,
    /// No server told: all of it was found by names.
    pub by_name: bool,
    /// And its name is in too many files to look in: what is said is of those near it.
    pub is_common: bool,
}

/// How many places that a server doesn't list it is asked about.
const ASKED: usize = 40;

impl Life {
    fn push(&mut self, part: Part, name: impl Into<String>, note: impl Into<String>, spot: &Spot) {
        self.lines.push(Line {
            part,
            name: name.into(),
            note: note.into(),
            spot: spot.clone(),
            to: None,
            by_name: false,
            unseen: false,
        });
    }

    /// Where the row added last leads.
    fn leads(&mut self, to: Option<Spot>) {
        if let Some(line) = self.lines.last_mut() {
            line.to = to;
        }
    }

    fn unseen(&mut self) {
        if let Some(line) = self.lines.last_mut() {
            line.unseen = true;
        }
    }

    /// It without what it says wasn't seen: for as long as more may come.
    pub fn so_far(&self) -> Self {
        let mut life = self.clone();
        life.lines
            .retain(|line| !(line.unseen && matches!(line.part, Part::SeenToChange | Part::End)));
        for line in life.lines.iter_mut().filter(|line| line.unseen) {
            line.note.clear();
        }
        life
    }

    /// Whether something is said of `part`.
    pub fn has(&self, part: Part) -> bool {
        self.lines.iter().any(|line| line.part == part)
    }

    pub fn of(&self, part: Part) -> impl Iterator<Item = &Line> {
        self.lines.iter().filter(move |line| line.part == part)
    }

    /// Orders the rows, and lists each place in tests once.
    fn finish(mut self, known: &Known) -> Self {
        self.by_name = known.by_name;
        self.lines.sort_by_key(|line| line.part);
        let line_of = |spot: &Spot| (spot.file.path.clone(), spot.file.place(spot.at).0);
        let (mut seen, mut own) = (HashSet::new(), HashSet::new());
        self.lines.retain(|line| {
            // (a function declared in one place, and written in another)
            if matches!(line.part, Part::Used | Part::Inside) {
                return own.insert((line.name.clone(), line.note.clone()));
            }
            let once = line.part >= Part::Set;
            !once || seen.insert((line.part, line_of(&line.spot), line.note.clone()))
        });
        // (`main` of several programs)
        let mut files: HashMap<(Part, String), HashSet<PathBuf>> = HashMap::new();
        for line in &self.lines {
            let of = files.entry((line.part, line.name.clone())).or_default();
            of.insert(line.spot.file.path.clone());
        }
        for line in &mut self.lines {
            let several = files[&(line.part, line.name.clone())].len() > 1;
            let file = line.spot.file.path.file_name();
            if let Some(file) = file.filter(|_| several) {
                let file = file.to_string_lossy();
                line.note = format!("in {file}  {}", line.note).trim_end().to_string();
            }
        }
        self
    }
}

/// What the place `spot` does to the value that it names.
fn used(known: &mut Known, spot: &Spot) -> Option<Use> {
    let mut used = spot.file.used(spot.at)?;
    let method = used.method.filter(|_| used.does == Does::Changes);
    if let Some(method) = method {
        // (`insert` of a type of the repository does what that says, not what a map's does)
        if known.by_name || !known.definition(&spot.file, method).is_empty() {
            used.does = Does::Lends;
        }
    }
    Some(used)
}

/// Who does what stands at `at` (`Type.function`), and where that is defined.
fn who(known: &Known, file: &Arc<File>, at: usize) -> (String, Option<Spot>) {
    let owner = file.owner(at);
    let function = file.function(at);
    let to = function
        .map(|function| function.at)
        .or(owner.map(|(_, at)| at));
    let who = match (owner, function) {
        (Some((owner, _)), Some(function)) => {
            // (some servers and queries name a method with its type)
            let name = function.name.rsplit(['.', ':']).next().unwrap_or_default();
            format!("{}.{name}", known.called(owner, file))
        }
        (Some((owner, _)), None) => known.called(owner, file),
        (None, Some(function)) => function.name.clone(),
        (None, None) => {
            let around = file.around(at);
            let variable = around.iter().find(|mark| mark.what == What::Variable);
            if let Some(name) = variable.and_then(|mark| mark.part(Piece::Name)) {
                return (file.said(name), Some(Spot::new(file, name.start)));
            }
            let name = file.path.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        }
    };
    (who, to.map(|at| Spot::new(file, at)))
}

/// The field or the variable of a module whose name is at `at`: `Type.field`, and whether it is one.
fn value_at(known: &Known, file: &File, at: usize) -> Option<String> {
    let around = file.around(at);
    let own = |mark: &&&marks::Mark| {
        matches!(mark.what, What::Field | What::Variable)
            && (mark.has(Piece::Name, at) || mark.part(Piece::Name).is_none())
    };
    let mark = around.iter().find(own)?;
    let name = file.name_at(at);
    if mark.what == What::Variable {
        return file.function(at).is_none().then(|| name.to_string());
    }
    Some(match file.owner(at) {
        Some((owner, _)) => format!("{}.{name}", known.called(owner, file)),
        None => name.to_string(),
    })
}

/// How many things called `name` are defined where it is `written`. (0: it is in too many files.)
fn definers(written: &[Spot], name: &str) -> usize {
    let mut found: Vec<(&PathBuf, Option<usize>)> = Vec::new();
    for spot in written {
        let (file, at) = (&spot.file, spot.at);
        if file.name_at(at) != name || file.is_aside(at) || !defines(file, at) {
            continue;
        }
        let owner = file.owner(at).map(|(_, at)| at);
        // (what makes one is often called as the type)
        let of_type = owner.is_some_and(|owner| file.name_at(owner) == name);
        if of_type && !file.is_type_at(at) {
            continue;
        }
        // (a field may be declared each time that it is set)
        let one = (&file.path, owner);
        if !found.contains(&one) {
            found.push(one);
        }
    }
    found.len()
}

/// Whether the name at `at` is that of what is defined there.
fn defines(file: &File, at: usize) -> bool {
    let field = |mark: &&marks::Mark| {
        // (some languages declare a field in the function that fills it)
        let declares =
            mark.what == What::Field || mark.what == What::Variable && file.function(at).is_none();
        declares && mark.part(Piece::Name).is_some_and(|name| name.start == at)
    };
    file.definitions
        .iter()
        .any(|definition| definition.at == at)
        || file.around(at).iter().any(field)
}

/// Of the places where `names` are `written`, those that the server doesn't list among `confirmed`
/// and knows nothing of. A name that more than one thing has says nothing: silence.
fn unknown(
    known: &mut Known,
    names: &[String],
    written: Vec<Spot>,
    confirmed: &[Spot],
) -> Vec<Spot> {
    if known.by_name {
        return Vec::new();
    }
    let mut own = names.to_vec();
    own.retain(|name| definers(&written, name) == 1);
    let mut left = Vec::new();
    for spot in written {
        let (file, at) = (&spot.file, spot.at);
        // (an import says that it is meant, not what is done with it; a text or a comment, nothing)
        let silent = [What::Import, What::Comment, What::Text, What::Outside];
        let around = file.around(at);
        let silent = around.iter().any(|mark| silent.contains(&mark.what));
        let is_one = own.iter().any(|name| name == file.name_at(at));
        if is_one
            && !silent
            && !defines(file, at)
            && !file.is_aside(at)
            && !confirmed.contains(&spot)
        {
            left.push(spot);
        }
    }
    left.truncate(ASKED);
    left.retain(|spot| known.is_unknown(&spot.file, spot.at));
    left
}

fn is_type(what: SymbolKind) -> bool {
    what.has_members()
}
