//! `vx` in a pseudo terminal: keys go in, output and the work of its main thread come out.

use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use alacritty_terminal::{
    event::VoidListener,
    grid::Dimensions,
    index::{Column, Line},
    term::{cell::Flags, Config, Term},
    vte::ansi::{Processor, StdSyncHandler},
};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

use crate::DynError;

const ROWS: u16 = 50;
const COLS: u16 = 160;
/// Nothing may take longer: it is reported as such.
pub const LIMIT: Duration = Duration::from_secs(30);
/// Idle gaps shorter than this don't end a stretch of work.
const GAP: Duration = Duration::from_micros(300);
const SAMPLE: Duration = Duration::from_micros(500);

struct Size;

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        ROWS.into()
    }
    fn screen_lines(&self) -> usize {
        ROWS.into()
    }
    fn columns(&self) -> usize {
        COLS.into()
    }
}

/// What one key, or one start, took.
#[derive(Default, Clone, Copy)]
pub struct Measure {
    /// To the first byte of output.
    pub frame: Option<Duration>,
    /// The longest the main thread was at work; `None` where it can't be seen.
    pub held: Option<Duration>,
    /// To the last byte, or to the awaited text; `LIMIT` when it never came.
    pub done: Option<Duration>,
}

pub struct Wait<'a> {
    pub text: Option<&'a str>,
    /// How long the output must be quiet, and the main thread idle.
    pub settle: Duration,
    /// Until the program ends.
    pub exit: bool,
}

pub struct Vx {
    child: Box<dyn Child + Send + Sync>,
    writer: Arc<std::sync::Mutex<Box<dyn Write + Send>>>,
    chunks: Receiver<(Instant, Vec<u8>)>,
    terminal: Term<VoidListener>,
    parser: Processor<StdSyncHandler>,
    _master: Box<dyn MasterPty + Send>,
    started: Instant,
}

impl Vx {
    pub fn start(
        program: &Path,
        args: &[String],
        cwd: &Path,
        env: &[(&str, &Path)],
    ) -> Result<Self, DynError> {
        let size = PtySize {
            rows: ROWS,
            cols: COLS,
            ..Default::default()
        };
        let pty = native_pty_system().openpty(size)?;
        let mut command = CommandBuilder::new(program);
        command.args(args);
        command.cwd(cwd);
        command.env("TERM", "xterm-256color");
        // cargo's would change where `vx` looks for its runtime
        for name in ["CARGO_MANIFEST_DIR", "SSH_CONNECTION", "SSH_TTY", "TMUX"] {
            command.env_remove(name);
        }
        for (name, value) in env {
            command.env(name, value);
        }
        let started = Instant::now();
        let child = pty.slave.spawn_command(command)?;
        drop(pty.slave);
        let mut reader = pty.master.try_clone_reader()?;
        let writer = Arc::new(std::sync::Mutex::new(pty.master.take_writer()?));
        let answers = writer.clone();
        let (sender, chunks) = mpsc::channel();
        thread::spawn(move || {
            let mut buffer = vec![0; 1 << 16];
            while let Ok(read @ 1..) = reader.read(&mut buffer) {
                let now = Instant::now();
                // it asks the terminal what it is, and waits for the answer
                if buffer[..read].windows(3).any(|bytes| bytes == b"\x1b[c") {
                    let _ = answers.lock().unwrap().write_all(b"\x1b[?62;22c");
                }
                if sender.send((now, buffer[..read].to_vec())).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            writer,
            chunks,
            terminal: Term::new(Config::default(), &Size, VoidListener),
            parser: Processor::new(),
            _master: pty.master,
            started,
        })
    }

    pub fn screen(&self) -> String {
        let grid = self.terminal.grid();
        let mut screen = String::new();
        for line in 0..i32::from(ROWS) {
            for column in 0..usize::from(COLS) {
                let cell = &grid[Line(line)][Column(column)];
                if !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    screen.push(cell.c);
                }
            }
            screen.truncate(screen.trim_end_matches(' ').len());
            screen.push('\n');
        }
        screen
    }

    fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.terminal, bytes);
    }

    /// Resident memory in KiB.
    pub fn rss(&self) -> Option<u64> {
        let status =
            fs::read_to_string(format!("/proc/{}/status", self.child.process_id()?)).ok()?;
        let line = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
        line.split_whitespace().next()?.parse().ok()
    }

    pub fn exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<(), DynError> {
        let mut writer = self.writer.lock().unwrap();
        writer.write_all(bytes)?;
        writer.flush()?;
        Ok(())
    }

    /// Writes `keys` and measures what follows.
    pub fn measure(&mut self, keys: &[u8], wait: &Wait) -> Result<Measure, DynError> {
        while let Ok((_, bytes)) = self.chunks.try_recv() {
            self.feed(&bytes);
        }
        let sampler = Sampler::start(self.child.process_id());
        let start = Instant::now();
        self.write(keys)?;
        Ok(self.follow(start, sampler, wait))
    }

    /// Measures from the start of the program.
    pub fn measure_start(&mut self, wait: &Wait) -> Measure {
        let sampler = Sampler::start(self.child.process_id());
        self.follow(self.started, sampler, wait)
    }

    fn follow(&mut self, start: Instant, sampler: Sampler, wait: &Wait) -> Measure {
        let mut measure = Measure::default();
        let mut last = None;
        let mut found = None;
        let finished = loop {
            let mut closed = false;
            match self.chunks.recv_timeout(Duration::from_millis(5)) {
                Ok((at, bytes)) => {
                    let after = at.saturating_duration_since(start);
                    measure.frame.get_or_insert(after);
                    last = Some(at);
                    self.feed(&bytes);
                    if let Some(text) = wait.text {
                        if found.is_none() && self.screen().contains(text) {
                            found = Some(after);
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => closed = true,
            }
            if closed || (wait.exit && self.exited()) {
                break wait.exit.then(|| start.elapsed());
            }
            let now = Instant::now();
            let quiet = now.saturating_duration_since(last.unwrap_or(start)) >= wait.settle
                && sampler.idle_for() >= wait.settle;
            if quiet && !wait.exit {
                if wait.text.is_some() {
                    if found.is_some() {
                        break found;
                    }
                } else if let Some(at) = last {
                    break Some(at.saturating_duration_since(start));
                } else if now.duration_since(start) >= Duration::from_secs(2) {
                    // nothing was drawn at all
                    break None;
                }
            }
            if now.duration_since(start) >= LIMIT {
                break Some(found.unwrap_or(LIMIT));
            }
        };
        measure.done = finished;
        measure.held = sampler.stop();
        measure
    }

    /// Lets everything the last key began come to an end.
    pub fn wait_quiet(&mut self, settle: Duration) {
        let sampler = Sampler::start(self.child.process_id());
        let start = Instant::now();
        let mut last = Instant::now();
        while start.elapsed() < LIMIT {
            match self.chunks.recv_timeout(Duration::from_millis(5)) {
                Ok((at, bytes)) => {
                    last = at;
                    self.feed(&bytes);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if last.elapsed() >= settle && sampler.idle_for() >= settle {
                break;
            }
        }
        sampler.stop();
    }
}

impl Drop for Vx {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Watches, from a thread of its own, whether the main thread is at work.
struct Sampler {
    stop: Arc<AtomicBool>,
    /// Microseconds after `started` at which it was last seen at work.
    busy_at: Arc<AtomicU64>,
    started: Instant,
    thread: thread::JoinHandle<Option<Duration>>,
}

impl Sampler {
    fn start(pid: Option<u32>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let busy_at = Arc::new(AtomicU64::new(0));
        let started = Instant::now();
        let thread = thread::spawn({
            let stop = stop.clone();
            let busy_at = busy_at.clone();
            move || {
                let task = format!("/proc/{0}/task/{0}", pid?);
                let mut longest = Duration::ZERO;
                // the current stretch: its start, and its end once idle
                let mut stretch: Option<(Instant, Option<Instant>)> = None;
                let mut seen = false;
                while !stop.load(Ordering::Relaxed) {
                    let Some(busy) = at_work(&task) else { break };
                    seen = true;
                    let now = Instant::now();
                    if busy {
                        busy_at.store(
                            now.duration_since(started).as_micros() as u64,
                            Ordering::Relaxed,
                        );
                        stretch = Some(match stretch {
                            Some((from, None)) => (from, None),
                            Some((from, Some(end))) if now - end < GAP => (from, None),
                            _ => (now, None),
                        });
                    } else if let Some((from, end @ None)) = &mut stretch {
                        longest = longest.max(now - *from);
                        *end = Some(now);
                    }
                    thread::sleep(SAMPLE);
                }
                if let Some((from, None)) = stretch {
                    longest = longest.max(from.elapsed());
                }
                seen.then_some(longest)
            }
        });
        Self {
            stop,
            busy_at,
            started,
            thread,
        }
    }

    fn idle_for(&self) -> Duration {
        let busy_at = Duration::from_micros(self.busy_at.load(Ordering::Relaxed));
        self.started.elapsed().saturating_sub(busy_at)
    }

    fn stop(self) -> Option<Duration> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.join().ok().flatten()
    }
}

/// The system calls in which a thread waits for something to happen.
#[cfg(target_arch = "x86_64")]
const WAITS: &[u64] = &[7, 202, 232, 271, 281, 441];
#[cfg(not(target_arch = "x86_64"))]
const WAITS: &[u64] = &[22, 73, 98, 441];

/// Whether the thread of `/proc` directory `task` runs, or sleeps on something else than events.
/// `None` when it can't be told.
fn at_work(task: &str) -> Option<bool> {
    let stat = fs::read_to_string(format!("{task}/stat")).ok()?;
    let state = stat.rsplit_once(") ")?.1.chars().next()?;
    match state {
        'Z' | 'X' => None,
        'S' => {
            let syscall = fs::read_to_string(format!("{task}/syscall")).ok()?;
            let number = syscall.split_whitespace().next()?.parse::<u64>();
            Some(!number.is_ok_and(|number| WAITS.contains(&number)))
        }
        _ => Some(true),
    }
}
