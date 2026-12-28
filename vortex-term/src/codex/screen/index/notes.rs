//! What a section of the Index says while it has nothing: that it still loads, that no server
//! answers it, or that there is none.

use vortex_codex::lsp::Ask;
use vortex_codex::model::{
    History, Incomplete, Load, Model, Node, NodeId, NodeKind, RelatedState, Relation,
};
use vortex_codex_layout::sections::SectionKind;
use vortex_view::Editor;

use super::super::{available, live_children, Codex};
use crate::codex::session::{self, Session};

/// What an empty section of a file's imports says when its server resolved only some of them.
fn unresolved(node: &Node) -> Option<String> {
    match node.incomplete {
        Some(Incomplete::Unresolved { sites }) => Some(format!("{sites} not resolved")),
        _ => None,
    }
}

impl Codex {
    /// What an empty section of `id`'s says: why it has nothing yet (`loading...`, no server
    /// answers it), or `none`.
    pub(in crate::codex::screen) fn section_note(
        session: &Session,
        editor: &Editor,
        model: &Model,
        id: NodeId,
        kind: SectionKind,
    ) -> Option<String> {
        let node = model.node(id);
        let file = model.file_of(id);
        let path = |file: NodeId| model.root.join(model.path(file));
        let answers =
            |ask: Ask| file.is_some_and(|file| session::answers(editor, &path(file), ask));
        // why nothing answers, and what to do about it
        let no_server = |what: &str| match file {
            Some(file) => session::no_server(editor, session.servers_started, &path(file), what),
            None => "no server".to_string(),
        };
        let callable =
            |id: NodeId| matches!(model.node(id).kind, NodeKind::Member { callable: true });
        let functions = || {
            let map = session.map.as_ref();
            map.and_then(|map| Self::functions_of(map, model, id))
        };
        let loading = "loading...".to_string();
        // asked again once its server has loaded the workspace
        let early = file.is_some_and(|file| session.early.has(file));
        let no_answer = || match early {
            true => "loading...".to_string(),
            false => "no answer".to_string(),
        };
        Some(match kind {
            SectionKind::Children => match live_children(model, id) {
                0 => "empty folder".to_string(),
                _ => return None,
            },
            SectionKind::Symbols => match model.state(id).map(|state| &state.symbols) {
                Some(Load::Ready { .. }) => return None,
                Some(Load::Failed(error)) => match early {
                    true => loading,
                    false => format!("no symbols: {error}"),
                },
                _ => loading,
            },
            SectionKind::Available => return available::note(session, editor, model, id),
            SectionKind::Members if file.is_none() => {
                return available::note(session, editor, model, id)
            }
            SectionKind::Members
            | SectionKind::Named
            | SectionKind::Folios
            | SectionKind::Life(_)
            | SectionKind::Outline => return None,
            SectionKind::Does => match session.steps_of(model, id) {
                Some(told) => {
                    let of = told.file.as_ref().zip(told.function);
                    if of.is_some_and(|(file, at)| !file.functions[at].steps.is_empty()) {
                        return None;
                    }
                    "nothing: its body is empty".to_string()
                }
                None => loading,
            },
            SectionKind::Imports => {
                if !answers(Ask::Definition) {
                    no_server("imports")
                } else {
                    match model.state(id).map(|state| &state.imports) {
                        Some(Load::Ready { .. }) => return unresolved(node),
                        Some(Load::Failed(_)) => no_answer(),
                        _ => loading,
                    }
                }
            }
            SectionKind::ImportedBy | SectionKind::Used => {
                if !session.weights_in() {
                    loading
                } else if file.is_some() && !answers(Ask::Definition) {
                    // the files that could import it are of its language
                    no_server("imports")
                } else {
                    return None;
                }
            }
            SectionKind::Dependencies => {
                if !answers(Ask::Definition) {
                    no_server("imports")
                } else {
                    match model.state(id).map(|state| &state.imports) {
                        Some(Load::Ready { .. }) => return unresolved(node),
                        Some(Load::Failed(_)) => no_answer(),
                        _ => loading,
                    }
                }
            }
            SectionKind::ChangesWith => match model.history() {
                History::Done { .. } => return None,
                History::NotAsked => loading,
                History::Walking { walked } => {
                    let s = if *walked == 1 { "" } else { "s" };
                    format!("loading... ({walked} commit{s})")
                }
                History::Failed(error) if error == "off" => "off (history-commits = 0)".into(),
                History::Failed(_) => "no git history".to_string(),
            },
            SectionKind::Implementations
            | SectionKind::Definition
            | SectionKind::TypeDefinition
            | SectionKind::References => {
                let relation = relation_of(kind)?;
                if !answers(session::ask_of(relation)) {
                    return Some(no_server(relation_name(relation)));
                }
                match model.related_state(id, relation) {
                    RelatedState::Ready => return None,
                    RelatedState::Failed(_) => no_answer(),
                    RelatedState::NotAsked | RelatedState::Loading { .. } => loading,
                }
            }
            SectionKind::Callers | SectionKind::Callees => {
                if !answers(Ask::CallHierarchy) {
                    return Some(no_server("calls"));
                }
                let Some(functions) = functions() else {
                    return Some(loading);
                };
                // (nobody was asked anything, which isn't that nothing was found)
                if functions.is_empty() {
                    return Some("no functions in it".to_string());
                }
                let known = |function: NodeId| match kind {
                    SectionKind::Callers => model.callers_known(function),
                    _ => model.calls_answered(function),
                };
                let failed = match kind {
                    SectionKind::Callers => functions.iter().any(|&f| model.callers_failed(f)),
                    _ => functions.iter().any(|&f| model.calls_failed(f)),
                };
                let names = model.related_state(id, Relation::Named);
                let comparing = kind == SectionKind::Callers
                    && callable(id)
                    && matches!(names, RelatedState::NotAsked | RelatedState::Loading { .. });
                if failed {
                    no_answer()
                } else if functions.iter().all(|&f| known(f)) && !comparing {
                    // (never `none`: there may be calls that nobody sees)
                    let none = kind == SectionKind::Callers
                        && !functions.iter().any(|&f| model.is_called(f));
                    let file = model.file_of(id).map(|file| model.path(file));
                    if none && session::loading_server(editor, file.as_deref()).is_some() {
                        return Some(loading);
                    }
                    return none.then(|| match (names, model.places(id, Relation::Named).len()) {
                        (RelatedState::Failed(why), _) => format!("none confirmed ({why})"),
                        (_, 0) => "none found".to_string(),
                        _ => "none confirmed".to_string(),
                    });
                } else {
                    loading
                }
            }
        })
    }
}

impl Codex {
    /// The server that is asked for the calls of the function `id`, by its name.
    pub(in crate::codex::screen) fn server_of_calls(
        editor: &Editor,
        model: &Model,
        id: NodeId,
    ) -> Option<String> {
        let path = model.root.join(model.path(model.file_of(id)?));
        let client = session::client_for(editor, &path, Ask::CallHierarchy)?;
        Some(client.name().to_string())
    }

    /// What the row of the calls that only have the name of `id` says, and whether they are listed
    /// at once: where no server tells of any, they are all there is.
    pub(super) fn named_row(editor: &Editor, model: &Model, id: NodeId) -> Option<(String, bool)> {
        let count = model.places(id, Relation::Named).len();
        if count == 0 {
            return None;
        }
        let file = model.file_of(id).map(|file| model.path(file));
        let loading = session::loading_server(editor, file.as_deref()).is_some();
        let calls = Self::server_of_calls(editor, model, id);
        // (its references are the same places, and a server's word)
        if calls.is_none() && !model.places(id, Relation::References).is_empty() {
            return None;
        }
        Some(match calls {
            // (it is asked again for each once it has read everything)
            Some(_) if loading => (format!("+{count} by name, not checked yet"), false),
            Some(_) => (format!("+{count} by name, unconfirmed"), false),
            None => ("By name".to_string(), true),
        })
    }
}

/// What a relation's request is called in a note (`no server answers implementations`).
fn relation_name(relation: Relation) -> &'static str {
    match relation {
        Relation::Implementations => "implementations",
        Relation::Definition => "definitions",
        Relation::TypeDefinition => "type definitions",
        Relation::References | Relation::Life => "references",
        Relation::Named => "calls",
    }
}

/// The relation a section of the Bibliography shows.
fn relation_of(kind: SectionKind) -> Option<Relation> {
    Some(match kind {
        SectionKind::Implementations => Relation::Implementations,
        SectionKind::Definition => Relation::Definition,
        SectionKind::TypeDefinition => Relation::TypeDefinition,
        SectionKind::References => Relation::References,
        _ => return None,
    })
}
