//! Sending to the Folio: from Codex, from a buffer, by commands; showing, clearing and removing.

use crate::codex::session::{self, Owner, Session};
use std::path::{Path, PathBuf};
use vortex_codex::model::{NodeId, NodeKind};
use vortex_codex_layout::folio::ItemKind;
use vortex_view::screen::{Placement, Screen, ScreenId};
use vortex_view::tree::Layout;
use vortex_view::Editor;

use super::{answers, Cleared, FolioScreen, FolioState, Pending, Story, KIND};

/// The Folio's screen, if it is open.
fn screen_id(editor: &Editor) -> Option<ScreenId> {
    editor
        .screens
        .iter()
        .find(|screen| screen.kind == KIND)
        .map(Screen::id)
}

/// The window of a Codex screen shown, if one is.
fn codex_window(editor: &Editor) -> Option<vortex_view::ViewId> {
    editor
        .screens
        .iter()
        .filter(|screen| screen.kind == super::super::KIND)
        .find_map(|screen| editor.view_of(screen.id()))
}

/// The repository of the buffer (the current directory's without one).
fn buffer_root(editor: &Editor) -> PathBuf {
    let buffer = editor
        .tree
        .try_get(editor.tree.focus)
        .and_then(|view| editor.document(view.doc))
        .and_then(|doc| doc.path().map(Path::to_path_buf));
    super::super::root_of(buffer.as_deref())
}

/// Shows the Folio: in a split beside Codex when Codex is shown, else in its own window. With
/// `aside`, the focus stays where it is (a send from Codex). The Folio is made the first time.
pub fn show(editor: &mut Editor, aside: bool) -> ScreenId {
    if let Some(id) = screen_id(editor) {
        if editor.view_of(id).is_some() {
            if !aside {
                editor.show_screen(id);
            }
            return id;
        }
    }
    let root = session::root(editor).unwrap_or_else(|| buffer_root(editor));
    let lease = session::acquire_for(editor, &root, Owner::Folio);
    session::with(editor, |session| {
        session.folio.get_or_insert_with(FolioState::default);
    });
    let id = match screen_id(editor) {
        Some(id) => id,
        None => {
            editor.add_screen(Screen::new(KIND, "folio").with_state(FolioScreen::new(root, lease)))
        }
    };
    let placement = Placement::Split(Layout::Vertical);
    let from = editor.tree.focus;
    match codex_window(editor) {
        Some(codex) => {
            // beside Codex: split its window
            let top = editor.tree.top_of(codex);
            editor.tree.focus = top;
            let window = editor.open_screen_aside(id, placement);
            if aside {
                editor.tree.focus = from;
            } else {
                editor.focus(window);
            }
        }
        None if aside => {
            editor.open_screen_aside(id, placement);
        }
        None => {
            editor.open_screen(id, placement);
        }
    }
    id
}

/// Adds the nodes `ids` of the model, the first under the cursor; `story` on the first.
fn add(editor: &mut Editor, ids: &[NodeId], story: Option<Story>) -> anyhow::Result<()> {
    let added = session::with(editor, |session| -> anyhow::Result<()> {
        let Session {
            folio, map, model, ..
        } = session;
        let (Some(map), Some(model)) = (map.as_ref(), model.as_ref()) else {
            anyhow::bail!("Codex is still scanning the repository");
        };
        let mut graph_ids = Vec::new();
        for &id in ids {
            if model.is_only_offered(id) {
                anyhow::bail!("{} isn't used by the repository", model.node(id).name);
            }
            let Some(&graph_id) = map.to_graph.get(&id) else {
                anyhow::bail!("{} isn't in Codex's map yet", model.node(id).name);
            };
            if ItemKind::of(&map.graph, graph_id).is_none() {
                anyhow::bail!("Folios hold files, symbols and packages, not folders");
            }
            graph_ids.push(graph_id);
        }
        // with a server that is only starting, the story comes once it answers
        let mut later = None;
        if let Some(story) = story {
            let symbol = ids[0];
            if !matches!(
                model.node(symbol).kind,
                NodeKind::Type | NodeKind::Member { .. }
            ) || model.file_of(symbol).is_none()
            {
                anyhow::bail!("Only a symbol of the repository has {}", story.name());
            }
            let starting = model.file_of(symbol).is_some_and(|file| {
                let path = model.root.join(model.path(file));
                session::is_starting(editor, session.servers_started, &path)
            });
            if !answers(editor, model, symbol, story.ask()) {
                if !starting {
                    anyhow::bail!("No language server answers {} here", story.name());
                }
                later = model.file_of(symbol).map(|file| Pending {
                    file: model.root.join(model.path(file)),
                    at: None,
                    symbol: model.symbol_path(symbol),
                    story: Some(story),
                });
            }
        }
        let state = folio.get_or_insert_with(FolioState::default);
        if state.folio.add_all(&map.graph, &graph_ids) > 0 {
            state.version += 1;
        }
        state.cursor = graph_ids.first().map(|&id| map.graph.path(id));
        if later.is_some() {
            state.pending.extend(later);
        } else if let Some(story) = story {
            if !state.stories.contains(&(ids[0], story)) {
                state.stories.push((ids[0], story));
            }
        }
        Ok(())
    });
    match added {
        Some(result) => result?,
        None => anyhow::bail!("Codex hasn't opened in this editor"),
    }
    Ok(())
}

/// Sends the node `id` (a file, a symbol, a package or a part of one) to the Folio, which
/// shows beside Codex.
pub fn send(editor: &mut Editor, id: NodeId) -> anyhow::Result<()> {
    add(editor, &[id], None)?;
    show(editor, true);
    Ok(())
}

/// Sends both ends of a relation: the relation is drawn between them.
pub fn send_both(editor: &mut Editor, one: NodeId, other: NodeId) -> anyhow::Result<()> {
    add(editor, &[other, one], None)?;
    show(editor, true);
    Ok(())
}

/// Sends a symbol with its story: its users, callers, callees or implementations, as they
/// arrive.
pub fn send_story(editor: &mut Editor, symbol: NodeId, story: Story) -> anyhow::Result<()> {
    add(editor, &[symbol], Some(story))?;
    show(editor, true);
    Ok(())
}

/// Sends the buffer's file, or the symbol at its cursor (`symbol`), with a story maybe. Before
/// Codex knows the repository, it is added once it does.
pub fn send_buffer(editor: &mut Editor, symbol: bool, story: Option<Story>) -> anyhow::Result<()> {
    let (view, doc) = current_ref!(editor);
    let Some(path) = doc.path().map(Path::to_path_buf) else {
        anyhow::bail!("The buffer has no file");
    };
    let text = doc.text().slice(..);
    let cursor = doc.selection(view.id).primary().cursor(text);
    let line = text.char_to_line(cursor);
    let at = (line as u32, (cursor - text.line_to_char(line)) as u32);
    let at = (symbol || story.is_some()).then_some(at);
    let path = vortex_stdx::path::canonicalize(&path);
    show(editor, true);
    session::with(editor, |session| {
        let state = session.folio.get_or_insert_with(FolioState::default);
        state.pending.push(Pending {
            file: path,
            at,
            symbol: None,
            story,
        });
        state.version += 1;
    });
    Ok(())
}

/// Sends what a path names: a file of the repository, or a symbol by its path in Codex
/// (`src/auth.rs > Session > open`). What Codex hasn't read yet is added once it has.
pub fn send_path(editor: &mut Editor, path: &str) -> anyhow::Result<()> {
    let root = session::root(editor).unwrap_or_else(|| buffer_root(editor));
    let (name, symbol) = match path.split_once(" > ") {
        Some((name, symbol)) => (name.trim(), Some(symbol.trim().to_string())),
        None => (path, None),
    };
    // from the repository's root, as Codex names it, or the working directory
    let mut file = root.join(name);
    if !file.exists() {
        file = vortex_stdx::path::canonicalize(Path::new(name));
    }
    let node = session::with(editor, |session| {
        let (map, model) = (session.map.as_ref()?, session.model.as_ref()?);
        if let Some(id) = map.graph.find(path) {
            return map.to_model.get(&id).copied();
        }
        model.find(&file).filter(|_| symbol.is_none())
    })
    .flatten();
    if let Some(node) = node {
        return send(editor, node);
    }
    if !file.is_file() {
        anyhow::bail!("No such file: {name}");
    }
    if !file.starts_with(&root) {
        anyhow::bail!("Not in this repository: {name}");
    }
    show(editor, true);
    session::with(editor, |session| {
        let state = session.folio.get_or_insert_with(FolioState::default);
        state.pending.push(Pending {
            file,
            at: None,
            symbol,
            story: None,
        });
        state.version += 1;
    });
    Ok(())
}

/// Where the commands find what to send: Codex's cursor (and the other end of its relation)
/// when Codex is focused, the Folio's card when the Folio is.
enum From {
    Codex(NodeId, Option<NodeId>),
    Folio(Option<NodeId>),
    Buffer,
}

fn from(editor: &Editor) -> From {
    let Some(screen) = editor.focused_screen() else {
        return From::Buffer;
    };
    if let Some(codex) = screen.state::<super::super::Codex>() {
        let (cursor, focus) = codex.folio_target();
        From::Codex(cursor, focus)
    } else if screen.kind == KIND {
        let folio = screen.state::<FolioScreen>();
        From::Folio(folio.and_then(|folio| folio.cursor_node(editor)))
    } else {
        From::Buffer
    }
}

/// `:folio-add [path]`: the path's file or symbol; without one, Codex's cursor's item, or the
/// buffer's symbol under the cursor (its file outside any symbol).
pub fn command_add(editor: &mut Editor, path: Option<&str>) -> anyhow::Result<()> {
    if let Some(path) = path {
        return send_path(editor, path);
    }
    match from(editor) {
        From::Codex(cursor, _) => send(editor, cursor),
        From::Folio(_) => anyhow::bail!("Name what to add: it is on the Folio already"),
        From::Buffer => send_buffer(editor, true, None),
    }
}

/// `:folio-both`: Codex's cursor's entry of the Bibliography and the node it is an entry of.
pub fn command_both(editor: &mut Editor) -> anyhow::Result<()> {
    match from(editor) {
        From::Codex(cursor, Some(focus)) => send_both(editor, focus, cursor),
        _ => anyhow::bail!("Not a relation: put Codex's cursor on an entry of the Bibliography"),
    }
}

/// `:folio-story <users|callers|callees|implementations>`: Codex's cursor's symbol, the
/// Folio's card, or the buffer's symbol under the cursor, with its story.
pub fn command_story(editor: &mut Editor, name: &str) -> anyhow::Result<()> {
    let Some(story) = Story::parse(name) else {
        anyhow::bail!("Not a story: {name} (users, callers, callees or implementations)");
    };
    match from(editor) {
        From::Codex(cursor, _) => send_story(editor, cursor, story),
        From::Folio(Some(card)) => send_story(editor, card, story),
        From::Folio(None) => anyhow::bail!("Nothing on the Folio"),
        From::Buffer => send_buffer(editor, true, Some(story)),
    }
}

/// `d`: takes the cursor's card off; the cursor goes to the next one.
pub(super) fn remove_cursor(editor: &Editor) {
    session::with(editor, |session| {
        let state = session.folio.as_mut()?;
        let at = state.cursor_index()?;
        let path = state.folio.items.get(at)?.path.clone();
        state.folio.remove(&path);
        state.version += 1;
        let next = at.min(state.folio.len().saturating_sub(1));
        state.cursor = state.folio.items.get(next).map(|item| item.path.clone());
        Some(())
    });
}

/// `D`, `:folio-clear`: nothing on the Folio, nothing coming in. What it held is kept for `u`
/// (clearing an empty Folio keeps the one cleared before).
pub fn clear(editor: &Editor) {
    session::with(editor, |session| {
        if let Some(state) = session.folio.as_mut() {
            if !state.folio.is_empty() {
                state.cleared = Some(Cleared {
                    folio: std::mem::take(&mut state.folio),
                    cursor: state.cursor.take(),
                    scroll: state.scroll,
                });
            }
            state.folio.clear();
            state.stories.clear();
            state.pending.clear();
            state.cursor = None;
            state.scroll = (0, 0);
            state.version += 1;
        }
    });
}

/// `u`, `:folio-restore`: the Folio as it was before the last clear, cards, places, cursor and
/// scroll. What is on it now, if anything, takes the cleared one's place, so `u` again comes back
/// to it; the stories that were still coming in when it was cleared don't start again.
pub fn restore(editor: &Editor) -> anyhow::Result<()> {
    session::with(editor, |session| {
        let state = session.folio.as_mut()?;
        let cleared = state.cleared.take()?;
        let now = Cleared {
            folio: std::mem::replace(&mut state.folio, cleared.folio),
            cursor: std::mem::replace(&mut state.cursor, cleared.cursor),
            scroll: std::mem::replace(&mut state.scroll, cleared.scroll),
        };
        state.cleared = (!now.folio.is_empty()).then_some(now);
        state.stories.clear();
        state.pending.clear();
        state.version += 1;
        Some(())
    })
    .flatten()
    .ok_or_else(|| anyhow::anyhow!("No cleared Folio to bring back"))
}

/// `:folio-remove`: the Folio's cursor's card, or the card of `path`.
pub fn remove(editor: &Editor, path: Option<&str>) -> anyhow::Result<()> {
    let Some(path) = path else {
        remove_cursor(editor);
        return Ok(());
    };
    let removed = session::with(editor, |session| {
        let state = session.folio.as_mut()?;
        let found = state
            .folio
            .items
            .iter()
            .find(|item| item.path == path || item.path.ends_with(path))?
            .path
            .clone();
        state.folio.remove(&found);
        state.version += 1;
        Some(())
    })
    .flatten();
    removed.ok_or_else(|| anyhow::anyhow!("No card on the Folio is {path}"))
}

/// `Enter` on a card: the file in the window Codex covers (Codex closes, kept in its history
/// for `ga`), else in the window for documents.
pub fn open_item(editor: &mut Editor, path: &Path, line: Option<usize>) {
    match codex_window(editor) {
        Some(view) if editor.tree.under(view).is_some() => {
            editor.focus(view);
            crate::screens::close(editor, view);
        }
        _ => {
            if let Some(view) = editor.document_view() {
                editor.focus(view);
            }
        }
    }
    super::super::open_file(editor, path, line);
}

/// `i` on a card: Codex's Index at the card's node, the cursor on it (recorded for `ga`);
/// Codex opens if it isn't.
pub fn show_in_index(editor: &mut Editor, node: NodeId) -> anyhow::Result<()> {
    if let Some(view) = codex_window(editor) {
        let screen = editor.tree.screen_view(view).map(|view| view.screen);
        if let Some(screen) = screen {
            crate::screens::with_state::<super::super::Codex, _>(
                editor,
                screen,
                |codex, editor| codex.go_to(editor, node),
            );
            let top = editor.tree.top_of(view);
            editor.focus(top);
            return Ok(());
        }
    }
    let target = session::with(editor, |session| {
        let model = session.model.as_ref()?;
        let item = model.node(node);
        let path = model.root.join(model.path(node));
        Some(match item.kind {
            NodeKind::Dependency => super::super::Target::Package {
                name: item.name.clone(),
                file: None,
            },
            NodeKind::Type | NodeKind::Member { .. } if model.file_of(node).is_some() => {
                let file = model.root.join(model.path(model.file_of(node)?));
                super::super::Target::Place {
                    file,
                    at: item.span.map_or((0, 0), |span| span.start),
                }
            }
            _ => super::super::Target::Path(path),
        })
    })
    .flatten();
    let Some(target) = target else {
        anyhow::bail!("Codex doesn't know this card now");
    };
    // over the window for documents, not over the Folio
    if let Some(view) = editor.document_view() {
        editor.focus(view);
    }
    super::super::open(editor, target)
}
