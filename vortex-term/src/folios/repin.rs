//! `:folio-repin` (see docs/guide/codex/folio-documents.md): a document described as of today. Its
//! diagrams are written from the facts of all of their items, so the command asks for those that
//! Codex doesn't have, and waits; the pin moves only once they are all in.
//!
//! - **While it waits** nothing is changed, and the document stays yours to edit: when the facts
//!   are in, everything is worked out from its text of that moment, as one undo step. While you
//!   type in it, the step waits until you leave insert mode.
//! - **A fact nobody can give** (no server runs for a file, one fails) ends it: nothing changes, and
//!   the message names the files.
//! - The facts are asked through Codex's session, with a lease of its own ([`Owner::Repin`]): no
//!   screen has to be open. What waits is looked at as a frame is drawn, and an answer that arrives asks
//!   for one: nothing polls.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::bail;
use vortex_codex::lsp::Ask;
use vortex_codex::model::{History, NodeId};
use vortex_codex_layout::block;
use vortex_codex_layout::folio::{Folio, Origin, RelationKind};
use vortex_view::document::Mode;
use vortex_view::{DocumentId, Editor};

use super::{commands, diagram, doc, pin};
use crate::codex::folio::{self as window, Look, Seen};
use crate::codex::session::{self, Lease, Owner, Session, Wants};
use crate::events::{BeforeWindows, LineEnds};

/// The documents waiting for their facts, in the editor's extensions while there are any.
struct Repins {
    waiting: Vec<DocumentId>,
    root: PathBuf,
    /// Dropped last: the asking stops with it.
    lease: Lease,
    /// What was last asked for: the session's epoch, the documents' versions.
    asked: Option<((u64, u64), Vec<i32>)>,
    /// What is shown beside the pins: `repinning, 3 to load`.
    label: String,
}

/// Counts the changes of what is shown, for the pages.
#[derive(Default)]
struct Shown(u64);

/// Where the facts of a document's diagrams are.
#[derive(Debug, Default)]
struct Facts {
    /// How many are still to come.
    waiting: usize,
    /// The files nothing answers for.
    refused: BTreeSet<String>,
}

pub(crate) fn any(editor: &Editor) -> bool {
    editor.extensions.has::<Repins>()
}

/// Counts what the pages of Folio documents show of this.
pub fn generation(editor: &Editor) -> u64 {
    editor.extensions.get::<Shown>().map_or(0, |shown| shown.0)
}

/// What the document at `path` shows beside its pin while it waits.
pub fn label(editor: &Editor, path: &Path) -> Option<String> {
    let repins = editor.extensions.get::<Repins>()?;
    let doc = editor.document_by_path(path)?.id();
    let waits = repins.waiting.contains(&doc);
    waits.then(|| repins.label.clone())
}

fn show(editor: &mut Editor) {
    editor.extensions.get_or_default::<Shown>().0 += 1;
}

/// `:folio-repin`: the focused document described as of today. Returns what it did, for the status
/// line; `None` while it waits for facts. For a document that waits already: it no longer does.
pub fn repin(editor: &mut Editor) -> anyhow::Result<Option<String>> {
    let (doc, _) = commands::focused_doc(editor)?;
    if stop(editor, doc) {
        return Ok(Some("repin stopped".to_string()));
    }
    let document = editor.document(doc).expect("focused");
    let path = document.path().expect("a Folio document has a file");
    let root = pin::root_of(path).expect("a Folio document");
    if pin::Git::of(editor, &root).head.is_none() {
        bail!("Not in a git repository with a commit: nothing to pin to");
    }
    if diagrams(editor, doc).is_empty() {
        return commands::repinned(editor, doc).map(Some);
    }
    if session::root(editor).is_some_and(|at| at != root) && session::in_use(editor) {
        bail!("Codex is open on another repository: close it first");
    }
    let lease = session::acquire_for(editor, &root, Owner::Repin);
    // the facts of today: what changed on disk since, what failed before
    session::disk_changed(editor);
    session::with(editor, Session::forget_failures);
    match editor.extensions.get_mut::<Repins>() {
        Some(repins) if repins.root == root => repins.waiting.push(doc),
        _ => {
            editor.extensions.insert(Repins {
                waiting: vec![doc],
                root,
                lease,
                asked: None,
                label: "repinning, loading...".to_string(),
            });
        }
    }
    show(editor);
    Ok(None)
}

/// `doc` no longer waits; returns whether it did.
fn stop(editor: &mut Editor, doc: DocumentId) -> bool {
    let Some(repins) = editor.extensions.get_mut::<Repins>() else {
        return false;
    };
    let before = repins.waiting.len();
    repins.waiting.retain(|&waiting| waiting != doc);
    let (stopped, empty) = (repins.waiting.len() < before, repins.waiting.is_empty());
    if empty {
        if let Some(repins) = editor.extensions.remove::<Repins>() {
            drop(repins.lease);
        }
    }
    if stopped {
        show(editor);
    }
    stopped
}

/// The diagrams of `doc` whose relations are the code's to tell: those of two items or more.
fn diagrams(editor: &Editor, doc: DocumentId) -> Vec<block::Diagram> {
    let Some(document) = editor.document(doc) else {
        return Vec::new();
    };
    doc::parse(&document.text().to_string())
        .diagrams
        .iter()
        .map(|found| block::parse(&found.text).0)
        .filter(|diagram| diagram.items.len() > 1)
        .collect()
}

/// Before the windows are drawn, while a document waits: asks, takes what arrived, and writes the
/// documents whose facts are all in. (Not before the frame: a redraw that an answer asks for there,
/// after this looked, is dropped as the frame starts.)
pub(crate) fn before_windows(event: &mut BeforeWindows) {
    let editor = &mut *event.editor;
    let Some(repins) = editor.extensions.get::<Repins>() else {
        return;
    };
    let (waiting, root) = (repins.waiting.clone(), repins.root.clone());
    session::start_servers(editor);
    session::with(editor, |session| {
        session.sync(editor);
        session.poll();
    });
    let mut folios: Vec<(DocumentId, Vec<Folio>)> = Vec::new();
    for doc in waiting {
        // closed, or saved elsewhere: nothing to pin
        let there = editor.document(doc).and_then(|document| document.path());
        if there.and_then(pin::root_of).as_ref() != Some(&root) {
            stop(editor, doc);
            continue;
        }
        let diagrams = diagrams(editor, doc);
        folios.push((
            doc,
            diagrams
                .iter()
                .map(|found| diagram::folio_of(found, None))
                .collect(),
        ));
    }
    if folios.is_empty() {
        return;
    }
    ask(editor, &folios);
    let mut left = 0;
    for (doc, folios) in &folios {
        let facts = session::with(editor, |session| facts(session, editor, folios));
        let facts = facts.unwrap_or_default();
        if facts.waiting > 0 {
            left += facts.waiting;
            continue;
        }
        if !facts.refused.is_empty() {
            stop(editor, *doc);
            editor.set_error(refusal(&facts.refused));
            continue;
        }
        // what is being typed becomes an undo step of its own first
        let typing = editor.mode() == Mode::Insert
            && editor
                .tree
                .try_get(editor.tree.focus)
                .is_some_and(|view| view.doc == *doc);
        if typing {
            continue;
        }
        // written before the lease goes: the map is the one just looked at
        match commands::repinned(editor, *doc) {
            Ok(done) => editor.set_status(done),
            Err(error) => editor.set_error(error.to_string()),
        }
        stop(editor, *doc);
    }
    let label = match left {
        0 => "repinning, loading...".to_string(),
        n => format!("repinning, {n} to load"),
    };
    if let Some(repins) = editor.extensions.get_mut::<Repins>() {
        if repins.label != label {
            repins.label = label;
            show(editor);
        }
    }
}

/// Asks for what the diagrams `folios` need, when that may have changed since the last time.
fn ask(editor: &mut Editor, folios: &[(DocumentId, Vec<Folio>)]) {
    let versions: Vec<i32> = folios
        .iter()
        .filter_map(|(doc, _)| editor.document(*doc))
        .map(|document| document.version())
        .collect();
    let asked = editor
        .extensions
        .get::<Repins>()
        .and_then(|repins| repins.asked.clone());
    let now = session::with(editor, |session| {
        let folios = folios.iter().flat_map(|(_, folios)| folios);
        if folios.clone().any(window::wants_history) {
            session.want_history();
        }
        let paths = folios.clone().flat_map(|folio| &folio.items);
        let paths: Vec<String> = paths.map(|item| item.path.clone()).collect();
        window::fetch(session, editor, &paths);
        let now = (session.epoch(), versions);
        if asked.as_ref() != Some(&now) {
            let seen = Seen::of(session)?;
            let wants = folios.fold(Wants::default(), |mut all, folio| {
                all.extend(window::diagram_wants(&seen, editor, folio));
                all
            });
            session.want(Owner::Repin, editor, wants);
        }
        Some(now)
    })
    .flatten();
    if let Some(repins) = editor.extensions.get_mut::<Repins>() {
        repins.asked = now;
    }
}

/// Where the facts of the diagrams `folios` are.
fn facts(session: &Session, editor: &Editor, folios: &[Folio]) -> Facts {
    let mut facts = Facts::default();
    let Some(seen) = Seen::of(session).filter(|seen| seen.behind == 0 && !session.is_walking())
    else {
        facts.waiting = 1;
        return facts;
    };
    let model = seen.model;
    let name = |id: NodeId| {
        let file = model.file_of(id).unwrap_or(id);
        model.path(file).display().to_string()
    };
    for folio in folios {
        for item in &folio.items {
            match seen.look(editor, &item.path) {
                Look::There(_) | Look::Gone => {}
                // a package: the imports of the diagram's files say whether they use it
                Look::Unknown if item.path.starts_with(" > ") => {}
                Look::Unknown => {
                    let file = item.path.split(" > ").next().unwrap_or(&item.path);
                    facts.refused.insert(file.to_string());
                }
                _ => facts.waiting += 1,
            }
        }
        if window::wants_history(folio) {
            match model.history() {
                History::Done { .. } => {}
                History::Failed(_) => {
                    facts.refused.insert("the git history".to_string());
                }
                _ => facts.waiting += 1,
            }
        }
        let wanted = window::diagram_wants(&seen, editor, folio);
        let left = window::waiting(&seen, editor, &wanted);
        facts.waiting += left.iter().map(|(count, _)| count).sum::<usize>();
        let failed = window::failed(model, &wanted);
        facts.refused.extend(failed.into_iter().map(name));
        for (id, ask) in wanted.asks() {
            let file = model.file_of(id).unwrap_or(id);
            let path = model.root.join(model.path(file));
            if refused(&seen, editor, folio, &path, &name(file), ask) {
                facts.refused.insert(name(file));
            }
        }
    }
    facts
}

/// Whether nothing answers `ask` for the file at `path` (`name` in the repository) though the
/// diagram `folio` depends on it: its server doesn't run. A server that never answers such a
/// request, and a language that has no server, found no relation either, unless the diagram has one.
fn refused(seen: &Seen, editor: &Editor, folio: &Folio, path: &Path, name: &str, ask: Ask) -> bool {
    if session::answers(editor, path, ask) || session::is_starting(editor, seen.started, path) {
        return false;
    }
    if session::is_down(editor, path) {
        return true;
    }
    let of_file = |item: &str| item.split(" > ").next() == Some(name);
    folio.links.iter().any(|link| {
        link.origin != Origin::Mine
            && comes_from(link.kind, ask)
            && (of_file(&link.from) || of_file(&link.to))
    })
}

/// Whether the answers to `ask` say relations of `kind`.
fn comes_from(kind: RelationKind, ask: Ask) -> bool {
    match kind {
        RelationKind::Implements => ask == Ask::Implementation,
        RelationKind::Calls => ask == Ask::CallHierarchy,
        RelationKind::TypeOf => ask == Ask::TypeDefinition,
        RelationKind::Imports => ask == Ask::Definition,
        RelationKind::Uses => matches!(ask, Ask::Definition | Ask::References | Ask::CallHierarchy),
        RelationKind::ChangesWith => false,
    }
}

/// `Not repinned: no answer for src/a.rs, src/b.rs and 2 more`.
fn refusal(files: &BTreeSet<String>) -> String {
    const NAMED: usize = 3;
    let named: Vec<&str> = files.iter().take(NAMED).map(String::as_str).collect();
    let mut message = format!("Not repinned: no answer for {}", named.join(", "));
    if files.len() > NAMED {
        message.push_str(&format!(" and {} more", files.len() - NAMED));
    }
    message
}

/// In the source of a document that waits: that it does, after its pin.
pub(crate) fn line_end(event: &mut LineEnds) {
    let Some(label) = event.doc.path().and_then(|path| label(event.editor, path)) else {
        return;
    };
    let parsed = doc::parse(&event.doc.text().to_string());
    let line = parsed.pin.map_or(0, |pin| pin.line);
    let style = event.editor.theme.get("ui.text.inactive");
    let labels = [(line, (label, style))].into();
    let results = super::runs::draw::Results::of(labels);
    event.decorations.add_decoration(results);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_the_first_files() {
        let files = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
        assert_eq!(
            refusal(&files(&["a.rs"])),
            "Not repinned: no answer for a.rs"
        );
        assert_eq!(
            refusal(&files(&["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"])),
            "Not repinned: no answer for a.rs, b.rs, c.rs and 2 more"
        );
    }
}
