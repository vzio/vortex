//! Staging, unstaging and reverting some lines of a file.
//!
//! The index is read as HEAD with some of the changed lines of the working tree: for each line of
//! HEAD that the working tree doesn't have, whether the index lost it too, and for each new line,
//! whether the index has it. An action changes which lines those are, and the text is written
//! again from them: what isn't chosen stays as it was, to the byte.

use std::borrow::Cow;
use std::ops::Range;

use super::{apply, line_hunks, lines, touches, HunkState, LineHunk};

/// Some of the changed lines of a diff from HEAD to the working tree, by their numbers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lines {
    /// Lines of HEAD that the working tree doesn't have.
    pub old: Vec<bool>,
    /// Lines of the working tree that HEAD doesn't have.
    pub new: Vec<bool>,
}

impl Lines {
    /// None of the lines of a diff between texts of that many lines.
    fn none(old: usize, new: usize) -> Self {
        Self {
            old: vec![false; old],
            new: vec![false; new],
        }
    }

    pub fn has_old(&self, line: usize) -> bool {
        self.old.get(line) == Some(&true)
    }

    pub fn has_new(&self, line: usize) -> bool {
        self.new.get(line) == Some(&true)
    }

    /// How many new and how many old lines are in.
    pub fn count(&self) -> (usize, usize) {
        let count = |lines: &[bool]| lines.iter().filter(|line| **line).count();
        (count(&self.new), count(&self.old))
    }

    pub fn is_empty(&self) -> bool {
        self.count() == (0, 0)
    }

    fn set(&mut self, hunk: &LineHunk, to: bool) {
        self.old[range(&hunk.before)].fill(to);
        self.new[range(&hunk.after)].fill(to);
    }

    /// Of `hunk`: whether some of its lines are in, and whether all are.
    fn of(&self, hunk: &LineHunk) -> (bool, bool) {
        let old = range(&hunk.before).map(|line| self.has_old(line));
        let mut some = false;
        let mut all = true;
        for has in old.chain(range(&hunk.after).map(|line| self.has_new(line))) {
            some |= has;
            all &= has;
        }
        (some, all)
    }
}

/// How the lines of a text end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Lf,
    Crlf,
    Mixed,
}

impl Ending {
    /// `None` for a text without a line ending.
    pub fn of(text: &str) -> Option<Self> {
        let mut ending = None;
        for line in text.split_inclusive('\n') {
            let this = match line {
                line if line.ends_with("\r\n") => Ending::Crlf,
                line if line.ends_with('\n') => Ending::Lf,
                _ => continue,
            };
            match ending {
                None => ending = Some(this),
                Some(ending) if ending == this => (),
                Some(_) => return Some(Ending::Mixed),
            }
        }
        ending
    }
}

impl std::fmt::Display for Ending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Ending::Lf => "LF",
            Ending::Crlf => "CRLF",
            Ending::Mixed => "mixed",
        })
    }
}

/// The line endings of `head` and `work`, when all or some of them changed.
pub fn changed_endings(head: &str, work: &str) -> Option<(Ending, Ending)> {
    let (head, work) = (Ending::of(head)?, Ending::of(work)?);
    (head != work).then_some((head, work))
}

fn with_lf(text: &str) -> Cow<'_, str> {
    match text.contains("\r\n") {
        true => Cow::Owned(text.replace("\r\n", "\n")),
        false => Cow::Borrowed(text),
    }
}

/// The three versions of a file: HEAD, the index and the working tree.
///
/// Where each has line endings of one kind and they differ, the endings aren't part of the change:
/// the lines are compared without them, and a text that is written keeps those it has.
pub struct Change<'a> {
    head: Cow<'a, str>,
    index: Cow<'a, str>,
    work: Cow<'a, str>,
    /// Whether the texts are without their CRLF, and if so which of the index and the working
    /// tree have it.
    crlf: Option<(bool, bool)>,
    hunks: Vec<LineHunk>,
    /// The ending that a last line without one gets when it isn't the last any more.
    eol: &'static str,
}

impl<'a> Change<'a> {
    pub fn new(head: &'a str, index: &'a str, work: &'a str) -> Self {
        let endings = [head, index, work].map(Ending::of);
        let known = || endings.into_iter().flatten();
        let differ = known().any(|ending| Some(ending) != known().next());
        let (head, index, work, crlf) = match differ && known().all(|e| e != Ending::Mixed) {
            true => {
                let [head_end, index_end, work_end] = endings;
                let index_end = index_end.or(head_end).or(work_end);
                let work_end = work_end.or(index_end);
                let crlf = [index_end, work_end].map(|end| end == Some(Ending::Crlf));
                let crlf = Some((crlf[0], crlf[1]));
                (with_lf(head), with_lf(index), with_lf(work), crlf)
            }
            false => return Self::to_the_byte(head, index, work, line_hunks(head, work)),
        };
        let hunks = line_hunks(&head, &work);
        Self::with_endings(head, index, work, crlf, hunks)
    }

    /// With the line endings as part of the change, and the hunks of `line_hunks(head, work)`.
    pub fn to_the_byte(head: &'a str, index: &'a str, work: &'a str, hunks: Vec<LineHunk>) -> Self {
        Self::with_endings(head.into(), index.into(), work.into(), None, hunks)
    }

    fn with_endings(
        head: Cow<'a, str>,
        index: Cow<'a, str>,
        work: Cow<'a, str>,
        crlf: Option<(bool, bool)>,
        hunks: Vec<LineHunk>,
    ) -> Self {
        let eol = [&head, &work, &index]
            .into_iter()
            .find_map(|text| {
                text.split_inclusive('\n')
                    .next()
                    .filter(|l| l.ends_with('\n'))
            })
            .map_or("\n", |line| match line.ends_with("\r\n") {
                true => "\r\n",
                false => "\n",
            });
        Self {
            head,
            index,
            work,
            crlf,
            hunks,
            eol,
        }
    }

    /// The hunks of HEAD to the working tree.
    pub fn hunks(&self) -> &[LineHunk] {
        &self.hunks
    }

    /// The lines of `hunk`.
    pub fn lines_of(&self, hunk: &LineHunk) -> Lines {
        let mut lines = self.no_lines();
        if self.hunks.contains(hunk) {
            lines.set(hunk, true);
        }
        lines
    }

    /// The changed lines.
    pub fn all_lines(&self) -> Lines {
        let mut lines = self.no_lines();
        self.hunks.iter().for_each(|hunk| lines.set(hunk, true));
        lines
    }

    pub fn no_lines(&self) -> Lines {
        Lines::none(lines(&self.head).len(), lines(&self.work).len())
    }

    /// The changed lines that the index has, `None` when it isn't HEAD with some of them. Where
    /// lines repeat, more than one choice of them gives the same index: it is `known`, if that is
    /// one of them, else one with as few hunks as possible in part.
    pub fn staged(&self, known: Option<&Lines>) -> Option<Lines> {
        if let Some(known) = known {
            let none = self.no_lines();
            if (known.old.len(), known.new.len()) == (none.old.len(), none.new.len())
                && self.with(known) == self.index
            {
                return Some(known.clone());
            }
        }
        let staged = parse(
            &lines(&self.head),
            &lines(&self.index),
            &lines(&self.work),
            &self.hunks,
            self.eol,
        )?;
        (self.with(&staged) == self.index).then_some(staged)
    }

    /// HEAD with these changed lines.
    fn with(&self, lines: &Lines) -> String {
        merge(&self.head, &self.work, &self.hunks, self.eol, lines)
    }

    /// Whether the index has the change of each hunk.
    pub fn states(&self, staged: Option<&Lines>) -> Vec<HunkState> {
        if let Some(staged) = staged {
            let state = |hunk| match staged.of(hunk) {
                (_, true) => HunkState::Staged,
                (true, _) => HunkState::PartlyStaged,
                _ => HunkState::Unstaged,
            };
            return self.hunks.iter().map(state).collect();
        }
        let staged = line_hunks(&self.head, &self.index);
        let unstaged = line_hunks(&self.index, &self.work);
        let state = |hunk: &LineHunk| {
            let has_staged = staged.iter().any(|s| touches(&s.before, &hunk.before));
            let has_unstaged = unstaged.iter().any(|u| touches(&u.after, &hunk.after));
            match (has_staged, has_unstaged) {
                (true, true) => HunkState::PartlyStaged,
                (true, false) => HunkState::Staged,
                (false, _) => HunkState::Unstaged,
            }
        };
        self.hunks.iter().map(state).collect()
    }

    /// The index with the `chosen` lines staged too: the text, and the lines it then has.
    /// `staged` is what [`Self::staged`] says.
    pub fn stage(&self, chosen: &Lines, staged: Option<&Lines>) -> (String, Option<Lines>) {
        match staged {
            Some(staged) => self.index_with(combine(staged, chosen, |has, chosen| has || chosen)),
            None => (self.to_index(self.stage_by_diff(chosen)), None),
        }
    }

    /// The index with the `chosen` lines as HEAD has them.
    pub fn unstage(&self, chosen: &Lines, staged: Option<&Lines>) -> (String, Option<Lines>) {
        match staged {
            Some(staged) => self.index_with(combine(staged, chosen, |has, chosen| has && !chosen)),
            None => (self.to_index(self.unstage_by_diff(chosen)), None),
        }
    }

    /// The working tree with the `chosen` lines as the index has them: what is staged stays.
    pub fn revert(&self, chosen: &Lines, staged: Option<&Lines>) -> String {
        let work = match staged {
            Some(staged) => {
                let kept = combine(staged, chosen, |staged, chosen| staged || !chosen);
                self.with(&kept)
            }
            None => self.revert_by_diff(chosen),
        };
        with_crlf(work, self.crlf.is_some_and(|(_, work)| work))
    }

    fn index_with(&self, staged: Lines) -> (String, Option<Lines>) {
        (self.to_index(self.with(&staged)), Some(staged))
    }

    fn to_index(&self, text: String) -> String {
        with_crlf(text, self.crlf.is_some_and(|(index, _)| index))
    }

    // -- an index with lines of its own -----------------------------------------------------
    //
    // It has a version of some lines that is in neither HEAD nor the working tree, or has them in
    // another order. The diffs of the index say what each of its lines is. One of its own goes
    // with the line of HEAD it took the place of.

    fn stage_by_diff(&self, chosen: &Lines) -> String {
        let mut index = self.index.to_string();
        for hunk in self.whole(chosen) {
            let hunks = line_hunks(&index, &self.work);
            index = apply(&index, &self.work, &hunks, |h| {
                touches(&h.after, &hunk.after)
            });
        }
        let hunks = line_hunks(&index, &self.work);
        let own = Own::new(&self.head, &index, &self.work);
        let gone = |line: usize| match own.head_line(line) {
            Some(head) => chosen.has_old(head),
            None => own.replaced(line).is_some_and(|head| chosen.has_old(head)),
        };
        let lines = Lines {
            old: (0..lines(&index).len()).map(gone).collect(),
            new: chosen.new.clone(),
        };
        merge(&index, &self.work, &hunks, self.eol, &lines)
    }

    fn unstage_by_diff(&self, chosen: &Lines) -> String {
        let mut index = self.index.to_string();
        for hunk in self.whole(chosen) {
            let hunks = line_hunks(&index, &self.head);
            index = apply(&index, &self.head, &hunks, |h| {
                touches(&h.after, &hunk.before)
            });
        }
        let hunks = line_hunks(&index, &self.head);
        let own = Own::new(&self.head, &index, &self.work);
        let gone = |line: usize| match own.work_line(line) {
            Some(work) => chosen.has_new(work),
            None => own.replaced(line).is_some_and(|head| chosen.has_old(head)),
        };
        let lines = Lines {
            old: (0..lines(&index).len()).map(gone).collect(),
            new: chosen.old.clone(),
        };
        merge(&index, &self.head, &hunks, self.eol, &lines)
    }

    fn revert_by_diff(&self, chosen: &Lines) -> String {
        let hunks = line_hunks(&self.work, &self.index);
        let whole: Vec<_> = self.whole(chosen).collect();
        let own = Own::new(&self.head, &self.index, &self.work);
        let back = |line: usize| match own.head_line(line) {
            Some(head) => chosen.has_old(head),
            None => own.replaced(line).is_some_and(|head| chosen.has_old(head)),
        };
        let mut lines = Lines {
            old: chosen.new.clone(),
            new: (0..lines(&self.index).len()).map(back).collect(),
        };
        for hunk in &hunks {
            if whole
                .iter()
                .any(|whole| touches(&hunk.before, &whole.after))
            {
                lines.set(hunk, true);
            }
        }
        merge(&self.work, &self.index, &hunks, self.eol, &lines)
    }

    /// The hunks that all the lines are chosen of.
    fn whole<'b>(&'b self, chosen: &'b Lines) -> impl Iterator<Item = &'b LineHunk> {
        self.hunks.iter().filter(|hunk| chosen.of(hunk).1)
    }
}

fn with_crlf(text: String, crlf: bool) -> String {
    match crlf {
        true => text.replace('\n', "\r\n"),
        false => text,
    }
}

fn range(range: &Range<u32>) -> Range<usize> {
    range.start as usize..range.end as usize
}

fn combine(a: &Lines, b: &Lines, with: impl Fn(bool, bool) -> bool) -> Lines {
    let each = |a: &[bool], b: &[bool]| -> Vec<bool> {
        let b = b.iter().copied().chain(std::iter::repeat(false));
        a.iter().zip(b).map(|(a, b)| with(*a, b)).collect()
    };
    Lines {
        old: each(&a.old, &b.old),
        new: each(&a.new, &b.new),
    }
}

/// `before` without the `old` lines of its hunks and with the `new` ones of `after`. Row by row,
/// as the lines of a hunk are side by side: the first old line, the first new one, the second old
/// line, and so on, so that a changed line that is taken alone stays where it is.
fn merge(before: &str, after: &str, hunks: &[LineHunk], eol: &str, change: &Lines) -> String {
    let before_lines = lines(before);
    let after_lines = lines(after);
    let mut out = String::with_capacity(before.len().max(after.len()));
    let mut push = |line: &str| {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(eol);
        }
        out.push_str(line);
    };
    let mut at = 0;
    for hunk in hunks {
        let (old, new) = (range(&hunk.before), range(&hunk.after));
        before_lines[at..old.start]
            .iter()
            .for_each(|line| push(line));
        at = old.end;
        for row in 0..old.len().max(new.len()) {
            let (old, new) = (old.start + row, new.start + row);
            if old < hunk.before.end as usize && !change.has_old(old) {
                push(before_lines[old]);
            }
            if new < hunk.after.end as usize && change.has_new(new) {
                push(after_lines[new]);
            }
        }
    }
    before_lines[at..].iter().for_each(|line| push(line));
    out
}

/// Where the lines of an index are from.
struct Own {
    from_head: Vec<LineHunk>,
    from_work: Vec<LineHunk>,
}

impl Own {
    fn new(head: &str, index: &str, work: &str) -> Self {
        Self {
            from_head: line_hunks(head, index),
            from_work: line_hunks(work, index),
        }
    }

    fn same(hunks: &[LineHunk], line: usize) -> Option<usize> {
        let line = line as u32;
        let mut moved = 0i64;
        for hunk in hunks {
            if line < hunk.after.start {
                break;
            }
            if line < hunk.after.end {
                return None;
            }
            moved = i64::from(hunk.before.end) - i64::from(hunk.after.end);
        }
        usize::try_from(i64::from(line) + moved).ok()
    }

    /// The line of HEAD that this line of the index is.
    fn head_line(&self, line: usize) -> Option<usize> {
        Self::same(&self.from_head, line)
    }

    /// The line of the working tree that this line of the index is.
    fn work_line(&self, line: usize) -> Option<usize> {
        Self::same(&self.from_work, line)
    }

    /// The line of HEAD whose place this line of the index took.
    fn replaced(&self, line: usize) -> Option<usize> {
        let line = line as u32;
        let hunk = self.from_head.iter().find(|h| h.after.contains(&line))?;
        let last = hunk.before.end.checked_sub(1)?;
        let row = hunk.before.start + (line - hunk.after.start);
        (!hunk.before.is_empty()).then(|| row.min(last) as usize)
    }
}

/// The most states that are looked at to read an index: a hunk of thousands of lines that are all
/// the same is given up on.
const MOST_STATES: usize = 2_000_000;

/// One way to read the index up to a place.
#[derive(Clone, Copy)]
struct State {
    /// Hunks that are in the index in part, then rows of them with one side only.
    cost: (u32, u32),
    /// The step that led here, in `steps`.
    step: usize,
}

struct Step {
    from: usize,
    what: Taken,
}

#[derive(Clone, Copy)]
enum Taken {
    Start,
    /// A row of a hunk: whether the old line is gone, and whether the new one is there.
    Row {
        old: usize,
        new: usize,
        gone: bool,
        there: bool,
    },
    Hunk {
        hunk: usize,
        staged: bool,
    },
}

/// The states after a part of the texts, by the number of lines of the index that were read, from
/// the first possible one.
struct States {
    first: usize,
    states: Vec<Option<State>>,
}

impl States {
    fn new(bounds: (usize, usize)) -> Self {
        let (first, last) = bounds;
        Self {
            first,
            states: vec![None; (last + 1).saturating_sub(first)],
        }
    }

    fn all(&self) -> impl Iterator<Item = (usize, State)> + '_ {
        let states = self.states.iter().enumerate();
        states.filter_map(|(n, state)| Some((self.first + n, (*state)?)))
    }

    fn add(
        &mut self,
        at: usize,
        cost: (u32, u32),
        from: usize,
        what: Taken,
        steps: &mut Vec<Step>,
    ) {
        let Some(state) = at
            .checked_sub(self.first)
            .and_then(|n| self.states.get_mut(n))
        else {
            return;
        };
        if state.is_none_or(|state| cost < state.cost) {
            steps.push(Step { from, what });
            let step = steps.len() - 1;
            *state = Some(State { cost, step });
        }
    }
}

/// Which changed lines the index has. Diffs of the index can't tell: where lines repeat, they line
/// the texts up in other ways than the diff of HEAD and the working tree does.
fn parse(
    head: &[&str],
    index: &[&str],
    work: &[&str],
    hunks: &[LineHunk],
    eol: &str,
) -> Option<Lines> {
    let mut found = Lines::none(head.len(), work.len());
    if index == head {
        return Some(found);
    }
    if index == work {
        hunks.iter().for_each(|hunk| found.set(hunk, true));
        return Some(found);
    }
    // a line without an ending gets one when it isn't the last
    let is = |line: &str, at: usize| {
        index.get(at).is_some_and(|other| {
            *other == line
                || (!line.ends_with('\n')
                    && at + 1 < index.len()
                    && other.strip_prefix(line) == Some(eol))
        })
    };

    // The lines of the index that can have been read before each line of the texts, in the order
    // of `merge`: no more than fit in what is before it, no fewer than what is after it leaves.
    let mut texts: Vec<&str> = Vec::with_capacity(head.len() + work.len());
    let mut rows = Vec::new();
    let mut at = 0;
    for hunk in hunks {
        let (old, new) = (range(&hunk.before), range(&hunk.after));
        texts.extend(&head[at..old.start]);
        at = old.end;
        for row in 0..old.len().max(new.len()) {
            rows.push(texts.len());
            texts.extend(head[old.clone()].get(row));
            texts.extend(work[new.clone()].get(row));
        }
        rows.push(texts.len());
    }
    texts.extend(&head[at..]);
    let mut most = Vec::with_capacity(texts.len() + 1);
    most.push(0);
    for text in &texts {
        let read = most[most.len() - 1];
        most.push(read + usize::from(is(text, read)));
    }
    let mut least = vec![index.len(); texts.len() + 1];
    for (n, text) in texts.iter().enumerate().rev() {
        let left = least[n + 1];
        least[n] = left - usize::from(left > 0 && is(text, left - 1));
    }
    let bounds = |text: usize| (least[text], most[text]);
    let mut rows = rows.into_iter();

    let mut steps = vec![Step {
        from: 0,
        what: Taken::Start,
    }];
    let mut states = States::new((0, 0));
    states.states[0] = Some(State {
        cost: (0, 0),
        step: 0,
    });
    let mut looked_at = 0;
    let mut at = 0;
    // the states after lines that both texts have
    let read = |states: &States, lines: &[&str], bounds| {
        let mut next = States::new(bounds);
        for (from, state) in states.all() {
            let end = from + lines.len();
            if (from..).zip(lines).all(|(at, line)| is(line, at)) {
                if let Some(next) = end
                    .checked_sub(next.first)
                    .and_then(|n| next.states.get_mut(n))
                {
                    *next = Some(state);
                }
            }
        }
        next
    };
    for (n, hunk) in hunks.iter().enumerate() {
        let (old, new) = (range(&hunk.before), range(&hunk.after));
        let mut row_start = rows.next()?;
        let start = read(&states, &head[at..old.start], bounds(row_start));
        at = old.end;

        // line by line
        let mut last = States {
            first: start.first,
            states: start.states.clone(),
        };
        for state in last.states.iter_mut().flatten() {
            state.cost.0 += 1;
        }
        for row in 0..old.len().max(new.len()) {
            row_start = rows.next()?;
            let mut next = States::new(bounds(row_start));
            looked_at += last.states.len();
            if looked_at > MOST_STATES {
                return None;
            }
            let (old_line, new_line) = (head[old.clone()].get(row), work[new.clone()].get(row));
            let (old, new) = (old.start + row, new.start + row);
            for (from, state) in last.all() {
                for (gone, there) in [(false, false), (true, false), (false, true), (true, true)] {
                    if (gone && old_line.is_none()) || (there && new_line.is_none()) {
                        continue;
                    }
                    let mut end = from;
                    let parts = [old_line.filter(|_| !gone), new_line.filter(|_| there)];
                    let fits = parts.into_iter().flatten().all(|line| {
                        end += 1;
                        is(line, end - 1)
                    });
                    if !fits {
                        continue;
                    }
                    let one_side = old_line.is_some() && new_line.is_some() && gone != there;
                    let cost = (state.cost.0, state.cost.1 + u32::from(one_side));
                    let what = Taken::Row {
                        old,
                        new,
                        gone,
                        there,
                    };
                    next.add(end, cost, state.step, what, &mut steps);
                }
            }
            last = next;
        }

        // or as a whole
        for (from, state) in start.all() {
            for (lines, staged) in [(&head[old.clone()], false), (&work[new.clone()], true)] {
                if (from..).zip(lines).all(|(at, line)| is(line, at)) {
                    let what = Taken::Hunk { hunk: n, staged };
                    last.add(from + lines.len(), state.cost, state.step, what, &mut steps);
                }
            }
        }
        states = last;
    }
    let states = read(&states, &head[at..], (index.len(), index.len()));
    let mut step = states.states.first().copied()??.step;
    loop {
        match steps[step].what {
            Taken::Start => return Some(found),
            Taken::Row {
                old,
                new,
                gone,
                there,
            } => {
                if gone {
                    found.old[old] = true;
                }
                if there {
                    found.new[new] = true;
                }
            }
            Taken::Hunk { hunk, staged } => found.set(&hunks[hunk], staged),
        }
        step = steps[step].from;
    }
}

#[cfg(test)]
#[path = "change_test.rs"]
mod tests;
