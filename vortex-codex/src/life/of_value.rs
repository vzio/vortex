//! The life of a field, or of a variable of a module: what sets it, what changes it, what it
//! decides, who reads it.

use std::sync::Arc;

use super::marks::{File, Part as Piece, What};
use super::place::Does;
use super::whose::{is_shared, whose, Whose};
use super::{definers, unknown, used, value_at, who, Known, Life, Part, Spot};

/// The shortest outside name that is looked for: a shorter one is in too many texts.
const OUTSIDE: usize = 4;

/// The life of the field or the variable whose name is at `at`. To be told again while `known`
/// misses something.
pub fn of_value(file: &Arc<File>, at: usize, known: &mut Known) -> Life {
    let mut life = Life::default();
    let name = file.name_at(at).to_string();
    let places = places(file, at, &name, known);
    // (with a value of its own, its declaration sets it)
    let declared = file.around(at).into_iter().find(|mark| {
        matches!(mark.what, What::Field | What::Variable) && mark.has(Piece::Name, at)
    });
    if let Some(value) = declared.and_then(|mark| mark.part(Piece::Value)) {
        let note = format!("= {}", file.said(value));
        life.push(
            Part::Set,
            "where it is declared",
            note,
            &Spot::new(file, at),
        );
    }
    let own = [Spot::new(file, at)];
    let is_shared = is_shared(&own, known);
    for spot in &places {
        let of = &spot.file;
        let Some(used) = used(known, spot) else {
            continue;
        };
        let through = match is_shared && !of.is_aside(spot.at) {
            true => whose(known, &own, spot),
            false => Whose::Own,
        };
        if through == Whose::Another {
            continue;
        }
        let (name, to) = who(known, of, spot.at);
        if of.is_aside(spot.at) {
            life.push(Part::Tests, name, of.line_at(spot.at), spot);
            life.leads(to);
            continue;
        }
        let part = match used.does {
            Does::Declares => continue,
            Does::Born | Does::Sets => Part::Set,
            Does::Changes => Part::Changed,
            Does::Lends => Part::Lent,
            Does::Decides => Part::Decides,
            Does::Reads => Part::Read,
        };
        let mut note = of.line_at(spot.at);
        let mut leads = to;
        // where its value goes on
        if let Some((_, into)) = &used.into {
            let defined = known.definition(of, *into);
            // (some servers answer with nothing where the name defines itself)
            let own = Spot::new(of, *into);
            let defined = defined.into_iter().next().unwrap_or(own);
            if let Some(name) = value_at(known, &defined.file, defined.at) {
                note = format!("copied into {name}");
                leads = Some(defined);
            }
        }
        if let Whose::Through(what) = through {
            note = format!("maybe, through {what}: {note}");
        }
        life.push(part, name, note, spot);
        life.leads(leads);
    }
    for outside in outside_names(file, at) {
        for spot in known.written(&outside) {
            let around = spot.file.around(spot.at);
            let text = around.iter().find(|mark| mark.what == What::Text);
            let tag = around.iter().any(|mark| mark.what == What::Outside);
            let Some(text) = text.filter(|_| !tag) else {
                continue;
            };
            let said = spot.file.said(&text.span);
            // (only the name: a key of something else as likely)
            if !said.contains(' ') || spot.file.is_aside(spot.at) {
                continue;
            }
            let (name, to) = who(known, &spot.file, spot.at);
            life.push(Part::Outside, name, said, &spot);
            life.leads(to);
            if let Some(line) = life.lines.last_mut() {
                line.by_name = true;
            }
        }
    }
    let written = known.written(&name);
    life.is_common = known.by_name && written.is_empty();
    let mut unknown = unknown(known, &[name], written, &places);
    let owner = field_of(file, at);
    unknown.retain(|spot| owner.is_none_or(|owner| is_member(&spot.file, spot.at, owner)));
    life.unknown = unknown;
    life.finish(known)
}

/// Where the value at `at` is named: as the server says, or, where none does, by its name.
pub(super) fn places(file: &Arc<File>, at: usize, name: &str, known: &mut Known) -> Vec<Spot> {
    if let Some(places) = known.references(file, at) {
        return places;
    }
    if !known.is_untold(&file.path, at) {
        return Vec::new();
    }
    known.by_name = true;
    let mut places = known.written(name);
    let is_common = places.is_empty();
    if is_common {
        // (in too many files: at least those of its own)
        let own = file.written(name);
        places.extend(own.map(|at| Spot::new(file, at)));
    }
    let several = is_common || definers(&places, name) > 1;
    let owner = file.owner(at).map(|(owner, _)| owner.to_string());
    let field = field_of(file, at);
    places.retain(|spot| {
        let same = spot.file.path == file.path;
        // (a name that several have means this one only where its type is around)
        let own = !several || (same && spot.file.owner(spot.at).map(|it| it.0) == owner.as_deref());
        own && !(same && spot.at == at)
            && !is_only_text(&spot.file, spot.at)
            && field.is_none_or(|owner| is_member(&spot.file, spot.at, owner))
    });
    places
}

/// The type that what is declared at `at` is a field of.
fn field_of(file: &File, at: usize) -> Option<&str> {
    let (owner, head) = file.owner(at)?;
    (head != at).then_some(owner)
}

/// Whether the name at `at` can be that of a field of `owner`, by how it is written: `it.name`,
/// as one is made, or alone within the type. (Alone elsewhere it is a variable's, or a module's.)
fn is_member(file: &File, at: usize, owner: &str) -> bool {
    let before = file.text[..at].trim_end();
    let after = file.text[at + file.name_at(at).len()..].trim_start();
    // (`std::ptr::null()`: a module or a type that something is taken from)
    if after.starts_with("::") {
        return false;
    }
    let of_it = before.ends_with(['.', '#', '@', ':']) || before.ends_with("->");
    let born = |used: super::place::Use| used.does == Does::Born;
    let within = file.owner(at).is_some_and(|(around, _)| around == owner);
    let alone = within && !is_local(file, at);
    of_it || alone || file.used(at).is_some_and(born)
}

/// Whether the function around `at` has a variable or a parameter of the name that is there.
fn is_local(file: &File, at: usize) -> bool {
    let Some(function) = file.function(at) else {
        return false;
    };
    let name = file.name_at(at);
    let has = |what, piece| {
        let mut marks = file.marks_in(what, &function.span);
        marks.any(|mark| mark.part(piece).is_some_and(|it| file.said(it) == name))
    };
    has(What::Let, Piece::To)
        || has(What::Variable, Piece::Name)
        || has(What::Parameter, Piece::Name)
}

/// Whether what stands at `at` is in a text, and no code.
pub(super) fn is_only_text(file: &File, at: usize) -> bool {
    let around = file.around(at);
    let first = around.first();
    first.is_some_and(|mark| matches!(mark.what, What::Text | What::Comment))
}

/// The names that what is declared at `at` has outside of the code: in its tag or its attribute.
fn outside_names(file: &File, at: usize) -> Vec<String> {
    let line = file.place(at).0;
    let begins = |mark: &super::marks::Mark| mark.span.contains(&at);
    let around = file.around(at);
    let mut around: Vec<_> = around
        .iter()
        .filter(|mark| mark.what == What::Outside)
        .copied()
        .collect();
    around.retain(|mark| begins(mark));
    // an attribute over it
    let mut over = file.outside_over(at);
    over.retain(|mark| file.place(mark.span.end).0 + 1 >= line);
    around.extend(over);
    let mut names: Vec<String> = Vec::new();
    for mark in around {
        let Some(value) = mark.part(Piece::Value) else {
            continue;
        };
        let text = file.said(value);
        let mut quoted: Vec<&str> = text.split('"').skip(1).step_by(2).collect();
        if quoted.is_empty() {
            quoted.push(text.trim_matches(['`', '\'', '"']));
        }
        for name in quoted {
            // (`status,omitempty`)
            let name = name.split(',').next().unwrap_or_default().trim();
            let is_name = name.chars().all(super::marks::is_word) && name.len() >= OUTSIDE;
            if is_name && !names.iter().any(|known| known == name) {
                names.push(name.to_string());
            }
        }
    }
    names
}
