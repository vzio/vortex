//! Stories and what the Folio advances on its own: the answers that arrive, the items they add.

use crate::codex::session::{self, Map, Session};
use vortex_codex::lsp::Ask;
use vortex_codex::model::{Load, Model, NodeId, NodeKind, RelatedState, Relation};
use vortex_codex_layout::sections::{self, SectionKind};
use vortex_codex_layout::{EdgeKind, Kind, NodeId as GraphId};
use vortex_view::Editor;

use super::{
    facts_in, fetch, prepare_write, read_block, rebuild, unbind_state, FolioState, Look, Seen,
    Story,
};

/// A function's functions: itself, or a type's methods (at most `most`).
pub(super) fn functions_of(model: &Model, id: NodeId, most: usize) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack = vec![id];
    while let Some(id) = stack.pop() {
        let node = model.node(id);
        if node.gone || out.len() >= most {
            continue;
        }
        match node.kind {
            NodeKind::Member { callable: true } => out.push(id),
            NodeKind::Type => stack.extend(node.children.iter().rev().copied()),
            _ => {}
        }
    }
    out
}

/// Whether `id` is an interface (a trait), or a method of one.
pub(super) fn is_interface(model: &Model, id: NodeId) -> bool {
    let node = model.node(id);
    node.interface
        || (matches!(node.kind, NodeKind::Member { .. })
            && node
                .parent
                .is_some_and(|parent| model.node(parent).interface))
}

pub(super) fn is_code(model: &Model, file: NodeId) -> bool {
    matches!(model.node(file).kind, NodeKind::File { code: true, .. })
}

pub(super) fn symbols_ready(model: &Model, file: NodeId) -> bool {
    matches!(
        model.state(file).map(|state| &state.symbols),
        Some(Load::Ready { .. } | Load::Failed(_))
    )
}

/// Whether a story may take the file `id` (an entry bound to a file, not to a symbol of it):
/// a file whose symbols aren't known yet waits for them (its entries bind to its functions once
/// they are), and so does one whose symbols the map doesn't hold yet (`behind`).
fn file_entry(map: &Map, model: &Model, behind: u64, id: GraphId) -> bool {
    let Some(&file) = map.to_model.get(&id) else {
        return false;
    };
    !is_code(model, file) || (symbols_ready(model, file) && behind == 0)
}

/// The node a user of a symbol stands for: the function its reference is in, else its file
/// (see [`file_entry`]). `None` for what is outside the repository.
fn user_of(map: &Map, model: &Model, behind: u64, mut id: GraphId) -> Option<GraphId> {
    let graph = &map.graph;
    loop {
        let node = graph.node(id);
        match node.kind {
            Kind::Member if node.callable => return Some(id),
            Kind::File => return file_entry(map, model, behind, id).then_some(id),
            Kind::Repo | Kind::Folder | Kind::Dependency => return None,
            Kind::Type | Kind::Member => id = node.parent?,
        }
    }
}

/// The section a story takes its entries from (users: the references, grouped).
fn story_section(story: Story) -> Option<SectionKind> {
    match story {
        Story::Callers => Some(SectionKind::Callers),
        Story::Callees => Some(SectionKind::Callees),
        Story::Implementations => Some(SectionKind::Implementations),
        Story::Users => None,
    }
}

/// The items a story brings so far (the symbol first), in the graph.
fn story_items(
    map: &Map,
    model: &Model,
    behind: u64,
    symbol: NodeId,
    story: Story,
) -> Vec<GraphId> {
    let Some(&id) = map.to_graph.get(&symbol) else {
        return Vec::new();
    };
    let (graph, facts) = (&map.graph, &map.facts);
    let mut items = vec![id];
    let mut push = |item: GraphId| {
        if !items.contains(&item) {
            items.push(item);
        }
    };
    match story_section(story) {
        Some(kind) => {
            for item in sections::section(graph, facts, id, kind).items {
                if graph.node(item).kind != Kind::File || file_entry(map, model, behind, item) {
                    push(item);
                }
            }
        }
        None => {
            let mut users: Vec<GraphId> = facts
                .edges_in(graph, id, EdgeKind::References)
                .filter_map(|edge| user_of(map, model, behind, edge.from))
                .filter(|&user| user != id && !graph.contains(id, user))
                .collect();
            users.sort_unstable();
            users.dedup();
            for user in users {
                push(user);
            }
        }
    }
    items
}

/// The files whose symbols a story waits for: entries bound to a file whose symbols aren't
/// known (they bind to its functions once they are).
pub(super) fn story_waiting(map: &Map, model: &Model, symbol: NodeId, story: Story) -> Vec<NodeId> {
    let Some(&id) = map.to_graph.get(&symbol) else {
        return Vec::new();
    };
    let (graph, facts) = (&map.graph, &map.facts);
    let entries: Vec<GraphId> = match story_section(story) {
        Some(kind) => sections::section(graph, facts, id, kind).items,
        None => facts
            .edges_in(graph, id, EdgeKind::References)
            .map(|edge| edge.from)
            .collect(),
    };
    let mut files: Vec<NodeId> = entries
        .into_iter()
        .filter(|&entry| graph.node(entry).kind == Kind::File)
        .filter_map(|entry| map.to_model.get(&entry).copied())
        .filter(|&file| is_code(model, file) && !symbols_ready(model, file))
        .collect();
    files.sort_unstable();
    files.dedup();
    files
}

/// Whether a server answers `ask` for the file of `id`.
pub(super) fn answers(editor: &Editor, model: &Model, id: NodeId, ask: Ask) -> bool {
    model
        .file_of(id)
        .is_some_and(|file| session::answers(editor, &model.root.join(model.path(file)), ask))
}

/// Whether the story is all in: its relation answered (or no server answers it), the symbols of
/// its entries' files known, and a map made since holding it.
fn story_done(seen: &Seen, editor: &Editor, symbol: NodeId, story: Story) -> bool {
    let Seen {
        map, model, behind, ..
    } = *seen;
    if model.node(symbol).gone {
        return true;
    }
    if !answers(editor, model, symbol, story.ask()) {
        // over, unless its server is only starting
        return !model.file_of(symbol).is_some_and(|file| {
            let path = model.root.join(model.path(file));
            session::is_starting(editor, seen.started, &path)
        });
    }
    let answered = match story {
        Story::Callers => functions_of(model, symbol, usize::MAX)
            .iter()
            .all(|&f| model.callers_known(f) || model.callers_failed(f)),
        Story::Callees => functions_of(model, symbol, usize::MAX)
            .iter()
            .all(|&f| model.calls_answered(f)),
        Story::Implementations => matches!(
            model.related_state(symbol, Relation::Implementations),
            RelatedState::Ready | RelatedState::Failed(_)
        ),
        Story::Users => matches!(
            model.related_state(symbol, Relation::References),
            RelatedState::Ready | RelatedState::Failed(_)
        ),
    };
    answered && behind == 0 && story_waiting(map, model, symbol, story).is_empty()
}

/// Whether a server was asked for the story and failed.
fn story_failed(model: &Model, symbol: NodeId, story: Story) -> bool {
    let related = |relation| {
        matches!(
            model.related_state(symbol, relation),
            RelatedState::Failed(_)
        )
    };
    let functions = || functions_of(model, symbol, usize::MAX);
    match story {
        Story::Callers => functions().iter().any(|&f| model.callers_failed(f)),
        Story::Callees => functions().iter().any(|&f| model.calls_failed(f)),
        Story::Implementations => related(Relation::Implementations),
        Story::Users => related(Relation::References),
    }
}

/// Adds what was sent before Codex had read it, once it has; says why when the code has no such
/// thing.
fn add_pending(state: &mut FolioState, seen: &Seen, editor: &Editor) {
    let Seen { map, model, .. } = *seen;
    for pending in std::mem::take(&mut state.pending) {
        let path = pending.path(&model.root);
        let look = match seen.look(editor, &path) {
            Look::There(file) if pending.at.is_some() && !symbols_ready(model, file) => {
                Look::File(file)
            }
            // a story is about the symbol its server names: once it is ready
            Look::There(_)
                if pending.story.is_some()
                    && session::is_starting(editor, seen.started, &pending.file) =>
            {
                Look::Coming
            }
            look => look,
        };
        let node = match look {
            Look::There(node) => match pending.at {
                Some(at) => model.symbol_at(node, at).unwrap_or(node),
                None => node,
            },
            Look::Gone | Look::Unknown => {
                state.refused = Some(match path.split_once(" > ") {
                    Some((file, symbol)) => format!("No {symbol} in {file}"),
                    None => format!("Nothing in Codex is at {path}"),
                });
                continue;
            }
            _ => {
                state.pending.push(pending);
                continue;
            }
        };
        let Some(&id) = map.to_graph.get(&node) else {
            state.pending.push(pending);
            continue;
        };
        if state.folio.add(&map.graph, id) {
            state.version += 1;
        }
        state.cursor = Some(map.graph.path(id));
        if let Some(story) = pending.story {
            if !state.stories.contains(&(node, story)) {
                state.stories.push((node, story));
            }
        }
    }
}

/// Inside the session: what was sent before the map was there, the relations and facts after
/// the map was made again, and what the stories brought since.
pub fn advance(session: &mut Session, editor: &Editor) {
    // taken out meanwhile: the rest of the session is what it is looked up in
    let Some(mut state) = session.folio.take() else {
        return;
    };
    advance_state(&mut state, session, editor);
    let root = &session.root;
    let sent = state.pending.iter().map(|pending| pending.path(root));
    let items = state.folio.items.iter().map(|item| item.path.clone());
    let paths: Vec<String> = items.chain(sent).collect();
    fetch(session, editor, &paths);
    session.folio = Some(state);
}

fn advance_state(state: &mut FolioState, session: &Session, editor: &Editor) {
    let version = session.version;
    if state.binding.is_some() {
        // what the window did since, written first; then a hand edit of the block, read
        let graph = session.map.as_ref().map(|map| &map.graph);
        prepare_write(state, graph);
        match read_block(state, editor) {
            None => unbind_state(state),
            Some(true) => rebuild(state, graph, false),
            Some(false) => {}
        }
    }
    let Some(seen) = Seen::of(session) else {
        return;
    };
    let Seen {
        map, model, behind, ..
    } = seen;
    add_pending(state, &seen, editor);
    if state.refreshed != version {
        state.refreshed = version;
        if state.binding.is_some() {
            // the block drawn with today's facts, compared once they are all in
            let complete = behind == 0 && facts_in(&seen, editor, &state.folio);
            rebuild(state, Some(&map.graph), complete);
        } else if state.folio.refresh(&map.graph) {
            state.version += 1;
        }
    } else if state
        .binding
        .as_ref()
        .is_some_and(|binding| !binding.compared && binding.seen == state.version)
        && behind == 0
        && facts_in(&seen, editor, &state.folio)
    {
        // the facts the comparison waits for came in
        rebuild(state, Some(&map.graph), true);
    }
    let mut ended = Vec::new();
    for &(symbol, story) in &state.stories {
        let items = story_items(map, model, behind, symbol, story);
        if state.folio.add_all(&map.graph, &items) > 0 {
            state.version += 1;
        }
        if story_done(&seen, editor, symbol, story) {
            ended.push((symbol, story));
            // (the symbol itself is the first)
            if items.len() < 2 && !model.node(symbol).gone {
                let (what, name) = (story.name(), &model.node(symbol).name);
                state.refused = Some(match story_failed(model, symbol, story) {
                    true => format!("The {what} of {name} weren't answered"),
                    false => format!("No {what} of {name} found"),
                });
            }
        }
    }
    state.stories.retain(|story| !ended.contains(story));
    if state.binding.is_some() {
        prepare_write(state, Some(&map.graph));
    }
    let compared = state
        .binding
        .as_ref()
        .is_none_or(|binding| binding.compared);
    if seen.mark(editor, &mut state.folio, compared) {
        state.version += 1;
        if let Some(binding) = state.binding.as_mut() {
            // only how it is drawn: nothing to write
            binding.seen = state.version;
        }
    }
}
