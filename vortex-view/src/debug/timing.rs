//! Time per line: how long the thread playback follows was on the CPU at each line, how long it
//! waited there and how many instructions it ran, kept per line of the session so the code reads
//! as a rough profile.
//!
//! **What being watched costs.** Each request of a step is timed from when it is sent to when the
//! event of its stop arrives (not what the editor loads after it), and the thread's CPU time is
//! read before and after. Both include the debugger's own work, about the same for every step of a
//! kind: it is the median of the faster half of the last plain steps (one request, the same
//! function before and after), and for a step out the same over the last step outs (most leave a
//! cheap library call). The time asleep is what is left of the wall time without that cost and
//! without the time on the CPU. A time counts from the threshold on, and only when it is at least
//! what watching it cost: that cost varies about as much as it is, so a smaller time says nothing.
//! Instructions stand still while the program is stopped, so nothing is taken off them.
//!
//! **A line that calls functions.** A [`Visit`] of a line is open from the stop on it until the
//! thread's next stop in the same frame or in one under it, and what ran in between, in the
//! functions it called, is part of it. Visits are kept per frame, by the depth of the stack, so a
//! recursive call is a visit of its own. A line that is open in several frames at once counts the
//! outermost visit, which holds the others. After the thread moved untimed (at full speed, by a
//! manual step) the open visits are dropped: how long they took isn't known.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::spectator::ThreadKey;

/// Plain steps kept for the overhead.
const SAMPLES: usize = 32;
/// Plain steps needed before anything is labelled.
const MIN_SAMPLES: usize = 5;
/// Fewer instructions than this aren't shown: each stop can add a few of its own to the count.
pub const MIN_INSTRUCTIONS: u64 = 1000;

/// A reading of a thread's instruction counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Count {
    pub value: u64,
    /// How long the counter was wanted, and how long it had a place on the CPU.
    pub enabled: u64,
    pub running: u64,
}

impl Count {
    /// The instructions since `before`; `None` when the counter shared its place on the CPU with
    /// others meanwhile (the count would be an estimate), or didn't count.
    pub fn since(&self, before: &Count) -> Option<u64> {
        let counted = self.running.checked_sub(before.running)?;
        let wanted = self.enabled.checked_sub(before.enabled)?;
        let value = self.value.checked_sub(before.value)?;
        (counted == wanted && value > 0).then_some(value)
    }
}

/// The time spent on one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LineTime {
    /// The time on the CPU; `None` when it couldn't be read: `rest` is the whole time then.
    pub active: Option<Duration>,
    /// The time it waited.
    pub rest: Duration,
    /// Instructions run in user mode, when they could be counted at every visit.
    pub instructions: Option<u64>,
    /// Visits counted.
    pub hits: u32,
    /// Playback saw it call a function.
    pub calls: bool,
}

/// A stop of the thread: its frame, by the function and the depth of the stack, and the place in
/// it (none in code without a source).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    pub function: String,
    pub depth: usize,
    pub place: Option<(PathBuf, usize)>,
}

/// What a playback step took, as measured.
#[derive(Debug, Clone, Copy, Default)]
pub struct Measured<'a> {
    /// The time of its step in (or of the `continue` to the next line).
    pub step: Duration,
    /// The times of the step outs that brought it back to the code playback follows.
    pub outs: &'a [Duration],
    /// Hits of other threads on the way that stopped this one too.
    pub others: u32,
    pub cpu: Option<Duration>,
    pub instructions: Option<u64>,
}

/// What ran while a visit was open: as measured, with what it takes to know its cost, and the sum
/// of the steps whose own time counted.
#[derive(Debug, Clone, Copy)]
struct Spent {
    wall: Duration,
    cpu: Option<Duration>,
    instructions: Option<u64>,
    steps: u32,
    outs: u32,
    active: Duration,
    rest: Duration,
}

impl Default for Spent {
    fn default() -> Self {
        Self {
            wall: Duration::ZERO,
            cpu: Some(Duration::ZERO),
            instructions: Some(0),
            steps: 0,
            outs: 0,
            active: Duration::ZERO,
            rest: Duration::ZERO,
        }
    }
}

impl Spent {
    fn add(&mut self, other: &Spent) {
        self.wall += other.wall;
        self.cpu = self.cpu.zip(other.cpu).map(|(a, b)| a + b);
        self.instructions = self
            .instructions
            .zip(other.instructions)
            .map(|(a, b)| a + b);
        self.steps += other.steps;
        self.outs += other.outs;
        self.active += other.active;
        self.rest += other.rest;
    }
}

/// A line the thread is at, or whose call it is in.
#[derive(Debug, Clone)]
struct Visit {
    stop: Stop,
    spent: Spent,
    calls: bool,
    /// What visits of the same line inside this one were counted with.
    counted: LineTime,
}

impl Visit {
    fn new(stop: Stop) -> Self {
        Self {
            stop,
            spent: Spent::default(),
            calls: false,
            counted: LineTime::default(),
        }
    }
}

/// The times of a line: what it had after each stop that added to them, by the step number of the
/// stop in the history, so a rewind shows them as they were.
type Times = VecDeque<(usize, LineTime)>;

/// What a step costs, of one kind of time.
#[derive(Debug, Clone, Default)]
struct Costs {
    samples: VecDeque<Duration>,
    out_samples: VecDeque<Duration>,
}

impl Costs {
    fn sample(&mut self, step: Duration) {
        push(&mut self.samples, step);
    }

    fn step(&self) -> Option<Duration> {
        faster_median(&self.samples)
    }

    /// The step in's until enough step outs were seen.
    fn out(&self) -> Option<Duration> {
        faster_median(&self.out_samples).or_else(|| self.step())
    }

    fn of(&self, spent: &Spent) -> Option<Duration> {
        Some(self.step()? * spent.steps + self.out()? * spent.outs)
    }
}

#[derive(Debug, Clone)]
pub struct Timing {
    lines: HashMap<PathBuf, BTreeMap<usize, Times>>,
    wall: Costs,
    cpu: Costs,
    /// The thread timed, and its open visits, the outermost first.
    thread: Option<ThreadKey>,
    open: Vec<Visit>,
    /// Times shorter than this (after correction) don't count.
    pub threshold: Duration,
    pub enabled: bool,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            lines: HashMap::new(),
            wall: Costs::default(),
            cpu: Costs::default(),
            thread: None,
            open: Vec::new(),
            threshold: Duration::from_millis(1),
            enabled: true,
        }
    }
}

impl Timing {
    /// The measured cost of a step in; `None` until enough plain steps were seen.
    pub fn overhead(&self) -> Option<Duration> {
        self.wall.step()
    }

    /// A playback step of `thread` went from one stop to another. `at`: the step number of the
    /// stop it ended at, and `kept` that of the oldest stop a rewind can go to.
    pub fn step(
        &mut self,
        thread: ThreadKey,
        from: Stop,
        to: Stop,
        measured: Measured,
        at: usize,
        kept: usize,
    ) {
        if !self.enabled {
            return;
        }
        let same_frame = to.depth == from.depth && to.function == from.function;
        if same_frame && measured.outs.is_empty() && measured.others == 0 {
            self.wall.sample(measured.step);
            if let Some(cpu) = measured.cpu {
                self.cpu.sample(cpu);
            }
        }
        for out in measured.outs {
            push(&mut self.wall.out_samples, *out);
        }

        let continues =
            self.thread == Some(thread) && self.open.last().is_some_and(|visit| visit.stop == from);
        if !continues {
            self.thread = Some(thread);
            self.open.clear();
            self.open.push(Visit::new(from.clone()));
        }

        let mut spent = Spent {
            wall: measured.step + measured.outs.iter().sum::<Duration>(),
            cpu: measured.cpu,
            instructions: measured.instructions,
            steps: 1 + measured.others,
            outs: measured.outs.len() as u32,
            ..Spent::default()
        };
        let time = self.time(&spent);
        spent.active = time.active.unwrap_or_default();
        spent.rest = time.rest;

        let visit = self.open.last_mut().expect("the line left is open");
        visit.spent.add(&spent);
        visit.calls |= !measured.outs.is_empty() || to.depth > from.depth;

        while let Some(visit) = self.open.last() {
            let returned = visit.stop == to && from.depth > to.depth;
            if visit.stop.depth < to.depth || returned {
                break;
            }
            self.close(at, kept);
        }
        if self.open.last().is_none_or(|visit| visit.stop != to) || from.depth <= to.depth {
            self.open.push(Visit::new(to));
        }
    }

    /// The thread moved without being timed, or another one is followed: how long the lines it was
    /// in took isn't known any more.
    pub fn interrupt(&mut self) {
        self.open.clear();
    }

    /// The innermost open visit is over: its line gets its time, and the line that called gets
    /// what ran.
    fn close(&mut self, at: usize, kept: usize) {
        let Some(visit) = self.open.pop() else {
            return;
        };
        if let Some(caller) = self.open.last_mut() {
            caller.spent.add(&visit.spent);
        }
        let Some((path, line)) = visit.stop.place.clone() else {
            return;
        };
        let inside = visit.counted;
        let mut time = self.time(&visit.spent);
        // never less than the visits of the line inside it
        time.active = time
            .active
            .map(|active| active.max(inside.active.unwrap_or_default()));
        time.rest = time.rest.max(inside.rest);
        if time.active.unwrap_or_default().is_zero() && time.rest.is_zero() {
            return;
        }

        let times = self.lines.entry(path).or_default().entry(line).or_default();
        let mut total = match times.back() {
            Some((_, before)) => *before,
            None => LineTime {
                active: Some(Duration::ZERO),
                instructions: Some(0),
                ..LineTime::default()
            },
        };
        match (total.active, time.active) {
            (Some(sum), Some(active)) => {
                let new = active.saturating_sub(inside.active.unwrap_or_default());
                total.active = Some(sum + new);
                total.rest += time.rest.saturating_sub(inside.rest);
            }
            // from here on only the whole time is known
            (sum, active) => {
                let new = active.unwrap_or_default() + time.rest;
                let inside = inside.active.unwrap_or_default() + inside.rest;
                total.active = None;
                total.rest += sum.unwrap_or_default() + new.saturating_sub(inside);
            }
        }
        total.instructions = total
            .instructions
            .zip(visit.spent.instructions)
            .map(|(sum, ran)| sum + ran.saturating_sub(inside.instructions.unwrap_or_default()));
        total.hits += 1;
        total.calls |= visit.calls;

        // what no rewind can show any more goes
        while times.get(1).is_some_and(|(step, _)| *step <= kept) {
            times.pop_front();
        }
        match times.back_mut() {
            Some((step, last)) if *step == at => *last = total,
            _ => times.push_back((at, total)),
        }

        let outer = self
            .open
            .iter_mut()
            .rev()
            .find(|outer| outer.stop.place == visit.stop.place);
        if let Some(outer) = outer {
            let counted = &mut outer.counted;
            counted.active =
                Some(counted.active.unwrap_or_default() + time.active.unwrap_or_default());
            counted.rest += time.rest;
            counted.instructions = Some(
                counted.instructions.unwrap_or_default()
                    + visit.spent.instructions.unwrap_or_default(),
            );
        }
    }

    /// The time of `spent` that counts, without what watching it cost.
    fn time(&self, spent: &Spent) -> LineTime {
        let counts = |time: Duration, cost: Duration, steps: Duration| {
            if time >= self.threshold.max(cost) {
                time.max(steps)
            } else {
                steps
            }
        };
        let Some(cost) = self.wall.of(spent) else {
            return LineTime::default();
        };
        let wall = spent.wall.saturating_sub(cost);
        // the CPU can't have run longer than the step took
        let cpu = spent.cpu.map(|cpu| cpu.min(spent.wall));
        let Some((cpu, cpu_cost)) = cpu.zip(self.cpu.of(spent)) else {
            return LineTime {
                active: None,
                rest: counts(wall, cost, spent.active + spent.rest),
                ..LineTime::default()
            };
        };
        let active = cpu.saturating_sub(cpu_cost);
        LineTime {
            active: Some(counts(active, cpu_cost, spent.active)),
            rest: counts(wall.saturating_sub(active), cost, spent.rest),
            ..LineTime::default()
        }
    }

    /// A step's time without what stepping costs, whatever the threshold (nothing taken off
    /// before the overhead is calibrated).
    pub fn correct(&self, step: Duration, outs: &[Duration]) -> Duration {
        let overhead = self.wall.step().unwrap_or_default();
        let out_overhead = self.wall.out().unwrap_or_default();
        step.saturating_sub(overhead)
            + outs
                .iter()
                .map(|out| out.saturating_sub(out_overhead))
                .sum::<Duration>()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The labelled lines of a file, in order: now, or as they were at the stop with the step
    /// number `at`.
    pub fn file(&self, path: &Path, at: Option<usize>) -> impl Iterator<Item = (usize, &LineTime)> {
        self.lines
            .get(path)
            .into_iter()
            .flatten()
            .filter_map(move |(line, times)| {
                let shown = match at {
                    Some(at) => times.partition_point(|(step, _)| *step <= at),
                    None => times.len(),
                };
                Some((*line, &times.get(shown.checked_sub(1)?)?.1))
            })
    }

    /// The time of a line, now.
    pub fn line(&self, path: &Path, line: usize) -> Option<&LineTime> {
        Some(&self.lines.get(path)?.get(&line)?.back()?.1)
    }

    /// Gives a line a time, for tests of what draws it.
    pub fn set(&mut self, path: PathBuf, line: usize, time: LineTime) {
        self.lines
            .entry(path)
            .or_default()
            .insert(line, VecDeque::from([(0, time)]));
    }

    /// Forgets the labels (and keeps the calibration).
    pub fn clear_labels(&mut self) {
        self.lines.clear();
        for visit in &mut self.open {
            visit.counted = LineTime::default();
        }
    }

    /// Forgets everything, for a new session.
    pub fn clear(&mut self) {
        *self = Self {
            threshold: self.threshold,
            enabled: self.enabled,
            ..Self::default()
        };
    }
}

fn push(samples: &mut VecDeque<Duration>, sample: Duration) {
    samples.push_back(sample);
    while samples.len() > SAMPLES {
        samples.pop_front();
    }
}

/// The median of the faster half of `samples`: most steps are cheap, so this is what stepping
/// itself costs, whatever a few slow lines take. `None` with fewer than [`MIN_SAMPLES`].
fn faster_median(samples: &VecDeque<Duration>) -> Option<Duration> {
    if samples.len() < MIN_SAMPLES {
        return None;
    }
    let mut sorted: Vec<Duration> = samples.iter().copied().collect();
    sorted.sort();
    let faster = &sorted[..sorted.len().div_ceil(2)];
    Some(faster[faster.len() / 2])
}

/// `850 µs`, `3.2 ms`, `120 ms`, `1.4 s`, `75 s`.
pub fn format_duration(duration: Duration) -> String {
    let micros = duration.as_micros();
    if micros < 1000 {
        format!("{micros} µs")
    } else if micros < 10_000 {
        format!("{:.1} ms", micros as f64 / 1000.0)
    } else if micros < 1_000_000 {
        format!("{} ms", micros / 1000)
    } else if micros < 10_000_000 {
        format!("{:.1} s", micros as f64 / 1_000_000.0)
    } else {
        format!("{} s", micros / 1_000_000)
    }
}

/// `4.1M`, `12K`, `1.2G`: two or three digits, never rounded up to the next unit.
fn format_count(count: u64) -> String {
    let (unit, name) = match count {
        0..1_000 => return count.to_string(),
        1_000..1_000_000 => (1_000, "K"),
        1_000_000..1_000_000_000 => (1_000_000, "M"),
        _ => (1_000_000_000, "G"),
    };
    let tenths = count / (unit / 10);
    if tenths < 100 {
        format!("{}.{}{name}", tenths / 10, tenths % 10)
    } else {
        format!("{}{name}", tenths / 10)
    }
}

/// The labels of a line, the longest first, for the first one that fits:
/// `Σ 3 ms active · 9 ms slept · 4.1M instr ×12`, without the instructions, then without the
/// sleep. `calls`: the line calls functions, so the time is a total. Where the CPU time couldn't
/// be read, only the whole time is known: `12 ms`.
pub fn labels(time: &LineTime, calls: bool) -> Vec<String> {
    let mut parts = Vec::new();
    match time.active {
        Some(active) => {
            if !active.is_zero() {
                parts.push(format!("{} active", format_duration(active)));
            }
            if !time.rest.is_zero() {
                parts.push(format!("{} slept", format_duration(time.rest)));
            }
        }
        None => parts.push(format_duration(time.rest)),
    }
    if let Some(count) = time.instructions.filter(|n| *n >= MIN_INSTRUCTIONS) {
        parts.push(format!("{} instr", format_count(count)));
    }
    let sigma = if calls || time.calls { "Σ " } else { "" };
    let times = match time.hits {
        0 | 1 => String::new(),
        hits => format!(" ×{hits}"),
    };
    (1..=parts.len())
        .rev()
        .map(|kept| format!("{sigma}{}{times}", parts[..kept].join(" · ")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vortex_dap::registry::DebugAdapterId;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn key(thread: i64) -> ThreadKey {
        ThreadKey {
            session: DebugAdapterId::default(),
            thread: serde_json::from_value(serde_json::json!(thread)).unwrap(),
        }
    }

    const FILE: &str = "/w/main.rs";

    fn stop(function: &str, depth: usize, line: usize) -> Stop {
        Stop {
            function: function.into(),
            depth,
            place: Some((PathBuf::from(FILE), line)),
        }
    }

    /// A thread whose steps cost 2 ms of wall time and 1 ms of CPU.
    struct Thread {
        timing: Timing,
        here: Stop,
        at: usize,
    }

    impl Thread {
        fn at(here: Stop) -> Self {
            let mut timing = Timing::default();
            for _ in 0..SAMPLES {
                timing.wall.sample(ms(2));
                timing.cpu.sample(ms(1));
            }
            Self {
                timing,
                here,
                at: 0,
            }
        }

        /// Runs `active` and sleeps `slept` ms, on 1,000 instructions per ms, to the next stop.
        fn to(&mut self, next: Stop, active: u64, slept: u64) -> &mut Self {
            self.at += 1;
            let measured = Measured {
                step: ms(2 + active + slept),
                cpu: Some(ms(1 + active)),
                instructions: Some(1000 * active + 10),
                ..Measured::default()
            };
            let from = std::mem::replace(&mut self.here, next.clone());
            self.timing.step(key(1), from, next, measured, self.at, 0);
            self
        }

        fn label(&self, line: usize) -> String {
            self.label_at(line, None)
        }

        fn label_at(&self, line: usize, at: Option<usize>) -> String {
            let mut lines = self.timing.file(Path::new(FILE), at);
            let time = lines.find(|(other, _)| *other == line);
            time.map_or(String::new(), |(_, time)| labels(time, false)[0].clone())
        }
    }

    #[test]
    fn nothing_is_labelled_until_calibrated() {
        let mut timing = Timing::default();
        for at in 0..MIN_SAMPLES - 1 {
            let measured = Measured {
                step: ms(50),
                ..Measured::default()
            };
            timing.step(key(1), stop("f", 1, 1), stop("f", 1, 1), measured, at, 0);
        }
        assert!(timing.overhead().is_none());
        assert!(timing.is_empty());
    }

    #[test]
    fn a_line_shows_what_ran_and_what_slept_without_what_watching_costs() {
        let mut thread = Thread::at(stop("main", 1, 1));
        thread
            .to(stop("main", 1, 2), 3, 9)
            .to(stop("main", 1, 3), 0, 0)
            .to(stop("main", 1, 4), 5, 0)
            .to(stop("main", 1, 5), 0, 30);
        assert_eq!(thread.label(1), "3.0 ms active · 9.0 ms slept · 3.0K instr");
        assert_eq!(thread.label(2), "", "a cheap line stays clean");
        assert_eq!(thread.label(3), "5.0 ms active · 5.0K instr");
        // the few instructions of the step itself say nothing
        assert_eq!(thread.label(4), "30 ms slept");
    }

    #[test]
    fn a_time_under_what_watching_it_costs_does_not_count() {
        let mut thread = Thread::at(stop("main", 1, 1));
        thread.timing.threshold = Duration::ZERO;
        let half = Measured {
            step: Duration::from_micros(3500),
            cpu: Some(Duration::from_micros(1500)),
            ..Measured::default()
        };
        let (from, to) = (stop("main", 1, 1), stop("main", 1, 2));
        thread.timing.step(key(1), from, to, half, 1, 0);
        assert_eq!(thread.label(1), "");
    }

    #[test]
    fn slow_lines_dont_move_the_calibration_much() {
        let mut timing = Timing::default();
        for i in 0..32 {
            // a third of the plain steps are slow
            timing.wall.sample(if i % 3 == 0 { ms(80) } else { ms(2) });
        }
        assert_eq!(timing.overhead(), Some(ms(2)));
    }

    #[test]
    fn a_call_shows_the_total_until_it_returns() {
        let mut thread = Thread::at(stop("main", 1, 1));
        thread
            .to(stop("work", 2, 10), 2, 0)
            .to(stop("work", 2, 11), 4, 0)
            .to(stop("deep", 3, 20), 0, 0)
            .to(stop("work", 2, 11), 0, 20);
        assert_eq!(thread.label(1), "", "it hasn't returned");
        assert_eq!(thread.label(20), "20 ms slept");
        // the call returned to the middle of its line, which goes on
        assert_eq!(thread.label(11), "");
        thread.to(stop("main", 1, 2), 5, 0);
        assert_eq!(thread.label(10), "4.0 ms active · 4.0K instr");
        assert_eq!(
            thread.label(11),
            "Σ 5.0 ms active · 20 ms slept · 5.0K instr"
        );
        assert_eq!(thread.label(1), "Σ 11 ms active · 20 ms slept · 11K instr");
    }

    #[test]
    fn a_call_that_was_stepped_over_is_a_total_too() {
        let mut thread = Thread::at(stop("main", 1, 1));
        let measured = Measured {
            step: ms(2),
            outs: &[ms(42)],
            cpu: Some(ms(2)),
            ..Measured::default()
        };
        let (from, to) = (stop("main", 1, 1), stop("main", 1, 2));
        thread.timing.step(key(1), from, to, measured, 1, 0);
        assert_eq!(thread.label(1), "Σ 40 ms slept");
    }

    #[test]
    fn two_calls_on_one_line_are_one_visit() {
        let mut thread = Thread::at(stop("main", 1, 1));
        thread
            .to(stop("f", 2, 10), 0, 0)
            // f returned into the line's next call
            .to(stop("g", 2, 20), 3, 0)
            .to(stop("main", 1, 2), 4, 0);
        assert_eq!(thread.label(1), "Σ 7.0 ms active · 7.0K instr");
    }

    #[test]
    fn visits_add_up() {
        let mut thread = Thread::at(stop("main", 1, 1));
        for _ in 0..12 {
            thread
                .to(stop("f", 2, 10), 0, 0)
                .to(stop("main", 1, 2), 120, 0)
                .to(stop("main", 1, 1), 0, 0);
        }
        assert_eq!(thread.label(1), "Σ 1.4 s active · 1.4M instr ×12");
    }

    #[test]
    fn recursion_is_counted_once() {
        // f(2) calls f(1) calls f(0) on line 11, each running 10 ms on line 10 before
        let mut thread = Thread::at(stop("main", 1, 1));
        thread
            .to(stop("f", 2, 10), 0, 0)
            .to(stop("f", 2, 11), 10, 0)
            .to(stop("f", 3, 10), 0, 0)
            .to(stop("f", 3, 11), 10, 0)
            .to(stop("f", 4, 10), 0, 0)
            .to(stop("f", 4, 12), 10, 0)
            .to(stop("f", 3, 12), 0, 0);
        assert_eq!(thread.label(11), "Σ 10 ms active · 10K instr");
        thread
            .to(stop("f", 2, 12), 0, 0)
            .to(stop("main", 1, 2), 0, 0);
        // the visit of the outer frame holds the inner one's 10 ms
        assert_eq!(thread.label(11), "Σ 20 ms active · 20K instr ×2");
        assert_eq!(thread.label(10), "30 ms active · 30K instr ×3");
        assert_eq!(thread.label(1), "Σ 30 ms active · 30K instr");
    }

    #[test]
    fn cheap_lines_add_up_only_once_they_are_more_than_watching_them_cost() {
        let mut thread = Thread::at(stop("main", 1, 1));
        thread.to(stop("f", 2, 10), 0, 0);
        for _ in 0..9 {
            thread.to(stop("f", 2, 10), 0, 0);
        }
        // the one line that counts is all the caller can show
        thread.to(stop("f", 2, 11), 6, 0);
        thread.to(stop("main", 1, 2), 0, 0);
        assert_eq!(thread.label(1), "Σ 6.0 ms active · 6.1K instr");
    }

    #[test]
    fn a_call_left_untimed_is_not_labelled() {
        let mut thread = Thread::at(stop("main", 1, 1));
        thread.to(stop("f", 2, 10), 20, 0);
        thread.timing.interrupt();
        thread.to(stop("main", 1, 2), 20, 0);
        assert_eq!(thread.label(10), "20 ms active · 20K instr");
        assert_eq!(thread.label(1), "");
    }

    #[test]
    fn a_rewind_shows_the_times_as_they_were() {
        let mut thread = Thread::at(stop("main", 1, 1));
        for _ in 0..3 {
            thread
                .to(stop("main", 1, 2), 10, 0)
                .to(stop("main", 1, 1), 0, 0);
        }
        assert_eq!(thread.label_at(1, Some(0)), "");
        assert_eq!(thread.label_at(1, Some(1)), "10 ms active · 10K instr");
        assert_eq!(thread.label_at(1, Some(4)), "20 ms active · 20K instr ×2");
        assert_eq!(thread.label(1), "30 ms active · 30K instr ×3");
        // what no stop kept can show goes
        let last = Measured {
            step: ms(12),
            cpu: Some(ms(11)),
            ..Measured::default()
        };
        let (from, to) = (stop("main", 1, 1), stop("main", 1, 2));
        thread.timing.step(key(1), from, to, last, 7, 4);
        assert_eq!(thread.timing.lines[Path::new(FILE)][&1].len(), 3);
        assert_eq!(thread.label_at(1, Some(4)), "20 ms active · 20K instr ×2");
    }

    #[test]
    fn without_the_cpu_time_only_the_whole_time_is_known() {
        let mut thread = Thread::at(stop("main", 1, 1));
        let measured = Measured {
            step: ms(14),
            ..Measured::default()
        };
        let (from, to) = (stop("main", 1, 1), stop("main", 1, 2));
        thread.timing.step(key(1), from, to, measured, 1, 0);
        assert_eq!(thread.label(1), "12 ms");
    }

    #[test]
    fn hits_of_other_threads_on_the_way_are_taken_off() {
        let mut thread = Thread::at(stop("main", 1, 1));
        let measured = Measured {
            step: ms(2 + 3 * 2 + 40),
            others: 3,
            cpu: Some(ms(4)),
            ..Measured::default()
        };
        let (from, to) = (stop("main", 1, 1), stop("main", 1, 2));
        thread.timing.step(key(1), from, to, measured, 1, 0);
        assert_eq!(thread.label(1), "40 ms slept");
    }

    #[test]
    fn step_outs_have_their_own_overhead() {
        let mut timing = Timing::default();
        for _ in 0..8 {
            timing.wall.sample(ms(3));
            push(&mut timing.wall.out_samples, ms(40));
        }
        assert_eq!(timing.correct(ms(3), &[ms(140)]), ms(100));
    }

    #[test]
    fn a_count_that_shared_the_counter_is_none() {
        let before = Count {
            value: 100,
            enabled: 10,
            running: 10,
        };
        let count = |value, enabled, running| Count {
            value,
            enabled,
            running,
        };
        assert_eq!(count(4100, 30, 30).since(&before), Some(4000));
        assert_eq!(count(4100, 30, 25).since(&before), None);
        // a machine that counts nothing
        assert_eq!(count(100, 30, 30).since(&before), None);
    }

    #[test]
    fn a_narrow_window_loses_the_instructions_then_the_sleep() {
        let time = LineTime {
            active: Some(ms(3)),
            rest: ms(9),
            instructions: Some(4_100_000),
            hits: 2,
            calls: false,
        };
        let expected = [
            "Σ 3.0 ms active · 9.0 ms slept · 4.1M instr ×2",
            "Σ 3.0 ms active · 9.0 ms slept ×2",
            "Σ 3.0 ms active ×2",
        ];
        assert_eq!(labels(&time, true), expected);
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!(format_duration(Duration::from_micros(850)), "850 µs");
        assert_eq!(format_duration(Duration::from_micros(3200)), "3.2 ms");
        assert_eq!(format_duration(ms(120)), "120 ms");
        assert_eq!(format_duration(ms(1400)), "1.4 s");
        assert_eq!(format_duration(ms(75_000)), "75 s");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1000), "1.0K");
        assert_eq!(format_count(12_345), "12K");
        assert_eq!(format_count(999_999), "999K");
        assert_eq!(format_count(4_100_000), "4.1M");
        assert_eq!(format_count(1_250_000_000), "1.2G");
    }
}
