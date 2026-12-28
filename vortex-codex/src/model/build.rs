//! Building the model: the tree of folders and files, scanned folders, and the stamps on disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vortex_codex_layout::SymbolKind;

use crate::rules::Rules;
use crate::scan::Counts;

use super::{FileState, History, Model, Nested, Node, NodeId, NodeKind, Stamp};

impl Model {
    pub fn new(root: PathBuf) -> Self {
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self {
            root,
            nodes: vec![Node {
                kind: NodeKind::Repo,
                name,
                parent: None,
                children: Vec::new(),
                lines: 0,
                span: None,
                name_at: None,
                detail: None,
                public: None,
                bytes: 0,
                incomplete: None,
                gone: false,
                nested: Nested::No,
                sites: None,
                entry: false,
                interface: false,
                what: SymbolKind::Unknown,
                branches: None,
                aside: false,
                tests: 0,
            }],
            edges: Vec::new(),
            edge_index: None,
            by_path: HashMap::new(),
            dependencies: HashMap::new(),
            files: HashMap::new(),
            stamps: HashMap::new(),
            calls_known: Default::default(),
            callers_known: Default::default(),
            callers_failed: Default::default(),
            calls_failed: Default::default(),
            round: 0,
            callers_pending: HashMap::new(),
            parts: HashMap::new(),
            part_places: HashMap::new(),
            offers: HashMap::new(),
            offered: HashMap::new(),
            related: HashMap::new(),
            history: History::NotAsked,
            coupled: HashMap::new(),
            commits: HashMap::new(),
            recent: HashMap::new(),
            touched: HashMap::new(),
            rules: Default::default(),
            generated: Default::default(),
        }
    }

    pub const ROOT: NodeId = NodeId(0);

    pub(super) fn push(
        &mut self,
        parent: NodeId,
        kind: NodeKind,
        name: &str,
        lines: u32,
    ) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(Node {
            kind,
            name: name.to_string(),
            parent: Some(parent),
            children: Vec::new(),
            lines,
            span: None,
            name_at: None,
            detail: None,
            public: None,
            bytes: 0,
            incomplete: None,
            gone: false,
            nested: Nested::No,
            sites: None,
            entry: false,
            interface: false,
            what: SymbolKind::Unknown,
            branches: None,
            aside: false,
            tests: 0,
        });
        self.nodes[parent.index()].children.push(id);
        id
    }

    pub(super) fn relative<'a>(&self, path: &'a Path) -> &'a Path {
        path.strip_prefix(&self.root).unwrap_or(path)
    }

    fn folder(&mut self, path: &Path) -> NodeId {
        if path.as_os_str().is_empty() {
            return Self::ROOT;
        }
        if let Some(&id) = self.by_path.get(path) {
            return id;
        }
        let parent = self.folder(path.parent().unwrap_or(Path::new("")));
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let id = self.push(parent, NodeKind::Folder, &name, 0);
        self.nodes[id.index()].aside = self.rules.matches(path, true);
        self.by_path.insert(path.to_path_buf(), id);
        id
    }

    /// Adds a file (a path under the root, or relative to it) with its lines of code.
    pub fn add_file(
        &mut self,
        path: &Path,
        language: Option<String>,
        code: bool,
        lines: u32,
    ) -> NodeId {
        let path = self.relative(path).to_path_buf();
        if let Some(&id) = self.by_path.get(&path) {
            if !self.nodes[id.index()].gone {
                return id;
            }
        }
        let parent = self.folder(path.parent().unwrap_or(Path::new("")));
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let id = self.push(
            parent,
            NodeKind::File { language, code },
            &name,
            if code { lines } else { 0 },
        );
        self.nodes[id.index()].aside = self.rules.matches(&path, false);
        self.by_path.insert(path, id);
        self.files.insert(id, FileState::default());
        id
    }

    /// Whether `file` stands aside: by its path, with a folder it is in, or as generated.
    pub fn stands_aside(&self, file: NodeId) -> bool {
        let mut up = std::iter::successors(Some(file), |&id| self.node(id).parent);
        up.any(|id| self.node(id).aside) || self.generated.contains(&file)
    }

    /// The files, as paths on disk, that git's attributes call generated or vendored. Returns
    /// whether they weren't those already.
    pub fn set_generated(&mut self, files: &[PathBuf]) -> bool {
        let generated = files.iter().filter_map(|path| self.file(path)).collect();
        let before = std::mem::replace(&mut self.generated, generated);
        before != self.generated
    }

    /// Which files and folders stand aside from now on, by their paths. Returns whether the rules
    /// are others than before.
    pub fn set_rules(&mut self, rules: &Arc<Rules>) -> bool {
        if self.rules == *rules {
            return false;
        }
        self.rules = rules.clone();
        // a great many paths against a few dozen patterns, before the first map: on all cores
        let paths: Vec<(&PathBuf, NodeId)> = self.by_path.iter().map(|(p, &id)| (p, id)).collect();
        let threads = std::thread::available_parallelism().map_or(1, |threads| threads.get());
        let share = paths.len().div_ceil(threads).max(1000);
        let nodes = &self.nodes;
        let asides = std::thread::scope(|scope| {
            let look = |paths: &[(&PathBuf, NodeId)]| -> Vec<(NodeId, bool)> {
                let is_folder = |id: NodeId| matches!(nodes[id.index()].kind, NodeKind::Folder);
                let aside =
                    |&(path, id): &(&PathBuf, NodeId)| (id, rules.matches(path, is_folder(id)));
                paths.iter().map(aside).collect()
            };
            let mut shares = paths.chunks(share);
            let first = shares.next().unwrap_or_default();
            let others: Vec<_> = shares
                .map(|share| scope.spawn(move || look(share)))
                .collect();
            let mut asides = look(first);
            for other in others {
                asides.extend(other.join().expect("matching patterns doesn't panic"));
            }
            asides
        });
        for (id, aside) in asides {
            self.nodes[id.index()].aside = aside;
        }
        true
    }

    /// Adds a folder holding another repository (a path under the root, or relative to it),
    /// its contents not scanned.
    pub fn add_nested(&mut self, path: &Path) -> NodeId {
        let path = self.relative(path).to_path_buf();
        let id = self.folder(&path);
        if self.nodes[id.index()].nested == Nested::No && self.nodes[id.index()].children.is_empty()
        {
            self.nodes[id.index()].nested = Nested::Unscanned;
        }
        id
    }

    /// Marks a nested repository's contents scanned.
    pub fn set_scanned(&mut self, id: NodeId) {
        if self.nodes[id.index()].nested == Nested::Unscanned {
            self.nodes[id.index()].nested = Nested::Scanned;
        }
    }

    /// The nested repositories whose contents are scanned, as paths on disk (a walk of the
    /// disk goes into these, and stops at the others).
    pub fn scanned_nested(&self) -> std::collections::HashSet<PathBuf> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.nested == Nested::Scanned && !node.gone)
            .map(|(index, _)| self.root.join(self.path(NodeId(index as u32))))
            .collect()
    }

    /// The unscanned nested repository holding `path` (under the root, or relative to it), if
    /// any: what to scan for Codex to show it.
    pub fn unscanned_holding(&self, path: &Path) -> Option<NodeId> {
        let relative = self.relative(path);
        relative.ancestors().find_map(|folder| {
            let &id = self.by_path.get(folder)?;
            (self.nodes[id.index()].nested == Nested::Unscanned).then_some(id)
        })
    }

    /// Records a file's stamp (its size shows on the map for files without lines of code).
    pub fn set_stamp(&mut self, file: NodeId, stamp: Stamp) {
        self.nodes[file.index()].bytes = stamp.bytes;
        self.stamps.insert(file, stamp);
    }

    /// Records what was counted in a code file (see [`Node::sites`]).
    pub fn set_counted(&mut self, file: NodeId, counted: Counts) {
        let node = &mut self.nodes[file.index()];
        node.entry = counted.entry;
        node.sites = Some(counted.imports);
        node.tests = counted.tests;
    }

    /// The code files whose import sites are not counted yet, as paths on disk. The longest come
    /// last: hundreds of megabytes of tables that a tool wrote don't hold up the code.
    pub fn uncounted(&self) -> Vec<PathBuf> {
        const LONG: u32 = 10_000;
        let mut files: Vec<NodeId> = self
            .files()
            .filter(|&id| {
                let node = &self.nodes[id.index()];
                matches!(node.kind, NodeKind::File { code: true, .. }) && node.sites.is_none()
            })
            .collect();
        files.sort_by_key(|&id| self.node(id).lines > LONG);
        let path = |id| self.root.join(self.path(id));
        files.into_iter().map(path).collect()
    }

    pub fn stamp(&self, file: NodeId) -> Option<Stamp> {
        self.stamps.get(&file).copied()
    }
}
