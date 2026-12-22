//! The commands of Folio documents (this fork, see FORK.md, "Folio documents"), and what `:w`
//! does to one: its pin, and the text of the snippets whose files have uncommitted changes.

use std::ops::Range;
use std::path::{Path, PathBuf};

use anyhow::bail;
use vortex_codex_layout::block::{self, BlockItem, BlockRelation, Diagram};
use vortex_codex_layout::folio::{Folio, Origin};
use vortex_view::{editor::Action, DocumentId, Editor};

use super::doc::{self, Reference};
use super::pin::{self, Git};
use crate::codex::session;
use crate::events::BeforeSave;

/// Where a command finds the repository: the focused Folio document's, else Codex's, else the
/// buffer's.
pub fn root(editor: &Editor) -> PathBuf {
    let buffer = focused_path(editor);
    if let Some(root) = buffer.as_deref().and_then(pin::root_of) {
        return root;
    }
    session::root(editor).unwrap_or_else(|| crate::codex::root_of(buffer.as_deref()))
}

fn focused_path(editor: &Editor) -> Option<PathBuf> {
    let view = editor.tree.try_get(editor.tree.focus)?;
    editor.document(view.doc)?.path().map(Path::to_path_buf)
}

/// A document's file from its name (`auth-flow`, `deep/notes`, with or without `.md`).
pub fn path_of(root: &Path, name: &str) -> anyhow::Result<PathBuf> {
    let name = name.trim().trim_end_matches(".md");
    let fine = !name.is_empty()
        && !name.starts_with('/')
        && !name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if !fine {
        bail!("Not a document name: {name}");
    }
    Ok(super::dir(root).join(format!("{name}.md")))
}

/// Where the symbol a path names is today (its lines), if Codex's model has read it in this
/// repository. Never asks: a document never opens Codex.
pub fn symbol_lines(editor: &Editor, root: &Path, path: &str) -> Option<Range<u32>> {
    session::with(editor, |session| {
        if session.root != root {
            return None;
        }
        let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
        let id = map.graph.find(path)?;
        let node = model.node(*map.to_model.get(&id)?);
        let span = node.span?;
        Some(span.start.0..span.end.0 + 1)
    })
    .flatten()
}

/// The text of a new document: its heading, the pin (HEAD's, when the repository has one) and
/// a block.
fn new_text(name: &str, pin: Option<(String, bool)>, block: &str) -> String {
    let mut text = format!("# {name}\n\n");
    if let Some((commit, uncommitted)) = pin {
        text.push_str(&doc::pin_line(&commit, uncommitted));
        text.push_str("\n\n");
    }
    text.push_str("```codex\n");
    text.push_str(block);
    text.push_str("```\n");
    text
}

/// The pin a document naming `files` gets now: HEAD, with `+ uncommitted` if any of them has
/// uncommitted changes. None outside git.
fn pin_now(editor: &Editor, git: &Git, files: &[PathBuf]) -> Option<(String, bool)> {
    let head = git.head.clone()?;
    let uncommitted = files.iter().any(|file| git.uncommitted(editor, file));
    Some((head, uncommitted))
}

/// The block of a Folio as the window shows it: its items and the relations drawn (the
/// server's as found, yours as yours; those marked gone left out).
fn block_of(folio: &Folio) -> Diagram {
    Diagram {
        version: block::VERSION,
        items: folio
            .items
            .iter()
            .map(|item| BlockItem {
                kind: Some(item.kind),
                slot: item.slot,
                path: item.path.clone(),
            })
            .collect(),
        relations: folio
            .links
            .iter()
            .filter(|link| link.origin != Origin::Gone)
            .map(|link| BlockRelation {
                from: link.from.clone(),
                to: link.to.clone(),
                kind: link.kind,
                mine: link.origin == Origin::Mine,
                hidden: false,
                label: link.label.clone(),
                note: link.note.clone(),
            })
            .collect(),
        kept: Vec::new(),
    }
}

/// The block the Folio window shows: its bound block as it is, else the session's Folio.
fn page_block(editor: &mut Editor) -> Diagram {
    crate::codex::folio::flush(editor);
    session::with(editor, |session| {
        let state = session.folio.as_ref()?;
        Some(match &state.binding {
            Some(binding) => binding.diagram.clone(),
            None => block_of(&state.folio),
        })
    })
    .flatten()
    .unwrap_or_else(|| Diagram {
        version: block::VERSION,
        items: Vec::new(),
        relations: Vec::new(),
        kept: Vec::new(),
    })
}

/// Opens `path` in the window for documents (not over the Folio or Codex).
fn open_doc(editor: &mut Editor, path: &Path) -> anyhow::Result<DocumentId> {
    if let Some(view) = editor.document_view() {
        editor.focus(view);
    }
    Ok(editor.open(path, Action::Replace)?)
}

/// `:folio-save <name>`: a new document of the Folio window's page, written, opened, and the
/// window bound to its block. An existing one only with `!`.
pub fn save(editor: &mut Editor, name: &str, force: bool) -> anyhow::Result<()> {
    let root = session::root(editor).unwrap_or_else(|| root(editor));
    let path = path_of(&root, name)?;
    if path.exists() && !force {
        bail!("{} exists: :folio-save! replaces it", super::name_of(&path));
    }
    let diagram = page_block(editor);
    let git = Git::of(editor, &root);
    let files: Vec<PathBuf> = diagram
        .items
        .iter()
        .filter_map(|item| item.path.split(" > ").next())
        .filter(|file| !file.is_empty())
        .map(|file| root.join(file))
        .collect();
    let text = new_text(
        name.trim().trim_end_matches(".md"),
        pin_now(editor, &git, &files),
        &block::write(&diagram),
    );
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, &text)?;
    // a buffer of it already open reads it again
    if let Some(open) = editor.document_by_path(&path).map(|doc| doc.id()) {
        let view = editor.get_synced_view_id(open);
        let document = vortex_view::doc_mut!(editor, &open);
        let transaction =
            vortex_core::diff::compare_ropes(document.text(), &vortex_core::Rope::from(text));
        document.apply(&transaction, view);
        let view = vortex_view::view_mut!(editor, view);
        let document = vortex_view::doc_mut!(editor, &open);
        document.append_changes_to_history(view);
        document.reset_modified();
    }
    let doc = open_doc(editor, &path)?;
    crate::codex::folio::bind(editor, doc, 0)?;
    editor.set_status(format!("saved {}", super::name_of(&path)));
    Ok(())
}

/// `:folio-new <name>`: a new document, a buffer not written yet: its heading, the pin, an empty
/// block.
pub fn new(editor: &mut Editor, name: &str) -> anyhow::Result<()> {
    let root = root(editor);
    let path = path_of(&root, name)?;
    if path.exists() || editor.document_by_path(&path).is_some() {
        bail!("{} exists: :folio-open opens it", super::name_of(&path));
    }
    let git = Git::of(editor, &root);
    let empty = Diagram {
        version: block::VERSION,
        items: Vec::new(),
        relations: Vec::new(),
        kept: Vec::new(),
    };
    let text = new_text(
        name.trim().trim_end_matches(".md"),
        git.head.clone().map(|head| (head, false)),
        &block::write(&empty),
    );
    let doc = open_doc(editor, &path)?;
    let view = editor.get_synced_view_id(doc);
    let document = vortex_view::doc_mut!(editor, &doc);
    let transaction =
        vortex_core::diff::compare_ropes(document.text(), &vortex_core::Rope::from(text));
    document.apply(&transaction, view);
    let view = vortex_view::view_mut!(editor, view);
    let document = vortex_view::doc_mut!(editor, &doc);
    document.append_changes_to_history(view);
    Ok(())
}

/// `:folio-open <name>`: opens a document.
pub fn open(editor: &mut Editor, name: &str) -> anyhow::Result<()> {
    let root = root(editor);
    let path = path_of(&root, name)?;
    if !path.exists() && editor.document_by_path(&path).is_none() {
        bail!("No Folio document {}", super::name_of(&path));
    }
    open_doc(editor, &path)?;
    Ok(())
}

/// The documents of the repository, for `:folio-open`'s picker (the buffers' text for those
/// open).
pub fn documents(editor: &Editor) -> (PathBuf, Vec<super::scan::Entry>) {
    let root = root(editor);
    let open = |path: &Path| {
        editor
            .document_by_path(path)
            .map(|doc| doc.text().to_string())
    };
    let entries = super::scan::documents(&root, &open);
    (root, entries)
}

/// The focused Folio document, and the line its cursor is on (render mode's reading line: the
/// commands run on the source there).
fn focused_doc(editor: &Editor) -> anyhow::Result<(DocumentId, usize)> {
    let view = editor.tree.try_get(editor.tree.focus);
    let Some(view) = view else {
        bail!("Not in a Folio document");
    };
    let Some(document) = editor.document(view.doc) else {
        bail!("Not in a Folio document");
    };
    if !super::is_folio_doc(document) {
        bail!("Not a Folio document: they are in .vortex/folios/");
    }
    let text = document.text().slice(..);
    let cursor = document.selection(view.id).primary().cursor(text);
    Ok((document.id(), text.char_to_line(cursor)))
}

/// `:folio-load`, `space o`: the diagram block under the cursor in the Folio window, bound.
pub fn load(editor: &mut Editor) -> anyhow::Result<()> {
    let (doc, line) = focused_doc(editor)?;
    let text = editor.document(doc).expect("focused").text().to_string();
    let parsed = doc::parse(&text);
    let index = parsed.diagram_at(line).ok_or_else(|| {
        anyhow::anyhow!("Not on a diagram block: put the cursor in a ```codex block")
    })?;
    crate::codex::folio::bind(editor, doc, index)
}

/// What `:w` does to a Folio document before it is written. Inside git: the pin is set to HEAD
/// if it has none, kept otherwise. While the pin is HEAD, the snippets of files with uncommitted
/// changes keep their text (captured under them) unless they have it already, and the pin says
/// `+ uncommitted` if a file it names has some. Outside git: nothing.
pub(crate) fn before_save(event: &mut BeforeSave) {
    let (editor, doc_id) = (&mut *event.editor, event.doc);
    let Some(document) = editor.document(doc_id) else {
        return;
    };
    let Some(path) = document.path().filter(|path| super::is_folio(path)) else {
        return;
    };
    // a document of `:folio-new` may be the folder's first: it is made for the write
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Some(root) = pin::root_of(path) else {
        return;
    };
    // Codex's Index reads the documents again
    crate::codex::session::folio_docs_changed(editor);
    let text = document.text().to_string();
    let parsed = doc::parse(&text);
    let git = Git::of(editor, &root);
    let Some(head) = git.head.clone() else {
        return;
    };
    let (commit, mut uncommitted) = match &parsed.pin {
        Some(pin) => (pin.commit.clone(), pin.uncommitted),
        None => (head.clone(), false),
    };
    let mut new = text.clone();
    if commit == head {
        let captures = captures(editor, &git, &root, &parsed, false);
        if !captures.is_empty() {
            new = doc::set_captures(&new, &captures);
        }
        let files = pin::files_named(&root, &parsed);
        uncommitted |= files.iter().any(|file| git.uncommitted(editor, file));
    }
    if parsed
        .pin
        .as_ref()
        .is_none_or(|pin| pin.uncommitted != uncommitted)
    {
        new = doc::set_pin(&new, &commit, uncommitted);
    }
    replace(editor, doc_id, &text, &new, false);
}

/// The captured text to set for each snippet: the lines of those whose files have uncommitted
/// changes (all of them, `again`; else only those that have none yet), none for the others when
/// `again`.
fn captures(
    editor: &Editor,
    git: &Git,
    root: &Path,
    parsed: &doc::Doc,
    again: bool,
) -> Vec<(usize, Option<(String, String)>)> {
    let mut captures = Vec::new();
    for snippet in &parsed.snippets {
        if snippet.captured.is_some() && !again {
            continue;
        }
        let file = root.join(snippet.reference.file());
        let symbol = match &snippet.reference {
            Reference::Symbol { path } => symbol_lines(editor, root, path),
            Reference::Lines { .. } => None,
        };
        let capture = git
            .uncommitted(editor, &file)
            .then(|| pin::capture(editor, git, &snippet.reference, symbol))
            .flatten();
        if capture.is_some() || again {
            captures.push((snippet.line, capture));
        }
    }
    captures
}

/// Changes document `doc` from `old` to `new`; with `commit`, as one undo step (else with the
/// changes `:w` commits).
fn replace(editor: &mut Editor, doc: DocumentId, old: &str, new: &str, commit: bool) {
    if old == new {
        return;
    }
    let view = editor.get_synced_view_id(doc);
    let document = vortex_view::doc_mut!(editor, &doc);
    let transaction =
        vortex_core::diff::compare_ropes(document.text(), &vortex_core::Rope::from(new));
    document.apply(&transaction, view);
    if commit {
        let view = vortex_view::view_mut!(editor, view);
        let document = vortex_view::doc_mut!(editor, &doc);
        document.append_changes_to_history(view);
    }
}

/// `:folio-repin`: the focused document described as of today, as one undoable edit (written
/// with `:w`). The pin moves to HEAD; each snippet's and reference's lines become where they are
/// today (those gone stay as they were); the captured text is taken again; each diagram block
/// whose items' facts Codex has is written as found today (the server's relations gone dropped,
/// new ones added, yours kept). Returns what it did, for the status line.
pub fn repin(editor: &mut Editor) -> anyhow::Result<String> {
    let (doc_id, _) = focused_doc(editor)?;
    let document = editor.document(doc_id).expect("focused");
    let path = document
        .path()
        .expect("a Folio document has a file")
        .to_path_buf();
    let root = pin::root_of(&path).expect("a Folio document");
    let text = document.text().to_string();
    let parsed = doc::parse(&text);
    let git = Git::of(editor, &root);
    let Some(head) = git.head.clone() else {
        bail!("Not in a git repository with a commit: nothing to pin to");
    };
    // the references' lines today
    let mut moves: Vec<(usize, String, String)> = Vec::new();
    for (line, reference) in parsed.all_references() {
        let Reference::Lines { path: file, lines } = reference else {
            continue;
        };
        let snippet = doc::Snippet {
            line,
            reference: reference.clone(),
            captured: parsed
                .snippet_at(line)
                .and_then(|snippet| snippet.captured.clone()),
        };
        let shown = pin::show(editor, &git, parsed.pin.as_ref(), &snippet, None);
        if let Some(today) = shown.today.filter(|today| *today != *lines) {
            let moved = Reference::Lines {
                path: file.clone(),
                lines: today,
            };
            moves.push((line, reference.text(), moved.text()));
        }
    }
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    for (line, old, new) in &moves {
        if let Some(at) = lines.get_mut(*line) {
            *at = at.replacen(old.as_str(), new, 1);
        }
    }
    let mut new = lines.join("\n");
    if text.ends_with('\n') {
        new.push('\n');
    }
    // the diagrams, as found today where Codex has the facts
    let mut kept = 0;
    let reparsed = doc::parse(&new);
    for (index, found) in reparsed.diagrams.iter().enumerate() {
        let (diagram, _) = block::parse(&found.text);
        let today = session::with(editor, |session| {
            if session.root != root {
                return None;
            }
            let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
            if session.maps_behind() > 0 {
                return None;
            }
            let folio = super::diagram::folio_of(
                &diagram,
                Some(super::diagram::Today {
                    graph: &map.graph,
                    complete: false,
                }),
            );
            crate::codex::folio::facts_in(map, model, editor, &folio)
                .then(|| super::diagram::as_today(&diagram, &map.graph))
        })
        .flatten();
        match today {
            Some(today) => {
                if let Some(text) = doc::set_diagram(&new, index, &block::write(&today)) {
                    new = text;
                }
            }
            None if !diagram.relations.is_empty() => kept += 1,
            None => {}
        }
    }
    // the captured text again, and the pin
    let reparsed = doc::parse(&new);
    let captures = captures(editor, &git, &root, &reparsed, true);
    new = doc::set_captures(&new, &captures);
    let files = pin::files_named(&root, &reparsed);
    let uncommitted = files.iter().any(|file| git.uncommitted(editor, file));
    new = doc::set_pin(&new, &head, uncommitted);
    replace(editor, doc_id, &text, &new, true);
    let mut done = format!("pinned at {}", doc::short(&head));
    match kept {
        0 => {}
        1 => done.push_str("; 1 diagram not compared, its relations kept"),
        n => done.push_str(&format!(
            "; {n} diagrams not compared, their relations kept"
        )),
    }
    Ok(done)
}

/// `:folio-export [path]`: the focused document as plain Markdown, written to `path` (relative
/// to the repository), by default `<name>.export.md` beside it. An existing file only with `!`.
pub fn export(editor: &mut Editor, path: Option<&str>, force: bool) -> anyhow::Result<String> {
    let (doc_id, _) = focused_doc(editor)?;
    let document = editor.document(doc_id).expect("focused");
    let source = document
        .path()
        .expect("a Folio document has a file")
        .to_path_buf();
    let root = pin::root_of(&source).expect("a Folio document");
    let target = match path {
        Some(path) => {
            let path = Path::new(path);
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                root.join(path)
            }
        }
        None => source.with_extension("export.md"),
    };
    if target.exists() && !force {
        bail!(
            "{} exists: :folio-export! replaces it",
            target.strip_prefix(&root).unwrap_or(&target).display()
        );
    }
    let text = document.text().to_string();
    let out = super::export::export(editor, &root, &text);
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&target, out)?;
    Ok(format!(
        "exported to {}",
        target.strip_prefix(&root).unwrap_or(&target).display()
    ))
}
