//! Codex's spike screen (this fork, hidden): `:codex-spike` draws the prototype map of the
//! repository around the current file, at the closest zoom; `+` `-` step through the zoom
//! levels, `h` `j` `k` `l` pan, `Esc` or `q` closes. It exists to look at real output; the
//! product (keys, navigation, notes) comes next (FORK.md, "Codex (design)").
//!
//! - Opening starts one task: it scans the repository (folders, files, lines of code) off the
//!   editor's thread, then asks the file's language server, in order, for the file's symbols
//!   and their calls, the imports of the file's folder, then the rest of the repository's
//!   imports (capped). Everything arrives as messages, drawn as it comes.
//! - Files the editor doesn't have open are opened on the server as temporary documents (closed
//!   once asked, their diagnostics dropped); the editor's buffers are never touched.
//! - Closing the screen drops its state, which aborts the task: its requests are cancelled and
//!   its documents closed. Nothing is kept and nothing is written.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tui::buffer::Buffer as Surface;
use vortex_codex::lsp as asks;
use vortex_codex::model::{Changed, EdgeKind, Model, Request, Source, Update};
use vortex_codex_layout::{Class, Graph, Layout, Level, Options};
use vortex_core::syntax::Loader;
use vortex_core::Rope;
use vortex_lsp::{lsp, Client, HiddenDocuments};
use vortex_view::{
    graphics::Rect,
    input::KeyEvent,
    keyboard::KeyCode,
    screen::{Placement, Screen, ScreenKind},
    Editor,
};

use crate::api::temp::TempDocument;

/// At most this many files beyond the focus's folder have their imports resolved.
const REPO_FILES: usize = 2000;

/// What the task sends the screen.
enum Message {
    /// The repository, scanned.
    Scanned(Model),
    Update(Update),
    /// What the task is doing now, for the header.
    Stage(String),
}

/// The state of a Codex spike screen.
pub struct CodexSpike {
    /// `None` until the scan is done.
    map: Option<Map>,
    focus: PathBuf,
    level: Level,
    pan: (i32, i32),
    messages: UnboundedReceiver<Message>,
    task: tokio::task::JoinHandle<()>,
    stage: String,
    opened: Instant,
}

struct Map {
    model: Model,
    graph: Graph,
    layout: Layout,
}

impl Map {
    fn new(model: Model) -> Self {
        let (graph, _) = model.graph();
        let layout = vortex_codex_layout::layout(&graph);
        Self {
            model,
            graph,
            layout,
        }
    }
}

impl Drop for CodexSpike {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Opens the spike screen over the current window, around its file.
pub fn open(editor: &mut Editor) -> anyhow::Result<()> {
    let doc = doc!(editor);
    let Some(path) = doc.path().map(Path::to_path_buf) else {
        anyhow::bail!("the buffer has no file");
    };
    let doc_id = doc.id();
    // the first server of the buffer that lists symbols, if any: without one the map has its
    // boxes and no edges
    let client = doc
        .language_servers()
        .find(|client| client.capabilities().document_symbol_provider.is_some())
        .and_then(|client| editor.language_servers.get_by_id(client.id()))
        .cloned();
    let text = doc.text().clone();
    let root = vortex_loader::find_workspace_in(&path).0;
    let focus = path.strip_prefix(&root).unwrap_or(&path).to_path_buf();
    let (sender, messages) = unbounded_channel();
    let gather = Gather {
        client,
        hidden: editor.language_servers.hidden_documents.clone(),
        loader: editor.syn_loader.load_full(),
        root,
        open_in_editor: editor
            .documents()
            .filter_map(|doc| doc.path().map(Path::to_path_buf))
            .collect(),
        sender,
    };
    let task = tokio::spawn(gather.run(path.clone(), text));
    let state = CodexSpike {
        map: None,
        focus,
        level: Level::File,
        pan: (0, 0),
        messages,
        task,
        stage: "scanning".into(),
        opened: Instant::now(),
    };
    let name = format!(
        "codex {}",
        path.file_name().unwrap_or_default().to_string_lossy()
    );
    let id = editor.add_screen(
        Screen::new(ScreenKind::Codex, name)
            .with_state(state)
            .with_source(Some(doc_id)),
    );
    editor.open_screen(id, Placement::Cover);
    Ok(())
}

impl CodexSpike {
    /// Takes the messages that arrived; the layout is made again only when nodes changed (a
    /// file's symbols: files and folders never move).
    fn drain(&mut self) {
        let mut graph = false;
        let mut layout = false;
        while let Ok(message) = self.messages.try_recv() {
            match message {
                Message::Scanned(model) => self.map = Some(Map::new(model)),
                Message::Stage(stage) => self.stage = stage,
                Message::Update(update) => {
                    let Some(map) = &mut self.map else {
                        continue;
                    };
                    match map.model.apply(update) {
                        Changed::Nodes => {
                            graph = true;
                            layout = true;
                        }
                        Changed::Edges => graph = true,
                        Changed::Nothing => {}
                    }
                }
            }
        }
        if let Some(map) = self.map.as_mut().filter(|_| graph) {
            map.graph = map.model.graph().0;
            if layout {
                map.layout = vortex_codex_layout::layout(&map.graph);
            }
        }
    }

    pub fn render(&mut self, editor: &Editor, area: Rect, surface: &mut Surface) {
        self.drain();
        if area.height < 3 || area.width < 10 {
            return;
        }
        let theme = &editor.theme;
        let elapsed = self.opened.elapsed().as_secs();
        let Some(map) = &self.map else {
            let text = format!("{} ({elapsed} s)", self.stage);
            surface.set_stringn(
                area.x,
                area.y,
                &text,
                area.width as usize,
                theme.get("ui.text.inactive"),
            );
            return;
        };
        let focus = map
            .graph
            .find(&self.focus.to_string_lossy())
            .unwrap_or(Graph::ROOT);
        let mut options = Options::new(area.width as usize, area.height as usize - 1);
        options.pan = self.pan;
        let drawing =
            vortex_codex_layout::render(&map.graph, &map.layout, focus, self.level, &options);
        let header = format!(
            "{} | {} ({elapsed} s)",
            drawing.summary.header(),
            self.stage
        );
        surface.set_stringn(
            area.x,
            area.y,
            &header,
            area.width as usize,
            theme.get("ui.text.inactive"),
        );
        let style = |class: Class| match class {
            Class::Blank => theme.get("ui.background"),
            Class::Region => theme.get("ui.virtual.indent-guide"),
            Class::Box => theme.get("ui.text"),
            Class::Member => theme.get("function"),
            Class::Focus => theme.get("keyword"),
            Class::Name => theme.get("ui.text"),
            Class::FocusName => theme.get("markup.heading"),
            Class::Edge => theme.get("type"),
            Class::Arrow => theme.get("operator"),
            Class::Count => theme.get("constant.numeric"),
            Class::Note => theme.get("comment"),
        };
        let canvas = &drawing.canvas;
        for y in 0..canvas.height.min(area.height as usize - 1) {
            for x in 0..canvas.width.min(area.width as usize) {
                let cell = canvas.get(x, y);
                if cell.ch == ' ' {
                    continue;
                }
                let at = (area.x + x as u16, area.y + 1 + y as u16);
                surface[at].set_char(cell.ch).set_style(style(cell.class));
            }
        }
    }

    /// `+` `-` change the level, `h` `j` `k` `l` pan. Returns whether it took the key.
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        use vortex_view::keyboard::KeyModifiers;
        if !key.modifiers.difference(KeyModifiers::SHIFT).is_empty() {
            return false;
        }
        let step = 8;
        match key.code {
            KeyCode::Char('+' | '=') => {
                self.level = self.level.zoom_in();
                self.pan = (0, 0);
            }
            KeyCode::Char('-') => {
                self.level = self.level.zoom_out();
                self.pan = (0, 0);
            }
            KeyCode::Char('h') => self.pan.0 -= step,
            KeyCode::Char('l') => self.pan.0 += step,
            KeyCode::Char('k') => self.pan.1 -= step / 2,
            KeyCode::Char('j') => self.pan.1 += step / 2,
            _ => return false,
        }
        true
    }

    /// The right of the statusline: the level.
    pub fn status(&self) -> String {
        self.level.label().to_string()
    }

    /// The level shown, for tests.
    pub fn level(&self) -> Level {
        self.level
    }
}

/// The task: the scan, then the server's answers in the order the map needs them.
struct Gather {
    client: Option<Arc<Client>>,
    hidden: HiddenDocuments,
    loader: Arc<Loader>,
    root: PathBuf,
    open_in_editor: HashSet<PathBuf>,
    sender: UnboundedSender<Message>,
}

impl Gather {
    fn send(&self, message: Message) {
        let _ = self.sender.send(message);
        vortex_event::request_redraw();
    }

    fn language_id(&self, path: &Path) -> String {
        self.loader
            .language_for_filename(path)
            .map(|language| {
                let config = self.loader.language(language).config();
                config
                    .language_server_language_id
                    .clone()
                    .unwrap_or_else(|| config.language_id.clone())
            })
            .unwrap_or_default()
    }

    /// The file's text, and its document opened on the server unless the editor has it.
    async fn open(
        &self,
        client: &Arc<Client>,
        path: &Path,
    ) -> Option<(lsp::Url, Rope, Option<TempDocument>)> {
        let uri = lsp::Url::from_file_path(path).ok()?;
        let text = tokio::fs::read_to_string(path).await.ok()?;
        let rope = Rope::from(text.as_str());
        if self.open_in_editor.contains(path) {
            return Some((uri, rope, None));
        }
        let document = TempDocument::open(
            client,
            &self.hidden,
            uri.clone(),
            self.language_id(path),
            &text,
        );
        Some((uri, rope, Some(document)))
    }

    fn config(
        &self,
        path: &Path,
    ) -> Option<Arc<vortex_core::syntax::config::LanguageConfiguration>> {
        let language = self.loader.language_for_filename(path)?;
        Some(self.loader.language(language).config().clone())
    }

    async fn imports(&self, client: &Arc<Client>, path: &Path, generation: u64) {
        let Some(config) = self.config(path) else {
            return;
        };
        let Some((uri, rope, _document)) = self.open(client, path).await else {
            return;
        };
        let encoding = client.offset_encoding();
        let Some(sites) = vortex_codex::syntax::sites(&self.loader, path, &rope, encoding) else {
            return;
        };
        let start = Instant::now();
        let update =
            match asks::imports(client, &self.root, &uri, &sites.imports, &config.roots).await {
                Ok(found) => Update::Edges {
                    file: path.to_path_buf(),
                    generation,
                    request: Request::Imports,
                    kind: EdgeKind::Imports,
                    source: Source::Definition,
                    found,
                    took: start.elapsed(),
                },
                Err(error) => Update::Failed {
                    file: path.to_path_buf(),
                    generation,
                    request: Request::Imports,
                    error: error.to_string(),
                },
            };
        self.send(Message::Update(update));
    }

    async fn run(self, focus: PathBuf, text: Rope) {
        // 1. the repository (a disk walk, off the editor's thread)
        let (root, loader) = (self.root.clone(), self.loader.clone());
        let Ok(mut model) =
            tokio::task::spawn_blocking(move || vortex_codex::scan::scan(&root, &loader)).await
        else {
            return;
        };
        // the generations the answers carry (nothing is invalidated while the spike is open)
        let ask = |model: &mut Model, path: &Path, request| {
            model.file(path).map(|id| model.ask(id, request))
        };
        let symbols_generation = ask(&mut model, &focus, Request::Symbols);
        let calls_generation = ask(&mut model, &focus, Request::Calls);
        let language = self.loader.language_for_filename(&focus);
        let folder = focus.parent().map(Path::to_path_buf);
        let mut near = Vec::new();
        let mut far = Vec::new();
        let files: Vec<_> = model.files().collect();
        for id in files {
            let path = self.root.join(model.path(id));
            if language.is_none() || self.loader.language_for_filename(&path) != language {
                continue;
            }
            if path.parent() == folder.as_deref() {
                near.push((path, model.ask(id, Request::Imports)));
            } else if far.len() < REPO_FILES {
                far.push((path, model.ask(id, Request::Imports)));
            }
        }
        self.send(Message::Scanned(model));
        let Some(client) = self.client.clone() else {
            self.send(Message::Stage("no language server: no edges".into()));
            return;
        };

        // 2. the focus's symbols and calls
        let encoding = client.offset_encoding();
        let Ok(uri) = lsp::Url::from_file_path(&focus) else {
            return;
        };
        self.send(Message::Stage("symbols".into()));
        let start = Instant::now();
        let symbols = match asks::document_symbols(&client, &uri).await {
            Ok(symbols) => symbols,
            Err(error) => {
                self.send(Message::Stage(format!("symbols failed: {error}")));
                Vec::new()
            }
        };
        if let Some(generation) = symbols_generation {
            self.send(Message::Update(Update::Symbols {
                file: focus.clone(),
                generation,
                symbols: symbols.clone(),
                took: start.elapsed(),
            }));
        }
        if let (true, Some(generation), Some(config)) = (
            asks::supports(&client, asks::Ask::CallHierarchy),
            calls_generation,
            self.config(&focus),
        ) {
            self.send(Message::Stage("calls".into()));
            let sites = vortex_codex::syntax::sites(&self.loader, &focus, &text, encoding)
                .unwrap_or_default();
            let start = Instant::now();
            let update = match asks::calls(
                &client,
                &self.root,
                &uri,
                &symbols,
                &sites.calls,
                &config.roots,
            )
            .await
            {
                Ok(found) => Update::Edges {
                    file: focus.clone(),
                    generation,
                    request: Request::Calls,
                    kind: EdgeKind::Calls,
                    source: Source::CallHierarchy,
                    found,
                    took: start.elapsed(),
                },
                Err(error) => Update::Failed {
                    file: focus.clone(),
                    generation,
                    request: Request::Calls,
                    error: error.to_string(),
                },
            };
            self.send(Message::Update(update));
        }

        // 3. the imports of the focus's folder, then of the rest (the focus's language only)
        let total = near.len() + far.len();
        for (done, (path, generation)) in near.iter().chain(far.iter()).enumerate() {
            if done % 10 == 0 {
                self.send(Message::Stage(format!("imports {done}/{total}")));
            }
            self.imports(&client, path, *generation).await;
        }
        self.send(Message::Stage(format!("imports of {total} files")));
    }
}

/// The Mermaid source of what a drawing shows (its named nodes, folders as subgraphs, and its
/// edges with their labels), to draw the same graph with the Mermaid renderer and compare.
pub fn mermaid_source(graph: &Graph, drawing: &vortex_codex_layout::Drawing) -> String {
    use std::fmt::Write;
    // the named nodes, and the ends of the edges drawn (an edge can end on a box too small to
    // carry its name: Mermaid gets the name anyway)
    let mut shown: Vec<vortex_codex_layout::NodeId> = drawing.named.clone();
    for (from, to, _) in &drawing.lines {
        shown.extend([*from, *to]);
    }
    let mut seen = HashSet::new();
    shown.retain(|id| seen.insert(*id));
    let named: HashSet<vortex_codex_layout::NodeId> = shown.iter().copied().collect();
    let parent_of = |id: vortex_codex_layout::NodeId| {
        graph
            .ancestors(id)
            .skip(1)
            .find(|ancestor| named.contains(ancestor))
    };
    let mut source = String::from("flowchart LR\n");
    fn write_node(
        graph: &Graph,
        id: vortex_codex_layout::NodeId,
        children: &std::collections::BTreeMap<
            Option<vortex_codex_layout::NodeId>,
            Vec<vortex_codex_layout::NodeId>,
        >,
        depth: usize,
        source: &mut String,
    ) {
        let indent = "  ".repeat(depth);
        let name = graph.node(id).name.replace('"', "'");
        match children.get(&Some(id)) {
            Some(inner) => {
                let _ = writeln!(source, "{indent}subgraph n{}[\"{name}/\"]", id.0);
                for &child in inner {
                    write_node(graph, child, children, depth + 1, source);
                }
                let _ = writeln!(source, "{indent}end");
            }
            None => {
                let _ = writeln!(source, "{indent}n{}[\"{name}\"]", id.0);
            }
        }
    }
    let mut children: std::collections::BTreeMap<_, Vec<_>> = std::collections::BTreeMap::new();
    for &id in &shown {
        if id != Graph::ROOT {
            children.entry(parent_of(id)).or_default().push(id);
        }
    }
    for &id in children.get(&None).cloned().unwrap_or_default().iter() {
        write_node(graph, id, &children, 1, &mut source);
    }
    for (from, to, label) in &drawing.lines {
        let _ = writeln!(source, "  n{} -->|{label}| n{}", from.0, to.0);
    }
    source
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The map's drawings of Vortex next to the Mermaid renderer's drawings of the same nodes
    /// and edges, committed beside the map's snapshots (`UPDATE_SNAPSHOTS=1` writes them again).
    #[test]
    fn mermaid_draws_the_same_graphs() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../vortex-codex-layout/tests");
        let text = std::fs::read_to_string(dir.join("fixtures/vortex.graph")).unwrap();
        let graph = Graph::parse(&text).unwrap();
        let layout = vortex_codex_layout::layout(&graph);
        let cases = [
            ("load", "vortex-term/src/api/load.rs", Level::Folder),
            ("load", "vortex-term/src/api/load.rs", Level::Neighborhood),
            ("load", "vortex-term/src/api/load.rs", Level::File),
            ("editor", "vortex-view/src/editor.rs", Level::Repo),
        ];
        let mut failures = Vec::new();
        for (name, focus, level) in cases {
            let focus = graph.find(focus).unwrap();
            let drawing =
                vortex_codex_layout::render(&graph, &layout, focus, level, &Options::new(160, 48));
            let source = mermaid_source(&graph, &drawing);
            let start = Instant::now();
            let drawn = match crate::diagram::mermaid(&source, 160, &Default::default()) {
                Ok(lines) => lines
                    .iter()
                    .map(|line| {
                        let text: String = line.iter().map(|(text, _)| text.as_str()).collect();
                        text.trim_end().to_string()
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
                Err(error) => format!("(the Mermaid renderer refused it: {error})"),
            };
            println!(
                "{name}-{}: {} nodes, {} edges, Mermaid in {:.1} ms, {} lines",
                level.label(),
                drawing.named.len(),
                drawing.lines.len(),
                start.elapsed().as_secs_f64() * 1000.0,
                drawn.lines().count()
            );
            let snapshot = format!("{source}\n---\n{drawn}\n");
            let path = dir.join(format!("snapshots/mermaid-{name}-{}.txt", level.label()));
            if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
                std::fs::write(&path, &snapshot).unwrap();
            } else if std::fs::read_to_string(&path).unwrap_or_default() != snapshot {
                failures.push(path.display().to_string());
            }
        }
        assert!(
            failures.is_empty(),
            "{failures:?} differ (UPDATE_SNAPSHOTS=1)"
        );
    }
}
