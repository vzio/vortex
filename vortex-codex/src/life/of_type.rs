//! The life of a type: what it has, where it is made, who keeps it, who uses it, what was seen to
//! change it, how it ends.

use std::collections::HashSet;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use vortex_codex_layout::SymbolKind;

use super::marks::{is_word, Definition, File, Mark, Part as Piece, What};
use super::of_value::is_only_text;
use super::place::{Does, Role};
use super::whose::{is_shared, whose, Whose};
use super::{definers, is_type, unknown, used, value_at, who, Known, Life, Part, Spot};

/// The most fields, methods, makers and keepers that a server is asked about.
const FIELDS: usize = 120;
const METHODS: usize = 250;
/// Said of a function that makes one.
const UNCALLED: &str = "no call of it seen";
const MAKERS: usize = 40;
/// Where one function is declared, or written.
type Places = Vec<(Arc<File>, Definition)>;
const KEEPERS: usize = 60;
/// How many keepers of keepers are followed, one from the other.
const ABOVE: usize = 4;
/// How many variables a value is followed through.
const STEPS: usize = 3;

/// A type being told of.
struct Teller<'a> {
    file: &'a Arc<File>,
    /// Where its name is, where it is declared.
    at: usize,
    name: String,
    known: &'a mut Known,
    life: Life,
    /// The places where its name stands at the head of what is its own: its declaration, and where
    /// its methods stand.
    heads: HashSet<(PathBuf, usize)>,
    /// The files that name it.
    files: Vec<Arc<File>>,
    /// The functions that make one and give it back.
    makers: Vec<Spot>,
    /// The fields and variables that keep one.
    keepers: Vec<Spot>,
    /// What implements it, as the server tells it, when it is an interface.
    implementations: Vec<Spot>,
    /// The places that a server listed.
    listed: Vec<Spot>,
    /// Where one is given to a function that is of no file here.
    outside: Vec<Spot>,
}

/// The life of the type whose name is at `at`. To be told again while `known` misses something.
pub fn of_type(file: &Arc<File>, at: usize, known: &mut Known) -> Life {
    let mut teller = Teller {
        file,
        at,
        name: file.name_at(at).to_string(),
        known,
        life: Life::default(),
        heads: HashSet::from([(file.path.clone(), at)]),
        files: vec![file.clone()],
        makers: Vec::new(),
        keepers: Vec::new(),
        implementations: Vec::new(),
        listed: Vec::new(),
        outside: Vec::new(),
    };
    teller.tell();
    let Teller { life, known, .. } = teller;
    life.finish(known)
}

impl Teller<'_> {
    fn tell(&mut self) {
        let fields = self.fields();
        for (name, note, at) in &fields {
            let spot = Spot::new(self.file, *at);
            self.life.push(Part::Has, name, note, &spot);
            self.life.leads(Some(spot));
        }
        let written = self.known.written(&self.name.clone());
        let places = self.places(&written);
        self.listed.extend(places.iter().cloned());
        for spot in &places {
            if !self.files.iter().any(|file| file.path == spot.file.path) {
                self.files.push(spot.file.clone());
            }
            let roles = spot.file.roles(spot.at);
            if roles.iter().any(|role| matches!(role, Role::Own(_))) {
                self.heads.insert((spot.file.path.clone(), spot.at));
            }
        }
        let mut births: Vec<(Spot, Range<usize>)> = Vec::new();
        let is_interface = |it: &Definition| it.what == SymbolKind::Interface;
        if self.declaration().is_some_and(is_interface) {
            self.implementations = self.known.kinds(self.file, self.at);
        }
        for spot in &places {
            self.place(spot, &mut births);
        }
        // what it is one of, as a server tells it: who keeps that may keep this
        if !self.declaration().is_some_and(is_interface) {
            for what in self.known.kinds(self.file, self.at) {
                if what
                    .file
                    .definitions
                    .iter()
                    .any(|it| it.at == what.at && is_type(it.what))
                {
                    self.kept_as_one(&what);
                }
            }
        }
        self.births_of_its_own(&mut births);
        self.made(births);
        let name = [self.name.clone()];
        let left = unknown(self.known, &name, written, &self.listed);
        self.without_a_server(left);
        self.methods();
        self.changed(&fields);
        self.put();
        // (nothing seen that keeps it: at least where it goes)
        if !self.life.has(Part::Kept) && !self.known.by_name {
            for spot in std::mem::take(&mut self.outside) {
                self.goes_to(&spot, None);
            }
        }
        self.end();
    }

    /// Where the type is named, as the server says, or, where none does, by its name.
    fn places(&mut self, written: &[Spot]) -> Vec<Spot> {
        if let Some(places) = self.known.references(self.file, self.at) {
            return places;
        }
        if !self.known.is_untold(&self.file.path, self.at) {
            return Vec::new();
        }
        self.known.by_name = true;
        // (it is written at least where it is declared)
        self.life.is_common = written.is_empty();
        let mut near = Vec::new();
        if self.life.is_common {
            let own = self.file.written(&self.name);
            near.extend(own.map(|at| Spot::new(self.file, at)));
        }
        let several = definers(written, &self.name) > 1;
        let folder = |file: &File| file.path.parent().map(PathBuf::from);
        let own = folder(self.file);
        let is_own = |spot: &&Spot| {
            let declares = spot.file.path == self.file.path && spot.at == self.at;
            !declares
                && !is_only_text(&spot.file, spot.at)
                && (!several || folder(&spot.file) == own)
        };
        let written = written.iter().chain(&near);
        written.filter(is_own).cloned().collect()
    }

    fn declaration(&self) -> Option<&Definition> {
        let mut definitions = self.file.definitions.iter();
        definitions.find(|definition| definition.at == self.at)
    }

    /// The fields that its declaration gives it: the name, the type as written, the place.
    fn fields(&self) -> Vec<(String, String, usize)> {
        let Some(declaration) = self.declaration() else {
            return Vec::new();
        };
        let mut fields: Vec<(String, String, usize)> = Vec::new();
        for mark in self.file.marks_in(What::Field, &declaration.span) {
            let typed = mark.part(Piece::Type);
            let at = mark.part(Piece::Name).map(|name| name.start);
            let at = at.or_else(|| self.file.head(typed?));
            let Some(at) = at.filter(|&at| self.file.owner(at).is_some_and(|it| it.1 == self.at))
            else {
                continue;
            };
            let name = self.file.name_at(at).to_string();
            // (one that holds a function of its own is a method)
            let mut definitions = self.file.definitions.iter();
            let is_method = definitions.any(|it| it.at == at && it.callable);
            if is_method || fields.iter().any(|(known, ..)| *known == name) {
                continue;
            }
            let note = typed.or(mark.part(Piece::Value));
            let note = note.map(|span| self.file.said(span)).unwrap_or_default();
            fields.push((name, note, at));
        }
        fields
    }

    /// Whether what stands at `at` is among what is the type's own.
    fn is_own(&self, file: &File, at: usize) -> bool {
        let owner = file.owner(at);
        owner.is_some_and(|(_, at)| self.heads.contains(&(file.path.clone(), at)))
    }

    /// Whether `function` gives one back.
    fn gives(&self, file: &File, function: &Definition) -> bool {
        let head = file.function(function.at) == Some(function);
        let own = self.is_own(file, function.at);
        let given = file.marks_in(What::Result, &function.span).next();
        let itself = file.marks_in(What::GivesSelf, &function.span).next();
        // (that of a function in it isn't its own)
        let of_it = |mark: &&Mark| file.function(mark.span.start) == Some(function);
        let named = given
            .filter(of_it)
            .and_then(|mark| mark.part(Piece::Type))
            .is_some_and(|span| {
                let said = file.said(span);
                said.split(|c| !is_word(c)).any(|word| word == self.name)
            });
        head && (named || own && itself.is_some_and(|mark| of_it(&mark)))
    }

    /// One place that names the type.
    fn place(&mut self, spot: &Spot, births: &mut Vec<(Spot, Range<usize>)>) {
        let (file, at) = (&spot.file, spot.at);
        let (name, to) = who(self.known, file, at);
        let roles = file.roles(at);
        if roles.is_empty() {
            return;
        }
        if file.is_aside(at) {
            self.life.push(Part::Tests, name, file.line_at(at), spot);
            self.life.leads(to);
            return;
        }
        for role in roles {
            match role {
                Role::Made | Role::Through(_) => {
                    let what = [What::Make, What::Through];
                    let around = file.around(at);
                    let mark = around.iter().find(|mark| what.contains(&mark.what));
                    births.extend(mark.map(|mark| (spot.clone(), mark.span.clone())));
                }
                Role::Kept(field, text) => self.keeps(&Spot::new(file, field), &text, None),
                Role::Always(field, text) => {
                    let note = match text.is_empty() || text == self.name {
                        true => "as long as the program".to_string(),
                        false => format!("{text}, as long as the program"),
                    };
                    let spot = Spot::new(file, field);
                    let name = file.name_at(field);
                    self.life.push(Part::Kept, name, note, &spot);
                    self.life.leads(Some(spot.clone()));
                    self.keepers.push(spot);
                }
                Role::Own(Some(what)) => self.kept_as(&Spot::new(file, what)),
                Role::Own(None) => {}
                Role::Kind(of) if self.is_own(file, of) => {}
                // (an interface has a section of what implements it, where a server tells)
                Role::Kind(of) if self.implementations.contains(&Spot::new(file, of)) => {}
                Role::Kind(of) => {
                    let (name, _) = who(self.known, file, of);
                    self.life.push(Part::Named, name, "is one of it", spot);
                    self.life.leads(Some(Spot::new(file, of)));
                }
                Role::Taken(text) => {
                    let own = self.is_own(file, at);
                    if own {
                        continue;
                    }
                    if self.kept_in_general(spot) {
                        continue;
                    }
                    let name = format!("handed to {name}");
                    let twice = |line: &super::Line| line.name == name;
                    if !self.life.of(Part::Used).any(twice) {
                        self.life.push(Part::Used, name, text, spot);
                        self.life.leads(to.clone());
                    }
                }
                // (its own functions are told of below)
                Role::Given if self.is_own(file, at) => {}
                Role::Given | Role::Named => {
                    if self.kept_in_general(spot) {
                        continue;
                    }
                    let note = match role {
                        Role::Given => "gives one back".to_string(),
                        _ => file.line_at(at),
                    };
                    self.life.push(Part::Named, name.clone(), note, spot);
                    self.life.leads(to.clone());
                }
            }
        }
    }

    /// The field at `spot` keeps one, written `text`; `what` is the interface it is kept as.
    fn keeps(&mut self, spot: &Spot, text: &str, what: Option<&str>) {
        let field = spot.file.name_at(spot.at);
        let owner_at = spot.file.owner(spot.at).map(|(_, at)| at);
        let twice = |line: &super::Line| {
            // (a field may be declared again where it is filled)
            let of = &line.spot;
            let file = of.file.path == spot.file.path && of.file.name_at(of.at) == field;
            file && of.file.owner(of.at).map(|(_, at)| at) == owner_at
        };
        if self.life.of(Part::Kept).any(twice) {
            return;
        }
        let owner = spot.file.owner(spot.at);
        let owner = owner.map(|(name, at)| {
            (
                self.known.called(name, &spot.file),
                Spot::new(&spot.file, at),
            )
        });
        let name = value_at(self.known, &spot.file, spot.at)
            .unwrap_or_else(|| who(self.known, &spot.file, spot.at).0);
        let mut notes = Vec::new();
        match what {
            Some(what) => notes.push(format!("as {what}, if it is one: {text}")),
            None if text.is_empty() || text == self.name => {}
            None => notes.push(text.to_string()),
        }
        if let (Some((name, at)), None) = (&owner, what) {
            let above = self.above(name, at);
            if !above.is_empty() {
                notes.push(above);
            }
        }
        self.life.push(Part::Kept, name, notes.join("  "), spot);
        self.life.leads(owner.map(|(_, at)| at));
        if what.is_none() {
            self.keepers.push(spot.clone());
        }
    }

    /// Who keeps the keeper `name`, and who keeps that one: `← A ← B`.
    fn above(&mut self, name: &str, keeper: &Spot) -> String {
        let own = Spot::new(self.file, self.at);
        if *keeper == own {
            return "← itself".to_string();
        }
        let mut seen = vec![own, keeper.clone()];
        let mut names = vec![self.name.clone(), name.to_string()];
        let mut said = String::new();
        let mut next = keeper.clone();
        for _ in 0..ABOVE {
            let Some(places) = self.known.references(&next.file, next.at) else {
                break;
            };
            let mut keep: Vec<(String, Option<Spot>)> = Vec::new();
            for spot in places.iter().filter(|spot| !spot.file.is_aside(spot.at)) {
                for role in spot.file.roles(spot.at) {
                    let (field, always) = match role {
                        Role::Kept(field, _) => (field, false),
                        Role::Always(field, _) => (field, true),
                        _ => continue,
                    };
                    let owner = spot.file.owner(field).filter(|_| !always);
                    let one = match owner {
                        Some((owner, at)) => {
                            let of = Spot::new(&spot.file, at);
                            (self.known.called(owner, &spot.file), Some(of))
                        }
                        None => (spot.file.name_at(field).to_string(), None),
                    };
                    if !keep.contains(&one) {
                        keep.push(one);
                    }
                }
            }
            // a ring: it is kept by what it keeps
            let ring = |spot: &Option<Spot>| {
                let of = spot.as_ref()?;
                seen.iter().position(|seen| seen == of)
            };
            match keep.as_slice() {
                [] => break,
                [(name, spot)] => {
                    if let Some(at) = ring(spot) {
                        said += &format!(" ← {}, a ring", names[at]);
                        break;
                    }
                    said += &format!(" ← {name}");
                    let Some(spot) = spot.clone() else {
                        break;
                    };
                    seen.push(spot.clone());
                    names.push(name.clone());
                    next = spot;
                }
                several => {
                    let names: Vec<&str> = several.iter().map(|(name, _)| name.as_str()).collect();
                    said += &format!(" ← {}", names[..names.len().min(3)].join(", "));
                    if names.len() > 3 {
                        said += &format!(" +{}", names.len() - 3);
                    }
                    break;
                }
            }
        }
        said.trim_start().to_string()
    }

    /// The fields that keep what the type is one of: an interface, a trait, named at `spot`.
    fn kept_as(&mut self, spot: &Spot) {
        let defined = self.known.definition(&spot.file, spot.at);
        let Some(what) = defined.into_iter().next() else {
            return;
        };
        self.kept_as_one(&what);
    }

    fn kept_as_one(&mut self, what: &Spot) {
        if *what == Spot::new(self.file, self.at) {
            return;
        }
        let places = self.known.references(&what.file, what.at);
        let name = what.file.name_at(what.at).to_string();
        for spot in places.unwrap_or_default() {
            if spot.file.is_aside(spot.at) {
                continue;
            }
            for role in spot.file.roles(spot.at) {
                if let Role::Kept(field, text) = role {
                    self.keeps(&Spot::new(&spot.file, field), &text, Some(&name));
                }
            }
        }
    }

    /// `Service<Type>`: whether the type is given to a general one that has a field for it.
    fn kept_in_general(&mut self, spot: &Spot) -> bool {
        let file = &spot.file;
        let Some((head, index, text)) = general(file, spot.at) else {
            return false;
        };
        let defined = self.known.definition(file, head);
        let Some(of) = defined.into_iter().next() else {
            return false;
        };
        let Some(field) = field_for(&of, index) else {
            return false;
        };
        let twice = |line: &super::Line| line.spot == field;
        if !self.life.of(Part::Kept).any(twice) {
            let name = value_at(self.known, &field.file, field.at).unwrap_or_default();
            let name_of = self.known.called(of.file.name_at(of.at), &of.file);
            let above = self.above(&name_of, &of);
            let note = format!("as {text}  {above}");
            self.life.push(Part::Kept, name, note.trim_end(), &field);
            self.life.leads(Some(of));
        }
        true
    }

    /// Where its own methods make one, in the language's words for that.
    fn births_of_its_own(&self, births: &mut Vec<(Spot, Range<usize>)>) {
        for file in &self.files {
            let all = 0..file.text.len();
            for mark in file.marks_in(What::MakeSelf, &all) {
                let at = mark.span.start;
                let twice = births.iter().any(|(_, span)| *span == mark.span);
                if !twice && self.is_own(file, at) && !file.is_aside(at) {
                    births.push((Spot::new(file, at), mark.span.clone()));
                }
            }
        }
    }

    fn maker(&mut self, file: &Arc<File>, function: &Definition) {
        let spot = Spot::new(file, function.at);
        if !self.makers.contains(&spot) {
            self.makers.push(spot);
        }
    }

    fn is_maker(&self, file: &File, function: Option<&Definition>) -> bool {
        let is = |maker: &Spot| {
            maker.file.path == file.path && function.is_some_and(|it| it.at == maker.at)
        };
        self.makers.iter().any(is)
    }

    /// Where one is made: what a function makes and gives back is made by who calls it.
    fn made(&mut self, births: Vec<(Spot, Range<usize>)>) {
        let is_interface = |it: &Definition| it.what == SymbolKind::Interface;
        let is_interface = self.declaration().is_some_and(is_interface);
        for (spot, span) in births {
            let file = &spot.file;
            let name = file.name_at(spot.at);
            if is_interface && span.end == spot.at + name.len() {
                // (`var it Interface`: a variable of its type holds one of another, or none)
                continue;
            }
            let through = file.roles(spot.at).into_iter().find_map(|role| match role {
                Role::Through(name) => Some(name),
                _ => None,
            });
            // (without a server, who calls a function of a common name isn't known, but this is one)
            if let Some(name) = through.as_ref().filter(|_| !self.known.by_name) {
                // one of its own functions: told below by who calls it, if it is a maker
                if let Some((of, function)) = self.own_function(name) {
                    if self.gives(&of, &function) {
                        self.maker(&of, &function);
                    }
                    continue;
                }
            }
            match file.function(spot.at) {
                Some(function) if self.gives(file, function) || returned(file, &span) => {
                    let function = function.clone();
                    self.maker(file, &function);
                }
                _ => {
                    let by = through.map(|name| format!("by {name}"));
                    self.born(&spot, by.unwrap_or_default());
                    self.handed(file, span);
                }
            }
        }
        let mut called = 0;
        let mut next = 0;
        while next < self.makers.len().min(MAKERS) {
            let maker = self.makers[next].clone();
            next += 1;
            let Some(places) = self.known.references(&maker.file, maker.at) else {
                continue;
            };
            let by = maker.file.name_at(maker.at).to_string();
            let (before, mut only_read, mut tested) = (called, false, false);
            for spot in places {
                let file = &spot.file;
                if file.used(spot.at).is_none() || self.declares(&spot) {
                    continue;
                }
                if file.is_aside(spot.at) {
                    tested = true;
                    let (name, to) = who(self.known, file, spot.at);
                    self.life
                        .push(Part::Tests, name, file.line_at(spot.at), &spot);
                    self.life.leads(to);
                    continue;
                }
                called += 1;
                if call_of(file, spot.at).is_none() {
                    only_read = true;
                    called -= 1;
                    continue;
                }
                let function = file.function(spot.at);
                if function.is_some_and(|it| it.at == maker.at && file.path == maker.file.path) {
                    continue;
                }
                match function.filter(|function| self.gives(file, function)) {
                    Some(function) => {
                        let function = function.clone();
                        self.maker(file, &function);
                    }
                    None => {
                        self.born(&spot, format!("by {by}"));
                        if let Some(span) = call_of(file, spot.at) {
                            self.handed(file, span);
                        }
                    }
                }
            }
            if only_read && called == before {
                // a value to the eye (`it.request`): who reads it doesn't ask for a new one
                self.born(&maker, String::new());
            } else if called == before && !tested && !self.known.by_name {
                let (name, to) = who(self.known, &maker.file, maker.at);
                self.life.push(Part::Made, name, UNCALLED, &maker);
                self.life.unseen();
                self.life.leads(to);
            }
        }
        if called == 0 && !self.life.has(Part::Made) {
            for maker in self.makers.clone().iter().take(MAKERS) {
                let (name, to) = who(self.known, &maker.file, maker.at);
                self.life.push(Part::Made, name, UNCALLED, maker);
                self.life.unseen();
                self.life.leads(to);
            }
        }
    }

    /// Whether a definition of something has its name at `spot`.
    fn declares(&self, spot: &Spot) -> bool {
        let mut definitions = spot.file.definitions.iter();
        definitions.any(|definition| definition.at == spot.at)
    }

    fn born(&mut self, spot: &Spot, note: String) {
        let (name, to) = who(self.known, &spot.file, spot.at);
        self.life.push(Part::Made, name, note, spot);
        self.life.leads(to);
    }

    /// One of its own functions, by name.
    fn own_function(&self, name: &str) -> Option<(Arc<File>, Definition)> {
        let own = self.own_functions();
        let mut own = own.into_iter();
        own.find(|(_, function)| simple(&function.name) == name)
    }

    fn own_functions(&self) -> Vec<(Arc<File>, Definition)> {
        let mut own = Vec::new();
        for file in &self.files {
            let functions = file.definitions.iter().filter(|it| it.callable);
            for function in functions {
                let within = function.within.map(|within| &file.definitions[within]);
                let nested = within.is_some_and(|within| within.callable);
                if !nested && self.is_own(file, function.at) && !file.is_aside(function.at) {
                    own.push((file.clone(), function.clone()));
                }
            }
        }
        own
    }

    /// What was just made at `span` is given to a function that takes anything: who keeps it then
    /// isn't written where the type is named. It is followed through the function's own variables.
    fn handed(&mut self, file: &Arc<File>, span: Range<usize>) {
        let mut span = span;
        for _ in 0..STEPS {
            let mut around = file.around(span.start);
            // (what a function in it does with it is another matter)
            let closure = around.iter().position(|mark| mark.what == What::Closure);
            around.truncate(closure.unwrap_or(around.len()));
            for mark in &around {
                let arguments = mark.has(Piece::Arguments, span.start);
                let called = mark.part(Piece::Function).filter(|_| arguments);
                let Some(called) = called.filter(|_| mark.what == What::Call) else {
                    continue;
                };
                let Some(at) = last_name(file, called) else {
                    continue;
                };
                let defined = self.known.definition(file, at);
                let Some(function) = defined.into_iter().next() else {
                    // `Arc::new(it)`: of no file here; `serve(it);` is where it goes
                    let same =
                        |other: &Mark| other.what == What::Statement && other.span == mark.span;
                    if around.iter().any(|other| same(other)) {
                        self.outside.push(Spot::new(file, at));
                        return;
                    }
                    continue;
                };
                self.handed_to(&Spot::new(file, at), function);
                return;
            }
            // `let it = …`: where that is named next
            let bound = around
                .iter()
                .find(|mark| mark.what == What::Let && mark.has(Piece::Value, span.start));
            let Some(to) = bound.and_then(|mark| mark.part(Piece::To)) else {
                return;
            };
            let name = file.said(to);
            let name = name.rsplit(' ').next().unwrap_or_default().to_string();
            let within = file
                .function(span.start)
                .map(|function| function.span.clone());
            let within = within.unwrap_or(0..file.text.len());
            let end = to.end;
            let mut given = file
                .written(&name)
                .filter(|&at| at > end && within.contains(&at));
            let Some(next) = given.find(|&at| {
                let used = file.used(at);
                used.is_some_and(|used| used.given.is_some() && used.called.is_none())
            }) else {
                return;
            };
            span = next..next + name.len();
        }
    }

    fn handed_to(&mut self, spot: &Spot, function: Spot) {
        let of = &function.file;
        let Some(definition) = of.function(function.at).filter(|it| it.at == function.at) else {
            return;
        };
        // one that names the type says itself what it does with it; one that makes a type of its
        // own keeps it there
        let names_it = |at: usize| definition.span.contains(&at);
        if of.written(&self.name).any(names_it) || self.is_own(of, function.at) {
            return;
        }
        self.goes_to(spot, Some(&function));
    }

    /// One is given to what is called at `spot`: the `function`, if it is one of the repository.
    fn goes_to(&mut self, spot: &Spot, function: Option<&Spot>) {
        let name = format!("handed to {}", spot.file.name_at(spot.at));
        if !self.life.of(Part::Kept).any(|line| line.name == name) {
            let (from, _) = who(self.known, &spot.file, spot.at);
            let note = format!("in {from}");
            self.life.push(Part::Kept, name, note, spot);
            self.life.leads(function.cloned());
        }
    }

    /// What names the type in code that the server doesn't know: left out of this build, say.
    fn without_a_server(&mut self, left: Vec<Spot>) {
        for spot in left {
            let file = &spot.file;
            let mut told = false;
            for role in file.roles(spot.at) {
                let (part, name, note, to) = match role {
                    Role::Kept(field, text) => {
                        let owner = file.owner(field).map(|(_, at)| Spot::new(file, at));
                        let name = value_at(self.known, file, field).unwrap_or_default();
                        (Part::Kept, name, text, owner)
                    }
                    Role::Made | Role::Through(_) => {
                        let (name, to) = who(self.known, file, spot.at);
                        (Part::Made, name, String::new(), to)
                    }
                    _ => continue,
                };
                self.life.push(part, name, note, &spot);
                self.life.leads(to);
                if let Some(line) = self.life.lines.last_mut() {
                    line.by_name = true;
                }
                told = true;
            }
            if !told {
                self.life.unknown.push(spot);
            }
        }
    }

    /// Its own functions, and who calls them.
    fn methods(&mut self) {
        let mut own = self.own_functions();
        own.retain(|(file, function)| {
            let ends = file.around(function.at);
            let ends = ends
                .iter()
                .any(|mark| matches!(mark.what, What::End | What::Constructor));
            !ends
        });
        // (one with several signatures, or declared in one place and written in another, is one)
        let mut one: Vec<(String, Places)> = Vec::new();
        for (file, function) in own {
            let name = simple(&function.name).to_string();
            match one.iter_mut().find(|(known, _)| *known == name) {
                Some((_, places)) => places.push((file, function)),
                None => one.push((name, vec![(file, function)])),
            }
        }
        let more = one.split_off(one.len().min(METHODS));
        let mut names = Vec::new();
        let mut listed = Vec::new();
        for (name, declared) in &one {
            let own: Vec<Spot> = declared
                .iter()
                .map(|(file, function)| Spot::new(file, function.at))
                .collect();
            names.push(name.clone());
            let mut places: Vec<Spot> = Vec::new();
            for spot in &own {
                for place in super::of_value::places(&spot.file, spot.at, name, self.known) {
                    if !places.contains(&place) {
                        places.push(place);
                    }
                }
            }
            // (a server may list what is called through an interface: that may be this one)
            let is_shared = is_shared(&own, self.known)
                || !places.is_empty()
                    && own.iter().any(|spot| {
                        let kinds = self.known.kinds(&spot.file, spot.at);
                        !kinds.is_empty()
                    });
            let mut through: Vec<String> = Vec::new();
            let (spot, is_maker) = (own[0].clone(), {
                let mut declared = declared.iter();
                declared.any(|(file, function)| self.is_maker(file, Some(function)))
            });
            let mut users: Vec<String> = Vec::new();
            let (mut inside, mut tested, mut maybe) = (false, false, 0);
            for place in &places {
                let of = &place.file;
                if self.declares(place) || of.used(place.at).is_none() {
                    continue;
                }
                if of.is_aside(place.at) {
                    tested = true;
                    continue;
                }
                if self.is_own(of, place.at) {
                    inside = true;
                    continue;
                }
                if is_shared {
                    match whose(self.known, &own, place) {
                        Whose::Own => {}
                        Whose::Another => continue,
                        // (`this.match = it.match` calls nothing)
                        Whose::Through(_) if !of.is_called(place.at) => continue,
                        Whose::Through(what) => {
                            maybe += 1;
                            if !through.contains(&what) {
                                through.push(what);
                            }
                            continue;
                        }
                    }
                }
                let user = match of.owner(place.at) {
                    Some((owner, _)) => self.known.called(owner, of),
                    None => who(self.known, of, place.at).0,
                };
                if !users.contains(&user) {
                    users.push(user);
                }
            }
            listed.extend(places);
            if maybe > 0 {
                let calls = if maybe == 1 { "call" } else { "calls" };
                let of = match through.is_empty() {
                    true => "an interface".to_string(),
                    false => through.join(", "),
                };
                users.push(format!("maybe {maybe} {calls} through {of}"));
            }
            let note = match users.is_empty() {
                // (who calls it is told where one is made)
                _ if is_maker => "makes one".to_string(),
                false => format!("by {}", users.join(", ")),
                true if inside => "by itself".to_string(),
                true if tested => "by tests, no other call seen".to_string(),
                true => "no call seen".to_string(),
            };
            let outside = !users.is_empty() || is_maker;
            let part = if outside { Part::Used } else { Part::Inside };
            self.life.push(part, name, note, &spot);
            self.life.leads(Some(spot));
            if !outside {
                self.life.unseen();
            }
        }
        for (name, declared) in &more {
            let (file, function) = &declared[0];
            let spot = Spot::new(file, function.at);
            self.life
                .push(Part::Inside, name, "not asked: it has too many", &spot);
            self.life.leads(Some(spot));
        }
        let written = self.known.calls(names.clone());
        // (without a server: a call of what has the same name)
        let others = written.iter().filter(|spot| {
            self.known.by_name && !spot.file.is_aside(spot.at) && !listed.contains(spot)
        });
        let others: Vec<Spot> = others.cloned().collect();
        let left = unknown(self.known, &names, written, &listed);
        // (nobody is said to call what is written elsewhere, and unknown to the server)
        for line in &mut self.life.lines {
            let open = |spot: &Spot| spot.file.name_at(spot.at) == simple(&line.name);
            let none = line.note.ends_with("call seen") || line.note.ends_with("call of it seen");
            if none && left.iter().any(open) {
                line.unseen = false;
                line.note = "found by name only, see below".to_string();
            }
            if none && others.iter().any(open) {
                line.unseen = false;
                line.note = "others have this name too".to_string();
            }
        }
        self.life.unknown.extend(left);
    }

    /// Who sets one of its fields, calls something on one, or hands one on.
    fn changed(&mut self, fields: &[(String, String, usize)]) {
        let mut seen: Vec<Changes> = Vec::new();
        // (those that its own file changes first: most of the others are constants)
        let mut fields: Vec<_> = fields.iter().collect();
        if fields.len() > FIELDS {
            let changes = |field: &str| {
                let mut spots = self.file.written(field);
                spots.any(|at| {
                    self.file
                        .used(at)
                        .is_some_and(|it| matches!(it.does, Does::Sets | Does::Changes))
                })
            };
            fields.sort_by_cached_key(|(field, ..)| !changes(field));
        }
        let left = fields.split_off(fields.len().min(FIELDS));
        for (field, _, at) in &fields {
            let places = super::of_value::places(self.file, *at, field, self.known);
            let own = [Spot::new(self.file, *at)];
            let is_shared = is_shared(&own, self.known);
            for spot in places {
                let file = &spot.file;
                let Some(used) = used(self.known, &spot).filter(|_| !file.is_aside(spot.at)) else {
                    continue;
                };
                if used.does < Does::Sets || used.does > Does::Lends {
                    continue;
                }
                let whose = match is_shared {
                    true => whose(self.known, &own, &spot),
                    false => Whose::Own,
                };
                if whose == Whose::Another {
                    continue;
                }
                let constructs = |mark: &&Mark| mark.what == What::Constructor;
                let function = file.function(spot.at);
                if self.is_maker(file, function) || file.around(spot.at).iter().any(constructs) {
                    continue;
                }
                let (told, said) = match used.does {
                    _ if whose != Whose::Own => (Told::Maybe, field.clone()),
                    Does::Sets => (Told::Sets, field.clone()),
                    Does::Changes => (Told::Changes, field.clone()),
                    Does::Lends if used.told => {
                        let call = used.called.clone();
                        let call = call.map(|call| format!("{call}(…)"));
                        let handed = used.given.map(|to| format!("{field} to {to}"));
                        (
                            Told::Calls,
                            call.or(handed).unwrap_or_else(|| field.clone()),
                        )
                    }
                    Does::Lends => (Told::Maybe, field.clone()),
                    _ => continue,
                };
                let (mut name, to) = who(self.known, file, spot.at);
                if let (true, Some(function)) = (self.is_own(file, spot.at), function) {
                    name = simple(&function.name).to_string();
                }
                let one = match seen.iter_mut().find(|one| one.to == to && one.who == name) {
                    Some(one) => one,
                    None => {
                        seen.push(Changes::new(name, spot.clone(), to));
                        seen.last_mut().expect("just added")
                    }
                };
                one.add(told, said, &spot);
            }
        }
        seen.sort_by_key(|one| {
            let path = one.spot.file.path.clone();
            (path != self.file.path, path, one.spot.at)
        });
        let (sure, maybe): (Vec<_>, Vec<_>) = seen.into_iter().partition(Changes::is_seen);
        let none = sure.is_empty() && !fields.is_empty();
        for one in sure {
            let note = one.note();
            self.life.push(Part::SeenToChange, one.who, note, &one.spot);
            self.life.leads(one.to);
        }
        if let Some(first) = maybe.first() {
            let names: Vec<&str> = maybe.iter().map(|one| one.who.as_str()).collect();
            let mut what: Vec<&str> = Vec::new();
            for field in maybe.iter().flat_map(|one| &one.maybe) {
                if !what.contains(&field.as_str()) {
                    what.push(field);
                }
            }
            let note = format!(
                "{}: use {}, which may change",
                names.join(", "),
                what.join(", ")
            );
            self.life
                .push(Part::SeenToChange, "maybe also", note, &first.spot);
            self.life.leads(first.to.clone());
        } else if none {
            let spot = Spot::new(self.file, self.at);
            let note = "what it holds may still change";
            self.life.push(Part::SeenToChange, "none seen", note, &spot);
            self.life.unseen();
        }
        if let Some((_, _, at)) = left.first() {
            let names: Vec<&str> = left.iter().map(|(name, ..)| name.as_str()).collect();
            let (many, spot) = (names.len(), Spot::new(self.file, *at));
            let name = format!("{many} more fields");
            let note = format!("not asked: {}", names.join(", "));
            self.life.push(Part::SeenToChange, name, note, &spot);
        }
    }

    /// What keeps it gets another one, or lets it go.
    fn put(&mut self) {
        for keeper in self.keepers.clone().iter().take(KEEPERS) {
            let name = keeper.file.name_at(keeper.at).to_string();
            for spot in super::of_value::places(&keeper.file, keeper.at, &name, self.known) {
                let file = &spot.file;
                let Some(used) = used(self.known, &spot).filter(|_| !file.is_aside(spot.at)) else {
                    continue;
                };
                let constructs = |mark: &&Mark| mark.what == What::Constructor;
                let sets = matches!(used.does, Does::Sets | Does::Changes) && !used.part
                    || self.known.by_name && used.method.is_some();
                let twice = self.life.of(Part::Put).any(|line| {
                    let place = |spot: &Spot| spot.file.place(spot.at).0;
                    line.spot.file.path == file.path && place(&line.spot) == place(&spot)
                });
                if !sets || twice || file.around(spot.at).iter().any(constructs) {
                    continue;
                }
                let (name, to) = who(self.known, file, spot.at);
                self.life
                    .push(Part::Put, name, file.line_at(spot.at), &spot);
                self.life.leads(to);
            }
        }
    }

    /// How one ends, where the language says it: its own clean-up, or a call that uses it up.
    fn end(&mut self) {
        let mut ends = Vec::new();
        for file in &self.files {
            let all = 0..file.text.len();
            for mark in file.marks_in(What::End, &all) {
                let head = mark
                    .part(Piece::Name)
                    .map_or(mark.span.start, |name| name.start);
                let inner = file.marks_in(What::Own, &mark.span).next();
                let inner = inner.and_then(|own| file.head(own.part(Piece::Type)?));
                let own = match inner {
                    Some(at) => self.heads.contains(&(file.path.clone(), at)),
                    None => self.is_own(file, head),
                };
                if own && !file.is_aside(head) {
                    ends.push(Spot::new(file, head));
                }
            }
        }
        for spot in &ends {
            self.life.push(
                Part::End,
                "its own clean-up",
                spot.file.line_at(spot.at),
                spot,
            );
            self.life.leads(Some(spot.clone()));
        }
        // (a language in which a call can use something up tells what ends with its keeper, too)
        if !self.file.says(What::UsesUp) || self.known.by_name {
            return;
        }
        let copied = self.declaration().is_some_and(|declaration| {
            let start = declaration.at;
            let over = |mark: &Mark| {
                let between = self.file.text.get(mark.span.end..start).unwrap_or(";");
                !between.contains([';', '}'])
            };
            let mut marks = self.file.marks_in(What::Copied, &(0..start));
            marks.any(over)
        });
        for (file, function) in self.own_functions() {
            let head = file.marks_in(What::UsesUp, &function.span).next();
            let own = head.is_some_and(|mark| file.function(mark.span.start) == Some(&function));
            if own && !copied && !self.gives(&file, &function) {
                let spot = Spot::new(&file, function.at);
                self.life
                    .push(Part::End, simple(&function.name), "uses it up", &spot);
                self.life.leads(Some(spot));
            }
        }
        if !self.life.has(Part::End) && !self.keepers.is_empty() {
            let spot = Spot::new(self.file, self.at);
            let name = "no clean-up seen";
            self.life
                .push(Part::End, name, "ends with its keeper", &spot);
            self.life.unseen();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Told {
    Sets,
    Changes,
    Calls,
    Maybe,
}

/// What one function does to the fields of a type.
struct Changes {
    who: String,
    spot: Spot,
    to: Option<Spot>,
    sets: Vec<String>,
    changes: Vec<String>,
    calls: Vec<String>,
    maybe: Vec<String>,
}

impl Changes {
    fn new(who: String, spot: Spot, to: Option<Spot>) -> Self {
        let (sets, changes) = (Vec::new(), Vec::new());
        let (calls, maybe) = (Vec::new(), Vec::new());
        Self {
            who,
            spot,
            to,
            sets,
            changes,
            calls,
            maybe,
        }
    }

    fn is_seen(&self) -> bool {
        !(self.sets.is_empty() && self.changes.is_empty() && self.calls.is_empty())
    }

    fn add(&mut self, told: Told, said: String, spot: &Spot) {
        // (the place that is sure is the one to look at)
        if !self.is_seen() && told != Told::Maybe {
            self.spot = spot.clone();
        }
        let list = match told {
            Told::Sets => &mut self.sets,
            Told::Changes => &mut self.changes,
            Told::Calls => &mut self.calls,
            Told::Maybe => &mut self.maybe,
        };
        if !list.contains(&said) {
            list.push(said);
        }
    }

    fn note(&self) -> String {
        let sets = (!self.sets.is_empty()).then(|| format!("sets {}", self.sets.join(", ")));
        let changes = self.changes.iter().map(String::as_str);
        let changes = changes.filter(|field| !self.sets.iter().any(|set| set == field));
        let changes = changes.collect::<Vec<_>>().join(", ");
        let changes = (!changes.is_empty()).then(|| format!("changes {changes}"));
        let calls = (!self.calls.is_empty()).then(|| self.calls.join(", "));
        let parts: Vec<String> = sets.into_iter().chain(changes).chain(calls).collect();
        parts.join("; ")
    }
}

/// The name of a function without its type and its parameters, which some servers add.
fn simple(name: &str) -> &str {
    let name = name.rsplit(['.', ':']).next().unwrap_or(name);
    name.split('(').next().unwrap_or(name)
}

fn last_name(file: &File, span: &Range<usize>) -> Option<usize> {
    let text = file.text.get(span.clone())?;
    let end = text.find("::<").unwrap_or(text.len());
    let text = text[..end].trim_end_matches(|c| !is_word(c));
    let begin = text.char_indices().rev().take_while(|&(_, c)| is_word(c));
    let begin = begin.last()?.0;
    // (`this.#name`: that is a part of it)
    let hash = usize::from(text[..begin].ends_with('#'));
    Some(span.start + begin - hash)
}

/// The call of what is named at `at`.
fn call_of(file: &File, at: usize) -> Option<Range<usize>> {
    let around = file.around(at);
    let mut around = around.iter();
    // (`it.request.header()` calls something of the request)
    let call = around.find(|mark| {
        let function = mark
            .part(Piece::Function)
            .filter(|_| mark.what == What::Call);
        function.is_some_and(|function| last_name(file, function) == Some(at))
    });
    call.map(|call| call.span.clone())
}

/// Whether what is made at `span` is what the function gives back, as it is.
fn returned(file: &File, span: &Range<usize>) -> bool {
    let around = file.around(span.start);
    let given = around
        .iter()
        .find(|mark| mark.what == What::Return && mark.span.end >= span.end);
    given.is_some_and(|given| {
        let words = |text: &str| text.contains(is_word) || text.contains('.');
        !words(&file.text[given.span.start..span.start])
            && !words(&file.text[span.end..given.span.end])
    })
}

/// `Service<Proxy>` around the type at `at`: where the name of the general type is, which of its
/// parameters this is, and how it is written.
fn general(file: &File, at: usize) -> Option<(usize, usize, String)> {
    let line = file.place(at).0;
    let start = file.byte((line.saturating_sub(3), 0));
    let before = &file.text[start..at];
    let (mut deep, mut index) = (0, 0);
    for (offset, c) in before.char_indices().rev() {
        match c {
            '>' | ']' | ')' if !before[..offset].ends_with(['-', '=']) => deep += 1,
            '<' | '[' if deep == 0 => {
                let head = before[..offset].trim_end_matches("::");
                let begin = head
                    .char_indices()
                    .rev()
                    .take_while(|&(_, c)| is_word(c))
                    .last()?
                    .0;
                let end = file.text[at..].find(['\n', ';', '{', ')']).unwrap_or(0) + at;
                let text = file.said(&(start + begin..end));
                return Some((start + begin, index, balanced(&text)));
            }
            '<' | '[' | '(' => {
                if deep == 0 {
                    return None;
                }
                deep -= 1;
            }
            ',' if deep == 0 => index += 1,
            ';' | '{' | '}' | '=' if deep == 0 => return None,
            _ => {}
        }
    }
    None
}

/// `text` up to where its brackets close.
fn balanced(text: &str) -> String {
    let mut deep = 0;
    for (at, c) in text.char_indices() {
        match c {
            '<' | '[' => deep += 1,
            '>' | ']' => {
                deep -= 1;
                if deep == 0 {
                    return text[..=at].to_string();
                }
            }
            _ => {}
        }
    }
    text.to_string()
}

/// The field of the general type at `of` whose type is its parameter number `index`.
fn field_for(of: &Spot, index: usize) -> Option<Spot> {
    let file = &of.file;
    let mut definitions = file.definitions.iter();
    let declaration = definitions.find(|it| it.at == of.at && is_type(it.what))?;
    let rest = &file.text[of.at + file.name_at(of.at).len()..declaration.span.end];
    let list = balanced(rest.strip_prefix(['<', '[']).map(|_| rest)?);
    let list = &list[1..list.len().saturating_sub(1)];
    let (mut deep, mut parameters) = (0, vec![String::new()]);
    for c in list.chars() {
        match c {
            '<' | '[' | '(' => deep += 1,
            '>' | ']' | ')' => deep -= 1,
            ',' if deep == 0 => {
                parameters.push(String::new());
                continue;
            }
            _ => {}
        }
        parameters.last_mut()?.push(c);
    }
    // (a lifetime is none, and isn't always written)
    parameters.retain(|parameter| !parameter.trim_start().starts_with('\''));
    let parameter = parameters.get(index)?.trim_start();
    let parameter = parameter.strip_prefix("const ").unwrap_or(parameter);
    let parameter: &str = &parameter[..parameter.find(|c| !is_word(c)).unwrap_or(parameter.len())];
    if parameter.is_empty() {
        return None;
    }
    for mark in file.marks_in(What::Field, &declaration.span) {
        let typed = mark.part(Piece::Type)?;
        let words = file.said(typed);
        let has = words.split(|c| !is_word(c)).any(|word| word == parameter);
        let signature = file.marks_in(What::Signature, &mark.span).next();
        if has && signature.is_none() {
            let at = mark.part(Piece::Name).map(|name| name.start);
            return Some(Spot::new(file, at.or_else(|| file.head(typed))?));
        }
    }
    None
}
