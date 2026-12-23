//! Building the model: the tree of folders and files, scanned folders, and the stamps on disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use vortex_codex_layout::SymbolKind;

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
                detail: None,
                public: None,
                bytes: 0,
                incomplete: None,
                gone: false,
                nested: Nested::No,
                sites: None,
                interface: false,
                what: SymbolKind::Unknown,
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
            detail: None,
            public: None,
            bytes: 0,
            incomplete: None,
            gone: false,
            nested: Nested::No,
            sites: None,
            interface: false,
            what: SymbolKind::Unknown,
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
        self.by_path.insert(path, id);
        self.files.insert(id, FileState::default());
        id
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

    /// Records a code file's import sites (see [`Node::sites`]).
    pub fn set_sites(&mut self, file: NodeId, sites: u32) {
        self.nodes[file.index()].sites = Some(sites);
    }

    /// The code files whose import sites are not counted yet, as paths on disk.
    pub fn uncounted(&self) -> Vec<PathBuf> {
        self.files()
            .filter(|&id| {
                let node = &self.nodes[id.index()];
                matches!(node.kind, NodeKind::File { code: true, .. }) && node.sites.is_none()
            })
            .map(|id| self.root.join(self.path(id)))
            .collect()
    }

    pub fn stamp(&self, file: NodeId) -> Option<Stamp> {
        self.stamps.get(&file).copied()
    }
}
