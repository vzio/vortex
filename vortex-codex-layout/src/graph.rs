//! The map's input: a tree of nodes (the repository, its folders, files, types and members, plus
//! dependencies) and weighted edges between any two of them. Built by `vortex-codex` from what
//! the code and the language servers say; here it is plain data.
//!
//! Folders and files are named by their path from the repository's root (`a/b/c.rs`), which is
//! also their order on the map; types and members keep the order they were added in (the
//! file's).

use std::collections::HashMap;
use std::fmt::Write as _;

/// A node's index in its [`Graph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u32);

impl NodeId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What a node is: the levels of the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Repo,
    Folder,
    File,
    /// A struct, class, trait, interface, enum, impl block: a container of members.
    Type,
    /// A function, method, constant, field.
    Member,
    /// A package the code uses, attached to the files that use it.
    Dependency,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Repo => "repo",
            Kind::Folder => "folder",
            Kind::File => "file",
            Kind::Type => "type",
            Kind::Member => "member",
            Kind::Dependency => "dependency",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "repo" => Kind::Repo,
            "folder" => Kind::Folder,
            "file" => Kind::File,
            "type" => Kind::Type,
            "member" => Kind::Member,
            "dependency" => Kind::Dependency,
            _ => return None,
        })
    }

    /// Folders and files are regions and cities: laid out by path, the same whatever the code in
    /// them says. Types and members are laid out inside their file.
    pub fn is_inside_file(self) -> bool {
        matches!(self, Kind::Type | Kind::Member)
    }
}

/// What an edge says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EdgeKind {
    /// A file imports another (or something in it).
    Imports,
    /// A function calls another.
    Calls,
    /// A symbol is referred to (a type in a signature).
    References,
    /// A type implements or extends another.
    Implements,
    /// A file changes in the same commits as another (change coupling, from the history): its
    /// count is the commits they shared.
    ChangesWith,
    /// A symbol's definition is elsewhere (a re-export).
    Definition,
    /// A symbol's type is defined there.
    TypeDefinition,
    /// A call of something with the name of a function, that may be of it: only the name says so.
    Named,
}

impl EdgeKind {
    pub const ALL: [EdgeKind; 8] = [
        EdgeKind::Imports,
        EdgeKind::Calls,
        EdgeKind::References,
        EdgeKind::Implements,
        EdgeKind::ChangesWith,
        EdgeKind::Definition,
        EdgeKind::TypeDefinition,
        EdgeKind::Named,
    ];

    pub fn label(self) -> &'static str {
        match self {
            EdgeKind::Imports => "imports",
            EdgeKind::Calls => "calls",
            EdgeKind::References => "references",
            EdgeKind::Implements => "implements",
            EdgeKind::ChangesWith => "changes-with",
            EdgeKind::Definition => "definition",
            EdgeKind::TypeDefinition => "type-definition",
            EdgeKind::Named => "named",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        EdgeKind::ALL.into_iter().find(|kind| kind.label() == text)
    }
}

/// What a symbol is, as the language server's symbol kind or the tags query's capture says:
/// [`Kind`] only tells containers from members, and a module or a constant would lose what it
/// was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SymbolKind {
    #[default]
    Unknown,
    Module,
    Class,
    Struct,
    Enum,
    Interface,
    /// A type alias.
    TypeAlias,
    /// A server's object (an impl block in some of them).
    Object,
    Constant,
    Variable,
    Field,
    Function,
    Method,
    Macro,
    Section,
}

impl SymbolKind {
    /// Whether it is a type: something with members to go into.
    pub fn has_members(self) -> bool {
        matches!(
            self,
            SymbolKind::Class
                | SymbolKind::Struct
                | SymbolKind::Enum
                | SymbolKind::Interface
                | SymbolKind::TypeAlias
                | SymbolKind::Object
        )
    }

    pub fn is_field(self) -> bool {
        matches!(self, SymbolKind::Field)
    }

    /// The word for it on a card; empty when unknown.
    pub fn label(self) -> &'static str {
        match self {
            SymbolKind::Unknown => "",
            SymbolKind::Module => "module",
            SymbolKind::Class => "class",
            SymbolKind::Struct => "struct",
            SymbolKind::Enum => "enum",
            SymbolKind::Interface => "interface",
            SymbolKind::TypeAlias => "type",
            SymbolKind::Object => "object",
            SymbolKind::Constant => "constant",
            SymbolKind::Variable => "variable",
            SymbolKind::Field => "field",
            SymbolKind::Function => "function",
            SymbolKind::Method => "method",
            SymbolKind::Macro => "macro",
            SymbolKind::Section => "section",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub kind: Kind,
    /// What a symbol is (unknown for anything else, and for a symbol whose source didn't say).
    pub what: SymbolKind,
    /// A function's branches, when they are counted.
    pub branches: Option<u32>,
    /// Its own name: a path segment, a symbol's name.
    pub name: String,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    /// Lines of code (0 for data and prose: they don't count).
    pub lines: u32,
    /// What the server said about it may be missing something (calls through a trait object,
    /// a callback): drawn with a `?`, never silently complete.
    pub incomplete: bool,
    /// What the server says of it in a line: a function's signature, a field's type.
    pub detail: Option<String>,
    /// A file's size on disk: what a file without lines of code (data, prose, a binary) shows.
    pub bytes: u64,
    /// A code file's import sites as tree-sitter counts them: its links out, known before any
    /// language server answers.
    pub sites: u32,
    /// How many of a code file's lines are tests: they don't weigh.
    pub tests: u32,
    /// A function or method: it has callers and callees.
    pub callable: bool,
    /// A file or a function where the program starts: it weighs more.
    pub entry: bool,
    /// With `incomplete`: how many sites (imports, calls) tree-sitter saw that the server
    /// resolved to nothing; 0 when unknown.
    pub missing: u32,
    /// A folder holding another repository whose contents are not scanned yet (they are
    /// when Codex focuses it).
    pub unscanned: bool,
    /// A trait or an interface: it (and its methods) have implementations.
    pub interface: bool,
    /// What no language server has answered of it: none seen doesn't say that there is none.
    pub unasked: Unasked,
    /// A file's commits in the history's window, when it is coupled to another (see
    /// [`EdgeKind::ChangesWith`]).
    pub commits: u32,
    /// The commits that changed a file, or something in a folder, in the last 90 days of the
    /// history.
    pub recent: u32,
    /// When a file last changed, in words: `2 days ago`. Empty while unknown.
    pub age: String,
    /// It isn't there now, though it has its place: a file at a commit before it was made, in the
    /// Archive ([`Graph::show`]). Not drawn, and not among its parent's children.
    pub absent: bool,
    /// It is not what the repository is about: it weighs nothing, and comes last and faded with
    /// everything in it ([`crate::standing`]).
    pub aside: bool,
    /// A package, or something in one: what it offers from outside, in its order
    /// ([`Graph::offer`]). Not its children: they are no place on the map.
    pub offers: Vec<NodeId>,
    /// What a package says of it, when it is offered.
    pub offered: Option<Offered>,
}

/// The links of a node that are not all known: not asked yet, or nothing answered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Unasked {
    /// Of a function.
    pub callers: bool,
    pub callees: bool,
    /// Of a file: some file of its language may still turn out to import it.
    pub importers: bool,
}

/// What a package says of something it offers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offered {
    pub what: SymbolKind,
    /// `fn spawn<F>(future: F) -> JoinHandle<F::Output>`.
    pub signature: Option<String>,
    /// The first line of its documentation.
    pub doc: Option<String>,
    /// The repository uses it.
    pub used: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub from: NodeId,
    pub to: NodeId,
    pub kind: EdgeKind,
    /// How many times (call sites, imported names): its weight.
    pub count: u32,
    /// Possibly incomplete: the server couldn't see every one.
    pub incomplete: bool,
    /// The first line (from 0) of the sites in `from`: a reference's.
    pub line: Option<u32>,
}

/// The whole input of the map.
#[derive(Debug, Clone)]
pub struct Graph {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    /// Folders and files by path; types and members by `file > Type > member`.
    by_path: HashMap<String, NodeId>,
    edge_index: HashMap<(NodeId, NodeId, EdgeKind), usize>,
}

/// The separator of symbol paths in [`Graph::path`] and the text format.
pub const SYMBOL_SEPARATOR: &str = " > ";

impl Graph {
    /// An empty graph: the repository alone, named `name`.
    pub fn new(name: &str) -> Self {
        Self {
            nodes: vec![Node {
                kind: Kind::Repo,
                what: SymbolKind::Unknown,
                branches: None,
                name: name.to_string(),
                parent: None,
                children: Vec::new(),
                lines: 0,
                incomplete: false,
                detail: None,
                bytes: 0,
                sites: 0,
                tests: 0,
                callable: false,
                entry: false,
                missing: 0,
                unscanned: false,
                interface: false,
                unasked: Unasked::default(),
                commits: 0,
                recent: 0,
                age: String::new(),
                absent: false,
                aside: false,
                offers: Vec::new(),
                offered: None,
            }],
            edges: Vec::new(),
            by_path: HashMap::new(),
            edge_index: HashMap::new(),
        }
    }

    pub const ROOT: NodeId = NodeId(0);

    fn push(&mut self, parent: NodeId, kind: Kind, name: &str, lines: u32) -> NodeId {
        let id = self.push_apart(parent, kind, name, lines);
        self.nodes[parent.index()].children.push(id);
        id
    }

    /// Adds a node its parent doesn't list among its children.
    fn push_apart(&mut self, parent: NodeId, kind: Kind, name: &str, lines: u32) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(Node {
            kind,
            what: SymbolKind::Unknown,
            branches: None,
            name: name.to_string(),
            parent: Some(parent),
            children: Vec::new(),
            lines,
            incomplete: false,
            detail: None,
            bytes: 0,
            sites: 0,
            tests: 0,
            callable: false,
            entry: false,
            missing: 0,
            unscanned: false,
            interface: false,
            unasked: Unasked::default(),
            commits: 0,
            recent: 0,
            age: String::new(),
            absent: false,
            aside: false,
            offers: Vec::new(),
            offered: None,
        });
        id
    }

    /// Whether `id` is only offered by a package: the repository has no such node.
    pub fn is_apart(&self, id: NodeId) -> bool {
        let node = self.node(id);
        let mut parents = node.parent.into_iter();
        node.offered.is_some() && !parents.any(|parent| self.node(parent).children.contains(&id))
    }

    /// What `holder` (a package, or something in one) offers from outside: a new node, or `known`
    /// when the graph has it already (a part the repository uses). It has no place on the map,
    /// and no weight: a layout is made before the offers are added.
    pub fn offer(
        &mut self,
        holder: NodeId,
        known: Option<NodeId>,
        kind: Kind,
        name: &str,
        offered: Offered,
    ) -> NodeId {
        let id = known.unwrap_or_else(|| self.push_apart(holder, kind, name, 0));
        self.nodes[id.index()].offered = Some(offered);
        self.nodes[holder.index()].offers.push(id);
        id
    }

    /// A folder or a file in `parent`, which [`Graph::find`] doesn't know: a graph of every path
    /// there ever was can have a file and a folder of the same name.
    pub fn add(&mut self, parent: NodeId, kind: Kind, name: &str) -> NodeId {
        self.push(parent, kind, name, 0)
    }

    /// Makes files present or absent. A folder is present while something in it is.
    pub fn show(&mut self, files: &[(NodeId, bool)]) {
        let mut changed = files.to_vec();
        while !changed.is_empty() {
            let mut parents = Vec::new();
            for &(id, present) in &changed {
                let node = &mut self.nodes[id.index()];
                if node.absent != present {
                    continue;
                }
                node.absent = !present;
                let Some(parent) = node.parent else {
                    continue;
                };
                parents.push(parent);
                if present {
                    self.nodes[parent.index()].children.push(id);
                }
            }
            parents.sort_unstable();
            parents.dedup();
            changed.clear();
            for parent in parents {
                let mut children = std::mem::take(&mut self.nodes[parent.index()].children);
                children.retain(|child| !self.nodes[child.index()].absent);
                if parent != Self::ROOT {
                    changed.push((parent, !children.is_empty()));
                }
                self.nodes[parent.index()].children = children;
            }
        }
    }

    /// The folder at `path` (`a/b`), made with its parents if new.
    pub fn folder(&mut self, path: &str) -> NodeId {
        let path = path.trim_matches('/');
        if path.is_empty() {
            return Self::ROOT;
        }
        if let Some(&id) = self.by_path.get(path) {
            return id;
        }
        let (parent, name) = match path.rsplit_once('/') {
            Some((parent, name)) => (self.folder(parent), name),
            None => (Self::ROOT, path),
        };
        let id = self.push(parent, Kind::Folder, name, 0);
        self.by_path.insert(path.to_string(), id);
        id
    }

    /// The file at `path` with `lines` lines of code, made with its folders; its lines are
    /// updated if it exists.
    pub fn file(&mut self, path: &str, lines: u32) -> NodeId {
        let path = path.trim_matches('/');
        if let Some(&id) = self.by_path.get(path) {
            self.nodes[id.index()].lines = lines;
            return id;
        }
        let (parent, name) = match path.rsplit_once('/') {
            Some((parent, name)) => (self.folder(parent), name),
            None => (Self::ROOT, path),
        };
        let id = self.push(parent, Kind::File, name, lines);
        self.by_path.insert(path.to_string(), id);
        id
    }

    /// A dependency (a package), attached to the repository.
    pub fn dependency(&mut self, name: &str) -> NodeId {
        let key = format!("{SYMBOL_SEPARATOR}{name}");
        if let Some(&id) = self.by_path.get(&key) {
            return id;
        }
        let id = self.push(Self::ROOT, Kind::Dependency, name, 0);
        self.by_path.insert(key, id);
        id
    }

    /// A type or member in `parent` (a file or a type), after the ones added before it.
    pub fn symbol(&mut self, parent: NodeId, kind: Kind, name: &str, lines: u32) -> NodeId {
        debug_assert!(kind.is_inside_file());
        let key = format!("{}{SYMBOL_SEPARATOR}{name}", self.path(parent));
        if let Some(&id) = self.by_path.get(&key) {
            return id;
        }
        let id = self.push(parent, kind, name, lines);
        self.by_path.insert(key, id);
        id
    }

    /// Adds an edge, or adds `count` to the same one (same ends, same kind).
    pub fn edge(&mut self, from: NodeId, to: NodeId, kind: EdgeKind, count: u32, incomplete: bool) {
        if let Some(&index) = self.edge_index.get(&(from, to, kind)) {
            let edge = &mut self.edges[index];
            edge.count += count;
            edge.incomplete |= incomplete;
            return;
        }
        self.edge_index.insert((from, to, kind), self.edges.len());
        self.edges.push(Edge {
            from,
            to,
            kind,
            count,
            incomplete,
            line: None,
        });
    }

    /// Adds an edge whose sites in `from` start at `line`, or `count` to the same one, which
    /// keeps the first line.
    pub fn edge_at(&mut self, from: NodeId, to: NodeId, kind: EdgeKind, count: u32, line: u32) {
        self.edge(from, to, kind, count, false);
        self.at_line(from, to, kind, line);
    }

    /// Says that the sites of an edge there is start at `line`, or before.
    pub fn at_line(&mut self, from: NodeId, to: NodeId, kind: EdgeKind, line: u32) {
        if let Some(&index) = self.edge_index.get(&(from, to, kind)) {
            let edge = &mut self.edges[index];
            edge.line = Some(edge.line.map_or(line, |first| first.min(line)));
        }
    }

    pub fn set_branches(&mut self, id: NodeId, branches: Option<u32>) {
        self.nodes[id.index()].branches = branches;
    }

    pub fn set_what(&mut self, id: NodeId, what: SymbolKind) {
        self.nodes[id.index()].what = what;
    }

    pub fn set_interface(&mut self, id: NodeId, interface: bool) {
        self.nodes[id.index()].interface = interface;
    }

    pub fn set_commits(&mut self, id: NodeId, commits: u32) {
        self.nodes[id.index()].commits = commits;
    }

    pub fn set_recent(&mut self, id: NodeId, recent: u32) {
        self.nodes[id.index()].recent = recent;
    }

    pub fn set_age(&mut self, id: NodeId, age: String) {
        self.nodes[id.index()].age = age;
    }

    pub fn set_aside(&mut self, id: NodeId, aside: bool) {
        self.nodes[id.index()].aside = aside;
    }

    pub fn set_incomplete(&mut self, id: NodeId, incomplete: bool) {
        self.nodes[id.index()].incomplete = incomplete;
    }

    pub fn set_detail(&mut self, id: NodeId, detail: Option<String>) {
        self.nodes[id.index()].detail = detail;
    }

    /// Marks `id` possibly incomplete for `missing` sites (0: unknown).
    pub fn set_missing(&mut self, id: NodeId, missing: u32) {
        self.nodes[id.index()].missing = missing;
        self.nodes[id.index()].incomplete |= missing > 0;
    }

    pub fn set_entry(&mut self, id: NodeId, entry: bool) {
        self.nodes[id.index()].entry = entry;
    }

    pub fn set_bytes(&mut self, id: NodeId, bytes: u64) {
        self.nodes[id.index()].bytes = bytes;
    }

    pub fn set_sites(&mut self, id: NodeId, sites: u32) {
        self.nodes[id.index()].sites = sites;
    }

    pub fn set_tests(&mut self, id: NodeId, tests: u32) {
        self.nodes[id.index()].tests = tests;
    }

    pub fn set_unasked(&mut self, id: NodeId, unasked: Unasked) {
        self.nodes[id.index()].unasked = unasked;
    }

    pub fn set_unscanned(&mut self, id: NodeId, unscanned: bool) {
        self.nodes[id.index()].unscanned = unscanned;
    }

    pub fn set_callable(&mut self, id: NodeId, callable: bool) {
        self.nodes[id.index()].callable = callable;
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }

    pub fn nodes(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (NodeId(index as u32), node))
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() == 1
    }

    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    pub fn find(&self, path: &str) -> Option<NodeId> {
        if path.is_empty() {
            return Some(Self::ROOT);
        }
        self.by_path.get(path).copied()
    }

    /// Its path: `a/b/c.rs` for folders and files, `a/b/c.rs > Type > member` inside a file.
    pub fn path(&self, id: NodeId) -> String {
        let node = self.node(id);
        let Some(parent) = node.parent else {
            return String::new();
        };
        let parent_path = self.path(parent);
        let separator = match node.kind {
            Kind::Type | Kind::Member | Kind::Dependency => SYMBOL_SEPARATOR,
            _ if parent_path.is_empty() => "",
            _ => "/",
        };
        format!("{parent_path}{separator}{}", node.name)
    }

    /// `id` and its ancestors up to the repository, nearest first.
    pub fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(Some(id), |&id| self.node(id).parent)
    }

    pub fn depth(&self, id: NodeId) -> usize {
        self.ancestors(id).count() - 1
    }

    /// Whether `ancestor` is `id` or contains it.
    pub fn contains(&self, ancestor: NodeId, id: NodeId) -> bool {
        self.ancestors(id).any(|node| node == ancestor)
    }

    /// The file `id` is in, or is.
    pub fn file_of(&self, id: NodeId) -> Option<NodeId> {
        self.ancestors(id)
            .find(|&node| self.node(node).kind == Kind::File)
    }

    /// The lines of code of `id` and everything in it (a file's are its own: its members are
    /// lines of it).
    /// The import sites of a node and everything under it (a file's own).
    pub fn total_sites(&self, id: NodeId) -> u64 {
        let node = self.node(id);
        match node.kind {
            Kind::Repo | Kind::Folder => node
                .children
                .iter()
                .map(|&child| self.total_sites(child))
                .sum(),
            _ => node.sites as u64,
        }
    }

    pub fn total_lines(&self, id: NodeId) -> u64 {
        let node = self.node(id);
        match node.kind {
            Kind::File | Kind::Type | Kind::Member | Kind::Dependency => node.lines as u64,
            Kind::Repo | Kind::Folder => node
                .children
                .iter()
                .map(|&child| self.total_lines(child))
                .sum(),
        }
    }

    /// The text format of fixtures and snapshots, one line per node and edge, its fields
    /// separated by tabs (written `|` here):
    ///
    /// ```text
    /// file|src/main.rs|120/4100
    /// type|src/main.rs > App|40|+
    /// member|src/main.rs > App > run|12|?+f|fn run(&mut self) -> Result<()>
    /// dependency| > serde|0
    /// edge|calls|src/main.rs > App > run|src/lib.rs > go|3|?
    /// ```
    ///
    /// Folders come from the files' paths; a file's lines may be followed by its size in bytes
    /// and its import sites (`120/4100/7`); the flags are `?` possibly incomplete (`?3`: 3
    /// sites missing), `f` callable, `x` aside; a node's detail comes after its flags.
    pub fn to_text(&self) -> String {
        let mut text = format!("repo\t{}\n", self.node(Self::ROOT).name);
        for (id, node) in self.nodes().skip(1) {
            if node.kind == Kind::Folder {
                continue;
            }
            let mut flags = String::new();
            if node.incomplete {
                flags.push('?');
                if node.missing > 0 {
                    let _ = write!(flags, "{}", node.missing);
                }
            }
            if node.callable {
                flags.push('f');
            }
            if node.interface {
                flags.push('i');
            }
            if node.aside {
                flags.push('x');
            }
            if node.commits > 0 {
                let _ = write!(flags, "#{}", node.commits);
            }
            let size = if node.sites > 0 {
                format!("{}/{}/{}", node.lines, node.bytes, node.sites)
            } else if node.bytes > 0 {
                format!("{}/{}", node.lines, node.bytes)
            } else {
                node.lines.to_string()
            };
            let _ = write!(text, "{}\t{}\t{size}", node.kind.label(), self.path(id));
            match &node.detail {
                Some(detail) => {
                    let detail = detail.replace(['\t', '\n'], " ");
                    let _ = writeln!(text, "\t{flags}\t{detail}");
                }
                None if !flags.is_empty() => {
                    let _ = writeln!(text, "\t{flags}");
                }
                None => text.push('\n'),
            }
        }
        for edge in &self.edges {
            let mut flags = String::new();
            if edge.incomplete {
                flags.push('?');
            }
            if let Some(line) = edge.line {
                let _ = write!(flags, "@{line}");
            }
            let _ = writeln!(
                text,
                "edge\t{}\t{}\t{}\t{}{}",
                edge.kind.label(),
                self.path(edge.from),
                self.path(edge.to),
                edge.count,
                if flags.is_empty() {
                    String::new()
                } else {
                    format!("\t{flags}")
                }
            );
        }
        text
    }

    /// Reads [`Graph::to_text`]'s format. Errors name the line.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut graph = Graph::new("");
        for (number, line) in text.lines().enumerate() {
            let error = |what: &str| format!("line {}: {what}", number + 1);
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            let flag_field = if fields[0] == "edge" { 5 } else { 3 };
            let flags = fields.get(flag_field).copied().unwrap_or("");
            let incomplete = flags.contains('?');
            match fields[0] {
                "repo" => graph.nodes[0].name = fields.get(1).unwrap_or(&"").to_string(),
                "edge" => {
                    let [_, kind, from, to, count, ..] = fields[..] else {
                        return Err(error("an edge has kind, from, to, count"));
                    };
                    let kind = EdgeKind::parse(kind).ok_or_else(|| error("unknown edge kind"))?;
                    let from = graph.find(from).ok_or_else(|| error("unknown from"))?;
                    let to = graph.find(to).ok_or_else(|| error("unknown to"))?;
                    let count = count.parse().map_err(|_| error("bad count"))?;
                    match number_after(flags, '@') {
                        Some(line) => graph.edge_at(from, to, kind, count, line),
                        None => graph.edge(from, to, kind, count, incomplete),
                    }
                }
                kind => {
                    let kind = Kind::parse(kind).ok_or_else(|| error("unknown kind"))?;
                    let [_, path, lines, ..] = fields[..] else {
                        return Err(error("a node has kind, path, lines"));
                    };
                    let mut size = lines.split('/');
                    let lines = size.next().unwrap_or("0");
                    let lines = lines.parse().map_err(|_| error("bad lines"))?;
                    let bytes = size.next().unwrap_or("0");
                    let bytes = bytes.parse().map_err(|_| error("bad size"))?;
                    let sites = size.next().unwrap_or("0");
                    let sites = sites.parse().map_err(|_| error("bad sites"))?;
                    let id = match kind {
                        Kind::Repo | Kind::Folder => graph.folder(path),
                        Kind::File => graph.file(path, lines),
                        Kind::Dependency => graph.dependency(
                            path.trim_start_matches(SYMBOL_SEPARATOR.trim_end()).trim(),
                        ),
                        Kind::Type | Kind::Member => {
                            let (parent, name) = path
                                .rsplit_once(SYMBOL_SEPARATOR)
                                .ok_or_else(|| error("a symbol's path has a parent"))?;
                            let parent =
                                graph.find(parent).ok_or_else(|| error("unknown parent"))?;
                            graph.symbol(parent, kind, name, lines)
                        }
                    };
                    graph.set_incomplete(id, incomplete);
                    graph.set_bytes(id, bytes);
                    graph.set_sites(id, sites);
                    let missing: String = flags
                        .chars()
                        .skip_while(|&c| c != '?')
                        .skip(1)
                        .take_while(char::is_ascii_digit)
                        .collect();
                    graph.set_missing(id, missing.parse().unwrap_or(0));
                    graph.set_callable(id, flags.contains('f'));
                    graph.set_interface(id, flags.contains('i'));
                    graph.set_aside(id, flags.contains('x'));
                    graph.set_commits(id, number_after(flags, '#').unwrap_or(0));
                    if let Some(detail) = fields.get(4).filter(|detail| !detail.is_empty()) {
                        graph.set_detail(id, Some(detail.to_string()));
                    }
                }
            }
        }
        Ok(graph)
    }
}

/// The number after `mark` in a flags field (`@42`).
fn number_after(flags: &str, mark: char) -> Option<u32> {
    let (_, rest) = flags.split_once(mark)?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Each node's parent and depth, for the walks up the tree.
#[derive(Debug, Clone, Default)]
pub(crate) struct Ancestry {
    parent: Vec<Option<NodeId>>,
    depth: Vec<u16>,
}

impl Ancestry {
    pub(crate) fn new(graph: &Graph) -> Self {
        let mut tree = Self {
            parent: vec![None; graph.len()],
            depth: vec![0; graph.len()],
        };
        // children come after their parent in the graph's order
        for (id, node) in graph.nodes() {
            tree.parent[id.index()] = node.parent;
            if let Some(up) = node.parent {
                tree.depth[id.index()] = tree.depth[up.index()].saturating_add(1);
            }
        }
        tree
    }

    pub(crate) fn len(&self) -> usize {
        self.parent.len()
    }

    pub(crate) fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.parent[id.index()]
    }

    /// Whether `id` is `ancestor` or under it.
    pub(crate) fn contains(&self, ancestor: NodeId, mut id: NodeId) -> bool {
        while self.depth[id.index()] > self.depth[ancestor.index()] {
            match self.parent(id) {
                Some(up) => id = up,
                None => return false,
            }
        }
        id == ancestor
    }

    /// Walks up from `a` and from `b` to their nearest common ancestor (not included), calling
    /// `visit` with each node on the way and whether it is on `a`'s side.
    pub(crate) fn up_to_common(
        &self,
        mut a: NodeId,
        mut b: NodeId,
        mut visit: impl FnMut(bool, NodeId),
    ) {
        while a != b {
            let (da, db) = (self.depth[a.index()], self.depth[b.index()]);
            if da >= db {
                visit(true, a);
                let Some(up) = self.parent(a) else { return };
                a = up;
            }
            if db >= da && a != b {
                visit(false, b);
                let Some(up) = self.parent(b) else { return };
                b = up;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_make_folders_once() {
        let mut graph = Graph::new("repo");
        let a = graph.file("src/a.rs", 10);
        let b = graph.file("src/b.rs", 20);
        assert_eq!(graph.node(a).parent, graph.node(b).parent);
        assert_eq!(graph.path(a), "src/a.rs");
        assert_eq!(graph.total_lines(Graph::ROOT), 30);
        let f = graph.symbol(a, Kind::Member, "f", 3);
        assert_eq!(graph.path(f), "src/a.rs > f");
        assert_eq!(graph.file_of(f), Some(a));
    }

    #[test]
    fn same_edges_add_up() {
        let mut graph = Graph::new("repo");
        let a = graph.file("a.rs", 1);
        let b = graph.file("b.rs", 1);
        graph.edge(a, b, EdgeKind::Imports, 2, false);
        graph.edge(a, b, EdgeKind::Imports, 3, true);
        graph.edge(a, b, EdgeKind::Calls, 1, false);
        assert_eq!(graph.edges().len(), 2);
        assert_eq!(graph.edges()[0].count, 5);
        assert!(graph.edges()[0].incomplete);
    }

    #[test]
    fn the_text_format_reads_what_it_writes() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 10);
        let t = graph.symbol(a, Kind::Type, "App", 8);
        let run = graph.symbol(t, Kind::Member, "run", 5);
        graph.set_incomplete(run, true);
        graph.set_missing(run, 3);
        graph.set_detail(t, Some("struct App".into()));
        graph.set_callable(run, true);
        let b = graph.file("src/b.rs", 4);
        let readme = graph.file("README.md", 0);
        graph.set_bytes(readme, 4100);
        let serde = graph.dependency("serde");
        graph.edge(run, b, EdgeKind::Calls, 2, true);
        graph.edge(a, serde, EdgeKind::Imports, 1, false);
        graph.set_interface(t, true);
        graph.set_aside(readme, true);
        graph.set_commits(b, 12);
        graph.edge(b, a, EdgeKind::ChangesWith, 7, false);
        graph.edge_at(b, run, EdgeKind::References, 1, 40);
        graph.edge_at(b, run, EdgeKind::References, 1, 12);
        let text = graph.to_text();
        assert!(text.contains("edge\treferences\tsrc/b.rs\tsrc/a.rs > App > run\t2\t@12"));
        let again = Graph::parse(&text).unwrap();
        assert_eq!(again.to_text(), text);
        assert!(Graph::parse("edge\tcalls\tnope\tnope\t1")
            .unwrap_err()
            .starts_with("line 1"));
    }
}
