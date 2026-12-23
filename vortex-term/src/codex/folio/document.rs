//! The window bound to a diagram block of a Folio document: reading and writing the block.

use crate::codex::session::{self, Owner};
use std::path::Path;
use vortex_codex_layout::{block, Graph};
use vortex_view::{DocumentId, Editor};

use super::{show, Binding, FolioState, Unbound};

// The window bound to a diagram block of a Folio document.

/// Reads the bound block again when its document changed. `Some(true)` when the block differs
/// from what was last read or written (a hand edit, an undo): the window's Folio is made from it
/// again. `None` when it is gone (the document closed, or it has fewer blocks now).
pub(super) fn read_block(state: &mut FolioState, editor: &Editor) -> Option<bool> {
    let binding = state.binding.as_mut()?;
    let document = editor.document(binding.doc)?;
    // a write waiting goes in first; what it wrote is what is read then
    if document.version() == binding.doc_version || binding.write.is_some() {
        return Some(false);
    }
    binding.doc_version = document.version();
    let text = document.text().to_string();
    let parsed = crate::folios::doc::parse(&text);
    let found = parsed.diagrams.get(binding.index)?;
    let pin = parsed.pin.as_ref().map(|pin| pin.commit.clone());
    if pin != binding.pin {
        binding.live = live(editor, &binding.root, pin.as_deref());
        binding.pin = pin;
    }
    let (diagram, problems) = block::parse(&found.text);
    binding.problems = problems.len();
    if diagram == binding.diagram {
        return Some(false);
    }
    binding.diagram = diagram;
    Some(true)
}

/// Whether a document pinned at `pin` describes the code as it is: no pin, or HEAD's commit.
fn live(editor: &Editor, root: &Path, pin: Option<&str>) -> bool {
    match pin {
        None => true,
        Some(pin) => crate::folios::pin::Git::of(editor, root).head.as_deref() == Some(pin),
    }
}

/// The window's Folio made from the bound block, with the graph's facts if there are any, and
/// compared with them when `complete`.
pub(super) fn rebuild(state: &mut FolioState, graph: Option<&Graph>, complete: bool) {
    let Some(binding) = state.binding.as_mut() else {
        return;
    };
    // a document never saved (no pin) is compared with nothing
    let complete = complete && binding.pin.is_some();
    let today = graph.map(|graph| crate::folios::diagram::Today { graph, complete });
    state.folio = crate::folios::diagram::folio_of(&binding.diagram, today);
    binding.compared = complete && graph.is_some();
    state.version += 1;
    binding.seen = state.version;
}

/// What the window did to its Folio since it was last made or written (a send, a story's
/// arrivals, `d`, `D`, `u`), as the block's new text, to write ([`flush`]). The relations it
/// takes: with a live document, all those found today; else those touching what was added.
pub(super) fn prepare_write(state: &mut FolioState, graph: Option<&Graph>) {
    let Some(binding) = state.binding.as_mut() else {
        return;
    };
    if binding.seen == state.version {
        return;
    }
    binding.seen = state.version;
    let take = if binding.live {
        crate::folios::diagram::Take::All
    } else {
        let had: std::collections::HashSet<&str> = binding
            .diagram
            .items
            .iter()
            .map(|item| item.path.as_str())
            .collect();
        crate::folios::diagram::Take::Touching(
            state
                .folio
                .items
                .iter()
                .filter(|item| !had.contains(item.path.as_str()))
                .map(|item| item.path.clone())
                .collect(),
        )
    };
    let merged = crate::folios::diagram::merged(&binding.diagram, &state.folio, graph, &take);
    if merged == binding.diagram {
        return;
    }
    binding.write = Some(block::write(&merged));
    binding.diagram = merged;
    // drawn as the block now says: what it took is found, not new
    let complete = binding.compared;
    rebuild(state, graph, complete);
}

/// Writes what the window did into the bound block, as an edit of its document: one undo step,
/// once the stories coming in are in. Each frame the Folio draws, and before it is bound again.
pub fn flush(editor: &mut Editor) {
    let work = session::with(editor, |session| {
        let state = session.folio.as_mut()?;
        let busy = !state.stories.is_empty() || !state.pending.is_empty();
        let binding = state.binding.as_mut()?;
        let body = binding.write.take();
        if body.is_none() && !(binding.uncommitted && !busy) {
            return None;
        }
        Some((binding.doc, binding.index, body, !busy))
    })
    .flatten();
    let Some((doc, index, body, commit)) = work else {
        return;
    };
    let Some(text) = editor.document(doc).map(|doc| doc.text().clone()) else {
        return;
    };
    let new =
        body.and_then(|body| crate::folios::doc::set_diagram(&text.to_string(), index, &body));
    let view = editor.get_synced_view_id(doc);
    let document = vortex_view::doc_mut!(editor, &doc);
    if let Some(new) = new {
        let transaction = vortex_core::diff::compare_ropes(&text, &vortex_core::Rope::from(new));
        document.apply(&transaction, view);
    }
    if commit {
        let view = vortex_view::view_mut!(editor, view);
        let document = vortex_view::doc_mut!(editor, &doc);
        document.append_changes_to_history(view);
    }
    let version = editor.document(doc).map(|doc| doc.version());
    session::with(editor, |session| {
        let binding = session.folio.as_mut()?.binding.as_mut()?;
        binding.doc_version = version?;
        binding.uncommitted = !commit;
        Some(())
    });
    vortex_event::request_redraw();
}

/// The session's Folio back, as it was before the window was bound.
pub(super) fn unbind_state(state: &mut FolioState) {
    if state.binding.take().is_none() {
        return;
    }
    if let Some(unbound) = state.unbound.take() {
        state.folio = unbound.folio;
        state.cursor = unbound.cursor;
        state.scroll = unbound.scroll;
        state.stories = unbound.stories;
        state.pending = unbound.pending;
        state.cleared = unbound.cleared;
    }
    state.version += 1;
}

/// Shows diagram block `index` of Folio document `doc` in the Folio window, bound to it: the
/// session's Folio is set aside until it is let go. Codex's session opens on the document's
/// repository, as the window needs it for the items' facts.
pub fn bind(editor: &mut Editor, doc: DocumentId, index: usize) -> anyhow::Result<()> {
    let Some(document) = editor.document(doc) else {
        anyhow::bail!("The document isn't open");
    };
    let Some(path) = document.path().map(Path::to_path_buf) else {
        anyhow::bail!("The buffer has no file");
    };
    let Some(root) = crate::folios::pin::root_of(&path) else {
        anyhow::bail!("Not a Folio document: they are in .vortex/folios/");
    };
    let version = document.version();
    let parsed = crate::folios::doc::parse(&document.text().to_string());
    let Some(found) = parsed.diagrams.get(index) else {
        anyhow::bail!("No diagram block here");
    };
    let (diagram, problems) = block::parse(&found.text);
    let pin = parsed.pin.as_ref().map(|pin| pin.commit.clone());
    let live = live(editor, &root, pin.as_deref());
    if session::root(editor).is_some_and(|at| at != root) && session::in_use(editor) {
        anyhow::bail!("Codex is open on another repository: close it first");
    }
    flush(editor);
    // the repository's session, before the window opens on it
    let lease = session::acquire_for(editor, &root, Owner::Folio);
    show(editor, true);
    drop(lease);
    session::with(editor, |session| {
        let graph = session.map.as_ref().map(|map| &map.graph);
        let state = session.folio.get_or_insert_with(FolioState::default);
        if state.binding.is_none() {
            state.unbound = Some(Unbound {
                folio: std::mem::take(&mut state.folio),
                cursor: state.cursor.take(),
                scroll: std::mem::take(&mut state.scroll),
                stories: std::mem::take(&mut state.stories),
                pending: std::mem::take(&mut state.pending),
                cleared: state.cleared.take(),
            });
        }
        state.stories.clear();
        state.pending.clear();
        state.cleared = None;
        state.cursor = None;
        state.scroll = (0, 0);
        state.binding = Some(Binding {
            doc,
            path,
            root,
            index,
            diagram,
            problems: problems.len(),
            live,
            pin,
            doc_version: version,
            seen: 0,
            write: None,
            uncommitted: false,
            compared: false,
        });
        rebuild(state, graph, false);
    });
    Ok(())
}

/// The document `doc` is at `path` now: a block of it bound stays bound, unless it is no longer a
/// Folio document of the repository.
pub fn document_moved(editor: &mut Editor, doc: DocumentId, path: &Path) {
    let stays = crate::folios::is_folio(path);
    let root = crate::folios::pin::root_of(path);
    let gone = session::with(editor, |session| {
        let binding = session.folio.as_mut()?.binding.as_mut()?;
        if binding.doc != doc {
            return None;
        }
        binding.path = path.to_path_buf();
        Some(!stays || root.as_ref() != Some(&binding.root))
    })
    .flatten();
    if gone == Some(true) {
        let _ = unbind(editor);
    }
}

/// `:folio-unbind`, `x` on the window: lets the block go; the session's Folio comes back.
pub fn unbind(editor: &mut Editor) -> anyhow::Result<()> {
    flush(editor);
    let unbound = session::with(editor, |session| {
        let state = session.folio.as_mut()?;
        state.binding.as_ref()?;
        unbind_state(state);
        Some(())
    })
    .flatten();
    unbound.ok_or_else(|| anyhow::anyhow!("The Folio isn't showing a document's diagram"))
}

/// The bound block, for the header: `auth-flow.md · diagram 2`, and how many of its lines
/// weren't read.
pub(super) fn bound_title(binding: &Binding) -> String {
    let name = binding
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut title = format!("{name} · diagram {}", binding.index + 1);
    match binding.problems {
        0 => {}
        1 => title.push_str(" · 1 line not read"),
        n => title.push_str(&format!(" · {n} lines not read")),
    }
    title
}
