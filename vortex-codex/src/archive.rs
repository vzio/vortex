//! The past of a repository, for the Archive: its commits, every path there ever was, and which
//! of them each commit changed.
//!
//! - **Commits are numbered by age**, 0 the first one shown: the reverse of the rows of the graph
//!   ([`vortex_codex_layout::commits`]), so every commit comes after its parents, and a history
//!   that is still being read is a prefix of the whole.
//! - **A commit's state is not stored, only what it changed** against its first parent: eight
//!   bytes for each file ([`Change`]), with its size on both sides, so that it can be undone. The
//!   first parents make a tree, and a [`Moment`] goes from one commit to any other along it: back
//!   to where the two part, undoing, then forward. A step is one commit's changes, and a jump
//!   through 50,000 commits a few milliseconds, so no state is kept on the way.
//! - **A path is a node** ([`Paths`]): a number for good, the same as in the map's graph. A file
//!   and a folder of the same name are two.
//! - **Sizes are rounded** to eleven bits, which a card's `14 KB` can't tell from the exact one.

use std::collections::{HashMap, HashSet};

use vortex_codex_layout::commits::{self, Parents, Row};
use vortex_codex_layout::{Graph, Kind, Layout, NodeId};

/// A commit, by its age: 0 is the oldest.
pub type Age = u32;

/// No commit: the parent of a first one.
const NONE: Age = Age::MAX;

/// What a submodule says of itself on the map.
pub const SUBMODULE: &str = "submodule";
/// What a file whose size isn't known says.
pub const UNKNOWN_SIZE: &str = "size unknown";

/// The commits, without what they changed.
#[derive(Debug, Default)]
pub struct Commits {
    /// By age.
    ids: Vec<[u8; 20]>,
    times: Vec<(i64, i32)>,
    authors: Vec<u32>,
    names: Vec<Box<str>>,
    /// The first lines of the messages, one after the other, and where each ends.
    summaries: String,
    ends: Vec<u32>,
    /// By age, as ages.
    parents: Parents,
    children: Parents,
    /// By row: the newest first.
    rows: Vec<Row>,
}

/// Collects the commits, in any order but HEAD first.
#[derive(Debug, Default)]
pub struct Collector {
    commits: Commits,
    by_id: HashMap<[u8; 20], u32>,
    by_name: HashMap<Box<str>, u32>,
    parent_ids: Vec<[u8; 20]>,
    parent_ends: Vec<u32>,
}

impl Collector {
    pub fn add(
        &mut self,
        id: [u8; 20],
        parents: &[[u8; 20]],
        time: (i64, i32),
        author: &str,
        summary: &str,
    ) {
        let commits = &mut self.commits;
        self.by_id.insert(id, commits.ids.len() as u32);
        commits.ids.push(id);
        commits.times.push(time);
        let author = match self.by_name.get(author) {
            Some(&author) => author,
            None => {
                let number = commits.names.len() as u32;
                commits.names.push(author.into());
                self.by_name.insert(author.into(), number);
                number
            }
        };
        commits.authors.push(author);
        commits.summaries.push_str(summary);
        commits.ends.push(commits.summaries.len() as u32);
        self.parent_ids.extend_from_slice(parents);
        self.parent_ends.push(self.parent_ids.len() as u32);
    }

    pub fn len(&self) -> usize {
        self.commits.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Puts them in order.
    pub fn finish(self) -> Commits {
        let read = self.commits;
        let mut parents = Parents::default();
        let mut start = 0;
        for &end in &self.parent_ends {
            // (one that isn't there: where a shallow clone is cut)
            let ids = &self.parent_ids[start..end as usize];
            parents.push(ids.iter().filter_map(|id| self.by_id.get(id).copied()));
            start = end as usize;
        }
        let order = commits::order(&parents, 0);
        let rows = commits::rows(&parents, &order);
        let mut age_of = vec![NONE; read.ids.len()];
        for (age, &commit) in order.iter().rev().enumerate() {
            age_of[commit as usize] = age as Age;
        }
        let mut out = Commits {
            names: read.names,
            rows,
            ..Commits::default()
        };
        out.summaries.reserve_exact(read.summaries.len());
        for &commit in order.iter().rev() {
            let at = commit as usize;
            out.ids.push(read.ids[at]);
            out.times.push(read.times[at]);
            out.authors.push(read.authors[at]);
            let start = at.checked_sub(1).map_or(0, |before| read.ends[before]);
            let summary = &read.summaries[start as usize..read.ends[at] as usize];
            out.summaries.push_str(summary);
            out.ends.push(out.summaries.len() as u32);
            let of = parents.of(commit).iter();
            out.parents.push(of.map(|&parent| age_of[parent as usize]));
        }
        out.children = out.parents.children();
        out
    }
}

impl Commits {
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// The commit in row `row` of the graph, or the row of a commit: the newest is in the first.
    pub fn turned(&self, at: u32) -> u32 {
        self.len() as u32 - 1 - at
    }

    pub fn row(&self, age: Age) -> &Row {
        &self.rows[self.turned(age) as usize]
    }

    pub fn id(&self, age: Age) -> &[u8; 20] {
        &self.ids[age as usize]
    }

    /// Its id in hex.
    pub fn hex(&self, age: Age) -> String {
        use std::fmt::Write as _;
        self.id(age).iter().fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
    }

    pub fn find(&self, id: &[u8; 20]) -> Option<Age> {
        self.ids
            .iter()
            .position(|other| other == id)
            .map(|at| at as Age)
    }

    pub fn author(&self, age: Age) -> &str {
        &self.names[self.authors[age as usize] as usize]
    }

    /// The first line of its message.
    pub fn summary(&self, age: Age) -> &str {
        let at = age as usize;
        let start = at.checked_sub(1).map_or(0, |before| self.ends[before]);
        &self.summaries[start as usize..self.ends[at] as usize]
    }

    /// When its author wrote it, on their clock: `2026-12-01`.
    pub fn date(&self, age: Age) -> String {
        let (time, offset) = self.times[age as usize];
        let days = (time + i64::from(offset)).div_euclid(24 * 60 * 60);
        // the civil calendar, from the days since 1970 (years that begin in March)
        let days = days + 719_468;
        let era = days.div_euclid(146_097);
        let of_era = days.rem_euclid(146_097);
        let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let month = (5 * of_year + 2) / 153;
        let day = of_year - (153 * month + 2) / 5 + 1;
        let (month, next) = match month < 10 {
            true => (month + 3, 0),
            false => (month - 9, 1),
        };
        format!("{:04}-{month:02}-{day:02}", era * 400 + year + next)
    }

    pub fn parents(&self, age: Age) -> &[Age] {
        self.parents.of(age)
    }

    /// The commit it is compared with.
    pub fn base(&self, age: Age) -> Option<Age> {
        self.parents(age).first().copied()
    }

    /// Whether it is on the branch of HEAD.
    pub fn on_main(&self, age: Age) -> bool {
        self.row(age).lane == 0
    }

    /// The commit on a branch to the right or the left that `age` is joined to: at a merge, the
    /// newest commit of the branch it brought in, or the merge a branch went into; at a fork, the
    /// first commit of the branch that begins there, or the commit it began at.
    pub fn beside(&self, age: Age, right: bool) -> Option<Age> {
        let lane = self.row(age).lane;
        let there = |&&other: &&Age| match right {
            true => self.row(other).lane > lane,
            false => self.row(other).lane < lane,
        };
        let parents = self.parents(age).iter().filter(there);
        // the nearest one, whichever side in time; a merge first
        let merged = parents.copied().max();
        let forked = self.children.of(age).iter().filter(there).min().copied();
        match right {
            true => merged.or(forked),
            false => forked.or(merged),
        }
    }

    /// The next commit `matches` takes, from `from` towards older ones, or newer ones, and around
    /// the end.
    pub fn search(&self, from: Age, older: bool, matches: impl Fn(Age) -> bool) -> Option<Age> {
        let len = self.len() as u32;
        (1..=len)
            .map(|step| match older {
                true => (from + len - step) % len,
                false => (from + step) % len,
            })
            .find(|&age| matches(age))
    }

    /// Whether `query` (lowercase) is in its first line, its author's name or the start of its
    /// id.
    pub fn matches(&self, age: Age, query: &str) -> bool {
        let hex = |digit: u8| (digit as char).to_digit(16);
        let id = self.id(age);
        let is_id = query.len() >= 4
            && query.len() <= 40
            && query.bytes().enumerate().all(|(at, digit)| {
                let byte = id[at / 2];
                hex(digit) == Some(u32::from(if at % 2 == 0 { byte >> 4 } else { byte & 15 }))
            });
        is_id
            || self.summary(age).to_lowercase().contains(query)
            || self.author(age).to_lowercase().contains(query)
    }

    /// The bytes they take.
    pub fn bytes(&self) -> usize {
        self.len() * (20 + 16 + 4 + 4 + std::mem::size_of::<Row>())
            + self.summaries.capacity()
            + self.parents.bytes()
            + self.children.bytes()
            + self.names.iter().map(|name| name.len() + 16).sum::<usize>()
    }
}

/// A size as it is kept: 0 for a file that isn't there, 1 for one whose size isn't known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Size(u16);

impl Size {
    pub const ABSENT: Size = Size(0);
    pub const UNKNOWN: Size = Size(1);

    /// `bytes`, rounded down to eleven significant bits.
    pub fn of(bytes: u64) -> Self {
        let bytes = bytes.min(1 << 40) + 2;
        let shift = (bytes.ilog2()).saturating_sub(10);
        Self(((shift as u16) << 11) | (bytes >> shift) as u16)
    }

    pub fn is_there(self) -> bool {
        self != Self::ABSENT
    }

    pub fn bytes(self) -> Option<u64> {
        let bytes = u64::from(self.0 & 0x7ff) << (self.0 >> 11);
        (self.0 > 1).then(|| bytes - 2)
    }
}

/// What a commit did to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub file: NodeId,
    before: Size,
    after: Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Did {
    Added,
    Changed,
    Deleted,
}

impl Change {
    pub fn new(file: NodeId, before: Size, after: Size) -> Self {
        Self {
            file,
            before,
            after,
        }
    }

    pub fn did(&self) -> Did {
        match (self.before.is_there(), self.after.is_there()) {
            (false, _) => Did::Added,
            (true, true) => Did::Changed,
            (true, false) => Did::Deleted,
        }
    }
}

/// A path there was once, in its folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathNode {
    pub parent: NodeId,
    pub name: Box<str>,
    pub kind: PathKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PathKind {
    Folder,
    File,
    Submodule,
}

/// Adds the nodes `paths` to `graph`, all present.
pub fn add_paths(graph: &mut Graph, paths: &[PathNode]) {
    for path in paths {
        let kind = match path.kind {
            PathKind::Folder => Kind::Folder,
            _ => Kind::File,
        };
        let id = graph.add(path.parent, kind, &path.name);
        if path.kind == PathKind::Submodule {
            graph.set_detail(id, Some(SUBMODULE.to_string()));
        }
    }
}

/// Gives every path its node, in the order they come, while a history is read.
pub struct Paths {
    /// All of them, present, for the layout.
    graph: Graph,
    nodes: Vec<PathNode>,
    folders: HashMap<Box<str>, NodeId>,
    files: HashMap<(NodeId, PathKind, Box<str>), NodeId>,
}

impl Paths {
    /// None yet, of the repository `name`.
    pub fn new(name: &str) -> Self {
        Self {
            graph: Graph::new(name),
            nodes: Vec::new(),
            folders: HashMap::new(),
            files: HashMap::new(),
        }
    }

    fn add(&mut self, parent: NodeId, kind: PathKind, name: &str) -> NodeId {
        let node = PathNode {
            parent,
            name: name.into(),
            kind,
        };
        add_paths(&mut self.graph, std::slice::from_ref(&node));
        self.nodes.push(node);
        NodeId(self.nodes.len() as u32)
    }

    fn folder(&mut self, path: &str) -> NodeId {
        if path.is_empty() {
            return Graph::ROOT;
        }
        if let Some(&id) = self.folders.get(path) {
            return id;
        }
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let parent = self.folder(parent);
        let id = self.add(parent, PathKind::Folder, name);
        self.folders.insert(path.into(), id);
        id
    }

    /// The node of the file or the submodule at `path`.
    pub fn node(&mut self, path: &str, kind: PathKind) -> NodeId {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let folder = self.folder(folder);
        let key = (folder, kind, Box::from(name));
        if let Some(&id) = self.files.get(&key) {
            return id;
        }
        let id = self.add(folder, kind, name);
        self.files.insert(key, id);
        id
    }

    /// The nodes from the `from`th on.
    pub fn since(&self, from: usize) -> &[PathNode] {
        &self.nodes[from..]
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The place of each: `layout` with the new ones added, or a new one.
    pub fn places(&self, layout: Option<&Layout>) -> Layout {
        match layout {
            Some(layout) => {
                let mut layout = layout.clone();
                layout.extend(&self.graph);
                layout
            }
            None => vortex_codex_layout::layout(&self.graph),
        }
    }
}

/// What the commits changed, as far as it was read.
#[derive(Debug, Default)]
pub struct History {
    pub nodes: Vec<PathNode>,
    changes: Vec<Change>,
    /// Where the changes of each commit end, by age.
    ends: Vec<u32>,
    /// How many first parents each commit has above it, itself included.
    depths: Vec<u32>,
    /// The files that went from one path to another whole, by the commit that moved them.
    moves: Vec<(Age, NodeId, NodeId)>,
    /// The size each file had last, by node: what it weighs on the map at any commit, so that a
    /// card doesn't change its form with every one.
    last: Vec<u64>,
    /// The files whose last size is known before the last commits are read: HEAD's.
    at_head: HashSet<NodeId>,
}

/// A part of a history: what a reader has read since the last one.
#[derive(Debug, Default)]
pub struct Part {
    pub nodes: Vec<PathNode>,
    pub changes: Vec<Change>,
    /// How many of them are each commit's.
    pub counts: Vec<u32>,
    /// By the number of the commit in this part.
    pub moves: Vec<(u32, NodeId, NodeId)>,
    /// The files of HEAD, when they were read ahead of the history.
    pub at_head: Vec<(NodeId, Size)>,
}

impl History {
    /// Adds the next commits.
    pub fn add(&mut self, commits: &Commits, part: Part) {
        let first = self.read();
        let moves = part.moves.into_iter();
        self.moves
            .extend(moves.map(|(at, from, to)| (first + at, from, to)));
        self.nodes.extend(part.nodes);
        self.last.resize(self.nodes.len() + 1, 0);
        for (file, size) in part.at_head {
            self.at_head.insert(file);
            self.last[file.index()] = size.bytes().unwrap_or(0);
        }
        for change in &part.changes {
            if let Some(bytes) = change.after.bytes() {
                if !self.at_head.contains(&change.file) {
                    self.last[change.file.index()] = bytes;
                }
            }
        }
        let mut end = self.changes.len() as u32;
        self.changes.extend(part.changes);
        for count in part.counts {
            end += count;
            let age = self.ends.len() as Age;
            let depth = commits
                .base(age)
                .map_or(0, |base| self.depths[base as usize]);
            self.depths.push(depth + 1);
            self.ends.push(end);
        }
    }

    /// How many commits were read: the oldest ones.
    pub fn read(&self) -> u32 {
        self.ends.len() as u32
    }

    /// What `age` changed.
    pub fn changes(&self, age: Age) -> &[Change] {
        let at = age as usize;
        let start = at.checked_sub(1).map_or(0, |before| self.ends[before]);
        &self.changes[start as usize..self.ends[at] as usize]
    }

    /// The files `age` moved whole: `age`, from, and to.
    pub fn moves(&self, age: Age) -> &[(Age, NodeId, NodeId)] {
        let start = self.moves.partition_point(|moved| moved.0 < age);
        let end = self.moves.partition_point(|moved| moved.0 <= age);
        &self.moves[start..end]
    }

    /// What each node weighs, for [`vortex_codex_layout::Weights::by_size`].
    pub fn weights(&self) -> Vec<u64> {
        // (an empty file is one too)
        self.last.iter().map(|&bytes| 1 + bytes / 32).collect()
    }

    pub fn path(&self, mut node: NodeId) -> String {
        let mut names = Vec::new();
        while let Some(at) = node.index().checked_sub(1) {
            names.push(&*self.nodes[at].name);
            node = self.nodes[at].parent;
        }
        names.reverse();
        names.join("/")
    }

    /// The bytes it takes: the paths, and the changes.
    pub fn bytes(&self) -> (usize, usize) {
        let node = |node: &PathNode| std::mem::size_of::<PathNode>() + node.name.len() + 16;
        let paths = self.nodes.iter().map(node).sum::<usize>() + self.last.capacity() * 8;
        let changes = self.changes.capacity() * std::mem::size_of::<Change>()
            + (self.ends.capacity() + self.depths.capacity()) * 4
            + self.moves.capacity() * 12;
        (paths, changes)
    }
}

/// The files there were at a commit.
#[derive(Debug, Default, Clone)]
pub struct Moment {
    at: Option<Age>,
    /// By node; a folder has none.
    sizes: Vec<Size>,
}

impl Moment {
    pub fn at(&self) -> Option<Age> {
        self.at
    }

    /// The size of a file, [`Size::ABSENT`] if it wasn't there.
    pub fn size(&self, node: NodeId) -> Size {
        self.sizes.get(node.index()).copied().unwrap_or_default()
    }

    /// Goes to `to`, which was read. Calls `touched` with the files that may differ since, some
    /// of them more than once.
    pub fn go(
        &mut self,
        commits: &Commits,
        history: &History,
        to: Age,
        mut touched: impl FnMut(NodeId),
    ) {
        self.sizes.resize(history.nodes.len() + 1, Size::ABSENT);
        let depth = |at: Option<Age>| at.map_or(0, |at| history.depths[at as usize]);
        let (mut from, mut target) = (self.at, Some(to));
        let mut forward = Vec::new();
        while from != target {
            let (behind, ahead) = (depth(from), depth(target));
            if let Some(age) = from.filter(|_| behind >= ahead) {
                for change in history.changes(age) {
                    self.sizes[change.file.index()] = change.before;
                    touched(change.file);
                }
                from = commits.base(age);
            }
            if let Some(age) = target.filter(|_| ahead >= behind) {
                forward.push(age);
                target = commits.base(age);
            }
        }
        for age in forward.into_iter().rev() {
            for change in history.changes(age) {
                self.sizes[change.file.index()] = change.after;
                touched(change.file);
            }
        }
        self.at = Some(to);
    }

    /// The files there are.
    pub fn files(&self) -> impl Iterator<Item = NodeId> + '_ {
        let there = self.sizes.iter().enumerate();
        there
            .filter(|(_, size)| size.is_there())
            .map(|(at, _)| NodeId(at as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_keep_what_a_card_shows() {
        for bytes in (0..5000).chain([65_535, 1_000_000, 123_456_789, 1 << 39]) {
            let size = Size::of(bytes);
            assert!(size.is_there() && size != Size::UNKNOWN, "{bytes}");
            let kept = size.bytes().unwrap();
            assert!(kept <= bytes && (bytes - kept) as f64 <= bytes as f64 / 1000.0);
        }
        assert_eq!(Size::of(0).bytes(), Some(0));
        assert_eq!(Size::UNKNOWN.bytes(), None);
        assert!(!Size::ABSENT.is_there());
    }

    #[test]
    fn dates_are_the_authors() {
        let date = |time, offset| {
            let mut collector = Collector::default();
            collector.add([1; 20], &[], (time, offset), "Ana", "one");
            collector.finish().date(0)
        };
        assert_eq!(date(0, 0), "1970-01-01");
        assert_eq!(date(951_782_400, 0), "2000-02-29");
        assert_eq!(date(1_798_761_599, 0), "2026-12-31");
        assert_eq!(date(1_798_761_599, 3600), "2027-01-01");
        assert_eq!(date(-1, 0), "1969-12-31");
    }

    /// `m` merges `b` into `a`'s line: `r` - `a` - `m`, `r` - `b` - `m`.
    fn diamond() -> Commits {
        let mut collector = Collector::default();
        let id = |name: u8| [name; 20];
        collector.add(id(b'm'), &[id(b'a'), id(b'b')], (3, 0), "Ana", "Merge b");
        collector.add(id(b'b'), &[id(b'r')], (2, 0), "Bruno", "Side");
        collector.add(id(b'a'), &[id(b'r')], (1, 0), "Ana", "Main");
        collector.add(id(b'r'), &[], (0, 0), "Ana", "Root");
        collector.finish()
    }

    #[test]
    fn branches_are_joined_at_their_ends() {
        let commits = diamond();
        let names: Vec<_> = (0..4).map(|age| commits.summary(age)).collect();
        assert_eq!(names, ["Root", "Main", "Side", "Merge b"]);
        assert_eq!(commits.beside(3, true), Some(2));
        assert_eq!(commits.beside(2, false), Some(3));
        assert_eq!(commits.beside(0, true), Some(2));
        assert_eq!(commits.beside(1, true), None);
        assert_eq!(commits.beside(3, false), None);
    }

    #[test]
    fn searching_goes_round() {
        let commits = diamond();
        let find = |from, older, query: &str| {
            commits.search(from, older, |age| commits.matches(age, query))
        };
        assert_eq!(find(3, true, "ana"), Some(1));
        assert_eq!(find(0, true, "ana"), Some(3));
        assert_eq!(find(0, false, "side"), Some(2));
        // the start of an id: `b` is 0x62
        assert_eq!(find(3, true, "6262626"), Some(2));
        assert_eq!(find(3, true, "nothing"), None);
    }

    #[test]
    fn a_moment_goes_from_branch_to_branch() {
        let commits = diamond();
        let mut paths = Paths::new("demo");
        let (one, two, three) = (
            paths.node("one", PathKind::File),
            paths.node("dir/two", PathKind::File),
            paths.node("dir/three", PathKind::File),
        );
        let (there, bigger) = (Size::of(5), Size::of(9));
        let changes = vec![
            Change::new(one, Size::ABSENT, there),
            Change::new(two, Size::ABSENT, there),
            // main
            Change::new(one, there, Size::ABSENT),
            // side
            Change::new(two, there, bigger),
            Change::new(three, Size::ABSENT, there),
            // the merge, against main
            Change::new(two, there, bigger),
            Change::new(three, Size::ABSENT, there),
        ];
        let mut history = History::default();
        let part = Part {
            nodes: paths.since(0).to_vec(),
            changes,
            counts: vec![2, 1, 2, 2],
            ..Part::default()
        };
        history.add(&commits, part);
        assert_eq!(history.path(three), "dir/three");
        let expected = [
            vec![(one, there), (two, there)],
            vec![(two, there)],
            vec![(one, there), (two, bigger), (three, there)],
            vec![(two, bigger), (three, there)],
        ];
        let mut moment = Moment::default();
        for to in [0, 3, 2, 1, 3, 0, 2, 2, 0, 1, 2, 3] {
            moment.go(&commits, &history, to, |_| {});
            let files: Vec<_> = moment
                .files()
                .map(|file| (file, moment.size(file)))
                .collect();
            assert_eq!(files, expected[to as usize], "at {to}");
        }
    }
}
