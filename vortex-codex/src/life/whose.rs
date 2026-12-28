//! Whose a member is at a place that the server lists for it. Where a type is one of another (it
//! extends a class, implements an interface), some servers list every place that names a member of
//! that name: of what it is one of, and of the others that are.

use std::sync::Arc;

use super::marks::{File, Part as Piece, What};
use super::{Known, Spot};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Whose {
    Own,
    /// It is named through what the type is one of, called so: it may be this one's.
    Through(String),
    /// Of another type.
    Another,
}

/// The names of what the type whose name is at `head` says that it is one of.
fn bases(file: &File, head: usize) -> Vec<String> {
    let mut definitions = file.definitions.iter();
    let Some(declaration) = definitions.find(|it| it.at == head) else {
        return Vec::new();
    };
    let kinds = file.marks_in(What::Kind, &declaration.span);
    let own = kinds.filter(|mark| file.owner(mark.span.start).is_none_or(|it| it.1 == head));
    let names = own.filter_map(|mark| file.head(mark.part(Piece::Type)?));
    names.map(|at| file.name_at(at).to_string()).collect()
}

/// Whether the server may list for the members at `own` (one, or one that is declared several
/// times) places that aren't theirs.
pub(super) fn is_shared(own: &[Spot], known: &mut Known) -> bool {
    !known.by_name
        && own.iter().any(|spot| {
            let owner = spot.file.owner(spot.at);
            owner.is_some_and(|(_, head)| !bases(&spot.file, head).is_empty())
        })
}

/// Whose the member at `place` is, of which the server lists it for the ones at `own`.
pub(super) fn whose(known: &mut Known, own: &[Spot], place: &Spot) -> Whose {
    let defined = known.definition(&place.file, place.at);
    if defined.is_empty() || defined.iter().any(|spot| own.contains(spot)) {
        return Whose::Own;
    }
    let mine: Vec<String> = own
        .iter()
        .filter_map(|spot| Some((&spot.file, spot.file.owner(spot.at)?.1)))
        .flat_map(|(file, head)| bases(file, head))
        .collect();
    let mut through = Vec::new();
    for spot in &defined {
        let Some((name, head)) = spot.file.owner(spot.at) else {
            continue;
        };
        let is_sibling = !mine.iter().any(|base| base == name)
            && bases(&spot.file, head)
                .iter()
                .any(|base| mine.contains(base));
        if !is_sibling && !is_own_type(own, &spot.file, head) {
            through.push(known.called(name, &spot.file));
        } else if !is_sibling {
            return Whose::Own;
        }
    }
    through.sort();
    through.dedup();
    match through.is_empty() {
        true => Whose::Another,
        false => Whose::Through(through.join(", ")),
    }
}

fn is_own_type(own: &[Spot], file: &Arc<File>, head: usize) -> bool {
    own.iter().any(|spot| {
        spot.file.path == file.path && spot.file.owner(spot.at).is_some_and(|it| it.1 == head)
    })
}
