//! What the Folio wants asked of the servers, what is still coming in, and the header's text.

use crate::codex::session::{self, Session, Wants};
use vortex_codex::lsp::Ask;
use vortex_codex::model::{History, Load, Model, NodeId, NodeKind, RelatedState, Relation};
use vortex_codex_layout::cards;
use vortex_codex_layout::folio::{Folio, Origin, RelationKind};
use vortex_view::Editor;

use super::{
    functions_of, is_code, is_interface, story_waiting, symbols_ready, FolioState, Look, Seen,
    Story, PER_TYPE,
};

/// What the Folio wants asked: for each item, its file's symbols (references bind to them), a
/// file's imports, a function's calls (a type's methods'), a symbol's references (uses), an
/// interface's implementations, the type of a field or a constant (a type's fields'); and what
/// its stories need.
pub(super) fn wants(seen: &Seen, editor: &Editor, state: &FolioState) -> Wants {
    let (map, model) = (seen.map, seen.model);
    let mut wants = match state.binding {
        Some(_) => diagram_wants(seen, editor, &state.folio),
        None => {
            let mut wants = Wants::default();
            item_wants(seen, editor, &state.folio, PER_TYPE, &mut wants);
            wants
        }
    };
    for &(symbol, story) in &state.stories {
        symbol_file(model, &mut wants, symbol);
        match story {
            Story::Callers => {
                for function in functions_of(model, symbol, usize::MAX) {
                    push(&mut wants.callers, function);
                }
            }
            Story::Callees => {
                for function in functions_of(model, symbol, usize::MAX) {
                    push(&mut wants.calls, function);
                }
            }
            Story::Implementations => push(&mut wants.related, (symbol, Relation::Implementations)),
            Story::Users => push(&mut wants.related, (symbol, Relation::References)),
        }
        for file in story_waiting(map, model, symbol, story) {
            push(&mut wants.symbols, file);
        }
    }
    // what was sent from a buffer, with a place in its file: the file's symbols
    for pending in &state.pending {
        if let Some(file) = model
            .file(&pending.file)
            .filter(|&file| is_code(model, file))
        {
            push(&mut wants.symbols, file);
        }
    }
    wants
}

fn push<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// The file of `id`, for its symbols, if it is code.
fn symbol_file(model: &Model, wants: &mut Wants, id: NodeId) {
    if let Some(file) = model.file_of(id).filter(|&file| is_code(model, file)) {
        push(&mut wants.symbols, file);
    }
}

/// What a diagram's items want asked, for its relations to be compared with the code: all of a
/// type's methods and fields, as what isn't asked would be taken for gone.
pub fn diagram_wants(seen: &Seen, editor: &Editor, folio: &Folio) -> Wants {
    let mut wants = Wants::default();
    item_wants(seen, editor, folio, usize::MAX, &mut wants);
    // a call from a file, outside any function, is found from the function called
    for link in &folio.links {
        if link.origin == Origin::Mine
            || link.kind != RelationKind::Calls
            || link.from.contains(" > ")
        {
            continue;
        }
        if let Look::There(to) = seen.look(editor, &link.to) {
            for function in functions_of(seen.model, to, usize::MAX) {
                push(&mut wants.callers, function);
            }
        }
    }
    wants
}

/// What the items of `folio` want asked (see [`wants`]), of a type at most `most` methods and
/// fields.
fn item_wants(seen: &Seen, editor: &Editor, folio: &Folio, most: usize, wants: &mut Wants) {
    let model = seen.model;
    for item in &folio.items {
        let id = match seen.look(editor, &item.path) {
            Look::There(id) => id,
            // its symbols say whether it is there
            Look::File(file) => {
                push(&mut wants.symbols, file);
                continue;
            }
            _ => continue,
        };
        let node = model.node(id);
        symbol_file(model, wants, id);
        let in_code = model.file_of(id).is_some_and(|file| is_code(model, file));
        match node.kind {
            NodeKind::File { code: true, .. } => push(&mut wants.imports, id),
            NodeKind::Member { callable: true } if in_code => push(&mut wants.calls, id),
            NodeKind::Member { callable: false } if in_code => {
                push(&mut wants.related, (id, Relation::TypeDefinition))
            }
            NodeKind::Type if in_code => {
                for function in functions_of(model, id, most) {
                    push(&mut wants.calls, function);
                }
                let fields = node
                    .children
                    .iter()
                    .filter(|&&child| {
                        let child = model.node(child);
                        !child.gone && matches!(child.kind, NodeKind::Member { callable: false })
                    })
                    .take(most);
                for &field in fields {
                    push(&mut wants.related, (field, Relation::TypeDefinition));
                }
            }
            _ => {}
        }
        if in_code && matches!(node.kind, NodeKind::Type | NodeKind::Member { .. }) {
            if is_interface(model, id) {
                push(&mut wants.related, (id, Relation::Implementations));
            }
            push(&mut wants.related, (id, Relation::References));
        }
    }
}

/// What is still coming in for the Folio, for its header: `loading: 2 symbols, 3 calls, users
/// of authenticate`.
pub(super) fn loading(session: &Session, editor: &Editor) -> String {
    let (Some(state), Some(seen)) = (&session.folio, Seen::of(session)) else {
        return String::new();
    };
    let wanted = wants(&seen, editor, state);
    let mut parts = Vec::new();
    for (count, noun) in waiting(&seen, editor, &wanted) {
        if count > 0 {
            let one = noun.trim_end_matches('s');
            parts.push(cards::plural(count as u64, one, noun));
        }
    }
    parts.extend(state.loading_stories(seen.model));
    if !state.pending.is_empty() {
        parts.push(format!("{} to add", state.pending.len()));
    }
    match parts.is_empty() {
        true => String::new(),
        false => format!("loading: {}", parts.join(", ")),
    }
}

/// Whether everything the relations of the diagram `folio` depend on is known: each item found or
/// gone, each fact asked and answered, or no server answers it. A diagram block is compared with
/// today's facts only then.
pub fn facts_in(seen: &Seen, editor: &Editor, folio: &Folio) -> bool {
    let looked = folio.items.iter().all(|item| {
        match seen.look(editor, &item.path) {
            Look::There(_) | Look::Gone => true,
            // a package: the imports of the diagram's files say whether they use it
            Look::Unknown => item.path.starts_with(" > "),
            _ => false,
        }
    });
    if !looked || (wants_history(folio) && !matches!(seen.model.history(), History::Done { .. })) {
        return false;
    }
    let wanted = diagram_wants(seen, editor, folio);
    waiting(seen, editor, &wanted)
        .iter()
        .all(|&(count, _)| count == 0)
        && failed(seen, &wanted).is_empty()
}

/// Whether the diagram `folio` stored a relation that the git history tells.
pub fn wants_history(folio: &Folio) -> bool {
    let mut links = folio.links.iter();
    links.any(|link| link.origin != Origin::Mine && link.kind == RelationKind::ChangesWith)
}

/// The files of which something that `wanted` asks was asked, and not answered, or by a server that
/// hadn't loaded the workspace.
pub fn failed(seen: &Seen, wanted: &Wants) -> Vec<NodeId> {
    let model = seen.model;
    let state = |file: &&NodeId| model.state(**file);
    let symbols = wanted
        .symbols
        .iter()
        .filter(|file| state(file).is_some_and(|state| matches!(state.symbols, Load::Failed(_))));
    let imports = wanted
        .imports
        .iter()
        .filter(|file| state(file).is_some_and(|state| matches!(state.imports, Load::Failed(_))));
    let calls = wanted.calls.iter().filter(|&&id| model.calls_failed(id));
    let callers = wanted
        .callers
        .iter()
        .filter(|&&id| model.callers_failed(id));
    let related = wanted
        .related
        .iter()
        .filter(|&&(id, relation)| {
            matches!(model.related_state(id, relation), RelatedState::Failed(_))
        })
        .map(|(id, _)| id);
    let mut files: Vec<NodeId> = symbols
        .chain(imports)
        .chain(calls)
        .chain(callers)
        .chain(related)
        .filter_map(|&id| model.file_of(id))
        .collect();
    let asked = wanted
        .asks()
        .map(|(id, _)| id)
        .chain(wanted.symbols.iter().copied());
    let mut asked = asked.filter_map(|id| model.file_of(id));
    files.extend(asked.by_ref().filter(|&file| seen.early.has(file)));
    files.sort_unstable();
    files.dedup();
    files
}

/// How many of what `wanted` asks are still to come in, by kind.
pub fn waiting(seen: &Seen, editor: &Editor, wanted: &Wants) -> [(usize, &'static str); 4] {
    let model = seen.model;
    let answers = |id: NodeId, ask: Ask| {
        model.file_of(id).is_some_and(|file| {
            let path = model.root.join(model.path(file));
            session::answers(editor, &path, ask)
                || session::is_starting(editor, seen.started, &path)
        })
    };
    let symbols = wanted
        .symbols
        .iter()
        .filter(|&&file| !symbols_ready(model, file))
        .count();
    let imports = wanted
        .imports
        .iter()
        .filter(|&&file| {
            !matches!(
                model.state(file).map(|state| &state.imports),
                Some(Load::Ready { .. } | Load::Failed(_))
            ) && answers(file, Ask::Definition)
        })
        .count();
    let calls = wanted
        .calls
        .iter()
        .filter(|&&id| !model.calls_answered(id) && answers(id, Ask::CallHierarchy))
        .count();
    // each caller's function known, too
    let callers = wanted
        .callers
        .iter()
        .filter(|&&id| {
            !(model.callers_known(id) || model.callers_failed(id))
                && answers(id, Ask::CallHierarchy)
        })
        .count();
    let related = wanted
        .related
        .iter()
        .filter(|&&(symbol, relation)| {
            matches!(
                model.related_state(symbol, relation),
                RelatedState::NotAsked | RelatedState::Loading { .. }
            ) && answers(symbol, session::ask_of(relation))
        })
        .count();
    [
        (symbols, "symbols"),
        (imports, "imports"),
        (calls + callers, "calls"),
        (related, "relations"),
    ]
}
