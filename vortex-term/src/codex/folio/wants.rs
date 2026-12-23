//! What the Folio wants asked of the servers, what is still coming in, and the header's text.

use crate::codex::session::{self, Map, Session, Wants};
use vortex_codex::lsp::Ask;
use vortex_codex::model::{Load, Model, NodeId, NodeKind, RelatedState, Relation};
use vortex_codex_layout::cards;
use vortex_codex_layout::folio::Folio;
use vortex_view::Editor;

use super::{
    answers, functions_of, is_code, is_interface, story_waiting, symbols_ready, FolioState, Story,
    PER_TYPE,
};

/// What the Folio wants asked: for each item, its file's symbols (references bind to them), a
/// file's imports, a function's calls (a type's methods'), a symbol's references (uses), an
/// interface's implementations, the type of a field or a constant (a type's fields'); and what
/// its stories need.
pub(super) fn wants(map: &Map, model: &Model, state: &FolioState) -> Wants {
    let mut wants = Wants::default();
    item_wants(map, model, &state.folio, &mut wants);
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

/// What the items of `folio` want asked (see [`wants`]).
fn item_wants(map: &Map, model: &Model, folio: &Folio, wants: &mut Wants) {
    for id in folio.ids(&map.graph).into_iter().flatten() {
        let Some(&id) = map.to_model.get(&id) else {
            continue;
        };
        let node = model.node(id);
        if node.gone {
            continue;
        }
        symbol_file(model, wants, id);
        let in_code = model.file_of(id).is_some_and(|file| is_code(model, file));
        match node.kind {
            NodeKind::File { code: true, .. } => push(&mut wants.imports, id),
            NodeKind::Member { callable: true } if in_code => push(&mut wants.calls, id),
            NodeKind::Member { callable: false } if in_code => {
                push(&mut wants.related, (id, Relation::TypeDefinition))
            }
            NodeKind::Type if in_code => {
                for function in functions_of(model, id, PER_TYPE) {
                    push(&mut wants.calls, function);
                }
                let fields = node
                    .children
                    .iter()
                    .filter(|&&child| {
                        let child = model.node(child);
                        !child.gone && matches!(child.kind, NodeKind::Member { callable: false })
                    })
                    .take(PER_TYPE);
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
    let (Some(state), Some(map), Some(model)) = (&session.folio, &session.map, &session.model)
    else {
        return String::new();
    };
    let wanted = wants(map, model, state);
    let mut parts = Vec::new();
    for (count, noun) in waiting(model, editor, &wanted) {
        if count > 0 {
            let one = noun.trim_end_matches('s');
            parts.push(cards::plural(count as u64, one, noun));
        }
    }
    parts.extend(state.loading_stories(model));
    if !state.pending.is_empty() {
        parts.push(format!("{} to add", state.pending.len()));
    }
    match parts.is_empty() {
        true => String::new(),
        false => format!("loading: {}", parts.join(", ")),
    }
}

/// Whether the facts of every item of `folio` are in: each asked and answered, or no server
/// answers it. A diagram block is compared with today's facts only then.
pub fn facts_in(map: &Map, model: &Model, editor: &Editor, folio: &Folio) -> bool {
    let mut wanted = Wants::default();
    item_wants(map, model, folio, &mut wanted);
    waiting(model, editor, &wanted)
        .iter()
        .all(|&(count, _)| count == 0)
}

/// How many of what `wanted` asks are still to come in, by kind.
fn waiting(model: &Model, editor: &Editor, wanted: &Wants) -> [(usize, &'static str); 4] {
    let path = |file: NodeId| model.root.join(model.path(file));
    let symbols = wanted
        .symbols
        .iter()
        .filter(|&&file| !symbols_ready(model, file))
        .count();
    let imports = wanted
        .imports
        .iter()
        .filter(|&&file| {
            session::answers(editor, &path(file), Ask::Definition)
                && !matches!(
                    model.state(file).map(|state| &state.imports),
                    Some(Load::Ready { .. } | Load::Failed(_))
                )
        })
        .count();
    let calls = wanted
        .calls
        .iter()
        .chain(&wanted.callers)
        .filter(|&&function| {
            answers(editor, model, function, Ask::CallHierarchy)
                && !(model.calls_known(function) || model.callers_answered(function))
        })
        .count();
    let related = wanted
        .related
        .iter()
        .filter(|&&(symbol, relation)| {
            answers(editor, model, symbol, session::ask_of(relation))
                && matches!(
                    model.related_state(symbol, relation),
                    RelatedState::NotAsked | RelatedState::Loading { .. }
                )
        })
        .count();
    [
        (symbols, "symbols"),
        (imports, "imports"),
        (calls, "calls"),
        (related, "relations"),
    ]
}
