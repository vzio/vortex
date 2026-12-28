//! The Index's sections of what a package offers from outside: **Available** in a package or a
//! module of one, **Members** in a type of one. They are asked for when they are on screen, and
//! say why while they are empty.

use vortex_codex::lsp::Ask;
use vortex_codex::model::{Model, NodeId, Offering, Place};
use vortex_codex_layout::index::{Entry, Index};
use vortex_codex_layout::sections::{self, SectionKind};
use vortex_codex_layout::Kind;
use vortex_view::Editor;

use super::super::session::{self, available::importer, Map, Session};

/// The nodes whose offers `index` shows: a heading of their section is on screen.
pub(super) fn shown(index: &Index, map: &Map) -> Vec<NodeId> {
    let mut out = Vec::new();
    for column in &index.columns {
        let node = map.graph.node(column.parent);
        let package =
            node.kind == Kind::Dependency || sections::in_package(&map.graph, column.parent);
        let on_screen = |kind: SectionKind| {
            let lists = matches!(kind, SectionKind::Available | SectionKind::Members);
            let mut entries = column.shown.clone().map(|at| column.entries[at]);
            lists
                && entries.any(|entry| match entry {
                    Entry::Blank => false,
                    Entry::Heading(at)
                    | Entry::Note(at)
                    | Entry::More(at, _)
                    | Entry::Item(at, _) => column.sections.get(at).is_some_and(|s| s.kind == kind),
                })
        };
        if package && (on_screen(SectionKind::Available) || on_screen(SectionKind::Members)) {
            out.extend(map.to_model.get(&column.parent).copied());
        }
    }
    out.dedup();
    out
}

/// What the section says beside its heading, or instead of its entries.
pub(super) fn note(
    session: &Session,
    editor: &Editor,
    model: &Model,
    id: NodeId,
) -> Option<String> {
    let loading = "loading...".to_string();
    Some(match model.offering(id) {
        Offering::Ready if model.offers_only_imported(id) => "only the imported".to_string(),
        Offering::Ready => return None,
        Offering::Failed(why) => why.clone(),
        Offering::Loading => loading,
        Offering::NotAsked => {
            let Some(path) = importer(model, id) else {
                return Some(match session.weights_in() {
                    true => "not imported here".to_string(),
                    false => loading,
                });
            };
            let asks = [Ask::Completion, Ask::WorkspaceSymbols, Ask::DocumentSymbols];
            if asks.iter().any(|&ask| session::answers(editor, &path, ask)) {
                return Some(loading);
            }
            session::no_server(editor, session.servers_started, &path, "completions")
        }
    })
}

/// Where `ret` on something offered goes: its source.
pub(super) fn source(model: &Model, id: NodeId) -> Option<Place> {
    let offered = model.offered(id)?;
    offered.place.clone().filter(|place| place.path.is_file())
}
