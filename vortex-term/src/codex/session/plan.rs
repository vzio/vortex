//! What the screens want asked of the language servers, and the plan the gathering task gets for it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use vortex_codex::lsp::Ask;
use vortex_codex::model::{Load, Model, NodeId, NodeKind, RelatedState, Relation, Request};
use vortex_lsp::Client;
use vortex_view::Editor;

use super::super::gather::{Job, Plan};
use super::servers::{ask_of, server_for};
use super::{FUNCTIONS_AHEAD, IMPORTS_AHEAD, OWNERS};

/// What a screen wants asked, in its order; [`plan`] turns it into jobs.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Wants {
    /// Files whose symbols to show (the focus's first, then the drawn ones nearest the cursor).
    pub symbols: Vec<NodeId>,
    /// Functions whose calls (callees) to show, in order (the cursor's first, then the ones on
    /// screen nearest it).
    pub calls: Vec<NodeId>,
    /// Functions whose callers to show, in the same order: asked only for what is shown.
    pub callers: Vec<NodeId>,
    /// Files whose imports to show, nearest the cursor first.
    pub imports: Vec<NodeId>,
    /// The relations of symbols the Bibliography shows (the focus's and the cursor's).
    pub related: Vec<(NodeId, Relation)>,
    /// The function whose steps are shown.
    pub does: Vec<NodeId>,
    /// The calls that were opened in its steps.
    pub opens: Vec<super::does::Call>,
    /// The function whose callers say when they call it.
    pub ways: Vec<NodeId>,
}

impl Wants {
    /// Adds what `other` wants and this doesn't, after its own.
    pub fn extend(&mut self, other: Wants) {
        fn join<T: Clone + Eq + std::hash::Hash>(list: &mut Vec<T>, more: Vec<T>) {
            if list.is_empty() {
                *list = more;
                return;
            }
            let mut seen: HashSet<T> = list.iter().cloned().collect();
            list.extend(more.into_iter().filter(|item| seen.insert(item.clone())));
        }
        join(&mut self.symbols, other.symbols);
        join(&mut self.calls, other.calls);
        join(&mut self.callers, other.callers);
        join(&mut self.imports, other.imports);
        join(&mut self.related, other.related);
        join(&mut self.does, other.does);
        join(&mut self.opens, other.opens);
        join(&mut self.ways, other.ways);
    }

    /// What it asks of a language server: of what, and the request.
    pub fn asks(&self) -> impl Iterator<Item = (NodeId, Ask)> + '_ {
        let functions = self.calls.iter().chain(&self.callers);
        let imports = self.imports.iter().map(|&file| (file, Ask::Definition));
        let related = self.related.iter();
        functions
            .map(|&function| (function, Ask::CallHierarchy))
            .chain(imports)
            .chain(related.map(|&(symbol, relation)| (symbol, ask_of(relation))))
    }
}

/// The wants of all owners as one: the Index's symbols, calls, callers and relations first (it
/// follows the cursor), then the others'; the others' imports first (a few files), then the
/// Index's (every file of the repository, in the background).
pub(super) fn merge(wants: &[Option<Wants>; OWNERS]) -> Wants {
    let mut all = Wants::default();
    for wants in wants.iter().flatten() {
        all.extend(Wants {
            imports: Vec::new(),
            ..wants.clone()
        });
    }
    for wants in wants.iter().rev().flatten() {
        all.extend(Wants {
            imports: wants.imports.clone(),
            ..Wants::default()
        });
    }
    all
}

/// The plan for `wants`: each file's requests not answered yet, marked asked (the generation
/// they must answer for), with the server to ask (none for symbols: the tags query).
pub fn plan(editor: &Editor, model: &mut Model, wants: &Wants) -> Plan {
    let mut plan = Plan {
        round: model.round(),
        ..Plan::default()
    };
    let root = model.root.clone();
    let mut by_language: HashMap<(Option<String>, u8), Option<usize>> = HashMap::new();
    let mut server = |model: &Model, file: NodeId, ask: Ask, servers: &mut Vec<Arc<Client>>| {
        let language = match &model.node(file).kind {
            NodeKind::File { language, .. } => language.clone(),
            _ => None,
        };
        let key = (language, ask as u8);
        *by_language
            .entry(key)
            .or_insert_with(|| server_for(editor, &root.join(model.path(file)), ask, servers))
    };
    // a request still to answer: its generation, asking for it if nobody did
    let pending = |model: &mut Model, file: NodeId, request: Request| -> Option<u64> {
        let state = model.state(file)?;
        let load = match request {
            Request::Symbols => &state.symbols,
            Request::Imports => &state.imports,
            Request::Calls | Request::Callers => &state.calls,
        };
        match load {
            Load::NotAsked => Some(model.ask(file, request)),
            Load::Loading => Some(state.generation),
            Load::Ready { .. } | Load::Failed(_) => None,
        }
    };
    let code = |model: &Model, file: NodeId| {
        matches!(model.node(file).kind, NodeKind::File { code: true, .. })
    };
    let mut symbols = Vec::new();
    // the files answered callers wait for (their symbols bind them), after the focus's
    let waiting = model.callers_waiting();
    let wanted: Vec<NodeId> = wants
        .symbols
        .iter()
        .take(1)
        .chain(waiting.iter())
        .chain(wants.symbols.iter().skip(1))
        .copied()
        .collect();
    for &file in &wanted {
        if !code(model, file) {
            continue;
        }
        let server = server(model, file, Ask::DocumentSymbols, &mut plan.servers);
        if let Some(generation) = pending(model, file, Request::Symbols) {
            symbols.push(Job::Symbols {
                file: root.join(model.path(file)),
                generation,
                server,
            });
        }
    }
    // a function's calls and callers: its file's symbols known (the names' places), a
    // server that answers the call hierarchy
    let mut function_job = |model: &Model, function: NodeId, servers: &mut Vec<Arc<Client>>| {
        let file = model.file_of(function)?;
        let ready = model
            .state(file)
            .is_some_and(|state| matches!(state.symbols, Load::Ready { .. }));
        if !ready {
            return None;
        }
        let server = server(model, file, Ask::CallHierarchy, servers)?;
        let generation = model.state(file).map_or(0, |state| state.generation);
        Some((
            root.join(model.path(file)),
            generation,
            model.symbol_path(function)?,
            server,
        ))
    };
    let mut calls = Vec::new();
    for &function in &wants.calls {
        if model.calls_answered(function) {
            continue;
        }
        if calls.len() >= FUNCTIONS_AHEAD {
            plan.more_functions = true;
            break;
        }
        if let Some((file, generation, function, server)) =
            function_job(model, function, &mut plan.servers)
        {
            calls.push(Job::Calls {
                file,
                generation,
                function,
                server,
            });
        }
    }
    let mut callers = Vec::new();
    for &function in &wants.callers {
        if model.callers_answered(function) {
            continue;
        }
        if callers.len() >= FUNCTIONS_AHEAD {
            plan.more_functions = true;
            break;
        }
        if let Some((file, generation, function, server)) =
            function_job(model, function, &mut plan.servers)
        {
            callers.push(Job::Callers {
                file,
                generation,
                function,
                server,
            });
        }
    }
    let mut related = Vec::new();
    let (mut named, mut life) = (None, None);
    for &(symbol, relation) in &wants.related {
        let Some(file) = model.file_of(symbol) else {
            continue;
        };
        if relation == Relation::Named {
            named = Some((symbol, file));
            continue;
        }
        if relation == Relation::Life {
            life = Some((symbol, file));
            continue;
        }
        let ready = model
            .state(file)
            .is_some_and(|state| matches!(state.symbols, Load::Ready { .. }));
        if !ready {
            continue;
        }
        let Some(server) = server(model, file, ask_of(relation), &mut plan.servers) else {
            continue;
        };
        match model.related_state(symbol, relation) {
            RelatedState::NotAsked => model.ask_related(symbol, relation),
            RelatedState::Loading { .. } => {}
            RelatedState::Ready | RelatedState::Failed(_) => continue,
        }
        let (Some(path), Some(state)) = (model.symbol_path(symbol), model.state(file)) else {
            continue;
        };
        related.push(Job::Related {
            file: root.join(model.path(file)),
            generation: state.generation,
            symbol,
            path,
            relation,
            server,
        });
    }
    // the names, once the callers they are compared with are known
    if let Some((function, file)) = named {
        let server_of = |model: &Model, file, servers: &mut Vec<Arc<Client>>| {
            server(model, file, Ask::CallHierarchy, servers)
        };
        let job = named_job(model, function, file, &mut plan, server_of);
        related.splice(0..0, job);
    }
    if let Some((symbol, file)) = life {
        let server_of = |model: &Model, file, servers: &mut Vec<Arc<Client>>| {
            server(model, file, Ask::References, servers)
        };
        let job = life_job(model, symbol, file, &mut plan, server_of);
        related.splice(0..0, job);
    }
    let mut imports = Vec::new();
    let (mut answered, mut answerable) = (0, 0);
    for &file in &wants.imports {
        if !code(model, file) {
            continue;
        }
        let Some(server) = server(model, file, Ask::Definition, &mut plan.servers) else {
            continue;
        };
        answerable += 1;
        let asked = model.state(file).map(|state| &state.imports);
        if matches!(asked, Some(Load::Ready { .. } | Load::Failed(_))) {
            answered += 1;
            continue;
        }
        if imports.len() >= IMPORTS_AHEAD {
            continue;
        }
        if let Some(generation) = pending(model, file, Request::Imports) {
            imports.push(Job::Imports {
                file: root.join(model.path(file)),
                generation,
                server,
            });
        }
    }
    plan.imports = (answered, answerable);
    // the focus's symbols, the Bibliography's relations, the callers and calls on screen (each
    // function's two together, nearest the cursor first), the drawn files' symbols, the imports
    let mut symbols = symbols.into_iter();
    plan.jobs.extend(symbols.next());
    plan.jobs.extend(related);
    let (mut callers, mut calls) = (callers.into_iter(), calls.into_iter());
    loop {
        let (caller, call) = (callers.next(), calls.next());
        if caller.is_none() && call.is_none() {
            break;
        }
        plan.jobs.extend(caller);
        plan.jobs.extend(call);
    }
    plan.jobs.extend(symbols);
    plan.jobs.extend(imports);
    for doc in editor.documents() {
        if let Some(path) = doc.path() {
            if path.starts_with(&root) {
                plan.texts.insert(path.to_path_buf(), doc.text().clone());
            }
        }
    }
    plan
}

/// The job that compares what the server of the function `function` of `file` says of its callers
/// with the calls that have its name, and the files to look in; none while there is nothing to
/// compare with yet, or when it was done.
fn named_job(
    model: &mut Model,
    function: NodeId,
    file: NodeId,
    plan: &mut Plan,
    mut server_of: impl FnMut(&Model, NodeId, &mut Vec<Arc<Client>>) -> Option<usize>,
) -> Option<Job> {
    let state = model.state(file)?;
    if !matches!(state.symbols, Load::Ready { .. }) {
        return None;
    }
    let generation = state.generation;
    let node = model.node(function);
    let (at, span, name) = (node.name_at?, node.span?, node.name.clone());
    let server = server_of(model, file, &mut plan.servers);
    if server.is_some() && !model.callers_answered(function) {
        return None;
    }
    match model.related_state(function, Relation::Named) {
        RelatedState::NotAsked => model.ask_related(function, Relation::Named),
        RelatedState::Loading { .. } => {}
        RelatedState::Ready | RelatedState::Failed(_) => return None,
    }
    look_in(model, file, server, plan, server_of);
    Some(Job::Named {
        file: model.root.join(model.path(file)),
        generation,
        at,
        lines: (span.start.0, span.end.0),
        // (some servers name a method with its type, or its parameters)
        name: bare(&name).to_string(),
        told: model.calls_told(function),
        server,
    })
}

/// The job that tells the life of `symbol` of `file`, a type, a field or a variable, and the files to
/// look in; none while its file isn't read, or when it is told.
fn life_job(
    model: &mut Model,
    symbol: NodeId,
    file: NodeId,
    plan: &mut Plan,
    mut server_of: impl FnMut(&Model, NodeId, &mut Vec<Arc<Client>>) -> Option<usize>,
) -> Option<Job> {
    let state = model.state(file)?;
    if !matches!(state.symbols, Load::Ready { .. }) {
        return None;
    }
    let generation = state.generation;
    let node = model.node(symbol);
    let (at, is_type) = (node.name_at?, matches!(node.kind, NodeKind::Type));
    let is_type = is_type || node.what.has_members();
    let name = model.symbol_path(symbol)?;
    let server = server_of(model, file, &mut plan.servers);
    match model.related_state(symbol, Relation::Life) {
        RelatedState::NotAsked => model.ask_related(symbol, Relation::Life),
        RelatedState::Loading { .. } => {}
        RelatedState::Ready | RelatedState::Failed(_) => return None,
    }
    look_in(model, file, server, plan, server_of);
    Some(Job::Life {
        file: model.root.join(model.path(file)),
        generation,
        at,
        name,
        is_type,
        server,
    })
}

/// The files that something of `file` can be named in: those of its server, or, without one, of its
/// language.
fn look_in(
    model: &Model,
    file: NodeId,
    server: Option<usize>,
    plan: &mut Plan,
    mut server_of: impl FnMut(&Model, NodeId, &mut Vec<Arc<Client>>) -> Option<usize>,
) {
    let language = |id: NodeId| match &model.node(id).kind {
        NodeKind::File {
            language,
            code: true,
        } => language.clone(),
        _ => None,
    };
    let own = language(file);
    let (mut files, mut aside) = (Vec::new(), HashSet::new());
    for id in model.files() {
        let same = match (language(id), server) {
            (None, _) => false,
            (language, None) => language == own,
            (_, server) => server_of(model, id, &mut plan.servers) == server,
        };
        if same {
            let path = model.root.join(model.path(id));
            if model.stands_aside(id) {
                aside.insert(path.clone());
            }
            files.push(path);
        }
    }
    plan.files = files.into();
    plan.aside = Arc::new(aside);
}

/// The name in what a server calls a function: `(*Server).Run` is `Run`, `run(int)` is `run`.
pub(super) fn bare(name: &str) -> &str {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let end = match name.rfind(").") {
        Some(at) => &name[at + 2..],
        None => name.split('(').next().unwrap_or(name),
    };
    end.rsplit(|c| !word(c))
        .find(|part| !part.is_empty())
        .unwrap_or(end)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_name_that_is_written_where_it_is_called() {
        for (said, name) in [
            ("run", "run"),
            ("(*Server).Run", "Run"),
            ("run(int, String)", "run"),
            ("Server.run", "run"),
            ("<function>", "function"),
        ] {
            assert_eq!(super::bare(said), name, "{said}");
        }
    }
}
