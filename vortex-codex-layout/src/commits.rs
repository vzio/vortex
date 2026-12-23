//! The commit graph: which row each commit has, and the lines of the branches beside it.
//!
//! Pure, as the rest of this crate: commits in, rows out.
//!
//! - **Order** ([`order`]): the newest first, every commit above its parents, and the commits a
//!   merge brought right under it, before the branch it went into goes on. So a branch is one
//!   piece, whatever the dates of its commits, and a merge that brought back a long branch looks
//!   like one.
//! - **Lanes** ([`rows`]): the branch of HEAD, its first parents down to the first commit, has the
//!   first lane to itself. Any other branch takes the free lane nearest to it when a merge brings
//!   it in, and keeps it down to the commit it began at.
//! - **One row per commit**: a merge opens its lanes and a fork closes them in the row of the
//!   commit, so no row holds lines alone.
//! - **At most [`LANES`] lanes**: a branch beyond them has none, and its commits stand in the last
//!   one. What a row holds is a few bits per lane, whatever the history.

/// The most lanes drawn.
pub const LANES: usize = 32;

/// A commit's place in the list given: an index.
pub type Commit = u32;

/// The parents of each commit, the first parent first, all in one list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parents {
    starts: Vec<u32>,
    all: Vec<Commit>,
}

impl Parents {
    /// Adds the next commit.
    pub fn push(&mut self, parents: impl IntoIterator<Item = Commit>) {
        if self.starts.is_empty() {
            self.starts.push(0);
        }
        self.all.extend(parents);
        self.starts.push(self.all.len() as u32);
    }

    pub fn len(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn of(&self, commit: Commit) -> &[Commit] {
        let at = commit as usize;
        &self.all[self.starts[at] as usize..self.starts[at + 1] as usize]
    }

    /// The same commits by their children.
    pub fn children(&self) -> Parents {
        let len = self.len();
        let mut starts = vec![0u32; len + 1];
        for &parent in &self.all {
            starts[parent as usize + 1] += 1;
        }
        for at in 0..len {
            starts[at + 1] += starts[at];
        }
        let mut next = starts.clone();
        let mut all = vec![0; self.all.len()];
        for commit in 0..len as Commit {
            for &parent in self.of(commit) {
                let slot = &mut next[parent as usize];
                all[*slot as usize] = commit;
                *slot += 1;
            }
        }
        Parents { starts, all }
    }

    /// The bytes it takes.
    pub fn bytes(&self) -> usize {
        (self.starts.capacity() + self.all.capacity()) * std::mem::size_of::<u32>()
    }
}

/// The commits reachable from `head`, the newest first: each above all of its parents, the
/// branches a merge brought right under it.
pub fn order(parents: &Parents, head: Commit) -> Vec<Commit> {
    let mut children = vec![0u32; parents.len()];
    let mut reached = vec![false; parents.len()];
    let mut stack = vec![head];
    if let Some(head) = reached.get_mut(head as usize) {
        *head = true;
    } else {
        return Vec::new();
    }
    while let Some(commit) = stack.pop() {
        for &parent in parents.of(commit) {
            children[parent as usize] += 1;
            if !std::mem::replace(&mut reached[parent as usize], true) {
                stack.push(parent);
            }
        }
    }
    let mut out = Vec::new();
    stack.push(head);
    while let Some(commit) = stack.pop() {
        out.push(commit);
        // the last one pushed comes next: the first parent waits for the branches brought in
        for &parent in parents.of(commit) {
            let left = &mut children[parent as usize];
            *left -= 1;
            if *left == 0 {
                stack.push(parent);
            }
        }
    }
    out
}

/// The row of a commit: its lane, and what the lines of the others do beside it, a bit per lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Row {
    pub lane: u8,
    /// The lanes with a line from the row above.
    pub above: u32,
    /// The lanes with a line to the row below.
    pub below: u32,
    /// The lanes joined to the commit in this row: the branches it brings in, and the ones that
    /// began at it.
    pub joined: u32,
}

impl Row {
    /// How many lanes it needs.
    pub fn width(&self) -> usize {
        let used = self.above | self.below | self.joined | 1 << self.lane;
        (u32::BITS - used.leading_zeros()) as usize
    }
}

/// The row of each commit of `order` (as [`order`] gives them, HEAD first).
pub fn rows(parents: &Parents, order: &[Commit]) -> Vec<Row> {
    // the branch of HEAD
    let mut main = vec![false; parents.len()];
    let mut at = order.first().copied();
    while let Some(commit) = at {
        main[commit as usize] = true;
        at = parents.of(commit).first().copied();
    }
    // the commit each lane goes down to
    let mut lanes: [Option<Commit>; LANES] = [None; LANES];
    let alive = |lanes: &[Option<Commit>; LANES]| {
        (0..LANES).fold(0u32, |bits, lane| {
            bits | u32::from(lanes[lane].is_some()) << lane
        })
    };
    let mut out = Vec::with_capacity(order.len());
    for &commit in order {
        let above = alive(&lanes);
        let waiting = |lanes: &[Option<Commit>; LANES]| {
            (0..LANES)
                .filter(|&lane| lanes[lane] == Some(commit))
                .fold(0u32, |bits, lane| bits | 1 << lane)
        };
        let ends = waiting(&lanes);
        let lane = match main[commit as usize] {
            true => 0,
            // (none: a branch beyond the last lane)
            false if ends == 0 => LANES - 1,
            false => ends.trailing_zeros() as usize,
        };
        for slot in &mut lanes {
            if *slot == Some(commit) {
                *slot = None;
            }
        }
        let mut joined = ends & !(1 << lane);
        for (index, &parent) in parents.of(commit).iter().enumerate() {
            if index == 0 && lanes[lane].is_none() {
                // its own branch goes on, down to where it began
                lanes[lane] = Some(parent);
                continue;
            }
            // a branch that is drawn already is joined where it is
            let there = (0..LANES).find(|&at| lanes[at] == Some(parent));
            let free = || {
                (lane + 1..LANES)
                    .chain(1..lane)
                    .find(|&at| lanes[at].is_none())
            };
            let Some(at) = there.filter(|&at| at != lane).or_else(free) else {
                continue;
            };
            lanes[at] = Some(parent);
            joined |= 1 << at;
        }
        out.push(Row {
            lane: lane as u8,
            above,
            below: alive(&lanes),
            joined,
        });
    }
    out
}

/// What a cell of the graph draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub ch: char,
    /// The lane whose line it is: `None` for a blank.
    pub lane: Option<u8>,
    /// It is the commit.
    pub commit: bool,
}

/// The cells of `row`: two for each lane but the last, which has one.
pub fn marks(row: &Row) -> Vec<Mark> {
    let width = row.width();
    let own = row.lane as usize;
    let bit = |bits: u32, lane: usize| bits >> lane & 1 == 1;
    // the horizontal line, from the commit to the farthest lanes it joins
    let reach = row.joined | 1 << own;
    let (left, right) = (
        reach.trailing_zeros() as usize,
        (u32::BITS - 1 - reach.leading_zeros()) as usize,
    );
    // the lane a horizontal line leads to: the nearest joined one away from the commit
    let leads = |lane: usize| match lane > own {
        true => (lane..LANES).find(|&at| bit(row.joined, at)),
        false => (0..=lane).rev().find(|&at| bit(row.joined, at)),
    };
    let mut out = Vec::with_capacity(width * 2);
    for lane in 0..width {
        let (up, down) = (bit(row.above, lane), bit(row.below, lane));
        let (to_left, to_right) = (lane > left && lane <= right, lane >= left && lane < right);
        let ch = match (up, down, to_left, to_right) {
            _ if lane == own => '●',
            (false, false, false, false) => ' ',
            (true, true, false, false) => '│',
            (true, false, false, false) => '╵',
            (false, true, false, false) => '╷',
            // passed by a line to a lane farther out, or joined to it on its way
            (true, true, true, true) => '┼',
            (true, true, true, false) => '┤',
            (true, true, false, true) => '├',
            (false, true, true, false) => '╮',
            (false, true, false, true) => '╭',
            (true, false, true, false) => '╯',
            (true, false, false, true) => '╰',
            (false, true, true, true) => '┬',
            (true, false, true, true) => '┴',
            (false, false, _, _) => '─',
        };
        let line = match ch {
            ' ' => None,
            '─' => leads(lane),
            _ => Some(lane),
        };
        out.push(Mark {
            ch,
            lane: line.map(|lane| lane as u8),
            commit: lane == own,
        });
        if lane + 1 < width {
            let joins = lane >= left && lane < right;
            let to = match lane >= own {
                true => leads(lane + 1),
                false => leads(lane),
            };
            out.push(Mark {
                ch: if joins { '─' } else { ' ' },
                lane: to.filter(|_| joins).map(|lane| lane as u8),
                commit: false,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A history as lines of `name: its parents`, HEAD's first, and its graph.
    fn draw(history: &str) -> String {
        let lines: Vec<(&str, Vec<&str>)> = history
            .lines()
            .filter_map(|line| line.trim().split_once(':'))
            .map(|(name, parents)| (name, parents.split_whitespace().collect()))
            .collect();
        let find = |name: &str| lines.iter().position(|line| line.0 == name).unwrap() as Commit;
        let mut parents = Parents::default();
        for (_, line) in &lines {
            parents.push(line.iter().map(|name| find(name)));
        }
        let order = order(&parents, 0);
        rows(&parents, &order)
            .iter()
            .zip(&order)
            .map(|(row, &commit)| {
                let marks: String = marks(row).iter().map(|mark| mark.ch).collect();
                format!("{marks}  {}\n", lines[commit as usize].0)
            })
            .collect()
    }

    #[track_caller]
    fn check(history: &str, expected: &[&str]) {
        let drawn = draw(history);
        assert_eq!(drawn.lines().collect::<Vec<_>>(), expected, "\n{drawn}");
    }

    #[test]
    fn a_line() {
        check("c: b\nb: a\na:", &["●  c", "●  b", "●  a"]);
    }

    #[test]
    fn a_branch_and_its_merge() {
        check(
            "M: d c\nd: a\nc: b\nb: a\na:",
            &["●─╮  M", "│ ●  c", "│ ●  b", "● │  d", "●─╯  a"],
        );
    }

    #[test]
    fn long_branches_beside_the_main_one() {
        check(
            "M: e y\ne: d\nd: N\nN: c w\nc: b\nb: a\ny: x\nx: a\nw: v\nv: b\na:",
            &[
                "●─╮  M",
                "│ ●  y",
                "│ ●  x",
                "● │  e",
                "● │  d",
                "●─┼─╮  N",
                "│ │ ●  w",
                "│ │ ●  v",
                "● │ │  c",
                "●─┼─╯  b",
                "●─╯  a",
            ],
        );
    }

    #[test]
    fn merges_that_cross() {
        check(
            "M: P Q\nP: m s\nQ: s m\nm: a\ns: a\na:",
            &[
                "●─╮  M",
                "│ ●─╮  Q",
                "●─┤ │  P",
                "│ ● │  s",
                "●─┼─╯  m",
                "●─╯  a",
            ],
        );
    }

    #[test]
    fn several_roots() {
        check(
            "M: c z\nc: b\nb:\nz: y\ny:",
            &["●─╮  M", "│ ●  z", "│ ●  y", "●  c", "●  b"],
        );
    }

    #[test]
    fn an_octopus_merge() {
        check(
            "M: d x y z\nd: a\nx: a\ny: d\nz: a\na:",
            &[
                "●─┬─┬─╮  M",
                "│ │ │ ●  z",
                "│ │ ● │  y",
                "●─┼─╯ │  d",
                "│ ●   │  x",
                "●─┴───╯  a",
            ],
        );
    }

    #[test]
    fn the_main_branch_merged_into_another() {
        check(
            "M: d t\nd: c\nc: b\nt: u\nu: s c\ns: b\nb: a\na:",
            &[
                "●─╮  M",
                "│ ●  t",
                "│ ●─╮  u",
                "│ ● │  s",
                "● │ │  d",
                "●─┼─╯  c",
                "●─╯  b",
                "●  a",
            ],
        );
    }

    #[test]
    fn a_branch_of_a_branch() {
        check(
            "M: d t\nd: a\nt: s q\ns: r\nq: p\np: r\nr: a\na:",
            &[
                "●─╮  M",
                "│ ●─╮  t",
                "│ │ ●  q",
                "│ │ ●  p",
                "│ ● │  s",
                "│ ●─╯  r",
                "● │  d",
                "●─╯  a",
            ],
        );
    }

    #[test]
    fn branches_that_begin_at_one_commit() {
        check(
            "M: N x\nN: d y\nd: b\nx: b\ny: b\nb: a\na:",
            &[
                "●─╮  M",
                "│ ●  x",
                "●─┼─╮  N",
                "│ │ ●  y",
                "● │ │  d",
                "●─┴─╯  b",
                "●  a",
            ],
        );
    }

    /// Any history: each commit once, above its parents, and every line that leaves a row
    /// arrives in the next one.
    #[test]
    fn the_lines_of_any_history_are_whole() {
        let mut random = 7u64;
        let mut next = move |below: u64| {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            random % below
        };
        for size in [1, 2, 5, 40, 400, 3000] {
            let mut parents = Parents::default();
            for commit in 0..size as u64 {
                let left = size as u64 - commit - 1;
                let count = [1, 1, 1, 2, 2, 3, 0][next(7) as usize].min(left);
                let mut of: Vec<Commit> = (0..count)
                    .map(|_| (commit + 1 + next(left.min(1 + 30))) as Commit)
                    .collect();
                of.sort_unstable();
                of.dedup();
                if next(2) == 0 {
                    of.reverse();
                }
                parents.push(of);
            }
            let order = order(&parents, 0);
            let mut row_of = vec![None; size];
            for (row, &commit) in order.iter().enumerate() {
                assert_eq!(row_of[commit as usize].replace(row), None);
            }
            for &commit in &order {
                for &parent in parents.of(commit) {
                    assert!(row_of[parent as usize] > row_of[commit as usize]);
                }
            }
            let rows = rows(&parents, &order);
            assert_eq!((rows[0].above, rows[rows.len() - 1].below), (0, 0));
            for pair in rows.windows(2) {
                assert_eq!(pair[0].below, pair[1].above);
            }
            // the first parents of HEAD keep the first lane
            let mut at = Some(0);
            while let Some(commit) = at {
                assert_eq!(rows[row_of[commit as usize].unwrap()].lane, 0);
                at = parents.of(commit).first().copied();
            }
            for row in &rows {
                assert_eq!(marks(row).iter().filter(|mark| mark.commit).count(), 1);
            }
        }
    }
}
